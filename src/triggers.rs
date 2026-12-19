//! Persisted trigger definitions with bounded CRUD, validation, deterministic evaluation and
//! per-trigger audit/metrics.  Trigger kinds mirror `workflow::TriggerKind` (Manual, DAI,
//! Recurring Segment, CalDAV, Web Service) and evaluation is wired to the real capture engine
//! state machine: dry-run evaluations predict the outcome without mutating anything, while
//! `apply: true` performs the same channel/job transitions the channel endpoints use.
use serde_json::{json, Value};

use crate::dai::{self, DaiAction, DaiTrigger};
use crate::rules;
use crate::schedule;
use crate::workflow::{CaptureEngine, ChannelState, RecordOptions, TriggerKind};

/// Maximum trigger definitions kept by the engine.
pub const MAX_TRIGGERS: usize = 256;
/// Retained evaluation audit entries per trigger (newest first).
pub const MAX_TRIGGER_AUDIT: usize = 20;
/// Maximum trigger name length.
pub const MAX_TRIGGER_NAME: usize = 120;
/// Maximum stored DAI rules XML size.
pub const MAX_RULES_XML_BYTES: usize = 65_536;
/// Maximum CalDAV calendar URL length.
pub const MAX_CALENDAR_URL: usize = 1024;
/// Default DAI rules used when a DAI trigger has no explicit rules XML.
pub const DEFAULT_DAI_RULES_XML: &str = r#"<triggers>
  <rule>
    <description>Default Start - Program Start</description>
    <captureaction>Start</captureaction>
    <segmentation_type_id>16</segmentation_type_id>
  </rule>
  <rule>
    <description>Default Stop - Program End</description>
    <captureaction>Stop</captureaction>
    <segmentation_type_id>17</segmentation_type_id>
  </rule>
</triggers>"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TriggerConfig {
    Manual,
    Dai { rules_xml: String },
    RecurringSegment { segment_minutes: u32, auto_start: bool, next_due_secs: u64 },
    CalDav { calendar_url: String, duration_minutes: u32, allow_manual_control: bool },
    WebService { port: u16, allow_manual_control: bool },
}

impl TriggerConfig {
    pub fn to_json(&self) -> Value {
        match self {
            TriggerConfig::Manual => json!({}),
            TriggerConfig::Dai { rules_xml } => json!({ "rules_xml": rules_xml }),
            TriggerConfig::RecurringSegment { segment_minutes, auto_start, next_due_secs } => json!({
                "segment_minutes": segment_minutes,
                "auto_start": auto_start,
                "next_due_secs": next_due_secs,
            }),
            TriggerConfig::CalDav { calendar_url, duration_minutes, allow_manual_control } => json!({
                "calendar_url": calendar_url,
                "duration_minutes": duration_minutes,
                "allow_manual_control": allow_manual_control,
            }),
            TriggerConfig::WebService { port, allow_manual_control } => json!({
                "port": port,
                "allow_manual_control": allow_manual_control,
            }),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TriggerMetrics {
    pub evaluations: u64,
    pub matches: u64,
    pub applied: u64,
    pub rejected: u64,
    pub last_eval_secs: Option<u64>,
}

impl TriggerMetrics {
    pub fn to_json(&self) -> Value {
        json!({
            "evaluations": self.evaluations,
            "matches": self.matches,
            "applied": self.applied,
            "rejected": self.rejected,
            "last_eval_secs": self.last_eval_secs,
        })
    }

    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "trigger metrics must be an object".to_string())?;
        let read = |key: &str| -> Result<u64, String> {
            match o.get(key) {
                None | Some(Value::Null) => Ok(0),
                Some(x) => x.as_u64().ok_or_else(|| format!("trigger metrics {key} must be a non-negative integer")),
            }
        };
        let last = match o.get("last_eval_secs") {
            None | Some(Value::Null) => None,
            Some(x) => Some(x.as_u64().ok_or_else(|| "trigger metrics last_eval_secs must be a non-negative integer".to_string())?),
        };
        Ok(Self {
            evaluations: read("evaluations")?,
            matches: read("matches")?,
            applied: read("applied")?,
            rejected: read("rejected")?,
            last_eval_secs: last,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TriggerAudit {
    pub at_secs: u64,
    pub apply_requested: bool,
    pub input: Value,
    pub matched: bool,
    pub outcome: String,
    pub action: Option<String>,
    pub applied: bool,
    pub reason: Option<String>,
    pub job_id: Option<u64>,
    pub channel_state: String,
}

impl TriggerAudit {
    pub fn to_json(&self) -> Value {
        json!({
            "at_secs": self.at_secs,
            "apply_requested": self.apply_requested,
            "input": self.input,
            "matched": self.matched,
            "outcome": self.outcome,
            "action": self.action,
            "applied": self.applied,
            "reason": self.reason,
            "job_id": self.job_id,
            "channel_state": self.channel_state,
        })
    }

    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "trigger audit entry must be an object".to_string())?;
        let read_u64 = |key: &str| -> Result<u64, String> {
            o.get(key).and_then(Value::as_u64).ok_or_else(|| format!("trigger audit {key} must be a non-negative integer"))
        };
        let read_bool = |key: &str| -> Result<bool, String> {
            o.get(key).and_then(Value::as_bool).ok_or_else(|| format!("trigger audit {key} must be a boolean"))
        };
        let read_opt_str = |key: &str| -> Result<Option<String>, String> {
            match o.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(s)) => Ok(Some(s.clone())),
                Some(_) => Err(format!("trigger audit {key} must be a string")),
            }
        };
        let action = read_opt_str("action")?;
        let reason = read_opt_str("reason")?;
        let job_id = match o.get("job_id") {
            None | Some(Value::Null) => None,
            Some(x) => Some(x.as_u64().ok_or_else(|| "trigger audit job_id must be a non-negative integer".to_string())?),
        };
        Ok(Self {
            at_secs: read_u64("at_secs")?,
            apply_requested: read_bool("apply_requested")?,
            input: o.get("input").cloned().unwrap_or(Value::Null),
            matched: read_bool("matched")?,
            outcome: read_opt_str("outcome")?.unwrap_or_default(),
            action,
            applied: read_bool("applied")?,
            reason,
            job_id,
            channel_state: read_opt_str("channel_state")?.unwrap_or_default(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureTrigger {
    pub id: u32,
    pub name: String,
    pub kind: TriggerKind,
    pub channel_id: u32,
    pub enabled: bool,
    pub config: TriggerConfig,
    pub metrics: TriggerMetrics,
    /// Newest-first bounded evaluation audit trail.
    pub audit: Vec<TriggerAudit>,
}

impl CaptureTrigger {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "kind": self.kind.as_str(),
            "channel_id": self.channel_id,
            "enabled": self.enabled,
            "config": self.config.to_json(),
            "metrics": self.metrics.to_json(),
            "audit": self.audit.iter().map(TriggerAudit::to_json).collect::<Vec<_>>(),
        })
    }

    /// Parse a persisted trigger snapshot entry (complete form).
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "trigger must be a JSON object".to_string())?;
        let id = o.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0)
            .ok_or_else(|| "trigger id must be a positive integer".to_string())?;
        let name = o.get("name").and_then(Value::as_str).map(str::trim).unwrap_or("").to_string();
        let kind_s = o.get("kind").and_then(Value::as_str).ok_or_else(|| "trigger kind is required".to_string())?;
        let kind = crate::spec::parse_trigger_kind(kind_s).ok_or_else(|| format!("unknown trigger kind '{kind_s}'"))?;
        let channel_id = o.get("channel_id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0)
            .ok_or_else(|| "trigger channel_id must be a positive integer".to_string())?;
        let enabled = match o.get("enabled") {
            None | Some(Value::Null) => true,
            Some(Value::Bool(b)) => *b,
            _ => return Err("trigger enabled must be a boolean".into()),
        };
        let config = parse_config(kind, o.get("config"), None, 0)?;
        let metrics = match o.get("metrics") {
            None | Some(Value::Null) => TriggerMetrics::default(),
            Some(m) => TriggerMetrics::from_json(m)?,
        };
        let mut audit = Vec::new();
        match o.get("audit") {
            None | Some(Value::Null) => {}
            Some(Value::Array(a)) => {
                if a.len() > MAX_TRIGGER_AUDIT {
                    return Err(format!("trigger audit exceeds {MAX_TRIGGER_AUDIT} entries"));
                }
                for item in a {
                    audit.push(TriggerAudit::from_json(item)?);
                }
            }
            Some(_) => return Err("trigger audit must be an array".into()),
        }
        let t = Self { id, name, kind, channel_id, enabled, config, metrics, audit };
        validate_config(&t)?;
        Ok(t)
    }

    /// Parse a create body.
    pub fn parse_new(v: &Value, now_secs: u64) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "trigger must be a JSON object".to_string())?;
        for key in o.keys() {
            if !["name", "kind", "channel_id", "enabled", "config"].contains(&key.as_str()) {
                return Err(format!("unknown trigger field '{key}'"));
            }
        }
        let name = match o.get("name") {
            Some(Value::String(s)) => s.trim().to_string(),
            Some(_) => return Err("trigger name must be a string".into()),
            None => String::new(),
        };
        let kind_s = o.get("kind").and_then(Value::as_str).ok_or_else(|| "trigger kind is required".to_string())?;
        let kind = crate::spec::parse_trigger_kind(kind_s)
            .ok_or_else(|| format!("unknown trigger kind '{kind_s}' (expected Manual, DAI, RecurringSegment, CalDav or WebService)"))?;
        let channel_id = match o.get("channel_id") {
            Some(x) => x.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0)
                .ok_or_else(|| "trigger channel_id must be a positive integer".to_string())?,
            None => return Err("trigger channel_id is required".into()),
        };
        let enabled = match o.get("enabled") {
            None | Some(Value::Null) => true,
            Some(Value::Bool(b)) => *b,
            _ => return Err("trigger enabled must be a boolean".into()),
        };
        let config = parse_config(kind, o.get("config"), None, now_secs)?;
        let t = Self { id: 0, name, kind, channel_id, enabled, config, metrics: TriggerMetrics::default(), audit: Vec::new() };
        validate_config(&t)?;
        Ok(t)
    }

    /// Apply a partial update atomically.  `config` fields are patched against the current
    /// kind when the kind is unchanged; changing kind rebuilds config defaults for the new
    /// kind (CalDAV therefore requires `config.calendar_url` in the same request).
    pub fn apply_patch(base: &Self, v: &Value, now_secs: u64) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "trigger update must be a JSON object".to_string())?;
        let mut next = base.clone();
        let mut kind_changed = false;
        let mut touched = false;
        let mut config_value: Option<&Value> = None;
        for (key, value) in o {
            match key.as_str() {
                "name" => {
                    let s = value.as_str().ok_or_else(|| "trigger name must be a string".to_string())?;
                    next.name = s.trim().to_string();
                    touched = true;
                }
                "kind" => {
                    let s = value.as_str().ok_or_else(|| "trigger kind must be a string".to_string())?;
                    let kind = crate::spec::parse_trigger_kind(s).ok_or_else(|| format!("unknown trigger kind '{s}'"))?;
                    if kind != next.kind {
                        next.kind = kind;
                        kind_changed = true;
                    }
                    touched = true;
                }
                "channel_id" => {
                    let id = value.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0)
                        .ok_or_else(|| "trigger channel_id must be a positive integer".to_string())?;
                    next.channel_id = id;
                    touched = true;
                }
                "enabled" => {
                    next.enabled = value.as_bool().ok_or_else(|| "trigger enabled must be a boolean".to_string())?;
                    touched = true;
                }
                "config" => {
                    config_value = Some(value);
                    touched = true;
                }
                other => return Err(format!("unknown trigger field '{other}'")),
            }
        }
        if !touched {
            return Err("trigger update must set at least one of name, kind, channel_id, enabled, config".into());
        }
        if kind_changed {
            next.config = parse_config(next.kind, config_value, None, now_secs)?;
        } else if let Some(cv) = config_value {
            next.config = parse_config(next.kind, Some(cv), Some(&base.config), now_secs)?;
        }
        validate_config(&next)?;
        Ok(next)
    }
}

