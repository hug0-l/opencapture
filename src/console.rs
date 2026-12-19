//! Console UI domain state and logic for OpenCapture Capture:
//! - per-channel options (Gang toggle, Timecode Source, Labels, Variables, output defaults,
//!   audio pair/mute, Disable Cue) with validation;
//! - generated channel preview payloads (timecode, 8 audio pairs, video/audio details, state);
//! - Tape Capture tapes, clips (Mark In/Out, Duration/Duration Lock, Metadata/Log), clip
//!   stitch order, CSV EDL import/export;
//! - persisted resource report state used by Notification Settings warnings.
/// One file part produced by discontinuity output splitting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitPart {
    pub index: u32,
    pub path: String,
    pub created_at_epoch: u64,
}

impl SplitPart {
    pub fn to_json(&self) -> Value {
        let size = std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        json!({ "index": self.index, "path": self.path, "size_bytes": size, "created_at_epoch": self.created_at_epoch })
    }
}

/// Per-channel capture output splitting session driven by discontinuity events and the
/// bound workflow's Tape Action Settings (`Create New File on Discontinuity` /
/// `Abort on Discontinuity` precedence and cooldown/threshold policy).
#[derive(Clone, Debug, PartialEq)]
pub struct DiscontinuitySession {
    pub channel_id: u32,
    pub job_id: Option<u64>,
    pub base_output: String,
    pub current_path: String,
    /// Number of the currently open part (1-based).
    pub current_part: u32,
    pub parts: Vec<SplitPart>,
    pub whole_tape: bool,
    pub events: u32,
    pub splits: u32,
    pub aborted: u32,
    pub ignored: u32,
    pub cooldown_ignored: u32,
    pub last_discontinuity_epoch: Option<f64>,
    pub status: String,
}

impl DiscontinuitySession {
    pub fn counters_json(&self) -> Value {
        json!({
            "events": self.events,
            "splits": self.splits,
            "aborted": self.aborted,
            "ignored": self.ignored,
            "cooldown_ignored": self.cooldown_ignored,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "channel_id": self.channel_id,
            "job_id": self.job_id,
            "base_output": self.base_output,
            "current_path": self.current_path,
            "current_part": self.current_part,
            "whole_tape": self.whole_tape,
            "status": self.status,
            "last_discontinuity_epoch": self.last_discontinuity_epoch,
            "parts": self.parts.iter().map(SplitPart::to_json).collect::<Vec<_>>(),
            "counters": self.counters_json(),
            "splits": self.splits,
            "aborted": self.aborted,
            "ignored": self.ignored,
            "cooldown_ignored": self.cooldown_ignored,
        })
    }
}

/// Part path naming: `<base stem>_part001<ext>`, `<base stem>_part002<ext>`, ...
pub fn split_part_path(base: &Path, part: u32) -> PathBuf {
    let stem = base.file_stem().and_then(|s| s.to_str()).unwrap_or("capture");
    let ext = base.extension().and_then(|s| s.to_str());
    let name = match ext {
        Some(ext) if !ext.is_empty() => format!("{stem}_part{part:03}.{ext}"),
        _ => format!("{stem}_part{part:03}"),
    };
    match base.parent() {
        Some(parent) => parent.join(name),
        None => PathBuf::from(name),
    }
}

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};


use serde_json::{json, Value};

use crate::settings::{
    evaluate_resources, merged_metrics, ResourceMetrics, ResourceReport, Settings,
};
use crate::workflow::{
    add_seconds_to_timecode, format_timecode, parse_timecode, parse_timecode_loose,
    timecode_span_secs, CaptureEngine, Channel, ChannelState, TriggerKind, TIMECODE_FPS,
};

/// Up to 8 stereo audio pairs are exposed per channel (one audible pair at a time).
pub const AUDIO_PAIRS: u8 = 8;
/// Timecode Source choices documented on the channel card menu.
pub const TIMECODE_SOURCES: [&str; 5] = ["Source", "Computer Clock", "None", "Analog LTC", "RS422"];
/// Default stitched output timecode when no override is configured.
pub const DEFAULT_STITCH_TIMECODE: &str = "01:00:00;00";
/// Bounded audio sampling: at most 1 s of 48 kHz stereo s16le PCM, process timeout 2.5 s.
const AUDIO_SAMPLE_RATE: u32 = 48_000;
const AUDIO_SAMPLE_SECS: u32 = 1;
const AUDIO_MAX_BYTES: usize = (AUDIO_SAMPLE_RATE as usize) * 2 * 2 * (AUDIO_SAMPLE_SECS as usize);
const AUDIO_PROCESS_TIMEOUT_MS: u64 = 2_500;
/// Near-live sampling reuses an unchanged analysis for at most 250 ms and reads the
/// trailing 512 KiB window of growing transport-stream outputs.
const AUDIO_CACHE_TTL_MS: u64 = 250;
const AUDIO_TAIL_WINDOW_BYTES: u64 = 512 * 1024;

/// Audio readings derived from a real media file (tail window for growing outputs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaAudio {
    /// 8 stereo pair readings (left, right) in 0..=100 meter units.
    pub pairs: Vec<(u64, u64)>,
    pub path: String,
}

#[derive(Clone, Debug)]
struct AudioCacheEntry {
    key: (String, u64, u64),
    levels: Option<Vec<(u64, u64)>>,
    at: Instant,
}

/// Cached bounded remote probe result for Group Portal connection chiclets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupProbe {
    pub reachable: bool,
    pub status: String,
    pub latency_ms: Option<u64>,
    pub error: Option<String>,
    pub target: String,
    pub port: u16,
    /// Successful probe method: `tcp`, `http` or `websocket`.
    pub method: String,
    /// Requested mode: `auto`, `tcp`, `http` or `websocket`.
    pub mode: String,
    /// True when `auto` fell back to plain TCP after HTTP/WebSocket probes failed.
    pub fallback: bool,
    pub http_status: Option<u16>,
    pub probed_at_epoch: u64,
}

impl GroupProbe {
    pub fn to_json(&self) -> Value {
        json!({
            "reachable": self.reachable,
            "status": self.status,
            "latency_ms": self.latency_ms,
            "error": self.error,
            "target": self.target,
            "port": self.port,
            "method": self.method,
            "mode": self.mode,
            "fallback": self.fallback,
            "http_status": self.http_status,
            "probed_at_epoch": self.probed_at_epoch,
        })
    }
}

/// Persistent output configuration template (container, video/audio codec, bitrate, resolution).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputTemplate {
    pub id: u32,
    pub name: String,
    pub container: String,
    pub video_codec: String,
    pub video_bitrate: String,
    pub width: u32,
    pub height: u32,
    pub audio_codec: String,
    pub audio_bitrate: String,
    pub audio_channels: u32,
}

impl OutputTemplate {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "config_name": self.name,
            "container": self.container,
            "video_codec": self.video_codec,
            "video_bitrate": self.video_bitrate,
            "resolution": format!("{}x{}", self.width, self.height),
            "width": self.width,
            "height": self.height,
            "audio_codec": self.audio_codec,
            "audio_bitrate": self.audio_bitrate,
            "audio_channels": self.audio_channels,
        })
    }

    pub fn parse(v: &Value, id: u32) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "output template must be a JSON object".to_string())?;
        for key in o.keys() {
            if ![
                "name", "config_name", "container", "video_codec", "video_bitrate", "resolution", "width", "height",
                "audio_codec", "audio_bitrate", "audio_channels",
            ]
            .contains(&key.as_str())
            {
                return Err(format!("unknown output template field '{key}'"));
            }
        }
        let mut t = Self {
            id,
            name: String::new(),
            container: "mxf".into(),
            video_codec: "mpeg2video".into(),
            video_bitrate: "10M".into(),
            width: 1920,
            height: 1080,
            audio_codec: "mp2".into(),
            audio_bitrate: "192k".into(),
            audio_channels: 2,
        };
        t.apply_fields(o)?;
        Ok(t)
    }

    pub fn apply_patch(&mut self, v: &Value) -> Result<(), String> {
        let o = v.as_object().ok_or_else(|| "output template update must be a JSON object".to_string())?;
        for key in o.keys() {
            if ![
                "name", "config_name", "container", "video_codec", "video_bitrate", "resolution", "width", "height",
                "audio_codec", "audio_bitrate", "audio_channels",
            ]
            .contains(&key.as_str())
            {
                return Err(format!("unknown output template field '{key}'"));
            }
        }
        let mut next = self.clone();
        next.apply_fields(o)?;
        *self = next;
        Ok(())
    }

    fn apply_fields(&mut self, o: &serde_json::Map<String, Value>) -> Result<(), String> {
        let read_str = |key: &str| -> Result<Option<String>, String> {
            match o.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(s)) => Ok(Some(s.trim().to_string())),
                Some(_) => Err(format!("output template {key} must be a string")),
            }
        };
        let name_value = match (read_str("name")?, read_str("config_name")?) {
            (Some(n), _) => Some(n),
            (None, Some(c)) => Some(c),
            (None, None) => None,
        };
        if let Some(name) = name_value {
            if name.is_empty() || name.chars().count() > 120 || name.chars().any(|c| c.is_control()) {
                return Err("output template name is required (at most 120 characters without control characters)".into());
            }
            self.name = name;
        }
        if self.name.is_empty() {
            return Err("output template name is required".into());
        }
        if let Some(container) = read_str("container")? {
            if !crate::spec::CONTAINER_CHOICES.contains(&container.as_str()) {
                return Err(format!("output template container '{container}' must be one of {:?}", crate::spec::CONTAINER_CHOICES));
            }
            self.container = container;
        }
        let codec = |key: &str, current: &str, default: &str| -> Result<String, String> {
            match read_str(key)? {
                None => Ok(if current.is_empty() { default.to_string() } else { current.to_string() }),
                Some(v) => {
                    if v.is_empty() || v.chars().count() > 40 || !v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')) {
                        return Err(format!("output template {key} is invalid"));
                    }
                    Ok(v)
                }
            }
        };
        self.video_codec = codec("video_codec", &self.video_codec, "mpeg2video")?;
        self.audio_codec = codec("audio_codec", &self.audio_codec, "mp2")?;
        if let Some(raw) = read_str("video_bitrate")? {
            if !raw.is_empty() {
                let kbps = crate::spec::parse_bitrate_kbps(&raw, "output template video_bitrate")?;
                if !(100..=1_000_000).contains(&kbps) {
                    return Err("output template video_bitrate must be 100..=1000000 kbps".into());
                }
                self.video_bitrate = raw;
            }
        }
        if let Some(raw) = read_str("audio_bitrate")? {
            if !raw.is_empty() {
                let kbps = crate::spec::parse_bitrate_kbps(&raw, "output template audio_bitrate")?;
                if !(16..=4_096).contains(&kbps) {
                    return Err("output template audio_bitrate must be 16..=4096 kbps".into());
                }
                self.audio_bitrate = raw;
            }
        }
        if let Some(v) = o.get("resolution") {
            match v {
                Value::Null => {}
                Value::String(s) => {
                    let text = s.trim().to_ascii_lowercase();
                    let Some((w, h)) = text.split_once('x') else {
                        return Err("output template resolution must be WIDTHxHEIGHT (e.g. 1920x1080)".into());
                    };
                    let (w, h) = match (w.trim().parse::<u32>(), h.trim().parse::<u32>()) {
                        (Ok(w), Ok(h)) => (w, h),
                        _ => return Err("output template resolution must be WIDTHxHEIGHT (e.g. 1920x1080)".into()),
                    };
                    if !(16..=7_680).contains(&w) || !(16..=4_320).contains(&h) {
                        return Err("output template resolution must be 16..=7680 by 16..=4320".into());
                    }
                    self.width = w;
                    self.height = h;
                }
                _ => return Err("output template resolution must be a string WIDTHxHEIGHT".into()),
            }
        }
        for (key, lo, hi, slot) in [("width", 16u32, 7_680u32, &mut self.width), ("height", 16u32, 4_320u32, &mut self.height)] {
            if let Some(v) = o.get(key) {
                if !v.is_null() {
                    let n = v.as_u64().ok_or_else(|| format!("output template {key} must be a non-negative integer"))?;
                    if !(lo as u64..=hi as u64).contains(&n) {
                        return Err(format!("output template {key} must be {lo}..={hi}"));
                    }
                    *slot = n as u32;
                }
            }
        }
        if let Some(v) = o.get("audio_channels") {
            if !v.is_null() {
                let n = v.as_u64().ok_or_else(|| "output template audio_channels must be 1..=16".to_string())?;
                if !(1..=16).contains(&n) {
                    return Err("output template audio_channels must be 1..=16".into());
                }
                self.audio_channels = n as u32;
            }
        }
        Ok(())
    }
}

/// One tape stage of a multi-tape capture run (prompt/resume flow).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TapeCaptureStage {
    pub tape_id: u32,
    pub tape_name: String,
    pub clip_ids: Vec<u32>,
    pub status: String,
}

/// Multi-tape capture run: starts stage 0, waits for the next tape at each boundary,
/// and resumes the same channel/job when the operator presses Resume.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TapeCaptureRun {
    pub id: u64,
    pub workflow_id: u32,
    pub channel_id: u32,
    pub job_id: u64,
    pub base_name: String,
    pub output_location: Option<String>,
    pub stages: Vec<TapeCaptureStage>,
    /// Index of the current stage while recording; index of the next stage while waiting.
    pub current: usize,
    pub status: String,
    pub resumes: u32,
}

