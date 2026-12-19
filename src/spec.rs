//! OpenCapture workflow document (own JSON schema; cleanroom-spec decision LC-08).
//!
//! A workflow names a source, a trigger, the actions it performs (Capture / Tape / Push /
//! Deploy), its outputs and the capture/tape action editor settings.  The schema is
//! OpenCapture-owned: no the original workflow platform DB or XML dependency is implied.
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::mimir;
use crate::rules;
use crate::workflow::{format_timecode, parse_timecode, parse_timecode_loose, CaptureEngine, TriggerKind};

pub const WORKFLOW_ACTIONS: [&str; 4] = ["Capture", "Tape", "Push", "Deploy"];
pub const OUTPUT_KINDS: [&str; 7] = ["Mimir", "HLS", "DASH", "S3Push", "S3Deploy", "File", "SRT"];
pub const SRT_MODES: [&str; 3] = ["Caller", "Listener", "Rendezvous"];
pub const CONTAINER_CHOICES: [&str; 8] = ["mxf", "mov", "mp4", "ts", "m2ts", "mpegts", "avi", "mimir"];
pub const PROGRAM_VARIABLES: [&str; 12] = [
    "Master Mob ID 1", "Master Mob ID 2", "Source Mob ID 1", "Source Mob ID 2",
    "Workflow Name", "Primary File Path", "Secondary File Path", "Primary Folder Path",
    "Secondary Folder Path", "Primary Filename", "Secondary Filename", "Start Timecode",
];
pub const TAPE_VARIABLES: [&str; 6] = [
    "Is Output Stitched", "Primary Configuration", "Secondary Configuration",
    "Master Mob ID", "Source Mob ID", "Workflow Name",
];
pub const FRAME_TYPES: [&str; 7] = [
    "2160p-4K", "2160p-UHD", "1080i", "1080p", "720p", "625i-PAL", "525i-NTSC",
];
pub const FRAME_RATES: [&str; 9] = ["23.98", "24", "25", "29.97", "30", "50", "59.94", "60", "any"];
pub const FILENAME_TOKEN_DEFS: [(&str, &str, &str); 9] = [
    ("{base}", "Base Name", "Job or clip Base Name"),
    ("{workflow}", "Workflow Name", "Workflow name"),
    ("{source}", "Source Name", "Source name"),
    ("{var:name}", "Variable", "Value of the named variable (empty when unset)"),
    ("{date}", "Date", "UTC date as YYYYMMDD"),
    ("{time}", "Time", "UTC time as HHMMSS"),
    ("{mmm}", "Milliseconds", "UTC milliseconds as three digits"),
    ("{index}", "Index", "Segment index (variables.index, default 0)"),
    ("{variable}", "Variable value", "Value of the bound variable (variables.variable)"),
];
pub const PROHIBITED_FILENAME_CHARS: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/* ------------------------- Filename pattern editor ------------------------- */

fn token_kind(raw: &str) -> Option<(String, Option<String>)> {
    let compact: String = raw.chars().filter(|c| !c.is_whitespace() && *c != '_' && *c != '-').collect::<String>().to_ascii_lowercase();
    match compact.as_str() {
        "base" | "basename" => Some(("base".into(), None)),
        "workflow" | "workflowname" => Some(("workflow".into(), None)),
        "source" | "sourcename" => Some(("source".into(), None)),
        "date" => Some(("date".into(), None)),
        "time" => Some(("time".into(), None)),
        "mmm" | "ms" | "milliseconds" => Some(("mmm".into(), None)),
        "index" => Some(("index".into(), None)),
        "variable" => Some(("variable".into(), None)),
        _ => {
            let original = raw.trim();
            let lower = original.to_ascii_lowercase();
            let prefix = if lower.starts_with("var:") {
                Some("var:")
            } else if lower.starts_with("variable:") {
                Some("variable:")
            } else {
                None
            };
            if let Some(prefix) = prefix {
                let name = original[prefix.len()..].trim();
                if name.is_empty() || name.chars().count() > 64 || name.chars().any(|c| c.is_control() || c == '{' || c == '}') {
                    return None;
                }
                return Some(("var".into(), Some(name.to_string())));
            }
            None
        }
    }
}

/// Validate a filename pattern: literal characters must be valid in a file name and every
/// `{token}` must be one of the documented tokens. An empty pattern is allowed.
pub fn validate_filename_pattern(pattern: &str) -> Result<(), String> {
    if pattern.chars().count() > 260 {
        return Err("filename pattern must be at most 260 characters".into());
    }
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '{' {
            let Some(rel_end) = chars[i + 1..].iter().position(|x| *x == '}') else {
                return Err("filename pattern has an unclosed '{'".into());
            };
            let end = i + 1 + rel_end;
            let token: String = chars[i + 1..end].iter().collect();
            if token.trim().is_empty() {
                return Err("filename pattern contains an empty token '{}'".into());
            }
            if token_kind(&token).is_none() {
                return Err(format!("unknown filename token '{{{token}}}' (allowed: base, workflow, source, var:name, date, time, mmm, index, variable)"));
            }
            i = end + 1;
        } else if c == '}' {
            return Err("filename pattern has an unmatched '}'".into());
        } else {
            if PROHIBITED_FILENAME_CHARS.contains(&c) || c.is_control() {
                return Err(format!("prohibited character '{c}' in filename pattern"));
            }
            i += 1;
        }
    }
    Ok(())
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Render a filename pattern using a deterministic UTC clock (`epoch_ms`) and variable map.
pub fn render_filename_pattern(
    pattern: &str,
    base_name: &str,
    workflow_name: &str,
    source_name: &str,
    variables: &BTreeMap<String, String>,
    epoch_ms: u64,
) -> Result<String, String> {
    validate_filename_pattern(pattern)?;
    let secs = epoch_ms / 1000;
    let millis = epoch_ms % 1000;
    let days = (secs / 86_400) as i64;
    let tod = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    let date = format!("{y:04}{m:02}{d:02}");
    let time = format!("{:02}{:02}{:02}", tod / 3600, (tod % 3600) / 60, tod % 60);
    let mmm = format!("{millis:03}");
    let mut out = String::new();
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '{' {
            let end = i + 1 + chars[i + 1..].iter().position(|c| *c == '}').unwrap_or(0);
            let token: String = chars[i + 1..end].iter().collect();
            let (kind, arg) = token_kind(&token).ok_or_else(|| format!("unknown filename token '{{{token}}}'"))?;
            let replacement = match kind.as_str() {
                "base" => base_name.to_string(),
                "workflow" => workflow_name.to_string(),
                "source" => source_name.to_string(),
                "date" => date.clone(),
                "time" => time.clone(),
                "mmm" => mmm.clone(),
                "index" => variables.get("index").cloned().unwrap_or_else(|| "0".to_string()),
                "variable" => variables.get("variable").cloned().unwrap_or_default(),
                "var" => arg.as_deref().and_then(|name| variables.get(name).cloned()).unwrap_or_default(),
                _ => String::new(),
            };
            out.push_str(&replacement);
            i = end + 1;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    if out.trim().is_empty() {
        return Err("filename pattern produced an empty file name".into());
    }
    if out.chars().count() > 255 {
        return Err("rendered filename must be at most 255 characters".into());
    }
    if let Some(c) = out.chars().find(|c| PROHIBITED_FILENAME_CHARS.contains(c) || c.is_control()) {
        return Err(format!("rendered filename contains prohibited character '{c}'"));
    }
    Ok(out)
}

pub fn filename_tokens_json() -> Value {
    let tokens: Vec<Value> = FILENAME_TOKEN_DEFS
        .iter()
        .map(|(token, label, description)| json!({"token": token, "label": label, "description": description}))
        .collect();
    json!({
        "tokens": tokens,
        "prohibited_characters": "/ \\ : * ? \" < > |",
        "time_base": "UTC",
    })
}

/* ---------------------------- Output settings ----------------------------- */

pub fn parse_bitrate_kbps(raw: &str, key: &str) -> Result<u64, String> {
    let text = raw.trim();
    if text.is_empty() {
        return Err(format!("{key} is required"));
    }
    let lower = text.to_ascii_lowercase();
    let (number, mult) = if let Some(n) = lower.strip_suffix("mbps") {
        (n, 1000.0)
    } else if let Some(n) = lower.strip_suffix("kbps") {
        (n, 1.0)
    } else if let Some(n) = lower.strip_suffix('m') {
        (n, 1000.0)
    } else if let Some(n) = lower.strip_suffix('k') {
        (n, 1.0)
    } else if let Some(n) = lower.strip_suffix('g') {
        (n, 1_000_000.0)
    } else {
        (lower.as_str(), 1.0)
    };
    let value: f64 = number.trim().parse().map_err(|_| format!("{key} must be a bitrate like 8M or 8000k"))?;
    if !value.is_finite() || value <= 0.0 {
        return Err(format!("{key} must be a positive bitrate"));
    }
    let kbps = (value * mult).round();
    if kbps < 1.0 || kbps > 10_000_000.0 {
        return Err(format!("{key} is out of range"));
    }
    Ok(kbps as u64)
}

/// Full Mimir output configuration (segment duration, GOPs, bitrates, audio, JPEG quality).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MimirOutputConfig {
    pub segment_duration_secs: u32,
    pub gops_per_segment: u32,
    pub highres_bitrate: String,
    pub webproxy_bitrate: String,
    pub webproxy_width: u32,
    pub webproxy_height: u32,
    pub audio_bitrate: String,
    pub audio_channels: u32,
    pub audio_mapping: String,
    pub jpeg_quality: u32,
}

impl Default for MimirOutputConfig {
    fn default() -> Self {
        Self {
            segment_duration_secs: mimir::DEFAULT_SEGMENT_SECONDS,
            gops_per_segment: mimir::DEFAULT_GOPS_PER_SEGMENT,
            highres_bitrate: "8M".into(),
            webproxy_bitrate: "1M".into(),
            webproxy_width: 640,
            webproxy_height: 360,
            audio_bitrate: "128k".into(),
            audio_channels: 2,
            audio_mapping: "stereo".into(),
            jpeg_quality: u32::from(mimir::THUMB_QUALITY),
        }
    }
}