fn check_config_keys(o: &serde_json::Map<String, Value>, allowed: &[&str], kind: &str) -> Result<(), String> {
    for key in o.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unknown config field '{key}' for {kind} trigger"));
        }
    }
    Ok(())
}

fn valid_calendar_url(url: &str) -> bool {
    if url.is_empty() || url.chars().count() > MAX_CALENDAR_URL {
        return false;
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let rest = if let Some(r) = url.strip_prefix("https://") {
        r
    } else if let Some(r) = url.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("");
    !host.is_empty() && host != ":" && !host.starts_with(':')
}

fn parse_config(
    kind: TriggerKind,
    value: Option<&Value>,
    existing: Option<&TriggerConfig>,
    now_secs: u64,
) -> Result<TriggerConfig, String> {
    let existing_matches = |pred: fn(&TriggerConfig) -> bool| -> Option<&TriggerConfig> {
        existing.filter(|c| pred(c))
    };
    let obj: Option<&serde_json::Map<String, Value>> = match value {
        None | Some(Value::Null) => None,
        Some(Value::Object(o)) => Some(o),
        Some(_) => return Err("trigger config must be a JSON object".into()),
    };
    match kind {
        TriggerKind::Manual => {
            if let Some(o) = obj {
                check_config_keys(o, &[], "Manual")?;
            }
            Ok(TriggerConfig::Manual)
        }
        TriggerKind::Dai => {
            let mut rules_xml = match existing_matches(|c| matches!(c, TriggerConfig::Dai { .. })) {
                Some(TriggerConfig::Dai { rules_xml }) => rules_xml.clone(),
                _ => DEFAULT_DAI_RULES_XML.to_string(),
            };
            if let Some(o) = obj {
                check_config_keys(o, &["rules_xml"], "DAI")?;
                if let Some(x) = o.get("rules_xml") {
                    let s = x.as_str().ok_or_else(|| "config.rules_xml must be a string".to_string())?;
                    if s.len() > MAX_RULES_XML_BYTES {
                        return Err(format!("config.rules_xml must be at most {MAX_RULES_XML_BYTES} bytes"));
                    }
                    rules_xml = s.trim().to_string();
                }
            }
            if !rules_xml.trim().is_empty() {
                dai::parse_dai_rules(&rules_xml).map_err(|e| format!("config.rules_xml: {e}"))?;
            }
            Ok(TriggerConfig::Dai { rules_xml })
        }
        TriggerKind::RecurringSegment => {
            let (mut segment_minutes, mut auto_start, mut next_due_secs) = match existing_matches(|c| matches!(c, TriggerConfig::RecurringSegment { .. })) {
                Some(TriggerConfig::RecurringSegment { segment_minutes, auto_start, next_due_secs }) => {
                    (*segment_minutes, *auto_start, *next_due_secs)
                }
                _ => (60u32, false, now_secs.saturating_add(3600)),
            };
            let mut next_due_given = false;
            let segment_before = segment_minutes;
            if let Some(o) = obj {
                check_config_keys(o, &["segment_minutes", "auto_start", "next_due_secs"], "RecurringSegment")?;
                if let Some(x) = o.get("segment_minutes") {
                    let n = x.as_u64().ok_or_else(|| "config.segment_minutes must be an integer".to_string())?;
                    segment_minutes = u32::try_from(n).map_err(|_| "config.segment_minutes is out of range".to_string())?;
                }
                if let Some(x) = o.get("auto_start") {
                    auto_start = x.as_bool().ok_or_else(|| "config.auto_start must be a boolean".to_string())?;
                }
                if let Some(x) = o.get("next_due_secs") {
                    next_due_secs = x.as_u64().ok_or_else(|| "config.next_due_secs must be a non-negative integer".to_string())?;
                    next_due_given = true;
                }
            }
            if !rules::validate_recurring_segment(segment_minutes).is_ok() {
                return Err(format!(
                    "config.segment_minutes must be {}..={} minutes",
                    rules::RECURRING_MIN_MINUTES, rules::RECURRING_MAX_MINUTES
                ));
            }
            if !next_due_given && (existing.is_none() || segment_before != segment_minutes) {
                next_due_secs = now_secs.saturating_add(u64::from(segment_minutes) * 60);
            }
            Ok(TriggerConfig::RecurringSegment { segment_minutes, auto_start, next_due_secs })
        }
        TriggerKind::CalDav => {
            let (mut calendar_url, mut duration_minutes, mut allow_manual_control) = match existing_matches(|c| matches!(c, TriggerConfig::CalDav { .. })) {
                Some(TriggerConfig::CalDav { calendar_url, duration_minutes, allow_manual_control }) => {
                    (calendar_url.clone(), *duration_minutes, *allow_manual_control)
                }
                _ => (String::new(), 30u32, true),
            };
            if let Some(o) = obj {
                check_config_keys(o, &["calendar_url", "duration_minutes", "allow_manual_control"], "CalDav")?;
                if let Some(x) = o.get("calendar_url") {
                    calendar_url = x.as_str().ok_or_else(|| "config.calendar_url must be a string".to_string())?.trim().to_string();
                }
                if let Some(x) = o.get("duration_minutes") {
                    let n = x.as_u64().ok_or_else(|| "config.duration_minutes must be an integer".to_string())?;
                    duration_minutes = u32::try_from(n).map_err(|_| "config.duration_minutes is out of range".to_string())?;
                }
                if let Some(x) = o.get("allow_manual_control") {
                    allow_manual_control = x.as_bool().ok_or_else(|| "config.allow_manual_control must be a boolean".to_string())?;
                }
            }
            Ok(TriggerConfig::CalDav { calendar_url, duration_minutes, allow_manual_control })
        }
        TriggerKind::WebService => {
            let (mut port, mut allow_manual_control) = match existing_matches(|c| matches!(c, TriggerConfig::WebService { .. })) {
                Some(TriggerConfig::WebService { port, allow_manual_control }) => (*port, *allow_manual_control),
                _ => (schedule::WEB_SERVICE_DEFAULT_PORT, true),
            };
            if let Some(o) = obj {
                check_config_keys(o, &["port", "allow_manual_control"], "WebService")?;
                if let Some(x) = o.get("port") {
                    let n = x.as_u64().ok_or_else(|| "config.port must be an integer".to_string())?;
                    port = u16::try_from(n).ok().filter(|p| *p > 0)
                        .ok_or_else(|| "config.port must be 1..=65535".to_string())?;
                }
                if let Some(x) = o.get("allow_manual_control") {
                    allow_manual_control = x.as_bool().ok_or_else(|| "config.allow_manual_control must be a boolean".to_string())?;
                }
            }
            Ok(TriggerConfig::WebService { port, allow_manual_control })
        }
    }
}

/// Validate the intrinsic fields/config of a trigger (name rules, kind bounds, rules XML,
/// calendar URL, reserved WebService ports).  Does not check cross-trigger conflicts.
pub fn validate_config(t: &CaptureTrigger) -> Result<(), String> {
    let name = t.name.trim();
    if name.is_empty() {
        return Err("trigger name is required".into());
    }
    if name.chars().count() > MAX_TRIGGER_NAME {
        return Err(format!("trigger name must be at most {MAX_TRIGGER_NAME} characters"));
    }
    rules::validate_workflow_name(name).map_err(|e| format!("invalid trigger name: {e}"))?;
    if t.channel_id == 0 {
        return Err("trigger channel_id must be a positive integer".into());
    }
    match (&t.kind, &t.config) {
        (TriggerKind::Manual, TriggerConfig::Manual) => Ok(()),
        (TriggerKind::Dai, TriggerConfig::Dai { rules_xml }) => {
            if rules_xml.len() > MAX_RULES_XML_BYTES {
                return Err(format!("config.rules_xml must be at most {MAX_RULES_XML_BYTES} bytes"));
            }
            if !rules_xml.trim().is_empty() {
                dai::parse_dai_rules(rules_xml).map_err(|e| format!("config.rules_xml: {e}"))?;
            }
            Ok(())
        }
        (TriggerKind::RecurringSegment, TriggerConfig::RecurringSegment { segment_minutes, .. }) => {
            rules::validate_recurring_segment(*segment_minutes)
                .map_err(|_| format!(
                    "config.segment_minutes must be {}..={} minutes",
                    rules::RECURRING_MIN_MINUTES, rules::RECURRING_MAX_MINUTES
                ))
        }
        (TriggerKind::CalDav, TriggerConfig::CalDav { calendar_url, duration_minutes, .. }) => {
            if !valid_calendar_url(calendar_url) {
                return Err("config.calendar_url must be an http:// or https:// URL".into());
            }
            if !schedule::valid_caldav_duration(*duration_minutes) {
                return Err(format!(
                    "config.duration_minutes must be {}..={} minutes",
                    schedule::CALDAV_MIN_MINUTES, schedule::CALDAV_MAX_MINUTES
                ));
            }
            Ok(())
        }
        (TriggerKind::WebService, TriggerConfig::WebService { port, .. }) => {
            if *port == 0 {
                return Err("config.port must be 1..=65535".into());
            }
            if !schedule::web_service_port_allowed(*port) {
                return Err(format!(
                    "config.port {port} is reserved for another OpenCapture service (reserved: {:?})",
                    schedule::RESERVED_WEB_SERVICE_PORTS
                ));
            }
            Ok(())
        }
        _ => Err("trigger kind and config do not match".into()),
    }
}

/// Cross-trigger invariants: unique names and unique WebService ports.  Returns a conflict
/// message (HTTP 409) when `candidate` collides with another trigger in `existing`.
pub fn check_trigger_conflicts(existing: &[CaptureTrigger], candidate: &CaptureTrigger) -> Result<(), String> {
    if existing.iter().any(|t| t.id != candidate.id && t.name == candidate.name) {
        return Err(format!("trigger name '{}' already exists", candidate.name));
    }
    if let TriggerConfig::WebService { port: p, .. } = candidate.config {
        if let Some(other) = existing.iter().find(|t| t.id != candidate.id && matches!(t.config, TriggerConfig::WebService { port, .. } if port == p)) {
            return Err(format!("port {p} is already used by trigger '{}'", other.name));
        }
    }
    Ok(())
}

/// API view of a trigger including the bound channel name/state, effective DAI rules and
/// runtime DAI armed/recording state.
pub fn trigger_view(engine: &CaptureEngine, t: &CaptureTrigger) -> Value {
    let mut v = t.to_json();
    let ch = engine.channel(t.channel_id);
    if let Some(o) = v.as_object_mut() {
        o.insert("channel_name".into(), json!(ch.map(|c| c.name.clone()).unwrap_or_default()));
        o.insert("channel_state".into(), json!(ch.map(|c| c.state.as_str().to_string()).unwrap_or_default()));
        let rules_xml = match &t.config {
            TriggerConfig::Dai { rules_xml } if !rules_xml.trim().is_empty() => rules_xml.clone(),
            TriggerConfig::Dai { .. } => DEFAULT_DAI_RULES_XML.to_string(),
            _ => String::new(),
        };
        if t.kind == TriggerKind::Dai {
            let parsed = dai::parse_dai_rules(&rules_xml).ok();
            o.insert("rules_xml_effective".into(), json!(rules_xml));
            o.insert("rules_count".into(), json!(parsed.as_ref().map(|r| r.len()).unwrap_or(0)));
            let runtime = engine.trigger_dai.get(&t.id);
            o.insert("runtime".into(), json!({
                "recording": runtime.map(|d| d.is_recording()).unwrap_or(false),
                "armed_event_id": runtime.and_then(|d| d.armed_event_id()),
            }));
        } else if t.kind == TriggerKind::RecurringSegment {
            o.insert("runtime".into(), json!({
                "segment_seconds": match &t.config { TriggerConfig::RecurringSegment { segment_minutes, .. } => u64::from(*segment_minutes) * 60, _ => 0 },
                "next_due_secs": match &t.config { TriggerConfig::RecurringSegment { next_due_secs, .. } => *next_due_secs, _ => 0 },
            }));
        } else {
            o.insert("runtime".into(), json!({}));
        }
    }
    v
}

pub fn kind_defaults_json() -> Value {
    json!({
        "Manual": { "config": {} },
        "DAI": { "config": { "rules_xml": DEFAULT_DAI_RULES_XML }, "default_rules_xml": DEFAULT_DAI_RULES_XML },
        "RecurringSegment": {
            "config": { "segment_minutes": 60, "auto_start": false },
            "segment_minutes_min": rules::RECURRING_MIN_MINUTES,
            "segment_minutes_max": rules::RECURRING_MAX_MINUTES,
            "default_port": schedule::RECURRING_DEFAULT_PORT,
        },
        "CalDav": {
            "config": { "calendar_url": "", "duration_minutes": 30, "allow_manual_control": true },
            "duration_minutes_min": schedule::CALDAV_MIN_MINUTES,
            "duration_minutes_max": schedule::CALDAV_MAX_MINUTES,
            "queue_window_hours": schedule::CALDAV_QUEUE_WINDOW_HOURS,
        },
        "WebService": {
            "config": { "port": schedule::WEB_SERVICE_DEFAULT_PORT, "allow_manual_control": true },
            "default_port": schedule::WEB_SERVICE_DEFAULT_PORT,
            "reserved_ports": schedule::RESERVED_WEB_SERVICE_PORTS,
            "queue_limit": rules::WEB_SERVICE_QUEUE_LIMIT,
        },
        "limits": {
            "max_triggers": MAX_TRIGGERS,
            "max_audit_entries": MAX_TRIGGER_AUDIT,
            "max_name_chars": MAX_TRIGGER_NAME,
            "max_rules_xml_bytes": MAX_RULES_XML_BYTES,
            "max_calendar_url_chars": MAX_CALENDAR_URL,
        }
    })
}

fn dai_action_name(a: &DaiAction) -> &'static str {
    match a {
        DaiAction::Start => "Start",
        DaiAction::Stop => "Stop",
    }
}