impl TapeCaptureRun {
    pub fn to_json(&self) -> Value {
        let current_tape = self.stages.get(self.current).map(|s| s.tape_name.clone());
        let next_tape = if self.status == "waiting_for_tape" {
            self.stages.get(self.current).map(|s| s.tape_name.clone())
        } else if self.status == "recording" {
            self.stages.get(self.current + 1).map(|s| s.tape_name.clone())
        } else {
            None
        };
        let stages: Vec<Value> = self.stages.iter().map(|s| json!({
            "tape_id": s.tape_id,
            "tape_name": s.tape_name,
            "clip_ids": s.clip_ids,
            "status": s.status,
        })).collect();
        json!({
            "id": self.id,
            "workflow_id": self.workflow_id,
            "channel_id": self.channel_id,
            "job_id": self.job_id,
            "base_name": self.base_name,
            "output_location": self.output_location,
            "stages": stages,
            "stage_count": self.stages.len(),
            "current": self.current,
            "current_tape": current_tape,
            "next_tape": next_tape,
            "status": self.status,
            "resumes": self.resumes,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimecodeSource {
    Source,
    ComputerClock,
    None,
    AnalogLtc,
    Rs422,
}

impl TimecodeSource {
    pub fn parse(s: &str) -> Option<Self> {
        let key: String = s.chars().filter(|c| !c.is_whitespace() && *c != '_' && *c != '-').collect::<String>().to_ascii_lowercase();
        match key.as_str() {
            "source" => Some(Self::Source),
            "computerclock" | "clock" | "computer" => Some(Self::ComputerClock),
            "none" | "off" | "disabled" => Some(Self::None),
            "analogltc" | "ltc" | "analog" => Some(Self::AnalogLtc),
            "rs422" | "serial" => Some(Self::Rs422),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Source => "Source",
            Self::ComputerClock => "Computer Clock",
            Self::None => "None",
            Self::AnalogLtc => "Analog LTC",
            Self::Rs422 => "RS422",
        }
    }
}

impl Default for TimecodeSource {
    fn default() -> Self {
        Self::Source
    }
}

/// Gang Recording is available on Manual, Recurring Segment and Web Service channels.
pub fn gang_eligible(trigger: TriggerKind) -> bool {
    !matches!(trigger, TriggerKind::Dai | TriggerKind::CalDav)
}

fn parse_string_map(v: &Value, label: &str) -> Result<BTreeMap<String, String>, String> {
    let o = v.as_object().ok_or_else(|| format!("{label} must be a JSON object of string values"))?;
    if o.len() > 64 {
        return Err(format!("{label} accepts at most 64 entries"));
    }
    let mut out = BTreeMap::new();
    for (k, val) in o {
        let key = k.trim();
        if key.is_empty() {
            return Err(format!("{label} keys must not be empty"));
        }
        if key.chars().count() > 64 {
            return Err(format!("{label} key '{key}' must be at most 64 characters"));
        }
        if key.chars().any(|c| c.is_control()) {
            return Err(format!("{label} key '{key}' must not contain control characters"));
        }
        let s = val.as_str().ok_or_else(|| format!("{label}.{key} must be a string"))?;
        if s.chars().count() > 1024 {
            return Err(format!("{label}.{key} must be at most 1024 characters"));
        }
        if s.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
            return Err(format!("{label}.{key} must not contain control characters"));
        }
        out.insert(key.to_string(), s.to_string());
    }
    Ok(out)
}

fn parse_location_text(v: &Value, label: &str) -> Result<String, String> {
    let raw = v.as_str().ok_or_else(|| format!("{label} must be a string"))?;
    let trimmed = raw.trim();
    if trimmed.chars().count() > 1024 {
        return Err(format!("{label} must be at most 1024 characters"));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(format!("{label} must not contain control characters"));
    }
    Ok(trimmed.to_string())
}

/// Per-channel options persisted in engine state (Gang, Timecode Source, Labels, Variables...).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelOptions {
    pub gang: bool,
    pub timecode_source: TimecodeSource,
    pub labels: BTreeMap<String, String>,
    pub variables: BTreeMap<String, String>,
    pub primary_output: String,
    pub secondary_output: String,
    pub audio_muted: bool,
    pub audio_pair: u8,
    pub disable_cue: bool,
}

impl Default for ChannelOptions {
    fn default() -> Self {
        Self {
            gang: false,
            timecode_source: TimecodeSource::Source,
            labels: BTreeMap::new(),
            variables: BTreeMap::new(),
            primary_output: String::new(),
            secondary_output: String::new(),
            audio_muted: false,
            audio_pair: 1,
            disable_cue: false,
        }
    }
}

impl ChannelOptions {
    pub fn to_json(&self) -> Value {
        json!({
            "gang": self.gang,
            "timecode_source": self.timecode_source.as_str(),
            "labels": self.labels,
            "variables": self.variables,
            "primary_output": self.primary_output,
            "secondary_output": self.secondary_output,
            "audio_muted": self.audio_muted,
            "audio_pair": self.audio_pair,
            "disable_cue": self.disable_cue,
        })
    }

    /// Apply a partial patch atomically. Unknown keys and wrong types are rejected.
    pub fn apply_patch(&mut self, v: &Value) -> Result<(), String> {
        let o = v.as_object().ok_or_else(|| "options body must be a JSON object".to_string())?;
        let mut next = self.clone();
        for (key, value) in o {
            match key.as_str() {
                "gang" => next.gang = value.as_bool().ok_or_else(|| "gang must be a boolean".to_string())?,
                "timecode_source" => {
                    let raw = value.as_str().ok_or_else(|| "timecode_source must be a string".to_string())?;
                    next.timecode_source = TimecodeSource::parse(raw)
                        .ok_or_else(|| format!("unknown timecode_source '{raw}' (expected one of {TIMECODE_SOURCES:?})"))?;
                }
                "labels" => next.labels = parse_string_map(value, "labels")?,
                "variables" => next.variables = parse_string_map(value, "variables")?,
                "primary_output" => next.primary_output = parse_location_text(value, "primary_output")?,
                "secondary_output" => next.secondary_output = parse_location_text(value, "secondary_output")?,
                "audio_muted" => next.audio_muted = value.as_bool().ok_or_else(|| "audio_muted must be a boolean".to_string())?,
                "audio_pair" => {
                    let n = value.as_u64().ok_or_else(|| format!("audio_pair must be an integer 1..={AUDIO_PAIRS}"))?;
                    if !(1..=AUDIO_PAIRS as u64).contains(&n) {
                        return Err(format!("audio_pair must be an integer 1..={AUDIO_PAIRS}"));
                    }
                    next.audio_pair = n as u8;
                }
                "disable_cue" => next.disable_cue = value.as_bool().ok_or_else(|| "disable_cue must be a boolean".to_string())?,
                other => return Err(format!("unknown channel option '{other}'")),
            }
        }
        *self = next;
        Ok(())
    }
}

/// Documented Current State wording derived from channel state + trigger.
pub fn state_word(c: &Channel) -> &'static str {
    match c.state {
        ChannelState::Waiting => match c.trigger {
            TriggerKind::WebService => "Listening...",
            TriggerKind::CalDav => "Awaiting...",
            _ => "Ready",
        },
        ChannelState::WaitingForTape => "Waiting for Tape",
        other => other.as_str(),
    }
}

/// Generate the channel timecode for a Timecode Source at `now_epoch` (Unix seconds).
/// `None` yields a zero/invalid placeholder; Computer Clock follows the wall clock;
/// Source / Analog LTC / RS422 advance on the nominal 30 fps clock.
pub fn timecode_for(source: TimecodeSource, channel_id: u32, now_epoch: f64) -> String {
    let t = if now_epoch.is_finite() && now_epoch >= 0.0 { now_epoch } else { 0.0 };
    match source {
        TimecodeSource::None => "00:00:00:00".to_string(),
        TimecodeSource::ComputerClock => {
            let frames = (t.rem_euclid(86_400.0) * TIMECODE_FPS as f64) as u64;
            format_timecode(frames)
        }
        TimecodeSource::Source => {
            let base = 3600 * TIMECODE_FPS;
            let frames = base + (t.rem_euclid(3600.0) * TIMECODE_FPS as f64) as u64 + u64::from(channel_id % 60) * TIMECODE_FPS;
            format_timecode(frames)
        }
        TimecodeSource::AnalogLtc => {
            let frames = (t.rem_euclid(3600.0) * TIMECODE_FPS as f64) as u64 + u64::from(channel_id % 30) * TIMECODE_FPS;
            format_timecode(frames)
        }
        TimecodeSource::Rs422 => {
            let base = 10 * 3600 * TIMECODE_FPS;
            let frames = base + (t.rem_euclid(3600.0) * TIMECODE_FPS as f64) as u64 + u64::from(channel_id % 60) * TIMECODE_FPS;
            format_timecode(frames)
        }
    }
}

fn generated_pair_levels(state: ChannelState, active_pair: u8, seed: u32, now_ms: u64) -> Vec<(u64, u64)> {
    let mut out = Vec::with_capacity(AUDIO_PAIRS as usize);
    for pair in 1..=AUDIO_PAIRS {
        let (mut left, mut right) = {
            let t = now_ms / 150;
            match state {
                ChannelState::Recording => {
                    let l = 35 + (t.wrapping_mul(13).wrapping_add(u64::from(pair) * 37).wrapping_add(u64::from(seed) * 53) % 61);
                    let r = 35 + (t.wrapping_mul(17).wrapping_add(u64::from(pair) * 29).wrapping_add(u64::from(seed) * 41) % 61);
                    (l, r)
                }
                ChannelState::Pending => {
                    let l = 8 + (t.wrapping_add(u64::from(pair) * 11) % 19);
                    let r = 8 + (t.wrapping_add(u64::from(pair) * 7 + 3) % 19);
                    (l, r)
                }
                _ => (0, 0),
            }
        };
        if state == ChannelState::Recording && pair == active_pair {
            left = (left + 10).min(100);
            right = (right + 10).min(100);
        }
        out.push((left, right));
    }
    out
}

/// Format 8 stereo pair readings as meter JSON entries.
pub fn audio_levels_json(pairs: &[(u64, u64)], active_pair: u8) -> Vec<Value> {
    let mut out = Vec::with_capacity(AUDIO_PAIRS as usize);
    for pair in 1..=AUDIO_PAIRS {
        let (left, right) = pairs.get((pair - 1) as usize).copied().unwrap_or((0, 0));
        out.push(json!({
            "pair": pair,
            "label": format!("Pair {pair}"),
            "left": left,
            "right": right,
            "peak": left.max(right),
            "active": pair == active_pair,
        }));
    }
    out
}

/// Deterministic visual audio levels (0..=100) for the 8 stereo pairs, used only when no
/// real media file can be analyzed. Recording channels show moving levels; Pending decays;
/// other states are silent. A muted channel is all zero.
pub fn audio_levels(state: ChannelState, muted: bool, active_pair: u8, seed: u32, now_ms: u64) -> Vec<Value> {
    let pairs = if muted {
        vec![(0u64, 0u64); AUDIO_PAIRS as usize]
    } else {
        generated_pair_levels(state, active_pair, seed, now_ms)
    };
    audio_levels_json(&pairs, active_pair)
}

/// Channel output media path: the channel's `capture_out` when set, otherwise the default
/// `data/captures/channel-<id>.ts` ingest target.
pub fn channel_media_path(c: &Channel) -> PathBuf {
    match c.capture_out.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from("data").join("captures").join(format!("channel-{}.ts", c.id)),
    }
}

fn local_capture_input(c: &Channel) -> Option<PathBuf> {
    let raw = c.capture_input.as_deref()?.trim();
    if raw.is_empty() || raw.starts_with("lavfi:") || raw.contains("://") {
        return None;
    }
    Some(PathBuf::from(raw))
}

fn pcm16_to_pairs(bytes: &[u8], channels: usize) -> Result<Vec<(u64, u64)>, String> {
    if !(channels == 1 || channels == 2) {
        return Err("only mono/stereo 16-bit PCM is supported".into());
    }
    let frame_size = channels * 2;
    let usable = bytes.len() - (bytes.len() % frame_size);
    let frames = usable / frame_size;
    if frames == 0 {
        return Err("no audio samples decoded".into());
    }
    let mut pairs = Vec::with_capacity(AUDIO_PAIRS as usize);
    for seg in 0..AUDIO_PAIRS as usize {
        let start = seg * frames / AUDIO_PAIRS as usize;
        let end = (seg + 1) * frames / AUDIO_PAIRS as usize;
        let mut sum_l = 0.0f64;
        let mut sum_r = 0.0f64;
        let count = end.saturating_sub(start).max(1);
        for f in start..end {
            let off = f * frame_size;
            if off + frame_size > bytes.len() {
                break;
            }
            let l = i16::from_le_bytes([bytes[off], bytes[off + 1]]) as f64 / 32768.0;
            let r = if channels == 2 {
                i16::from_le_bytes([bytes[off + 2], bytes[off + 3]]) as f64 / 32768.0
            } else {
                l
            };
            sum_l += l * l;
            sum_r += r * r;
        }
        let rms_db = |sum: f64| -> f64 {
            let rms = (sum / count as f64).sqrt();
            if rms <= 1e-9 { -120.0 } else { 20.0 * rms.log10() }
        };
        let meter = |db: f64| -> u64 {
            if db <= -60.0 { 0 } else { (((db + 60.0) / 60.0) * 100.0).clamp(0.0, 100.0).round() as u64 }
        };
        pairs.push((meter(rms_db(sum_l)), meter(rms_db(sum_r))));
    }
    Ok(pairs)
}

/// Run an ffmpeg process that emits stereo 16-bit PCM on stdout. When `stdin_data` is
/// provided the bytes are streamed to the child's stdin pipe on a writer thread (no temp
/// file), which is how transport-stream tails are fed to ffmpeg (`-i pipe:0`).
fn run_ffmpeg_pcm(mut cmd: Command, stdin_data: Option<Vec<u8>>) -> Result<Vec<(u64, u64)>, String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::null());
    cmd.stdin(if stdin_data.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn().map_err(|e| format!("failed to run ffmpeg: {e}"))?;
    let stdin = child.stdin.take();
    let writer = match (stdin, stdin_data) {
        (Some(mut pipe), Some(data)) => Some(std::thread::spawn(move || {
            let _ = pipe.write_all(&data);
            let _ = pipe.flush();
        })),
        _ => None,
    };
    let stdout = child.stdout.take().ok_or_else(|| "ffmpeg stdout unavailable".to_string())?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::with_capacity(AUDIO_MAX_BYTES.min(128 * 1024));
        let mut limited = stdout.take((AUDIO_MAX_BYTES + 2) as u64);
        let _ = limited.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + Duration::from_millis(AUDIO_PROCESS_TIMEOUT_MS);
    let mut status = None;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                status = Some(st);
                break;
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => break,
        }
    }
    let bytes = reader.join().unwrap_or_default();
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    if let Some(st) = status {
        if !st.success() {
            return Err("ffmpeg audio decode failed".into());
        }
    }
    pcm16_to_pairs(&bytes, 2)
}

