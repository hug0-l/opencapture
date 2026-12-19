//! Capture channel/job model: trigger kinds, state machine, job queue (Web Service trigger
//! queue limit 16 per host, recurring segment 5..=480 minutes) — cleanroom-spec/30 §6–7.
//! Also owns the persisted console stores kept in engine state: source definitions,
//! Live Stores, Group Portal groups and console settings.
use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Value};

use crate::groups::Group;
use crate::mimir::MAX_WEB_SERVICE_QUEUE;
use crate::rules;
use crate::schedule;
use crate::settings::Settings;
use crate::sources::Source;
use crate::storage::{self, LiveStore, PurgePolicy, StoreCleanupStats};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerKind { Manual, Dai, RecurringSegment, CalDav, WebService }
impl TriggerKind {
    /// All trigger kinds in documentation order.
    pub const ALL: [TriggerKind; 5] = [
        TriggerKind::Manual,
        TriggerKind::Dai,
        TriggerKind::RecurringSegment,
        TriggerKind::CalDav,
        TriggerKind::WebService,
    ];
    pub fn as_str(&self) -> &'static str {
        match self {
            TriggerKind::Manual => "Manual", TriggerKind::Dai => "DAI",
            TriggerKind::RecurringSegment => "RecurringSegment",
            TriggerKind::CalDav => "CalDav", TriggerKind::WebService => "WebService",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelState { Waiting, Queued, Recording, Pending, Complete, Failed, WaitingForTape }
impl ChannelState {
    pub fn as_str(&self) -> &'static str {
        match self {
            ChannelState::Waiting => "Waiting", ChannelState::Queued => "Queued",
            ChannelState::Recording => "Recording", ChannelState::Pending => "Pending",
            ChannelState::Complete => "Complete", ChannelState::Failed => "Failed",
            ChannelState::WaitingForTape => "WaitingForTape",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim() {
            "Waiting" => ChannelState::Waiting,
            "Queued" => ChannelState::Queued,
            "Recording" => ChannelState::Recording,
            "Pending" => ChannelState::Pending,
            "Complete" => ChannelState::Complete,
            "Failed" => ChannelState::Failed,
            "WaitingForTape" => ChannelState::WaitingForTape,
            _ => return None,
        })
    }
}

/// Legal transitions (documented channels behaviour).
pub fn next_state(from: ChannelState, event: &str) -> Option<ChannelState> {
    use ChannelState::*;
    Some(match (from, event) {
        (Waiting, "queue") | (Waiting, "start") => Queued,
        (Queued, "record") | (Waiting, "record_now") | (Queued, "record_now") => Recording,
        (WaitingForTape, "resume") => Recording,
        (Recording, "stop") | (Recording, "timecode_out") | (WaitingForTape, "stop") => Pending,
        (Pending, "finalize") => Complete,
        (_, "error") | (_, "fail") => Failed,
        (Failed, "reset") | (Complete, "reset") | (WaitingForTape, "reset") => Waiting,
        _ => return None,
    })
}

pub fn valid_recurring_duration_minutes(min: u32) -> bool { (5..=480).contains(&min) }

#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub id: u32,
    pub name: String,
    pub source: String,
    pub trigger: TriggerKind,
    pub state: ChannelState,
    pub segment_minutes: u32,
    /// Optional capture binding: ffmpeg input (local path, URL, or `lavfi:<spec>`)
    /// started automatically when the channel begins recording.
    pub capture_input: Option<String>,
    /// Optional capture output file for the bound ingest worker
    /// (defaults to `data/captures/channel-<id>.ts`).
    pub capture_out: Option<String>,
    /// Optional bounded capture duration in seconds (0.1..=86400); empty = until stop.
    pub capture_seconds: Option<f64>,
}

/// A capture job created by starting or queueing a channel.  `base_name` is persisted
/// from the Record dialog / workflow run body; timed-recording options are kept with the
/// job and surfaced by `GET /api/jobs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: u64,
    /// Unix epoch seconds at which the job was created (0 = unknown; such jobs never expire).
    pub created_secs: u64,
    pub channel_id: u32,
    pub base_name: String,
    pub state: ChannelState,
    pub timed: bool,
    pub start_timecode: Option<String>,
    pub stop_timecode: Option<String>,
    pub duration_secs: Option<u64>,
    pub ignore_discontinuity: bool,
    /// Seconds from "now" until the planned start (0 = immediate).
    pub start_offset_secs: u64,
    /// True when the start timecode was more than 60 s in the past (next-day rollover).
    pub next_day: bool,
    /// Unix epoch second at which a scheduled job becomes due (`tick_time` starts it);
    /// `None` for immediate recordings and plain Web Service queue jobs.
    pub scheduled_start_secs: Option<u64>,
    /// Record dialog output location override (Live Store location / Folder Address Book entry).
    pub primary_output: Option<String>,
    pub secondary_output: Option<String>,
    /// Per-channel cue bypass selected in the Record dialog.
    pub disable_cue: bool,
}

impl Job {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "created_secs": self.created_secs,
            "channel_id": self.channel_id,
            "base_name": self.base_name,
            "state": self.state.as_str(),
            "timed": self.timed,
            "start_timecode": self.start_timecode,
            "stop_timecode": self.stop_timecode,
            "duration_secs": self.duration_secs,
            "ignore_discontinuity": self.ignore_discontinuity,
            "start_offset_secs": self.start_offset_secs,
            "next_day": self.next_day,
            "scheduled_start_secs": self.scheduled_start_secs,
            "primary_output": self.primary_output,
            "secondary_output": self.secondary_output,
            "disable_cue": self.disable_cue,
        })
    }
}

/// Nominal frame rate used for timecode arithmetic (30 fps non-drop).
pub const TIMECODE_FPS: u64 = 30;

/// Parse a `HH:MM:SS:FF` timecode into nominal frames since 00:00:00:00.
/// Hours 00–23, minutes/seconds 00–59, frames 00–29.
pub fn parse_timecode(s: &str) -> Result<u64, String> {
    let raw = s.trim();
    let parts: Vec<&str> = raw.split(':').collect();
    let bad = || format!("timecode '{raw}' must be HH:MM:SS:FF");
    if parts.len() != 4 { return Err(bad()); }
    let mut n = [0u64; 4];
    for (i, p) in parts.iter().enumerate() {
        if p.is_empty() || p.len() > 3 || !p.chars().all(|c| c.is_ascii_digit()) {
            return Err(bad());
        }
        n[i] = p.parse::<u64>().map_err(|_| bad())?;
    }
    let (h, m, sec, f) = (n[0], n[1], n[2], n[3]);
    if h > 23 || m > 59 || sec > 59 || f >= TIMECODE_FPS {
        return Err(format!(
            "timecode '{raw}' is out of range (HH 00–23, MM/SS 00–59, FF 00–{:02})",
            TIMECODE_FPS - 1
        ));
    }
    Ok(((h * 3600 + m * 60 + sec) * TIMECODE_FPS) + f)
}

/// Seconds on the 24-hour clock for a validated timecode.
pub fn timecode_seconds_of_day(s: &str) -> Result<f64, String> {
    Ok(parse_timecode(s)? as f64 / TIMECODE_FPS as f64)
}

/// Seconds since local midnight on the 24-hour clock (used for timed-recording planning).
pub fn now_seconds_of_day() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.as_secs() % 86_400) as f64 + d.subsec_nanos() as f64 / 1e9)
        .unwrap_or(0.0)
}

/// Format nominal frames since midnight as `HH:MM:SS:FF` (wraps at 24 h).
pub fn format_timecode(frames: u64) -> String {
    let day = 24 * 3600 * TIMECODE_FPS;
    let f = frames % day;
    let ff = f % TIMECODE_FPS;
    let total = f / TIMECODE_FPS;
    format!("{:02}:{:02}:{:02}:{:02}", total / 3600, (total % 3600) / 60, total % 60, ff)
}