fn dai_extracted_json(pair: &(String, String)) -> Value {
    json!({ "name": pair.0, "value": pair.1 })
}

fn parse_base_name(o: &serde_json::Map<String, Value>) -> Result<String, String> {
    match o.get("base_name") {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.chars().count() > 120 {
                return Err("base_name must be at most 120 characters".into());
            }
            if !t.is_empty() {
                rules::validate_source_name(t).map_err(|e| format!("invalid base_name: {e}"))?;
            }
            Ok(t.to_string())
        }
        Some(_) => Err("base_name must be a string".into()),
    }
}

struct Outcome {
    matched: bool,
    action: Option<String>,
    applied: bool,
    outcome: String,
    reason: Option<String>,
    job_id: Option<u64>,
    detail: Value,
}

impl Outcome {
    fn simple(matched: bool, action: Option<&str>, outcome: &str, reason: Option<String>, detail: Value) -> Self {
        Self { matched, action: action.map(str::to_string), applied: false, outcome: outcome.to_string(), reason, job_id: None, detail }
    }
}

/// Deterministically evaluate a trigger.  `input` is the test body object (`apply` and
/// `now_secs` are read by the HTTP layer and passed explicitly here).  With `apply == false`
/// nothing in the engine is mutated (DAI uses a cloned state machine, channel/job state is
/// predicted); with `apply == true` the resulting channel/job transitions are performed on
/// the real engine.  Every call is recorded in the trigger's persisted audit/metrics.
pub fn evaluate(
    engine: &mut CaptureEngine,
    id: u32,
    input: &Value,
    apply: bool,
    now_secs: u64,
) -> Result<Value, (u16, String)> {
    let Some(idx) = engine.triggers.iter().position(|t| t.id == id) else {
        return Err((404, "trigger not found".to_string()));
    };
    let o = input.as_object().ok_or((400, "trigger test body must be a JSON object".to_string()))?;
    let trig = engine.triggers[idx].clone();

    let outcome = if !trig.enabled {
        Outcome::simple(false, None, "disabled", Some("trigger is disabled".into()), json!({}))
    } else if engine.channel(trig.channel_id).is_none() {
        Outcome::simple(false, None, "rejected", Some(format!("channel {} not found", trig.channel_id)), json!({}))
    } else {
        match &trig.config {
            TriggerConfig::Manual => eval_manual(engine, &trig, o, apply)?,
            TriggerConfig::Dai { rules_xml } => eval_dai(engine, &trig, rules_xml, o, apply)?,
            TriggerConfig::RecurringSegment { segment_minutes, auto_start, next_due_secs } => {
                eval_recurring(engine, &trig, *segment_minutes, *auto_start, *next_due_secs, apply, now_secs)
            }
            TriggerConfig::CalDav { duration_minutes, .. } => eval_caldav(engine, &trig, *duration_minutes, o, apply, now_secs)?,
            TriggerConfig::WebService { port, .. } => eval_webservice(engine, &trig, *port, o, apply)?,
        }
    };

    // Record metrics + bounded audit on the persisted trigger.
    let channel_state_after = engine.channel(trig.channel_id).map(|c| c.state.as_str().to_string()).unwrap_or_default();
    let job_state = outcome.job_id.and_then(|jid| engine.job(jid)).map(|j| j.state.as_str().to_string());
    let audit = TriggerAudit {
        at_secs: now_secs,
        apply_requested: apply,
        input: Value::Object(o.clone()),
        matched: outcome.matched,
        outcome: outcome.outcome.clone(),
        action: outcome.action.clone(),
        applied: outcome.applied,
        reason: outcome.reason.clone(),
        job_id: outcome.job_id,
        channel_state: channel_state_after.clone(),
    };
    let audit_json = audit.to_json();
    let metrics = {
        let t = &mut engine.triggers[idx];
        t.metrics.evaluations += 1;
        t.metrics.last_eval_secs = Some(now_secs);
        if outcome.matched {
            t.metrics.matches += 1;
        }
        if outcome.applied {
            t.metrics.applied += 1;
        }
        if !outcome.matched || outcome.outcome == "rejected" {
            t.metrics.rejected += 1;
        }
        t.audit.insert(0, audit);
        t.audit.truncate(MAX_TRIGGER_AUDIT);
        t.metrics.clone()
    };

    Ok(json!({
        "ok": true,
        "trigger_id": trig.id,
        "name": trig.name,
        "kind": trig.kind.as_str(),
        "channel_id": trig.channel_id,
        "channel_state": channel_state_after,
        "dry_run": !apply,
        "matched": outcome.matched,
        "action": outcome.action,
        "applied": outcome.applied,
        "outcome": outcome.outcome,
        "reason": outcome.reason,
        "job": outcome.job_id,
        "job_state": job_state,
        "detail": outcome.detail,
        "metrics": metrics.to_json(),
        "audit_entry": audit_json,
    }))
}