fn analyze_media_file(path: &Path, tail_seek: bool) -> Result<Vec<(u64, u64)>, String> {
    let ffmpeg = std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".to_string());
    let mut cmd = Command::new(&ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
    if tail_seek {
        cmd.args(["-sseof", "-1"]);
    }
    cmd.args(["-t", "1", "-i"])
        .arg(path)
        .args([
            "-vn", "-ac", "2", "-ar", &AUDIO_SAMPLE_RATE.to_string(), "-f", "s16le", "-",
        ]);
    run_ffmpeg_pcm(cmd, None)
}

fn analyze_wav_tail(path: &Path, file_size: u64) -> Result<Vec<(u64, u64)>, String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("open wav: {e}"))?;
    let mut riff = [0u8; 12];
    f.read_exact(&mut riff).map_err(|_| "not a RIFF/WAVE file".to_string())?;
    if &riff[0..4] != b"RIFF" || &riff[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let mut pos = 12u64;
    let mut format = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits = 0u16;
    let mut data_start: Option<u64> = None;
    let mut data_end = file_size;
    while pos.saturating_add(8) <= file_size {
        f.seek(SeekFrom::Start(pos)).map_err(|e| format!("seek wav: {e}"))?;
        let mut ch = [0u8; 8];
        if f.read_exact(&mut ch).is_err() {
            break;
        }
        let id = [ch[0], ch[1], ch[2], ch[3]];
        let size = u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]) as u64;
        let body = pos + 8;
        if &id == b"fmt " {
            let read_len = size.min(64) as usize;
            if read_len < 16 {
                return Err("wav fmt chunk is too small".into());
            }
            let mut fmt = vec![0u8; read_len];
            f.read_exact(&mut fmt).map_err(|e| format!("read wav fmt: {e}"))?;
            format = u16::from_le_bytes([fmt[0], fmt[1]]);
            channels = u16::from_le_bytes([fmt[2], fmt[3]]);
            sample_rate = u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]);
            bits = u16::from_le_bytes([fmt[14], fmt[15]]);
        } else if &id == b"data" {
            data_start = Some(body);
            data_end = if size == 0 || size == 0xFFFF_FFFF || body.saturating_add(size) > file_size {
                // Growing WAV writers may keep a placeholder size while appending frames.
                file_size
            } else {
                body + size
            };
            break;
        }
        let advance = size + (size & 1);
        match body.checked_add(advance) {
            Some(next) if next > pos => pos = next,
            _ => break,
        }
    }
    let Some(data_start) = data_start else { return Err("wav data chunk not found".into()) };
    if format != 1 {
        return Err("only PCM WAV audio is supported".into());
    }
    if channels != 1 && channels != 2 {
        return Err("only mono/stereo WAV audio is supported".into());
    }
    if bits != 16 {
        return Err("only 16-bit PCM WAV audio is supported".into());
    }
    if !(8_000..=192_000).contains(&sample_rate) {
        return Err("wav sample rate must be 8000..=192000".into());
    }
    let avail = data_end.saturating_sub(data_start);
    let frame_size = u64::from(channels) * 2;
    let frames = avail / frame_size;
    if frames == 0 {
        return Err("wav data chunk has no complete frames".into());
    }
    // Near-live tail: inspect at most the last second of PCM frames.
    let take = u64::from(sample_rate).min(frames);
    let skip_frames = frames - take;
    let start_byte = data_start + skip_frames * frame_size;
    let read_len = (take * frame_size) as usize;
    f.seek(SeekFrom::Start(start_byte)).map_err(|e| format!("seek wav data: {e}"))?;
    let mut buf = vec![0u8; read_len];
    f.read_exact(&mut buf).map_err(|e| format!("read wav data: {e}"))?;
    pcm16_to_pairs(&buf, channels as usize)
}

fn is_mpeg_ts(path: &Path, size: u64) -> bool {
    if size < 188 {
        return false;
    }
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let mut b = [0u8; 1];
    if f.read_exact(&mut b).is_err() || b[0] != 0x47 {
        return false;
    }
    if size >= 377 {
        if f.seek(SeekFrom::Start(188)).is_err() || f.read_exact(&mut b).is_err() || b[0] != 0x47 {
            return false;
        }
    }
    true
}

/// Trim a growing transport-stream tail window to complete, sync-aligned 188-byte packets.
/// A trailing partial packet from an in-progress writer is dropped; an unaligned leading
/// prefix (rotated/concatenated input) is skipped up to the first sync byte.
fn prepare_ts_tail_window(buf: &mut Vec<u8>) -> Result<(), String> {
    if buf.is_empty() {
        return Err("ts tail has no complete packets".into());
    }
    // An unaligned leading prefix (rotated/concatenated input) is skipped up to the first
    // sync byte before trimming a trailing partial packet.
    let sync = buf[..188.min(buf.len())]
        .iter()
        .position(|b| *b == 0x47)
        .ok_or_else(|| "ts tail contains no sync-aligned packets".to_string())?;
    if sync > 0 {
        buf.drain(..sync);
    }
    let complete_bytes = buf.len() - (buf.len() % 188);
    if complete_bytes < 188 {
        return Err("ts tail has no complete packets".into());
    }
    buf.truncate(complete_bytes);
    Ok(())
}

fn analyze_ts_tail(path: &Path, size: u64) -> Result<Vec<(u64, u64)>, String> {
    if size <= AUDIO_TAIL_WINDOW_BYTES {
        return analyze_media_file(path, false);
    }
    let window_start = ((size - AUDIO_TAIL_WINDOW_BYTES) / 188) * 188;
    let want = (size - window_start) as usize;
    let mut f = std::fs::File::open(path).map_err(|e| format!("open ts: {e}"))?;
    f.seek(SeekFrom::Start(window_start)).map_err(|e| format!("seek ts: {e}"))?;
    let mut buf = vec![0u8; want];
    let mut filled = 0usize;
    while filled < want {
        match f.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("read ts tail: {e}")),
        }
    }
    if filled == 0 {
        return Err("no bytes read from ts tail".into());
    }
    buf.truncate(filled);
    prepare_ts_tail_window(&mut buf)?;
    // Stream the aligned tail window directly into ffmpeg via stdin (`-i pipe:0`) so no
    // temporary file is written next to or outside the capture output.
    let ffmpeg = std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".to_string());
    let mut cmd = Command::new(&ffmpeg);
    cmd.args([
        "-hide_banner", "-loglevel", "error", "-f", "mpegts", "-i", "pipe:0",
        "-t", "1", "-vn", "-ac", "2", "-ar", &AUDIO_SAMPLE_RATE.to_string(),
        "-f", "s16le", "-",
    ]);
    run_ffmpeg_pcm(cmd, Some(buf))
}

fn analyze_near_live(path: &Path, size: u64) -> Result<Vec<(u64, u64)>, String> {
    let mut magic = [0u8; 4];
    if let Ok(mut f) = std::fs::File::open(path) {
        let _ = f.read_exact(&mut magic);
    }
    if &magic[0..4] == b"RIFF" {
        if let Ok(levels) = analyze_wav_tail(path, size) {
            return Ok(levels);
        }
    }
    if is_mpeg_ts(path, size) {
        return analyze_ts_tail(path, size);
    }
    if size > AUDIO_TAIL_WINDOW_BYTES {
        if let Ok(levels) = analyze_media_file(path, true) {
            return Ok(levels);
        }
    }
    analyze_media_file(path, false)
}

impl ConsoleState {
    /// Near-live channel audio: analyze the trailing window of actual media (capture output or
    /// a local capture input file) with a bounded decode. Results are cached per channel by
    /// path/size/mtime for at most 250 ms, so growing outputs refresh quickly; returns `None`
    /// when no readable media/audio exists so callers fall back to generated state levels.
    pub fn channel_media_audio(&mut self, c: &Channel, _now_epoch: f64) -> Option<MediaAudio> {
        let mut candidates: Vec<PathBuf> = vec![channel_media_path(c)];
        if let Some(input) = local_capture_input(c) {
            if !candidates.contains(&input) {
                candidates.push(input);
            }
        }
        for path in candidates {
            let meta = match std::fs::metadata(&path) {
                Ok(m) if m.is_file() && m.len() > 0 => m,
                _ => continue,
            };
            let size = meta.len();
            let mtime_ns = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs().saturating_mul(1_000_000_000).saturating_add(u64::from(d.subsec_nanos())))
                .unwrap_or(0);
            let key = (path.display().to_string(), size, mtime_ns);
            if let Some(entry) = self.audio_cache.get(&c.id) {
                if entry.key == key && entry.at.elapsed() < Duration::from_millis(AUDIO_CACHE_TTL_MS) {
                    if let Some(levels) = &entry.levels {
                        return Some(MediaAudio { pairs: levels.clone(), path: entry.key.0.clone() });
                    }
                    continue;
                }
            }
            let analyzed = analyze_near_live(&path, size).ok();
            self.audio_cache.insert(c.id, AudioCacheEntry { key: key.clone(), levels: analyzed.clone(), at: Instant::now() });
            if let Some(levels) = analyzed {
                return Some(MediaAudio { pairs: levels, path: key.0 });
            }
        }
        None
    }
}