impl MimirOutputConfig {
    pub fn to_json(&self) -> Value {
        json!({
            "segment_duration_secs": self.segment_duration_secs,
            "gops_per_segment": self.gops_per_segment,
            "highres_bitrate": self.highres_bitrate,
            "webproxy_bitrate": self.webproxy_bitrate,
            "webproxy_width": self.webproxy_width,
            "webproxy_height": self.webproxy_height,
            "audio_bitrate": self.audio_bitrate,
            "audio_channels": self.audio_channels,
            "audio_mapping": self.audio_mapping,
            "jpeg_quality": self.jpeg_quality,
        })
    }

    pub fn parse(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "output.mimir must be a JSON object".to_string())?;
        let known = [
            "segment_duration_secs", "segment_duration", "segment_secs", "gops_per_segment", "gops",
            "highres_bitrate", "highres_video_bitrate", "webproxy_bitrate", "webproxy_video_bitrate",
            "webproxy_width", "webproxy_height", "audio_bitrate", "audio_channels", "audio_mapping",
            "jpeg_quality",
        ];
        for key in o.keys() {
            if !known.contains(&key.as_str()) {
                return Err(format!("unknown output.mimir field '{key}'"));
            }
        }
        let mut next = Self::default();
        let read_u32 = |keys: &[&str]| -> Result<Option<u32>, String> {
            for key in keys {
                if let Some(val) = o.get(*key) {
                    if val.is_null() {
                        continue;
                    }
                    let n = val.as_u64().ok_or_else(|| format!("output.mimir.{key} must be a non-negative integer"))?;
                    return u32::try_from(n).map(Some).map_err(|_| format!("output.mimir.{key} is out of range"));
                }
            }
            Ok(None)
        };
        if let Some(n) = read_u32(&["segment_duration_secs", "segment_duration", "segment_secs"])? {
            if !(1..=10).contains(&n) {
                return Err("output.mimir.segment_duration_secs must be 1..=10 seconds".into());
            }
            next.segment_duration_secs = n;
        }
        if let Some(n) = read_u32(&["gops_per_segment", "gops"])? {
            if !(1..=30).contains(&n) {
                return Err("output.mimir.gops_per_segment must be 1..=30".into());
            }
            next.gops_per_segment = n;
        }
        for (keys, key_label, lo, hi, field) in [
            (&["highres_bitrate", "highres_video_bitrate"][..], "highres_bitrate", 2_000u64, 10_000u64, "highres"),
            (&["webproxy_bitrate", "webproxy_video_bitrate"][..], "webproxy_bitrate", 1_000u64, 2_000u64, "webproxy"),
            (&["audio_bitrate"][..], "audio_bitrate", 16u64, 1_024u64, "audio"),
        ] {
            for key in keys {
                if let Some(val) = o.get(*key) {
                    if val.is_null() {
                        continue;
                    }
                    let raw = val.as_str().ok_or_else(|| format!("output.mimir.{key} must be a bitrate string"))?;
                    let kbps = parse_bitrate_kbps(raw, &format!("output.mimir.{key}"))?;
                    if !(lo..=hi).contains(&kbps) {
                        return Err(format!("output.mimir.{key_label} must be {lo}..={hi} kbps (got {kbps} kbps from '{raw}')"));
                    }
                    match field {
                        "highres" => next.highres_bitrate = raw.trim().to_string(),
                        "webproxy" => next.webproxy_bitrate = raw.trim().to_string(),
                        _ => next.audio_bitrate = raw.trim().to_string(),
                    }
                }
            }
        }
        if let Some(n) = read_u32(&["webproxy_width"])? {
            if !(160..=3_840).contains(&n) {
                return Err("output.mimir.webproxy_width must be 160..=3840".into());
            }
            next.webproxy_width = n;
        }
        if let Some(n) = read_u32(&["webproxy_height"])? {
            if !(90..=2_160).contains(&n) {
                return Err("output.mimir.webproxy_height must be 90..=2160".into());
            }
            next.webproxy_height = n;
        }
        if let Some(n) = read_u32(&["audio_channels"])? {
            if !(1..=8).contains(&n) {
                return Err("output.mimir.audio_channels must be 1..=8".into());
            }
            next.audio_channels = n;
        }
        if let Some(v) = o.get("audio_mapping") {
            if !v.is_null() {
                let s = v.as_str().ok_or_else(|| "output.mimir.audio_mapping must be a string".to_string())?;
                let t = s.trim();
                if !t.is_empty() {
                    if t.chars().count() > 80 || t.chars().any(|c| c.is_control()) {
                        return Err("output.mimir.audio_mapping must be at most 80 characters without control characters".into());
                    }
                    next.audio_mapping = t.to_string();
                }
            }
        }
        if let Some(n) = read_u32(&["jpeg_quality"])? {
            if !(1..=100).contains(&n) {
                return Err("output.mimir.jpeg_quality must be 1..=100".into());
            }
            next.jpeg_quality = n;
        }
        Ok(next)
    }
}

/// SRT streaming output mode fields (Server / Mode / Password + connection timeout).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SrtOutputConfig {
    pub server: String,
    pub mode: String,
    pub password: String,
    pub timeout_secs: u32,
}

impl Default for SrtOutputConfig {
    fn default() -> Self {
        Self { server: String::new(), mode: "Caller".into(), password: String::new(), timeout_secs: 15 }
    }
}

impl SrtOutputConfig {
    pub fn to_json(&self) -> Value {
        json!({
            "server": self.server,
            "mode": self.mode,
            "password": self.password,
            "timeout_secs": self.timeout_secs,
        })
    }

    pub fn parse_mode(raw: &str) -> Option<&'static str> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "caller" => Some("Caller"),
            "listener" => Some("Listener"),
            "rendezvous" => Some("Rendezvous"),
            _ => None,
        }
    }

    pub fn parse(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "output.srt must be a JSON object".to_string())?;
        for key in o.keys() {
            if !["server", "mode", "password", "passphrase", "timeout_secs", "timeout"].contains(&key.as_str()) {
                return Err(format!("unknown output.srt field '{key}'"));
            }
        }
        let mut next = Self::default();
        match o.get("server") {
            Some(Value::String(s)) => next.server = s.trim().to_string(),
            Some(_) => return Err("output.srt.server must be a string".into()),
            None => {}
        }
        if next.server.is_empty() {
            return Err("output.srt.server is required".into());
        }
        if next.server.chars().count() > 255 || next.server.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("output.srt.server must be at most 255 characters without whitespace or control characters".into());
        }
        if let Some(v) = o.get("mode") {
            if !v.is_null() {
                let raw = v.as_str().ok_or_else(|| "output.srt.mode must be a string".to_string())?;
                next.mode = Self::parse_mode(raw)
                    .ok_or_else(|| format!("output.srt.mode '{raw}' must be Caller, Listener or Rendezvous"))?
                    .to_string();
            }
        }
        let pass = o.get("password").or_else(|| o.get("passphrase"));
        if let Some(v) = pass {
            if !v.is_null() {
                let s = v.as_str().ok_or_else(|| "output.srt.password must be a string".to_string())?;
                if !s.is_empty() {
                    let len = s.chars().count();
                    if !(10..=79).contains(&len) {
                        return Err("output.srt.password must be 10..=79 characters".into());
                    }
                    if s.chars().any(|c| c.is_control()) {
                        return Err("output.srt.password must not contain control characters".into());
                    }
                }
                next.password = s.to_string();
            }
        }
        for key in ["timeout_secs", "timeout"] {
            if let Some(v) = o.get(key) {
                if v.is_null() {
                    continue;
                }
                let n = v.as_u64().ok_or_else(|| format!("output.srt.{key} must be a non-negative integer"))?;
                if !(1..=60).contains(&n) {
                    return Err("output.srt.timeout_secs must be 1..=60 seconds".into());
                }
                next.timeout_secs = n as u32;
                break;
            }
        }
        Ok(next)
    }
}

/// One workflow output (primary/secondary/tertiary or any additional output).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub name: String,
    pub kind: String,
    pub template: String,
    pub location: String,
    pub config_name: String,
    pub container: String,
    pub video_codec: String,
    pub audio_codec: String,
    pub mimir: Option<MimirOutputConfig>,
    pub srt: Option<SrtOutputConfig>,
    /// Optional reference to a persisted `OutputTemplate` id.
    pub template_id: Option<u32>,
}

impl Output {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "kind": self.kind,
            "template": self.template,
            "location": self.location,
            "config_name": self.config_name,
            "container": self.container,
            "video_codec": self.video_codec,
            "audio_codec": self.audio_codec,
            "mimir": self.mimir.as_ref().map(MimirOutputConfig::to_json),
            "srt": self.srt.as_ref().map(SrtOutputConfig::to_json),
            "template_id": self.template_id,
        })
    }
}

fn short_token(raw: &str, key: &str, max: usize) -> Result<String, String> {
    let text = raw.trim();
    if text.chars().count() > max {
        return Err(format!("{key} must be at most {max} characters"));
    }
    if text.chars().any(|c| c.is_control()) {
        return Err(format!("{key} must not contain control characters"));
    }
    Ok(text.to_string())
}