fn eval_manual(engine: &mut CaptureEngine, trig: &CaptureTrigger, o: &serde_json::Map<String, Value>, apply: bool) -> Result<Outcome, (u16, String)> {
    let action_raw = match o.get("action").and_then(Value::as_str) {
        Some("start") | Some("record") => "start",
        Some("stop") => "stop",
        _ => return Err((400, "Manual trigger test requires action 'start' or 'stop'".to_string())),
    };
    let base_name = parse_base_name(o).map_err(|e| (400, e))?;
    let cid = trig.channel_id;
    let state = engine.channel(cid).map(|c| c.state).unwrap_or(ChannelState::Failed);
    Ok(match action_raw {
        "start" => {
            if !matches!(state, ChannelState::Waiting | ChannelState::Queued) {
                return Ok(Outcome::simple(false, Some("Start"), "rejected", Some(format!("channel is {}", state.as_str())), json!({ "channel_state": state.as_str() })));
            }
            if !apply {
                return Ok(Outcome::simple(true, Some("Start"), "matched", None, json!({ "would_start": true, "base_name": base_name })));
            }
            match engine.start_channel_now_named(cid, &base_name) {
                Ok(jid) => {
                    let job_state = engine.job(jid).map(|j| j.state.as_str()).unwrap_or("");
                    Outcome { matched: true, action: Some("Start".into()), applied: true, outcome: "applied".into(), reason: None, job_id: Some(jid), detail: json!({ "job_state": job_state, "base_name": base_name }) }
                }
                Err(e) => Outcome { matched: true, action: Some("Start".into()), applied: false, outcome: "rejected".into(), reason: Some(e), job_id: None, detail: json!({}) },
            }
        }
        _ => {
            if state != ChannelState::Recording {
                return Ok(Outcome::simple(false, Some("Stop"), "rejected", Some(format!("channel is {}", state.as_str())), json!({ "channel_state": state.as_str() })));
            }
            if !apply {
                return Ok(Outcome::simple(true, Some("Stop"), "matched", None, json!({ "would_stop": true })));
            }
            let r = engine.stop_channel(cid);
            match r {
                Ok(()) => Outcome { matched: true, action: Some("Stop".into()), applied: true, outcome: "applied".into(), reason: None, job_id: None, detail: json!({}) },
                Err(e) => Outcome { matched: true, action: Some("Stop".into()), applied: false, outcome: "rejected".into(), reason: Some(e), job_id: None, detail: json!({}) },
            }
        }
    })
}