fn parse_capture_format(input: Option<&str>) -> (u32, u32, u32) {
    let mut width = 1920u32;
    let mut height = 1080u32;
    let mut fps = 25u32;
    if let Some(text) = input {
        if let Some(pos) = text.find("size=") {
            let rest = &text[pos + 5..];
            let nums: Vec<u32> = rest
                .split(|c: char| !c.is_ascii_digit())
                .take_while(|s| !s.is_empty() || true)
                .filter_map(|s| s.parse::<u32>().ok())
                .collect();
            if nums.len() >= 2 && nums[0] >= 16 && nums[1] >= 16 && nums[0] <= 16384 && nums[1] <= 16384 {
                width = nums[0];
                height = nums[1];
            }
        }
        if let Some(pos) = text.find("rate=") {
            let rest = &text[pos + 5..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(v) = digits.parse::<u32>() {
                if (1..=240).contains(&v) {
                    fps = v;
                }
            }
        }
    }
    (width, height, fps)
}

fn job_count(engine: &CaptureEngine, cid: u32, state: ChannelState) -> usize {
    engine.jobs.iter().filter(|j| j.channel_id == cid && j.state == state).count()
}

fn output_info(engine: &CaptureEngine, c: &Channel, index: usize, override_location: &str) -> Value {
    let label = if index == 0 { "Primary Output" } else if index == 1 { "Secondary Output" } else { "Tertiary Output" };
    let wf_out = engine
        .workflows
        .iter()
        .find(|w| w.name == c.name)
        .and_then(|w| w.outputs.get(index))
        .cloned();
    match (wf_out, override_location.is_empty()) {
        (Some(o), _) => {
            let location = if override_location.is_empty() { o.location.clone() } else { override_location.to_string() };
            let text = if location.is_empty() {
                format!("{} {} {}", o.kind, o.name, o.template)
            } else {
                format!("{} · {} {}", location, o.kind, o.name)
            };
            let output_template = o.template_id.and_then(|id| engine.console.output_template(id));
            json!({
                "name": o.name, "kind": o.kind, "template": o.template,
                "location": location, "text": text.trim().to_string(), "configured": true,
                "config_name": o.config_name, "container": o.container,
                "video_codec": o.video_codec, "audio_codec": o.audio_codec,
                "template_id": o.template_id,
                "output_template": output_template.map(|t| t.to_json()),
                "mimir": o.mimir.as_ref().map(|m| m.to_json()),
                "srt": o.srt.as_ref().map(|s| s.to_json()),
            })
        }
        (None, false) => json!({
            "name": if index == 0 { "Primary" } else if index == 1 { "Secondary" } else { "Tertiary" },
            "kind": "File", "template": "", "location": override_location,
            "text": format!("{label}: {override_location}"), "configured": true,
        }),
        (None, true) => json!({
            "name": if index == 0 { "Primary" } else if index == 1 { "Secondary" } else { "Tertiary" },
            "kind": "", "template": "", "location": "", "text": "Not configured", "configured": false,
        }),
    }
}

/// Build the `GET /api/channels/{id}/preview` payload from real engine state + worker snapshot.
pub fn preview_json(
    engine: &CaptureEngine,
    c: &Channel,
    now_epoch: f64,
    worker: Option<Value>,
    media: Option<&MediaAudio>,
) -> Value {
    let opts = engine.console.options(c.id);
    let active_job = engine
        .jobs
        .iter()
        .rev()
        .find(|j| j.channel_id == c.id && matches!(j.state, ChannelState::Recording | ChannelState::Pending));
    let primary_override = active_job
        .and_then(|j| j.primary_output.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| opts.primary_output.clone());
    let secondary_override = active_job
        .and_then(|j| j.secondary_output.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| opts.secondary_output.clone());
    let (width, height, fps) = parse_capture_format(c.capture_input.as_deref());
    let source_upper = c.source.to_uppercase();
    let st2110 = source_upper.contains("2110");
    let bit_depth = if st2110 || source_upper.contains("SDI") { 10 } else { 8 };
    let encoder = worker
        .as_ref()
        .and_then(|w| w.get("encoder"))
        .and_then(Value::as_str)
        .unwrap_or("mpeg2video")
        .to_string();
    let worker_running = worker
        .as_ref()
        .and_then(|w| w.get("running"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let now_ms = (now_epoch.max(0.0) * 1000.0) as u64;
    let zeros = || vec![(0u64, 0u64); AUDIO_PAIRS as usize];
    let (base_pairs, audio_source, media_path) = match media {
        Some(m) => {
            let mut pairs = m.pairs.clone();
            pairs.resize(AUDIO_PAIRS as usize, (0, 0));
            let pairs = if opts.audio_muted { zeros() } else { pairs };
            (pairs, "media", Some(m.path.clone()))
        }
        None => {
            let pairs = if opts.audio_muted {
                zeros()
            } else {
                generated_pair_levels(c.state, opts.audio_pair, c.id, now_ms)
            };
            (pairs, "generated", None)
        }
    };
    let levels = audio_levels_json(&base_pairs, opts.audio_pair);
    let tc = timecode_for(opts.timecode_source, c.id, now_epoch);
    let source_files: Vec<Value> = opts
        .variables
        .iter()
        .filter(|(k, v)| k.to_ascii_lowercase().contains("source") && !v.trim().is_empty())
        .map(|(k, v)| json!({"name": k, "value": v}))
        .collect();
    let st_state = if c.state == ChannelState::Failed { "failure" } else { "live" };
    let wf = engine.workflows.iter().find(|w| w.name == c.name);
    let burn_in_plan = wf.map(|w| crate::burn_in::plan_json(&w.burn_in, false, "metadata-only (preview has no media input)"));
    let burn_in_settings = wf.map(|w| w.burn_in.to_json());
    let slate = format!(
        "/api/channels/{}/slate.svg?v={}-{}",
        c.id,
        c.state.as_str(),
        c.source.replace(' ', "%20")
    );
    json!({
        "channel_id": c.id,
        "workflow_name": c.name,
        "name": c.name,
        "source": c.source,
        "trigger": c.trigger.as_str(),
        "state": c.state.as_str(),
        "state_word": state_word(c),
        "timecode": tc,
        "timecode_source": opts.timecode_source.as_str(),
        "timecode_valid": opts.timecode_source != TimecodeSource::None,
        "gang": opts.gang,
        "gang_eligible": gang_eligible(c.trigger),
        "queued_jobs": job_count(engine, c.id, ChannelState::Queued),
        "failed_jobs": job_count(engine, c.id, ChannelState::Failed),
        "disable_cue": opts.disable_cue,
        "labels": opts.labels,
        "variables": opts.variables,
        "source_files": source_files,
        "outputs": {
            "primary": output_info(engine, c, 0, &primary_override),
            "secondary": output_info(engine, c, 1, &secondary_override),
            "tertiary": output_info(engine, c, 2, ""),
        },
        "audio": {
            "pairs": AUDIO_PAIRS,
            "active_pair": opts.audio_pair,
            "muted": opts.audio_muted,
            "source": audio_source,
            "media_path": media_path,
            "levels": levels,
            "sample_rate": 48000,
            "channels": 16,
            "codec": "mp2",
        },
        "video": {
            "width": width,
            "height": height,
            "resolution": format!("{width}x{height}"),
            "frame_rate": fps,
            "bit_depth": bit_depth,
            "format": format!("{fps}p"),
            "codec": encoder,
            "captions": if source_upper.contains("SDI") { "CEA-608/708" } else { "None" },
            "color_space": "Rec.709",
        },
        "burn_in": burn_in_settings,
        "burn_in_plan": burn_in_plan,
        "preview": {
            "thumbnail_url": slate,
            "slate_url": slate,
            "live": c.state == ChannelState::Recording && worker_running,
            "degraded": false,
            "worker": worker.unwrap_or(Value::Null),
        },
        "st2110": {
            "applicable": st2110,
            "primary": if st2110 { st_state } else { "n/a" },
            "secondary": if st2110 { st_state } else { "n/a" },
        },
    })
}

/* ------------------------------------------------------------------ *
 * Tape Capture: tapes, clips, stitch order, CSV EDL                     *
 * ------------------------------------------------------------------ */

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tape {
    pub id: u32,
    pub name: String,
    pub trashed: bool,
}

impl Tape {
    pub fn to_json(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "trashed": self.trashed })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub id: u32,
    pub tape_id: Option<u32>,
    pub name: String,
    pub mark_in: Option<String>,
    pub mark_out: Option<String>,
    pub duration_secs: Option<u64>,
    pub duration_locked: bool,
    pub metadata: BTreeMap<String, String>,
    pub log: BTreeMap<String, String>,
    pub order: u32,
    pub trashed: bool,
    pub captured: bool,
    pub thumbnail: bool,
    pub output_location: Option<String>,
}

impl Clip {
    pub fn to_json(&self, tape_name: Option<&str>) -> Value {
        json!({
            "id": self.id,
            "tape_id": self.tape_id,
            "tape_name": tape_name,
            "name": self.name,
            "mark_in": self.mark_in,
            "mark_out": self.mark_out,
            "duration_secs": self.duration_secs,
            "duration_locked": self.duration_locked,
            "metadata": self.metadata,
            "log": self.log,
            "order": self.order,
            "trashed": self.trashed,
            "captured": self.captured,
            "thumbnail": self.thumbnail,
            "output_location": self.output_location,
        })
    }
}

pub fn validate_tape_name(name: &str) -> Result<String, String> {
    let t = name.trim();
    if t.is_empty() {
        return Err("tape name is required".into());
    }
    if t.chars().count() > 120 {
        return Err("tape name must be at most 120 characters".into());
    }
    if t.chars().any(|c| c.is_control()) {
        return Err("tape name must not contain control characters".into());
    }
    Ok(t.to_string())
}

pub fn validate_clip_name(name: &str) -> Result<String, String> {
    let t = name.trim();
    if t.is_empty() {
        return Err("clip name is required".into());
    }
    if t.chars().count() > 200 {
        return Err("clip name must be at most 200 characters".into());
    }
    if t.chars().any(|c| c.is_control()) {
        return Err("clip name must not contain control characters".into());
    }
    Ok(t.to_string())
}

fn parse_tc_field(v: &Value, key: &str) -> Result<Option<String>, String> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) => {
            if s.trim().is_empty() {
                Ok(None)
            } else {
                parse_timecode_loose(s).map(Some)
            }
        }
        _ => Err(format!("{key} must be a timecode string HH:MM:SS:FF or null")),
    }
}

fn parse_optional_tape_ref(v: &Value) -> Result<Option<u32>, String> {
    match v {
        Value::Null => Ok(None),
        Value::Number(n) => n
            .as_u64()
            .and_then(|x| u32::try_from(x).ok())
            .map(Some)
            .ok_or_else(|| "tape_id must be a positive integer or null".to_string()),
        _ => Err("tape_id must be a positive integer or null".into()),
    }
}

/// Result of applying a clip timing request.
struct ClipTiming {
    mark_in: Option<String>,
    mark_out: Option<String>,
    duration_secs: Option<u64>,
    duration_locked: bool,
}

#[allow(clippy::too_many_arguments)]
fn resolve_clip_timing(
    existing: Option<&Clip>,
    mark_in_patch: Option<Option<String>>,
    mark_out_patch: Option<Option<String>>,
    duration_patch: Option<Option<u64>>,
    locked_patch: Option<bool>,
) -> Result<ClipTiming, String> {
    let cur_in = existing.and_then(|c| c.mark_in.clone());
    let cur_out = existing.and_then(|c| c.mark_out.clone());
    let cur_dur = existing.and_then(|c| c.duration_secs);
    let cur_locked = existing.map(|c| c.duration_locked).unwrap_or(false);
    let mut mark_in = match &mark_in_patch {
        Some(v) => v.clone(),
        None => cur_in.clone(),
    };
    let mut mark_out = match &mark_out_patch {
        Some(v) => v.clone(),
        None => cur_out.clone(),
    };
    let mut duration = cur_dur;
    let locked = locked_patch.unwrap_or(cur_locked);
    let in_changed = mark_in_patch.is_some();
    let out_changed = mark_out_patch.is_some();
    match duration_patch {
        Some(Some(d)) => {
            if d == 0 {
                return Err("duration_secs must be a positive integer".into());
            }
            if let Some(in_tc) = &mark_in {
                mark_out = Some(add_seconds_to_timecode(in_tc, d)?);
            } else if mark_out.is_none() {
                return Err("mark_in is required when duration_secs is set without mark_out".into());
            }
            duration = Some(d);
        }
        Some(None) => {
            duration = match (&mark_in, &mark_out) {
                (Some(i), Some(o)) => Some(timecode_span_secs(i, o)?),
                _ => None,
            };
        }
        None => {
            if in_changed && !out_changed && locked {
                let keep = cur_dur.or_else(|| match (&cur_in, &cur_out) {
                    (Some(i), Some(o)) => timecode_span_secs(i, o).ok(),
                    _ => None,
                });
                if let (Some(i), Some(d)) = (mark_in.as_ref(), keep) {
                    mark_out = Some(add_seconds_to_timecode(i, d)?);
                    duration = Some(d);
                } else if let (Some(i), Some(o)) = (&mark_in, &mark_out) {
                    duration = Some(timecode_span_secs(i, o)?);
                }
            } else if in_changed || out_changed {
                duration = match (&mark_in, &mark_out) {
                    (Some(i), Some(o)) => Some(timecode_span_secs(i, o)?),
                    _ => None,
                };
            }
        }
    }
    if let (Some(i), Some(o)) = (&mark_in, &mark_out) {
        if parse_timecode(i)? == parse_timecode(o)? {
            return Err("mark_out must differ from mark_in".into());
        }
    }
    if mark_in.is_none() && mark_out.is_none() && duration.is_none() {
        // A clip with no timing is allowed only when both mark fields are absent.
        if duration_patch.is_some() {
            return Err("duration_secs requires mark_in".into());
        }
    }
    let _ = &mut mark_in;
    Ok(ClipTiming { mark_in, mark_out, duration_secs: duration, duration_locked: locked })
}

/// Console domain state kept in `CaptureEngine::console`.
#[derive(Clone, Debug, Default)]
pub struct ConsoleState {
    pub channel_options: BTreeMap<u32, ChannelOptions>,
    pub resource_report: Option<ResourceReport>,
    pub tapes: Vec<Tape>,
    pub clips: Vec<Clip>,
    pub tape_timecode_override: Option<String>,
    pub tape_runs: Vec<TapeCaptureRun>,
    pub output_templates: Vec<OutputTemplate>,
    pub group_probes: BTreeMap<u32, GroupProbe>,
    pub discontinuity_sessions: BTreeMap<u32, DiscontinuitySession>,
    next_tape_id: u32,
    next_clip_id: u32,
    next_run_id: u64,
    next_template_id: u32,
    audio_cache: BTreeMap<u32, AudioCacheEntry>,
}

impl ConsoleState {
    pub fn output_template(&self, id: u32) -> Option<&OutputTemplate> {
        self.output_templates.iter().find(|t| t.id == id)
    }

    pub fn add_output_template(&mut self, v: &Value) -> Result<OutputTemplate, String> {
        self.next_template_id += 1;
        let id = self.next_template_id;
        let t = OutputTemplate::parse(v, id)?;
        if self.output_templates.iter().any(|x| x.name.eq_ignore_ascii_case(&t.name)) {
            self.next_template_id -= 1;
            return Err(format!("output template '{}' already exists", t.name));
        }
        self.output_templates.push(t.clone());
        Ok(t)
    }

    pub fn update_output_template(&mut self, id: u32, v: &Value) -> Result<OutputTemplate, String> {
        let pos = self.output_templates.iter().position(|t| t.id == id).ok_or_else(|| "output template not found".to_string())?;
        let mut next = self.output_templates[pos].clone();
        next.apply_patch(v)?;
        if self.output_templates.iter().any(|t| t.id != id && t.name.eq_ignore_ascii_case(&next.name)) {
            return Err(format!("output template '{}' already exists", next.name));
        }
        self.output_templates[pos] = next.clone();
        Ok(next)
    }

    pub fn delete_output_template(&mut self, id: u32) -> Option<OutputTemplate> {
        let pos = self.output_templates.iter().position(|t| t.id == id)?;
        Some(self.output_templates.remove(pos))
    }

    pub fn discontinuity_session(&self, channel_id: u32) -> Option<&DiscontinuitySession> {
        self.discontinuity_sessions.get(&channel_id)
    }

    /// Start a fresh per-channel discontinuity splitting session for a capture run.
    pub fn reset_discontinuity_session(
        &mut self,
        channel_id: u32,
        job_id: Option<u64>,
        base_output: &str,
        whole_tape: bool,
    ) -> &mut DiscontinuitySession {
        self.discontinuity_sessions.insert(
            channel_id,
            DiscontinuitySession {
                channel_id,
                job_id,
                base_output: base_output.to_string(),
                current_path: base_output.to_string(),
                current_part: 1,
                parts: Vec::new(),
                whole_tape,
                events: 0,
                splits: 0,
                aborted: 0,
                ignored: 0,
                cooldown_ignored: 0,
                last_discontinuity_epoch: None,
                status: "recording".to_string(),
            },
        );
        self.discontinuity_sessions.get_mut(&channel_id).unwrap()
    }

    /// Return the active session, resetting it if absent or if a previous session ended.
    pub fn ensure_discontinuity_session(
        &mut self,
        channel_id: u32,
        job_id: Option<u64>,
        base_output: &str,
        whole_tape: bool,
    ) -> &mut DiscontinuitySession {
        let reset = match self.discontinuity_sessions.get(&channel_id) {
            None => true,
            Some(s) => s.status == "aborted" || s.status == "stopped" || s.base_output != base_output,
        };
        if reset {
            self.reset_discontinuity_session(channel_id, job_id, base_output, whole_tape)
        } else {
            let s = self.discontinuity_sessions.get_mut(&channel_id).unwrap();
            if job_id.is_some() {
                s.job_id = job_id;
            }
            s
        }
    }

    /// Persisted console snapshot (tapes/clips/runs/templates/options/probes).
    pub fn snapshot_json(&self) -> Value {
        let clips: Vec<Value> = self.clips.iter().map(|c| c.to_json(None)).collect();
        let runs: Vec<Value> = self.tape_runs.iter().map(|r| r.to_json()).collect();
        let templates: Vec<Value> = self.output_templates.iter().map(|t| t.to_json()).collect();
        let mut options = serde_json::Map::new();
        for (cid, opts) in &self.channel_options {
            options.insert(cid.to_string(), opts.to_json());
        }
        let mut probes = serde_json::Map::new();
        for (gid, probe) in &self.group_probes {
            probes.insert(gid.to_string(), probe.to_json());
        }
        let mut splits = serde_json::Map::new();
        for (cid, session) in &self.discontinuity_sessions {
            splits.insert(cid.to_string(), session.to_json());
        }
        json!({
            "tapes": self.tapes.iter().map(|t| t.to_json()).collect::<Vec<_>>(),
            "clips": clips,
            "tape_runs": runs,
            "tape_timecode_override": self.tape_timecode_override,
            "output_templates": templates,
            "channel_options": options,
            "group_probes": probes,
            "discontinuity_sessions": splits,
            "next_tape_id": self.next_tape_id,
            "next_clip_id": self.next_clip_id,
            "next_run_id": self.next_run_id,
            "next_template_id": self.next_template_id,
        })
    }