fn parse_output(oo: &serde_json::Map<String, Value>) -> Result<Output, String> {
    let name = oo.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if name.is_empty() {
        return Err("output name is required".into());
    }
    let kind = oo.get("kind").and_then(Value::as_str).unwrap_or("").to_string();
    if !OUTPUT_KINDS.contains(&kind.as_str()) {
        return Err(format!("unknown output kind '{kind}' (expected one of {OUTPUT_KINDS:?})"));
    }
    let template = match oo.get("template") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err("output template must be a string".into()),
    };
    if !template.is_empty() {
        validate_filename_pattern(&template).map_err(|e| format!("output '{name}' template: {e}"))?;
    }
    let opt_string = |key: &str, max: usize| -> Result<String, String> {
        match oo.get(key) {
            None | Some(Value::Null) => Ok(String::new()),
            Some(Value::String(s)) => short_token(s, &format!("output '{name}' {key}"), max),
            Some(_) => Err(format!("output '{name}' {key} must be a string")),
        }
    };
    let location = opt_string("location", 1024)?;
    let config_name = opt_string("config_name", 120)?;
    let container_raw = opt_string("container", 40)?;
    let container = if container_raw.is_empty() {
        if kind == "Mimir" { "mimir".to_string() } else { "mxf".to_string() }
    } else {
        if !container_raw.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')) {
            return Err(format!("output '{name}' container contains invalid characters"));
        }
        container_raw
    };
    let default_video = if matches!(kind.as_str(), "Mimir" | "HLS" | "DASH") { "h264" } else { "mpeg2video" };
    let default_audio = if matches!(kind.as_str(), "Mimir" | "HLS" | "DASH") { "aac" } else { "mp2" };
    let vc_raw = opt_string("video_codec", 40)?;
    let ac_raw = opt_string("audio_codec", 40)?;
    let check_codec = |val: &str, key: &str, name: &str| -> Result<(), String> {
        if !val.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')) {
            return Err(format!("output '{name}' {key} contains invalid characters"));
        }
        Ok(())
    };
    let video_codec = if vc_raw.is_empty() { default_video.to_string() } else { vc_raw };
    let audio_codec = if ac_raw.is_empty() { default_audio.to_string() } else { ac_raw };
    check_codec(&video_codec, "video_codec", &name)?;
    check_codec(&audio_codec, "audio_codec", &name)?;

    let mimir_cfg = match oo.get("mimir") {
        None | Some(Value::Null) => {
            if kind == "Mimir" { Some(MimirOutputConfig::default()) } else { None }
        }
        Some(v) => {
            if kind != "Mimir" {
                return Err(format!("output '{name}' mimir configuration is only valid for kind Mimir"));
            }
            Some(MimirOutputConfig::parse(v)?)
        }
    };
    let has_srt = oo.get("srt").map(|v| !v.is_null()).unwrap_or(false);
    let srt_cfg = match oo.get("srt") {
        None | Some(Value::Null) => {
            if kind == "SRT" {
                return Err(format!("output '{name}' srt configuration is required for kind SRT"));
            }
            None
        }
        Some(v) => Some(SrtOutputConfig::parse(v).map_err(|e| format!("output '{name}': {e}"))?),
    };
    let template_id = match oo.get("template_id").or_else(|| oo.get("config_template_id")) {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_u64().and_then(|n| u32::try_from(n).ok()) {
            Some(id) if id >= 1 => Some(id),
            _ => return Err(format!("output '{name}' template_id must be a positive integer")),
        },
    };
    if (kind == "SRT" || has_srt) && location.is_empty() {
        return Err(format!("output '{name}' requires a file-based output location for SRT streaming"));
    }
    Ok(Output {
        name, kind, template, location, config_name, container, video_codec, audio_codec,
        mimir: mimir_cfg, srt: srt_cfg, template_id,
    })
}

/* ------------------------- Action editor settings ------------------------- */

/// Capture Program panel settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureProgramSettings {
    pub cue_mode: String,
    pub auto_recue: bool,
    pub time_shift_secs: u32,
    pub timecode_override_enable: bool,
    pub timecode_override: String,
    pub ignore_lost_frames: bool,
    pub delete_files_on_failure: bool,
    pub enforce_required_labels: bool,
    pub create_708_caption_data: bool,
    pub process_stagger_secs: u32,
    pub restrict_input: bool,
    pub frame_type: String,
    pub frame_rate: String,
    pub warning_only: bool,
    pub enable_labels: bool,
    pub generate_variables: Vec<String>,
}

impl Default for CaptureProgramSettings {
    fn default() -> Self {
        Self {
            cue_mode: "Disabled".into(),
            auto_recue: true,
            time_shift_secs: 0,
            timecode_override_enable: false,
            timecode_override: String::new(),
            ignore_lost_frames: false,
            delete_files_on_failure: false,
            enforce_required_labels: false,
            create_708_caption_data: true,
            process_stagger_secs: 0,
            restrict_input: false,
            frame_type: String::new(),
            frame_rate: String::new(),
            warning_only: false,
            enable_labels: false,
            generate_variables: Vec::new(),
        }
    }
}

impl CaptureProgramSettings {
    pub fn to_json(&self) -> Value {
        json!({
            "cue_mode": self.cue_mode,
            "auto_recue": self.auto_recue,
            "time_shift_secs": self.time_shift_secs,
            "timecode_override_enable": self.timecode_override_enable,
            "timecode_override": self.timecode_override,
            "ignore_lost_frames": self.ignore_lost_frames,
            "delete_files_on_failure": self.delete_files_on_failure,
            "enforce_required_labels": self.enforce_required_labels,
            "create_708_caption_data": self.create_708_caption_data,
            "process_stagger_secs": self.process_stagger_secs,
            "restrict_input": self.restrict_input,
            "frame_type": self.frame_type,
            "frame_rate": self.frame_rate,
            "warning_only": self.warning_only,
            "enable_labels": self.enable_labels,
            "generate_variables": self.generate_variables,
        })
    }

    pub fn parse(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "program must be a JSON object".to_string())?;
        let known = [
            "cue_mode", "auto_recue", "time_shift_secs", "timecode_override_enable", "timecode_override",
            "ignore_lost_frames", "delete_files_on_failure", "enforce_required_labels",
            "create_708_caption_data", "process_stagger_secs", "restrict_input", "frame_type",
            "frame_rate", "warning_only", "enable_labels", "generate_variables",
        ];
        for key in o.keys() {
            if !known.contains(&key.as_str()) {
                return Err(format!("unknown program field '{key}'"));
            }
        }
        let mut next = Self::default();
        let read_bool = |key: &str| -> Result<Option<bool>, String> {
            match o.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::Bool(b)) => Ok(Some(*b)),
                Some(_) => Err(format!("program.{key} must be a boolean")),
            }
        };
        if let Some(v) = o.get("cue_mode") {
            if !v.is_null() {
                let raw = v.as_str().ok_or_else(|| "program.cue_mode must be a string".to_string())?;
                next.cue_mode = match raw.trim().to_ascii_lowercase().as_str() {
                    "disabled" | "off" => "Disabled".to_string(),
                    "enabled" | "on" => "Enabled".to_string(),
                    _ => return Err("program.cue_mode must be Disabled or Enabled".into()),
                };
            }
        }
        for (key, slot) in [
            ("auto_recue", &mut next.auto_recue),
            ("timecode_override_enable", &mut next.timecode_override_enable),
            ("ignore_lost_frames", &mut next.ignore_lost_frames),
            ("delete_files_on_failure", &mut next.delete_files_on_failure),
            ("enforce_required_labels", &mut next.enforce_required_labels),
            ("create_708_caption_data", &mut next.create_708_caption_data),
            ("restrict_input", &mut next.restrict_input),
            ("warning_only", &mut next.warning_only),
            ("enable_labels", &mut next.enable_labels),
        ] {
            if let Some(b) = read_bool(key)? {
                *slot = b;
            }
        }
        if let Some(v) = o.get("time_shift_secs") {
            if !v.is_null() {
                let n = v.as_u64().ok_or_else(|| "program.time_shift_secs must be a non-negative integer".to_string())?;
                if n > 10 { return Err("program.time_shift_secs must be 0..=10".into()); }
                next.time_shift_secs = n as u32;
            }
        }
        if let Some(v) = o.get("process_stagger_secs") {
            if !v.is_null() {
                let n = v.as_u64().ok_or_else(|| "program.process_stagger_secs must be a non-negative integer".to_string())?;
                if n > 300 { return Err("program.process_stagger_secs must be 0..=300".into()); }
                next.process_stagger_secs = n as u32;
            }
        }
        if let Some(v) = o.get("timecode_override") {
            if !v.is_null() {
                let raw = v.as_str().ok_or_else(|| "program.timecode_override must be a string".to_string())?;
                let t = raw.trim();
                if !t.is_empty() {
                    next.timecode_override = parse_timecode_loose(t).map_err(|e| format!("program.timecode_override: {e}"))?;
                }
            }
        }
        if let Some(v) = o.get("frame_type") {
            if !v.is_null() {
                let raw = v.as_str().ok_or_else(|| "program.frame_type must be a string".to_string())?;
                let t = raw.trim();
                if !t.is_empty() {
                    let canon = FRAME_TYPES.iter().find(|f| f.eq_ignore_ascii_case(t))
                        .ok_or_else(|| format!("program.frame_type must be one of {FRAME_TYPES:?}"))?;
                    next.frame_type = (*canon).to_string();
                }
            }
        }
        if let Some(v) = o.get("frame_rate") {
            if !v.is_null() {
                let raw = v.as_str().ok_or_else(|| "program.frame_rate must be a string".to_string())?;
                let t = raw.trim();
                if !t.is_empty() {
                    let canon = FRAME_RATES.iter().find(|f| **f == t)
                        .ok_or_else(|| format!("program.frame_rate must be one of {FRAME_RATES:?}"))?;
                    next.frame_rate = (*canon).to_string();
                }
            }
        }
        if let Some(v) = o.get("generate_variables") {
            if !v.is_null() {
                next.generate_variables = parse_variable_list(v, "program.generate_variables", &PROGRAM_VARIABLES)?;
            }
        }
        Ok(next)
    }
}

/// Time Code Burn-in Filter settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BurnInSettings {
    pub enable: bool,
    pub x_position: u32,
    pub y_position: u32,
    pub font_size: u32,
    pub text_color: String,
    pub background_color: String,
    pub transparency_pct: u8,
}

