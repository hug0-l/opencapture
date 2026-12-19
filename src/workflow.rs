//! Capture channel/job model: trigger kinds, state machine, job queue (Web Service trigger
//! queue limit 16 per host, recurring segment 5..=480 minutes) — cleanroom-spec/30 §6–7.
//! Also owns the persisted console stores kept in engine state: source definitions,
//! Live Stores, Group Portal groups and console settings.
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::groups::Group;
use crate::mimir::MAX_WEB_SERVICE_QUEUE;
use crate::rules;
use crate::schedule;
use crate::settings::Settings;
use crate::sources::Source;
use crate::storage::LiveStore;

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
pub enum ChannelState { Waiting, Queued, Recording, Pending, Complete, Failed }
impl ChannelState {
    pub fn as_str(&self) -> &'static str {
        match self {
            ChannelState::Waiting => "Waiting", ChannelState::Queued => "Queued",
            ChannelState::Recording => "Recording", ChannelState::Pending => "Pending",
            ChannelState::Complete => "Complete", ChannelState::Failed => "Failed",
        }
    }
}

/// Legal transitions (documented channels behaviour).
pub fn next_state(from: ChannelState, event: &str) -> Option<ChannelState> {
    use ChannelState::*;
    Some(match (from, event) {
        (Waiting, "queue") | (Waiting, "start") => Queued,
        (Queued, "record") | (Waiting, "record_now") | (Queued, "record_now") => Recording,
        (Recording, "stop") | (Recording, "timecode_out") => Pending,
        (Pending, "finalize") => Complete,
        (_, "error") | (_, "fail") => Failed,
        (Failed, "reset") | (Complete, "reset") => Waiting,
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
}

impl Job {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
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

/// Current Unix epoch time in seconds (fractional).  The timed-recording scheduler
/// (`tick_time`) and CalDAV queue window use epoch seconds.
pub fn unix_now_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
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
}

fn opt_bool(o: &serde_json::Map<String, Value>, key: &str) -> Result<bool, String> {
    match o.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("{key} must be a boolean")),
    }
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
        if timed && start_timecode.is_none() {
            return Err("start_timecode is required when timed is true".into());
        }
        Ok(Self { base_name, timed, start_timecode, stop_timecode, duration_secs, ignore_discontinuity })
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
        // Mark-OUT frame is excluded; round a partial second up.
        return Ok(Some((span + TIMECODE_FPS - 1) / TIMECODE_FPS));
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
    next_id: u32,
    next_job: u64,
    next_workflow: u32,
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
            groups: Vec::new(),
            settings: Settings::default(),
            mimir: crate::mimir_writer::MimirWriter::default(),
            mimir_real: None,
            mimir_real_base: 0,
            dai_triggers: BTreeMap::new(),
            snmp_agent: crate::snmp_agent::AgentRuntime::default(),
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
            id: jid, channel_id, base_name: base_name.into(), state: ChannelState::Queued,
            timed: false, start_timecode: None, stop_timecode: None, duration_secs: None,
            ignore_discontinuity: false, start_offset_secs: 0, next_day: false,
            scheduled_start_secs: None,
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
            });
            return Ok(jid);
        }
        self.apply(channel_id, "record_now")?;
        self.next_job += 1;
        let jid = self.next_job;
        self.jobs.push(Job {
            id: jid,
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