    /// Restore a snapshot produced by `snapshot_json` atomically (a malformed snapshot leaves
    /// the current state unchanged).
    pub fn restore_snapshot(&mut self, v: &Value) -> Result<(), String> {
        let o = v.as_object().ok_or_else(|| "console snapshot must be a JSON object".to_string())?;
        let mut next = ConsoleState::default();
        let arr = |key: &str| -> Result<Vec<Value>, String> {
            match o.get(key) {
                None | Some(Value::Null) => Ok(Vec::new()),
                Some(Value::Array(a)) => Ok(a.clone()),
                Some(_) => Err(format!("console snapshot {key} must be an array")),
            }
        };
        let u32_field = |obj: &serde_json::Map<String, Value>, key: &str| -> Result<u32, String> {
            obj.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| format!("console snapshot missing/invalid integer '{key}'"))
        };
        for t in arr("tapes")? {
            let to = t.as_object().ok_or_else(|| "console snapshot tape must be an object".to_string())?;
            let id = u32_field(to, "id")?;
            let name = to.get("name").and_then(Value::as_str).ok_or_else(|| "console snapshot tape name required".to_string())?.to_string();
            let trashed = to.get("trashed").and_then(Value::as_bool).unwrap_or(false);
            next.tapes.push(Tape { id, name, trashed });
            next.next_tape_id = next.next_tape_id.max(id);
        }
        for c in arr("clips")? {
            let co = c.as_object().ok_or_else(|| "console snapshot clip must be an object".to_string())?;
            let id = u32_field(co, "id")?;
            let tape_id = match co.get("tape_id") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(|| "console snapshot clip tape_id invalid".to_string())?),
            };
            let name = co.get("name").and_then(Value::as_str).ok_or_else(|| "console snapshot clip name required".to_string())?.to_string();
            let mark_in = co.get("mark_in").and_then(Value::as_str).map(str::to_string);
            let mark_out = co.get("mark_out").and_then(Value::as_str).map(str::to_string);
            let duration_secs = co.get("duration_secs").and_then(Value::as_u64);
            let duration_locked = co.get("duration_locked").and_then(Value::as_bool).unwrap_or(false);
            let metadata = match co.get("metadata") {
                Some(Value::Object(m)) => {
                    let mut out = BTreeMap::new();
                    for (k, v) in m {
                        if let Some(s) = v.as_str() { out.insert(k.clone(), s.to_string()); }
                    }
                    out
                }
                _ => BTreeMap::new(),
            };
            let log = match co.get("log") {
                Some(Value::Object(m)) => {
                    let mut out = BTreeMap::new();
                    for (k, v) in m {
                        if let Some(s) = v.as_str() { out.insert(k.clone(), s.to_string()); }
                    }
                    out
                }
                _ => BTreeMap::new(),
            };
            let order = co.get("order").and_then(Value::as_u64).unwrap_or(0) as u32;
            let trashed = co.get("trashed").and_then(Value::as_bool).unwrap_or(false);
            let captured = co.get("captured").and_then(Value::as_bool).unwrap_or(false);
            let thumbnail = co.get("thumbnail").and_then(Value::as_bool).unwrap_or(false);
            let output_location = co.get("output_location").and_then(Value::as_str).map(str::to_string);
            next.clips.push(Clip {
                id, tape_id, name, mark_in, mark_out, duration_secs, duration_locked, metadata, log,
                order, trashed, captured, thumbnail, output_location,
            });
            next.next_clip_id = next.next_clip_id.max(id);
        }
        for r in arr("tape_runs")? {
            let ro = r.as_object().ok_or_else(|| "console snapshot run must be an object".to_string())?;
            let id = ro.get("id").and_then(Value::as_u64).ok_or_else(|| "console snapshot run id required".to_string())?;
            let workflow_id = u32_field(ro, "workflow_id")?;
            let channel_id = u32_field(ro, "channel_id")?;
            let job_id = ro.get("job_id").and_then(Value::as_u64).ok_or_else(|| "console snapshot run job_id required".to_string())?;
            let base_name = ro.get("base_name").and_then(Value::as_str).unwrap_or("").to_string();
            let output_location = ro.get("output_location").and_then(Value::as_str).map(str::to_string);
            let mut stages = Vec::new();
            if let Some(arr) = ro.get("stages").and_then(Value::as_array) {
                for st in arr {
                    let so = st.as_object().ok_or_else(|| "console snapshot run stage must be an object".to_string())?;
                    let tape_id = u32_field(so, "tape_id")?;
                    let tape_name = so.get("tape_name").and_then(Value::as_str).unwrap_or("").to_string();
                    let clip_ids: Vec<u32> = so.get("clip_ids").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_u64().and_then(|n| u32::try_from(n).ok())).collect()).unwrap_or_default();
                    let status = so.get("status").and_then(Value::as_str).unwrap_or("pending").to_string();
                    stages.push(TapeCaptureStage { tape_id, tape_name, clip_ids, status });
                }
            }
            let current = ro.get("current").and_then(Value::as_u64).unwrap_or(0) as usize;
            let status = ro.get("status").and_then(Value::as_str).unwrap_or("recording").to_string();
            let resumes = ro.get("resumes").and_then(Value::as_u64).unwrap_or(0) as u32;
            next.tape_runs.push(TapeCaptureRun { id, workflow_id, channel_id, job_id, base_name, output_location, stages, current, status, resumes });
            next.next_run_id = next.next_run_id.max(id);
        }
        next.tape_timecode_override = o.get("tape_timecode_override").and_then(Value::as_str).map(str::to_string);
        for t in arr("output_templates")? {
            let to = t.as_object().ok_or_else(|| "console snapshot output template must be an object".to_string())?;
            let id = u32_field(to, "id")?;
            let mut parsed = OutputTemplate::parse(&Value::Object({
                let mut m = to.clone();
                m.remove("id");
                m
            }), id)?;
            parsed.id = id;
            next.output_templates.push(parsed);
            next.next_template_id = next.next_template_id.max(id);
        }
        if let Some(Value::Object(map)) = o.get("channel_options") {
            for (cid, opts) in map {
                if let Ok(id) = cid.parse::<u32>() {
                    let mut options = ChannelOptions::default();
                    if let Err(e) = options.apply_patch(opts) {
                        return Err(format!("console snapshot channel_options.{cid}: {e}"));
                    }
                    next.channel_options.insert(id, options);
                }
            }
        }
        if let Some(Value::Object(map)) = o.get("group_probes") {
            for (gid, pv) in map {
                if let (Ok(id), Some(po)) = (gid.parse::<u32>(), pv.as_object()) {
                    let probe = GroupProbe {
                        reachable: po.get("reachable").and_then(Value::as_bool).unwrap_or(false),
                        status: po.get("status").and_then(Value::as_str).unwrap_or("offline").to_string(),
                        latency_ms: po.get("latency_ms").and_then(Value::as_u64),
                        error: po.get("error").and_then(Value::as_str).map(str::to_string),
                        target: po.get("target").and_then(Value::as_str).unwrap_or("").to_string(),
                        port: po.get("port").and_then(Value::as_u64).unwrap_or(0) as u16,
                        method: po.get("method").and_then(Value::as_str).unwrap_or("tcp").to_string(),
                        mode: po.get("mode").and_then(Value::as_str).unwrap_or("auto").to_string(),
                        fallback: po.get("fallback").and_then(Value::as_bool).unwrap_or(false),
                        http_status: po.get("http_status").and_then(Value::as_u64).map(|n| n as u16),
                        probed_at_epoch: po.get("probed_at_epoch").and_then(Value::as_u64).unwrap_or(0),
                    };
                    next.group_probes.insert(id, probe);
                }
            }
        }
        if let Some(Value::Object(map)) = o.get("discontinuity_sessions") {
            for (cid, sv) in map {
                let (Ok(id), Some(so)) = (cid.parse::<u32>(), sv.as_object()) else { continue };
                let mut parts = Vec::new();
                for p in so.get("parts").and_then(Value::as_array).into_iter().flatten() {
                    let Some(po) = p.as_object() else { continue };
                    parts.push(SplitPart {
                        index: po.get("index").and_then(Value::as_u64).unwrap_or(1) as u32,
                        path: po.get("path").and_then(Value::as_str).unwrap_or("").to_string(),
                        created_at_epoch: po.get("created_at_epoch").and_then(Value::as_u64).unwrap_or(0),
                    });
                }
                let counters = so.get("counters");
                let counter = |key: &str| -> u32 {
                    counters.and_then(|c| c.get(key)).and_then(Value::as_u64)
                        .or_else(|| so.get(key).and_then(Value::as_u64))
                        .unwrap_or(0) as u32
                };
                let base_output = so.get("base_output").and_then(Value::as_str).unwrap_or("").to_string();
                next.discontinuity_sessions.insert(id, DiscontinuitySession {
                    channel_id: id,
                    job_id: so.get("job_id").and_then(Value::as_u64),
                    current_path: so.get("current_path").and_then(Value::as_str).unwrap_or(&base_output).to_string(),
                    base_output,
                    current_part: so.get("current_part").and_then(Value::as_u64).unwrap_or(1) as u32,
                    parts,
                    whole_tape: so.get("whole_tape").and_then(Value::as_bool).unwrap_or(false),
                    events: counter("events"),
                    splits: counter("splits"),
                    aborted: counter("aborted"),
                    ignored: counter("ignored"),
                    cooldown_ignored: counter("cooldown_ignored"),
                    last_discontinuity_epoch: so.get("last_discontinuity_epoch").and_then(Value::as_f64),
                    status: so.get("status").and_then(Value::as_str).unwrap_or("recording").to_string(),
                });
            }
        }
        if let Some(n) = o.get("next_tape_id").and_then(Value::as_u64) { next.next_tape_id = next.next_tape_id.max(n as u32); }
        if let Some(n) = o.get("next_clip_id").and_then(Value::as_u64) { next.next_clip_id = next.next_clip_id.max(n as u32); }
        if let Some(n) = o.get("next_run_id").and_then(Value::as_u64) { next.next_run_id = next.next_run_id.max(n); }
        if let Some(n) = o.get("next_template_id").and_then(Value::as_u64) { next.next_template_id = next.next_template_id.max(n as u32); }
        *self = next;
        Ok(())
    }

    pub fn options(&self, channel_id: u32) -> ChannelOptions {
        self.channel_options.get(&channel_id).cloned().unwrap_or_default()
    }

    pub fn options_mut(&mut self, channel_id: u32) -> &mut ChannelOptions {
        self.channel_options.entry(channel_id).or_default()
    }

    /// Start (stage 0 recording) or record a multi-tape capture run.
    pub fn add_tape_run(
        &mut self,
        workflow_id: u32,
        channel_id: u32,
        job_id: u64,
        base_name: &str,
        output_location: Option<String>,
        stages: Vec<(u32, String, Vec<u32>)>,
    ) -> TapeCaptureRun {
        self.next_run_id += 1;
        let stages: Vec<TapeCaptureStage> = stages
            .into_iter()
            .enumerate()
            .map(|(i, (tape_id, tape_name, clip_ids))| TapeCaptureStage {
                tape_id,
                tape_name,
                clip_ids,
                status: if i == 0 { "recording".into() } else { "pending".into() },
            })
            .collect();
        let run = TapeCaptureRun {
            id: self.next_run_id,
            workflow_id,
            channel_id,
            job_id,
            base_name: base_name.to_string(),
            output_location,
            stages,
            current: 0,
            status: "recording".into(),
            resumes: 0,
        };
        self.tape_runs.push(run.clone());
        run
    }

    pub fn tape_run(&self, id: u64) -> Option<&TapeCaptureRun> {
        self.tape_runs.iter().find(|r| r.id == id)
    }

    pub fn tape_run_mut(&mut self, id: u64) -> Option<&mut TapeCaptureRun> {
        self.tape_runs.iter_mut().find(|r| r.id == id)
    }

    pub fn waiting_tape_run(&self) -> Option<&TapeCaptureRun> {
        self.tape_runs.iter().find(|r| r.status == "waiting_for_tape")
    }

    pub fn active_tape_run(&self) -> Option<&TapeCaptureRun> {
        self.tape_runs.iter().rev().find(|r| r.status == "recording")
    }

    /// Record an operator/host-agent resource report (merges over the previous report).
    pub fn record_resource_report(&mut self, v: &Value, now_epoch: f64) -> Result<(), String> {
        let mut metrics = self.resource_report.as_ref().map(|r| r.metrics.clone()).unwrap_or_default();
        metrics.apply_report(v)?;
        self.resource_report = Some(ResourceReport { metrics, at_epoch: now_epoch });
        Ok(())
    }

    /// Resource warning status for `GET /api/notifications/status`.
    pub fn resource_status(&self, settings: &Settings) -> Value {
        let report = self.resource_report.as_ref();
        let now = crate::workflow::unix_now_secs();
        let metrics: ResourceMetrics = merged_metrics(settings, report, now);
        let warnings = evaluate_resources(&settings.notifications, &metrics);
        json!({
            "enabled": settings.notifications.enabled,
            "file_drive": settings.notifications.file_drive,
            "thresholds": settings.notifications.to_json(),
            "metrics": metrics.to_json(),
            "warnings": warnings.iter().map(|w| w.to_json()).collect::<Vec<_>>(),
            "detected": {
                "disk": metrics.disk_pct.is_some(),
                "cpu": metrics.cpu_pct.is_some(),
                "memory": metrics.memory_pct.is_some(),
                "gpu": metrics.gpu_util_pct.is_some() || metrics.gpu_mem_pct.is_some(),
                "nic": metrics.nic_pct.is_some(),
            },
            "generated_at_epoch": now,
        })
    }

    /* ------------------------------ Tapes ----------------------------- */

    pub fn tape(&self, id: u32) -> Option<&Tape> {
        self.tapes.iter().find(|t| t.id == id)
    }

    pub fn tape_name(&self, id: Option<u32>) -> Option<&str> {
        id.and_then(|id| self.tape(id)).map(|t| t.name.as_str())
    }

    pub fn add_tape(&mut self, name: &str) -> Result<Tape, String> {
        let name = validate_tape_name(name)?;
        if self.tapes.iter().any(|t| t.name == name) {
            return Err(format!("tape '{name}' already exists"));
        }
        self.next_tape_id += 1;
        let tape = Tape { id: self.next_tape_id, name, trashed: false };
        self.tapes.push(tape.clone());
        Ok(tape)
    }

    pub fn find_or_create_tape(&mut self, name: &str) -> Result<(u32, bool), String> {
        let name = validate_tape_name(name)?;
        if let Some(t) = self.tapes.iter_mut().find(|t| t.name == name) {
            t.trashed = false;
            return Ok((t.id, false));
        }
        let tape = self.add_tape(&name)?;
        Ok((tape.id, true))
    }

    pub fn update_tape(&mut self, id: u32, v: &Value) -> Result<Tape, String> {
        let o = v.as_object().ok_or_else(|| "tape update must be a JSON object".to_string())?;
        let mut new_name: Option<String> = None;
        let mut new_trashed: Option<bool> = None;
        for (key, value) in o {
            match key.as_str() {
                "name" => {
                    let raw = value.as_str().ok_or_else(|| "tape name must be a string".to_string())?;
                    new_name = Some(validate_tape_name(raw)?);
                }
                "trashed" => {
                    new_trashed = Some(value.as_bool().ok_or_else(|| "trashed must be a boolean".to_string())?);
                }
                other => return Err(format!("unknown tape field '{other}'")),
            }
        }
        if let Some(name) = &new_name {
            if self.tapes.iter().any(|t| t.id != id && t.name == *name) {
                return Err(format!("tape '{name}' already exists"));
            }
        }
        let tape = self.tapes.iter_mut().find(|t| t.id == id).ok_or_else(|| "tape not found".to_string())?;
        if let Some(name) = new_name {
            tape.name = name;
        }
        if let Some(trashed) = new_trashed {
            tape.trashed = trashed;
        }
        Ok(tape.clone())
    }

    /// Deleting a tape deletes its clips (documented Tapes panel behaviour).
    pub fn delete_tape(&mut self, id: u32) -> Option<Tape> {
        let pos = self.tapes.iter().position(|t| t.id == id)?;
        let tape = self.tapes.remove(pos);
        self.clips.retain(|c| c.tape_id != Some(id));
        Some(tape)
    }

    /* ------------------------------ Clips ----------------------------- */

    pub fn clip(&self, id: u32) -> Option<&Clip> {
        self.clips.iter().find(|c| c.id == id)
    }

    fn next_order(&self, tape_id: Option<u32>) -> u32 {
        self.clips
            .iter()
            .filter(|c| c.tape_id == tape_id)
            .map(|c| c.order + 1)
            .max()
            .unwrap_or(0)
    }

    fn sorted_clips(&self, tape_id: Option<u32>) -> Vec<&Clip> {
        let mut list: Vec<&Clip> = self.clips.iter().filter(|c| tape_id.map_or(true, |t| c.tape_id == Some(t))).collect();
        list.sort_by(|a, b| {
            let ta = a.tape_id.unwrap_or(u32::MAX);
            let tb = b.tape_id.unwrap_or(u32::MAX);
            ta.cmp(&tb).then(a.order.cmp(&b.order)).then(a.id.cmp(&b.id))
        });
        list
    }

    pub fn clips_json(&self, tape_id: Option<u32>) -> Vec<Value> {
        self.sorted_clips(tape_id)
            .into_iter()
            .map(|c| c.to_json(self.tape_name(c.tape_id)))
            .collect()
    }

    /// Create a clip from a JSON body (`name`, optional `tape_id`, `mark_in`, `mark_out`,
    /// `duration_secs`, `duration_locked`, `metadata`, `log`).
    pub fn add_clip_json(&mut self, v: &Value) -> Result<Clip, String> {
        let o = v.as_object().ok_or_else(|| "clip body must be a JSON object".to_string())?;
        let name_raw = o.get("name").and_then(Value::as_str).ok_or_else(|| "clip name is required".to_string())?;
        let name = validate_clip_name(name_raw)?;
        let tape_id = match o.get("tape_id") {
            None => None,
            Some(v) => parse_optional_tape_ref(v)?,
        };
        if let Some(tid) = tape_id {
            if self.tape(tid).is_none() {
                return Err("tape not found".into());
            }
        }
        let mark_in = match o.get("mark_in") {
            None => None,
            Some(v) => parse_tc_field(v, "mark_in")?,
        };
        let mark_out = match o.get("mark_out") {
            None => None,
            Some(v) => parse_tc_field(v, "mark_out")?,
        };
        let duration_patch = match o.get("duration_secs") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(v) => match v.as_u64() {
                Some(n) if n > 0 => Some(Some(n)),
                _ => return Err("duration_secs must be a positive integer".into()),
            },
        };
        let duration_locked = match o.get("duration_locked") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err("duration_locked must be a boolean".into()),
        };
        for key in o.keys() {
            if !["name", "tape_id", "mark_in", "mark_out", "duration_secs", "duration_locked", "metadata", "log"].contains(&key.as_str()) {
                return Err(format!("unknown clip field '{key}'"));
            }
        }
        let timing = resolve_clip_timing(None, mark_in.map(Some), mark_out.map(Some), duration_patch, Some(duration_locked))?;
        let metadata = match o.get("metadata") {
            None | Some(Value::Null) => BTreeMap::new(),
            Some(v) => parse_string_map(v, "metadata")?,
        };
        let log = match o.get("log") {
            None | Some(Value::Null) => BTreeMap::new(),
            Some(v) => parse_string_map(v, "log")?,
        };
        self.insert_clip(tape_id, name, timing, metadata, log)
    }

    fn insert_clip(
        &mut self,
        tape_id: Option<u32>,
        name: String,
        timing: ClipTiming,
        metadata: BTreeMap<String, String>,
        log: BTreeMap<String, String>,
    ) -> Result<Clip, String> {
        self.next_clip_id += 1;
        let order = self.next_order(tape_id);
        let clip = Clip {
            id: self.next_clip_id,
            tape_id,
            name,
            mark_in: timing.mark_in,
            mark_out: timing.mark_out,
            duration_secs: timing.duration_secs,
            duration_locked: timing.duration_locked,
            metadata,
            log,
            order,
            trashed: false,
            captured: false,
            thumbnail: false,
            output_location: None,
        };
        self.clips.push(clip.clone());
        Ok(clip)
    }

    /// Apply a partial clip update. Supported fields: `name`, `tape_id`, `mark_in`, `mark_out`,
    /// `duration_secs`, `duration_locked`, `metadata`, `log`, `trashed`, `thumbnail`,
    /// `output_location`.
    pub fn update_clip_json(&mut self, id: u32, v: &Value) -> Result<Clip, String> {
        let o = v.as_object().ok_or_else(|| "clip update must be a JSON object".to_string())?;
        let existing = self.clip(id).cloned().ok_or_else(|| "clip not found".to_string())?;
        for key in o.keys() {
            if ![
                "name", "tape_id", "mark_in", "mark_out", "duration_secs", "duration_locked",
                "metadata", "log", "trashed", "thumbnail", "output_location",
            ]
            .contains(&key.as_str())
            {
                return Err(format!("unknown clip field '{key}'"));
            }
        }
        let name = match o.get("name") {
            None => existing.name.clone(),
            Some(Value::String(s)) => validate_clip_name(s)?,
            Some(_) => return Err("clip name must be a string".into()),
        };
        let tape_id = match o.get("tape_id") {
            None => existing.tape_id,
            Some(v) => parse_optional_tape_ref(v)?,
        };
        if let Some(tid) = tape_id {
            if self.tape(tid).is_none() {
                return Err("tape not found".into());
            }
        }
        let mark_in = match o.get("mark_in") {
            None => None,
            Some(v) => Some(parse_tc_field(v, "mark_in")?),
        };
        let mark_out = match o.get("mark_out") {
            None => None,
            Some(v) => Some(parse_tc_field(v, "mark_out")?),
        };
        let duration_patch = match o.get("duration_secs") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(v) => match v.as_u64() {
                Some(n) if n > 0 => Some(Some(n)),
                _ => return Err("duration_secs must be a positive integer".into()),
            },
        };
        let locked = match o.get("duration_locked") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            Some(_) => return Err("duration_locked must be a boolean".into()),
        };
        let timing = resolve_clip_timing(Some(&existing), mark_in, mark_out, duration_patch, locked)?;
        let metadata = match o.get("metadata") {
            None => existing.metadata.clone(),
            Some(Value::Null) => BTreeMap::new(),
            Some(v) => parse_string_map(v, "metadata")?,
        };
        let log = match o.get("log") {
            None => existing.log.clone(),
            Some(Value::Null) => BTreeMap::new(),
            Some(v) => parse_string_map(v, "log")?,
        };
        let trashed = match o.get("trashed") {
            None => existing.trashed,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err("trashed must be a boolean".into()),
        };
        let thumbnail = match o.get("thumbnail") {
            None => existing.thumbnail,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err("thumbnail must be a boolean".into()),
        };
        let output_location = match o.get("output_location") {
            None => existing.output_location.clone(),
            Some(Value::Null) => None,
            Some(Value::String(s)) => {
                let t = s.trim();
                if t.is_empty() { None } else { Some(t.to_string()) }
            }
            Some(_) => return Err("output_location must be a string or null".into()),
        };
        let order = if tape_id != existing.tape_id { self.next_order(tape_id) } else { existing.order };
        let clip = self.clips.iter_mut().find(|c| c.id == id).unwrap();
        clip.tape_id = tape_id;
        clip.name = name;
        clip.mark_in = timing.mark_in;
        clip.mark_out = timing.mark_out;
        clip.duration_secs = timing.duration_secs;
        clip.duration_locked = timing.duration_locked;
        clip.metadata = metadata;
        clip.log = log;
        clip.trashed = trashed;
        clip.thumbnail = thumbnail;
        clip.output_location = output_location;
        clip.order = order;
        Ok(clip.clone())
    }

    pub fn delete_clip(&mut self, id: u32) -> Option<Clip> {
        let pos = self.clips.iter().position(|c| c.id == id)?;
        Some(self.clips.remove(pos))
    }

    /// Set the clip stitch order. All ids must exist and be unique; when `tape_id` is given
    /// every listed clip must belong to that tape. Unlisted clips on the tape follow after.
    pub fn set_clip_order(&mut self, clip_ids: &[u32], tape_id: Option<u32>) -> Result<Vec<Clip>, String> {
        if clip_ids.is_empty() {
            return Err("clip_ids must contain at least one clip id".into());
        }
        if let Some(tid) = tape_id {
            if self.tape(tid).is_none() {
                return Err("tape not found".into());
            }
        }
        let mut seen = Vec::new();
        for id in clip_ids {
            if seen.contains(id) {
                return Err(format!("duplicate clip id {id} in order"));
            }
            seen.push(*id);
            let clip = self.clip(*id).ok_or_else(|| format!("clip {id} not found"))?;
            if let Some(tid) = tape_id {
                if clip.tape_id != Some(tid) {
                    return Err(format!("clip {id} is not on tape {tid}"));
                }
            }
        }
        for (i, id) in clip_ids.iter().enumerate() {
            if let Some(clip) = self.clips.iter_mut().find(|c| c.id == *id) {
                clip.order = i as u32;
            }
        }
        if let Some(tid) = tape_id {
            let mut rest: Vec<u32> = self
                .clips
                .iter()
                .filter(|c| c.tape_id == Some(tid) && !seen.contains(&c.id))
                .map(|c| c.id)
                .collect();
            rest.sort();
            for (i, id) in rest.iter().enumerate() {
                if let Some(clip) = self.clips.iter_mut().find(|c| c.id == *id) {
                    clip.order = 1000 + i as u32;
                }
            }
        }
        Ok(clip_ids.iter().filter_map(|id| self.clip(*id).cloned()).collect())
    }

    /// Set the Clip Stitch Order timecode override (`HH:MM:SS:FF` or drop-frame `HH:MM:SS;FF`).
    pub fn set_timecode_override(&mut self, v: &Value) -> Result<(), String> {
        match v {
            Value::Null => {
                self.tape_timecode_override = None;
                Ok(())
            }
            Value::String(s) => {
                let t = s.trim();
                if t.is_empty() {
                    self.tape_timecode_override = None;
                    return Ok(());
                }
                parse_timecode_loose(t)?;
                self.tape_timecode_override = Some(t.to_string());
                Ok(())
            }
            _ => Err("timecode_override must be a timecode string or null".into()),
        }
    }

    pub fn timecode_override_text(&self) -> String {
        self.tape_timecode_override
            .clone()
            .unwrap_or_else(|| DEFAULT_STITCH_TIMECODE.to_string())
    }

    /* ------------------------------- EDL ------------------------------ */

    pub fn edl_csv(&self, tape_id: Option<u32>) -> String {
        let mut out = String::from("Tape Name,Clip Name,Mark In,Mark Out\r\n");
        for clip in self.sorted_clips(tape_id) {
            if clip.trashed {
                continue;
            }
            let tape = match clip.tape_id.and_then(|id| self.tape(id)) {
                Some(t) if !t.trashed => t.name.clone(),
                Some(_) => continue,
                None => String::new(),
            };
            if tape_id.is_none() && clip.tape_id.is_none() {
                // Clips without a tape are exported with an empty Tape Name.
            }
            out.push_str(&csv_escape(&tape));
            out.push(',');
            out.push_str(&csv_escape(&clip.name));
            out.push(',');
            out.push_str(&csv_escape(clip.mark_in.as_deref().unwrap_or("")));
            out.push(',');
            out.push_str(&csv_escape(clip.mark_out.as_deref().unwrap_or("")));
            out.push_str("\r\n");
        }
        out
    }
}