impl Default for BurnInSettings {
    fn default() -> Self {
        Self {
            enable: false,
            x_position: 0,
            y_position: 0,
            font_size: 24,
            text_color: "White".into(),
            background_color: "Black".into(),
            transparency_pct: 100,
        }
    }
}

fn normalize_color(raw: &str, fallback: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return fallback.to_string();
    }
    if t.starts_with('#') && (t.len() == 4 || t.len() == 7) && t[1..].chars().all(|c| c.is_ascii_hexdigit()) {
        return t.to_ascii_uppercase();
    }
    const NAMED: [&str; 9] = ["White", "Black", "Red", "Green", "Blue", "Yellow", "Cyan", "Magenta", "Orange"];
    if let Some(name) = NAMED.iter().find(|n| n.eq_ignore_ascii_case(t)) {
        return (*name).to_string();
    }
    fallback.to_string()
}

impl BurnInSettings {
    pub fn to_json(&self) -> Value {
        json!({
            "enable": self.enable,
            "x_position": self.x_position,
            "y_position": self.y_position,
            "font_size": self.font_size,
            "text_color": self.text_color,
            "background_color": self.background_color,
            "transparency": (self.transparency_pct as f64) / 100.0,
        })
    }

    pub fn parse(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "burn_in must be a JSON object".to_string())?;
        let known = ["enable", "x_position", "y_position", "font_size", "text_color", "background_color", "transparency"];
        for key in o.keys() {
            if !known.contains(&key.as_str()) {
                return Err(format!("unknown burn_in field '{key}'"));
            }
        }
        let mut next = Self::default();
        if let Some(v) = o.get("enable") {
            if !v.is_null() {
                next.enable = v.as_bool().ok_or_else(|| "burn_in.enable must be a boolean".to_string())?;
            }
        }
        let read_u32 = |key: &str, lo: u32, hi: u32| -> Result<Option<u32>, String> {
            match o.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(v) => {
                    let n = v.as_u64().ok_or_else(|| format!("burn_in.{key} must be a non-negative integer"))?;
                    if !(lo as u64..=hi as u64).contains(&n) {
                        return Err(format!("burn_in.{key} must be {lo}..={hi}"));
                    }
                    Ok(Some(n as u32))
                }
            }
        };
        if let Some(n) = read_u32("x_position", 0, 4096)? { next.x_position = n; }
        if let Some(n) = read_u32("y_position", 0, 2160)? { next.y_position = n; }
        if let Some(n) = read_u32("font_size", 6, 120)? { next.font_size = n; }
        if let Some(v) = o.get("text_color") {
            if !v.is_null() {
                let s = v.as_str().ok_or_else(|| "burn_in.text_color must be a string".to_string())?;
                next.text_color = normalize_color(s, "White");
            }
        }
        if let Some(v) = o.get("background_color") {
            if !v.is_null() {
                let s = v.as_str().ok_or_else(|| "burn_in.background_color must be a string".to_string())?;
                next.background_color = normalize_color(s, "Black");
            }
        }
        if let Some(v) = o.get("transparency") {
            if !v.is_null() {
                let n = v.as_f64().ok_or_else(|| "burn_in.transparency must be a number".to_string())?;
                if !n.is_finite() || !(0.0..=1.0).contains(&n) {
                    return Err("burn_in.transparency must be between 0.0 and 1.0".into());
                }
                next.transparency_pct = (n * 100.0).round() as u8;
            }
        }
        Ok(next)
    }
}

/// 23 Tape Action Settings (documented order: Ignore Lost Frames through Disable Tape Reel Name,
/// plus Ignore Discontinuity and Stop At End Of Tape).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TapeActionSettings {
    pub ignore_lost_frames: bool,
    pub pre_roll_secs: u32,
    pub post_roll_secs: u32,
    pub timecode_override_enable: bool,
    pub timecode_override: String,
    pub discontinuity_threshold: u32,
    pub discontinuity_cooldown_enabled: bool,
    pub discontinuity_cooldown_secs: u32,
    pub create_new_file_on_discontinuity: bool,
    pub abort_on_discontinuity: bool,
    pub ignore_frames_when_servo_not_locked: bool,
    pub create_new_file_when_servo_relocks: bool,
    pub use_duration_over_markout: bool,
    pub treat_input_as_progressive: bool,
    pub rs422_timecode_delay: i32,
    pub rewind_tape: bool,
    pub stitch_clips: bool,
    pub stitch_clip_base_name: String,
    pub stitch_behavior: String,
    pub allow_secondary_output_disabled: bool,
    pub disable_tape_reel_name: bool,
    pub ignore_discontinuity: bool,
    pub stop_at_end_of_tape: bool,
}

impl Default for TapeActionSettings {
    fn default() -> Self {
        Self {
            ignore_lost_frames: false,
            pre_roll_secs: 3,
            post_roll_secs: 0,
            timecode_override_enable: false,
            timecode_override: String::new(),
            discontinuity_threshold: 2,
            discontinuity_cooldown_enabled: false,
            discontinuity_cooldown_secs: 0,
            create_new_file_on_discontinuity: false,
            abort_on_discontinuity: false,
            ignore_frames_when_servo_not_locked: false,
            create_new_file_when_servo_relocks: false,
            use_duration_over_markout: false,
            treat_input_as_progressive: false,
            rs422_timecode_delay: 0,
            rewind_tape: false,
            stitch_clips: false,
            stitch_clip_base_name: "StitchedClip".into(),
            stitch_behavior: "Direct Convert".into(),
            allow_secondary_output_disabled: false,
            disable_tape_reel_name: false,
            ignore_discontinuity: false,
            stop_at_end_of_tape: true,
        }
    }
}

impl TapeActionSettings {
    /// JSON object with the 23 documented Tape Action Settings.
    pub fn to_json(&self) -> Value {
        json!({
            "ignore_lost_frames": self.ignore_lost_frames,
            "pre_roll_secs": self.pre_roll_secs,
            "post_roll_secs": self.post_roll_secs,
            "timecode_override_enable": self.timecode_override_enable,
            "timecode_override": self.timecode_override,
            "discontinuity_threshold": self.discontinuity_threshold,
            "discontinuity_cooldown_enabled": self.discontinuity_cooldown_enabled,
            "discontinuity_cooldown_secs": self.discontinuity_cooldown_secs,
            "create_new_file_on_discontinuity": self.create_new_file_on_discontinuity,
            "abort_on_discontinuity": self.abort_on_discontinuity,
            "ignore_frames_when_servo_not_locked": self.ignore_frames_when_servo_not_locked,
            "create_new_file_when_servo_relocks": self.create_new_file_when_servo_relocks,
            "use_duration_over_markout": self.use_duration_over_markout,
            "treat_input_as_progressive": self.treat_input_as_progressive,
            "rs422_timecode_delay": self.rs422_timecode_delay,
            "rewind_tape": self.rewind_tape,
            "stitch_clips": self.stitch_clips,
            "stitch_clip_base_name": self.stitch_clip_base_name,
            "stitch_behavior": self.stitch_behavior,
            "allow_secondary_output_disabled": self.allow_secondary_output_disabled,
            "disable_tape_reel_name": self.disable_tape_reel_name,
            "ignore_discontinuity": self.ignore_discontinuity,
            "stop_at_end_of_tape": self.stop_at_end_of_tape,
        })
    }