fn eval_dai(
    engine: &mut CaptureEngine,
    trig: &CaptureTrigger,
    rules_xml: &str,
    o: &serde_json::Map<String, Value>,
    apply: bool,
) -> Result<Outcome, (u16, String)> {
    let seg = match o.get("segmentation_type_id") {
        Some(x) => match x.as_u64().and_then(|n| u16::try_from(n).ok()) {
            Some(v) => v,
            None => return Err((400, "segmentation_type_id must be an integer 0..=65535".into())),
        },
        None => return Err((400, "segmentation_type_id is required for DAI trigger tests".into())),
    };
    let event_id = match o.get("event_id") {
        Some(x) => x.as_u64().ok_or((400, "event_id must be a non-negative integer".to_string()))?,
        None => return Err((400, "event_id is required for DAI trigger tests".into())),
    };
    let effective_xml = if rules_xml.trim().is_empty() { DEFAULT_DAI_RULES_XML } else { rules_xml };
    let rules = dai::parse_dai_rules(effective_xml).map_err(|e| (400, format!("config.rules_xml: {e}")))?;
    let cid = trig.channel_id;

    // Run the stateful marker on a clone for dry-run, or on the engine's runtime state
    // for apply.
    let (matched_action, rule_index, extracted, recording, armed_event_id) = if apply {
        let trigger = engine.trigger_dai.entry(trig.id).or_insert_with(|| DaiTrigger::new(rules));
        if trigger.rules.is_empty() {
            trigger.rules = dai::parse_dai_rules(effective_xml).unwrap_or_default();
        }
        let m = trigger.on_marker(seg, event_id);
        let rule_index = m.as_ref().map(|mm| mm.rule_index);
        let extracted = m.as_ref().and_then(|mm| mm.extracted.clone());
        let action = m.as_ref().map(|mm| mm.action.clone());
        (action, rule_index, extracted, trigger.is_recording(), trigger.armed_event_id())
    } else {
        let mut simulated = match engine.trigger_dai.get(&trig.id) {
            Some(existing) if existing.rules.len() == rules.len() && existing.rules == rules => existing.clone(),
            _ => DaiTrigger::new(rules),
        };
        let m = simulated.on_marker(seg, event_id);
        let rule_index = m.as_ref().map(|mm| mm.rule_index);
        let extracted = m.as_ref().and_then(|mm| mm.extracted.clone());
        let action = m.as_ref().map(|mm| mm.action.clone());
        (action, rule_index, extracted, simulated.is_recording(), simulated.armed_event_id())
    };

    let detail = json!({
        "segmentation_type_id": seg,
        "event_id": event_id,
        "rule_index": rule_index,
        "extracted": extracted.as_ref().map(dai_extracted_json),
        "recording": recording,
        "armed_event_id": armed_event_id,
    });
    let Some(action) = matched_action else {
        return Ok(Outcome::simple(false, None, "no_match", Some("no rule matched the marker".into()), detail));
    };
    let action_name = dai_action_name(&action);
    let state = engine.channel(cid).map(|c| c.state).unwrap_or(ChannelState::Failed);
    if !apply {
        let can = match action {
            DaiAction::Start => state == ChannelState::Waiting,
            DaiAction::Stop => state == ChannelState::Recording,
        };
        if can {
            return Ok(Outcome::simple(true, Some(action_name), "matched", None, detail));
        }
        return Ok(Outcome::simple(true, Some(action_name), "rejected", Some(format!("channel is {}", state.as_str())), detail));
    }
    match action {
        DaiAction::Start => {
            if state != ChannelState::Waiting {
                return Ok(Outcome::simple(true, Some(action_name), "rejected", Some(format!("channel is {}", state.as_str())), detail));
            }
            match engine.start_channel_now(cid) {
                Ok(jid) => Ok(Outcome { matched: true, action: Some(action_name.into()), applied: true, outcome: "applied".into(), reason: None, job_id: Some(jid), detail }),
                Err(e) => Ok(Outcome { matched: true, action: Some(action_name.into()), applied: false, outcome: "rejected".into(), reason: Some(e), job_id: None, detail }),
            }
        }
        DaiAction::Stop => {
            if state != ChannelState::Recording {
                return Ok(Outcome::simple(true, Some(action_name), "rejected", Some(format!("channel is {}", state.as_str())), detail));
            }
            match engine.stop_channel(cid) {
                Ok(()) => Ok(Outcome { matched: true, action: Some(action_name.into()), applied: true, outcome: "applied".into(), reason: None, job_id: None, detail }),
                Err(e) => Ok(Outcome { matched: true, action: Some(action_name.into()), applied: false, outcome: "rejected".into(), reason: Some(e), job_id: None, detail }),
            }
        }
    }
}

/// Advance a recurring due timestamp past `now` by whole segment intervals (bounded O(1)).
pub fn advance_next_due(next_due_secs: u64, now_secs: u64, segment_secs: u64) -> u64 {
    if segment_secs == 0 || next_due_secs > now_secs {
        return next_due_secs;
    }
    let missed = (now_secs - next_due_secs) / segment_secs + 1;
    next_due_secs.saturating_add(missed.saturating_mul(segment_secs))
}