/// Parse a timecode that may use a drop-frame `;` before the frame field (`HH:MM:SS;FF`).
/// The returned string is normalised to the canonical `HH:MM:SS:FF` form.
pub fn parse_timecode_loose(s: &str) -> Result<String, String> {
    let raw = s.trim();
    let normalised = if raw.len() >= 3 && raw.as_bytes()[raw.len() - 3] == b';' {
        format!("{}:{}", &raw[..raw.len() - 3], &raw[raw.len() - 2..])
    } else {
        raw.to_string()
    };
    parse_timecode(&normalised)?;
    Ok(normalised)
}

/// Exclusive Stop − Start span in whole seconds (Mark-OUT frame excluded, partial seconds
/// round up, wraps past midnight when Stop is earlier than Start).
pub fn timecode_span_secs(start: &str, stop: &str) -> Result<u64, String> {
    let s = parse_timecode(start)?;
    let e = parse_timecode(stop)?;
    let day = 24 * 3600 * TIMECODE_FPS;
    let span = if e > s {
        e - s
    } else if e < s {
        day - (s - e)
    } else {
        return Err("stop_timecode must differ from start_timecode".into());
    };
    Ok((span + TIMECODE_FPS - 1) / TIMECODE_FPS)
}

/// Add a whole number of seconds to a timecode (wraps at 24 h).
pub fn add_seconds_to_timecode(start: &str, secs: u64) -> Result<String, String> {
    let s = parse_timecode(start)?;
    let day = 24 * 3600 * TIMECODE_FPS;
    let delta = secs % (24 * 3600) * TIMECODE_FPS;
    Ok(format_timecode((s + delta) % day))
}

/// Current Unix epoch time in seconds (fractional).  The timed-recording scheduler
/// (`tick_time`) and CalDAV queue window use epoch seconds.
pub fn unix_now_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Whole Unix epoch seconds used as a job's creation time (drives Live Store expiry).
pub fn job_created_secs() -> u64 {
    unix_now_secs().max(0.0).floor() as u64
}

/// Optional per-request overrides for a Live Store cleanup run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoreCleanupOverrides {
    pub batch_limit: Option<u32>,
    pub purge_policy: Option<PurgePolicy>,
    pub job_expiry_hours: Option<u32>,
    pub dry_run: bool,
}

/// Record request options accepted by `POST /api/channels/{id}/record`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordOptions {
    pub base_name: String,
    pub timed: bool,
    pub start_timecode: Option<String>,
    pub stop_timecode: Option<String>,
    pub duration_secs: Option<u64>,
    pub ignore_discontinuity: bool,
    pub primary_output: Option<String>,
    pub secondary_output: Option<String>,
    pub disable_cue: bool,
}

fn opt_bool(o: &serde_json::Map<String, Value>, key: &str) -> Result<bool, String> {
    match o.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("{key} must be a boolean")),
    }
}

fn opt_location(o: &serde_json::Map<String, Value>, keys: &[&str], label: &str) -> Result<Option<String>, String> {
    for key in keys {
        match o.get(*key) {
            None | Some(Value::Null) => continue,
            Some(Value::String(s)) => {
                let t = s.trim();
                if t.is_empty() {
                    continue;
                }
                if t.chars().count() > 1024 {
                    return Err(format!("{label} must be at most 1024 characters"));
                }
                if t.chars().any(|c| c.is_control()) {
                    return Err(format!("{label} must not contain control characters"));
                }
                return Ok(Some(t.to_string()));
            }
            Some(_) => return Err(format!("{label} must be a string")),
        }
    }
    Ok(None)
}

fn opt_timecode(o: &serde_json::Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match o.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                return Ok(None);
            }
            parse_timecode(t)?;
            Ok(Some(t.to_string()))
        }
        Some(_) => Err(format!("{key} must be a timecode string HH:MM:SS:FF")),
    }
}

impl RecordOptions {
    /// Parse and validate a record request body (empty body / `{}` keeps the defaults).
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "record body must be a JSON object".to_string())?;
        let base_name = match o.get("base_name") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => {
                let t = s.trim();
                if t.chars().count() > 120 {
                    return Err("base_name must be at most 120 characters".into());
                }
                if !t.is_empty() {
                    rules::validate_source_name(t).map_err(|e| format!("invalid base_name: {e}"))?;
                }
                t.to_string()
            }
            Some(_) => return Err("base_name must be a string".into()),
        };
        let timed = opt_bool(o, "timed")?;
        let start_timecode = opt_timecode(o, "start_timecode")?;
        let stop_timecode = opt_timecode(o, "stop_timecode")?;
        let duration_secs = match o.get("duration_secs") {
            None | Some(Value::Null) => None,
            Some(v) => match v.as_u64() {
                Some(n) if n > 0 => Some(n),
                _ => return Err("duration_secs must be a positive integer".into()),
            },
        };
        let ignore_discontinuity = opt_bool(o, "ignore_discontinuity")?;
        let primary_output = opt_location(o, &["primary_output", "primary_output_location"], "primary_output")?;
        let secondary_output = opt_location(o, &["secondary_output", "secondary_output_location"], "secondary_output")?;
        let disable_cue = opt_bool(o, "disable_cue")?;
        if timed && start_timecode.is_none() {
            return Err("start_timecode is required when timed is true".into());
        }
        Ok(Self {
            base_name, timed, start_timecode, stop_timecode, duration_secs, ignore_discontinuity,
            primary_output, secondary_output, disable_cue,
        })
    }
}

/// Resolve the recording duration in seconds.  Explicit `duration_secs` (Record Duration)
/// overrides Stop; otherwise the exclusive Stop − Start timecode span is used (wrapping
/// past midnight when Stop is earlier than Start).  `None` = no automatic stop.
pub fn resolve_duration_secs(opts: &RecordOptions) -> Result<Option<u64>, String> {
    if let Some(d) = opts.duration_secs {
        return Ok(Some(d));
    }
    if let (Some(start), Some(stop)) = (&opts.start_timecode, &opts.stop_timecode) {
        // Mark-OUT frame is excluded; round a partial second up.
        return Ok(Some(timecode_span_secs(start, stop)?));
    }
    Ok(None)
}

/// Planned timed-recording window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordPlan {
    pub timed: bool,
    pub start_offset_secs: u64,
    pub next_day: bool,
    pub duration_secs: Option<u64>,
}

/// Plan a recording from validated options at `now_secs` (seconds on the 24h clock).
/// Non-timed recordings start immediately (offset 0).  Timed recordings follow the
/// documented start-timecode rule: start ≤60 s in the past (or in the future) = immediate;
/// more than 60 s in the past = next day (+24 h window).
pub fn plan_record(opts: &RecordOptions, now_secs: f64) -> Result<RecordPlan, String> {
    let duration_secs = resolve_duration_secs(opts)?;
    if !opts.timed {
        return Ok(RecordPlan { timed: false, start_offset_secs: 0, next_day: false, duration_secs });
    }
    let start_tc = opts
        .start_timecode
        .as_deref()
        .ok_or_else(|| "start_timecode is required when timed is true".to_string())?;
    let start_secs = timecode_seconds_of_day(start_tc)?;
    let window = schedule::plan_window(now_secs, start_secs, duration_secs.unwrap_or(0));
    Ok(RecordPlan {
        timed: true,
        start_offset_secs: window.start_offset_secs,
        next_day: window.next_day,
        duration_secs,
    })
}

/// Derive channel groups from the live channel list: All Channels, one group per
/// trigger kind present, and one group per source name present (with channel ids).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelGroup {
    pub key: String,
    pub name: String,
    /// `all`, `trigger` or `source`.
    pub kind: String,
    pub channel_ids: Vec<u32>,
}

impl ChannelGroup {
    pub fn count(&self) -> usize { self.channel_ids.len() }
    pub fn to_json(&self) -> Value {
        json!({
            "key": self.key,
            "name": self.name,
            "kind": self.kind,
            "count": self.channel_ids.len(),
            "channel_ids": self.channel_ids,
        })
    }
}