/// Sanitize an export file name: `[workflowname].csv` (default `tape.csv`).
pub fn edl_filename(workflow: Option<&str>) -> String {
    let base: String = workflow
        .unwrap_or("")
        .trim()
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { '_' } else { c })
        .collect();
    let base = base.trim().trim_matches('.');
    if base.is_empty() { "tape.csv".to_string() } else { format!("{base}.csv") }
}

pub fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Parse one CSV line (RFC 4180 quoting).
pub fn parse_csv_line(line: &str) -> Result<Vec<String>, String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;
    let mut quote_closed = false;
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                    quote_closed = true;
                }
            } else {
                cur.push(c);
            }
        } else if c == ',' {
            fields.push(std::mem::take(&mut cur));
            quote_closed = false;
        } else if c == '"' && cur.is_empty() && !quote_closed {
            in_quotes = true;
        } else {
            cur.push(c);
        }
    }
    if in_quotes {
        return Err("unterminated quoted field".into());
    }
    fields.push(cur);
    Ok(fields)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdlRow {
    pub tape_name: String,
    pub clip_name: String,
    pub mark_in: String,
    pub mark_out: String,
}

/// Parse an exported EDL CSV (`Tape Name, Clip Name, Mark In, Mark Out`). The header row is
/// optional; blank lines are skipped; non-empty timecodes must be valid.
pub fn parse_edl_csv(csv: &str) -> Result<Vec<EdlRow>, String> {
    let text = csv.trim_start_matches('\u{feff}');
    let mut rows = Vec::new();
    let mut first = true;
    for (idx, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let fields = parse_csv_line(line).map_err(|e| format!("line {}: {e}", idx + 1))?;
        if first {
            first = false;
            if fields.len() >= 1 && fields[0].trim().eq_ignore_ascii_case("tape name") {
                continue;
            }
        }
        if fields.len() != 4 {
            return Err(format!("line {}: expected 4 columns (Tape Name, Clip Name, Mark In, Mark Out)", idx + 1));
        }
        let tape_name = validate_tape_name(&fields[0]).map_err(|e| format!("line {}: {e}", idx + 1))?;
        let clip_name = validate_clip_name(&fields[1]).map_err(|e| format!("line {}: {e}", idx + 1))?;
        let mark_in_raw = fields[2].trim();
        let mark_out_raw = fields[3].trim();
        if mark_in_raw.is_empty() || mark_out_raw.is_empty() {
            return Err(format!("line {}: Mark In and Mark Out are required", idx + 1));
        }
        let mark_in = parse_timecode_loose(mark_in_raw).map_err(|e| format!("line {}: mark in {e}", idx + 1))?;
        let mark_out = parse_timecode_loose(mark_out_raw).map_err(|e| format!("line {}: mark out {e}", idx + 1))?;
        timecode_span_secs(&mark_in, &mark_out).map_err(|e| format!("line {}: {e}", idx + 1))?;
        rows.push(EdlRow { tape_name, clip_name, mark_in, mark_out });
        if rows.len() > 5000 {
            return Err("EDL has too many rows (max 5000)".into());
        }
    }
    if rows.is_empty() {
        return Err("no clip rows found in EDL".into());
    }
    Ok(rows)
}