fn eval_recurring(
    engine: &mut CaptureEngine,
    trig: &CaptureTrigger,
    segment_minutes: u32,
    auto_start: bool,
    next_due_secs: u64,
    apply: bool,
    now_secs: u64,
) -> Outcome {
    let segment_secs = u64::from(segment_minutes) * 60;
    let next_due_after = advance_next_due(next_due_secs, now_secs, segment_secs);
    let detail = json!({
        "segment_minutes": segment_minutes,
        "segment_seconds": segment_secs,
        "auto_start": auto_start,
        "next_due_secs": next_due_secs,
        "next_due_after_secs": next_due_after,
        "seconds_until_due": next_due_secs.saturating_sub(now_secs),
    });
    if now_secs < next_due_secs {
        return Outcome::simple(false, None, "not_due", None, detail);
    }
    let cid = trig.channel_id;
    let state = engine.channel(cid).map(|c| c.state).unwrap_or(ChannelState::Failed);
    let can_start = matches!(state, ChannelState::Waiting | ChannelState::Queued);
    if !apply {
        if can_start {
            return Outcome::simple(true, Some("Start"), "matched", None, detail);
        }
        return Outcome::simple(true, Some("Start"), "rejected", Some(format!("channel is {}", state.as_str())), detail);
    }
    // Consume the due segment boundary even if the channel is busy, so a stuck channel
    // does not spin on the same boundary forever.
    if let Some(t) = engine.triggers.iter_mut().find(|t| t.id == trig.id) {
        if let TriggerConfig::RecurringSegment { next_due_secs: nd, .. } = &mut t.config {
            *nd = next_due_after;
        }
    }
    if !can_start {
        return Outcome::simple(true, Some("Start"), "rejected", Some(format!("channel is {}", state.as_str())), detail);
    }
    match engine.start_channel_now(cid) {
        Ok(jid) => Outcome { matched: true, action: Some("Start".into()), applied: true, outcome: "applied".into(), reason: None, job_id: Some(jid), detail },
        Err(e) => Outcome { matched: true, action: Some("Start".into()), applied: false, outcome: "rejected".into(), reason: Some(e), job_id: None, detail },
    }
}

fn eval_caldav(
    engine: &mut CaptureEngine,
    trig: &CaptureTrigger,
    config_duration_minutes: u32,
    o: &serde_json::Map<String, Value>,
    apply: bool,
    now_secs: u64,
) -> Result<Outcome, (u16, String)> {
    let event_start_secs = match o.get("event_start_secs") {
        Some(x) => x.as_u64().ok_or((400, "event_start_secs must be a non-negative integer".to_string()))?,
        None => return Err((400, "event_start_secs is required for CalDav trigger tests".into())),
    };
    let duration_minutes = match o.get("duration_minutes") {
        None | Some(Value::Null) => config_duration_minutes,
        Some(x) => {
            let n = x.as_u64().ok_or((400, "duration_minutes must be a non-negative integer".to_string()))?;
            u32::try_from(n).map_err(|_| (400, "duration_minutes is out of range".to_string()))?
        }
    };
    let base_name = parse_base_name(o).map_err(|e| (400, e))?;
    let duration_valid = schedule::valid_caldav_duration(duration_minutes);
    let queue_window_allows = schedule::caldav_queue_allows(event_start_secs, now_secs);
    let duration_secs = u64::from(duration_minutes).saturating_mul(60);
    let detail = json!({
        "event_start_secs": event_start_secs,
        "now_secs": now_secs,
        "duration_minutes": duration_minutes,
        "duration_secs": duration_secs,
        "duration_valid": duration_valid,
        "queue_window_allows": queue_window_allows,
        "queue_window_hours": schedule::CALDAV_QUEUE_WINDOW_HOURS,
    });
    if !duration_valid {
        let reason = format!(
            "event duration {} minutes is outside CalDAV limits {}..={} minutes",
            duration_minutes, schedule::CALDAV_MIN_MINUTES, schedule::CALDAV_MAX_MINUTES
        );
        return Ok(Outcome::simple(false, None, "rejected", Some(reason), detail));
    }
    if !queue_window_allows {
        let reason = if event_start_secs < now_secs {
            format!("event start {} is in the past (now {})", event_start_secs, now_secs)
        } else {
            format!(
                "event start {} is more than {} hour(s) ahead of now {} (CalDAV queue window)",
                event_start_secs, schedule::CALDAV_QUEUE_WINDOW_HOURS, now_secs
            )
        };
        return Ok(Outcome::simple(false, None, "rejected", Some(reason), detail));
    }
    let cid = trig.channel_id;
    let state = engine.channel(cid).map(|c| c.state).unwrap_or(ChannelState::Failed);
    if event_start_secs <= now_secs {
        if state != ChannelState::Waiting {
            return Ok(Outcome::simple(false, Some("Start"), "rejected", Some(format!("channel is {}", state.as_str())), detail));
        }
        if !apply {
            return Ok(Outcome::simple(true, Some("Start"), "matched", None, detail));
        }
        let opts = RecordOptions {
            base_name: base_name.clone(),
            duration_secs: Some(duration_secs),
            ..RecordOptions::default()
        };
        return Ok(match engine.start_channel_recording(cid, &opts) {
            Ok(jid) => Outcome { matched: true, action: Some("Start".into()), applied: true, outcome: "applied".into(), reason: None, job_id: Some(jid), detail },
            Err(e) => Outcome { matched: true, action: Some("Start".into()), applied: false, outcome: "rejected".into(), reason: Some(e), job_id: None, detail },
        });
    }
    if state != ChannelState::Waiting {
        return Ok(Outcome::simple(false, Some("Queue"), "rejected", Some(format!("channel is {}", state.as_str())), detail));
    }
    if !apply {
        return Ok(Outcome::simple(true, Some("Queue"), "matched", None, detail));
    }
    Ok(match engine.schedule_channel_job(cid, &base_name, event_start_secs, Some(duration_secs), now_secs as f64) {
        Ok(jid) => Outcome { matched: true, action: Some("Queue".into()), applied: true, outcome: "applied".into(), reason: None, job_id: Some(jid), detail },
        Err(e) => Outcome { matched: true, action: Some("Queue".into()), applied: false, outcome: "rejected".into(), reason: Some(e), job_id: None, detail },
    })
}

fn eval_webservice(
    engine: &mut CaptureEngine,
    trig: &CaptureTrigger,
    port: u16,
    o: &serde_json::Map<String, Value>,
    apply: bool,
) -> Result<Outcome, (u16, String)> {
    let base_name = parse_base_name(o).map_err(|e| (400, e))?;
    let queued = engine.jobs.iter().filter(|j| j.state == ChannelState::Queued).count();
    let port_allowed = schedule::web_service_port_allowed(port);
    let detail = json!({
        "port": port,
        "port_allowed": port_allowed,
        "reserved_ports": schedule::RESERVED_WEB_SERVICE_PORTS,
        "queued_jobs": queued,
        "queue_limit": rules::WEB_SERVICE_QUEUE_LIMIT,
        "base_name": base_name,
    });
    if !port_allowed {
        return Ok(Outcome::simple(false, None, "rejected", Some(format!("port {port} is reserved for another OpenCapture service")), detail));
    }
    if queued >= rules::WEB_SERVICE_QUEUE_LIMIT {
        return Ok(Outcome::simple(false, None, "rejected", Some(format!("queue limit reached ({})", rules::WEB_SERVICE_QUEUE_LIMIT)), detail));
    }
    let cid = trig.channel_id;
    let state = engine.channel(cid).map(|c| c.state).unwrap_or(ChannelState::Failed);
    if !matches!(state, ChannelState::Waiting | ChannelState::Queued) {
        return Ok(Outcome::simple(false, Some("Queue"), "rejected", Some(format!("channel is {}", state.as_str())), detail));
    }
    if !apply {
        return Ok(Outcome::simple(true, Some("Queue"), "matched", None, detail));
    }
    Ok(match engine.queue_job(cid, &base_name) {
        Ok(jid) => Outcome { matched: true, action: Some("Queue".into()), applied: true, outcome: "applied".into(), reason: None, job_id: Some(jid), detail },
        Err(e) => Outcome { matched: true, action: Some("Queue".into()), applied: false, outcome: "rejected".into(), reason: Some(e), job_id: None, detail },
    })
}