    pub fn parse(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "tape_action must be a JSON object".to_string())?;
        let known = [
            "ignore_lost_frames", "pre_roll_secs", "pre_roll_duration", "post_roll_secs", "post_roll_duration",
            "timecode_override_enable", "timecode_override", "discontinuity_threshold",
            "discontinuity_cooldown_enabled", "discontinuity_cooldown_secs", "discontinuity_cooldown",
            "create_new_file_on_discontinuity", "abort_on_discontinuity",
            "ignore_frames_when_servo_not_locked", "create_new_file_when_servo_relocks",
            "use_duration_over_markout", "treat_input_as_progressive", "rs422_timecode_delay",
            "rewind_tape", "stitch_clips", "stitch_clip_base_name", "stitch_behavior",
            "allow_secondary_output_disabled", "disable_tape_reel_name", "ignore_discontinuity",
            "stop_at_end_of_tape",
        ];
        for key in o.keys() {
            if !known.contains(&key.as_str()) {
                return Err(format!("unknown tape_action field '{key}'"));
            }
        }
        let mut next = Self::default();
        let read_bool = |keys: &[&str]| -> Result<Option<bool>, String> {
            for key in keys {
                if let Some(v) = o.get(*key) {
                    if v.is_null() { continue; }
                    return v.as_bool().map(Some).ok_or_else(|| format!("tape_action.{key} must be a boolean"));
                }
            }
            Ok(None)
        };
        for (keys, slot) in [
            (&["ignore_lost_frames"][..], &mut next.ignore_lost_frames),
            (&["timecode_override_enable"][..], &mut next.timecode_override_enable),
            (&["discontinuity_cooldown_enabled"][..], &mut next.discontinuity_cooldown_enabled),
            (&["create_new_file_on_discontinuity"][..], &mut next.create_new_file_on_discontinuity),
            (&["abort_on_discontinuity"][..], &mut next.abort_on_discontinuity),
            (&["ignore_frames_when_servo_not_locked"][..], &mut next.ignore_frames_when_servo_not_locked),
            (&["create_new_file_when_servo_relocks"][..], &mut next.create_new_file_when_servo_relocks),
            (&["use_duration_over_markout"][..], &mut next.use_duration_over_markout),
            (&["treat_input_as_progressive"][..], &mut next.treat_input_as_progressive),
            (&["rewind_tape"][..], &mut next.rewind_tape),
            (&["stitch_clips"][..], &mut next.stitch_clips),
            (&["allow_secondary_output_disabled"][..], &mut next.allow_secondary_output_disabled),
            (&["disable_tape_reel_name"][..], &mut next.disable_tape_reel_name),
            (&["ignore_discontinuity"][..], &mut next.ignore_discontinuity),
            (&["stop_at_end_of_tape"][..], &mut next.stop_at_end_of_tape),
        ] {
            if let Some(b) = read_bool(keys)? {
                *slot = b;
            }
        }
        let read_u32 = |keys: &[&str], lo: u32, hi: u32, label: &str| -> Result<Option<u32>, String> {
            for key in keys {
                if let Some(v) = o.get(*key) {
                    if v.is_null() { continue; }
                    let n = v.as_u64().ok_or_else(|| format!("tape_action.{key} must be a non-negative integer"))?;
                    if !(lo as u64..=hi as u64).contains(&n) {
                        return Err(format!("{label} must be {lo}..={hi}"));
                    }
                    return Ok(Some(n as u32));
                }
            }
            Ok(None)
        };
        if let Some(n) = read_u32(&["pre_roll_secs", "pre_roll_duration"], 0, 300, "tape_action.pre_roll_secs")? { next.pre_roll_secs = n; }
        if let Some(n) = read_u32(&["post_roll_secs", "post_roll_duration"], 0, 300, "tape_action.post_roll_secs")? { next.post_roll_secs = n; }
        if let Some(n) = read_u32(&["discontinuity_threshold"], 0, 100_000, "tape_action.discontinuity_threshold")? { next.discontinuity_threshold = n; }
        if let Some(n) = read_u32(&["discontinuity_cooldown_secs"], 0, 86_400, "tape_action.discontinuity_cooldown_secs")? { next.discontinuity_cooldown_secs = n; }
        if let Some(Value::Object(obj)) = o.get("discontinuity_cooldown") {
            if let Some(v) = obj.get("enabled") { if !v.is_null() { next.discontinuity_cooldown_enabled = v.as_bool().ok_or_else(|| "tape_action.discontinuity_cooldown.enabled must be a boolean".to_string())?; } }
            if let Some(v) = obj.get("secs") { if !v.is_null() {
                let n = v.as_u64().ok_or_else(|| "tape_action.discontinuity_cooldown.secs must be a non-negative integer".to_string())?;
                if n > 86_400 { return Err("tape_action.discontinuity_cooldown.secs must be 0..=86400".into()); }
                next.discontinuity_cooldown_secs = n as u32;
            } }
        } else if let Some(v) = o.get("discontinuity_cooldown") {
            if !v.is_null() {
                return Err("tape_action.discontinuity_cooldown must be an object {enabled, secs}".into());
            }
        }
        if let Some(v) = o.get("rs422_timecode_delay") {
            if !v.is_null() {
                let n = v.as_i64().ok_or_else(|| "tape_action.rs422_timecode_delay must be an integer -3..=3".to_string())?;
                if !(-3..=3).contains(&n) {
                    return Err("tape_action.rs422_timecode_delay must be -3..=3".into());
                }
                next.rs422_timecode_delay = n as i32;
            }
        }
        if let Some(v) = o.get("timecode_override") {
            if !v.is_null() {
                let raw = v.as_str().ok_or_else(|| "tape_action.timecode_override must be a string".to_string())?;
                let t = raw.trim();
                if !t.is_empty() {
                    next.timecode_override = parse_timecode_loose(t).map_err(|e| format!("tape_action.timecode_override: {e}"))?;
                }
            }
        }
        if let Some(v) = o.get("stitch_clip_base_name") {
            if !v.is_null() {
                let raw = v.as_str().ok_or_else(|| "tape_action.stitch_clip_base_name must be a string".to_string())?;
                let t = raw.trim();
                if t.chars().count() > 120 || t.chars().any(|c| c.is_control()) {
                    return Err("tape_action.stitch_clip_base_name must be at most 120 characters without control characters".into());
                }
                if !t.is_empty() {
                    next.stitch_clip_base_name = t.to_string();
                }
            }
        }
        if let Some(v) = o.get("stitch_behavior") {
            if !v.is_null() {
                let raw = v.as_str().ok_or_else(|| "tape_action.stitch_behavior must be a string".to_string())?;
                let key: String = raw.chars().filter(|c| !matches!(c, ' ' | '_' | '-')).collect::<String>().to_ascii_lowercase();
                if key != "directconvert" {
                    return Err("tape_action.stitch_behavior must be Direct Convert".into());
                }
                next.stitch_behavior = "Direct Convert".into();
            }
        }
        Ok(next)
    }
}

/// Action editor labels: unique non-empty names, max 64 entries.
pub fn parse_labels(v: &Value) -> Result<Vec<String>, String> {
    let arr = v.as_array().ok_or_else(|| "labels must be an array of strings".to_string())?;
    if arr.len() > 64 {
        return Err("labels accepts at most 64 entries".into());
    }
    let mut out: Vec<String> = Vec::new();
    for entry in arr {
        let raw = entry.as_str().ok_or_else(|| "labels entries must be strings".to_string())?;
        let t = raw.trim();
        if t.is_empty() {
            return Err("labels entries must not be empty".into());
        }
        if t.chars().count() > 64 || t.chars().any(|c| c.is_control()) {
            return Err("labels entries must be at most 64 characters without control characters".into());
        }
        if out.iter().any(|x| x == t) {
            return Err(format!("duplicate label '{t}'"));
        }
        out.push(t.to_string());
    }
    Ok(out)
}

fn parse_variable_list(v: &Value, label: &str, allowed: &[&str]) -> Result<Vec<String>, String> {
    let arr = v.as_array().ok_or_else(|| format!("{label} must be an array of strings"))?;
    let mut out = Vec::new();
    for entry in arr {
        let raw = entry.as_str().ok_or_else(|| format!("{label} entries must be strings"))?;
        let t = raw.trim();
        let canon = allowed.iter().find(|x| **x == t || t.ends_with(**x))
            .ok_or_else(|| format!("unknown variable '{t}' in {label} (allowed: {allowed:?})"))?;
        if out.iter().any(|x| x == canon) {
            return Err(format!("duplicate variable '{t}' in {label}"));
        }
        out.push((*canon).to_string());
    }
    Ok(out)
}

/// Optional output configuration templates stored on the workflow document (Capture/Tape
/// action Outputs tabs / configuration lists offered at Record, Capture Clips and Whole Tape).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputConfiguration {
    pub name: String,
    pub container: String,
    pub video_codec: String,
    pub audio_codec: String,
}

impl OutputConfiguration {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name, "container": self.container,
            "video_codec": self.video_codec, "audio_codec": self.audio_codec,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workflow {
    pub id: u32,
    pub name: String,
    pub source: String,
    pub trigger: TriggerKind,
    pub segment_minutes: u32,
    pub actions: Vec<String>,
    pub outputs: Vec<Output>,
    pub channel_group: String,
    pub labels: Vec<String>,
    pub program: CaptureProgramSettings,
    pub generate_variables: Vec<String>,
    pub tape_action: TapeActionSettings,
    pub burn_in: BurnInSettings,
    pub output_configurations: Vec<OutputConfiguration>,
    /// Optional workflow-level default reference to a persisted `OutputTemplate` id.
    pub output_template_id: Option<u32>,
}

impl Workflow {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "source": self.source,
            "trigger": {
                "kind": self.trigger.as_str(),
                "segment_minutes": self.segment_minutes,
            },
            "actions": self.actions,
            "outputs": self.outputs.iter().map(Output::to_json).collect::<Vec<_>>(),
            "channel_group": self.channel_group,
            "labels": self.labels,
            "program": self.program.to_json(),
            "generate_variables": self.generate_variables,
            "tape_action": self.tape_action.to_json(),
            "burn_in": self.burn_in.to_json(),
            "output_configurations": self.output_configurations.iter().map(OutputConfiguration::to_json).collect::<Vec<_>>(),
            "output_template_id": self.output_template_id,
        })
    }
}

pub(crate) fn parse_trigger_kind(s: &str) -> Option<TriggerKind> {
    match s {
        "Manual" => Some(TriggerKind::Manual),
        "DAI" => Some(TriggerKind::Dai),
        "RecurringSegment" => Some(TriggerKind::RecurringSegment),
        "CalDav" => Some(TriggerKind::CalDav),
        "WebService" => Some(TriggerKind::WebService),
        _ => None,
    }
}

/// Parse the `trigger` member (string or `{ "kind": ..., "segment_minutes": n }`).
pub fn parse_trigger(v: &Value) -> Result<(TriggerKind, u32), String> {
    let (kind_str, minutes) = match v {
        Value::String(s) => (s.as_str(), 0u32),
        Value::Object(o) => {
            let kind = o.get("kind").and_then(Value::as_str)
                .ok_or_else(|| "trigger.kind is required".to_string())?;
            let minutes = match o.get("segment_minutes") {
                None | Some(Value::Null) => 0,
                Some(m) => m.as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| "trigger.segment_minutes must be a non-negative integer".to_string())?,
            };
            (kind, minutes)
        }
        _ => return Err("trigger must be a kind string or an object".into()),
    };
    let kind = parse_trigger_kind(kind_str)
        .ok_or_else(|| format!("unknown trigger kind '{kind_str}'"))?;
    if kind == TriggerKind::RecurringSegment {
        if !rules::validate_recurring_segment(minutes).is_ok() {
            return Err(rules::validate_recurring_segment(minutes).unwrap_err());
        }
    } else if minutes != 0 {
        return Err("segment_minutes is only valid for RecurringSegment".into());
    }
    Ok((kind, minutes))
}