/// Normalize a Group Portal probe mode: `auto`, `tcp`, `http` or `websocket`.
pub fn normalize_probe_mode(mode: &str) -> Option<String> {
    match mode.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => Some("auto".into()),
        "tcp" | "connect" => Some("tcp".into()),
        "http" | "health" => Some("http".into()),
        "websocket" | "ws" => Some("websocket".into()),
        _ => None,
    }
}

fn probe_host(address: &str) -> &str {
    let raw = address.trim();
    let without_scheme = match raw.find("://") {
        Some(pos) => &raw[pos + 3..],
        None => raw,
    };
    let host = without_scheme.split(['/', '?', '#']).next().unwrap_or("").trim();
    host.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.').trim()
}

fn connect_peer(host: &str, port: u16, timeout: Duration) -> Result<(TcpStream, u64), String> {
    let start = Instant::now();
    let addrs: Vec<_> = (host, port).to_socket_addrs().map_err(|e| format!("resolve failed: {e}"))?.collect();
    if addrs.is_empty() {
        return Err("no addresses resolved".into());
    }
    let mut last_error = "connection timed out".to_string();
    for addr in addrs {
        let remaining = timeout.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            break;
        }
        match TcpStream::connect_timeout(&addr, remaining.max(Duration::from_millis(1))) {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                return Ok((stream, start.elapsed().as_millis() as u64));
            }
            Err(e) => last_error = e.to_string(),
        }
    }
    Err(last_error)
}

fn http_or_ws_check(stream: &mut TcpStream, host: &str, port: u16, timeout: Duration, websocket: bool) -> Result<u16, String> {
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let request = if websocket {
        format!(
            "GET /live/Test HTTP/1.1\r\nHost: {host}:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
        )
    } else {
        format!("GET /health HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\nUser-Agent: OpenCapture-Probe\r\n\r\n")
    };
    stream.write_all(request.as_bytes()).map_err(|e| format!("write request failed: {e}"))?;
    let _ = stream.flush();
    let mut buf = Vec::with_capacity(512);
    let mut chunk = [0u8; 512];
    let deadline = Instant::now() + timeout;
    loop {
        if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() >= 8192 || Instant::now() >= deadline {
            break;
        }
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
        if websocket && buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let status_line = text.lines().next().unwrap_or("");
    let mut parts = status_line.split_whitespace();
    let version = parts.next().unwrap_or("");
    if !version.to_ascii_uppercase().starts_with("HTTP/") {
        return Err(if text.is_empty() { "empty HTTP response".into() } else { format!("invalid HTTP response: {status_line}") });
    }
    let code: u16 = parts.next().and_then(|c| c.parse().ok()).ok_or_else(|| format!("invalid HTTP status line: {status_line}"))?;
    if websocket {
        if code != 101 {
            return Err(format!("expected 101 Switching Protocols from /live/Test, got {code}"));
        }
        let lower = text.to_ascii_lowercase();
        if !lower.contains("upgrade:") || !lower.contains("websocket") {
            return Err("101 response missing WebSocket upgrade headers".into());
        }
        Ok(code)
    } else {
        if (200..=299).contains(&code) {
            Ok(code)
        } else {
            Err(format!("GET /health returned HTTP {code}"))
        }
    }
}

/// Bounded peer probe supporting plain TCP, HTTP `GET /health` and WebSocket `/live/Test`
/// upgrade (`auto` tries HTTP, then WebSocket, then plain TCP fallback). Never blocks longer
/// than the bounded timeout and never panics on resolution/connect/read errors.
pub fn probe_group_peer_mode(address: &str, port: u16, timeout_ms: u64, mode: &str) -> GroupProbe {
    let now_epoch = crate::workflow::unix_now_secs() as u64;
    let requested = normalize_probe_mode(mode).unwrap_or_else(|| "auto".into());
    let host = probe_host(address).to_string();
    let target = format!("{host}:{port}");
    let offline = |error: String, method: &str, fallback: bool, http_status: Option<u16>| GroupProbe {
        reachable: false,
        status: "offline".into(),
        latency_ms: None,
        error: Some(error),
        target: target.clone(),
        port,
        method: method.to_string(),
        mode: requested.clone(),
        fallback,
        http_status,
        probed_at_epoch: now_epoch,
    };
    if host.is_empty() {
        return offline("group address is empty".into(), "tcp", false, None);
    }
    let timeout = Duration::from_millis(timeout_ms.clamp(50, 2_000));
    let methods: &[&str] = match requested.as_str() {
        "tcp" => &["tcp"],
        "http" => &["http"],
        "websocket" => &["websocket"],
        _ => &["http", "websocket", "tcp"],
    };
    let start = Instant::now();
    let mut last_error = "connection timed out".to_string();
    let mut last_method = methods[methods.len() - 1];
    for (idx, method) in methods.iter().enumerate() {
        let remaining = timeout.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            break;
        }
        last_method = method;
        if *method == "tcp" {
            match connect_peer(&host, port, remaining) {
                Ok((_stream, _latency)) => {
                    return GroupProbe {
                        reachable: true,
                        status: "online".into(),
                        latency_ms: Some(start.elapsed().as_millis() as u64),
                        error: None,
                        target: target.clone(),
                        port,
                        method: "tcp".into(),
                        mode: requested.clone(),
                        fallback: requested == "auto" && idx > 0,
                        http_status: None,
                        probed_at_epoch: now_epoch,
                    };
                }
                Err(e) => last_error = e,
            }
            continue;
        }
        let websocket = *method == "websocket";
        match connect_peer(&host, port, remaining) {
            Ok((mut stream, _connect_latency)) => {
                let io_timeout = timeout.saturating_sub(start.elapsed()).max(Duration::from_millis(1));
                match http_or_ws_check(&mut stream, &host, port, io_timeout, websocket) {
                    Ok(code) => {
                        return GroupProbe {
                            reachable: true,
                            status: "online".into(),
                            latency_ms: Some(start.elapsed().as_millis() as u64),
                            error: None,
                            target: target.clone(),
                            port,
                            method: (*method).to_string(),
                            mode: requested.clone(),
                            fallback: false,
                            http_status: Some(code),
                            probed_at_epoch: now_epoch,
                        };
                    }
                    Err(e) => last_error = if *method == "http" { e } else { format!("websocket probe failed: {e}") },
                }
            }
            Err(e) => last_error = e,
        }
    }
    offline(last_error, last_method, false, None)
}