pub fn derive_channel_groups(channels: &[Channel]) -> Vec<ChannelGroup> {
    let mut groups = vec![ChannelGroup {
        key: "all".into(),
        name: "All Channels".into(),
        kind: "all".into(),
        channel_ids: channels.iter().map(|c| c.id).collect(),
    }];
    for trigger in TriggerKind::ALL {
        let ids: Vec<u32> = channels.iter().filter(|c| c.trigger == trigger).map(|c| c.id).collect();
        if !ids.is_empty() {
            groups.push(ChannelGroup {
                key: format!("trigger:{}", trigger.as_str()),
                name: trigger.as_str().to_string(),
                kind: "trigger".into(),
                channel_ids: ids,
            });
        }
    }
    let mut sources: Vec<&str> = channels.iter().map(|c| c.source.as_str()).collect();
    sources.sort_unstable();
    sources.dedup();
    for source in sources {
        let ids: Vec<u32> = channels.iter().filter(|c| c.source == source).map(|c| c.id).collect();
        groups.push(ChannelGroup {
            key: format!("source:{source}"),
            name: source.to_string(),
            kind: "source".into(),
            channel_ids: ids,
        });
    }
    groups
}

static NEXT_ENGINE_INSTANCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub struct CaptureEngine {
    /// Unique per-engine instance id (keys the process-local ingest worker registry so
    /// two engines in the same process never share a channel's capture worker).
    pub instance_id: u64,
    pub channels: Vec<Channel>,
    pub jobs: Vec<Job>,
    /// Workflow documents (see `crate::spec`).
    pub workflows: Vec<crate::spec::Workflow>,
    /// Source definitions created through `/api/source-defs`.
    pub source_defs: Vec<Source>,
    /// Live Stores created through `/api/stores`.
    pub stores: Vec<LiveStore>,
    /// Operator-reported disk usage (%) per Live Store name (drives `disk_state`).
    pub store_usage: BTreeMap<String, f32>,
    /// Persisted cleanup counters/history per Live Store name.
    pub store_cleanup: BTreeMap<String, StoreCleanupStats>,
    /// Persisted trigger definitions (`/api/triggers`).
    pub triggers: Vec<crate::triggers::CaptureTrigger>,
    /// Runtime stateful DAI engines keyed by trigger id (not persisted).
    pub(crate) trigger_dai: BTreeMap<u32, crate::dai::DaiTrigger>,
    pub(crate) next_trigger: u32,
    /// Group Portal groups created through `/api/groups`.
    pub groups: Vec<Group>,
    /// Persisted console settings (`/api/settings`).
    pub settings: Settings,
    /// Mimir output writer state (`/api/mimir` routes).
    pub mimir: crate::mimir_writer::MimirWriter,
    /// Real ffmpeg Mimir slicing report when `/api/mimir/start` was given a `source_file`.
    pub mimir_real: Option<Value>,
    /// Global `MimirWriter` segment index captured when `mimir_real` was produced;
    /// `/api/mimir/emit` subtracts this base to map to real files 0..N.
    pub mimir_real_base: u32,
    /// Per-channel stateful DAI (SCTE-104) triggers (`/api/channels/{id}/dai`).
    pub dai_triggers: BTreeMap<u32, crate::dai::DaiTrigger>,
    /// Own minimal SNMPv2c agent runtime (config, live view, counters).
    pub snmp_agent: crate::snmp_agent::AgentRuntime,
    /// Console UI domain state: channel options (gang/timecode/labels/variables/audio),
    /// Tape Capture tapes/clips/stitch order and the last operator resource report.
    pub console: crate::console::ConsoleState,
    next_id: u32,
    next_job: u64,
    pub(crate) next_workflow: u32,
    next_source_def: u32,
    next_group: u32,
}

impl Default for CaptureEngine {
    fn default() -> Self {
        Self {
            instance_id: NEXT_ENGINE_INSTANCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            channels: Vec::new(),
            jobs: Vec::new(),
            workflows: Vec::new(),
            source_defs: Vec::new(),
            stores: Vec::new(),
            store_usage: BTreeMap::new(),
            store_cleanup: BTreeMap::new(),
            triggers: Vec::new(),
            trigger_dai: BTreeMap::new(),
            next_trigger: 0,
            groups: Vec::new(),
            settings: Settings::default(),
            mimir: crate::mimir_writer::MimirWriter::default(),
            mimir_real: None,
            mimir_real_base: 0,
            dai_triggers: BTreeMap::new(),
            snmp_agent: crate::snmp_agent::AgentRuntime::default(),
            console: crate::console::ConsoleState::default(),
            next_id: 0,
            next_job: 0,
            next_workflow: 0,
            next_source_def: 0,
            next_group: 0,
        }
    }
}

impl CaptureEngine {
    pub fn new() -> Self { Self::default() }

    pub(crate) fn validate_workflow_template_refs(&self, wf: &crate::spec::Workflow) -> Result<(), String> {
        let check = |id: u32, label: &str| -> Result<(), String> {
            if self.console.output_template(id).is_none() {
                Err(format!("{label} references unknown output template id {id}"))
            } else {
                Ok(())
            }
        };
        if let Some(id) = wf.output_template_id {
            check(id, "output_template_id")?;
        }
        for o in &wf.outputs {
            if let Some(id) = o.template_id {
                check(id, &format!("output '{}' template_id", o.name))?;
            }
        }
        Ok(())
    }

    /// Durable JSON snapshot of engine state needed to survive a restart (channels, jobs,
    /// workflows and persisted console domain state including multi-tape capture runs and
    /// output configuration templates).
    pub fn snapshot_state(&self) -> Value {
        let channels: Vec<Value> = self.channels.iter().map(|c| json!({
            "id": c.id, "name": c.name, "source": c.source,
            "trigger": c.trigger.as_str(), "state": c.state.as_str(),
            "segment_minutes": c.segment_minutes,
            "capture_input": c.capture_input,
            "capture_out": c.capture_out,
            "capture_seconds": c.capture_seconds,
        })).collect();
        let jobs: Vec<Value> = self.jobs.iter().map(|j| j.to_json()).collect();
        let workflows: Vec<Value> = self.workflows.iter().map(|w| w.to_json()).collect();
        let stores: Vec<Value> = self.stores.iter().map(|s| {
            let mut v = s.to_json();
            if let Some(o) = v.as_object_mut() {
                o.insert("used_pct".into(), json!(self.store_usage.get(&s.name).copied().unwrap_or(0.0)));
            }
            v
        }).collect();
        let store_cleanup: serde_json::Map<String, Value> = self.store_cleanup.iter()
            .map(|(name, stats)| (name.clone(), stats.to_json()))
            .collect();
        let triggers: Vec<Value> = self.triggers.iter().map(|t| t.to_json()).collect();
        json!({
            "version": 1,
            "channels": channels,
            "jobs": jobs,
            "workflows": workflows,
            "stores": stores,
            "store_cleanup": Value::Object(store_cleanup),
            "triggers": triggers,
            "console": self.console.snapshot_json(),
            "next_ids": {
                "channel": self.next_id,
                "job": self.next_job,
                "workflow": self.next_workflow,
                "source_def": self.next_source_def,
                "group": self.next_group,
                "trigger": self.next_trigger,
            },
        })
    }