/// Validate and parse a workflow JSON document.  `id` is assigned by the engine.
pub fn parse_workflow(v: &Value, id: u32) -> Result<Workflow, String> {
    let o = v.as_object().ok_or_else(|| "workflow must be a JSON object".to_string())?;
    let name = o.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
    rules::validate_workflow_name(&name)?;
    let source = o.get("source").and_then(Value::as_str).unwrap_or("").trim().to_string();
    rules::validate_source_name(&source)?;

    let trigger_v = o.get("trigger").ok_or_else(|| "trigger is required".to_string())?;
    let (trigger, segment_minutes) = parse_trigger(trigger_v)?;

    let actions_v = o.get("actions").and_then(Value::as_array)
        .ok_or_else(|| "actions must be a non-empty array".to_string())?;
    if actions_v.is_empty() {
        return Err("actions must not be empty".into());
    }
    let mut actions: Vec<String> = Vec::new();
    for a in actions_v {
        let s = a.as_str().ok_or_else(|| "actions entries must be strings".to_string())?;
        if !WORKFLOW_ACTIONS.contains(&s) {
            return Err(format!("unknown action '{s}' (expected one of {WORKFLOW_ACTIONS:?})"));
        }
        if actions.iter().any(|x| x == s) {
            return Err(format!("duplicate action '{s}'"));
        }
        actions.push(s.to_string());
    }

    let mut outputs: Vec<Output> = Vec::new();
    if let Some(outs) = o.get("outputs") {
        let arr = outs.as_array().ok_or_else(|| "outputs must be an array".to_string())?;
        if arr.len() > 8 {
            return Err("outputs accepts at most 8 entries (Primary/Secondary/Tertiary and extras)".into());
        }
        for out in arr {
            let oo = out.as_object().ok_or_else(|| "each output must be an object".to_string())?;
            let parsed = parse_output(oo)?;
            if outputs.iter().any(|x| x.name == parsed.name) {
                return Err(format!("duplicate output name '{}'", parsed.name));
            }
            outputs.push(parsed);
        }
    }
    if actions.iter().any(|a| a == "Capture") && outputs.is_empty() {
        return Err("a Capture workflow requires at least one output".into());
    }

    let channel_group = match o.get("channel_group") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => short_token(s, "channel_group", 120)?,
        Some(_) => return Err("channel_group must be a string".into()),
    };
    let labels = match o.get("labels") {
        None | Some(Value::Null) => Vec::new(),
        Some(v) => parse_labels(v)?,
    };
    let program = match o.get("program") {
        None | Some(Value::Null) => CaptureProgramSettings::default(),
        Some(v) => CaptureProgramSettings::parse(v)?,
    };
    let generate_variables = match o.get("generate_variables") {
        None | Some(Value::Null) => Vec::new(),
        Some(v) => parse_variable_list(v, "generate_variables", &TAPE_VARIABLES)?,
    };
    let tape_action = match o.get("tape_action").or_else(|| o.get("tape_settings")) {
        None | Some(Value::Null) => TapeActionSettings::default(),
        Some(v) => TapeActionSettings::parse(v)?,
    };
    let burn_in = match o.get("burn_in") {
        None | Some(Value::Null) => BurnInSettings::default(),
        Some(v) => BurnInSettings::parse(v)?,
    };
    let mut output_configurations: Vec<OutputConfiguration> = Vec::new();
    if let Some(v) = o.get("output_configurations") {
        if !v.is_null() {
            let arr = v.as_array().ok_or_else(|| "output_configurations must be an array".to_string())?;
            if arr.len() > 32 {
                return Err("output_configurations accepts at most 32 entries".into());
            }
            for item in arr {
                let co = item.as_object().ok_or_else(|| "each output configuration must be an object".to_string())?;
                let cname = co.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
                if cname.is_empty() || cname.chars().count() > 120 || cname.chars().any(|c| c.is_control()) {
                    return Err("output configuration name is required (at most 120 characters)".into());
                }
                if output_configurations.iter().any(|x| x.name == cname) {
                    return Err(format!("duplicate output configuration name '{cname}'"));
                }
                let container = co.get("container").and_then(Value::as_str).unwrap_or("mxf").trim().to_string();
                if !CONTAINER_CHOICES.contains(&container.as_str()) {
                    return Err(format!("output configuration container '{container}' must be one of {CONTAINER_CHOICES:?}"));
                }
                let video_codec = co.get("video_codec").and_then(Value::as_str).unwrap_or("mpeg2video").trim().to_string();
                let audio_codec = co.get("audio_codec").and_then(Value::as_str).unwrap_or("mp2").trim().to_string();
                for (key, val) in [("video_codec", &video_codec), ("audio_codec", &audio_codec)] {
                    if val.is_empty() || val.chars().count() > 40 || !val.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')) {
                        return Err(format!("output configuration {key} is invalid"));
                    }
                }
                output_configurations.push(OutputConfiguration { name: cname, container, video_codec, audio_codec });
            }
        }
    }

    let output_template_id = match o.get("output_template_id").or_else(|| o.get("template_id")) {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_u64().and_then(|n| u32::try_from(n).ok()) {
            Some(id) if id >= 1 => Some(id),
            _ => return Err("output_template_id must be a positive integer".into()),
        },
    };
    Ok(Workflow {
        id, name, source, trigger, segment_minutes, actions, outputs, channel_group, labels,
        program, generate_variables, tape_action, burn_in, output_configurations, output_template_id,
    })
}

impl CaptureEngine {
    /// Parse, validate and store a workflow document.  Workflow names are unique per host.
    pub fn add_workflow_json(&mut self, v: &Value) -> Result<Workflow, String> {
        let preview_id = self.next_workflow.saturating_add(1);
        let wf = parse_workflow(v, preview_id)?;
        if self.workflows.iter().any(|w| w.name == wf.name) {
            return Err(format!("workflow name '{}' already exists", wf.name));
        }
        self.validate_workflow_template_refs(&wf)?;
        let id = self.alloc_workflow_id();
        let mut wf = wf;
        wf.id = id;
        self.workflows.push(wf.clone());
        Ok(wf)
    }

    pub fn workflow(&self, id: u32) -> Option<&Workflow> {
        self.workflows.iter().find(|w| w.id == id)
    }

    /// Replace an existing workflow document in place (keeps its id).  The new document
    /// is validated with the same rules as creation; names stay unique across workflows.
    pub fn update_workflow_json(&mut self, id: u32, v: &Value) -> Result<Workflow, String> {
        let wf = parse_workflow(v, id)?;
        if self.workflows.iter().any(|w| w.id != id && w.name == wf.name) {
            return Err(format!("workflow name '{}' already exists", wf.name));
        }
        self.validate_workflow_template_refs(&wf)?;
        match self.workflows.iter_mut().find(|w| w.id == id) {
            Some(slot) => {
                *slot = wf.clone();
                Ok(wf)
            }
            None => Err("workflow not found".into()),
        }
    }

    pub fn remove_workflow(&mut self, id: u32) -> bool {
        let before = self.workflows.len();
        self.workflows.retain(|w| w.id != id);
        self.workflows.len() != before
    }

    /// Run a workflow: reuses (or creates) the channel named after the workflow.  Web Service
    /// workflows enqueue a job (16-deep queue); every other trigger starts recording with the
    /// supplied record options (immediate, or scheduled as a queued timed job when the
    /// planned `start_offset_secs` is greater than zero).
    pub fn run_workflow(&mut self, id: u32, base_name: &str) -> Result<(u32, u64), String> {
        let opts = crate::workflow::RecordOptions {
            base_name: base_name.to_string(),
            ..crate::workflow::RecordOptions::default()
        };
        self.run_workflow_with_options(id, &opts)
    }

    /// Run a workflow with full Record dialog options (`base_name`, `timed`, `start_timecode`,
    /// `stop_timecode`, `duration_secs`, `ignore_discontinuity`).  Timed jobs carry
    /// `start_offset_secs` and, when the plan rolls to the next day, `scheduled_start_secs`.
    pub fn run_workflow_with_options(&mut self, id: u32, opts: &crate::workflow::RecordOptions) -> Result<(u32, u64), String> {
        let wf = self.workflow(id).cloned().ok_or_else(|| "workflow not found".to_string())?;
        let cid = match self.channels.iter().find(|c| c.name == wf.name) {
            Some(c) => c.id,
            None => self.add_channel(&wf.name, &wf.source, wf.trigger, wf.segment_minutes)?,
        };
        let jid = match wf.trigger {
            TriggerKind::WebService => self.queue_job(cid, &opts.base_name)?,
            _ => self.start_channel_recording(cid, opts)?,
        };
        Ok((cid, jid))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({
            "name": "SDI 1 - Capture",
            "source": "SDI 1",
            "trigger": {"kind": "RecurringSegment", "segment_minutes": 60},
            "actions": ["Capture"],
            "outputs": [{"name": "Primary", "kind": "Mimir", "template": "{base}.{index}"}]
        })
    }

    #[test]
    fn parses_workflow_and_validates() {
        let wf = parse_workflow(&sample(), 1).unwrap();
        assert_eq!(wf.trigger, TriggerKind::RecurringSegment);
        assert_eq!(wf.segment_minutes, 60);
        assert_eq!(wf.outputs[0].kind, "Mimir");
        // New defaults are populated and serialized.
        assert_eq!(wf.outputs[0].mimir.as_ref().unwrap().segment_duration_secs, 2);
        assert_eq!(wf.outputs[0].mimir.as_ref().unwrap().gops_per_segment, 1);
        assert_eq!(wf.program.cue_mode, "Disabled");
        assert!(wf.program.create_708_caption_data);
        assert_eq!(wf.tape_action.pre_roll_secs, 3);
        assert_eq!(wf.tape_action.stitch_clip_base_name, "StitchedClip");
        assert_eq!(wf.tape_action.rs422_timecode_delay, 0);
        let j = wf.to_json();
        assert_eq!(j["outputs"][0]["mimir"]["highres_bitrate"], "8M");
        assert_eq!(j["program"]["auto_recue"], true);
        assert_eq!(j["tape_action"].as_object().unwrap().len(), 23);
        assert_eq!(j["tape_action"]["stop_at_end_of_tape"], true);

        let mut bad = sample();
        bad["name"] = json!("bad/name");
        assert!(parse_workflow(&bad, 1).is_err());

        let mut bad = sample();
        bad["trigger"]["segment_minutes"] = json!(4);
        assert!(parse_workflow(&bad, 1).is_err());

        let mut bad = sample();
        bad["actions"] = json!(["Explode"]);
        assert!(parse_workflow(&bad, 1).is_err());

        let mut bad = sample();
        bad["outputs"] = json!([]);
        assert!(parse_workflow(&bad, 1).is_err());

        // trigger as a plain string is accepted
        let ok = json!({"name": "Manual 1", "source": "SDI 1", "trigger": "Manual", "actions": ["Tape"]});
        assert_eq!(parse_workflow(&ok, 2).unwrap().trigger, TriggerKind::Manual);
    }