/// Plain TCP probe (kept as the convenience wrapper).
pub fn probe_group_peer(address: &str, port: u16, timeout_ms: u64) -> GroupProbe {
    probe_group_peer_mode(address, port, timeout_ms, "tcp")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use crate::workflow::CaptureEngine;

    #[test]
    fn channel_options_patch_and_gang_eligibility() {
        let mut o = ChannelOptions::default();
        assert!(!o.gang);
        assert_eq!(o.timecode_source, TimecodeSource::Source);
        o.apply_patch(&json!({
            "gang": true, "timecode_source": "Computer Clock",
            "labels": {"Name": "Take 1"}, "variables": {"source_file": "reel.mxf"},
            "primary_output": " /mnt/media ", "secondary_output": "\\\\nas\\share", "audio_pair": 3, "audio_muted": true
        })).unwrap();
        assert!(o.gang);
        assert_eq!(o.timecode_source.as_str(), "Computer Clock");
        assert_eq!(o.labels["Name"], "Take 1");
        assert_eq!(o.primary_output, "/mnt/media");
        assert_eq!(o.audio_pair, 3);
        assert!(o.audio_muted);
        // aliases and all documented timecode sources parse
        assert_eq!(TimecodeSource::parse("Analog LTC"), Some(TimecodeSource::AnalogLtc));
        assert_eq!(TimecodeSource::parse("rs422"), Some(TimecodeSource::Rs422));
        assert_eq!(TimecodeSource::parse("none"), Some(TimecodeSource::None));
        assert_eq!(TimecodeSource::parse("Source"), Some(TimecodeSource::Source));
        assert_eq!(TimecodeSource::parse("bogus"), None);
        let before = o.clone();
        for bad in [
            json!([]), json!({"unknown": 1}), json!({"gang": "yes"}), json!({"timecode_source": "GPS"}),
            json!({"labels": []}), json!({"labels": {"k": 5}}), json!({"labels": {"": "v"}}),
            json!({"audio_pair": 0}), json!({"audio_pair": 9}), json!({"audio_pair": 1.5}),
            json!({"audio_muted": 1}), json!({"primary_output": 5}),
            json!({"gang": true, "audio_pair": 99}),
        ] {
            assert!(o.apply_patch(&bad).is_err(), "{bad} must be rejected");
            assert_eq!(o, before, "{bad} must be atomic");
        }
        assert!(gang_eligible(TriggerKind::Manual));
        assert!(gang_eligible(TriggerKind::RecurringSegment));
        assert!(gang_eligible(TriggerKind::WebService));
        assert!(!gang_eligible(TriggerKind::Dai));
        assert!(!gang_eligible(TriggerKind::CalDav));
    }

    #[test]
    fn timecode_sources_and_audio_levels() {
        let tc = timecode_for(TimecodeSource::ComputerClock, 1, 3600.0);
        assert_eq!(tc, "01:00:00:00");
        let tc = timecode_for(TimecodeSource::ComputerClock, 1, 3661.5);
        assert_eq!(tc, "01:01:01:15");
        assert_eq!(timecode_for(TimecodeSource::None, 1, 100.0), "00:00:00:00");
        assert_eq!(timecode_for(TimecodeSource::Source, 1, 0.0), "01:00:01:00");
        assert_eq!(timecode_for(TimecodeSource::AnalogLtc, 1, 0.0), "00:00:01:00");
        for src in [TimecodeSource::Source, TimecodeSource::ComputerClock, TimecodeSource::AnalogLtc, TimecodeSource::Rs422] {
            let a = timecode_for(src, 2, 12345.0);
            let b = timecode_for(src, 2, 12346.0);
            assert_ne!(a, b);
            assert_eq!(parse_timecode(&a).unwrap() < 24 * 3600 * 30, true);
            assert_eq!(parse_timecode(&b).unwrap() < 24 * 3600 * 30, true);
        }
        // 8 pairs always; silent when waiting; moving while recording; muted = all zero.
        let idle = audio_levels(ChannelState::Waiting, false, 1, 1, 1000);
        assert_eq!(idle.len(), 8);
        assert!(idle.iter().all(|p| p["left"] == 0 && p["right"] == 0));
        let rec = audio_levels(ChannelState::Recording, false, 2, 1, 1000);
        assert!(rec.iter().all(|p| p["left"].as_u64().unwrap() >= 35));
        assert!(rec[1]["active"] == true);
        assert!(rec[0]["active"] == false);
        let rec_later = audio_levels(ChannelState::Recording, false, 2, 1, 2000);
        assert_ne!(rec, rec_later);
        let muted = audio_levels(ChannelState::Recording, true, 2, 1, 1000);
        assert!(muted.iter().all(|p| p["left"] == 0 && p["right"] == 0 && p["peak"] == 0));
    }

    #[test]
    fn preview_payload_uses_real_channel_state() {
        let mut e = CaptureEngine::new();
        let cid = e.add_channel("SDI 1 - Capture", "ST 2110 1", TriggerKind::Manual, 0).unwrap();
        let (st, wf) = crate::http::route_with_body(
            &mut e,
            "POST",
            "/api/workflows",
            r#"{"name":"SDI 1 - Capture","source":"ST 2110 1","trigger":"Manual","actions":["Captures"]}"#,
        );
        assert_eq!(st, 400, "sanity: invalid action rejected; workflow not created");
        let _ = wf;
        e.console.options_mut(cid).apply_patch(&json!({
            "gang": true, "timecode_source": "Computer Clock", "audio_pair": 4,
            "labels": {"segment": "open"}, "variables": {"source_file": "cam1.mxf", "other": "x"}
        })).unwrap();
        let _ = e.set_channel_capture(cid, Some(Some("lavfi:testsrc2=size=640x360:rate=30".into())), None, None);
        let _ = e.start_channel_now(cid);
        let c = e.channel(cid).unwrap();
        let p = preview_json(&e, c, 3600.0, None, None);
        assert_eq!(p["state"], "Recording");
        assert_eq!(p["timecode"], "01:00:00:00");
        assert_eq!(p["gang"], true);
        assert_eq!(p["queued_jobs"], 0);
        assert_eq!(p["failed_jobs"], 0);
        assert_eq!(p["audio"]["pairs"], 8);
        assert_eq!(p["audio"]["active_pair"], 4);
        assert_eq!(p["audio"]["levels"].as_array().unwrap().len(), 8);
        assert_eq!(p["video"]["resolution"], "640x360");
        assert_eq!(p["video"]["frame_rate"], 30);
        assert_eq!(p["video"]["bit_depth"], 10);
        assert_eq!(p["st2110"]["applicable"], true);
        assert_eq!(p["st2110"]["primary"], "live");
        assert_eq!(p["labels"]["segment"], "open");
        assert_eq!(p["source_files"].as_array().unwrap().len(), 1);
        assert_eq!(p["source_files"][0]["name"], "source_file");
        assert_eq!(p["outputs"]["primary"]["configured"], false);
        assert!(p["preview"]["thumbnail_url"].as_str().unwrap().contains("/api/channels/1/slate.svg?v="));
        assert_eq!(p["preview"]["live"], false);

        // second channel state words + failed job counts
        let cid2 = e.add_channel("WS", "SRT 1", TriggerKind::WebService, 0).unwrap();
        let p2 = preview_json(&e, e.channel(cid2).unwrap(), 100.0, None, None);
        assert_eq!(p2["state_word"], "Listening...");
        let cid3 = e.add_channel("Cal", "SRT 1", TriggerKind::CalDav, 0).unwrap();
        assert_eq!(preview_json(&e, e.channel(cid3).unwrap(), 100.0, None, None)["state_word"], "Awaiting...");
        e.queue_job(cid2, "q1").unwrap();
        e.queue_job(cid2, "q2").unwrap();
        assert_eq!(preview_json(&e, e.channel(cid2).unwrap(), 100.0, None, None)["queued_jobs"], 2);
        e.fail_channel(cid2).unwrap();
        assert_eq!(preview_json(&e, e.channel(cid2).unwrap(), 100.0, None, None)["failed_jobs"], 2);
    }

    #[test]
    fn tape_clip_timing_duration_lock_and_order() {
        let mut s = ConsoleState::default();
        let tape = s.add_tape("Reel 1").unwrap();
        let tape2 = s.add_tape("Reel 2").unwrap();
        assert!(s.add_tape("Reel 1").is_err());
        assert!(s.add_tape("  ").is_err());
        let c1 = s.add_clip_json(&json!({"tape_id": tape.id, "name": "Clip A", "mark_in": "01:00:00:00", "mark_out": "01:00:10:00"})).unwrap();
        assert_eq!(c1.duration_secs, Some(10));
        assert_eq!(c1.mark_out.as_deref(), Some("01:00:10:00"));
        // Mark-OUT excluded: 10 s + 1 frame rounds partial second up to 11 s.
        let c2 = s.add_clip_json(&json!({"tape_id": tape.id, "name": "Clip B", "mark_in": "01:00:00:00", "mark_out": "01:00:10:01"})).unwrap();
        assert_eq!(c2.duration_secs, Some(11));
        // Wrap past midnight.
        let c3 = s.add_clip_json(&json!({"tape_id": tape.id, "name": "Wrap", "mark_in": "23:59:55:00", "mark_out": "00:00:05:00"})).unwrap();
        assert_eq!(c3.duration_secs, Some(10));
        // Duration overrides / computes Mark Out.
        let c4 = s.add_clip_json(&json!({"tape_id": tape.id, "name": "Dur", "mark_in": "02:00:00:00", "duration_secs": 30})).unwrap();
        assert_eq!(c4.mark_out.as_deref(), Some("02:00:30:00"));
        assert_eq!(c4.duration_secs, Some(30));
        // Duration Lock keeps the duration when Mark In moves.
        let mut lk = s.add_clip_json(&json!({"tape_id": tape.id, "name": "Lock", "mark_in": "03:00:00:00", "duration_secs": 15, "duration_locked": true})).unwrap();
        assert_eq!(lk.mark_out.as_deref(), Some("03:00:15:00"));
        lk = s.update_clip_json(lk.id, &json!({"mark_in": "03:01:00:00"})).unwrap();
        assert_eq!(lk.mark_out.as_deref(), Some("03:01:15:00"));
        assert_eq!(lk.duration_secs, Some(15));
        // Without lock, moving Mark In keeps Mark Out and re-derives duration.
        let mut nl = s.add_clip_json(&json!({"tape_id": tape.id, "name": "NoLock", "mark_in": "04:00:00:00", "mark_out": "04:00:20:00"})).unwrap();
        nl = s.update_clip_json(nl.id, &json!({"mark_in": "04:00:05:00"})).unwrap();
        assert_eq!(nl.mark_out.as_deref(), Some("04:00:20:00"));
        assert_eq!(nl.duration_secs, Some(15));
        // Editing duration moves Mark Out (Duration edit -> updates out TC).
        nl = s.update_clip_json(nl.id, &json!({"duration_secs": 5})).unwrap();
        assert_eq!(nl.mark_out.as_deref(), Some("04:00:10:00"));
        // Metadata/log and trash patch.
        nl = s.update_clip_json(nl.id, &json!({"metadata": {"label": "v"}, "log": {"note": "ok"}})).unwrap();
        assert_eq!(nl.metadata["label"], "v");
        assert_eq!(nl.log["note"], "ok");
        // Invalid patches.
        for bad in [
            json!({"mark_out": "bad"}), json!({"duration_secs": 0}), json!({"duration_secs": -5}),
            json!({"duration_secs": 1.5}), json!({"mark_in": "05:00:00:00", "mark_out": "05:00:00:00"}),
            json!({"unknown": true}), json!({"tape_id": 999}), json!({"name": ""}),
        ] {
            assert!(s.update_clip_json(nl.id, &bad).is_err(), "{bad} should be rejected");
        }
        // Stitch order and override.
        let ordered = s.set_clip_order(&[c4.id, c1.id, c2.id], Some(tape.id)).unwrap();
        assert_eq!(ordered.iter().map(|c| c.id).collect::<Vec<_>>(), vec![c4.id, c1.id, c2.id]);
        assert_eq!(s.clip(c4.id).unwrap().order, 0);
        assert_eq!(s.clip(c1.id).unwrap().order, 1);
        assert_eq!(s.clip(c2.id).unwrap().order, 2);
        assert!(s.set_clip_order(&[], Some(tape.id)).is_err());
        assert!(s.set_clip_order(&[c4.id, c4.id], Some(tape.id)).is_err());
        assert!(s.set_clip_order(&[c4.id], Some(tape2.id)).is_err());
        assert!(s.set_clip_order(&[9999], None).is_err());
        assert_eq!(s.timecode_override_text(), "01:00:00;00");
        s.set_timecode_override(&json!("01:30:00;00")).unwrap();
        assert_eq!(s.timecode_override_text(), "01:30:00;00");
        assert!(s.set_timecode_override(&json!("not a tc")).is_err());
        assert_eq!(s.timecode_override_text(), "01:30:00;00");
        // Deleting a tape deletes its clips.
        assert!(s.delete_tape(tape.id).is_some());
        assert_eq!(s.clips_json(Some(tape.id)).len(), 0);
        assert!(s.clip(c1.id).is_none());
        assert!(s.tape(tape2.id).is_some());
    }

    #[test]
    fn edl_csv_roundtrip_and_parsing() {
        let mut s = ConsoleState::default();
        let tape = s.add_tape("Reel, \"One\"").unwrap();
        let tape2 = s.add_tape("Reel 2").unwrap();
        let a = s.add_clip_json(&json!({"tape_id": tape.id, "name": "Clip, A", "mark_in": "01:00:00:00", "mark_out": "01:00:10:00"})).unwrap();
        let b = s.add_clip_json(&json!({"tape_id": tape.id, "name": "Clip \"B\"", "mark_in": "01:00:10:00", "mark_out": "01:00:20:00"})).unwrap();
        let c = s.add_clip_json(&json!({"tape_id": tape2.id, "name": "Clip C", "mark_in": "02:00:00;00", "mark_out": "02:00:05;00"})).unwrap();
        assert_eq!(c.mark_in.as_deref(), Some("02:00:00:00"));
        let _ = s.update_clip_json(b.id, &json!({"trashed": true})).unwrap();
        let csv = s.edl_csv(Some(tape.id));
        assert!(csv.starts_with("Tape Name,Clip Name,Mark In,Mark Out\r\n"));
        assert!(csv.contains("\"Reel, \"\"One\"\"\",\"Clip, A\",01:00:00:00,01:00:10:00"));
        assert!(!csv.contains("Clip \"B\""), "trashed clips are excluded");
        let all = s.edl_csv(None);
        assert!(all.contains("Reel 2,Clip C,02:00:00:00,02:00:05:00"));
        // Roundtrip.
        let rows = parse_edl_csv(&csv).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0], EdlRow {
            tape_name: "Reel, \"One\"".into(),
            clip_name: "Clip, A".into(),
            mark_in: "01:00:00:00".into(),
            mark_out: "01:00:10:00".into(),
        });
        // Import without header.
        let rows = parse_edl_csv("Tape X,Clip 1,00:00:00:00,00:00:05:00\r\n\r\nTape X,\"Clip, 2\",00:00:05:00,00:00:15:00\r\n").unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].clip_name, "Clip, 2");
        // Bad CSV.
        for bad in [
            "", "   ", "Tape,Clip,00:00:00:00", "Tape,Clip,notc,00:00:01:00",
            "Tape,Clip,00:00:05:00,00:00:05:00", "Tape,,00:00:00:00,00:00:01:00",
            "\"unterminated,Clip,00:00:00:00,00:00:01:00",
        ] {
            assert!(parse_edl_csv(bad).is_err(), "{bad:?} should fail");
        }
        assert_eq!(edl_filename(Some("VTR 1 - Tape")), "VTR 1 - Tape.csv");
        assert_eq!(edl_filename(Some("bad/name")), "bad_name.csv");
        assert_eq!(edl_filename(None), "tape.csv");
        let _ = a;
        // ensure clamp check compiles: unused variable silence
        let _ = c;
    }

    #[test]
    fn resource_report_status_uses_settings_warnings() {
        let mut e = CaptureEngine::new();
        let mut s = Settings::default();
        s.notifications.file_drive = "Z:\\missing".into();
        let (st, out) = crate::http::route_with_body(&mut e, "POST", "/api/resources/report", r#"{"disk_pct":92,"cpu_pct":95}"#);
        assert_eq!(st, 200, "{out}");
        let status = e.console.resource_status(&s);
        let warnings = status["warnings"].as_array().unwrap();
        assert!(warnings.iter().any(|w| w["resource"] == "disk" && w["level"] == "High" && w["value"] == 92));
        assert!(warnings.iter().any(|w| w["resource"] == "cpu" && w["level"] == "Critical"));
        // 112% CPU threshold accepted, disabling notifications silences warnings.
        e.settings.apply_patch(&json!({"notifications": {"enabled": false}})).unwrap();
        assert!(e.console.resource_status(&e.settings)["warnings"].as_array().unwrap().is_empty());
    }

    #[test]
    fn ts_tail_window_drops_partial_packets_and_unaligned_prefix() {
        let pkt = |fill: u8| {
            let mut v = vec![fill; 188];
            v[0] = 0x47;
            v
        };
        // Two complete packets plus a partial trailing packet from a growing writer.
        let mut buf = pkt(1);
        buf.extend(pkt(2));
        buf.extend(vec![0x47u8; 60]);
        prepare_ts_tail_window(&mut buf).unwrap();
        assert_eq!(buf.len(), 376);
        assert_eq!(buf[0], 0x47);
        assert_eq!(buf[188], 0x47);
        // Unaligned leading garbage before the sync byte is skipped.
        let mut buf = vec![0xAAu8; 7];
        buf.extend(pkt(3));
        buf.extend(vec![0u8; 10]);
        prepare_ts_tail_window(&mut buf).unwrap();
        assert_eq!(buf.len(), 188);
        assert_eq!(buf[0], 0x47);
        // No sync or no complete packet is an error.
        assert!(prepare_ts_tail_window(&mut vec![0u8; 100]).is_err());
        assert!(prepare_ts_tail_window(&mut vec![0x47u8; 100]).is_err());
        assert!(prepare_ts_tail_window(&mut Vec::new()).is_err());
    }

    #[test]
    fn discontinuity_session_split_part_paths_and_snapshot_roundtrip() {
        assert_eq!(split_part_path(Path::new("captures/run.ts"), 1), PathBuf::from("captures/run_part001.ts"));
        assert_eq!(split_part_path(Path::new("run"), 12), PathBuf::from("run_part012"));
        let mut s = ConsoleState::default();
        s.reset_discontinuity_session(7, Some(42), "captures/run.ts", true);
        {
            let sess = s.discontinuity_session(7).unwrap();
            assert_eq!(sess.current_part, 1);
            assert_eq!(sess.status, "recording");
            assert!(sess.whole_tape);
        }
        let snap = s.snapshot_json();
        assert_eq!(snap["discontinuity_sessions"]["7"]["base_output"], "captures/run.ts");
        let mut restored = ConsoleState::default();
        restored.restore_snapshot(&snap).unwrap();
        let sess = restored.discontinuity_session(7).unwrap();
        assert_eq!(sess.job_id, Some(42));
        assert!(sess.whole_tape);
    }
}