/// Evaluate every enabled RecurringSegment trigger whose due time has arrived, applying the
/// real start transition.  Called by the scheduler tick (`POST /api/schedule/tick` and the
/// serve idle loop).  Returns the evaluation results for triggers that fired or were due.
pub fn tick_recurring_triggers(engine: &mut CaptureEngine, now_secs: u64) -> Vec<Value> {
    let due_ids: Vec<u32> = engine.triggers.iter()
        .filter(|t| t.enabled && t.kind == TriggerKind::RecurringSegment)
        .filter(|t| matches!(&t.config, TriggerConfig::RecurringSegment { next_due_secs, .. } if now_secs >= *next_due_secs))
        .map(|t| t.id)
        .collect();
    let mut out = Vec::new();
    for id in due_ids {
        if let Ok(v) = evaluate(engine, id, &json!({ "now_secs": now_secs }), true, now_secs) {
            out.push(v);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::CaptureEngine;

    fn engine_with_channel() -> (CaptureEngine, u32) {
        let mut e = CaptureEngine::new();
        let cid = e.add_channel("Ch 1", "SDI 1", TriggerKind::Manual, 0).unwrap();
        (e, cid)
    }

    #[test]
    fn parse_new_validates_kinds_and_config() {
        let (e, cid) = engine_with_channel();
        assert!(e.channel(cid).is_some());
        for bad in [
            json!({"kind":"Manual","channel_id":cid}),
            json!({"name":"bad/name","kind":"Manual","channel_id":cid}),
            json!({"name":"t","kind":"Cron","channel_id":cid}),
            json!({"name":"t","kind":"Manual","channel_id":0}),
            json!({"name":"t","kind":"Manual"}),
            json!({"name":"t","kind":"Manual","channel_id":cid,"bogus":1}),
            json!({"name":"t","kind":"Manual","channel_id":cid,"config":{"x":1}}),
            json!({"name":"t","kind":"RecurringSegment","channel_id":cid,"config":{"segment_minutes":4}}),
            json!({"name":"t","kind":"RecurringSegment","channel_id":cid,"config":{"segment_minutes":481}}),
            json!({"name":"t","kind":"CalDav","channel_id":cid}),
            json!({"name":"t","kind":"CalDav","channel_id":cid,"config":{"calendar_url":"ftp://x"}}),
            json!({"name":"t","kind":"CalDav","channel_id":cid,"config":{"calendar_url":"https://cal.example/dav","duration_minutes":14}}),
            json!({"name":"t","kind":"WebService","channel_id":cid,"config":{"port":8089}}),
            json!({"name":"t","kind":"WebService","channel_id":cid,"config":{"port":0}}),
            json!({"name":"t","kind":"DAI","channel_id":cid,"config":{"rules_xml":"<nope/>"}}),
            json!({"name":"t","kind":"Manual","channel_id":cid,"enabled":"yes"}),
        ] {
            assert!(CaptureTrigger::parse_new(&bad, 1000).is_err(), "{bad} must be rejected");
        }
        let manual = CaptureTrigger::parse_new(&json!({"name":"Manual 1","kind":"Manual","channel_id":cid}), 1000).unwrap();
        assert_eq!(manual.config, TriggerConfig::Manual);
        let rec = CaptureTrigger::parse_new(&json!({"name":"Rec 1","kind":"RecurringSegment","channel_id":cid,"config":{"segment_minutes":30}}), 1000).unwrap();
        assert_eq!(rec.config, TriggerConfig::RecurringSegment { segment_minutes: 30, auto_start: false, next_due_secs: 2800 });
        let ws = CaptureTrigger::parse_new(&json!({"name":"WS 1","kind":"WebService","channel_id":cid}), 1000).unwrap();
        assert_eq!(ws.config, TriggerConfig::WebService { port: 17000, allow_manual_control: true });
        let dav = CaptureTrigger::parse_new(&json!({"name":"Cal 1","kind":"CalDav","channel_id":cid,"config":{"calendar_url":"https://cal.example/dav"}}), 1000).unwrap();
        assert_eq!(dav.config, TriggerConfig::CalDav { calendar_url: "https://cal.example/dav".into(), duration_minutes: 30, allow_manual_control: true });
        let dai = CaptureTrigger::parse_new(&json!({"name":"DAI 1","kind":"DAI","channel_id":cid}), 1000).unwrap();
        assert!(matches!(dai.config, TriggerConfig::Dai { .. }));
    }

    #[test]
    fn patch_is_atomic_and_validates_conflicts() {
        let (_e, cid) = engine_with_channel();
        let base = CaptureTrigger::parse_new(&json!({"name":"Rec","kind":"RecurringSegment","channel_id":cid,"config":{"segment_minutes":30}}), 1000).unwrap();
        let patched = CaptureTrigger::apply_patch(&base, &json!({"config":{"segment_minutes":45}, "enabled": false}), 2000).unwrap();
        assert!(!patched.enabled);
        assert_eq!(patched.config, TriggerConfig::RecurringSegment { segment_minutes: 45, auto_start: false, next_due_secs: 4700 });
        assert!(CaptureTrigger::apply_patch(&base, &json!({"config":{"segment_minutes":1}}), 2000).is_err());
        assert!(CaptureTrigger::apply_patch(&base, &json!({}), 2000).is_err());
        assert!(CaptureTrigger::apply_patch(&base, &json!({"bogus": true}), 2000).is_err());
        // kind change to CalDav requires a calendar URL
        assert!(CaptureTrigger::apply_patch(&base, &json!({"kind":"CalDav"}), 2000).is_err());
        let dav = CaptureTrigger::apply_patch(&base, &json!({"kind":"CalDav","config":{"calendar_url":"http://cal.local/dav"}}), 2000).unwrap();
        assert_eq!(dav.kind, TriggerKind::CalDav);
        // port uniqueness across WebService triggers
        let mut a = CaptureTrigger::parse_new(&json!({"name":"WS A","kind":"WebService","channel_id":cid,"config":{"port":17001}}), 1000).unwrap();
        a.id = 1;
        let mut b = CaptureTrigger::parse_new(&json!({"name":"WS B","kind":"WebService","channel_id":cid,"config":{"port":17001}}), 1000).unwrap();
        b.id = 2;
        assert!(check_trigger_conflicts(std::slice::from_ref(&a), &b).is_err());
        let c = CaptureTrigger::parse_new(&json!({"name":"WS A","kind":"WebService","channel_id":cid,"config":{"port":17002}}), 1000).unwrap();
        assert!(check_trigger_conflicts(std::slice::from_ref(&a), &c).is_err());
    }

    #[test]
    fn advance_next_due_is_bounded_and_exact() {
        assert_eq!(advance_next_due(100, 50, 60), 100);
        assert_eq!(advance_next_due(100, 100, 60), 160);
        assert_eq!(advance_next_due(100, 160, 60), 220);
        assert_eq!(advance_next_due(100, 1000, 60), 1060);
        assert_eq!(advance_next_due(0, u64::MAX / 2, 60), 60 * ((u64::MAX / 2) / 60 + 1));
    }

    #[test]
    fn evaluation_dry_run_and_apply_for_all_kinds() {
        let (mut e, cid) = engine_with_channel();
        let id = e.alloc_trigger_id();
        let mut t = CaptureTrigger::parse_new(&json!({"name":"Manual 1","kind":"Manual","channel_id":cid}), 100).unwrap();
        t.id = id;
        e.triggers.push(t);
        // dry run predicts start without mutating
        let v = evaluate(&mut e, id, &json!({"action":"start","base_name":"jobA"}), false, 200).unwrap();
        assert_eq!(v["matched"], true);
        assert_eq!(v["action"], "Start");
        assert_eq!(v["applied"], false);
        assert_eq!(v["outcome"], "matched");
        assert_eq!(e.channel(cid).unwrap().state, ChannelState::Waiting);
        // apply starts the channel and creates a real job
        let v = evaluate(&mut e, id, &json!({"action":"start","base_name":"jobA"}), true, 201).unwrap();
        assert_eq!(v["applied"], true);
        assert_eq!(v["outcome"], "applied");
        assert_eq!(e.channel(cid).unwrap().state, ChannelState::Recording);
        let jid = v["job"].as_u64().unwrap();
        assert_eq!(e.job(jid).unwrap().base_name, "jobA");
        // stop requires recording; apply stops it
        let v = evaluate(&mut e, id, &json!({"action":"stop"}), true, 202).unwrap();
        assert_eq!(v["applied"], true);
        assert_eq!(e.channel(cid).unwrap().state, ChannelState::Pending);
        // trigger metrics + audit persisted on the trigger
        let t = e.triggers.iter().find(|t| t.id == id).unwrap();
        assert_eq!(t.metrics.evaluations, 3);
        assert_eq!(t.metrics.matches, 3);
        assert_eq!(t.metrics.applied, 2);
        assert_eq!(t.audit.len(), 3);
        assert_eq!(t.audit[0].at_secs, 202);
        // disabled -> rejected without mutation
        e.triggers[0].enabled = false;
        let v = evaluate(&mut e, id, &json!({"action":"start"}), true, 203).unwrap();
        assert_eq!(v["outcome"], "disabled");
        assert_eq!(v["matched"], false);
        assert_eq!(e.triggers[0].metrics.rejected, 1);
    }

    #[test]
    fn dai_caldav_webservice_and_recurring_evaluation() {
        let (mut e, cid) = engine_with_channel();
        // DAI trigger: Start(16)/Stop(17) default rules tied to event id
        let dai_id = e.alloc_trigger_id();
        let mut t = CaptureTrigger::parse_new(&json!({"name":"DAI 1","kind":"DAI","channel_id":cid}), 100).unwrap();
        t.id = dai_id;
        e.triggers.push(t);
        let v = evaluate(&mut e, dai_id, &json!({"segmentation_type_id":17,"event_id":7}), false, 110).unwrap();
        assert_eq!(v["matched"], false);
        assert_eq!(v["outcome"], "no_match");
        let v = evaluate(&mut e, dai_id, &json!({"segmentation_type_id":16,"event_id":42}), false, 111).unwrap();
        assert_eq!(v["matched"], true);
        assert_eq!(v["action"], "Start");
        assert_eq!(v["applied"], false);
        // dry run did not arm runtime state
        assert!(!e.trigger_dai.contains_key(&dai_id));
        let v = evaluate(&mut e, dai_id, &json!({"segmentation_type_id":16,"event_id":42}), true, 112).unwrap();
        assert_eq!(v["applied"], true);
        let v = evaluate(&mut e, dai_id, &json!({"segmentation_type_id":17,"event_id":42}), true, 113).unwrap();
        assert_eq!(v["applied"], true);
        assert_eq!(v["action"], "Stop");
        assert_eq!(e.channel(cid).unwrap().state, ChannelState::Pending);
        // reset channel for the next trigger checks (Pending -> Complete -> Waiting)
        e.complete_channel(cid).unwrap();
        e.reset_channel(cid).unwrap();

        // CalDAV trigger: duration 20 min, event inside the 1 hour window queues via apply
        let cal_id = e.alloc_trigger_id();
        let mut t = CaptureTrigger::parse_new(&json!({"name":"Cal 1","kind":"CalDav","channel_id":cid,"config":{"calendar_url":"https://cal.example/dav","duration_minutes":20}}), 100).unwrap();
        t.id = cal_id;
        e.triggers.push(t);
        let v = evaluate(&mut e, cal_id, &json!({"event_start_secs":5000,"now_secs":4000}), true, 4000).unwrap();
        assert_eq!(v["matched"], true);
        assert_eq!(v["action"], "Queue");
        assert_eq!(v["applied"], true);
        let jid = v["job"].as_u64().unwrap();
        assert_eq!(e.job(jid).unwrap().duration_secs, Some(1200));
        // outside queue window rejected
        let v = evaluate(&mut e, cal_id, &json!({"event_start_secs":9000,"now_secs":4000}), false, 4000).unwrap();
        assert_eq!(v["matched"], false);
        assert_eq!(v["outcome"], "rejected");
        // invalid duration override rejected
        let v = evaluate(&mut e, cal_id, &json!({"event_start_secs":5000,"now_secs":4000,"duration_minutes":10}), false, 4000).unwrap();
        assert_eq!(v["matched"], false);
        // reset channel queue state for WebService trigger
        e.jobs.clear();
        if let Some(ch) = e.channels.iter_mut().find(|c| c.id == cid) { ch.state = ChannelState::Waiting; }

        // WebService trigger queues a real job; reserved port rejected at validation
        let ws_id = e.alloc_trigger_id();
        let mut t = CaptureTrigger::parse_new(&json!({"name":"WS 1","kind":"WebService","channel_id":cid,"config":{"port":17005}}), 100).unwrap();
        t.id = ws_id;
        e.triggers.push(t);
        let v = evaluate(&mut e, ws_id, &json!({"base_name":"api_job"}), true, 5000).unwrap();
        assert_eq!(v["matched"], true);
        assert_eq!(v["action"], "Queue");
        assert_eq!(v["applied"], true);
        let jid = v["job"].as_u64().unwrap();
        assert_eq!(e.job(jid).unwrap().base_name, "api_job");

        // Recurring segment trigger starts on its next due boundary and advances it
        e.jobs.clear();
        if let Some(ch) = e.channels.iter_mut().find(|c| c.id == cid) { ch.state = ChannelState::Waiting; }
        let rec_id = e.alloc_trigger_id();
        let mut t = CaptureTrigger::parse_new(&json!({"name":"Rec 1","kind":"RecurringSegment","channel_id":cid,"config":{"segment_minutes":5,"next_due_secs":6000}}), 100).unwrap();
        t.id = rec_id;
        e.triggers.push(t);
        let v = evaluate(&mut e, rec_id, &json!({"now_secs":5999}), false, 5999).unwrap();
        assert_eq!(v["matched"], false);
        assert_eq!(v["outcome"], "not_due");
        let v = evaluate(&mut e, rec_id, &json!({"now_secs":6000}), false, 6000).unwrap();
        assert_eq!(v["matched"], true);
        assert_eq!(v["action"], "Start");
        assert_eq!(v["applied"], false);
        let v = evaluate(&mut e, rec_id, &json!({"now_secs":6000}), true, 6000).unwrap();
        assert_eq!(v["applied"], true);
        assert_eq!(e.channel(cid).unwrap().state, ChannelState::Recording);
        let t = e.triggers.iter().find(|t| t.id == rec_id).unwrap();
        assert_eq!(t.config, TriggerConfig::RecurringSegment { segment_minutes: 5, auto_start: false, next_due_secs: 6300 });
        // tick_recurring_triggers fires due recurring triggers automatically
        e.stop_channel(cid).unwrap();
        e.complete_channel(cid).unwrap();
        e.reset_channel(cid).unwrap();
        let fired = tick_recurring_triggers(&mut e, 6300);
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0]["trigger_id"], rec_id);
        assert_eq!(e.channel(cid).unwrap().state, ChannelState::Recording);
    }
}