    #[test]
    fn parses_full_mimir_srt_and_tertiary_outputs() {
        let doc = json!({
            "name": "Outputs Demo",
            "source": "SDI 1",
            "trigger": "Manual",
            "actions": ["Capture"],
            "outputs": [
                {"name": "Primary", "kind": "Mimir", "template": "{base}_{date}_{time}_{mmm}",
                 "location": "/media/primary", "config_name": "Mimir Main", "container": "mimir",
                 "video_codec": "h264", "audio_codec": "aac",
                 "mimir": {"segment_duration_secs": 4, "gops_per_segment": 2, "highres_bitrate": "10M",
                           "webproxy_bitrate": "1500k", "webproxy_width": 640, "webproxy_height": 360,
                           "audio_bitrate": "192k", "audio_channels": 4, "audio_mapping": "stereo",
                           "jpeg_quality": 70}},
                {"name": "Secondary", "kind": "SRT", "template": "{var:reel}", "location": "/media/secondary",
                 "srt": {"server": "192.0.2.10:9000", "mode": "rendezvous", "password": "0123456789ab", "timeout_secs": 15}},
                {"name": "Tertiary", "kind": "File", "template": "{base}.ts", "location": "\\\\nas\\tertiary",
                 "container": "ts", "video_codec": "mpeg2video", "audio_codec": "mp2"}
            ]
        });
        let wf = parse_workflow(&doc, 3).unwrap();
        assert_eq!(wf.outputs.len(), 3);
        let m = wf.outputs[0].mimir.as_ref().unwrap();
        assert_eq!(m.segment_duration_secs, 4);
        assert_eq!(m.gops_per_segment, 2);
        assert_eq!(m.highres_bitrate, "10M");
        assert_eq!(m.webproxy_bitrate, "1500k");
        assert_eq!(m.audio_channels, 4);
        assert_eq!(m.jpeg_quality, 70);
        let srt = wf.outputs[1].srt.as_ref().unwrap();
        assert_eq!(srt.server, "192.0.2.10:9000");
        assert_eq!(srt.mode, "Rendezvous");
        assert_eq!(srt.password, "0123456789ab");
        assert_eq!(srt.timeout_secs, 15);
        assert_eq!(wf.outputs[2].name, "Tertiary");
        assert_eq!(wf.outputs[2].location, "\\\\nas\\tertiary");
        let j = wf.to_json();
        assert_eq!(j["outputs"][2]["name"], "Tertiary");
        assert_eq!(j["outputs"][0]["mimir"]["jpeg_quality"], 70);
        assert_eq!(j["outputs"][1]["srt"]["mode"], "Rendezvous");

        // Defaults for a Mimir output without explicit config.
        let mut base = sample();
        let wf = parse_workflow(&base, 1).unwrap();
        assert_eq!(wf.outputs[0].mimir.as_ref().unwrap().webproxy_width, 640);
        assert_eq!(wf.outputs[0].mimir.as_ref().unwrap().jpeg_quality, 85);
        // Non-Mimir output without srt/mimir config.
        base["outputs"] = json!([{"name": "Primary", "kind": "File", "template": "{base}"}]);
        let wf = parse_workflow(&base, 1).unwrap();
        assert!(wf.outputs[0].mimir.is_none() && wf.outputs[0].srt.is_none());
        assert_eq!(wf.outputs[0].container, "mxf");
    }

    #[test]
    fn rejects_invalid_output_and_action_settings() {
        let mk = |outputs: Value| json!({
            "name": "Bad Demo", "source": "SDI 1", "trigger": "Manual", "actions": ["Capture"], "outputs": outputs
        });
        let file = json!({"name": "Primary", "kind": "File", "template": "{base}"});
        let bad_outputs = [
            json!([{"name": "P", "kind": "Mimir", "template": "{base}", "mimir": {"segment_duration_secs": 0}}]),
            json!([{"name": "P", "kind": "Mimir", "template": "{base}", "mimir": {"segment_duration_secs": 11}}]),
            json!([{"name": "P", "kind": "Mimir", "template": "{base}", "mimir": {"gops_per_segment": 0}}]),
            json!([{"name": "P", "kind": "Mimir", "template": "{base}", "mimir": {"gops_per_segment": 31}}]),
            json!([{"name": "P", "kind": "Mimir", "template": "{base}", "mimir": {"highres_bitrate": "fast"}}]),
            json!([{"name": "P", "kind": "Mimir", "template": "{base}", "mimir": {"highres_bitrate": "1M"}}]),
            json!([{"name": "P", "kind": "Mimir", "template": "{base}", "mimir": {"webproxy_bitrate": "3M"}}]),
            json!([{"name": "P", "kind": "Mimir", "template": "{base}", "mimir": {"audio_channels": 9}}]),
            json!([{"name": "P", "kind": "Mimir", "template": "{base}", "mimir": {"jpeg_quality": 0}}]),
            json!([{"name": "P", "kind": "Mimir", "template": "{base}", "mimir": {"jpeg_quality": 101}}]),
            json!([{"name": "P", "kind": "Mimir", "template": "{base}", "mimir": {"unknown": 1}}]),
            json!([{"name": "P", "kind": "File", "template": "{base}", "mimir": {"segment_duration_secs": 2}}]),
            json!([{"name": "P", "kind": "SRT", "template": "{base}", "location": "/out"}]),
            json!([{"name": "P", "kind": "SRT", "template": "{base}", "srt": {"server": "h:1"}}]),
            json!([{"name": "P", "kind": "SRT", "template": "{base}", "location": "/out", "srt": {"server": ""}}]),
            json!([{"name": "P", "kind": "SRT", "template": "{base}", "location": "/out", "srt": {"server": "h:1", "mode": "Bad"}}]),
            json!([{"name": "P", "kind": "SRT", "template": "{base}", "location": "/out", "srt": {"server": "h:1", "password": "short"}}]),
            json!([{"name": "P", "kind": "SRT", "template": "{base}", "location": "/out", "srt": {"server": "h:1", "password": "01234567890123456789012345678901234567890123456789012345678901234567890123456789"}}]),
            json!([{"name": "P", "kind": "SRT", "template": "{base}", "location": "/out", "srt": {"server": "h:1", "timeout_secs": 0}}]),
            json!([{"name": "P", "kind": "File", "template": "{badtoken}"}]),
            json!([{"name": "P", "kind": "File", "template": "{base"}]),
            json!([{"name": "P", "kind": "File", "template": "bad/name"}]),
            json!([{"name": "P", "kind": "Unknown"}]),
            json!([file.clone(), file.clone()]),
        ];
        for outs in bad_outputs {
            let doc = mk(outs.clone());
            assert!(parse_workflow(&doc, 1).is_err(), "outputs {outs} should be rejected");
        }
        // Program and action settings validation.
        for (key, bad_val) in [
            ("program", json!({"cue_mode": "Sometimes"})),
            ("program", json!({"time_shift_secs": 11})),
            ("program", json!({"process_stagger_secs": 301})),
            ("program", json!({"frame_type": "999p"})),
            ("program", json!({"frame_rate": "123"})),
            ("program", json!({"timecode_override": "nope"})),
            ("program", json!({"generate_variables": ["Unknown Variable"]})),
            ("program", json!({"unknown": true})),
            ("tape_action", json!({"pre_roll_secs": 301})),
            ("tape_action", json!({"post_roll_duration": 301})),
            ("tape_action", json!({"rs422_timecode_delay": 4})),
            ("tape_action", json!({"rs422_timecode_delay": -4})),
            ("tape_action", json!({"stitch_behavior": "Reencode"})),
            ("tape_action", json!({"timecode_override": "nope"})),
            ("tape_action", json!({"discontinuity_threshold": "x"})),
            ("tape_action", json!({"discontinuity_cooldown": 5})),
            ("tape_action", json!({"bogus": true})),
            ("burn_in", json!({"x_position": 4097})),
            ("burn_in", json!({"y_position": 2161})),
            ("burn_in", json!({"font_size": 5})),
            ("burn_in", json!({"font_size": 121})),
            ("burn_in", json!({"transparency": 1.5})),
            ("burn_in", json!({"transparency": -0.1})),
            ("burn_in", json!({"unknown": 1})),
            ("labels", json!(["a", "a"])),
            ("labels", json!([""])),
            ("labels", json!("not-array")),
            ("generate_variables", json!(["Nope"])),
            ("channel_group", json!(["not string"])),
        ] {
            let mut doc = json!({
                "name": "Bad Settings", "source": "SDI 1", "trigger": "Manual",
                "actions": ["Capture"], "outputs": [file.clone()]
            });
            doc[key] = bad_val.clone();
            assert!(parse_workflow(&doc, 1).is_err(), "{key}={bad_val} should be rejected");
        }
    }