    /// Restore a snapshot created by `snapshot_state`; malformed snapshots leave the engine
    /// unchanged.
    pub fn restore_state(&mut self, v: &Value) -> Result<(), String> {
        let o = v.as_object().ok_or_else(|| "engine snapshot must be a JSON object".to_string())?;
        let mut next = CaptureEngine::new();
        next.instance_id = self.instance_id;
        if let Some(console) = o.get("console") {
            next.console.restore_snapshot(console)?;
        }
        let arr = |key: &str| -> Result<Vec<Value>, String> {
            match o.get(key) {
                None | Some(Value::Null) => Ok(Vec::new()),
                Some(Value::Array(a)) => Ok(a.clone()),
                Some(_) => Err(format!("engine snapshot {key} must be an array")),
            }
        };
        for wv in arr("workflows")? {
            let wo = wv.as_object().ok_or_else(|| "engine snapshot workflow must be an object".to_string())?;
            let id = wo.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).ok_or_else(|| "snapshot workflow id required".to_string())?;
            let wf = crate::spec::parse_workflow(&wv, id)?;
            next.validate_workflow_template_refs(&wf)?;
            if next.workflows.iter().any(|w| w.name == wf.name) {
                return Err(format!("snapshot duplicate workflow name '{}'", wf.name));
            }
            next.next_workflow = next.next_workflow.max(id);
            next.workflows.push(wf);
        }
        for cv in arr("channels")? {
            let co = cv.as_object().ok_or_else(|| "engine snapshot channel must be an object".to_string())?;
            let id = co.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).ok_or_else(|| "snapshot channel id required".to_string())?;
            let name = co.get("name").and_then(Value::as_str).ok_or_else(|| "snapshot channel name required".to_string())?.to_string();
            let source = co.get("source").and_then(Value::as_str).ok_or_else(|| "snapshot channel source required".to_string())?.to_string();
            let trigger_s = co.get("trigger").and_then(Value::as_str).ok_or_else(|| "snapshot channel trigger required".to_string())?;
            let trigger = crate::spec::parse_trigger_kind(trigger_s).ok_or_else(|| format!("snapshot unknown trigger '{trigger_s}'"))?;
            let state_s = co.get("state").and_then(Value::as_str).unwrap_or("Waiting");
            let state = ChannelState::parse(state_s).ok_or_else(|| format!("snapshot unknown channel state '{state_s}'"))?;
            let segment_minutes = co.get("segment_minutes").and_then(Value::as_u64).unwrap_or(0) as u32;
            let opt_str = |key: &str| co.get(key).and_then(Value::as_str).map(str::to_string);
            let capture_seconds = co.get("capture_seconds").and_then(Value::as_f64);
            next.channels.push(Channel {
                id, name, source, trigger, state, segment_minutes,
                capture_input: opt_str("capture_input"),
                capture_out: opt_str("capture_out"),
                capture_seconds,
            });
            next.next_id = next.next_id.max(id);
        }
        for jv in arr("jobs")? {
            let jo = jv.as_object().ok_or_else(|| "engine snapshot job must be an object".to_string())?;
            let id = jo.get("id").and_then(Value::as_u64).ok_or_else(|| "snapshot job id required".to_string())?;
            let channel_id = jo.get("channel_id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).ok_or_else(|| "snapshot job channel_id required".to_string())?;
            let state_s = jo.get("state").and_then(Value::as_str).unwrap_or("Waiting");
            let state = ChannelState::parse(state_s).ok_or_else(|| format!("snapshot unknown job state '{state_s}'"))?;
            let opt_str = |key: &str| jo.get(key).and_then(Value::as_str).map(str::to_string);
            next.jobs.push(Job {
                id,
                created_secs: jo.get("created_secs").and_then(Value::as_u64).unwrap_or(0),
                channel_id,
                base_name: jo.get("base_name").and_then(Value::as_str).unwrap_or("").to_string(),
                state,
                timed: jo.get("timed").and_then(Value::as_bool).unwrap_or(false),
                start_timecode: opt_str("start_timecode"),
                stop_timecode: opt_str("stop_timecode"),
                duration_secs: jo.get("duration_secs").and_then(Value::as_u64),
                ignore_discontinuity: jo.get("ignore_discontinuity").and_then(Value::as_bool).unwrap_or(false),
                start_offset_secs: jo.get("start_offset_secs").and_then(Value::as_u64).unwrap_or(0),
                next_day: jo.get("next_day").and_then(Value::as_bool).unwrap_or(false),
                scheduled_start_secs: jo.get("scheduled_start_secs").and_then(Value::as_u64),
                primary_output: opt_str("primary_output"),
                secondary_output: opt_str("secondary_output"),
                disable_cue: jo.get("disable_cue").and_then(Value::as_bool).unwrap_or(false),
            });
            next.next_job = next.next_job.max(id);
        }
        for sv in arr("stores")? {
            let store = LiveStore::from_json(&sv).map_err(|e| format!("snapshot store: {e}"))?;
            if next.stores.iter().any(|s| s.name == store.name) {
                return Err(format!("snapshot duplicate live store name '{}'", store.name));
            }
            let used = match sv.get("used_pct") {
                None | Some(Value::Null) => 0.0f32,
                Some(v) => v.as_f64().map(storage::validate_used_pct)
                    .ok_or_else(|| "snapshot store used_pct must be a number between 0 and 100".to_string())??,
            };
            next.store_usage.insert(store.name.clone(), used);
            next.stores.push(store);
        }
        if let Some(cleanup) = o.get("store_cleanup") {
            if !cleanup.is_null() {
                let map = cleanup.as_object().ok_or_else(|| "engine snapshot store_cleanup must be an object".to_string())?;
                for (name, stats_v) in map {
                    let stats = StoreCleanupStats::from_json(stats_v)
                        .map_err(|e| format!("snapshot store_cleanup[{name}]: {e}"))?;
                    next.store_cleanup.insert(name.clone(), stats);
                }
            }
        }
        for tv in arr("triggers")? {
            let trigger = crate::triggers::CaptureTrigger::from_json(&tv)
                .map_err(|e| format!("snapshot trigger: {e}"))?;
            if next.triggers.iter().any(|t| t.id == trigger.id) {
                return Err(format!("snapshot duplicate trigger id {}", trigger.id));
            }
            if next.triggers.iter().any(|t| t.name == trigger.name) {
                return Err(format!("snapshot duplicate trigger name '{}'", trigger.name));
            }
            crate::triggers::check_trigger_conflicts(&next.triggers, &trigger)
                .map_err(|e| format!("snapshot trigger: {e}"))?;
            if next.channel(trigger.channel_id).is_none() {
                return Err(format!("snapshot trigger '{}' references unknown channel {}", trigger.name, trigger.channel_id));
            }
            next.next_trigger = next.next_trigger.max(trigger.id);
            next.triggers.push(trigger);
        }
        if let Some(ids) = o.get("next_ids").and_then(Value::as_object) {
            if let Some(n) = ids.get("channel").and_then(Value::as_u64) { next.next_id = next.next_id.max(n as u32); }
            if let Some(n) = ids.get("job").and_then(Value::as_u64) { next.next_job = next.next_job.max(n); }
            if let Some(n) = ids.get("workflow").and_then(Value::as_u64) { next.next_workflow = next.next_workflow.max(n as u32); }
            if let Some(n) = ids.get("source_def").and_then(Value::as_u64) { next.next_source_def = next.next_source_def.max(n as u32); }
            if let Some(n) = ids.get("group").and_then(Value::as_u64) { next.next_group = next.next_group.max(n as u32); }
            if let Some(n) = ids.get("trigger").and_then(Value::as_u64) { next.next_trigger = next.next_trigger.max(n as u32); }
        }
        *self = next;
        Ok(())
    }

    /// Persist `snapshot_state` as JSON to `path` (temp file + rename).
    pub fn save_state_file(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| format!("create state dir: {e}"))?;
            }
        }
        let text = serde_json::to_string_pretty(&self.snapshot_state()).map_err(|e| format!("serialize state: {e}"))?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("write state temp: {e}"))?;
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
        std::fs::rename(&tmp, path).map_err(|e| format!("replace state file: {e}"))
    }

    /// Restore engine state from a JSON snapshot file written by `save_state_file`.
    pub fn load_state_file(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("read state file: {e}"))?;
        let v: Value = serde_json::from_str(&text).map_err(|e| format!("parse state file: {e}"))?;
        self.restore_state(&v)
    }

    /// Allocate the next workflow id (used by `crate::spec`).
    pub(crate) fn alloc_workflow_id(&mut self) -> u32 {
        self.next_workflow += 1;
        self.next_workflow
    }

    /// Allocate the next source-definition id.
    pub(crate) fn alloc_source_def_id(&mut self) -> u32 {
        self.next_source_def += 1;
        self.next_source_def
    }

    /// Allocate the next Group Portal group id.
    pub(crate) fn alloc_group_id(&mut self) -> u32 {
        self.next_group += 1;
        self.next_group
    }

    pub fn source_def(&self, id: u32) -> Option<&Source> {
        self.source_defs.iter().find(|s| s.id == id)
    }

    pub fn remove_source_def(&mut self, id: u32) -> bool {
        let before = self.source_defs.len();
        self.source_defs.retain(|s| s.id != id);
        self.source_defs.len() != before
    }

    pub fn group(&self, id: u32) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    pub fn store(&self, name: &str) -> Option<&LiveStore> {
        self.stores.iter().find(|s| s.name == name)
    }

    pub fn store_mut(&mut self, name: &str) -> Option<&mut LiveStore> {
        self.stores.iter_mut().find(|s| s.name == name)
    }

    /// Allocate the next persisted trigger id.
    pub fn alloc_trigger_id(&mut self) -> u32 {
        self.next_trigger += 1;
        self.next_trigger
    }

    /// Run one bounded Live Store cleanup (job-record purge) over terminal (Complete/Failed)
    /// jobs with a known `created_secs`.  Expired jobs are selected oldest-first per the
    /// effective expiry (store override or global settings `job_expiry_hours`, 0 disables);
    /// `OldestFirst` additionally purges the oldest remaining terminal jobs while the store's
    /// reported disk state is Critical, never exceeding `batch_limit` (1..=1000).  With
    /// `dry_run` nothing is removed and stats stay untouched; real runs record a cleanup
    /// history entry (bounded to `storage::MAX_CLEANUP_HISTORY`) for manual runs or when at
    /// least one job was purged.
    pub fn run_store_cleanup(
        &mut self,
        name: &str,
        mode: &str,
        now_secs: u64,
        ov: &StoreCleanupOverrides,
    ) -> Result<Value, String> {
        let Some(store) = self.store(name).cloned() else {
            return Err("live store not found".to_string());
        };
        let policy = ov.purge_policy.unwrap_or(store.policy.purge_policy);
        let limit = ov.batch_limit.unwrap_or(store.policy.cleanup_batch_limit);
        if limit == 0 || limit > storage::MAX_CLEANUP_BATCH_LIMIT {
            return Err(format!("batch_limit must be 1..={}", storage::MAX_CLEANUP_BATCH_LIMIT));
        }
        let effective_expiry = ov.job_expiry_hours.unwrap_or_else(|| {
            storage::effective_expiry_hours(&store.policy, self.settings.job_expiry_hours)
        });
        if effective_expiry > storage::MAX_STORE_EXPIRY_HOURS {
            return Err(format!(
                "job_expiry_hours must be 0..={}",
                storage::MAX_STORE_EXPIRY_HOURS
            ));
        }
        let warn = self.settings.warn_pct;
        let critical_pct = self.settings.critical_pct;
        let used = self.store_usage.get(name).copied().unwrap_or(0.0);
        let disk = storage::disk_state(used, warn, critical_pct);
        let critical = disk == storage::DiskState::Critical;
        let is_terminal = |j: &Job| matches!(j.state, ChannelState::Complete | ChannelState::Failed);
        let terminal_before = self.jobs.iter().filter(|j| is_terminal(j)).count();
        let terminal: Vec<(u64, u64)> = self.jobs.iter().filter(|j| is_terminal(j)).map(|j| (j.id, j.created_secs)).collect();
        let candidates = storage::select_cleanup_jobs(
            &terminal, now_secs, effective_expiry, policy, critical, limit as usize,
        );
        let ids: Vec<u64> = candidates.iter().map(|c| c.job_id).collect();
        let expired_count = candidates.iter().filter(|c| c.expired).count();
        let pressure_count = candidates.len() - expired_count;
        let mut purged = 0usize;
        let mut expired_purged = 0usize;
        let mut pressure_purged = 0usize;
        if !ov.dry_run {
            purged = ids.len();
            expired_purged = expired_count;
            pressure_purged = pressure_count;
            if purged > 0 {
                self.jobs.retain(|j| !ids.contains(&j.id));
            }
        }
        let remaining_terminal = self.jobs.iter().filter(|j| is_terminal(j)).count();
        let record = !ov.dry_run && (mode == "manual" || purged > 0);
        let run = storage::CleanupRun {
            at_secs: now_secs,
            mode: mode.to_string(),
            purged,
            expired_purged,
            pressure_purged,
            remaining_terminal,
            batch_limit: limit,
            disk_state: disk.as_str().to_string(),
        };
        if record {
            let stats = self.store_cleanup.entry(name.to_string()).or_default();
            stats.total_runs += 1;
            stats.total_purged += purged as u64;
            stats.last_cleanup_secs = Some(now_secs);
            stats.last_purged_jobs = purged;
            stats.history.insert(0, run.clone());
            stats.history.truncate(storage::MAX_CLEANUP_HISTORY);
        }
        let stats_json = self.store_cleanup.get(name).cloned().unwrap_or_default().to_json();
        Ok(json!({
            "ok": true,
            "name": name,
            "mode": mode,
            "dry_run": ov.dry_run,
            "now_secs": now_secs,
            "used_pct": used,
            "disk_state": disk.as_str(),
            "critical": critical,
            "global_job_expiry_hours": self.settings.job_expiry_hours,
            "policy_job_expiry_hours": store.policy.job_expiry_hours,
            "effective_expiry_hours": effective_expiry,
            "auto_cleanup": store.policy.auto_cleanup,
            "purge_policy": policy.as_str(),
            "batch_limit": limit,
            "candidates": candidates.iter().map(|c| json!({
                "job_id": c.job_id,
                "created_secs": c.created_secs,
                "expired": c.expired,
            })).collect::<Vec<_>>(),
            "job_ids": ids,
            "purged": purged,
            "expired_purged": expired_purged,
            "pressure_purged": pressure_purged,
            "expired_candidates": expired_count,
            "pressure_candidates": pressure_count,
            "terminal_before": terminal_before,
            "remaining_terminal": remaining_terminal,
            "recorded": record,
            "run": if record { run.to_json() } else { Value::Null },
            "stats": stats_json,
        }))
    }

    /// Automatic cleanup pass for enabled stores with `policy.auto_cleanup` enabled.  Auto
    /// runs that purge nothing are not recorded in cleanup history.  Returns the runs that
    /// actually purged at least one job.
    pub fn run_auto_store_cleanups(&mut self, now_secs: u64) -> Vec<Value> {
        let names: Vec<String> = self.stores.iter()
            .filter(|s| s.enabled && s.policy.auto_cleanup)
            .map(|s| s.name.clone())
            .collect();
        let ov = StoreCleanupOverrides::default();
        let mut out = Vec::new();
        for name in names {
            match self.run_store_cleanup(&name, "auto", now_secs, &ov) {
                Ok(v) => {
                    if v["purged"].as_u64().unwrap_or(0) > 0 {
                        out.push(v);
                    }
                }
                Err(e) => eprintln!("opencapture: auto cleanup for store '{name}' failed: {e}"),
            }
        }
        out
    }

    pub fn channel_groups(&self) -> Vec<ChannelGroup> {
        derive_channel_groups(&self.channels)
    }

    pub fn add_channel(&mut self, name: &str, source: &str, trigger: TriggerKind, segment_minutes: u32) -> Result<u32, String> {
        if trigger == TriggerKind::RecurringSegment && !valid_recurring_duration_minutes(segment_minutes) {
            return Err("Recurring Segment duration must be 5..=480 minutes".into());
        }
        self.next_id += 1;
        let id = self.next_id;
        self.channels.push(Channel {
            id, name: name.into(), source: source.into(), trigger, state: ChannelState::Waiting,
            segment_minutes: if segment_minutes == 0 { 60 } else { segment_minutes },
            capture_input: None, capture_out: None, capture_seconds: None,
        });
        Ok(id)
    }

    /// Update the optional capture binding fields of a channel.  Each argument is
    /// `None` = leave unchanged, `Some(None)` = clear, `Some(Some(v))` = set.
    pub fn set_channel_capture(
        &mut self,
        channel_id: u32,
        capture_input: Option<Option<String>>,
        capture_out: Option<Option<String>>,
        capture_seconds: Option<Option<f64>>,
    ) -> Result<(), String> {
        let ch = self.channel_mut(channel_id).ok_or_else(|| "channel not found".to_string())?;
        if let Some(v) = capture_input {
            ch.capture_input = v;
        }
        if let Some(v) = capture_out {
            ch.capture_out = v;
        }
        if let Some(v) = capture_seconds {
            ch.capture_seconds = v;
        }
        Ok(())
    }

    pub fn channel(&self, id: u32) -> Option<&Channel> { self.channels.iter().find(|c| c.id == id) }
    fn channel_mut(&mut self, id: u32) -> Option<&mut Channel> { self.channels.iter_mut().find(|c| c.id == id) }

    fn apply(&mut self, id: u32, event: &str) -> Result<ChannelState, String> {
        let ch = self.channel_mut(id).ok_or_else(|| "channel not found".to_string())?;
        let next = next_state(ch.state, event).ok_or_else(|| format!("illegal transition {}({})", ch.state.as_str(), event))?;
        ch.state = next;
        Ok(next)
    }

    /// Queue a job from a trigger (Web Service / API). Enforces the 16-deep per-host queue.
    pub fn queue_job(&mut self, channel_id: u32, base_name: &str) -> Result<u64, String> {
        let queued = self.jobs.iter().filter(|j| j.state == ChannelState::Queued).count();
        if queued >= MAX_WEB_SERVICE_QUEUE {
            return Err(format!("queue limit reached ({MAX_WEB_SERVICE_QUEUE})"));
        }
        let ch = self.channel(channel_id).ok_or_else(|| "channel not found".to_string())?;
        if ch.state != ChannelState::Waiting && ch.state != ChannelState::Queued {
            return Err(format!("channel is {}", ch.state.as_str()));
        }
        if ch.state == ChannelState::Waiting { self.apply(channel_id, "queue")?; }
        self.next_job += 1;
        let jid = self.next_job;
        self.jobs.push(Job {
            id: jid, created_secs: job_created_secs(), channel_id, base_name: base_name.into(), state: ChannelState::Queued,
            timed: false, start_timecode: None, stop_timecode: None, duration_secs: None,
            ignore_discontinuity: false, start_offset_secs: 0, next_day: false,
            scheduled_start_secs: None, primary_output: None, secondary_output: None, disable_cue: false,
        });
        Ok(jid)
    }

    pub fn start_job(&mut self, job_id: u64) -> Result<(), String> {
        let job = self.jobs.iter_mut().find(|j| j.id == job_id).ok_or_else(|| "job not found".to_string())?;
        let next = next_state(job.state, "record").ok_or_else(|| "job cannot start".to_string())?;
        job.state = next;
        let cid = job.channel_id;
        let ch = self.channel_mut(cid).ok_or_else(|| "channel not found".to_string())?;
        let cn = next_state(ch.state, "record").or_else(|| next_state(ch.state, "record_now")).ok_or_else(|| "illegal channel transition".to_string())?;
        ch.state = cn;
        Ok(())
    }

    /// Start a channel now with an empty base name (existing API behaviour).
    pub fn start_channel_now(&mut self, channel_id: u32) -> Result<u64, String> {
        self.start_channel_recording(channel_id, &RecordOptions::default())
    }

    /// Start a channel now and persist `base_name` on the created job.
    pub fn start_channel_now_named(&mut self, channel_id: u32, base_name: &str) -> Result<u64, String> {
        let opts = RecordOptions { base_name: base_name.to_string(), ..RecordOptions::default() };
        self.start_channel_recording(channel_id, &opts)
    }

    /// Start a channel recording with Record dialog options (base name, timing).
    pub fn start_channel_recording(&mut self, channel_id: u32, opts: &RecordOptions) -> Result<u64, String> {
        self.start_channel_recording_at(channel_id, opts, now_seconds_of_day())
    }

    /// Deterministic variant of `start_channel_recording` with an explicit 24h clock `now_secs`.
    /// Epoch due times are anchored at the current system clock.
    pub fn start_channel_recording_at(&mut self, channel_id: u32, opts: &RecordOptions, now_secs: f64) -> Result<u64, String> {
        self.start_channel_recording_at_epoch(channel_id, opts, now_secs, unix_now_secs())
    }

    /// Deterministic variant of `start_channel_recording` with both the 24h clock `now_secs`
    /// (used to plan the window) and the Unix epoch `now_epoch_secs` (used as the anchor for
    /// `scheduled_start_secs`).  A timed plan whose `start_offset_secs` is greater than zero
    /// (next-day rollover) is scheduled: the channel stays `Waiting` and the job is `Queued`
    /// with `scheduled_start_secs = now_epoch + offset` until `tick_time` starts it.  Immediate
    /// plans (non-timed, start in the future / ≤60 s in the past) record right away.
    pub fn start_channel_recording_at_epoch(
        &mut self,
        channel_id: u32,
        opts: &RecordOptions,
        now_secs: f64,
        now_epoch_secs: f64,
    ) -> Result<u64, String> {
        let ch = self.channel(channel_id).ok_or_else(|| "channel not found".to_string())?;
        if opts.timed && ch.trigger == TriggerKind::RecurringSegment {
            return Err("Timed Recording is not active for Recurring Segment channels".into());
        }
        let plan = plan_record(opts, now_secs)?;
        if plan.timed && plan.start_offset_secs > 0 {
            let ch = self.channel(channel_id).ok_or_else(|| "channel not found".to_string())?;
            if ch.state != ChannelState::Waiting {
                return Err(format!("channel is {}", ch.state.as_str()));
            }
            let due = now_epoch_secs.max(0.0).floor() as u64 + plan.start_offset_secs;
            self.next_job += 1;
            let jid = self.next_job;
            self.jobs.push(Job {
                id: jid,
                created_secs: job_created_secs(),
                channel_id,
                base_name: opts.base_name.clone(),
                state: ChannelState::Queued,
                timed: true,
                start_timecode: opts.start_timecode.clone(),
                stop_timecode: opts.stop_timecode.clone(),
                duration_secs: plan.duration_secs,
                ignore_discontinuity: opts.ignore_discontinuity,
                start_offset_secs: plan.start_offset_secs,
                next_day: plan.next_day,
                scheduled_start_secs: Some(due),
                primary_output: opts.primary_output.clone(),
                secondary_output: opts.secondary_output.clone(),
                disable_cue: opts.disable_cue,
            });
            return Ok(jid);
        }
        self.apply(channel_id, "record_now")?;
        self.next_job += 1;
        let jid = self.next_job;
        self.jobs.push(Job {
            id: jid,
            created_secs: job_created_secs(),
            channel_id,
            base_name: opts.base_name.clone(),
            state: ChannelState::Recording,
            timed: plan.timed,
            start_timecode: if plan.timed { opts.start_timecode.clone() } else { None },
            stop_timecode: if plan.timed { opts.stop_timecode.clone() } else { None },
            duration_secs: plan.duration_secs,
            ignore_discontinuity: opts.ignore_discontinuity,
            start_offset_secs: plan.start_offset_secs,
            next_day: plan.next_day,
            scheduled_start_secs: None,
            primary_output: opts.primary_output.clone(),
            secondary_output: opts.secondary_output.clone(),
            disable_cue: opts.disable_cue,
        });
        Ok(jid)
    }

    /// Queue a job on a `Waiting` channel for a specific Unix epoch second (used by the
    /// CalDAV intake inside the 1 h queue window).  The channel stays `Waiting` until
    /// `tick_time(now)` reaches the scheduled start.
    pub fn schedule_channel_job(
        &mut self,
        channel_id: u32,
        base_name: &str,
        start_epoch_secs: u64,
        duration_secs: Option<u64>,
        now_epoch_secs: f64,
    ) -> Result<u64, String> {
        let ch = self.channel(channel_id).ok_or_else(|| "channel not found".to_string())?;
        if ch.state != ChannelState::Waiting {
            return Err(format!("channel is {}", ch.state.as_str()));
        }
        let offset = start_epoch_secs.saturating_sub(now_epoch_secs.max(0.0).floor() as u64);
        self.next_job += 1;
        let jid = self.next_job;
        self.jobs.push(Job {
            id: jid,
            created_secs: job_created_secs(),
            channel_id,
            base_name: base_name.to_string(),
            state: ChannelState::Queued,
            timed: true,
            start_timecode: None,
            stop_timecode: None,
            duration_secs,
            ignore_discontinuity: false,
            start_offset_secs: offset,
            next_day: false,
            scheduled_start_secs: Some(start_epoch_secs),
            primary_output: None,
            secondary_output: None,
            disable_cue: false,
        });
        Ok(jid)
    }

    /// Start every `Queued` job whose `scheduled_start_secs` is due (`<= now_secs`) on a
    /// `Waiting`/`Queued` channel: the channel becomes `Recording` and the job `Recording`.
    /// Plain Web Service queue jobs (no scheduled start) are untouched.  Returns the ids
    /// of the jobs started by this tick, in job-id order; calling again is a no-op for
    /// already-started jobs (no double start).
    pub fn tick_time(&mut self, now_secs: f64) -> Vec<u64> {
        if !now_secs.is_finite() || now_secs < 0.0 {
            return Vec::new();
        }
        let due: Vec<(u64, u32)> = self
            .jobs
            .iter()
            .filter(|j| {
                j.state == ChannelState::Queued
                    && j.scheduled_start_secs.map_or(false, |s| s as f64 <= now_secs)
            })
            .map(|j| (j.id, j.channel_id))
            .collect();
        let mut started = Vec::new();
        for (jid, cid) in due {
            let can_start = matches!(
                self.channel(cid).map(|c| c.state),
                Some(ChannelState::Waiting) | Some(ChannelState::Queued)
            );
            if !can_start {
                continue;
            }
            if let Some(ch) = self.channel_mut(cid) {
                ch.state = ChannelState::Recording;
            }
            if let Some(j) = self.jobs.iter_mut().find(|j| j.id == jid) {
                j.state = ChannelState::Recording;
            }
            started.push(jid);
        }
        started
    }

    pub fn job(&self, id: u64) -> Option<&Job> {
        self.jobs.iter().find(|j| j.id == id)
    }

    pub fn stop_channel(&mut self, channel_id: u32) -> Result<(), String> {
        self.apply(channel_id, "stop")?;
        for j in self.jobs.iter_mut().filter(|j| j.channel_id == channel_id && j.state == ChannelState::Recording) {
            j.state = ChannelState::Pending;
        }
        Ok(())
    }

    pub fn complete_channel(&mut self, channel_id: u32) -> Result<(), String> {
        self.apply(channel_id, "finalize")?;
        for j in self.jobs.iter_mut().filter(|j| j.channel_id == channel_id && j.state == ChannelState::Pending) {
            j.state = ChannelState::Complete;
        }
        Ok(())
    }

    pub fn reset_channel(&mut self, channel_id: u32) -> Result<(), String> { self.apply(channel_id, "reset").map(|_| ()) }

    /// Move a channel (and the given job) into WaitingForTape at a tape boundary.
    pub fn wait_for_tape_channel(&mut self, channel_id: u32, job_id: u64) -> Result<(), String> {
        let job_pos = self.jobs.iter().position(|j| j.id == job_id).ok_or_else(|| "job not found".to_string())?;
        if self.jobs[job_pos].channel_id != channel_id {
            return Err("job does not belong to channel".into());
        }
        let ch = self.channel_mut(channel_id).ok_or_else(|| "channel not found".to_string())?;
        if !matches!(ch.state, ChannelState::Recording | ChannelState::Pending | ChannelState::Complete | ChannelState::Waiting) {
            return Err(format!("channel is {}", ch.state.as_str()));
        }
        ch.state = ChannelState::WaitingForTape;
        self.jobs[job_pos].state = ChannelState::WaitingForTape;
        Ok(())
    }

    /// Resume a WaitingForTape channel: channel and its WaitingForTape jobs return to Recording.
    pub fn resume_channel(&mut self, channel_id: u32) -> Result<(), String> {
        self.apply(channel_id, "resume")?;
        for j in self.jobs.iter_mut().filter(|j| j.channel_id == channel_id && j.state == ChannelState::WaitingForTape) {
            j.state = ChannelState::Recording;
        }
        Ok(())
    }

    /// Mark a channel Failed (downstream failure) and fail its active Queued/Recording/Pending jobs.
    pub fn fail_channel(&mut self, channel_id: u32) -> Result<(), String> {
        self.apply(channel_id, "fail")?;
        for j in self.jobs.iter_mut().filter(|j| {
            j.channel_id == channel_id
                && matches!(j.state, ChannelState::Queued | ChannelState::Recording | ChannelState::Pending | ChannelState::WaitingForTape)
        }) {
            j.state = ChannelState::Failed;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timecode_parsing_and_ranges() {
        assert_eq!(parse_timecode("00:00:00:00").unwrap(), 0);
        assert_eq!(parse_timecode("01:00:00:00").unwrap(), 30 * 3600);
        assert_eq!(parse_timecode(" 00:00:10:15 ").unwrap(), 30 * 10 + 15);
        assert_eq!(parse_timecode("23:59:59:29").unwrap(), (24 * 3600) * 30 - 1);
        for bad in ["", "00:00:00", "00:00:00:30", "24:00:00:00", "00:60:00:00", "00:00:60:00",
            "aa:00:00:00", "00:00:00:-1", "00:00:00:00:00", "1:2:3", "00:00:00:1.5"] {
            assert!(parse_timecode(bad).is_err(), "{bad:?} must be rejected");
        }
        assert!((timecode_seconds_of_day("01:00:00:00").unwrap() - 3600.0).abs() < 1e-9);
    }

    #[test]
    fn record_options_parse_and_plan() {
        let d = RecordOptions::from_json(&json!({})).unwrap();
        assert_eq!(d, RecordOptions::default());
        let o = RecordOptions::from_json(&json!({
            "base_name": " job A ",
            "timed": true,
            "start_timecode": "02:00:00:00",
            "stop_timecode": "02:00:10:00",
            "ignore_discontinuity": true
        })).unwrap();
        assert_eq!(o.base_name, "job A");
        assert!(o.timed);
        assert_eq!(resolve_duration_secs(&o).unwrap(), Some(10));
        // Record Duration overrides Stop
        let mut o2 = o.clone();
        o2.duration_secs = Some(90);
        assert_eq!(resolve_duration_secs(&o2).unwrap(), Some(90));
        // wrap past midnight: 23:59:55 -> 00:00:05 = 10 s
        let mut o3 = RecordOptions { timed: true, start_timecode: Some("23:59:55:00".into()), stop_timecode: Some("00:00:05:00".into()), ..Default::default() };
        assert_eq!(resolve_duration_secs(&o3).unwrap(), Some(10));
        // immediate when start is 30 s in the past or in the future
        let p = plan_record(&o, 2.0 * 3600.0 + 30.0).unwrap();
        assert!(p.timed && !p.next_day && p.start_offset_secs == 0 && p.duration_secs == Some(10));
        // next day when start is 120 s in the past
        let p = plan_record(&o, 2.0 * 3600.0 + 120.0).unwrap();
        assert!(p.next_day);
        assert_eq!(p.start_offset_secs, 86_400 - 120);
        // non-timed ignores start timecode for scheduling
        let p = plan_record(&d, 500.0).unwrap();
        assert!(!p.timed && !p.next_day && p.start_offset_secs == 0 && p.duration_secs.is_none());
        o3.duration_secs = Some(5);
        assert_eq!(resolve_duration_secs(&o3).unwrap(), Some(5));

        for bad in [
            json!([]),
            json!({"base_name": 5}),
            json!({"base_name": "bad/name"}),
            json!({"timed": "yes"}),
            json!({"timed": true}),
            json!({"timed": true, "start_timecode": "99:00:00:00"}),
            json!({"timed": true, "start_timecode": 5}),
            json!({"timed": true, "start_timecode": "01:00:00:00", "duration_secs": 0}),
            json!({"timed": true, "start_timecode": "01:00:00:00", "duration_secs": -3}),
            json!({"timed": true, "start_timecode": "01:00:00:00", "duration_secs": 1.5}),
            json!({"timed": true, "start_timecode": "01:00:00:00", "duration_secs": "10"}),
            json!({"timed": true, "start_timecode": "01:00:00:00", "stop_timecode": "01:00:00:00"}),
            json!({"ignore_discontinuity": 1}),
        ] {
            let parsed = RecordOptions::from_json(&bad);
            let ok = match parsed {
                Ok(opts) => plan_record(&opts, 0.0).is_ok(),
                Err(_) => false,
            };
            assert!(!ok, "{bad} must be rejected");
        }
    }

    #[test]
    fn engine_persists_base_name_and_timing() {
        let mut e = CaptureEngine::new();
        let cid = e.add_channel("ch1", "SDI 1", TriggerKind::Manual, 0).unwrap();
        let jid = e.start_channel_now_named(cid, "my_base").unwrap();
        assert_eq!(e.job(jid).unwrap().base_name, "my_base");
        assert!(!e.job(jid).unwrap().timed);
        e.stop_channel(cid).unwrap();
        e.complete_channel(cid).unwrap();
        e.reset_channel(cid).unwrap();
        let opts = RecordOptions::from_json(&json!({"base_name": "timed1", "timed": true, "start_timecode": "02:00:00:00", "duration_secs": 60})).unwrap();
        let jid = e.start_channel_recording_at(cid, &opts, 2.0 * 3600.0 + 30.0).unwrap();
        let j = e.job(jid).unwrap();
        assert_eq!(j.base_name, "timed1");
        assert!(j.timed && !j.next_day);
        assert_eq!(j.duration_secs, Some(60));
        assert_eq!(j.start_timecode.as_deref(), Some("02:00:00:00"));
        assert_eq!(j.start_offset_secs, 0);
        assert_eq!(j.to_json()["timed"], true);
        // timed on a recording channel fails without creating a job
        assert!(e.start_channel_recording(cid, &opts).is_err());
        assert_eq!(e.jobs.len(), 2);
    }

    #[test]
    fn record_dialog_extended_options_and_timecode_rules() {
        // Extended Record dialog fields parse; location aliases are accepted.
        let opts = RecordOptions::from_json(&json!({
            "base_name": "Take 1",
            "timed": true,
            "start_timecode": "02:00:00:00",
            "stop_timecode": "02:00:10:01",
            "primary_output_location": "/store/primary",
            "secondary_output": "\\\\nas\\secondary",
            "disable_cue": true,
            "ignore_discontinuity": true
        })).unwrap();
        assert_eq!(opts.primary_output.as_deref(), Some("/store/primary"));
        assert_eq!(opts.secondary_output.as_deref(), Some("\\\\nas\\secondary"));
        assert!(opts.disable_cue);
        // Mark-OUT excluded; 10 s + 1 frame rounds up to 11 s.
        assert_eq!(resolve_duration_secs(&opts).unwrap(), Some(11));
        // Record Duration overrides Stop.
        let mut o2 = opts.clone();
        o2.duration_secs = Some(4);
        assert_eq!(resolve_duration_secs(&o2).unwrap(), Some(4));
        // Start <=60 s in the past (or in the future) is immediate.
        let p = plan_record(&opts, 2.0 * 3600.0 + 60.0).unwrap();
        assert!(p.timed && !p.next_day && p.start_offset_secs == 0);
        let p = plan_record(&opts, 1.0 * 3600.0).unwrap();
        assert!(!p.next_day && p.start_offset_secs == 0);
        // Start >60 s in the past schedules the next day (+24 h window).
        let p = plan_record(&opts, 2.0 * 3600.0 + 61.0).unwrap();
        assert!(p.next_day);
        assert_eq!(p.start_offset_secs, 86_400 - 61);
        // Invalid extended fields.
        for bad in [
            json!({"primary_output": 5}),
            json!({"secondary_output": ["x"]}),
            json!({"primary_output": "a\nb"}),
            json!({"disable_cue": "true"}),
            json!({"secondary_output": "x".repeat(1025)}),
        ] {
            assert!(RecordOptions::from_json(&bad).is_err(), "{bad} must be rejected");
        }
        // format_timecode / add_seconds / loose drop-frame parser.
        assert_eq!(format_timecode(30 * 3661 + 15), "01:01:01:15");
        assert_eq!(format_timecode(30 * 86_399 + 29), "23:59:59:29");
        assert_eq!(add_seconds_to_timecode("23:59:55:00", 10).unwrap(), "00:00:05:00");
        assert_eq!(parse_timecode_loose("01:00:00;00").unwrap(), "01:00:00:00");
        assert_eq!(timecode_span_secs("01:00:00:00", "01:00:10:01").unwrap(), 11);
    }

    #[test]
    fn recurring_segment_rejects_timed_recording_and_jobs_persist_extended_fields() {
        let mut e = CaptureEngine::new();
        let rec = e.add_channel("Rec", "SDI 1", TriggerKind::RecurringSegment, 30).unwrap();
        let timed = RecordOptions::from_json(&json!({
            "timed": true, "start_timecode": "02:00:00:00", "duration_secs": 10
        })).unwrap();
        let err = e.start_channel_recording_at(rec, &timed, 0.0).unwrap_err();
        assert!(err.contains("Timed Recording is not active for Recurring Segment channels"));
        assert_eq!(e.channel(rec).unwrap().state, ChannelState::Waiting);
        assert!(e.jobs.is_empty());
        // Non-timed recording persists extended options on the job and JSON.
        let opts = RecordOptions::from_json(&json!({
            "base_name": "Take 2", "primary_output": "/p", "secondary_output": "/s", "disable_cue": true
        })).unwrap();
        let jid = e.start_channel_recording_at(rec, &opts, 0.0).unwrap();
        let j = e.job(jid).unwrap();
        assert_eq!(j.primary_output.as_deref(), Some("/p"));
        assert_eq!(j.secondary_output.as_deref(), Some("/s"));
        assert!(j.disable_cue);
        let json = j.to_json();
        assert_eq!(json["primary_output"], "/p");
        assert_eq!(json["secondary_output"], "/s");
        assert_eq!(json["disable_cue"], true);
        // Scheduled next-day job keeps extended fields too.
        let manual = e.add_channel("Man", "SDI 2", TriggerKind::Manual, 0).unwrap();
        let sched = RecordOptions::from_json(&json!({
            "base_name": "Later", "timed": true, "start_timecode": "01:00:00:00",
            "duration_secs": 30, "primary_output": "/p", "disable_cue": true
        })).unwrap();
        let sjid = e.start_channel_recording_at_epoch(manual, &sched, 2.0 * 3600.0, 500.0).unwrap();
        let sj = e.job(sjid).unwrap();
        assert_eq!(sj.state, ChannelState::Queued);
        assert_eq!(sj.primary_output.as_deref(), Some("/p"));
        assert!(sj.disable_cue);
        assert_eq!(sj.scheduled_start_secs, Some(500 + 86_400 - 3600));
        // fail_channel marks active jobs Failed; reset restores Waiting.
        e.fail_channel(manual).unwrap();
        assert_eq!(e.channel(manual).unwrap().state, ChannelState::Failed);
        assert_eq!(e.job(sjid).unwrap().state, ChannelState::Failed);
        e.reset_channel(manual).unwrap();
        assert_eq!(e.channel(manual).unwrap().state, ChannelState::Waiting);
    }

    #[test]
    fn channel_groups_are_derived_from_channels() {
        let mut e = CaptureEngine::new();
        assert_eq!(e.channel_groups().len(), 1);
        assert_eq!(e.channel_groups()[0].key, "all");
        assert_eq!(e.channel_groups()[0].count(), 0);
        e.add_channel("A", "SDI 1", TriggerKind::Manual, 0).unwrap();
        e.add_channel("B", "SDI 1", TriggerKind::WebService, 0).unwrap();
        e.add_channel("C", "SRT 1", TriggerKind::Manual, 0).unwrap();
        e.add_channel("D", "SRT 1", TriggerKind::RecurringSegment, 30).unwrap();
        let groups = e.channel_groups();
        let keys: Vec<&str> = groups.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, ["all", "trigger:Manual", "trigger:RecurringSegment", "trigger:WebService", "source:SDI 1", "source:SRT 1"]);
        assert_eq!(groups[0].channel_ids, [1, 2, 3, 4]);
        assert_eq!(groups[1].channel_ids, [1, 3]);
        assert_eq!(groups[1].name, "Manual");
        assert_eq!(groups[1].kind, "trigger");
        assert_eq!(groups[2].count(), 1);
        assert_eq!(groups[3].channel_ids, [2]);
        assert_eq!(groups[4].name, "SDI 1");
        assert_eq!(groups[4].kind, "source");
        assert_eq!(groups[4].channel_ids, [1, 2]);
        assert_eq!(groups[5].channel_ids, [3, 4]);
    }
}