    #[test]
    fn parses_action_editor_settings_and_burn_in_normalization() {
        let doc = json!({
            "name": "Tape Editor", "source": "VTR 1", "trigger": "Manual", "actions": ["Tape"],
            "channel_group": "Gallery A",
            "labels": ["Tape Name", "Operator"],
            "generate_variables": ["Is Output Stitched", "Primary Configuration", "Workflow Name"],
            "outputs": [{"name": "Primary", "kind": "File", "template": "{base}", "location": "/media/vtr"}],
            "output_configurations": [
                {"name": "MP4 1080p", "container": "mp4", "video_codec": "h264", "audio_codec": "aac"},
                {"name": "MXF OP1a", "container": "mxf", "video_codec": "mpeg2video", "audio_codec": "pcm"}
            ],
            "program": {
                "cue_mode": "enabled", "auto_recue": false, "time_shift_secs": 5,
                "timecode_override_enable": true, "timecode_override": "01:00:00:00",
                "ignore_lost_frames": true, "delete_files_on_failure": true,
                "enforce_required_labels": true, "create_708_caption_data": false,
                "process_stagger_secs": 3, "restrict_input": true, "frame_type": "1080i",
                "frame_rate": "25", "warning_only": true, "enable_labels": true,
                "generate_variables": ["Workflow Name", "Primary Filename", "Start Timecode"]
            },
            "tape_action": {
                "ignore_lost_frames": true, "pre_roll_secs": 4, "post_roll_secs": 2,
                "timecode_override_enable": true, "timecode_override": "01:00:00;00",
                "discontinuity_threshold": 5, "discontinuity_cooldown_enabled": true,
                "discontinuity_cooldown_secs": 30, "create_new_file_on_discontinuity": true,
                "abort_on_discontinuity": false, "ignore_frames_when_servo_not_locked": true,
                "create_new_file_when_servo_relocks": true, "use_duration_over_markout": true,
                "treat_input_as_progressive": true, "rs422_timecode_delay": -3, "rewind_tape": true,
                "stitch_clips": true, "stitch_clip_base_name": " MyStitch ", "stitch_behavior": "direct_convert",
                "allow_secondary_output_disabled": true, "disable_tape_reel_name": true,
                "ignore_discontinuity": true, "stop_at_end_of_tape": false
            },
            "burn_in": {
                "enable": true, "x_position": 4096, "y_position": 2160, "font_size": 120,
                "text_color": "not-a-color", "background_color": "#ff00aa", "transparency": 0.25
            }
        });
        let wf = parse_workflow(&doc, 9).unwrap();
        assert_eq!(wf.channel_group, "Gallery A");
        assert_eq!(wf.labels, vec!["Tape Name", "Operator"]);
        assert_eq!(wf.generate_variables.len(), 3);
        assert_eq!(wf.output_configurations.len(), 2);
        assert_eq!(wf.output_configurations[0].name, "MP4 1080p");
        assert_eq!(wf.program.cue_mode, "Enabled");
        assert!(!wf.program.auto_recue);
        assert_eq!(wf.program.timecode_override, "01:00:00:00");
        assert_eq!(wf.program.frame_type, "1080i");
        assert_eq!(wf.program.frame_rate, "25");
        let t = &wf.tape_action;
        assert_eq!(t.pre_roll_secs, 4);
        assert_eq!(t.post_roll_secs, 2);
        assert_eq!(t.timecode_override, "01:00:00:00");
        assert_eq!(t.discontinuity_threshold, 5);
        assert_eq!(t.discontinuity_cooldown_secs, 30);
        assert_eq!(t.rs422_timecode_delay, -3);
        assert_eq!(t.stitch_clip_base_name, "MyStitch");
        assert_eq!(t.stitch_behavior, "Direct Convert");
        assert_eq!(t.to_json().as_object().unwrap().len(), 23);
        let b = &wf.burn_in;
        assert!(b.enable);
        assert_eq!((b.x_position, b.y_position, b.font_size), (4096, 2160, 120));
        assert_eq!(b.text_color, "White"); // invalid color falls back
        assert_eq!(b.background_color, "#FF00AA");
        assert_eq!(b.transparency_pct, 25);
        assert_eq!(b.to_json()["transparency"], 0.25);
        let j = wf.to_json();
        assert_eq!(j["tape_action"].as_object().unwrap().len(), 23);
        assert_eq!(j["program"]["generate_variables"][0], "Workflow Name");

        // Invalid action settings fail.
        for (key, bad_val) in [
            ("program", json!({"cue_mode": "Sometimes"})),
            ("program", json!({"time_shift_secs": 11})),
            ("program", json!({"process_stagger_secs": 301})),
            ("program", json!({"frame_type": "999p"})),
            ("program", json!({"frame_rate": "123"})),
            ("program", json!({"timecode_override": "nope"})),
            ("program", json!({"generate_variables": ["Unknown Variable"]})),
            ("program", json!({"unknown": true})),
            ("tape_action", json!({"pre_roll_secs": 301})),
            ("tape_action", json!({"rs422_timecode_delay": 4})),
            ("tape_action", json!({"stitch_behavior": "Reencode"})),
            ("tape_action", json!({"timecode_override": "nope"})),
            ("tape_action", json!({"discontinuity_cooldown": 5})),
            ("burn_in", json!({"x_position": 4097})),
            ("burn_in", json!({"font_size": 5})),
            ("burn_in", json!({"transparency": 1.5})),
            ("labels", json!(["a", "a"])),
            ("generate_variables", json!(["Nope"])),
        ] {
            let mut bad = json!({
                "name": "Bad Editor", "source": "VTR 1", "trigger": "Manual", "actions": ["Tape"]
            });
            bad[key] = bad_val.clone();
            assert!(parse_workflow(&bad, 1).is_err(), "{key}={bad_val} should be rejected");
        }
        let mut bad = json!({
            "name": "Bad Config", "source": "VTR 1", "trigger": "Manual", "actions": ["Tape"],
            "output_configurations": [{"name": "A", "container": "bogus"}]
        });
        assert!(parse_workflow(&bad, 1).is_err());
        bad["output_configurations"] = json!([{"name": "A", "container": "mp4"}, {"name": "A", "container": "mov"}]);
        assert!(parse_workflow(&bad, 1).is_err());
    }

    #[test]
    fn filename_tokens_validate_and_render_deterministically() {
        // 2026-12-19T01:02:03.456Z = 1797642123456 ms (UTC).
        let epoch_ms = 1_797_642_123_456u64;
        let mut vars = BTreeMap::new();
        vars.insert("reel".to_string(), "Reel7".to_string());
        vars.insert("index".to_string(), "12".to_string());
        assert_eq!(
            render_filename_pattern("{workflow} - {source}_{date}-{time}.{mmm}_{var:reel}_{index}", "Base", "WF", "SRC", &vars, epoch_ms).unwrap(),
            "WF - SRC_20261219-010203.456_Reel7_12"
        );
        // Epoch 0 -> 1970-01-01 00:00:00.000 UTC.
        assert_eq!(render_filename_pattern("{date}_{time}_{mmm}", "b", "w", "s", &BTreeMap::new(), 0).unwrap(), "19700101_000000_000");
        // Legacy/index-friendly tokens and alias casing.
        assert_eq!(render_filename_pattern("{Base Name}.{index}", "B", "W", "S", &BTreeMap::new(), 0).unwrap(), "B.0");
        assert!(render_filename_pattern("", "B", "W", "S", &BTreeMap::new(), 0).is_err());
        assert_eq!(parse_timecode_loose("01:00:00;00").unwrap(), "01:00:00:00");
        assert_eq!(format_timecode(30 * 60), "00:01:00:00");
        for good in ["{base}.ts", "{base}.{index}", "{workflow}-{source}-{date}-{time}-{mmm}", "{var:source_file}", "plain.ts"] {
            assert!(validate_filename_pattern(good).is_ok(), "{good} should validate");
        }
        for bad in [
            "{unknown}", "{}", "{base", "base}", "bad/name", "a:b", "{var:}", "{base}*",
        ] {
            assert!(validate_filename_pattern(bad).is_err(), "{bad} should fail validation");
        }
        let tokens = filename_tokens_json();
        assert_eq!(tokens["tokens"].as_array().unwrap().len(), 9);
        assert_eq!(tokens["prohibited_characters"], "/ \\ : * ? \" < > |");
    }

    #[test]
    fn engine_workflow_store_and_run() {
        let mut e = CaptureEngine::new();
        let wf = e.add_workflow_json(&sample()).unwrap();
        assert_eq!(wf.id, 1);
        assert!(e.add_workflow_json(&sample()).is_err(), "duplicate name rejected");
        let (cid, jid) = e.run_workflow(1, "").unwrap();
        assert_eq!(e.channel(cid).unwrap().state.as_str(), "Recording");
        assert_eq!(e.jobs.iter().find(|j| j.id == jid).unwrap().state.as_str(), "Recording");
        assert!(e.remove_workflow(1));
        assert!(e.workflow(1).is_none());
        assert!(e.run_workflow(1, "").is_err());
    }

    #[test]
    fn engine_updates_workflow_in_place_and_allows_tape() {
        let mut e = CaptureEngine::new();
        e.add_workflow_json(&sample()).unwrap();
        let tape = json!({"name": "VTR 1 - Tape", "source": "VTR 1", "trigger": "Manual", "actions": ["Tape"]});
        e.add_workflow_json(&tape).unwrap();
        assert_eq!(e.workflows[1].actions, vec!["Tape".to_string()]);
        assert_eq!(e.workflows[1].outputs.len(), 0);

        let edited = json!({"name": "VTR 1 - Tape", "source": "VTR 2", "trigger": "Manual", "actions": ["Tape", "Capture"], "outputs": [{"name": "P", "kind": "File", "template": "{base}"}]});
        let wf = e.update_workflow_json(2, &edited).unwrap();
        assert_eq!(wf.id, 2);
        assert_eq!(wf.source, "VTR 2");
        assert_eq!(e.workflow(2).unwrap().actions, vec!["Tape".to_string(), "Capture".to_string()]);
        // renaming onto another workflow's name is rejected and leaves the document intact
        let mut clash = sample();
        clash["name"] = json!("SDI 1 - Capture");
        assert!(e.update_workflow_json(2, &clash).unwrap_err().contains("already exists"));
        assert_eq!(e.workflow(2).unwrap().source, "VTR 2");
        // invalid document rejected, missing id rejected
        assert!(e.update_workflow_json(2, &json!({"name": "x"})).is_err());
        assert!(e.update_workflow_json(9, &edited).is_err());
        assert_eq!(e.workflows.len(), 2);
    }
}
