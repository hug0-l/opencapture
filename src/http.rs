//! Tiny std-only HTTP JSON API for OpenCapture (cleanroom REST contract; own OpenAPI).
use std::collections::{BTreeMap, HashSet};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::console;
use crate::dai::{self, DaiAction, DaiRule, DaiTrigger};
use crate::groups::{self, Group};
use crate::hardware;
use crate::openapi;
use crate::rules;
use crate::schedule;
use crate::settings;
use crate::slate;
use crate::snmp;
use crate::snmp_agent;
use crate::sources::{self, Source, SourceKind};
use crate::spec;
use crate::storage::{self, LiveStore};
use crate::triggers::{self, CaptureTrigger};
use crate::ui;
use crate::workflow::{CaptureEngine, Channel, ChannelState, RecordOptions, StoreCleanupOverrides, TriggerKind};
use serde_json::{json, Value};

/// JSON representation of a channel (shared by list, get and create responses).
fn channel_json(engine: &CaptureEngine, c: &Channel) -> Value {
    let opts = engine.console.options(c.id);
    let queued = engine.jobs.iter().filter(|j| j.channel_id == c.id && j.state == ChannelState::Queued).count();
    let failed = engine.jobs.iter().filter(|j| j.channel_id == c.id && j.state == ChannelState::Failed).count();
    json!({
        "id": c.id, "name": c.name, "source": c.source,
        "trigger": c.trigger.as_str(), "state": c.state.as_str(),
        "segment_minutes": c.segment_minutes,
        "capture_input": c.capture_input,
        "capture_out": c.capture_out,
        "capture_seconds": c.capture_seconds,
        "gang": opts.gang,
        "gang_eligible": console::gang_eligible(c.trigger),
        "timecode_source": opts.timecode_source.as_str(),
        "labels": opts.labels,
        "variables": opts.variables,
        "primary_output": opts.primary_output,
        "secondary_output": opts.secondary_output,
        "audio_muted": opts.audio_muted,
        "audio_pair": opts.audio_pair,
        "disable_cue": opts.disable_cue,
        "queued_jobs": queued,
        "failed_jobs": failed,
        "timecode": console::timecode_for(opts.timecode_source, c.id, crate::workflow::unix_now_secs()),
        "state_word": console::state_word(c),
        "options": opts.to_json(),
    })
}

/// Snapshot of the live ingest worker bound to `channel_id` for this engine instance, if any.
fn channel_worker_snapshot(engine: &CaptureEngine, channel_id: u32) -> Option<Value> {
    let mut guard = channel_ingest_workers().lock().unwrap_or_else(|e| e.into_inner());
    guard.get_mut(&(engine.instance_id, channel_id)).map(|w| w.to_json())
}

/// Build the `GET /api/channels/{id}/preview` payload (real status + generated preview frame +
/// audio levels from real media when available, otherwise state-derived fallback).
fn channel_preview_json(engine: &mut CaptureEngine, cid: u32, now_epoch: f64) -> Option<Value> {
    let c = engine.channel(cid)?.clone();
    let worker = channel_worker_snapshot(engine, cid);
    let media = engine.console.channel_media_audio(&c, now_epoch);
    Some(console::preview_json(engine, &c, now_epoch, worker, media.as_ref()))
}

/// Export one workflow output replacement helper: returns `(status, json)` for record/gang start.
fn start_channel_with_worker(engine: &mut CaptureEngine, cid: u32, opts: &RecordOptions) -> Result<(u64, Option<Value>), String> {
    let jid = engine.start_channel_recording(cid, opts)?;
    let base = channel_capture_out(engine, cid);
    engine.console.reset_discontinuity_session(cid, Some(jid), &base.to_string_lossy(), false);
    let worker = if engine.channel(cid).map(|c| c.state) == Some(ChannelState::Recording) {
        ensure_channel_ingest(engine, cid)
    } else {
        None
    };
    Ok((jid, worker))
}

/// Parse an optional channel capture path/input field: `None` = key absent,
/// `Some(None)` = clear (null or blank string), `Some(Some(v))` = trimmed value.
fn parse_capture_string_field(
    o: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Option<Option<String>>, String> {
    match o.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                return Ok(Some(None));
            }
            if t.chars().count() > 2048 {
                return Err(format!("{key} must be at most 2048 characters"));
            }
            Ok(Some(Some(t.to_string())))
        }
        Some(_) => Err(format!("{key} must be a string or null")),
    }
}

/// Parse `capture_seconds`: `None` = absent, `Some(None)` = clear, `Some(Some(s))` =
/// bounded duration in seconds (0.1..=86400, same range as ffmpeg ingest workers).
fn parse_capture_seconds_field(
    o: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Option<Option<f64>>, String> {
    match o.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(v) => match v.as_f64() {
            Some(x) if x.is_finite() && (0.1..=86_400.0).contains(&x) => Ok(Some(Some(x))),
            _ => Err(format!("{key} must be a number between 0.1 and 86400")),
        },
    }
}

/// Percent-decode one path/query component (`+` becomes space only in query strings).
fn percent_decode(s: &str, plus_as_space: bool) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                match (hi, lo) {
                    (Some(h), Some(l)) => {
                        out.push((h * 16 + l) as u8);
                        i += 3;
                    }
                    _ => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            b'+' if plus_as_space => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// First value of a query-string parameter (empty string when the key has no `=`).
fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(k, true) == key {
            return Some(percent_decode(v, true));
        }
    }
    None
}

/// Parse a required JSON request body.
fn json_body(body: &str) -> Result<Value, (u16, Value)> {
    if body.trim().is_empty() {
        return Err((400, json!({"error": "request body is empty"})));
    }
    serde_json::from_str::<Value>(body).map_err(|e| (400, json!({"error": format!("invalid JSON: {e}")})))
}

/// Parse the optional record body (`""` and `{}` mean defaults).
fn record_options(body: &str) -> Result<RecordOptions, (u16, Value)> {
    if body.trim().is_empty() {
        return Ok(RecordOptions::default());
    }
    let v: Value = serde_json::from_str(body).map_err(|e| (400, json!({"error": format!("invalid JSON: {e}")})))?;
    RecordOptions::from_json(&v).map_err(|e| (400, json!({"error": e})))
}

/// Validate the optional `?action=` query filter against the documented workflow actions.
fn action_filter(query: &str) -> Result<Option<String>, (u16, Value)> {
    match query_param(query, "action") {
        None => Ok(None),
        Some(a) if spec::WORKFLOW_ACTIONS.contains(&a.as_str()) => Ok(Some(a)),
        Some(a) => Err((400, json!({"error": format!("unknown action '{a}' (expected one of {:?})", spec::WORKFLOW_ACTIONS)}))),
    }
}

/// Merge `name`, `kind` and `config` from a source-definition body over `existing`
/// (for PUT) or defaults (for POST), validating the resulting config for the kind.
fn source_def_payload(
    existing: Option<&Source>,
    v: &Value,
) -> Result<(String, SourceKind, BTreeMap<String, Value>), String> {
    let o = v.as_object().ok_or_else(|| "source definition must be a JSON object".to_string())?;
    let name = match (o.get("name"), existing) {
        (Some(Value::String(s)), _) => s.trim().to_string(),
        (Some(_), _) => return Err("name must be a string".into()),
        (None, Some(e)) => e.name.clone(),
        (None, None) => return Err("name is required".into()),
    };
    rules::validate_source_name(&name)?;
    let kind = match (o.get("kind"), existing) {
        (Some(Value::String(s)), _) => SourceKind::parse(s)?,
        (Some(_), _) => return Err("kind must be a string".into()),
        (None, Some(e)) => e.kind,
        (None, None) => return Err("kind is required".into()),
    };
    let config_obj = match o.get("config") {
        None | Some(Value::Null) => None,
        Some(Value::Object(m)) => Some(m),
        Some(_) => return Err("config must be a JSON object".into()),
    };
    let config = if config_obj.is_some() || existing.is_none() || existing.map(|e| e.kind) != Some(kind) {
        sources::resolve_config(kind, config_obj)?
    } else {
        existing.map(|e| e.config.clone()).unwrap_or_default()
    };
    Ok((name, kind, config))
}

fn group_key_matches(g: &Group, key: &str) -> bool {
    match key.parse::<u32>() {
        Ok(id) => g.id == id,
        Err(_) => g.name == key,
    }
}

// ---------------- DAI rules helpers ----------------

fn dai_action_str(action: &DaiAction) -> &'static str {
    match action {
        DaiAction::Start => "Start",
        DaiAction::Stop => "Stop",
    }
}

fn dai_action_from_str(s: &str) -> Result<Option<DaiAction>, String> {
    match s.trim() {
        "Start" | "start" | "START" => Ok(Some(DaiAction::Start)),
        "Stop" | "stop" | "STOP" => Ok(Some(DaiAction::Stop)),
        _ => Err("rule action must be Start or Stop".into()),
    }
}

fn dai_extracted_json(pair: &(String, String)) -> Value {
    json!({"variable_name": pair.0, "value": pair.1})
}

fn dai_rule_json(rule: &DaiRule) -> Value {
    json!({
        "description": rule.description,
        "action": rule.action.as_ref().map(dai_action_str),
        "ignore_event_ids": rule.ignore_event_ids,
        "segmentation_type_id": rule.segmentation_type_id,
        "extract_variable": rule.extract_variable.as_ref().map(dai_extracted_json),
    })
}

fn dai_rule_from_json(v: &Value) -> Result<DaiRule, String> {
    let o = v.as_object().ok_or_else(|| "rule must be a JSON object".to_string())?;
    let description = match o.get("description") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err("rule description must be a string".into()),
    };
    let action = match o.get("action") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => dai_action_from_str(s)?,
        Some(_) => return Err("rule action must be Start or Stop".into()),
    };
    let ignore_event_ids = match o.get("ignore_event_ids") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("rule ignore_event_ids must be a boolean".into()),
    };
    let segmentation_type_id = match o.get("segmentation_type_id") {
        None | Some(Value::Null) => None,
        Some(x) => match x.as_u64().and_then(|n| u16::try_from(n).ok()) {
            Some(n) => Some(n),
            None => return Err("rule segmentation_type_id must be an integer 0..=65535".into()),
        },
    };
    let extract_variable = match o.get("extract_variable") {
        None | Some(Value::Null) => None,
        Some(Value::Object(m)) => {
            let name = m
                .get("variable_name")
                .or_else(|| m.get("variableName"))
                .and_then(Value::as_str)
                .ok_or_else(|| "extract_variable.variable_name must be a string".to_string())?;
            let value = m
                .get("value")
                .and_then(Value::as_str)
                .ok_or_else(|| "extract_variable.value must be a string".to_string())?;
            Some((name.to_string(), value.to_string()))
        }
        Some(Value::Array(a)) if a.len() == 2 => {
            match (a[0].as_str(), a[1].as_str()) {
                (Some(n), Some(v)) => Some((n.to_string(), v.to_string())),
                _ => return Err("extract_variable pair must contain two strings".into()),
            }
        }
        Some(_) => return Err("extract_variable must be {variable_name, value}, [name, value] or null".into()),
    };
    Ok(DaiRule { description, action, ignore_event_ids, segmentation_type_id, extract_variable })
}

fn dai_rules_from_value(v: &Value) -> Result<Vec<DaiRule>, String> {
    match v {
        Value::String(xml) => dai::parse_dai_rules(xml),
        Value::Array(items) => items.iter().map(dai_rule_from_json).collect(),
        Value::Object(o) => {
            for key in ["xml", "rules_xml"] {
                if let Some(x) = o.get(key) {
                    if x.is_null() {
                        continue;
                    }
                    let xml = x.as_str().ok_or_else(|| format!("{key} must be rules XML text"))?;
                    return dai::parse_dai_rules(xml);
                }
            }
            match o.get("rules") {
                Some(Value::String(xml)) => dai::parse_dai_rules(xml),
                Some(Value::Array(items)) => items.iter().map(dai_rule_from_json).collect(),
                Some(Value::Null) | None => Err("rules XML is required (xml, rules_xml or rules)".into()),
                Some(_) => Err("rules must be rules XML text or an array of rule objects".into()),
            }
        }
        _ => Err("expected rules XML text or a JSON object with xml/rules".into()),
    }
}

/// `POST /api/dai/rules/parse` accepts raw rules XML text or JSON (`"..."`, `{"xml": "..."}`,
/// `{"rules_xml": "..."}` or `{"rules": [...]}`).
fn parse_dai_rules_request(body: &str) -> Result<Vec<DaiRule>, String> {
    let t = body.trim();
    if t.is_empty() {
        return Err("request body is empty".into());
    }
    let first = t.chars().next().unwrap_or_default();
    if first == '{' || first == '[' || first == '"' {
        let v: Value = serde_json::from_str(t).map_err(|e| format!("invalid JSON: {e}"))?;
        dai_rules_from_value(&v)
    } else {
        dai::parse_dai_rules(t)
    }
}

fn opt_u64(o: &serde_json::Map<String, Value>, key: &str) -> Result<Option<u64>, String> {
    match o.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("{key} must be a non-negative integer")),
    }
}

fn opt_nonneg_number(o: &serde_json::Map<String, Value>, key: &str) -> Result<(), String> {
    match o.get(key) {
        None | Some(Value::Null) => Ok(()),
        Some(v) => match v.as_f64() {
            Some(n) if n.is_finite() && n >= 0.0 => Ok(()),
            _ => Err(format!("{key} must be a non-negative number")),
        },
    }
}

// ---------------- SNMP trap helpers ----------------

fn parse_trap_kind(raw: &str) -> Result<snmp::TrapKind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "los" | "loss_of_signal" | "loss-of-signal" | "livelossofsignalev" => Ok(snmp::TrapKind::LossOfSignal),
        "encoder" | "encoder_failed" | "encoder-failed" | "liveencoderfailedev" => Ok(snmp::TrapKind::EncoderFailed),
        "disk" | "disk_space" | "disk-space" | "livediskspaceev" => Ok(snmp::TrapKind::DiskSpace),
        other => Err(format!("unknown trap kind '{other}' (expected los, encoder or disk)")),
    }
}

fn parse_trap_bool(o: &serde_json::Map<String, Value>, keys: &[&str]) -> Result<Option<bool>, String> {
    for key in keys {
        let Some(v) = o.get(*key) else { continue };
        if v.is_null() {
            continue;
        }
        return match v {
            Value::Bool(b) => Ok(Some(*b)),
            Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" | "lost" | "failed" => Ok(Some(true)),
                "false" | "0" | "no" | "gained" | "ok" => Ok(Some(false)),
                _ => Err(format!("{key} must be a boolean state (true/false)")),
            },
            _ => Err(format!("{key} must be a boolean state")),
        };
    }
    Ok(None)
}

fn parse_disk_space_state(raw: &str) -> Result<snmp::DiskSpaceState, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "low" => Ok(snmp::DiskSpaceState::Low),
        "critical" => Ok(snmp::DiskSpaceState::Critical),
        "exhausted" => Ok(snmp::DiskSpaceState::Exhausted),
        other => Err(format!("unknown disk_state '{other}' (expected Low, Critical or Exhausted)")),
    }
}

fn trap_kind_catalog() -> Vec<(&'static str, snmp::TrapEvent)> {
    vec![
        ("los", snmp::loss_of_signal_trap("cap1", "SDI 1", true, 1234)),
        ("encoder", snmp::encoder_failed_trap("cap1", "enc-A", true, 1234)),
        ("disk", snmp::disk_space_trap("cap1", snmp::DiskSpaceState::Critical, 1234)),
    ]
}

/// Parse trap request fields (`kind`, `server_name`, `subject`, state flags, `timestamp_ms`)
/// into a `TrapEvent`.  Used by both `POST /api/snmp/traps/preview` (server_name required)
/// and `POST /api/snmp/traps/send` (server_name defaults to `default_server_name`).
fn parse_trap_event_fields(
    o: &serde_json::Map<String, Value>,
    default_server_name: Option<&str>,
) -> Result<snmp::TrapEvent, String> {
    let kind = match o.get("kind") {
        Some(Value::String(s)) => parse_trap_kind(s)?,
        Some(_) => return Err("kind must be a string (los, encoder or disk)".into()),
        None => return Err("kind is required (los, encoder or disk)".into()),
    };
    let server_name = match o.get("server_name") {
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        Some(Value::String(_)) => return Err("server_name must not be empty".into()),
        Some(Value::Null) | None => match default_server_name {
            Some(s) if !s.trim().is_empty() => s.trim().to_string(),
            _ => return Err("server_name is required".into()),
        },
        Some(_) => return Err("server_name must be a string".into()),
    };
    let subject = match o.get("subject") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.trim().to_string(),
        Some(_) => return Err("subject must be a string".into()),
    };
    let timestamp_ms = match opt_u64(o, "timestamp_ms") {
        Ok(Some(n)) => n,
        Ok(None) => 0,
        Err(e) => return Err(e),
    };
    Ok(match kind {
        snmp::TrapKind::LossOfSignal => {
            let lost = parse_trap_bool(o, &["lost", "state"])?.unwrap_or(false);
            snmp::loss_of_signal_trap(&server_name, &subject, lost, timestamp_ms)
        }
        snmp::TrapKind::EncoderFailed => {
            let failed = parse_trap_bool(o, &["failed", "state"])?.unwrap_or(false);
            snmp::encoder_failed_trap(&server_name, &subject, failed, timestamp_ms)
        }
        snmp::TrapKind::DiskSpace => {
            let raw_state = match (o.get("disk_state"), o.get("state")) {
                (Some(Value::String(s)), _) => Some(s.as_str()),
                (_, Some(Value::String(s))) => Some(s.as_str()),
                (Some(Value::Null), Some(Value::Null)) | (None, None) => None,
                (Some(Value::Null), None) | (None, Some(Value::Null)) => None,
                _ => return Err("disk_state must be Low, Critical or Exhausted".into()),
            };
            let disk_state = match raw_state {
                Some(s) => parse_disk_space_state(s)?,
                None => snmp::DiskSpaceState::Low,
            };
            snmp::disk_space_trap(&server_name, disk_state, timestamp_ms)
        }
    })
}

fn channel_ingest_workers(
) -> &'static std::sync::Mutex<std::collections::BTreeMap<(u64, u32), crate::ingest::IngestProcess>> {
    static WORKERS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::BTreeMap<(u64, u32), crate::ingest::IngestProcess>>,
    > = std::sync::OnceLock::new();
    WORKERS.get_or_init(|| std::sync::Mutex::new(std::collections::BTreeMap::new()))
}

/// Stop and unregister a channel's ingest worker (if any).
fn stop_channel_worker(engine_id: u64, cid: u32) -> bool {
    match channel_ingest_workers().lock().unwrap_or_else(|e| e.into_inner()).remove(&(engine_id, cid)) {
        Some(mut w) => {
            w.stop();
            true
        }
        None => false,
    }
}

/// Start (or replace) the ingest worker registered for `(engine_id, channel_id)`.
/// Parse optional hardware-acceleration / resource policy from a JSON body.
/// Accepts either an `encode` object or the policy keys at the top level.
fn parse_encode_options(
    o: &serde_json::Map<String, Value>,
) -> Result<Option<crate::hwaccel::EncodeOptions>, String> {
    if let Some(v) = o.get("encode") {
        return match v {
            Value::Null => Ok(None),
            Value::Object(map) => crate::hwaccel::EncodeOptions::from_json(map).map(Some),
            _ => Err("field 'encode' must be an object".into()),
        };
    }
    let mut policy = serde_json::Map::new();
    for key in [
        "codec", "prefer", "force_gpu", "threads", "filter_threads", "bitrate",
        "low_priority", "encoder", "device", "gpu",
    ] {
        if let Some(v) = o.get(key) {
            policy.insert(key.to_string(), v.clone());
        }
    }
    if policy.is_empty() {
        Ok(None)
    } else {
        crate::hwaccel::EncodeOptions::from_json(&policy).map(Some)
    }
}

fn start_channel_worker(
    engine_id: u64,
    cid: u32,
    input: &str,
    out: &std::path::Path,
    seconds: Option<f64>,
    copy: bool,
) -> Result<Value, String> {
    start_channel_worker_with_options(
        engine_id,
        cid,
        input,
        out,
        seconds,
        copy,
        &crate::hwaccel::EncodeOptions::default(),
    )
}

fn start_channel_worker_with_options(
    engine_id: u64,
    cid: u32,
    input: &str,
    out: &std::path::Path,
    seconds: Option<f64>,
    copy: bool,
    opts: &crate::hwaccel::EncodeOptions,
) -> Result<Value, String> {
    let mut guard = channel_ingest_workers().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut old) = guard.remove(&(engine_id, cid)) {
        old.stop();
    }
    match crate::ingest::IngestProcess::start_with_options(cid, input, out, seconds, copy, opts) {
        Ok(mut worker) => {
            let snapshot = worker.to_json();
            guard.insert((engine_id, cid), worker);
            Ok(snapshot)
        }
        Err(e) => Err(e),
    }
}

/// Output path for a channel's bound ingest worker: the channel's `capture_out`
/// when set, otherwise `data/captures/channel-<id>.ts`.
fn channel_capture_out(engine: &CaptureEngine, cid: u32) -> PathBuf {
    match engine.channel(cid).and_then(|c| c.capture_out.as_deref()).map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from("data").join("captures").join(format!("channel-{cid}.ts")),
    }
}

/// Auto-start the channel's configured ffmpeg ingest worker when the channel is
/// `Recording` and has a `capture_input` binding.  Returns the worker snapshot.
fn ensure_channel_ingest(engine: &CaptureEngine, cid: u32) -> Option<Value> {
    let ch = engine.channel(cid)?;
    if ch.state != ChannelState::Recording {
        return None;
    }
    let input = ch.capture_input.as_deref()?.trim();
    if input.is_empty() {
        return None;
    }
    let out = channel_capture_out(engine, cid);
    // Channel bindings carry no copy flag: transcode to MPEG-TS so any input works.
    match start_channel_worker(engine.instance_id, cid, input, &out, ch.capture_seconds, false) {
        Ok(snapshot) => Some(snapshot),
        Err(e) => {
            eprintln!("opencapture: channel {cid} ingest start failed: {e}");
            None
        }
    }
}

/// Spawn bound ingest workers for every job id started by a scheduler tick.
fn spawn_ingest_for_started_jobs(engine: &CaptureEngine, started: &[u64]) -> Vec<Value> {
    let mut workers = Vec::new();
    for jid in started {
        if let Some(job) = engine.job(*jid) {
            if let Some(snapshot) = ensure_channel_ingest(engine, job.channel_id) {
                workers.push(snapshot);
            }
        }
    }
    workers
}

/* ------------------------------------------------------------------ *
 * Console feature helpers: gang actions, Tape Capture, group detail,  *
 * CSV EDL download.                                                   *
 * ------------------------------------------------------------------ */

fn group_by_key(engine: &CaptureEngine, key: &str) -> Option<usize> {
    engine.groups.iter().position(|g| group_key_matches(g, key))
}

fn group_detail_json(engine: &CaptureEngine, g: &Group) -> Value {
    let systems: Vec<Value> = engine
        .channels
        .iter()
        .map(|c| {
            json!({
                "id": format!("channel-{}", c.id),
                "channel_id": c.id,
                "name": c.name,
                "source": c.source,
                "role": c.trigger.as_str(),
                "state": c.state.as_str(),
                "status": if c.state == ChannelState::Failed { "Inactive" } else { "Active" },
            })
        })
        .collect();
    let probe = engine.console.group_probes.get(&g.id);
    let connection_chiclet = match probe {
        Some(p) if p.reachable => "Online",
        Some(_) => "Offline",
        None => "Configured",
    };
    let probe_status = match probe {
        Some(p) => p.status.clone(),
        None => "Not Probed".to_string(),
    };
    json!({
        "group": g.to_json(),
        "details": {
            "connection": {
                "address": g.address, "port": g.port, "peer_address": g.address,
                "configured": true, "chiclet": connection_chiclet, "status": probe_status,
                "probe_mode": g.probe_mode, "probe_interval_secs": g.probe_interval_secs,
                "reachable": probe.map(|p| p.reachable),
                "method": probe.map(|p| p.method.clone()),
                "mode": probe.map(|p| p.mode.clone()),
                "latency_ms": probe.and_then(|p| p.latency_ms),
                "http_status": probe.and_then(|p| p.http_status),
                "probed_at_epoch": probe.map(|p| p.probed_at_epoch),
                "probe": probe.map(|p| p.to_json()),
            },
            "auth": {
                "mode": "Local Users", "users": g.users.len(),
                "chiclet": if g.users.is_empty() { "No Users" } else { "Configured" },
            },
            "redundancy": {
                "mode": if g.extra_servers.is_empty() { "Standalone" } else { "Redundant" },
                "extra_servers": g.extra_servers.len(),
                "chiclet": if g.extra_servers.is_empty() { "Standalone" } else { "Redundant" },
            },
            "licensing": {
                "mode": "Open Source", "active": true,
                "note": "Open-source build: no license key required.",
            },
            "systems": systems,
            "extra_servers": g.extra_servers,
            "inactive_specifications": g.inactive_specifications,
            "peer_address": g.address,
            "connect_system": { "connected": !engine.channels.is_empty(), "systems": systems.len() },
        },
    })
}

fn handle_channel_gang(engine: &mut CaptureEngine, body: &str) -> (u16, Value) {
    let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
    let Some(o) = v.as_object() else {
        return (400, json!({"error": "gang body must be a JSON object"}));
    };
    let Some(action) = o.get("action").and_then(Value::as_str) else {
        return (400, json!({"error": "action is required (gang_all, ungang_all, record_ganged, stop_ganged, record_all, stop_all)"}));
    };
    match action {
        "gang_all" => {
            let mut ganged = Vec::new();
            let mut skipped = Vec::new();
            for c in engine.channels.clone() {
                if console::gang_eligible(c.trigger) {
                    engine.console.options_mut(c.id).gang = true;
                    ganged.push(c.id);
                } else {
                    skipped.push(json!({
                        "channel_id": c.id,
                        "reason": "Gang Recording is not available for this trigger",
                    }));
                }
            }
            let count = ganged.len();
            (200, json!({"ok": true, "action": "gang_all", "ganged": ganged, "skipped": skipped, "count": count}))
        }
        "ungang_all" => {
            let mut unganged = Vec::new();
            for c in engine.channels.clone() {
                engine.console.options_mut(c.id).gang = false;
                unganged.push(c.id);
            }
            let count = unganged.len();
            (200, json!({"ok": true, "action": "ungang_all", "ganged": [], "unganged": unganged, "count": count}))
        }
        "record_ganged" | "record_all" => {
            if !engine.settings.preferences.immediate_ganged_start {
                return (409, json!({
                    "ok": false,
                    "error": "immediate ganged start is disabled in Preferences",
                    "gated": "immediate_ganged_start",
                }));
            }
            let opts = match RecordOptions::from_json(&v) {
                Ok(o) => o,
                Err(e) => return (400, json!({"error": e})),
            };
            let targets: Vec<u32> = engine
                .channels
                .iter()
                .filter(|c| {
                    if action == "record_all" {
                        matches!(c.state, ChannelState::Waiting | ChannelState::Queued)
                    } else {
                        engine.console.options(c.id).gang
                    }
                })
                .map(|c| c.id)
                .collect();
            if targets.is_empty() {
                let msg = if action == "record_all" {
                    "no channels are ready to record (Waiting or Queued)"
                } else {
                    "no channels are ganged"
                };
                return (409, json!({"ok": false, "error": msg, "started": [], "skipped": []}));
            }
            let mut started = Vec::new();
            let mut skipped = Vec::new();
            for cid in targets {
                match start_channel_with_worker(engine, cid, &opts) {
                    Ok((jid, worker)) => {
                        let mut item = json!({
                            "channel_id": cid,
                            "job_id": jid,
                            "base_name": opts.base_name,
                            "state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
                        });
                        if let Some(j) = engine.job(jid) {
                            item["job_state"] = json!(j.state.as_str());
                            item["timed"] = json!(j.timed);
                            item["next_day"] = json!(j.next_day);
                            item["start_offset_secs"] = json!(j.start_offset_secs);
                            item["scheduled_start_secs"] = json!(j.scheduled_start_secs);
                        }
                        if let Some(w) = worker {
                            item["ingest"] = w;
                        }
                        started.push(item);
                    }
                    Err(e) => skipped.push(json!({"channel_id": cid, "reason": e})),
                }
            }
            let ok = !started.is_empty();
            let count = started.len();
            let mut out = json!({"ok": ok, "action": action, "started": started, "skipped": skipped, "count": count});
            if !ok {
                out["error"] = json!("no selected channels could start recording");
                return (409, out);
            }
            (200, out)
        }
        "stop_ganged" | "stop_all" => {
            if !engine.settings.preferences.immediate_ganged_stop {
                return (409, json!({
                    "ok": false,
                    "error": "immediate ganged stop is disabled in Preferences",
                    "gated": "immediate_ganged_stop",
                }));
            }
            let targets: Vec<u32> = engine
                .channels
                .iter()
                .filter(|c| {
                    c.state == ChannelState::Recording
                        && (action == "stop_all" || engine.console.options(c.id).gang)
                })
                .map(|c| c.id)
                .collect();
            if targets.is_empty() {
                let msg = if action == "stop_all" {
                    "no channels are currently recording"
                } else {
                    "no ganged channels are recording"
                };
                return (409, json!({"ok": false, "error": msg, "stopped": [], "skipped": []}));
            }
            let mut stopped = Vec::new();
            let mut skipped = Vec::new();
            for cid in targets {
                match engine.stop_channel(cid) {
                    Ok(()) => {
                        let stopped_ingest = stop_channel_worker(engine.instance_id, cid);
                        let state = engine.channel(cid).map(|c| c.state.as_str()).unwrap_or("");
                        stopped.push(json!({
                            "channel_id": cid, "state": state, "stopped_ingest": stopped_ingest,
                        }));
                    }
                    Err(e) => skipped.push(json!({"channel_id": cid, "reason": e})),
                }
            }
            let ok = !stopped.is_empty();
            let count = stopped.len();
            let mut out = json!({"ok": ok, "action": action, "stopped": stopped, "skipped": skipped, "count": count});
            if !ok {
                out["error"] = json!("no selected channels could be stopped");
                return (409, out);
            }
            (200, out)
        }
        other => (400, json!({"error": format!("unknown gang action '{other}'")})),
    }
}

fn tape_workflow_id(engine: &CaptureEngine, o: &serde_json::Map<String, Value>) -> Result<u32, String> {
    match o.get("workflow_id") {
        Some(Value::Null) | None => engine
            .workflows
            .iter()
            .find(|w| w.actions.iter().any(|a| a == "Tape"))
            .map(|w| w.id)
            .ok_or_else(|| "no Tape workflow available; create a Tape workflow first".to_string()),
        Some(v) => {
            let wid = v
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| "workflow_id must be a positive integer".to_string())?;
            let wf = engine.workflow(wid).ok_or_else(|| "workflow not found".to_string())?;
            if !wf.actions.iter().any(|a| a == "Tape") {
                return Err(format!("workflow #{wid} is not a Tape workflow"));
            }
            Ok(wid)
        }
    }
}

/// Cancel a multi-tape capture run: stop the ingest worker, clear the channel back to Waiting,
/// mark the job Complete and mark the run + remaining stages cancelled.
fn tape_run_cancel(engine: &mut CaptureEngine, rid: u64) -> (u16, Value) {
    let Some(pos) = engine.console.tape_runs.iter().position(|r| r.id == rid) else {
        return (404, json!({"error": "capture run not found"}));
    };
    let snapshot = engine.console.tape_runs[pos].clone();
    if snapshot.status != "recording" && snapshot.status != "waiting_for_tape" {
        return (409, json!({"error": format!("capture run is {}; cannot cancel", snapshot.status)}));
    }
    let cid = snapshot.channel_id;
    let jid = snapshot.job_id;
    let stopped_ingest = stop_channel_worker(engine.instance_id, cid);
    if engine.channel(cid).map(|c| c.state) == Some(ChannelState::Recording) {
        let _ = engine.stop_channel(cid);
    }
    match engine.channel(cid).map(|c| c.state) {
        Some(ChannelState::Pending) => {
            let _ = engine.complete_channel(cid);
            let _ = engine.reset_channel(cid);
        }
        Some(ChannelState::Complete) | Some(ChannelState::WaitingForTape) => {
            let _ = engine.reset_channel(cid);
        }
        Some(ChannelState::Queued) => {
            if let Some(ch) = engine.channels.iter_mut().find(|c| c.id == cid) {
                ch.state = ChannelState::Waiting;
            }
        }
        _ => {}
    }
    if let Some(j) = engine.jobs.iter_mut().find(|j| j.id == jid) {
        j.state = ChannelState::Complete;
    }
    let run_after = {
        let run = engine.console.tape_run_mut(rid).unwrap();
        for (i, stage) in run.stages.iter_mut().enumerate() {
            if i == run.current || stage.status == "pending" || stage.status == "recording" {
                if stage.status != "captured" {
                    stage.status = "cancelled".into();
                }
            }
            if stage.status == "pending" || stage.status == "recording" {
                stage.status = "cancelled".into();
            }
        }
        run.status = "cancelled".into();
        run.clone()
    };
    (200, json!({
        "ok": true,
        "action": "cancel",
        "run_id": rid,
        "run": run_after.to_json(),
        "status": "cancelled",
        "channel_state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
        "job_state": "Complete",
        "stopped_ingest": stopped_ingest,
    }))
}

fn mark_tape_stage_clips(
    engine: &mut CaptureEngine,
    run: &console::TapeCaptureRun,
    stage_index: usize,
    primary_config: &str,
    secondary_config: &str,
    disable_secondary: bool,
) {
    let Some(stage) = run.stages.get(stage_index) else { return };
    let tape_name = stage.tape_name.clone();
    let ids = stage.clip_ids.clone();
    let wf = engine.workflow(run.workflow_id).cloned();
    let primary_eff = if primary_config.trim().is_empty() {
        wf.as_ref().map(|w| workflow_output_config_name(engine, w, 0)).unwrap_or_default()
    } else {
        primary_config.to_string()
    };
    let secondary_eff = if secondary_config.trim().is_empty() {
        wf.as_ref().map(|w| workflow_output_config_name(engine, w, 1)).unwrap_or_default()
    } else {
        secondary_config.to_string()
    };
    let policy = wf.as_ref().map(|w| tape_policy_json(w, false)).unwrap_or(Value::Null);
    for id in ids {
        let clip_now = engine.console.clip(id).cloned();
        let vars = wf.as_ref().map(|w| {
            resolve_tape_variables(w, clip_now.as_ref(), run.job_id, &primary_eff, &secondary_eff, disable_secondary, w.tape_action.stitch_clips)
        }).unwrap_or_default();
        let filename = wf.as_ref().and_then(|w| render_tape_output_filename(w, &run.base_name, &vars));
        let plan = match (wf.as_ref(), clip_now.as_ref()) {
            (Some(w), Some(c)) => Some(clip_execution_plan(c, &w.tape_action)),
            _ => None,
        };
        let mut base_meta = serde_json::Map::new();
        base_meta.insert("mode".into(), json!("capture_clips"));
        base_meta.insert("capture".into(), json!("Capture Clips"));
        base_meta.insert("tape_name".into(), json!(tape_name));
        base_meta.insert("workflow_id".into(), json!(run.workflow_id.to_string()));
        base_meta.insert("job_id".into(), json!(run.job_id.to_string()));
        base_meta.insert("run_id".into(), json!(run.id.to_string()));
        base_meta.insert("stage_index".into(), json!(stage_index.to_string()));
        base_meta.insert("base_name".into(), json!(run.base_name));
        base_meta.insert("primary_configuration".into(), json!(primary_eff));
        base_meta.insert("secondary_configuration".into(), json!(secondary_eff));
        base_meta.insert("disable_secondary".into(), json!(disable_secondary.to_string()));
        let enriched = enrich_clip_metadata(&base_meta, &policy, plan.as_ref(), &vars, filename.as_deref());
        let mut patch = serde_json::Map::new();
        if let Some(loc) = &run.output_location {
            patch.insert("output_location".into(), json!(loc));
        }
        patch.insert("metadata".into(), Value::Object(enriched));
        patch.insert("log".into(), json!({
            "capture": "Capture Clips", "base_name": run.base_name, "run_id": run.id.to_string(),
        }));
        let _ = engine.console.update_clip_json(id, &Value::Object(patch));
        if let Some(slot) = engine.console.clips.iter_mut().find(|c| c.id == id) {
            slot.captured = true;
            slot.log.insert("captured".into(), "true".into());
            if let Some(f) = &filename {
                slot.log.insert("output_filename".into(), f.clone());
            }
        }
    }
}

/// Advance a multi-tape capture run to the next tape (WaitingForTape) or complete the final
/// tape; `resume` moves a WaitingForTape run back into Recording for the next tape.
fn tape_run_action(engine: &mut CaptureEngine, rid: u64, resume: bool) -> (u16, Value) {
    let Some(pos) = engine.console.tape_runs.iter().position(|r| r.id == rid) else {
        return (404, json!({"error": "capture run not found"}));
    };
    let snapshot = engine.console.tape_runs[pos].clone();
    if resume {
        if snapshot.status != "waiting_for_tape" {
            return (409, json!({"error": format!("capture run is {}; not waiting for a tape", snapshot.status)}));
        }
        let idx = snapshot.current;
        if idx >= snapshot.stages.len() {
            return (409, json!({"error": "no more tapes in this capture run"}));
        }
        let cid = snapshot.channel_id;
        if let Err(e) = engine.resume_channel(cid) {
            return (409, json!({"error": e}));
        }
        let worker = ensure_channel_ingest(engine, cid);
        let run_after = {
            let run = engine.console.tape_run_mut(rid).unwrap();
            run.status = "recording".into();
            run.resumes += 1;
            run.stages[idx].status = "recording".into();
            run.clone()
        };
        mark_tape_stage_clips(engine, &run_after, idx, "", "", false);
        let stage = &run_after.stages[idx];
        let clips: Vec<Value> = stage
            .clip_ids
            .iter()
            .filter_map(|id| engine.console.clip(*id).map(|c| c.to_json(Some(&stage.tape_name))))
            .collect();
        let run_json = run_after.to_json();
        let next_tape = run_json.get("next_tape").cloned().unwrap_or(Value::Null);
        let mut out = json!({
            "ok": true,
            "action": "resume",
            "run_id": rid,
            "run": run_json,
            "status": "recording",
            "resumed": run_after.resumes,
            "stage_index": idx,
            "tape_id": stage.tape_id,
            "tape_name": stage.tape_name,
            "clip_ids": stage.clip_ids,
            "clips": clips,
            "channel_state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
            "job_state": engine.job(run_after.job_id).map(|j| j.state.as_str()).unwrap_or(""),
            "next_tape": next_tape,
        });
        if let Some(w) = worker {
            out["ingest"] = w;
        }
        return (200, out);
    }
    if snapshot.status != "recording" {
        return (409, json!({"error": format!("capture run is {}; not recording", snapshot.status)}));
    }
    let cid = snapshot.channel_id;
    let jid = snapshot.job_id;
    let cur = snapshot.current;
    if cur >= snapshot.stages.len() {
        return (409, json!({"error": "capture run has no active tape stage"}));
    }
    let stopped_ingest = stop_channel_worker(engine.instance_id, cid);
    if engine.channel(cid).map(|c| c.state) == Some(ChannelState::Recording) {
        let _ = engine.stop_channel(cid);
    }
    let is_last = cur + 1 >= snapshot.stages.len();
    if is_last {
        if engine.channel(cid).map(|c| c.state) == Some(ChannelState::Pending) {
            let _ = engine.complete_channel(cid);
        }
        if let Some(j) = engine.jobs.iter_mut().find(|j| j.id == jid) {
            j.state = ChannelState::Complete;
        }
        if engine.channel(cid).map(|c| c.state) == Some(ChannelState::Complete) {
            let _ = engine.reset_channel(cid);
        }
        let run_after = {
            let run = engine.console.tape_run_mut(rid).unwrap();
            run.stages[cur].status = "captured".into();
            run.status = "complete".into();
            run.clone()
        };
        mark_tape_stage_clips(engine, &run_after, cur, "", "", false);
        let tape = &run_after.stages[cur];
        return (200, json!({
            "ok": true,
            "action": "advance",
            "run_id": rid,
            "run": run_after.to_json(),
            "status": "complete",
            "stage_index": cur,
            "tape_id": tape.tape_id,
            "tape_name": tape.tape_name,
            "clip_ids": tape.clip_ids,
            "channel_state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
            "job_state": "Complete",
            "next_tape": Value::Null,
            "prompt": Value::Null,
            "stopped_ingest": stopped_ingest,
        }));
    }
    let next_idx = cur + 1;
    if let Err(e) = engine.wait_for_tape_channel(cid, jid) {
        return (409, json!({"error": e}));
    }
    let run_after = {
        let run = engine.console.tape_run_mut(rid).unwrap();
        run.stages[cur].status = "captured".into();
        run.current = next_idx;
        run.status = "waiting_for_tape".into();
        run.clone()
    };
    mark_tape_stage_clips(engine, &run_after, cur, "", "", false);
    let next = &run_after.stages[next_idx];
    let prompt = format!("Insert tape \"{}\" and press Resume", next.tape_name);
    (200, json!({
        "ok": true,
        "action": "advance",
        "run_id": rid,
        "run": run_after.to_json(),
        "status": "waiting_for_tape",
        "stage_index": next_idx,
        "next_tape": next.tape_name,
        "next_tape_id": next.tape_id,
        "next_clip_ids": next.clip_ids,
        "prompt": prompt,
        "channel_state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
        "job_state": engine.job(jid).map(|j| j.state.as_str()).unwrap_or(""),
        "stopped_ingest": stopped_ingest,
    }))
}

fn shift_tc_frames(tc: &str, delta_frames: i32) -> Result<String, String> {
    let frames = crate::workflow::parse_timecode(tc)? as i64;
    let day = 24 * 3600 * crate::workflow::TIMECODE_FPS as i64;
    let shifted = ((frames + i64::from(delta_frames)) % day + day) % day;
    Ok(crate::workflow::format_timecode(shifted as u64))
}

fn workflow_output_config_name(engine: &CaptureEngine, wf: &crate::spec::Workflow, index: usize) -> String {
    let Some(o) = wf.outputs.get(index) else { return String::new() };
    if !o.config_name.trim().is_empty() {
        return o.config_name.clone();
    }
    if let Some(tid) = o.template_id {
        if let Some(t) = engine.console.output_template(tid) {
            return t.name.clone();
        }
    }
    String::new()
}

/// Resolved Tape action policy for a capture (abort takes precedence over new-file on
/// discontinuity, and is ignored for Whole Tape Capture).
fn tape_policy_json(wf: &crate::spec::Workflow, whole: bool) -> Value {
    let t = &wf.tape_action;
    let abort_effective = t.abort_on_discontinuity && !whole;
    let create_new_effective = t.create_new_file_on_discontinuity && !abort_effective;
    json!({
        "pre_roll_secs": t.pre_roll_secs,
        "post_roll_secs": t.post_roll_secs,
        "ignore_lost_frames": t.ignore_lost_frames,
        "discontinuity_threshold": t.discontinuity_threshold,
        "discontinuity_cooldown_enabled": t.discontinuity_cooldown_enabled,
        "discontinuity_cooldown_secs": t.discontinuity_cooldown_secs,
        "abort_on_discontinuity": abort_effective,
        "abort_on_discontinuity_ignored": whole && t.abort_on_discontinuity,
        "create_new_file_on_discontinuity": create_new_effective,
        "ignore_frames_when_servo_not_locked": t.ignore_frames_when_servo_not_locked,
        "create_new_file_when_servo_relocks": t.create_new_file_when_servo_relocks,
        "use_duration_over_markout": t.use_duration_over_markout,
        "treat_input_as_progressive": t.treat_input_as_progressive,
        "rs422_timecode_delay_frames": t.rs422_timecode_delay,
        "rewind_tape": t.rewind_tape,
        "stitch_clips": t.stitch_clips,
        "stitch_clip_base_name": t.stitch_clip_base_name,
        "stitch_behavior": t.stitch_behavior,
        "allow_secondary_output_disabled": t.allow_secondary_output_disabled,
        "disable_tape_reel_name": t.disable_tape_reel_name,
        "ignore_discontinuity": t.ignore_discontinuity,
        "stop_at_end_of_tape": t.stop_at_end_of_tape,
        "timecode_override_enable": t.timecode_override_enable,
        "timecode_override": t.timecode_override,
        "whole_tape": whole,
    })
}

fn clip_execution_plan(clip: &console::Clip, t: &crate::spec::TapeActionSettings) -> Value {
    let delay = t.rs422_timecode_delay;
    let effective_in = clip.mark_in.as_deref().map(|tc| shift_tc_frames(tc, delay).unwrap_or_else(|_| tc.to_string()));
    let mut effective_out = clip.mark_out.as_deref().map(|tc| shift_tc_frames(tc, delay).unwrap_or_else(|_| tc.to_string()));
    let mut effective_duration = clip.duration_secs;
    if t.use_duration_over_markout {
        // Use Duration Over Markout: ignore the clip Mark Out and roll for the clip Duration.
        if let (Some(in_tc), Some(d)) = (effective_in.as_deref(), clip.duration_secs) {
            effective_out = crate::workflow::add_seconds_to_timecode(in_tc, d).ok();
            effective_duration = Some(d);
        }
    } else if let (Some(i), Some(o)) = (effective_in.as_deref(), effective_out.as_deref()) {
        if let Ok(d) = crate::workflow::timecode_span_secs(i, o) {
            effective_duration = Some(d);
        }
    }
    let roll_total = effective_duration.map(|d| d + u64::from(t.pre_roll_secs) + u64::from(t.post_roll_secs));
    json!({
        "clip_id": clip.id,
        "clip_name": clip.name,
        "mark_in": clip.mark_in,
        "mark_out": clip.mark_out,
        "rs422_timecode_delay_frames": delay,
        "effective_mark_in": effective_in,
        "effective_mark_out": effective_out,
        "duration_secs": clip.duration_secs,
        "effective_duration_secs": effective_duration,
        "pre_roll_secs": t.pre_roll_secs,
        "post_roll_secs": t.post_roll_secs,
        "roll_total_secs": roll_total,
        "use_duration_over_markout": t.use_duration_over_markout,
    })
}

fn resolve_tape_variables(
    wf: &crate::spec::Workflow,
    clip: Option<&console::Clip>,
    seed_id: u64,
    primary_config: &str,
    secondary_config: &str,
    disable_secondary: bool,
    stitch_enabled: bool,
) -> BTreeMap<String, String> {
    let mut all: BTreeMap<String, String> = BTreeMap::new();
    all.insert("Is Output Stitched".into(), if stitch_enabled { "True" } else { "False" }.into());
    all.insert("Primary Configuration".into(), if primary_config.is_empty() { "Default" } else { primary_config }.into());
    all.insert(
        "Secondary Configuration".into(),
        if disable_secondary { "Disabled" } else if secondary_config.is_empty() { "Default" } else { secondary_config }.into(),
    );
    let lookup = |needle: &str, alt: &str| -> Option<String> {
        clip.and_then(|c| {
            c.metadata
                .iter()
                .find(|(k, _)| {
                    let lower = k.to_ascii_lowercase();
                    lower == needle.to_ascii_lowercase() || lower == alt.to_ascii_lowercase() || lower.ends_with(&format!(" {}", needle.to_ascii_lowercase()))
                })
                .map(|(_, v)| v.clone())
        })
    };
    let seed = if seed_id == 0 { 1 } else { seed_id };
    let master = lookup("Master Mob ID", "master_mob_id").unwrap_or_else(|| format!("master-{}-{seed:04}", wf.id));
    let source = lookup("Source Mob ID", "source_mob_id").unwrap_or_else(|| format!("source-{}-{seed:04}", wf.id));
    all.insert("Master Mob ID".into(), master);
    all.insert("Source Mob ID".into(), source);
    all.insert("Workflow Name".into(), wf.name.clone());
    let mut out = BTreeMap::new();
    for name in &wf.generate_variables {
        if let Some(v) = all.get(name) {
            out.insert(name.clone(), v.clone());
        }
    }
    out
}

fn render_tape_output_filename(
    wf: &crate::spec::Workflow,
    base_name: &str,
    variables: &BTreeMap<String, String>,
) -> Option<String> {
    let template = wf.outputs.first().map(|o| o.template.trim()).filter(|s| !s.is_empty()).unwrap_or("{base}");
    let epoch_ms = (crate::workflow::unix_now_secs() * 1000.0).max(0.0) as u64;
    crate::spec::render_filename_pattern(template, base_name, &wf.name, &wf.source, variables, epoch_ms).ok()
}

fn effective_stitch_timecode(engine: &CaptureEngine, wf: &crate::spec::Workflow) -> String {
    let t = &wf.tape_action;
    if t.timecode_override_enable && !t.timecode_override.trim().is_empty() {
        t.timecode_override.clone()
    } else {
        engine.console.timecode_override_text()
    }
}

fn stitch_plan_json(engine: &CaptureEngine, wf: &crate::spec::Workflow, clip_count: usize) -> Value {
    let t = &wf.tape_action;
    let names = if t.stitch_clips {
        crate::tape::stitched_names(clip_count.max(1), &t.stitch_clip_base_name)
    } else {
        Vec::new()
    };
    json!({
        "enabled": t.stitch_clips,
        "base_name": t.stitch_clip_base_name,
        "behavior": "Direct Convert",
        "names": names,
        "timecode_override": effective_stitch_timecode(engine, wf),
    })
}

fn enrich_clip_metadata(
    base: &serde_json::Map<String, Value>,
    policy: &Value,
    plan: Option<&Value>,
    vars: &BTreeMap<String, String>,
    output_filename: Option<&str>,
) -> serde_json::Map<String, Value> {
    let mut meta = base.clone();
    let mut insert_scalar = |map: &mut serde_json::Map<String, Value>, key: &str, v: &Value| {
        match v {
            Value::String(s) => { map.insert(key.to_string(), json!(s)); }
            Value::Bool(b) => { map.insert(key.to_string(), json!(b.to_string())); }
            Value::Number(n) => { map.insert(key.to_string(), json!(n.to_string())); }
            _ => {}
        }
    };
    if let Some(po) = policy.as_object() {
        for (k, v) in po {
            insert_scalar(&mut meta, k, v);
        }
    }
    if let Some(plan_obj) = plan.and_then(Value::as_object) {
        for (k, v) in plan_obj {
            if k == "clip_id" || k == "clip_name" { continue; }
            insert_scalar(&mut meta, k, v);
        }
    }
    if let Some(f) = output_filename {
        meta.insert("output_filename".into(), json!(f));
    }
    for (k, v) in vars {
        meta.insert(format!("variable.{k}"), json!(v));
        meta.insert(k.clone(), json!(v));
    }
    meta
}

/// Base path for a tape/capture run's output: explicit channel `capture_out` first (the
/// bound ingest worker writes there), then the workflow's primary output location joined
/// with the rendered filename, otherwise the default channel capture path.
fn capture_base_output_path(
    engine: &CaptureEngine,
    cid: u32,
    wf: &crate::spec::Workflow,
    output_filename: Option<&str>,
    base_name: &str,
) -> PathBuf {
    if let Some(p) = engine
        .channel(cid)
        .and_then(|c| c.capture_out.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return PathBuf::from(p);
    }
    if let Some(out) = wf.outputs.first() {
        let loc = out.location.trim();
        if !loc.is_empty() {
            let fname = output_filename
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("{}.ts", base_name.trim().replace(['/', '\\'], "_")));
            return PathBuf::from(loc).join(fname);
        }
    }
    channel_capture_out(engine, cid)
}

fn active_recording_job_id(engine: &CaptureEngine, cid: u32) -> Option<u64> {
    engine
        .jobs
        .iter()
        .rev()
        .find(|j| j.channel_id == cid && j.state == ChannelState::Recording)
        .map(|j| j.id)
}

/// Parse and normalize a discontinuity event body. Supports explicit events (empty body,
/// `force: true` or `kind: "explicit"`), lost-frame counts with the configured threshold,
/// and deterministic timecode transitions (`previous_timecode`/`timecode`; a repeat or
/// backward jump always qualifies, a forward jump reports skipped frames).
struct DiscontinuityEvent {
    kind: String,
    force: bool,
    frames_skipped: u64,
    at_epoch: f64,
    previous_timecode: Option<String>,
    timecode: Option<String>,
}

fn parse_discontinuity_event(body: &str, default_at_epoch: f64) -> Result<DiscontinuityEvent, String> {
    let v: Value = if body.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(body).map_err(|e| format!("invalid JSON: {e}"))?
    };
    let o = v.as_object().ok_or_else(|| "discontinuity body must be a JSON object".to_string())?;
    let has_tc_keys = ["previous_timecode", "prev_timecode", "from_timecode", "timecode", "current_timecode", "to_timecode"]
        .iter()
        .any(|k| matches!(o.get(*k), Some(v) if !v.is_null()));
    let has_frame_metric = ["frames_skipped", "lost_frames"]
        .iter()
        .any(|k| matches!(o.get(*k), Some(v) if !v.is_null()));
    let kind = match o.get("kind").or_else(|| o.get("source_status")).or_else(|| o.get("timecode_status")) {
        None | Some(Value::Null) => {
            if has_tc_keys { "timecode".to_string() }
            else if has_frame_metric { "metric".to_string() }
            else { "explicit".to_string() }
        }
        Some(Value::String(s)) => s.trim().to_ascii_lowercase(),
        Some(_) => return Err("kind/source_status must be a string".into()),
    };
    if kind.is_empty() || kind.chars().count() > 64 {
        return Err("kind must be 1..=64 characters".into());
    }
    let at_epoch = match o.get("at_epoch") {
        None | Some(Value::Null) => default_at_epoch,
        Some(v) => match v.as_f64() {
            Some(n) if n.is_finite() && n >= 0.0 => n,
            _ => return Err("at_epoch must be a non-negative number".into()),
        },
    };
    let mut negative_frames = false;
    let frames_skipped = match o.get("frames_skipped").or_else(|| o.get("lost_frames")) {
        None | Some(Value::Null) => None,
        Some(v) => {
            if let Some(n) = v.as_u64() {
                Some(n)
            } else if let Some(n) = v.as_i64() {
                if n < 0 {
                    // Decremented frames are always a timecode discrepancy (threshold ignored).
                    negative_frames = true;
                    Some(0)
                } else {
                    Some(n as u64)
                }
            } else {
                return Err("frames_skipped must be a non-negative integer".into());
            }
        }
    };
    let prev_raw = o.get("previous_timecode").or_else(|| o.get("prev_timecode")).or_else(|| o.get("from_timecode"));
    let curr_raw = o.get("timecode").or_else(|| o.get("current_timecode")).or_else(|| o.get("to_timecode"));
    let mut previous_timecode = None;
    let mut timecode = None;
    let mut tc_frames_skipped: Option<u64> = None;
    let mut tc_always = false;
    if prev_raw.is_some() || curr_raw.is_some() {
        let (Some(Value::String(p)), Some(Value::String(c))) = (prev_raw, curr_raw) else {
            return Err("previous_timecode and timecode must both be strings".into());
        };
        let p_norm = crate::workflow::parse_timecode_loose(p)?;
        let c_norm = crate::workflow::parse_timecode_loose(c)?;
        let pf = crate::workflow::parse_timecode(&p_norm)?;
        let cf = crate::workflow::parse_timecode(&c_norm)?;
        if cf <= pf {
            // A repeated or backward timecode is a discontinuity regardless of threshold.
            tc_always = true;
            tc_frames_skipped = Some(0);
        } else {
            tc_frames_skipped = Some(cf - pf - 1);
        }
        previous_timecode = Some(p_norm);
        timecode = Some(c_norm);
    }
    let metric_supplied = frames_skipped.is_some() || tc_frames_skipped.is_some();
    let frames_skipped = frames_skipped.or(tc_frames_skipped).unwrap_or(0);
    let always_kind = matches!(
        kind.as_str(),
        "explicit" | "discontinuity" | "backward" | "repeat" | "repeated" | "decrement"
            | "timecode_backward" | "timecode_repeat" | "timecode_discontinuity"
    );
    let ok_status = matches!(kind.as_str(), "ok" | "normal" | "valid" | "locked" | "healthy" | "good" | "none");
    let force = match o.get("force") {
        None | Some(Value::Null) => tc_always || negative_frames || always_kind || (!metric_supplied && !ok_status),
        Some(Value::Bool(b)) => *b || tc_always || negative_frames,
        Some(_) => return Err("force must be a boolean".into()),
    };
    Ok(DiscontinuityEvent {
        kind,
        force,
        frames_skipped,
        at_epoch,
        previous_timecode,
        timecode,
    })
}

fn ensure_capture_session(
    engine: &mut CaptureEngine,
    cid: u32,
    base: &Path,
    whole_tape: bool,
) {
    let job_id = active_recording_job_id(engine, cid);
    let base_str = base.to_string_lossy().to_string();
    let _ = engine.console.ensure_discontinuity_session(cid, job_id, &base_str, whole_tape);
}

/// Rotate the current capture output into `<stem>_partNNN<ext>` and continue into the next
/// part. Stops any bound ingest worker first (so the current file can be renamed on
/// Windows), preserves existing bytes in the closed part, creates the next part, and
/// restarts the worker onto the new file. Returns `(json_fields, worker_snapshot)`.
fn split_capture_output(
    engine: &mut CaptureEngine,
    cid: u32,
    at_epoch: f64,
) -> Result<Value, String> {
    let session = engine
        .console
        .discontinuity_session(cid)
        .cloned()
        .ok_or_else(|| "capture session is missing".to_string())?;
    let base = PathBuf::from(&session.base_output);
    if base.as_os_str().is_empty() {
        return Err("capture output base path is empty".into());
    }
    let worker_cfg = engine.channel(cid).cloned();
    let stopped_ingest = stop_channel_worker(engine.instance_id, cid);
    let mk_parent = |p: &Path| -> Result<(), String> {
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("create capture output directory {}: {e}", parent.display()))?;
            }
        }
        Ok(())
    };
    let new_part;
    if session.parts.is_empty() && session.current_part <= 1 {
        let part1 = console::split_part_path(&base, 1);
        mk_parent(&part1)?;
        if base.exists() {
            if base.is_dir() {
                return Err(format!("capture output path is a directory: {}", base.display()));
            }
            if part1.exists() {
                std::fs::remove_file(&part1)
                    .map_err(|e| format!("replace old capture part {}: {e}", part1.display()))?;
            }
            std::fs::rename(&base, &part1)
                .map_err(|e| format!("close capture output {} as {}: {e}", base.display(), part1.display()))?;
        } else {
            // No current output file yet (simulation without an active writer): start a
            // fresh empty closed part; stale parts from an earlier run are replaced.
            std::fs::File::create(&part1)
                .map_err(|e| format!("create capture part {}: {e}", part1.display()))?;
        }
        new_part = 2;
        if let Some(s) = engine.console.discontinuity_sessions.get_mut(&cid) {
            s.parts.push(console::SplitPart {
                index: 1,
                path: part1.to_string_lossy().to_string(),
                created_at_epoch: at_epoch.max(0.0).floor() as u64,
            });
        }
    } else {
        new_part = session.current_part.saturating_add(1);
    }
    let next_path = console::split_part_path(&base, new_part);
    mk_parent(&next_path)?;
    std::fs::File::create(&next_path)
        .map_err(|e| format!("create capture part {}: {e}", next_path.display()))?;
    {
        let s = engine.console.discontinuity_sessions.get_mut(&cid).ok_or_else(|| "capture session is missing".to_string())?;
        s.current_part = new_part;
        s.current_path = next_path.to_string_lossy().to_string();
        s.splits = s.splits.saturating_add(1);
        s.last_discontinuity_epoch = Some(at_epoch);
        s.status = "recording".to_string();
        s.parts.push(console::SplitPart {
            index: new_part,
            path: next_path.to_string_lossy().to_string(),
            created_at_epoch: at_epoch.max(0.0).floor() as u64,
        });
    }
    let mut worker = Value::Null;
    let mut worker_error: Option<String> = None;
    if let Some(ch) = worker_cfg {
        if ch.state == ChannelState::Recording {
            if let Some(input) = ch.capture_input.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                match start_channel_worker(engine.instance_id, cid, input, &next_path, ch.capture_seconds, false) {
                    Ok(snapshot) => worker = snapshot,
                    Err(e) => worker_error = Some(e),
                }
            }
        }
    }
    let session_json = engine.console.discontinuity_session(cid).map(|s| s.to_json()).unwrap_or(Value::Null);
    let mut out = json!({
        "action": "split",
        "reason": "create_new_file_on_discontinuity",
        "output_path": next_path.to_string_lossy().to_string(),
        "part": new_part,
        "stopped_ingest": stopped_ingest,
        "worker": worker,
        "session": session_json,
        "counters": engine.console.discontinuity_session(cid).map(|s| s.counters_json()).unwrap_or(Value::Null),
    });
    if let Some(e) = worker_error {
        out["worker_error"] = json!(e);
    }
    Ok(out)
}

/// Handle `GET /api/channels/{id}/discontinuity` (session state) or
/// `POST /api/channels/{id}/discontinuity` (explicit/source/timecode discontinuity event).
fn channel_discontinuity(engine: &mut CaptureEngine, method: &str, cid: u32, body: &str) -> (u16, Value) {
    let Some(ch_before) = engine.channel(cid).cloned() else {
        return (404, json!({"error": "channel not found"}));
    };
    if method == "GET" {
        if let Some(s) = engine.console.discontinuity_session(cid) {
            return (200, json!({"ok": true, "channel_id": cid, "session": s.to_json(), "counters": s.counters_json()}));
        }
        let base = channel_capture_out(engine, cid);
        let s = engine.console.reset_discontinuity_session(cid, active_recording_job_id(engine, cid), &base.to_string_lossy(), false);
        return (200, json!({"ok": true, "channel_id": cid, "session": s.to_json(), "counters": s.counters_json()}));
    }
    let now = crate::workflow::unix_now_secs();
    let event = match parse_discontinuity_event(body, now) {
        Ok(e) => e,
        Err(e) => return (400, json!({"error": e})),
    };
    if ch_before.state != ChannelState::Recording {
        return (409, json!({
            "error": format!("channel is not recording (state: {})", ch_before.state.as_str()),
            "state": ch_before.state.as_str(),
        }));
    }
    let workflow = engine.workflows.iter().find(|w| w.name == ch_before.name).cloned();
    // Session base path: existing session, else workflow output location/filename, else channel path.
    let existing_base = engine.console.discontinuity_session(cid).map(|s| PathBuf::from(&s.base_output));
    let base = match (existing_base, &workflow) {
        (Some(p), _) => p,
        (None, Some(wf)) => capture_base_output_path(engine, cid, wf, None, &ch_before.name),
        (None, None) => channel_capture_out(engine, cid),
    };
    let whole_tape = engine.console.discontinuity_session(cid).map(|s| s.whole_tape).unwrap_or(false);
    ensure_capture_session(engine, cid, &base, whole_tape);
    {
        let s = engine.console.discontinuity_sessions.get_mut(&cid).unwrap();
        s.events = s.events.saturating_add(1);
    }
    let event_json = json!({
        "kind": event.kind,
        "force": event.force,
        "frames_skipped": event.frames_skipped,
        "at_epoch": event.at_epoch,
        "previous_timecode": event.previous_timecode,
        "timecode": event.timecode,
    });
    let Some(wf) = workflow else {
        let s = engine.console.discontinuity_sessions.get_mut(&cid).unwrap();
        s.ignored = s.ignored.saturating_add(1);
        let session_json = s.to_json();
        let counters = s.counters_json();
        return (200, json!({
            "ok": true, "channel_id": cid, "action": "ignore",
            "reason": "no workflow is bound to this channel",
            "event": event_json, "session": session_json, "counters": counters,
            "state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
        }));
    };
    let ta = &wf.tape_action;
    let ignore_reason: Option<&str> = if ta.ignore_discontinuity {
        Some("ignore_discontinuity")
    } else if ta.ignore_lost_frames && (event.kind.contains("lost") || event.kind.contains("frame")) {
        Some("ignore_lost_frames")
    } else if !event.force && event.frames_skipped < u64::from(ta.discontinuity_threshold) {
        Some("below_discontinuity_threshold")
    } else {
        None
    };
    if let Some(reason) = ignore_reason {
        let s = engine.console.discontinuity_sessions.get_mut(&cid).unwrap();
        s.ignored = s.ignored.saturating_add(1);
        let session_json = s.to_json();
        let counters = s.counters_json();
        return (200, json!({
            "ok": true, "channel_id": cid, "action": "ignore", "reason": reason,
            "event": event_json, "session": session_json, "counters": counters,
            "state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
            "workflow_id": wf.id,
        }));
    }
    // Cooldown applies after a qualifying discontinuity has been detected.
    let in_cooldown = ta.discontinuity_cooldown_enabled
        && ta.discontinuity_cooldown_secs > 0
        && engine
            .console
            .discontinuity_session(cid)
            .and_then(|s| s.last_discontinuity_epoch)
            .map(|last| event.at_epoch >= last && event.at_epoch - last < f64::from(ta.discontinuity_cooldown_secs))
            .unwrap_or(false);
    if in_cooldown {
        let s = engine.console.discontinuity_sessions.get_mut(&cid).unwrap();
        s.cooldown_ignored = s.cooldown_ignored.saturating_add(1);
        let session_json = s.to_json();
        let counters = s.counters_json();
        return (200, json!({
            "ok": true, "channel_id": cid, "action": "cooldown_ignore", "reason": "discontinuity_cooldown",
            "event": event_json, "session": session_json, "counters": counters,
            "state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
            "workflow_id": wf.id,
        }));
    }
    let abort_effective = ta.abort_on_discontinuity && !whole_tape;
    if abort_effective {
        let active_job = active_recording_job_id(engine, cid);
        let stopped_ingest = stop_channel_worker(engine.instance_id, cid);
        let fail_res = engine.fail_channel(cid);
        {
            let s = engine.console.discontinuity_sessions.get_mut(&cid).unwrap();
            s.aborted = s.aborted.saturating_add(1);
            s.last_discontinuity_epoch = Some(event.at_epoch);
            s.status = "aborted".to_string();
        }
        // Keep multi-tape runs in sync with the aborted channel.
        for run in engine.console.tape_runs.iter_mut() {
            if run.channel_id == cid && matches!(run.status.as_str(), "recording" | "waiting_for_tape") {
                run.status = "aborted".to_string();
                if let Some(stage) = run.stages.get_mut(run.current) {
                    stage.status = "aborted".to_string();
                }
            }
        }
        let s = engine.console.discontinuity_session(cid).unwrap();
        return match fail_res {
            Ok(()) => (200, json!({
                "ok": true, "channel_id": cid, "action": "abort",
                "reason": "abort_on_discontinuity_takes_precedence",
                "event": event_json, "session": s.to_json(), "counters": s.counters_json(),
                "state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
                "workflow_id": wf.id, "job_id": active_job,
                "stopped_ingest": stopped_ingest,
                "whole_tape_abort_ignored": false,
            })),
            Err(e) => (409, json!({"error": e, "event": event_json})),
        };
    }
    if ta.create_new_file_on_discontinuity {
        return match split_capture_output(engine, cid, event.at_epoch) {
            Ok(mut out) => {
                out["ok"] = json!(true);
                out["channel_id"] = json!(cid);
                out["workflow_id"] = json!(wf.id);
                out["event"] = event_json;
                out["whole_tape_abort_ignored"] = json!(whole_tape && ta.abort_on_discontinuity);
                out["state"] = json!(engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""));
                (200, out)
            }
            Err(e) => {
                let s = engine.console.discontinuity_session(cid).unwrap();
                (500, json!({"error": e, "channel_id": cid, "event": event_json, "session": s.to_json()}))
            }
        };
    }
    let s = engine.console.discontinuity_sessions.get_mut(&cid).unwrap();
    s.ignored = s.ignored.saturating_add(1);
    let reason = if ta.abort_on_discontinuity && whole_tape {
        "whole_tape_abort_ignored"
    } else {
        "create_new_file_on_discontinuity_disabled"
    };
    (200, json!({
        "ok": true, "channel_id": cid, "action": "ignore", "reason": reason,
        "event": event_json, "session": s.to_json(), "counters": s.counters_json(),
        "state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
        "workflow_id": wf.id,
        "whole_tape_abort_ignored": whole_tape && ta.abort_on_discontinuity,
    }))
}

/// Persist the Time Code Burn-in settings plan into clip metadata for runs without media.
fn insert_burn_in_metadata(meta: &mut serde_json::Map<String, Value>, b: &crate::spec::BurnInSettings) {
    meta.insert("burn_in_enable".into(), json!(b.enable.to_string()));
    meta.insert("burn_in_x_position".into(), json!(b.x_position.to_string()));
    meta.insert("burn_in_y_position".into(), json!(b.y_position.to_string()));
    meta.insert("burn_in_font_size".into(), json!(b.font_size.to_string()));
    meta.insert("burn_in_text_color".into(), json!(b.text_color));
    meta.insert("burn_in_background_color".into(), json!(b.background_color));
    meta.insert("burn_in_transparency".into(), json!((b.transparency_pct as f64 / 100.0).to_string()));
}

/// Build the burn-in metadata plan for a tape capture and, when the request supplies a
/// local `media_input` (or `burn_in_input`) and burn-in is enabled, render the timecode over
/// that media to the capture output (or `burn_in_output`). Unavailable fonts/filters skip
/// rendering with a clear error while leaving the plan intact.
fn tape_burn_in_result(
    wf: &crate::spec::Workflow,
    o: &serde_json::Map<String, Value>,
    default_output: &Path,
    default_text: &str,
) -> (Value, Option<Value>) {
    let field = |key: &str| -> Option<String> {
        o.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
    };
    let media_input = field("media_input").or_else(|| field("burn_in_input"));
    if !wf.burn_in.enable {
        return (crate::burn_in::plan_json(&wf.burn_in, false, "disabled"), None);
    }
    let Some(input) = media_input else {
        return (crate::burn_in::plan_json(&wf.burn_in, false, "no media input supplied"), None);
    };
    let input_path = PathBuf::from(&input);
    let mut output_path = match field("burn_in_output").or_else(|| field("burn_in_output_path")) {
        Some(p) => PathBuf::from(p),
        None => default_output.to_path_buf(),
    };
    if output_path == input_path {
        let stem = input_path.file_stem().and_then(|s| s.to_str()).unwrap_or("capture");
        let ext = input_path.extension().and_then(|s| s.to_str()).unwrap_or("mp4");
        output_path = input_path.with_file_name(format!("{stem}_burnin.{ext}"));
    }
    let text = field("burn_in_text").or_else(|| field("text")).unwrap_or_else(|| default_text.to_string());
    let duration_secs = match o.get("burn_in_duration_secs") {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_f64() {
            Some(d) if d.is_finite() && (0.1..=86_400.0).contains(&d) => Some(d),
            _ => {
                let err = "burn_in_duration_secs must be between 0.1 and 86400";
                return (
                    crate::burn_in::plan_json(&wf.burn_in, false, err),
                    Some(json!({"ok": false, "applied": false, "skipped": true, "error": err})),
                );
            }
        },
    };
    match crate::burn_in::render_timecode_burn_in(&input_path, &output_path, &wf.burn_in, &text, duration_secs) {
        Ok(report) => (crate::burn_in::plan_json(&wf.burn_in, true, "rendered"), Some(report)),
        Err(e) => {
            let skipped = e.starts_with("burn-in unavailable") || e.starts_with("burn-in is disabled");
            let plan = crate::burn_in::plan_json(&wf.burn_in, false, &e);
            (plan, Some(json!({
                "ok": false, "applied": false, "skipped": skipped, "error": e,
                "input": input_path.display().to_string(),
                "output": output_path.display().to_string(),
            })))
        }
    }
}

fn tape_capture(engine: &mut CaptureEngine, whole: bool, body: &str) -> (u16, Value) {
    let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
    let Some(o) = v.as_object() else {
        return (400, json!({"error": "capture body must be a JSON object"}));
    };
    let tape_id = match o.get("tape_id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()) {
        Some(id) => id,
        None => return (400, json!({"error": "tape_id is required"})),
    };
    let Some(tape) = engine.console.tape(tape_id).cloned() else {
        return (404, json!({"error": "tape not found"}));
    };
    if tape.trashed {
        return (409, json!({"error": "tape is in the trash; restore it before capturing"}));
    }
    let wid = match tape_workflow_id(engine, o) {
        Ok(w) => w,
        Err(e) => return (400, json!({"error": e})),
    };
    let wf = match engine.workflow(wid).cloned() {
        Some(w) => w,
        None => return (404, json!({"error": "workflow not found"})),
    };
    if whole {
        let clip_name = match o.get("clip_name") {
            None | Some(Value::Null) => "Whole Tape Capture".to_string(),
            Some(Value::String(s)) => match console::validate_clip_name(s) {
                Ok(n) => n,
                Err(e) => return (400, json!({"error": e})),
            },
            Some(_) => return (400, json!({"error": "clip_name must be a string"})),
        };
        // Whole tape capture ignores Abort on Discontinuity.
        let mut rec = serde_json::Map::new();
        rec.insert("base_name".into(), json!(clip_name));
        if let Some(loc) = o.get("output_location").or_else(|| o.get("primary_output")) {
            rec.insert("primary_output".into(), loc.clone());
        }
        if let Some(loc) = o.get("secondary_output") {
            rec.insert("secondary_output".into(), loc.clone());
        }
        let opts = match RecordOptions::from_json(&Value::Object(rec)) {
            Ok(opts) => opts,
            Err(e) => return (400, json!({"error": e})),
        };
        let (cid, jid) = match engine.run_workflow_with_options(wid, &opts) {
            Ok(r) => r,
            Err(e) => return (409, json!({"error": e})),
        };
        let worker = ensure_channel_ingest(engine, cid);
        let primary_config_whole = workflow_output_config_name(engine, &wf, 0);
        let secondary_config_whole = workflow_output_config_name(engine, &wf, 1);
        let policy = tape_policy_json(&wf, true);
        let vars = resolve_tape_variables(&wf, None, jid, &primary_config_whole, &secondary_config_whole, false, wf.tape_action.stitch_clips);
        let output_filename = render_tape_output_filename(&wf, &clip_name, &vars);
        let base_output = capture_base_output_path(engine, cid, &wf, output_filename.as_deref(), &clip_name);
        engine.console.reset_discontinuity_session(cid, Some(jid), &base_output.to_string_lossy(), true);
        let stitch = stitch_plan_json(engine, &wf, 1);
        let roll = json!({"pre_roll_secs": wf.tape_action.pre_roll_secs, "post_roll_secs": wf.tape_action.post_roll_secs});
        let plan_whole = json!({
            "whole_tape": true,
            "mark_in": "00:00:00:00", "mark_out": "23:59:59:00",
            "effective_mark_in": "00:00:00:00", "effective_mark_out": "23:59:59:00",
            "pre_roll_secs": wf.tape_action.pre_roll_secs,
            "post_roll_secs": wf.tape_action.post_roll_secs,
            "rs422_timecode_delay_frames": wf.tape_action.rs422_timecode_delay,
        });
        let mut base_meta = serde_json::Map::new();
        base_meta.insert("mode".into(), json!("whole_tape"));
        base_meta.insert("tape_name".into(), json!(tape.name));
        base_meta.insert("capture".into(), json!("whole_tape"));
        base_meta.insert("workflow_id".into(), json!(wid.to_string()));
        base_meta.insert("job_id".into(), json!(jid.to_string()));
        base_meta.insert("base_name".into(), json!(clip_name));
        base_meta.insert("primary_output".into(), json!(opts.primary_output.clone().unwrap_or_default()));
        base_meta.insert("primary_configuration".into(), json!(primary_config_whole));
        base_meta.insert("secondary_configuration".into(), json!(secondary_config_whole));
        insert_burn_in_metadata(&mut base_meta, &wf.burn_in);
        let meta = Value::Object(enrich_clip_metadata(&base_meta, &policy, Some(&plan_whole), &vars, output_filename.as_deref()));
        let log = json!({"capture": "Whole Tape Capture", "base_name": clip_name});
        let clip_body = json!({
            "tape_id": tape_id,
            "name": clip_name,
            "mark_in": "00:00:00:00",
            "mark_out": "23:59:59:00",
            "metadata": meta,
            "log": log,
        });
        let clip = match engine.console.add_clip_json(&clip_body) {
            Ok(c) => c,
            Err(e) => return (400, json!({"error": e})),
        };
        // Mark the created clip captured and remember its output location.
        let mut patch = serde_json::Map::new();
        if let Some(loc) = &opts.primary_output {
            patch.insert("output_location".into(), json!(loc));
        }
        if let Err(e) = engine.console.update_clip_json(clip.id, &Value::Object(patch)) {
            return (400, json!({"error": e}));
        }
        let captured_clip = engine.console.clip(clip.id).cloned();
        if let Some(c) = captured_clip {
            if let Some(slot) = engine.console.clips.iter_mut().find(|x| x.id == c.id) {
                slot.captured = true;
                slot.log.insert("captured".into(), "true".into());
            }
        }
        let clip_json = engine.console.clip(clip.id).map(|c| c.to_json(Some(&tape.name))).unwrap_or(Value::Null);
        let job = engine.job(jid).cloned();
        let mut out = json!({
            "ok": true,
            "action": "capture_whole_tape",
            "tape_id": tape_id,
            "clip": clip_json,
            "workflow_id": wid,
            "channel_id": cid,
            "job_id": jid,
            "state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
            "base_name": opts.base_name,
        });
        if let Some(j) = job {
            out["job_state"] = json!(j.state.as_str());
            out["timed"] = json!(j.timed);
            out["duration_secs"] = json!(j.duration_secs);
        }
        if let Some(w) = worker {
            out["ingest"] = w;
        }
        out["tape_action"] = policy;
        out["variables"] = json!(vars);
        out["output_filename"] = output_filename.map(Value::String).unwrap_or(Value::Null);
        out["stitch"] = stitch;
        out["roll"] = roll;
        out["rs422_timecode_delay_frames"] = json!(wf.tape_action.rs422_timecode_delay);
        out["rewind_tape"] = json!(wf.tape_action.rewind_tape);
        out["capture_plan"] = json!([plan_whole]);
        out["discontinuity_session"] = engine.console.discontinuity_session(cid).map(|s| s.to_json()).unwrap_or(Value::Null);
        out["discontinuity_policy"] = json!({
            "whole_tape": true,
            "create_new_file_on_discontinuity": wf.tape_action.create_new_file_on_discontinuity,
            "abort_on_discontinuity": wf.tape_action.abort_on_discontinuity,
            "abort_ignored_for_whole_tape": true,
            "discontinuity_threshold": wf.tape_action.discontinuity_threshold,
        });
        let (burn_plan, burn_render) = tape_burn_in_result(&wf, o, &base_output, "00:00:00:00");
        out["burn_in_plan"] = burn_plan;
        if let Some(r) = burn_render {
            out["burn_in_render"] = r;
        }
        return (200, out);
    }

    // Capture Clips: selected clips on the tape in stitch order, defaulting to every clip.
    // When `multi_tape` is true (or selected clips span multiple tapes) a TapeCaptureRun is
    // created; the trailing tapes wait for the operator Resume action.
    let multi_tape = match o.get("multi_tape") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return (400, json!({"error": "multi_tape must be a boolean"})),
    };
    let all_on_tape: Vec<u32> = engine
        .console
        .clips_json(Some(tape_id))
        .iter()
        .filter(|c| c["trashed"] == false)
        .filter_map(|c| c["id"].as_u64().map(|n| n as u32))
        .collect();
    let selected: Vec<u32> = match o.get("clip_ids") {
        None | Some(Value::Null) => {
            if multi_tape {
                let mut ids = Vec::new();
                for t in &engine.console.tapes {
                    if t.trashed {
                        continue;
                    }
                    for c in engine.console.clips_json(Some(t.id)) {
                        if c["trashed"] == false {
                            if let Some(id) = c["id"].as_u64().and_then(|n| u32::try_from(n).ok()) {
                                ids.push(id);
                            }
                        }
                    }
                }
                ids
            } else {
                all_on_tape
            }
        }
        Some(Value::Array(arr)) => {
            let mut ids = Vec::new();
            for item in arr {
                let Some(id) = item.as_u64().and_then(|n| u32::try_from(n).ok()) else {
                    return (400, json!({"error": "clip_ids must be an array of clip ids"}));
                };
                if ids.contains(&id) {
                    return (400, json!({"error": format!("duplicate clip id {id}")}));
                }
                let Some(clip) = engine.console.clip(id) else {
                    return (404, json!({"error": format!("clip {id} not found")}));
                };
                if clip.tape_id.is_none() {
                    return (400, json!({"error": format!("clip {id} is not assigned to a tape")}));
                }
                if clip.trashed {
                    return (400, json!({"error": format!("clip {id} is in the trash")}));
                }
                ids.push(id);
            }
            ids
        }
        Some(_) => return (400, json!({"error": "clip_ids must be an array of clip ids"})),
    };
    if selected.is_empty() {
        return (400, json!({"error": "no clips to capture on this tape"}));
    }
    // Group selected clips by tape in order of first appearance (preserves clip order per tape).
    let mut stage_order: Vec<(u32, String, Vec<u32>)> = Vec::new();
    for id in &selected {
        let clip = engine.console.clip(*id).unwrap();
        let tid = clip.tape_id.unwrap();
        if let Some(stage) = stage_order.iter_mut().find(|(t, _, _)| *t == tid) {
            stage.2.push(*id);
        } else {
            let name = engine.console.tape(tid).map(|t| t.name.clone()).unwrap_or_default();
            stage_order.push((tid, name, vec![*id]));
        }
    }
    let is_multi = stage_order.len() > 1;
    if multi_tape && stage_order.len() < 2 {
        return (400, json!({"error": "multi-tape capture requires clips from at least two tapes"}));
    }
    if !is_multi && stage_order[0].0 != tape_id {
        return (400, json!({"error": format!("clip {} is not on tape {tape_id}", selected[0])}));
    }
    let base_name = match o.get("base_name") {
        None | Some(Value::Null) => tape.name.clone(),
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        Some(Value::String(_)) => tape.name.clone(),
        Some(_) => return (400, json!({"error": "base_name must be a string"})),
    };
    let disable_secondary = match o.get("disable_secondary") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return (400, json!({"error": "disable_secondary must be a boolean"})),
    };
    let mut rec = serde_json::Map::new();
    rec.insert("base_name".into(), json!(base_name));
    if let Some(loc) = o.get("output_location").or_else(|| o.get("primary_output")) {
        rec.insert("primary_output".into(), loc.clone());
    }
    if !disable_secondary {
        if let Some(loc) = o.get("secondary_output") {
            rec.insert("secondary_output".into(), loc.clone());
        }
    }
    let opts = match RecordOptions::from_json(&Value::Object(rec)) {
        Ok(opts) => opts,
        Err(e) => return (400, json!({"error": e})),
    };
    let primary_config = o.get("primary_configuration").or_else(|| o.get("primary_config")).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let secondary_config = o.get("secondary_configuration").or_else(|| o.get("secondary_config")).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let primary_cfg_eff = if primary_config.is_empty() { workflow_output_config_name(engine, &wf, 0) } else { primary_config.clone() };
    let secondary_cfg_eff = if secondary_config.is_empty() { workflow_output_config_name(engine, &wf, 1) } else { secondary_config.clone() };
    let policy = tape_policy_json(&wf, false);
    let stitch = stitch_plan_json(engine, &wf, selected.len());
    let roll = json!({"pre_roll_secs": wf.tape_action.pre_roll_secs, "post_roll_secs": wf.tape_action.post_roll_secs});
    let (cid, jid) = match engine.run_workflow_with_options(wid, &opts) {
        Ok(r) => r,
        Err(e) => return (409, json!({"error": e})),
    };
    let worker = ensure_channel_ingest(engine, cid);
    if is_multi {
        let run = engine.console.add_tape_run(wid, cid, jid, &opts.base_name, opts.primary_output.clone(), stage_order.clone());
        let run_after = engine.console.tape_run(run.id).unwrap().clone();
        mark_tape_stage_clips(engine, &run_after, 0, &primary_config, &secondary_config, disable_secondary);
        let run_now = engine.console.tape_run(run.id).cloned().unwrap_or(run_after);
        let clips: Vec<Value> = selected
            .iter()
            .filter_map(|id| engine.console.clip(*id).map(|c| c.to_json(engine.console.tape_name(c.tape_id))))
            .collect();
        let job = engine.job(jid).cloned();
        let run_json = run_now.to_json();
        let next_tape = run_json.get("next_tape").cloned().unwrap_or(Value::Null);
        let first_clip = run_now.stages.first().and_then(|s| s.clip_ids.first()).and_then(|id| engine.console.clip(*id).cloned());
        let vars = resolve_tape_variables(&wf, first_clip.as_ref(), jid, &primary_cfg_eff, &secondary_cfg_eff, disable_secondary, wf.tape_action.stitch_clips);
        let output_filename = render_tape_output_filename(&wf, &opts.base_name, &vars);
        let base_output = capture_base_output_path(engine, cid, &wf, output_filename.as_deref(), &opts.base_name);
        engine.console.reset_discontinuity_session(cid, Some(jid), &base_output.to_string_lossy(), false);
        let plan0 = first_clip.as_ref().map(|c| clip_execution_plan(c, &wf.tape_action));
        let mut out = json!({
            "ok": true,
            "action": "capture_clips",
            "multi_tape": true,
            "run_id": run_now.id,
            "run": run_json,
            "stages": run_now.stages.iter().map(|s| json!({
                "tape_id": s.tape_id, "tape_name": s.tape_name, "clip_ids": s.clip_ids, "status": s.status,
            })).collect::<Vec<_>>(),
            "stage_index": run_now.current,
            "stage_clip_ids": run_now.stages.first().map(|s| s.clip_ids.clone()).unwrap_or_default(),
            "tape_id": tape_id,
            "clip_ids": selected,
            "clips": clips,
            "count": selected.len(),
            "workflow_id": wid,
            "channel_id": cid,
            "job_id": jid,
            "state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
            "base_name": opts.base_name,
            "output_location": opts.primary_output,
            "primary_configuration": primary_config,
            "secondary_configuration": secondary_config,
            "disable_secondary": disable_secondary,
            "timecode_override": engine.console.timecode_override_text(),
            "next_tape": next_tape,
        });
        if let Some(j) = job {
            out["job_state"] = json!(j.state.as_str());
            out["timed"] = json!(j.timed);
            out["duration_secs"] = json!(j.duration_secs);
        }
        if let Some(w) = worker {
            out["ingest"] = w;
        }
        out["tape_action"] = policy;
        out["variables"] = json!(vars);
        out["output_filename"] = output_filename.map(Value::String).unwrap_or(Value::Null);
        out["stitch"] = stitch;
        out["roll"] = roll;
        out["rs422_timecode_delay_frames"] = json!(wf.tape_action.rs422_timecode_delay);
        out["rewind_tape"] = json!(wf.tape_action.rewind_tape);
        out["capture_plan"] = match plan0 { Some(p) => json!([p]), None => json!([]) };
        out["discontinuity_session"] = engine.console.discontinuity_session(cid).map(|s| s.to_json()).unwrap_or(Value::Null);
        out["discontinuity_policy"] = json!({
            "whole_tape": false,
            "create_new_file_on_discontinuity": wf.tape_action.create_new_file_on_discontinuity,
            "abort_on_discontinuity": wf.tape_action.abort_on_discontinuity,
            "discontinuity_threshold": wf.tape_action.discontinuity_threshold,
        });
        let (burn_plan, burn_render) = tape_burn_in_result(&wf, o, &base_output, "00:00:00:00");
        out["burn_in_plan"] = burn_plan;
        if let Some(r) = burn_render {
            out["burn_in_render"] = r;
        }
        return (200, out);
    }
    // Apply stitch order for the captured clips, mark them captured and record capture metadata/log.
    let mut trial = engine.console.clone();
    if let Err(e) = trial.set_clip_order(&selected, Some(tape_id)) {
        return (400, json!({"error": e}));
    }
    let mut capture_plan: Vec<Value> = Vec::new();
    for id in &selected {
        let clip_now = trial.clip(*id).cloned();
        let vars = resolve_tape_variables(&wf, clip_now.as_ref(), jid, &primary_cfg_eff, &secondary_cfg_eff, disable_secondary, wf.tape_action.stitch_clips);
        let filename = render_tape_output_filename(&wf, &opts.base_name, &vars);
        let plan = clip_now.as_ref().map(|c| clip_execution_plan(c, &wf.tape_action));
        if let Some(p) = &plan {
            capture_plan.push(p.clone());
        }
        let mut base_meta = serde_json::Map::new();
        base_meta.insert("mode".into(), json!("capture_clips"));
        base_meta.insert("capture".into(), json!("Capture Clips"));
        base_meta.insert("tape_name".into(), json!(tape.name));
        base_meta.insert("workflow_id".into(), json!(wid.to_string()));
        base_meta.insert("job_id".into(), json!(jid.to_string()));
        base_meta.insert("base_name".into(), json!(opts.base_name));
        base_meta.insert("primary_configuration".into(), json!(primary_cfg_eff));
        base_meta.insert("secondary_configuration".into(), json!(secondary_cfg_eff));
        base_meta.insert("disable_secondary".into(), json!(disable_secondary.to_string()));
        insert_burn_in_metadata(&mut base_meta, &wf.burn_in);
        let meta = Value::Object(enrich_clip_metadata(&base_meta, &policy, plan.as_ref(), &vars, filename.as_deref()));
        let mut patch = serde_json::Map::new();
        if let Some(loc) = &opts.primary_output {
            patch.insert("output_location".into(), json!(loc));
        }
        patch.insert("metadata".into(), meta);
        let log = json!({"capture": "Capture Clips", "base_name": opts.base_name});
        patch.insert("log".into(), log);
        if let Err(e) = trial.update_clip_json(*id, &Value::Object(patch)) {
            return (400, json!({"error": e}));
        }
        if let Some(slot) = trial.clips.iter_mut().find(|c| c.id == *id) {
            slot.captured = true;
            slot.log.insert("captured".into(), "true".into());
            if let Some(f) = &filename {
                slot.log.insert("output_filename".into(), f.clone());
            }
        }
    }
    engine.console = trial;
    let clips: Vec<Value> = selected
        .iter()
        .filter_map(|id| engine.console.clip(*id).map(|c| c.to_json(Some(&tape.name))))
        .collect();
    let job = engine.job(jid).cloned();
    let first_clip = selected.first().and_then(|id| engine.console.clip(*id).cloned());
    let vars = resolve_tape_variables(&wf, first_clip.as_ref(), jid, &primary_cfg_eff, &secondary_cfg_eff, disable_secondary, wf.tape_action.stitch_clips);
    let output_filename = render_tape_output_filename(&wf, &opts.base_name, &vars);
    let base_output = capture_base_output_path(engine, cid, &wf, output_filename.as_deref(), &opts.base_name);
    engine.console.reset_discontinuity_session(cid, Some(jid), &base_output.to_string_lossy(), false);
    let default_tc = first_clip
        .as_ref()
        .and_then(|c| c.mark_in.as_deref())
        .unwrap_or("00:00:00:00")
        .to_string();
    let mut out = json!({
        "ok": true,
        "action": "capture_clips",
        "multi_tape": false,
        "tape_id": tape_id,
        "clip_ids": selected,
        "clips": clips,
        "count": selected.len(),
        "workflow_id": wid,
        "channel_id": cid,
        "job_id": jid,
        "state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
        "base_name": opts.base_name,
        "output_location": opts.primary_output,
        "primary_configuration": primary_config,
        "secondary_configuration": secondary_config,
        "disable_secondary": disable_secondary,
        "timecode_override": engine.console.timecode_override_text(),
        "tape_action": policy,
        "variables": json!(vars),
        "output_filename": output_filename.map(Value::String).unwrap_or(Value::Null),
        "stitch": stitch,
        "roll": roll,
        "rs422_timecode_delay_frames": json!(wf.tape_action.rs422_timecode_delay),
        "rewind_tape": json!(wf.tape_action.rewind_tape),
        "capture_plan": capture_plan,
    });
    if let Some(j) = job {
        out["job_state"] = json!(j.state.as_str());
        out["timed"] = json!(j.timed);
        out["duration_secs"] = json!(j.duration_secs);
    }
    if let Some(w) = worker {
        out["ingest"] = w;
    }
    out["discontinuity_session"] = engine.console.discontinuity_session(cid).map(|s| s.to_json()).unwrap_or(Value::Null);
    out["discontinuity_policy"] = json!({
        "whole_tape": false,
        "create_new_file_on_discontinuity": wf.tape_action.create_new_file_on_discontinuity,
        "abort_on_discontinuity": wf.tape_action.abort_on_discontinuity,
        "discontinuity_threshold": wf.tape_action.discontinuity_threshold,
    });
    let (burn_plan, burn_render) = tape_burn_in_result(&wf, o, &base_output, &default_tc);
    out["burn_in_plan"] = burn_plan;
    if let Some(r) = burn_render {
        out["burn_in_render"] = r;
    }
    (200, out)
}

fn group_user_route(engine: &mut CaptureEngine, method: &str, gkey: &str, uname: Option<&str>, body: &str) -> (u16, Value) {
    let Some(pos) = group_by_key(engine, gkey) else {
        return (404, json!({"error": "group not found"}));
    };
    let id = engine.groups[pos].id;
    match (method, uname) {
        ("POST", None) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let mut group = engine.groups[pos].clone();
            match group.add_user(&v) {
                Ok(user) => {
                    let out = group.to_json();
                    engine.groups[pos] = group;
                    (201, json!({"ok": true, "id": id, "user": user_json(&user), "group": out}))
                }
                Err(e) if e.contains("already exists") => (409, json!({"error": e})),
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("PUT", Some(name)) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let mut group = engine.groups[pos].clone();
            match group.update_user(name, &v) {
                Ok(user) => {
                    let out = group.to_json();
                    engine.groups[pos] = group;
                    (200, json!({"ok": true, "id": id, "user": user_json(&user), "group": out}))
                }
                Err(e) if e.contains("not found") => (404, json!({"error": e})),
                Err(e) if e.contains("already exists") => (409, json!({"error": e})),
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("DELETE", Some(name)) => {
            let mut group = engine.groups[pos].clone();
            match group.remove_user(name) {
                Ok(user) => {
                    let out = group.to_json();
                    engine.groups[pos] = group;
                    (200, json!({"ok": true, "id": id, "deleted": user_json(&user), "group": out}))
                }
                Err(e) => (404, json!({"error": e})),
            }
        }
        _ => (404, json!({"error": "not found"})),
    }
}

fn user_json(u: &groups::GroupUser) -> Value {
    json!({"name": u.name, "role": u.role})
}

/// Serve the exported EDL CSV at `GET /api/tape/edl.csv?tape_id=&workflow=`.
pub fn csv_response(engine: &CaptureEngine, method: &str, path: &str) -> Option<(u16, &'static str, String)> {
    let (path_only, query) = match path.split_once('?') {
        Some((p, q)) => (p, q),
        None => (path, ""),
    };
    if path_only.trim_end_matches('/') != "/api/tape/edl.csv" {
        return None;
    }
    if method != "GET" {
        return Some((405, ui::JSON, r#"{"error":"method not allowed"}"#.to_string()));
    }
    let tape_id = match query_param(query, "tape_id") {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => match raw.trim().parse::<u32>() {
            Ok(id) => Some(id),
            Err(_) => return Some((400, ui::JSON, json!({"error": "bad tape_id"}).to_string())),
        },
    };
    if let Some(tid) = tape_id {
        if engine.console.tape(tid).is_none() {
            return Some((404, ui::JSON, json!({"error": "tape not found"}).to_string()));
        }
    }
    let csv = engine.console.edl_csv(tape_id);
    Some((200, "text/csv; charset=utf-8", csv))
}

fn now_epoch_secs() -> u64 {
    crate::workflow::unix_now_secs().max(0.0).floor() as u64
}

fn terminal_job_count(engine: &CaptureEngine) -> usize {
    engine.jobs.iter().filter(|j| matches!(j.state, ChannelState::Complete | ChannelState::Failed)).count()
}

fn expired_terminal_job_count(engine: &CaptureEngine, expiry_hours: u32, now_secs: u64) -> usize {
    engine.jobs.iter()
        .filter(|j| matches!(j.state, ChannelState::Complete | ChannelState::Failed))
        .filter(|j| storage::job_expired_at(j.created_secs, now_secs, expiry_hours))
        .count()
}

fn store_cleanup_defaults_json() -> Value {
    json!({
        "cleanup_batch_limit": storage::DEFAULT_CLEANUP_BATCH_LIMIT,
        "max_cleanup_batch_limit": storage::MAX_CLEANUP_BATCH_LIMIT,
        "max_store_expiry_hours": storage::MAX_STORE_EXPIRY_HOURS,
        "max_cleanup_history": storage::MAX_CLEANUP_HISTORY,
        "purge_policies": ["ExpiredOnly", "OldestFirst"],
    })
}

/// Status/detail view for one Live Store: model + policy + reported usage/disk state +
/// effective expiry + bounded cleanup statistics and an expiration summary of engine jobs.
fn store_detail_json(engine: &CaptureEngine, store: &LiveStore, now_secs: u64) -> Value {
    let warn = engine.settings.warn_pct;
    let critical = engine.settings.critical_pct;
    let used = engine.store_usage.get(&store.name).copied().unwrap_or(0.0);
    let mut v = storage::store_view(store, used, warn, critical);
    let effective = storage::effective_expiry_hours(&store.policy, engine.settings.job_expiry_hours);
    let stats = engine.store_cleanup.get(&store.name).cloned().unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        o.insert("effective_expiry_hours".into(), json!(effective));
        o.insert("expiry_enabled".into(), json!(effective > 0));
        o.insert("expiry_age_secs".into(), json!(storage::expiry_age_secs(effective)));
        o.insert("cleanup".into(), stats.to_json());
        o.insert("terminal_jobs".into(), json!(terminal_job_count(engine)));
        o.insert("expired_terminal_jobs".into(), json!(expired_terminal_job_count(engine, effective, now_secs)));
        o.insert("thresholds".into(), engine.settings.thresholds_json());
    }
    v
}

fn parse_cleanup_request(body: &str) -> Result<(u64, StoreCleanupOverrides), (u16, Value)> {
    if body.trim().is_empty() {
        return Ok((now_epoch_secs(), StoreCleanupOverrides::default()));
    }
    let v = match json_body(body) { Ok(v) => v, Err(e) => return Err(e) };
    let Some(o) = v.as_object() else {
        return Err((400, json!({"error": "cleanup body must be a JSON object"})));
    };
    for key in o.keys() {
        if !["batch_limit", "purge_policy", "job_expiry_hours", "dry_run", "now_secs"].contains(&key.as_str()) {
            return Err((400, json!({"error": format!("unknown cleanup field '{key}'")})));
        }
    }
    let mut ov = StoreCleanupOverrides::default();
    if let Some(x) = o.get("batch_limit") {
        if !x.is_null() {
            let n = match x.as_u64() {
                Some(n) if (1..=storage::MAX_CLEANUP_BATCH_LIMIT as u64).contains(&n) => n as u32,
                _ => return Err((400, json!({"error": format!("batch_limit must be 1..={}", storage::MAX_CLEANUP_BATCH_LIMIT)}))),
            };
            ov.batch_limit = Some(n);
        }
    }
    if let Some(x) = o.get("purge_policy") {
        if !x.is_null() {
            let s = x.as_str().ok_or_else(|| (400, json!({"error": "purge_policy must be a string"})))?;
            let p = storage::PurgePolicy::parse(s)
                .ok_or_else(|| (400, json!({"error": format!("purge_policy must be ExpiredOnly or OldestFirst (got '{s}')")})))?;
            ov.purge_policy = Some(p);
        }
    }
    if let Some(x) = o.get("job_expiry_hours") {
        if !x.is_null() {
            let n = match x.as_u64() {
                Some(n) if n <= storage::MAX_STORE_EXPIRY_HOURS as u64 => n as u32,
                _ => return Err((400, json!({"error": format!("job_expiry_hours must be 0..={}", storage::MAX_STORE_EXPIRY_HOURS)}))),
            };
            ov.job_expiry_hours = Some(n);
        }
    }
    if let Some(x) = o.get("dry_run") {
        if !x.is_null() {
            ov.dry_run = x.as_bool().ok_or_else(|| (400, json!({"error": "dry_run must be a boolean"})))?;
        }
    }
    let now_secs = match o.get("now_secs") {
        None | Some(Value::Null) => now_epoch_secs(),
        Some(x) => x.as_u64().ok_or_else(|| (400, json!({"error": "now_secs must be a non-negative integer"})))?,
    };
    Ok((now_secs, ov))
}

fn trigger_summary_json(engine: &CaptureEngine) -> Value {
    let mut enabled = 0usize;
    let (mut evaluations, mut matches, mut applied, mut rejected) = (0u64, 0u64, 0u64, 0u64);
    for t in &engine.triggers {
        if t.enabled { enabled += 1; }
        evaluations += t.metrics.evaluations;
        matches += t.metrics.matches;
        applied += t.metrics.applied;
        rejected += t.metrics.rejected;
    }
    json!({
        "total": engine.triggers.len(),
        "enabled": enabled,
        "disabled": engine.triggers.len() - enabled,
        "evaluations": evaluations,
        "matches": matches,
        "applied": applied,
        "rejected": rejected,
    })
}

/// Route a request without a body (GET/DELETE convenience).
pub fn route(engine: &mut CaptureEngine, method: &str, path: &str) -> (u16, Value) {
    route_with_body(engine, method, path, "")
}

/// Route a request with an optional JSON body and query string.
pub fn route_with_body(engine: &mut CaptureEngine, method: &str, path: &str, body: &str) -> (u16, Value) {
    // Keep the SNMP agent's UDP view in sync with engine/channel state.
    engine.snmp_agent.refresh(engine);
    let (path_part, query) = match path.split_once('?') {
        Some((p, q)) => (p, q),
        None => (path, ""),
    };
    let decoded: Vec<String> = path_part
        .trim_matches('/')
        .split('/')
        .map(|p| percent_decode(p, false))
        .collect();
    let parts: Vec<&str> = decoded.iter().map(String::as_str).collect();
    match (method, parts.as_slice()) {
        ("GET", ["health"]) => (200, json!({"status": "ok", "service": "opencapture"})),
        ("GET", ["api", "version"]) => (200, json!({"name": "opencapture", "version": env!("CARGO_PKG_VERSION")})),
        ("GET", ["api", "openapi.json"]) => (200, openapi::document()),
        ("GET", ["api", "dib", "catalog"]) => {
            let enums: Vec<Value> = crate::dib::ENUMS
                .iter()
                .map(|(name, values)| {
                    json!({
                        "name": name,
                        "values": values.iter().map(|(k, v)| json!({"name": k, "value": v})).collect::<Vec<_>>(),
                    })
                })
                .collect();
            (200, json!({
                "package_types": crate::dib::PACKAGE_TYPES.to_vec(),
                "container_formats": crate::dib::CONTAINER_FORMATS.to_vec(),
                "video_formats": crate::dib::VIDEO_FORMATS.to_vec(),
                "audio_formats": crate::dib::AUDIO_FORMATS.to_vec(),
                "subtitle_formats": crate::dib::SUBTITLE_FORMATS.to_vec(),
                "package_property_names": crate::dib::PACKAGE_PROPERTY_NAMES.to_vec(),
                "container_property_names": crate::dib::CONTAINER_PROPERTY_NAMES.to_vec(),
                "enums": enums,
            }))
        }
        ("POST", ["api", "dib", "probe"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            match crate::dib_exec::probe_request(&v) {
                Ok(out) => (200, out),
                Err(e) => (e.status(), e.to_json()),
            }
        }
        ("POST", ["api", "dib", "encode"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            match crate::dib_exec::encode_request(&v) {
                Ok(out) => (200, out),
                Err(e) => (e.status(), e.to_json()),
            }
        }
        ("GET", ["api", "source-types"]) => {
            let kinds: Vec<Value> = SourceKind::ALL.iter().map(|k| json!({
                "kind": k.as_str(),
                "defaults": sources::default_config(*k),
            })).collect();
            (200, json!({
                "source_types": kinds,
                "srt_defaults": sources::default_config(SourceKind::Srt),
            }))
        }

        // ---------------- Study-derived planning / media helpers ----------------
        ("POST", ["api", "ingest", "worker"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else { return (400, json!({"error": "body must be a JSON object"})); };
            let action = o.get("action").and_then(Value::as_str).unwrap_or("");
            let channel = o.get("channel_id").and_then(Value::as_u64).map(|v| v as u32);
            match action {
                "start" => {
                    let Some(cid) = channel else { return (400, json!({"error": "channel_id is required"})); };
                    let Some(input) = o.get("input").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) else {
                        return (400, json!({"error": "input is required"}));
                    };
                    let out = match o.get("out").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                        Some(p) => std::path::PathBuf::from(p.trim()),
                        None => std::path::PathBuf::from("data").join("captures").join(format!("channel-{cid}.ts")),
                    };
                    let seconds = o.get("seconds").and_then(Value::as_f64);
                    let copy = o.get("copy").and_then(Value::as_bool).unwrap_or(true);
                    let encode_opts = match parse_encode_options(o) {
                        Ok(v) => v.unwrap_or_default(),
                        Err(e) => return (400, json!({"error": e})),
                    };
                    match start_channel_worker_with_options(engine.instance_id, cid, input, &out, seconds, copy, &encode_opts) {
                        Ok(snapshot) => (200, json!({"ok": true, "worker": snapshot})),
                        Err(e) => {
                            let status = if e.starts_with("capacity:") { 429 } else { 400 };
                            (status, json!({"error": e}))
                        }
                    }
                }
                "stop" => {
                    let Some(cid) = channel else { return (400, json!({"error": "channel_id is required"})); };
                    let stopped = stop_channel_worker(engine.instance_id, cid);
                    (200, json!({"ok": true, "stopped": stopped}))
                }
                "status" => {
                    let engine_id = engine.instance_id;
                    let mut guard = channel_ingest_workers().lock().unwrap_or_else(|e| e.into_inner());
                    let workers: Vec<Value> = guard
                        .iter_mut()
                        .filter(|((eid, _), _)| *eid == engine_id)
                        .map(|(_, w)| w.to_json())
                        .collect();
                    (200, json!({"workers": workers, "count": workers.len()}))
                }
                other => (400, json!({"error": format!("unknown ingest worker action '{other}'")})),
            }
        }
        ("POST", ["api", "ingest", "capture"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else { return (400, json!({"error": "body must be a JSON object"})); };
            let Some(input) = o.get("input").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) else {
                return (400, json!({"error": "input is required"}));
            };
            let Some(out) = o.get("out").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) else {
                return (400, json!({"error": "out is required"}));
            };
            let seconds = match o.get("seconds") {
                None => 5.0,
                Some(x) => match x.as_f64() {
                    Some(n) if (0.1..=86_400.0).contains(&n) => n,
                    _ => return (400, json!({"error": "seconds must be 0.1..=86400"})),
                },
            };
            let copy = o.get("copy").and_then(Value::as_bool).unwrap_or(true);
            let encode_opts = match parse_encode_options(o) {
                Ok(v) => v.unwrap_or_default(),
                Err(e) => return (400, json!({"error": e})),
            };
            match crate::ingest::record_input_with_options(input, std::path::Path::new(out), seconds, copy, &encode_opts) {
                Ok(report) => (200, report),
                Err(e) => {
                    let status = if e.starts_with("capacity:") { 429 } else { 400 };
                    (status, json!({"error": e}))
                }
            }
        }
        // ---------------- Tape Capture: tapes, clips, order, EDL, capture ----
        ("GET", ["api", "tape", "tapes"]) => {
            let list: Vec<Value> = engine.console.tapes.iter().map(|t| {
                let mut v = t.to_json();
                let clip_count = engine.console.clips.iter().filter(|c| c.tape_id == Some(t.id) && !c.trashed).count();
                if let Some(o) = v.as_object_mut() {
                    o.insert("clip_count".into(), json!(clip_count));
                }
                v
            }).collect();
            let count = list.len();
            (200, json!({"tapes": list, "count": count}))
        }
        ("POST", ["api", "tape", "tapes"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(name) = v.get("name").and_then(Value::as_str) else {
                return (400, json!({"error": "tape name is required"}));
            };
            match engine.console.add_tape(name) {
                Ok(tape) => (201, json!({"ok": true, "id": tape.id, "tape": tape.to_json()})),
                Err(e) if e.contains("already exists") => (409, json!({"error": e})),
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("PUT", ["api", "tape", "tapes", id]) => {
            let Ok(tid) = id.parse::<u32>() else { return (400, json!({"error": "bad tape id"})); };
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            match engine.console.update_tape(tid, &v) {
                Ok(tape) => (200, json!({"ok": true, "id": tid, "tape": tape.to_json()})),
                Err(e) if e.contains("not found") => (404, json!({"error": e})),
                Err(e) if e.contains("already exists") => (409, json!({"error": e})),
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("DELETE", ["api", "tape", "tapes", id]) => {
            let Ok(tid) = id.parse::<u32>() else { return (400, json!({"error": "bad tape id"})); };
            let clips_before = engine.console.clips.len();
            match engine.console.delete_tape(tid) {
                Some(tape) => {
                    let clips_deleted = clips_before - engine.console.clips.len();
                    (200, json!({"ok": true, "deleted": tid, "name": tape.name, "clips_deleted": clips_deleted}))
                }
                None => (404, json!({"error": "tape not found"})),
            }
        }
        ("GET", ["api", "tape", "clips"]) => {
            let tape_filter = match query_param(query, "tape_id") {
                None => None,
                Some(raw) if raw.trim().is_empty() => None,
                Some(raw) => match raw.trim().parse::<u32>() {
                    Ok(id) => Some(id),
                    Err(_) => return (400, json!({"error": "bad tape_id"})),
                },
            };
            if let Some(tid) = tape_filter {
                if engine.console.tape(tid).is_none() {
                    return (404, json!({"error": "tape not found"}));
                }
            }
            let clips = engine.console.clips_json(tape_filter);
            let count = clips.len();
            (200, json!({
                "clips": clips, "count": count,
                "timecode_override": engine.console.timecode_override_text(),
                "stitch_order": engine.console.clips_json(tape_filter).iter().filter_map(|c| c["id"].as_u64()).collect::<Vec<_>>(),
            }))
        }
        ("POST", ["api", "tape", "clips"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            match engine.console.add_clip_json(&v) {
                Ok(clip) => {
                    let out = clip.to_json(engine.console.tape_name(clip.tape_id));
                    (201, json!({"ok": true, "id": clip.id, "clip": out}))
                }
                Err(e) if e.contains("tape not found") => (404, json!({"error": e})),
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("PUT", ["api", "tape", "clips", id]) => {
            let Ok(cid) = id.parse::<u32>() else { return (400, json!({"error": "bad clip id"})); };
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            match engine.console.update_clip_json(cid, &v) {
                Ok(clip) => {
                    let out = clip.to_json(engine.console.tape_name(clip.tape_id));
                    (200, json!({"ok": true, "id": cid, "clip": out}))
                }
                Err(e) if e.contains("not found") => (404, json!({"error": e})),
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("DELETE", ["api", "tape", "clips", id]) => {
            let Ok(cid) = id.parse::<u32>() else { return (400, json!({"error": "bad clip id"})); };
            match engine.console.delete_clip(cid) {
                Some(clip) => (200, json!({"ok": true, "deleted": cid, "name": clip.name})),
                None => (404, json!({"error": "clip not found"})),
            }
        }
        ("POST", ["api", "tape", "order"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "order body must be a JSON object"}));
            };
            let Some(arr) = o.get("clip_ids").and_then(Value::as_array) else {
                return (400, json!({"error": "clip_ids must be an array of clip ids"}));
            };
            let mut ids = Vec::new();
            for item in arr {
                match item.as_u64().and_then(|n| u32::try_from(n).ok()) {
                    Some(id) => ids.push(id),
                    None => return (400, json!({"error": "clip_ids must be an array of clip ids"})),
                }
            }
            let tape_id = match o.get("tape_id") {
                None | Some(Value::Null) => None,
                Some(x) => match x.as_u64().and_then(|n| u32::try_from(n).ok()) {
                    Some(id) => Some(id),
                    None => return (400, json!({"error": "tape_id must be a positive integer or null"})),
                },
            };
            let mut trial = engine.console.clone();
            let ordered = match trial.set_clip_order(&ids, tape_id) {
                Ok(c) => c,
                Err(e) if e.contains("not found") => return (404, json!({"error": e})),
                Err(e) => return (400, json!({"error": e})),
            };
            if let Some(tc) = o.get("timecode_override") {
                if let Err(e) = trial.set_timecode_override(tc) {
                    return (400, json!({"error": e}));
                }
            }
            engine.console = trial;
            let clips: Vec<Value> = ordered.iter().map(|c| c.to_json(engine.console.tape_name(c.tape_id))).collect();
            (200, json!({
                "ok": true,
                "tape_id": tape_id,
                "order": ids,
                "clips": clips,
                "timecode_override": engine.console.timecode_override_text(),
            }))
        }
        ("GET", ["api", "tape", "edl"]) => {
            let tape_filter = match query_param(query, "tape_id") {
                None => None,
                Some(raw) if raw.trim().is_empty() => None,
                Some(raw) => match raw.trim().parse::<u32>() {
                    Ok(id) => Some(id),
                    Err(_) => return (400, json!({"error": "bad tape_id"})),
                },
            };
            if let Some(tid) = tape_filter {
                if engine.console.tape(tid).is_none() {
                    return (404, json!({"error": "tape not found"}));
                }
            }
            let workflow = query_param(query, "workflow");
            let csv = engine.console.edl_csv(tape_filter);
            let rows = csv.lines().count().saturating_sub(1);
            (200, json!({
                "tape_id": tape_filter,
                "workflow": workflow,
                "filename": console::edl_filename(workflow.as_deref()),
                "rows": rows,
                "count": rows,
                "csv": csv,
                "format": "Tape Name, Clip Name, Mark In, Mark Out",
            }))
        }
        ("POST", ["api", "tape", "edl", "import"]) => {
            if body.trim().is_empty() {
                return (400, json!({"error": "EDL CSV body is empty"}));
            }
            let trimmed = body.trim_start();
            let csv_text: String = if trimmed.starts_with('{') {
                match serde_json::from_str::<Value>(body) {
                    Ok(Value::Object(o)) => match o.get("csv").or_else(|| o.get("text")).and_then(Value::as_str) {
                        Some(s) => s.to_string(),
                        None => return (400, json!({"error": "csv text is required"})),
                    },
                    Ok(_) => return (400, json!({"error": "import body must be a JSON object with csv or raw CSV text"})),
                    Err(e) => return (400, json!({"error": format!("invalid JSON: {e}")})),
                }
            } else if trimmed.starts_with('"') {
                match serde_json::from_str::<Value>(body) {
                    Ok(Value::String(s)) => s,
                    _ => body.to_string(),
                }
            } else {
                body.to_string()
            };
            let rows = match console::parse_edl_csv(&csv_text) {
                Ok(r) => r,
                Err(e) => return (400, json!({"error": e})),
            };
            let mut trial = engine.console.clone();
            let mut tapes_created = 0usize;
            for row in &rows {
                let (tid, created) = match trial.find_or_create_tape(&row.tape_name) {
                    Ok(v) => v,
                    Err(e) => return (400, json!({"error": e})),
                };
                if created {
                    tapes_created += 1;
                }
                let body = json!({
                    "tape_id": tid,
                    "name": row.clip_name,
                    "mark_in": row.mark_in,
                    "mark_out": row.mark_out,
                    "metadata": {"imported": "edl", "tape_name": row.tape_name},
                });
                if let Err(e) = trial.add_clip_json(&body) {
                    return (400, json!({"error": e}));
                }
            }
            engine.console = trial;
            let imported = rows.len();
            let tapes: Vec<Value> = engine.console.tapes.iter().map(|t| t.to_json()).collect();
            (200, json!({
                "ok": true, "imported": imported, "tapes_created": tapes_created,
                "clips_added": imported, "rows": imported, "tapes": tapes,
            }))
        }
        ("POST", ["api", "tape", "capture", "whole"]) => tape_capture(engine, true, body),
        ("POST", ["api", "tape", "capture", "clips"]) => tape_capture(engine, false, body),
        ("GET", ["api", "tape", "capture", "runs"]) => {
            let runs: Vec<Value> = engine.console.tape_runs.iter().map(|r| r.to_json()).collect();
            let waiting = engine.console.waiting_tape_run().map(|r| r.to_json());
            let active = engine.console.active_tape_run().map(|r| r.to_json());
            (200, json!({
                "runs": runs, "count": runs.len(), "waiting": waiting, "active": active,
            }))
        }
        ("POST", ["api", "tape", "capture", "run", id, action]) => {
            let Ok(rid) = id.parse::<u64>() else { return (400, json!({"error": "bad capture run id"})); };
            match *action {
                "advance" => tape_run_action(engine, rid, false),
                "resume" => tape_run_action(engine, rid, true),
                "cancel" => tape_run_cancel(engine, rid),
                _ => (404, json!({"error": "unknown capture run action (expected advance, resume or cancel)"})),
            }
        }
        ("POST", ["api", "tape", "stitch"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else { return (400, json!({"error": "body must be a JSON object"})); };
            let clips: Vec<std::path::PathBuf> = match o.get("clips").and_then(Value::as_array) {
                Some(arr) => match arr.iter().map(|x| x.as_str().map(std::path::PathBuf::from)).collect::<Option<Vec<_>>>() {
                    Some(v) => v,
                    None => return (400, json!({"error": "clips must be an array of paths"})),
                },
                None => return (400, json!({"error": "clips is required"})),
            };
            let out = match o.get("out").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                Some(p) => std::path::PathBuf::from(p.trim()),
                None => return (400, json!({"error": "out is required"})),
            };
            match crate::tape::stitch_clips(&clips, &out) {
                Ok(report) => (200, report),
                Err(e) => {
                    let status = if e.contains("not found") || e.contains("requires at least") || e.contains("empty") { 400 } else { 502 };
                    (status, json!({"error": e}))
                }
            }
        }
        ("POST", ["api", "assemble", "render"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let (segments, out) = match crate::assemble::parse_render_request(&v) {
                Ok(x) => x,
                Err(e) => return (400, json!({"error": e})),
            };
            let encode_opts = match v.as_object().map(parse_encode_options) {
                Some(Ok(v)) => v.unwrap_or_default(),
                Some(Err(e)) => return (400, json!({"error": e})),
                None => crate::hwaccel::EncodeOptions::default(),
            };
            match crate::assemble::render_segments_with_options(&segments, &out, &encode_opts) {
                Ok(report) => (200, report),
                Err(e) => {
                    let status = if e.starts_with("capacity:") {
                        429
                    } else if e.contains("not found") || e.contains("requires at least") || e.contains("empty") {
                        400
                    } else {
                        502
                    };
                    (status, json!({"error": e}))
                }
            }
        }
        ("POST", ["api", "pipeline", "plan"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else { return (400, json!({"error": "body must be a JSON object"})); };
            let source = o.get("source").and_then(Value::as_str).unwrap_or("source");
            let outputs: Vec<crate::graph::OutputSpec> = match o.get("outputs").and_then(Value::as_array) {
                Some(arr) => arr.iter().filter_map(|x| {
                    let out = x.as_object()?;
                    let w = out.get("width").and_then(Value::as_u64)? as u32;
                    let h = out.get("height").and_then(Value::as_u64)? as u32;
                    Some(crate::graph::OutputSpec {
                        name: out.get("name").and_then(Value::as_str).unwrap_or("Output").to_string(),
                        width: w,
                        height: h,
                        format: out.get("format").and_then(Value::as_str).unwrap_or("h264").to_string(),
                        writer: out.get("writer").and_then(Value::as_str).unwrap_or("Mimir").to_string(),
                    })
                }).collect(),
                None => Vec::new(),
            };
            let graph = crate::graph::PipelineGraph::build(source, &outputs);
            (200, graph.to_json())
        }
        ("POST", ["api", "mimir", "record"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else { return (400, json!({"error": "body must be a JSON object"})); };
            let Some(source) = o.get("source_file").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) else {
                return (400, json!({"error": "source_file is required"}));
            };
            let base = o.get("base_name").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or("highres");
            if base.contains('/') || base.contains('\\') || base.contains("..") {
                return (400, json!({"error": "base_name must be a plain name"}));
            }
            let out_dir = match o.get("out_dir").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                Some(d) => std::path::PathBuf::from(d.trim()),
                None => std::path::PathBuf::from("data").join("mimir").join(base),
            };
            let encode_opts = match parse_encode_options(o) {
                Ok(v) => v.unwrap_or_default(),
                Err(e) => return (400, json!({"error": e})),
            };
            match crate::mimir_exec::record_mimir_with_options(std::path::Path::new(source), &out_dir, base, &encode_opts) {
                Ok(report) => (200, report),
                Err(e) => {
                    let status = if e.starts_with("capacity:") { 429 } else { 400 };
                    (status, json!({"error": e}))
                }
            }
        }
        ("POST", ["api", "mimir", "gop-plan"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else { return (400, json!({"error": "body must be a JSON object"})); };
            let seg = o.get("segment_duration").and_then(Value::as_f64).unwrap_or(2.0);
            let gops = o.get("gops").and_then(Value::as_u64).unwrap_or(1).max(1) as u32;
            let ts = o.get("time_scale").and_then(Value::as_u64).unwrap_or(25).max(1) as u32;
            let fd = o.get("frame_duration").and_then(Value::as_u64).unwrap_or(1).max(1) as u32;
            let (gops_adj, gop_len) = crate::mimir::plan_mimir_gop(seg, gops, ts, fd);
            (200, json!({
                "gops": gops, "gops_adjusted": gops_adj, "gop_len": gop_len,
                "segment_duration_secs": crate::mimir::segment_duration_secs(gops_adj, gop_len, ts, fd),
            }))
        }
        ("POST", ["api", "push", "run"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else { return (400, json!({"error": "body must be a JSON object"})); };
            let Some(raw_base_url) = o.get("base_url").and_then(Value::as_str) else {
                return (400, json!({"error": "base_url must be an http:// or https:// URL"}));
            };
            let base_url = match crate::push_exec::validate_http_url(raw_base_url) {
                Ok(u) => u,
                Err(e) => return (400, json!({"error": format!("base_url must be an http:// or https:// URL: {e}")})),
            };
            let Some(arr) = o.get("files").and_then(Value::as_array) else {
                return (400, json!({"error": "files must be an array"}));
            };
            let mut pairs = Vec::new();
            for (i, item) in arr.iter().enumerate() {
                let Some(obj) = item.as_object() else { return (400, json!({"error": format!("files[{i}] must be an object")})); };
                let Some(path) = obj.get("path").and_then(Value::as_str) else { return (400, json!({"error": format!("files[{i}].path is required")})); };
                let Some(key) = obj.get("key").and_then(Value::as_str) else { return (400, json!({"error": format!("files[{i}].key is required")})); };
                pairs.push((PathBuf::from(path), key.to_string()));
            }
            let workers = o.get("workers").and_then(Value::as_u64).unwrap_or(32) as usize;
            (200, crate::push_exec::run_uploads(&pairs, &base_url, workers))
        }
        ("POST", ["api", "webhooks", "test"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else { return (400, json!({"error": "body must be a JSON object"})); };
            for key in o.keys() {
                if !["url", "timeout_ms", "payload"].contains(&key.as_str()) {
                    return (400, json!({"error": format!("unknown webhook test field '{key}'")}));
                }
            }
            let Some(raw_url) = o.get("url").and_then(Value::as_str) else {
                return (400, json!({"error": "url is required"}));
            };
            let url = match crate::push_exec::validate_http_url(raw_url) {
                Ok(u) => u,
                Err(e) => return (400, json!({"error": format!("url: {e}")})),
            };
            let timeout_ms = match o.get("timeout_ms") {
                None | Some(Value::Null) => 5000u64,
                Some(x) => match x.as_u64() {
                    Some(n) if (100..=30000).contains(&n) => n,
                    _ => return (400, json!({"error": "timeout_ms must be an integer 100..=30000"})),
                },
            };
            let payload = match o.get("payload") {
                None | Some(Value::Null) => json!({
                    "event": "webhook.test",
                    "source": "opencapture",
                    "test": true,
                    "timestamp_secs": crate::workflow::unix_now_secs(),
                }),
                Some(v) => v.clone(),
            };
            let report = crate::push_exec::deliver_webhook(&url, &payload, Duration::from_millis(timeout_ms));
            (200, report)
        }
        ("POST", ["api", "push", "plan"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else { return (400, json!({"error": "body must be a JSON object"})); };
            let target = o.get("target_path").and_then(Value::as_str).unwrap_or("");
            let rel = o.get("rel_path").and_then(Value::as_str).unwrap_or("");
            let asset = o.get("mimir_asset_name").and_then(Value::as_str);
            let mut out = json!({ "capture_key": crate::push::compose_capture_key(target, rel, asset) });
            if let Some(pl) = o.get("playlist").and_then(Value::as_str) {
                let master = crate::push::parse_master_playlist(pl);
                out["master"] = json!({
                    "variant_uris": master.variant_uris,
                    "media_uris": master.media_uris,
                    "is_master": master.is_master,
                });
                if let Some(line) = o.get("segment_line").and_then(Value::as_str) {
                    out["segment_prefix_bytes"] = json!(crate::push::find_segment_bytes_to_push(pl.as_bytes(), line));
                }
            }
            if let Some(xml) = o.get("mpd").and_then(Value::as_str) {
                out["mpd_template"] = match crate::push::parse_mpd_segment_template(xml) {
                    Some((init, media)) => json!({"initialization": init, "media": media}),
                    None => Value::Null,
                };
                if let Some(present) = o.get("present_numbers").and_then(Value::as_array) {
                    let nums: Vec<u64> = present.iter().filter_map(Value::as_u64).collect();
                    out["mpd_planned_numbers"] = json!(crate::push::plan_mpd_numbers(&nums, 2, 1));
                }
            }
            (200, out)
        }

        // ---------------- Capture hardware bridge (avio) ----------------
        ("GET", ["api", "hwaccel"]) => (200, crate::hwaccel::capabilities_json(false)),
        ("GET", ["api", "hwaccel", "probe"]) => (200, crate::hwaccel::capabilities_json(true)),
        ("GET", ["api", "hardware"]) => {
            let caps = hardware::capabilities();
            let auto = hardware::resolve_auto_device(&caps);
            (200, json!({
                "avio": hardware::avio_bin().map(|p| p.display().to_string()),
                "capabilities": caps,
                "auto_device": auto,
                "virtual_fallback": true,
                "devices": hardware::devices(),
            }))
        }
        ("GET", ["api", "hardware", "devices"]) => {
            let caps = hardware::capabilities();
            (200, json!({
                "auto_device": hardware::resolve_auto_device(&caps),
                "devices": hardware::devices(),
            }))
        }
        ("POST", ["api", "hardware", "record"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let o = match v.as_object() { Some(o) => o, None => return (400, json!({"error": "body must be a JSON object"})) };
            let caps = hardware::capabilities();
            let auto = hardware::resolve_auto_device(&caps);
            let requested = o.get("device").and_then(Value::as_str).unwrap_or("auto").trim();
            let (device, used_fallback) = if requested.is_empty() || requested.eq_ignore_ascii_case("auto") {
                (auto.clone(), auto == "virtual")
            } else {
                (requested.to_string(), false)
            };
            let seconds = match o.get("seconds") {
                None | Some(Value::Null) => 2.0,
                Some(x) => match x.as_f64() {
                    Some(n) if (0.5..=60.0).contains(&n) => n,
                    _ => return (400, json!({"error": "seconds must be a number between 0.5 and 60"})),
                },
            };
            let file = match o.get("out").and_then(Value::as_str) {
                Some(name) if !name.trim().is_empty() => name.trim().to_string(),
                _ => format!("capture-{}.ts", std::process::id()),
            };
            if file.contains('/') || file.contains('\\') || file.contains("..") {
                return (400, json!({"error": "out must be a plain file name"}));
            }
            let dim = |key: &str, lo: u32, hi: u32| -> Result<Option<u32>, String> {
                match o.get(key) {
                    None | Some(Value::Null) => Ok(None),
                    Some(x) => match x.as_u64() {
                        Some(n) if n >= lo as u64 && n <= hi as u64 => Ok(Some(n as u32)),
                        _ => Err(format!("{key} must be an integer in {lo}..={hi}")),
                    },
                }
            };
            let width = match dim("width", 16, 7680) { Ok(v) => v, Err(e) => return (400, json!({"error": e})) };
            let height = match dim("height", 16, 4320) { Ok(v) => v, Err(e) => return (400, json!({"error": e})) };
            let fps = match dim("fps", 1, 240) { Ok(v) => v, Err(e) => return (400, json!({"error": e})) };
            let out_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join("data").join("hardware");
            match hardware::record(&device, seconds, &out_dir, &file, width, height, fps) {
                Ok(report) => (200, json!({
                    "ok": true,
                    "device": device,
                    "requested_device": requested,
                    "used_fallback": used_fallback,
                    "out": file,
                    "record": report,
                })),
                Err(e) => {
                    // One automatic retry on the virtual lavfi source when hardware fails.
                    if device != "virtual" {
                        match hardware::record("virtual", seconds, &out_dir, &file, width, height, fps) {
                            Ok(report) => return (200, json!({
                                "ok": true,
                                "device": "virtual",
                                "requested_device": device,
                                "used_fallback": true,
                                "fallback_reason": e,
                                "out": file,
                                "record": report,
                            })),
                            Err(e2) => return (502, json!({"error": e, "fallback_error": e2})),
                        }
                    }
                    (502, json!({"error": e}))
                }
            }
        }

        // ---------------- Source definitions store ----------------
        ("GET", ["api", "source-defs"]) => {
            let list: Vec<Value> = engine.source_defs.iter().map(Source::to_json).collect();
            (200, json!({"source_defs": list, "count": engine.source_defs.len()}))
        }
        ("POST", ["api", "source-defs"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let (name, kind, config) = match source_def_payload(None, &v) {
                Ok(x) => x,
                Err(e) => return (400, json!({"error": e})),
            };
            if engine.source_defs.iter().any(|s| s.name == name) {
                return (409, json!({"error": format!("source definition name '{name}' already exists")}));
            }
            let id = engine.alloc_source_def_id();
            let def = match Source::with_config(id, name, kind, config) {
                Ok(d) => d,
                Err(e) => return (400, json!({"error": e})),
            };
            let out = def.to_json();
            engine.source_defs.push(def);
            (201, json!({"ok": true, "id": id, "source_def": out}))
        }
        ("GET", ["api", "source-defs", id]) => {
            let Ok(sid) = id.parse::<u32>() else { return (400, json!({"error": "bad source definition id"})); };
            match engine.source_def(sid) {
                Some(d) => (200, d.to_json()),
                None => (404, json!({"error": "source definition not found"})),
            }
        }
        ("PUT", ["api", "source-defs", id]) => {
            let Ok(sid) = id.parse::<u32>() else { return (400, json!({"error": "bad source definition id"})); };
            let Some(existing) = engine.source_def(sid).cloned() else {
                return (404, json!({"error": "source definition not found"}));
            };
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let (name, kind, config) = match source_def_payload(Some(&existing), &v) {
                Ok(x) => x,
                Err(e) => return (400, json!({"error": e})),
            };
            if engine.source_defs.iter().any(|s| s.id != sid && s.name == name) {
                return (409, json!({"error": format!("source definition name '{name}' already exists")}));
            }
            let updated = match Source::with_config(sid, name, kind, config) {
                Ok(d) => d,
                Err(e) => return (400, json!({"error": e})),
            };
            let out = updated.to_json();
            if let Some(slot) = engine.source_defs.iter_mut().find(|s| s.id == sid) {
                *slot = updated;
            }
            (200, json!({"ok": true, "id": sid, "source_def": out}))
        }
        ("DELETE", ["api", "source-defs", id]) => {
            let Ok(sid) = id.parse::<u32>() else { return (400, json!({"error": "bad source definition id"})); };
            if engine.remove_source_def(sid) {
                (200, json!({"ok": true, "deleted": sid}))
            } else {
                (404, json!({"error": "source definition not found"}))
            }
        }

        // ---------------- Live Stores store ----------------
        ("GET", ["api", "stores"]) => {
            let now_secs = now_epoch_secs();
            let list: Vec<Value> = engine.stores.iter().map(|s| store_detail_json(engine, s, now_secs)).collect();
            (200, json!({
                "stores": list,
                "count": engine.stores.len(),
                "thresholds": engine.settings.thresholds_json(),
                "defaults": {
                    "live_store_drive": storage::DEFAULT_LIVE_STORE_DRIVE,
                    "warn_pct": storage::DEFAULT_WARN_PCT,
                    "critical_pct": storage::DEFAULT_CRITICAL_PCT,
                    "job_expiry_hours": storage::DEFAULT_JOB_EXPIRY_HOURS,
                    "cleanup": store_cleanup_defaults_json(),
                },
                "limits": store_cleanup_defaults_json(),
                "jobs": {
                    "terminal": terminal_job_count(engine),
                },
            }))
        }
        ("POST", ["api", "stores", "cleanup"]) => {
            // Automatic cleanup pass over enabled stores with policy.auto_cleanup.
            let now_secs = if body.trim().is_empty() {
                now_epoch_secs()
            } else {
                let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
                let Some(o) = v.as_object() else {
                    return (400, json!({"error": "cleanup body must be a JSON object"}));
                };
                for key in o.keys() {
                    if key != "now_secs" {
                        return (400, json!({"error": format!("unknown field '{key}'")}));
                    }
                }
                match o.get("now_secs") {
                    None | Some(Value::Null) => now_epoch_secs(),
                    Some(x) => match x.as_u64() {
                        Some(n) => n,
                        None => return (400, json!({"error": "now_secs must be a non-negative integer"})),
                    },
                }
            };
            let runs = engine.run_auto_store_cleanups(now_secs);
            let purged: usize = runs.iter().map(|r| r["purged"].as_u64().unwrap_or(0) as usize).sum();
            (200, json!({
                "ok": true,
                "now_secs": now_secs,
                "runs": runs,
                "stores_cleaned": runs.len(),
                "purged": purged,
            }))
        }
        ("POST", ["api", "stores"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "store must be a JSON object"}));
            };
            let name = match o.get("name") {
                Some(Value::String(s)) => s.trim().to_string(),
                Some(_) => return (400, json!({"error": "store name must be a string"})),
                None => String::new(),
            };
            let location = match o.get("location") {
                Some(Value::String(s)) => s.trim().to_string(),
                Some(_) => return (400, json!({"error": "store location must be a string"})),
                None => String::new(),
            };
            let alias = match o.get("alias") {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(s)) => s.trim().to_string(),
                Some(_) => return (400, json!({"error": "store alias must be a string"})),
            };
            let enabled = match o.get("enabled") {
                None | Some(Value::Null) => true,
                Some(Value::Bool(b)) => *b,
                Some(_) => return (400, json!({"error": "store enabled must be a boolean"})),
            };
            let used_pct = match o.get("used_pct") {
                None | Some(Value::Null) => 0.0f32,
                Some(x) => match x.as_f64().map(storage::validate_used_pct) {
                    Some(Ok(u)) => u,
                    Some(Err(e)) => return (400, json!({"error": e})),
                    None => return (400, json!({"error": "used_pct must be a number between 0 and 100"})),
                },
            };
            let mut policy = storage::StorePolicy::default();
            if let Some(p) = o.get("policy") {
                if !p.is_null() {
                    if let Err(e) = policy.apply_patch(p) {
                        return (400, json!({"error": e}));
                    }
                }
            }
            let store = LiveStore { name: name.clone(), location, alias, enabled, policy };
            if let Err(e) = storage::validate_live_store(&store) {
                return (400, json!({"error": e}));
            }
            if engine.store(&name).is_some() {
                return (409, json!({"error": format!("live store '{name}' already exists")}));
            }
            let created = store.clone();
            engine.stores.push(store);
            engine.store_usage.insert(name, used_pct);
            let view = store_detail_json(engine, &created, now_epoch_secs());
            (201, json!({"ok": true, "store": view}))
        }
        ("GET", ["api", "stores", name]) => {
            let Some(store) = engine.store(name).cloned() else {
                return (404, json!({"error": "live store not found"}));
            };
            let now_secs = now_epoch_secs();
            let view = store_detail_json(engine, &store, now_secs);
            let effective = storage::effective_expiry_hours(&store.policy, engine.settings.job_expiry_hours);
            let terminal: Vec<(u64, u64)> = engine.jobs.iter()
                .filter(|j| matches!(j.state, ChannelState::Complete | ChannelState::Failed))
                .map(|j| (j.id, j.created_secs)).collect();
            let used = engine.store_usage.get(*name).copied().unwrap_or(0.0);
            let critical = storage::disk_state(used, engine.settings.warn_pct, engine.settings.critical_pct) == storage::DiskState::Critical;
            let candidates = storage::select_cleanup_jobs(
                &terminal, now_secs, effective, store.policy.purge_policy, critical,
                store.policy.cleanup_batch_limit as usize,
            );
            (200, json!({
                "ok": true,
                "name": name,
                "store": view,
                "now_secs": now_secs,
                "expiry": {
                    "global_job_expiry_hours": engine.settings.job_expiry_hours,
                    "policy_job_expiry_hours": store.policy.job_expiry_hours,
                    "effective_expiry_hours": effective,
                    "expiry_age_secs": storage::expiry_age_secs(effective),
                },
                "cleanup_preview": {
                    "eligible": candidates.iter().map(|c| json!({
                        "job_id": c.job_id, "created_secs": c.created_secs, "expired": c.expired,
                    })).collect::<Vec<_>>(),
                    "eligible_count": candidates.len(),
                    "expired_count": candidates.iter().filter(|c| c.expired).count(),
                    "pressure_count": candidates.iter().filter(|c| !c.expired).count(),
                },
                "cleanup": engine.store_cleanup.get(*name).cloned().unwrap_or_default().to_json(),
                "limits": store_cleanup_defaults_json(),
                "thresholds": engine.settings.thresholds_json(),
            }))
        }
        ("GET", ["api", "stores", name, "status"]) => {
            let Some(store) = engine.store(name).cloned() else {
                return (404, json!({"error": "live store not found"}));
            };
            let now_secs = now_epoch_secs();
            let view = store_detail_json(engine, &store, now_secs);
            (200, json!({
                "ok": true,
                "name": name,
                "store": view,
                "now_secs": now_secs,
                "stats": engine.store_cleanup.get(*name).cloned().unwrap_or_default().to_json(),
                "limits": store_cleanup_defaults_json(),
            }))
        }
        ("PUT", ["api", "stores", name]) => {
            let Some(existing) = engine.store(name).cloned() else {
                return (404, json!({"error": "live store not found"}));
            };
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let updated = match LiveStore::apply_patch(&existing, &v) {
                Ok(s) => s,
                Err(e) => return (400, json!({"error": e})),
            };
            if let Some(slot) = engine.stores.iter_mut().find(|s| s.name == existing.name) {
                *slot = updated;
            }
            let view = store_detail_json(engine, engine.store(name).unwrap(), now_epoch_secs());
            (200, json!({"ok": true, "store": view}))
        }
        ("POST", ["api", "stores", name, "cleanup"]) => {
            let Some(store) = engine.store(name).cloned() else {
                return (404, json!({"error": "live store not found"}));
            };
            let (now_secs, ov) = match parse_cleanup_request(body) {
                Ok(x) => x,
                Err(e) => return e,
            };
            match engine.run_store_cleanup(name, "manual", now_secs, &ov) {
                Ok(mut out) => {
                    out["store"] = store_detail_json(engine, &store, now_secs);
                    (200, out)
                }
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("GET", ["api", "stores", name, "cleanup"]) => {
            if engine.store(name).is_none() {
                return (404, json!({"error": "live store not found"}));
            }
            let stats = engine.store_cleanup.get(*name).cloned().unwrap_or_default();
            (200, json!({
                "ok": true,
                "name": name,
                "stats": stats.to_json(),
                "defaults": {
                    "cleanup_batch_limit": storage::DEFAULT_CLEANUP_BATCH_LIMIT,
                    "max_cleanup_batch_limit": storage::MAX_CLEANUP_BATCH_LIMIT,
                    "max_store_expiry_hours": storage::MAX_STORE_EXPIRY_HOURS,
                    "max_cleanup_history": storage::MAX_CLEANUP_HISTORY,
                },
                "limits": store_cleanup_defaults_json(),
            }))
        }
        ("DELETE", ["api", "stores", name]) => {
            if let Some(pos) = engine.stores.iter().position(|s| s.name == *name) {
                let removed = engine.stores.remove(pos);
                engine.store_usage.remove(&removed.name);
                engine.store_cleanup.remove(&removed.name);
                (200, json!({"ok": true, "deleted": removed.name}))
            } else {
                (404, json!({"error": "live store not found"}))
            }
        }
        ("POST", ["api", "stores", name, "usage"]) => {
            if engine.store(name).is_none() {
                return (404, json!({"error": "live store not found"}));
            }
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "usage body must be a JSON object"}));
            };
            let used_pct = match o.get("used_pct") {
                Some(x) => match x.as_f64().map(storage::validate_used_pct) {
                    Some(Ok(u)) => u,
                    Some(Err(e)) => return (400, json!({"error": e})),
                    None => return (400, json!({"error": "used_pct must be a number between 0 and 100"})),
                },
                None => return (400, json!({"error": "used_pct is required"})),
            };
            let warn = engine.settings.warn_pct;
            let critical = engine.settings.critical_pct;
            let state = storage::disk_state(used_pct, warn, critical).as_str();
            engine.store_usage.insert(name.to_string(), used_pct);
            (200, json!({
                "ok": true,
                "name": name,
                "used_pct": used_pct,
                "state": state,
                "disk_state": state,
                "thresholds": engine.settings.thresholds_json(),
            }))
        }
        ("DELETE", ["api", "stores"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(name) = v.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
                return (400, json!({"error": "store name is required"}));
            };
            if let Some(pos) = engine.stores.iter().position(|s| s.name == name) {
                let removed = engine.stores.remove(pos);
                engine.store_usage.remove(&removed.name);
                engine.store_cleanup.remove(&removed.name);
                (200, json!({"ok": true, "deleted": removed.name}))
            } else {
                (404, json!({"error": "live store not found"}))
            }
        }

        // ---------------- Triggers (persisted definitions + deterministic evaluation) ----------------
        ("GET", ["api", "triggers"]) => {
            let list: Vec<Value> = engine.triggers.iter().map(|t| triggers::trigger_view(engine, t)).collect();
            (200, json!({
                "triggers": list,
                "count": engine.triggers.len(),
                "summary": trigger_summary_json(engine),
                "defaults": triggers::kind_defaults_json(),
                "limits": triggers::kind_defaults_json()["limits"],
                "channels": engine.channels.iter().map(|c| json!({
                    "id": c.id, "name": c.name, "state": c.state.as_str(), "trigger": c.trigger.as_str(),
                })).collect::<Vec<_>>(),
            }))
        }
        ("GET", ["api", "triggers", "metrics"]) => {
            let per_trigger: Vec<Value> = engine.triggers.iter().map(|t| json!({
                "id": t.id, "name": t.name, "kind": t.kind.as_str(), "enabled": t.enabled,
                "metrics": t.metrics.to_json(),
            })).collect();
            (200, json!({
                "ok": true,
                "summary": trigger_summary_json(engine),
                "triggers": per_trigger,
            }))
        }
        ("POST", ["api", "triggers"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let now_secs = now_epoch_secs();
            let mut trigger = match CaptureTrigger::parse_new(&v, now_secs) {
                Ok(t) => t,
                Err(e) => return (400, json!({"error": e})),
            };
            if engine.channel(trigger.channel_id).is_none() {
                return (400, json!({"error": format!("channel {} does not exist", trigger.channel_id)}));
            }
            if engine.triggers.len() >= triggers::MAX_TRIGGERS {
                return (409, json!({"error": format!("trigger limit reached ({})", triggers::MAX_TRIGGERS)}));
            }
            if let Err(e) = triggers::check_trigger_conflicts(&engine.triggers, &trigger) {
                return (409, json!({"error": e}));
            }
            let id = engine.alloc_trigger_id();
            trigger.id = id;
            let view = triggers::trigger_view(engine, &trigger);
            engine.triggers.push(trigger);
            engine.trigger_dai.remove(&id);
            (201, json!({"ok": true, "id": id, "trigger": view}))
        }
        ("GET", ["api", "triggers", id]) => {
            let Ok(tid) = id.parse::<u32>() else { return (400, json!({"error": "bad trigger id"})); };
            let Some(t) = engine.triggers.iter().find(|t| t.id == tid) else {
                return (404, json!({"error": "trigger not found"}));
            };
            (200, json!({"ok": true, "trigger": triggers::trigger_view(engine, t)}))
        }
        ("PUT", ["api", "triggers", id]) => {
            let Ok(tid) = id.parse::<u32>() else { return (400, json!({"error": "bad trigger id"})); };
            let Some(existing) = engine.triggers.iter().find(|t| t.id == tid).cloned() else {
                return (404, json!({"error": "trigger not found"}));
            };
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let updated = match CaptureTrigger::apply_patch(&existing, &v, now_epoch_secs()) {
                Ok(t) => t,
                Err(e) => return (400, json!({"error": e})),
            };
            if engine.channel(updated.channel_id).is_none() {
                return (400, json!({"error": format!("channel {} does not exist", updated.channel_id)}));
            }
            if let Err(e) = triggers::check_trigger_conflicts(&engine.triggers, &updated) {
                return (409, json!({"error": e}));
            }
            if let Some(slot) = engine.triggers.iter_mut().find(|t| t.id == tid) {
                *slot = updated;
            }
            // Definition changed: reset runtime DAI arming state for this trigger.
            engine.trigger_dai.remove(&tid);
            let view = triggers::trigger_view(engine, engine.triggers.iter().find(|t| t.id == tid).unwrap());
            (200, json!({"ok": true, "trigger": view}))
        }
        ("POST", ["api", "triggers", id, "enable"]) => {
            let Ok(tid) = id.parse::<u32>() else { return (400, json!({"error": "bad trigger id"})); };
            let Some(existing) = engine.triggers.iter().find(|t| t.id == tid).cloned() else {
                return (404, json!({"error": "trigger not found"}));
            };
            if !existing.enabled && engine.channel(existing.channel_id).is_none() {
                return (409, json!({"error": format!("channel {} does not exist", existing.channel_id)}));
            }
            if let Some(slot) = engine.triggers.iter_mut().find(|t| t.id == tid) {
                slot.enabled = true;
            }
            engine.trigger_dai.remove(&tid);
            let view = triggers::trigger_view(engine, engine.triggers.iter().find(|t| t.id == tid).unwrap());
            (200, json!({"ok": true, "trigger": view}))
        }
        ("POST", ["api", "triggers", id, "disable"]) => {
            let Ok(tid) = id.parse::<u32>() else { return (400, json!({"error": "bad trigger id"})); };
            if !engine.triggers.iter().any(|t| t.id == tid) {
                return (404, json!({"error": "trigger not found"}));
            }
            if let Some(slot) = engine.triggers.iter_mut().find(|t| t.id == tid) {
                slot.enabled = false;
            }
            engine.trigger_dai.remove(&tid);
            let view = triggers::trigger_view(engine, engine.triggers.iter().find(|t| t.id == tid).unwrap());
            (200, json!({"ok": true, "trigger": view}))
        }
        ("DELETE", ["api", "triggers", id]) => {
            let Ok(tid) = id.parse::<u32>() else { return (400, json!({"error": "bad trigger id"})); };
            let Some(pos) = engine.triggers.iter().position(|t| t.id == tid) else {
                return (404, json!({"error": "trigger not found"}));
            };
            let removed = engine.triggers.remove(pos);
            engine.trigger_dai.remove(&tid);
            (200, json!({"ok": true, "deleted": removed.id, "name": removed.name}))
        }
        ("POST", ["api", "triggers", id, "test"]) => {
            let Ok(tid) = id.parse::<u32>() else { return (400, json!({"error": "bad trigger id"})); };
            if !engine.triggers.iter().any(|t| t.id == tid) {
                return (404, json!({"error": "trigger not found"}));
            }
            let v = if body.trim().is_empty() {
                json!({})
            } else {
                match json_body(body) { Ok(v) => v, Err(e) => return e }
            };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "trigger test body must be a JSON object"}));
            };
            let apply = match o.get("apply") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return (400, json!({"error": "apply must be a boolean"})),
            };
            let now_secs = match o.get("now_secs") {
                None | Some(Value::Null) => now_epoch_secs(),
                Some(x) => match x.as_u64() {
                    Some(n) => n,
                    None => return (400, json!({"error": "now_secs must be a non-negative integer"})),
                },
            };
            match triggers::evaluate(engine, tid, &v, apply, now_secs) {
                Ok(out) => (200, out),
                Err((status, msg)) => (status, json!({"error": msg})),
            }
        }

        // ---------------- Group Portal groups store ----------------
        ("GET", ["api", "groups"]) => {
            let list: Vec<Value> = engine.groups.iter().map(Group::to_json).collect();
            (200, json!({"groups": list, "count": engine.groups.len(), "roles": groups::GROUP_ROLES}))
        }
        ("POST", ["api", "groups"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let mut group = match groups::parse_group(&v, 0) {
                Ok(g) => g,
                Err(e) => return (400, json!({"error": e})),
            };
            if engine.groups.iter().any(|g| g.name == group.name) {
                return (409, json!({"error": format!("group name '{}' already exists", group.name)}));
            }
            let id = engine.alloc_group_id();
            group.id = id;
            let out = group.to_json();
            engine.groups.push(group);
            (201, json!({"ok": true, "id": id, "group": out}))
        }
        ("GET", ["api", "groups", "export"]) => {
            let list: Vec<Value> = engine.groups.iter().map(Group::to_json).collect();
            let count = list.len();
            (200, json!({
                "version": 1,
                "count": count,
                "groups": list,
            }))
        }
        ("POST", ["api", "groups", "import"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "import body must be a JSON object"}));
            };
            let replace = match o.get("mode") {
                None | Some(Value::Null) => false,
                Some(Value::String(s)) if s == "merge" => false,
                Some(Value::String(s)) if s == "replace" => true,
                Some(_) => return (400, json!({"error": "mode must be 'merge' or 'replace'"})),
            };
            let Some(items) = o.get("groups").and_then(Value::as_array) else {
                return (400, json!({"error": "groups must be an array"}));
            };
            let mut parsed = Vec::new();
            let mut names: Vec<String> = Vec::new();
            for (i, item) in items.iter().enumerate() {
                let g = match groups::parse_group(item, 0) {
                    Ok(g) => g,
                    Err(e) => return (400, json!({"error": format!("group[{}]: {e}", i)})),
                };
                if names.contains(&g.name) {
                    return (400, json!({"error": format!("group[{}]: duplicate group name '{}' in import", i, g.name)}));
                }
                names.push(g.name.clone());
                parsed.push(g);
            }
            if replace {
                engine.groups.clear();
                engine.console.group_probes.clear();
            }
            let mut added = 0usize;
            let mut updated = 0usize;
            for mut g in parsed {
                if let Some(pos) = engine.groups.iter().position(|x| x.name == g.name) {
                    g.id = engine.groups[pos].id;
                    engine.groups[pos] = g;
                    updated += 1;
                } else {
                    g.id = engine.alloc_group_id();
                    engine.groups.push(g);
                    added += 1;
                }
            }
            let list: Vec<Value> = engine.groups.iter().map(Group::to_json).collect();
            (200, json!({
                "ok": true, "imported": added + updated, "added": added, "updated": updated,
                "count": list.len(), "groups": list,
            }))
        }
        ("GET", ["api", "groups", key]) => {
            let Some(pos) = group_by_key(engine, key) else {
                return (404, json!({"error": "group not found"}));
            };
            (200, group_detail_json(engine, &engine.groups[pos]))
        }
        ("POST", ["api", "groups", key, "probe"]) => {
            let Some(pos) = group_by_key(engine, key) else {
                return (404, json!({"error": "group not found"}));
            };
            let mut timeout_ms = 600u64;
            let mut mode_override: Option<String> = None;
            let mut interval_override: Option<u32> = None;
            if !body.trim().is_empty() {
                let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
                let Some(o) = v.as_object() else {
                    return (400, json!({"error": "probe body must be a JSON object"}));
                };
                for key in o.keys() {
                    if !["timeout_ms", "mode", "poll_interval_secs", "probe_interval_secs"].contains(&key.as_str()) {
                        return (400, json!({"error": format!("unknown probe field '{key}'")}));
                    }
                }
                if let Some(x) = o.get("timeout_ms") {
                    if !x.is_null() {
                        match x.as_u64() {
                            Some(n) if (50..=2000).contains(&n) => timeout_ms = n,
                            _ => return (400, json!({"error": "timeout_ms must be an integer 50..=2000"})),
                        }
                    }
                }
                if let Some(x) = o.get("mode") {
                    if !x.is_null() {
                        let raw = match x.as_str() {
                            Some(s) => s,
                            None => return (400, json!({"error": "mode must be a string (auto, tcp, http or websocket)"})),
                        };
                        match console::normalize_probe_mode(raw) {
                            Some(m) => mode_override = Some(m),
                            None => return (400, json!({"error": "mode must be auto, tcp, http or websocket"})),
                        }
                    }
                }
                if let Some(x) = o.get("poll_interval_secs").or_else(|| o.get("probe_interval_secs")) {
                    if !x.is_null() {
                        match x.as_u64() {
                            Some(0) => interval_override = Some(0),
                            Some(n) if (5..=3600).contains(&n) => interval_override = Some(n as u32),
                            _ => return (400, json!({"error": "poll_interval_secs must be 0 (disabled) or 5..=3600"})),
                        }
                    }
                }
            }
            let mut group = engine.groups[pos].clone();
            if let Some(m) = mode_override {
                group.probe_mode = m;
            }
            if let Some(i) = interval_override {
                group.probe_interval_secs = i;
            }
            engine.groups[pos] = group.clone();
            let probe = console::probe_group_peer_mode(&group.address, group.port, timeout_ms, &group.probe_mode);
            engine.console.group_probes.insert(group.id, probe.clone());
            let detail = group_detail_json(engine, &group);
            (200, json!({
                "ok": true,
                "group_id": group.id,
                "probe": probe.to_json(),
                "group": detail["group"],
                "details": detail["details"],
            }))
        }
        ("POST", ["api", "groups", key, "users"]) => group_user_route(engine, "POST", key, None, body),
        ("PUT", ["api", "groups", key, "users", uname]) => group_user_route(engine, "PUT", key, Some(uname), body),
        ("DELETE", ["api", "groups", key, "users", uname]) => group_user_route(engine, "DELETE", key, Some(uname), body),
        ("PUT", ["api", "groups", key]) => {
            let Some(pos) = engine.groups.iter().position(|g| group_key_matches(g, key)) else {
                return (404, json!({"error": "group not found"}));
            };
            let existing = engine.groups[pos].clone();
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "group must be a JSON object"}));
            };
            let mut merged = existing.to_json();
            if let Some(m) = merged.as_object_mut() {
                for field in [
                    "name", "address", "port", "users", "extra_servers", "inactive_specifications",
                    "probe_mode", "probe_interval_secs",
                ] {
                    if let Some(value) = o.get(field) {
                        m.insert(field.to_string(), value.clone());
                    }
                }
                if let Some(value) = o.get("poll_interval_secs") {
                    m.insert("probe_interval_secs".to_string(), value.clone());
                }
            }
            let updated = match groups::parse_group(&merged, existing.id) {
                Ok(g) => g,
                Err(e) => return (400, json!({"error": e})),
            };
            if engine.groups.iter().any(|g| g.id != existing.id && g.name == updated.name) {
                return (409, json!({"error": format!("group name '{}' already exists", updated.name)}));
            }
            let out = updated.to_json();
            if updated.address != existing.address || updated.port != existing.port {
                engine.console.group_probes.remove(&existing.id);
            }
            engine.groups[pos] = updated;
            (200, json!({"ok": true, "id": existing.id, "group": out}))
        }
        ("DELETE", ["api", "groups", key]) => {
            let Some(pos) = engine.groups.iter().position(|g| group_key_matches(g, key)) else {
                return (404, json!({"error": "group not found"}));
            };
            let removed = engine.groups.remove(pos);
            engine.console.group_probes.remove(&removed.id);
            (200, json!({"ok": true, "deleted": removed.id, "name": removed.name}))
        }
        ("DELETE", ["api", "groups"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let key = match (v.get("id"), v.get("name")) {
                (Some(id), _) if id.is_u64() => id.as_u64().map(|n| n.to_string()),
                (_, Some(Value::String(s))) if !s.trim().is_empty() => Some(s.trim().to_string()),
                _ => None,
            };
            let Some(key) = key else {
                return (400, json!({"error": "group id or name is required"}));
            };
            let Some(pos) = engine.groups.iter().position(|g| group_key_matches(g, &key)) else {
                return (404, json!({"error": "group not found"}));
            };
            let removed = engine.groups.remove(pos);
            engine.console.group_probes.remove(&removed.id);
            (200, json!({"ok": true, "deleted": removed.id, "name": removed.name}))
        }

        // ---------------- Console settings ----------------
        ("GET", ["api", "settings"]) => {
            let mut out = engine.settings.to_json();
            if let Some(o) = out.as_object_mut() {
                o.insert("defaults".into(), json!({
                    "live_stream_url": settings::DEFAULT_LIVE_STREAM_URL,
                    "thresholds": {
                        "warn_pct": storage::DEFAULT_WARN_PCT,
                        "critical_pct": storage::DEFAULT_CRITICAL_PCT,
                        "job_expiry_hours": storage::DEFAULT_JOB_EXPIRY_HOURS,
                    },
                    "preferences": settings::Preferences::default().to_json(),
                    "notifications": settings::NotificationSettings::default().to_json(),
                    "network": settings::NetworkSettings::default().to_json(),
                }));
            }
            (200, out)
        }
        ("POST", ["api", "settings"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            match engine.settings.apply_patch(&v) {
                Ok(()) => {
                    let mut out = engine.settings.to_json();
                    if let Some(o) = out.as_object_mut() {
                        o.insert("ok".into(), json!(true));
                    }
                    (200, out)
                }
                Err(e) => (400, json!({"error": e})),
            }
        }

        // ---------------- Output configuration templates ----------------
        ("GET", ["api", "output-templates"]) => {
            let list: Vec<Value> = engine.console.output_templates.iter().map(|t| t.to_json()).collect();
            let count = list.len();
            (200, json!({"templates": list, "count": count}))
        }
        ("POST", ["api", "output-templates"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            match engine.console.add_output_template(&v) {
                Ok(t) => (201, json!({"ok": true, "id": t.id, "template": t.to_json()})),
                Err(e) if e.contains("already exists") => (409, json!({"error": e})),
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("POST", ["api", "output-templates", "from-workflow", id]) => {
            let Ok(wid) = id.parse::<u32>() else { return (400, json!({"error": "bad workflow id"})); };
            let Some(wf_src) = engine.workflow(wid).cloned() else {
                return (404, json!({"error": "workflow not found"}));
            };
            let clear_legacy = if body.trim().is_empty() {
                true
            } else {
                let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
                let Some(o) = v.as_object() else {
                    return (400, json!({"error": "convert body must be a JSON object"}));
                };
                match o.get("clear_legacy") {
                    None | Some(Value::Null) => true,
                    Some(Value::Bool(b)) => *b,
                    Some(_) => return (400, json!({"error": "clear_legacy must be a boolean"})),
                }
            };
            let mut trial = engine.console.clone();
            let mut created: Vec<Value> = Vec::new();
            let mut existing: Vec<Value> = Vec::new();
            let mut name_to_id: BTreeMap<String, u32> = BTreeMap::new();
            let mut all_ids: Vec<u32> = Vec::new();
            for cfg in &wf_src.output_configurations {
                let key = cfg.name.to_ascii_lowercase();
                let tid = if let Some(t) = trial.output_templates.iter().find(|t| t.name.eq_ignore_ascii_case(&cfg.name)) {
                    existing.push(t.to_json());
                    t.id
                } else {
                    let body = json!({
                        "name": cfg.name,
                        "container": cfg.container,
                        "video_codec": cfg.video_codec,
                        "audio_codec": cfg.audio_codec,
                    });
                    match trial.add_output_template(&body) {
                        Ok(t) => {
                            created.push(t.to_json());
                            t.id
                        }
                        Err(e) => return (400, json!({"error": format!("legacy configuration '{}': {e}", cfg.name)})),
                    }
                };
                name_to_id.insert(key, tid);
                if !all_ids.contains(&tid) {
                    all_ids.push(tid);
                }
            }
            let mut wf = wf_src;
            let mut linked_outputs: Vec<String> = Vec::new();
            for out in wf.outputs.iter_mut() {
                if out.template_id.is_none() && !out.config_name.trim().is_empty() {
                    if let Some(tid) = name_to_id.get(&out.config_name.trim().to_ascii_lowercase()) {
                        out.template_id = Some(*tid);
                        linked_outputs.push(out.name.clone());
                    }
                }
            }
            let had_legacy = !wf.output_configurations.is_empty();
            if clear_legacy {
                wf.output_configurations.clear();
            }
            engine.console = trial;
            if let Some(slot) = engine.workflows.iter_mut().find(|w| w.id == wid) {
                *slot = wf.clone();
            }
            let templates: Vec<Value> = engine.console.output_templates.iter().map(|t| t.to_json()).collect();
            (200, json!({
                "ok": true,
                "workflow_id": wid,
                "created": created,
                "existing": existing,
                "template_ids": all_ids,
                "linked_outputs": linked_outputs,
                "had_legacy_configurations": had_legacy,
                "output_configurations_cleared": clear_legacy && had_legacy,
                "workflow": wf.to_json(),
                "templates": templates,
                "template_count": templates.len(),
            }))
        }
        ("GET", ["api", "output-templates", id]) => {
            let Ok(tid) = id.parse::<u32>() else { return (400, json!({"error": "bad output template id"})); };
            match engine.console.output_template(tid) {
                Some(t) => (200, t.to_json()),
                None => (404, json!({"error": "output template not found"})),
            }
        }
        ("PUT", ["api", "output-templates", id]) => {
            let Ok(tid) = id.parse::<u32>() else { return (400, json!({"error": "bad output template id"})); };
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            match engine.console.update_output_template(tid, &v) {
                Ok(t) => (200, json!({"ok": true, "id": t.id, "template": t.to_json()})),
                Err(e) if e.contains("not found") => (404, json!({"error": e})),
                Err(e) if e.contains("already exists") => (409, json!({"error": e})),
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("DELETE", ["api", "output-templates", id]) => {
            let Ok(tid) = id.parse::<u32>() else { return (400, json!({"error": "bad output template id"})); };
            if engine.console.output_template(tid).is_none() {
                return (404, json!({"error": "output template not found"}));
            }
            let mut refs: Vec<String> = Vec::new();
            for wf in &engine.workflows {
                if wf.output_template_id == Some(tid) {
                    refs.push(format!("workflow #{} '{}' output_template_id", wf.id, wf.name));
                }
                for o in &wf.outputs {
                    if o.template_id == Some(tid) {
                        refs.push(format!("workflow #{} '{}' output '{}' template_id", wf.id, wf.name, o.name));
                    }
                }
            }
            if !refs.is_empty() {
                return (409, json!({
                    "error": format!("output template {tid} is referenced by {}", refs.join(", ")),
                    "referenced_by": refs,
                }));
            }
            match engine.console.delete_output_template(tid) {
                Some(t) => (200, json!({"ok": true, "deleted": tid, "name": t.name})),
                None => (404, json!({"error": "output template not found"})),
            }
        }

        // ---------------- Filename pattern tokens / preview ----------------
        ("GET", ["api", "filename", "tokens"]) => (200, spec::filename_tokens_json()),
        ("POST", ["api", "filename", "preview"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "preview body must be a JSON object"}));
            };
            let pattern = match o.get("pattern").or_else(|| o.get("template")) {
                Some(Value::String(s)) => s.clone(),
                Some(_) => return (400, json!({"error": "pattern must be a string"})),
                None => return (400, json!({"error": "pattern is required"})),
            };
            let read_name = |key: &str, default: &str| -> Result<String, String> {
                match o.get(key) {
                    None | Some(Value::Null) => Ok(default.to_string()),
                    Some(Value::String(s)) => {
                        let t = s.trim();
                        if t.is_empty() { return Ok(default.to_string()); }
                        if t.chars().count() > 200 || t.chars().any(|c| c.is_control()) {
                            return Err(format!("{key} must be at most 200 characters without control characters"));
                        }
                        Ok(t.to_string())
                    }
                    Some(_) => Err(format!("{key} must be a string")),
                }
            };
            let base_name = match read_name("base_name", "Base Name") { Ok(v) => v, Err(e) => return (400, json!({"error": e})) };
            let workflow_name = match read_name("workflow_name", "Workflow Name") { Ok(v) => v, Err(e) => return (400, json!({"error": e})) };
            let source_name = match read_name("source_name", "Source Name") { Ok(v) => v, Err(e) => return (400, json!({"error": e})) };
            let mut variables: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
            match o.get("variables") {
                None | Some(Value::Null) => {}
                Some(Value::Object(map)) => {
                    if map.len() > 64 {
                        return (400, json!({"error": "variables accepts at most 64 entries"}));
                    }
                    for (k, val) in map {
                        let Some(s) = val.as_str() else {
                            return (400, json!({"error": format!("variables.{k} must be a string")}));
                        };
                        variables.insert(k.clone(), s.to_string());
                    }
                }
                Some(_) => return (400, json!({"error": "variables must be a JSON object of strings"})),
            }
            let epoch_ms = match o.get("epoch_ms") {
                None | Some(Value::Null) => (crate::workflow::unix_now_secs() * 1000.0).max(0.0) as u64,
                Some(x) => match x.as_u64() {
                    Some(n) => n,
                    None => return (400, json!({"error": "epoch_ms must be a non-negative integer"})),
                },
            };
            match spec::render_filename_pattern(&pattern, &base_name, &workflow_name, &source_name, &variables, epoch_ms) {
                Ok(filename) => (200, json!({
                    "ok": true, "pattern": pattern, "filename": filename,
                    "base_name": base_name, "workflow_name": workflow_name, "source_name": source_name,
                    "variables": variables, "epoch_ms": epoch_ms,
                })),
                Err(e) => (400, json!({"error": e})),
            }
        }

        // ---------------- Resource notifications ----------------
        ("GET", ["api", "notifications", "status"]) => {
            (200, engine.console.resource_status(&engine.settings))
        }
        ("POST", ["api", "resources", "report"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            match engine.console.record_resource_report(&v, crate::workflow::unix_now_secs()) {
                Ok(()) => (200, json!({
                    "ok": true,
                    "status": engine.console.resource_status(&engine.settings),
                })),
                Err(e) => (400, json!({"error": e})),
            }
        }

        // ---------------- Derived channel groups ----------------
        ("GET", ["api", "channel-groups"]) => {
            let list: Vec<Value> = engine.channel_groups().iter().map(|g| g.to_json()).collect();
            (200, json!({"groups": list}))
        }

        ("GET", ["api", "schedule-info"]) => (200, json!({
            "recurring_default_port": crate::schedule::RECURRING_DEFAULT_PORT,
            "web_service_default_port": crate::schedule::WEB_SERVICE_DEFAULT_PORT,
            "reserved_web_service_ports": crate::schedule::RESERVED_WEB_SERVICE_PORTS,
            "caldav_min_minutes": crate::schedule::CALDAV_MIN_MINUTES,
            "caldav_max_minutes": crate::schedule::CALDAV_MAX_MINUTES,
            "caldav_queue_window_hours": crate::schedule::CALDAV_QUEUE_WINDOW_HOURS,
            "segment_minutes_min": crate::rules::RECURRING_MIN_MINUTES,
            "segment_minutes_max": crate::rules::RECURRING_MAX_MINUTES,
            "web_service_queue_limit": crate::mimir::MAX_WEB_SERVICE_QUEUE,
        })),
        ("POST", ["api", "schedule", "plan"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "plan body must be a JSON object"}));
            };
            let read_time = |key: &str| -> Result<f64, String> {
                match o.get(key) {
                    Some(x) => match x.as_f64() {
                        Some(n) if n.is_finite() && n >= 0.0 => Ok(n),
                        _ => Err(format!("{key} must be a non-negative finite number")),
                    },
                    None => Err(format!("{key} is required")),
                }
            };
            let now_secs = match read_time("now_secs") { Ok(n) => n, Err(e) => return (400, json!({"error": e})) };
            let start_secs = match read_time("start_secs") { Ok(n) => n, Err(e) => return (400, json!({"error": e})) };
            let duration_secs = match o.get("duration_secs").map(Value::as_u64) {
                Some(Some(n)) => n,
                Some(None) => return (400, json!({"error": "duration_secs must be a non-negative integer"})),
                None => return (400, json!({"error": "duration_secs is required"})),
            };
            let segment_minutes = match opt_u64(o, "segment_minutes") {
                Ok(None) => None,
                Ok(Some(n)) => match u32::try_from(n) {
                    Ok(x) => Some(x),
                    Err(_) => return (400, json!({"error": "segment_minutes is out of range"})),
                },
                Err(e) => return (400, json!({"error": e})),
            };
            let event_start_secs = match opt_u64(o, "event_start_secs") {
                Ok(n) => n,
                Err(e) => return (400, json!({"error": e})),
            };
            let caldav_minutes = match opt_u64(o, "caldav_minutes") {
                Ok(None) => None,
                Ok(Some(n)) => match u32::try_from(n) {
                    Ok(x) => Some(x),
                    Err(_) => return (400, json!({"error": "caldav_minutes is out of range"})),
                },
                Err(e) => return (400, json!({"error": e})),
            };
            let window = schedule::plan_window(now_secs, start_secs, duration_secs);
            let window_json = schedule::window_to_json(&window);
            let recurring = segment_minutes.map(|m| schedule::recurring_segment_count(duration_secs, m));
            let caldav_allows = event_start_secs.map(|ev| schedule::caldav_queue_allows(ev, now_secs.floor() as u64));
            let caldav_valid = caldav_minutes.map(schedule::valid_caldav_duration);
            (200, json!({
                "window": window_json,
                "startOffsetSecs": window.start_offset_secs,
                "durationSecs": window.duration_secs,
                "nextDay": window.next_day,
                "recurring_segment_count": recurring,
                "caldav_queue_allows": caldav_allows,
                "valid_caldav_duration": caldav_valid,
                "caldav_duration_valid": caldav_valid,
            }))
        }
        ("POST", ["api", "schedule", "tick"]) => {
            let now_secs = if body.trim().is_empty() {
                crate::workflow::unix_now_secs()
            } else {
                match serde_json::from_str::<Value>(body) {
                    Ok(v) => match v.as_object() {
                        Some(o) => match o.get("now_secs") {
                            None | Some(Value::Null) => crate::workflow::unix_now_secs(),
                            Some(x) => match x.as_f64() {
                                Some(n) if n.is_finite() && n >= 0.0 => n,
                                _ => return (400, json!({"error": "now_secs must be a non-negative number"})),
                            },
                        },
                        None => return (400, json!({"error": "tick body must be a JSON object"})),
                    },
                    Err(e) => return (400, json!({"error": format!("invalid JSON: {e}")})),
                }
            };
            let started = engine.tick_time(now_secs);
            let workers = spawn_ingest_for_started_jobs(engine, &started);
            let now_u64 = now_secs.max(0.0).floor() as u64;
            let fired_triggers = triggers::tick_recurring_triggers(engine, now_u64);
            let store_cleanups = engine.run_auto_store_cleanups(now_u64);
            let now_json = if now_secs.fract() == 0.0 && now_secs <= u64::MAX as f64 {
                json!(now_secs as u64)
            } else {
                json!(now_secs)
            };
            let mut out = json!({"started": started, "now_secs": now_json});
            if !workers.is_empty() {
                out["ingest"] = json!(workers);
            }
            if !fired_triggers.is_empty() {
                out["triggers"] = json!(fired_triggers);
            }
            if !store_cleanups.is_empty() {
                out["store_cleanup"] = json!(store_cleanups);
            }
            (200, out)
        }
        ("GET", ["api", "sources"]) => {
            let list: Vec<Value> = engine.channels.iter().map(|c| json!({
                "channel_id": c.id, "name": c.source, "workflow": c.name,
                "trigger": c.trigger.as_str(), "state": c.state.as_str()
            })).collect();
            (200, json!({"sources": list}))
        }
        ("GET", ["api", "channels"]) => {
            let list: Vec<Value> = engine.channels.iter().map(|c| channel_json(engine, c)).collect();
            (200, json!({"channels": list}))
        }
        ("POST", ["api", "channels"]) => {
            if body.trim().is_empty() { return (400, json!({"error": "request body is empty"})); }
            let v: Value = match serde_json::from_str(body) {
                Ok(v) => v,
                Err(e) => return (400, json!({"error": format!("invalid JSON: {e}")})),
            };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "channel must be a JSON object"}));
            };
            let name = o.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
            if let Err(e) = rules::validate_workflow_name(&name) {
                return (400, json!({"error": e}));
            }
            let source = o.get("source").and_then(Value::as_str).unwrap_or("").trim().to_string();
            if let Err(e) = rules::validate_source_name(&source) {
                return (400, json!({"error": e}));
            }
            let Some(trigger_str) = o.get("trigger").and_then(Value::as_str) else {
                return (400, json!({"error": "trigger must be one of Manual, DAI, RecurringSegment, CalDav, WebService"}));
            };
            let Some(trigger) = spec::parse_trigger_kind(trigger_str) else {
                return (400, json!({"error": format!("unknown trigger kind '{trigger_str}'")}));
            };
            let segment_minutes = match o.get("segment_minutes") {
                None | Some(Value::Null) => 0u32,
                Some(m) => match m.as_u64().and_then(|n| u32::try_from(n).ok()) {
                    Some(n) => n,
                    None => return (400, json!({"error": "segment_minutes must be a non-negative integer"})),
                },
            };
            if trigger == TriggerKind::RecurringSegment {
                if let Err(e) = rules::validate_recurring_segment(segment_minutes) {
                    return (400, json!({"error": e}));
                }
            } else if segment_minutes != 0 {
                return (400, json!({"error": "segment_minutes is only valid for RecurringSegment"}));
            }
            let capture_input = match parse_capture_string_field(o, "capture_input") {
                Ok(v) => v.unwrap_or(None),
                Err(e) => return (400, json!({"error": e})),
            };
            let capture_out = match parse_capture_string_field(o, "capture_out") {
                Ok(v) => v.unwrap_or(None),
                Err(e) => return (400, json!({"error": e})),
            };
            let capture_seconds = match parse_capture_seconds_field(o, "capture_seconds") {
                Ok(v) => v.unwrap_or(None),
                Err(e) => return (400, json!({"error": e})),
            };
            if engine.channels.iter().any(|c| c.name == name) {
                return (409, json!({"error": format!("channel name '{name}' already exists")}));
            }
            match engine.add_channel(&name, &source, trigger, segment_minutes) {
                Ok(id) => {
                    let _ = engine.set_channel_capture(id, Some(capture_input), Some(capture_out), Some(capture_seconds));
                    let channel = channel_json(engine, engine.channel(id).unwrap());
                    (201, json!({"ok": true, "id": id, "channel": channel}))
                }
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("GET", ["api", "channels", id]) => {
            let Ok(cid) = id.parse::<u32>() else { return (400, json!({"error": "bad channel id"})); };
            match engine.channel(cid) {
                Some(c) => (200, channel_json(engine, c)),
                None => (404, json!({"error": "channel not found"})),
            }
        }
        ("PUT", ["api", "channels", id]) => {
            let Ok(cid) = id.parse::<u32>() else { return (400, json!({"error": "bad channel id"})); };
            if engine.channel(cid).is_none() {
                return (404, json!({"error": "channel not found"}));
            }
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "channel update must be a JSON object"}));
            };
            let capture_input = match parse_capture_string_field(o, "capture_input") {
                Ok(v) => v,
                Err(e) => return (400, json!({"error": e})),
            };
            let capture_out = match parse_capture_string_field(o, "capture_out") {
                Ok(v) => v,
                Err(e) => return (400, json!({"error": e})),
            };
            let capture_seconds = match parse_capture_seconds_field(o, "capture_seconds") {
                Ok(v) => v,
                Err(e) => return (400, json!({"error": e})),
            };
            if capture_input.is_none() && capture_out.is_none() && capture_seconds.is_none() {
                return (400, json!({"error": "body must set at least one of capture_input, capture_out, capture_seconds"}));
            }
            if let Err(e) = engine.set_channel_capture(cid, capture_input, capture_out, capture_seconds) {
                return (404, json!({"error": e}));
            }
            let channel = channel_json(engine, engine.channel(cid).unwrap());
            (200, json!({"ok": true, "id": cid, "channel": channel}))
        }
        ("PUT", ["api", "channels", id, "options"]) => {
            let Ok(cid) = id.parse::<u32>() else { return (400, json!({"error": "bad channel id"})); };
            if engine.channel(cid).is_none() {
                return (404, json!({"error": "channel not found"}));
            }
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let mut next = engine.console.options(cid);
            if let Err(e) = next.apply_patch(&v) {
                return (400, json!({"error": e}));
            }
            engine.console.channel_options.insert(cid, next);
            let channel = channel_json(engine, engine.channel(cid).unwrap());
            (200, json!({
                "ok": true, "id": cid,
                "options": engine.console.options(cid).to_json(),
                "channel": channel,
            }))
        }
        ("GET", ["api", "channels", id, "preview"]) => {
            let Ok(cid) = id.parse::<u32>() else { return (400, json!({"error": "bad channel id"})); };
            if engine.channel(cid).is_none() {
                return (404, json!({"error": "channel not found"}));
            }
            let now = match query_param(query, "now") {
                None => crate::workflow::unix_now_secs(),
                Some(raw) => match raw.trim().parse::<f64>() {
                    Ok(n) if n.is_finite() && n >= 0.0 => n,
                    _ => return (400, json!({"error": "now must be a non-negative number"})),
                },
            };
            match channel_preview_json(engine, cid, now) {
                Some(v) => (200, v),
                None => (404, json!({"error": "channel not found"})),
            }
        }
        ("GET", ["api", "channels", id, "discontinuity"]) => {
            let Ok(cid) = id.parse::<u32>() else { return (400, json!({"error": "bad channel id"})); };
            channel_discontinuity(engine, "GET", cid, "")
        }
        ("POST", ["api", "channels", id, "discontinuity"]) => {
            let Ok(cid) = id.parse::<u32>() else { return (400, json!({"error": "bad channel id"})); };
            channel_discontinuity(engine, "POST", cid, body)
        }
        ("POST", ["api", "channels", "gang"]) => handle_channel_gang(engine, body),
        ("POST", ["api", "burn-in", "render"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "burn-in render body must be a JSON object"}));
            };
            let input = match o.get("input").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                Some(s) => PathBuf::from(s),
                None => return (400, json!({"error": "input is required"})),
            };
            let output = match o.get("output").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                Some(s) => PathBuf::from(s),
                None => {
                    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("capture");
                    let ext = input.extension().and_then(|s| s.to_str()).unwrap_or("mp4");
                    input.with_file_name(format!("{stem}_burnin.{ext}"))
                }
            };
            let settings = match o.get("burn_in") {
                Some(b) if !b.is_null() => match crate::spec::BurnInSettings::parse(b) {
                    Ok(s) => s,
                    Err(e) => return (400, json!({"error": e})),
                },
                _ => {
                    let wid = match o.get("workflow_id").or_else(|| o.get("workflow")) {
                        None | Some(Value::Null) => None,
                        Some(v) => match v.as_u64().and_then(|n| u32::try_from(n).ok()) {
                            Some(id) => Some(id),
                            None => return (400, json!({"error": "workflow_id must be a positive integer"})),
                        },
                    };
                    let Some(wid) = wid else {
                        return (400, json!({"error": "burn_in settings object or workflow_id is required"}));
                    };
                    match engine.workflow(wid) {
                        Some(w) => w.burn_in.clone(),
                        None => return (404, json!({"error": "workflow not found"})),
                    }
                }
            };
            let text = o.get("text").or_else(|| o.get("timecode")).and_then(Value::as_str).unwrap_or("00:00:00:00");
            let duration_secs = match o.get("duration_secs").or_else(|| o.get("duration")) {
                None | Some(Value::Null) => None,
                Some(v) => match v.as_f64() {
                    Some(d) if d.is_finite() => Some(d),
                    _ => return (400, json!({"error": "duration_secs must be a number"})),
                },
            };
            match crate::burn_in::render_timecode_burn_in(&input, &output, &settings, text, duration_secs) {
                Ok(report) => (200, report),
                Err(e) => {
                    let skipped = e.starts_with("burn-in unavailable") || e.starts_with("burn-in is disabled");
                    (400, json!({"ok": false, "applied": false, "skipped": skipped, "error": e}))
                }
            }
        }
        ("GET", ["api", "snmp"]) => {
            let source_oids: Vec<Value> = engine.channels.iter().map(|c| json!({
                "index": c.id,
                snmp::LIVE_SOURCE_NAME: c.source,
                snmp::LIVE_LOSS_OF_SIGNAL_STATE: snmp::los_value(false),
                snmp::LIVE_ENCODER_NAME: c.name,
                snmp::LIVE_ENCODER_FAILED_STATE: "false",
                snmp::LIVE_DISK_SPACE_STATE: snmp::DiskSpaceState::Low.as_str(),
                "channel_state": c.state.as_str(),
            })).collect();
            (200, json!({
                "kind": "snmp view",
                "enterprise": snmp::ENTERPRISE_BASE,
                "mib_root": snmp::MIB_ROOT,
                "scalars": {
                    snmp::LIVE_ST_CFG_MANUFACTURER: snmp::ENTERPRISE_BASE,
                    snmp::LIVE_ST_CFG_SERVER_NAME: "opencapture",
                },
                "sources": source_oids,
                "notifications": [
                    snmp::NOTIF_LOSS_OF_SIGNAL, snmp::NOTIF_ENCODER_FAILED, snmp::NOTIF_DISK_SPACE
                ],
                "status_group": snmp::STATUS_GROUP.iter().map(|(n, o)| json!({"name": n, "oid": o})).collect::<Vec<_>>(),
            }))
        }
        ("GET", ["api", "snmp", "traps"]) => {
            let traps: Vec<Value> = trap_kind_catalog().into_iter().map(|(kind_code, ev)| {
                json!({
                    "kind": kind_code,
                    "name": ev.kind.name(),
                    "oid": ev.kind.oid(),
                    "trapOid": ev.kind.oid(),
                    "varbindOids": ev.kind.varbind_oids(),
                    "example": ev.to_json(),
                })
            }).collect();
            (200, json!({"traps": traps, "count": traps.len()}))
        }
        ("POST", ["api", "snmp", "traps", "preview"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "preview body must be a JSON object"}));
            };
            match parse_trap_event_fields(o, None) {
                Ok(ev) => (200, ev.to_json()),
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("POST", ["api", "snmp", "traps", "send"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "send body must be a JSON object"}));
            };
            let ev = match parse_trap_event_fields(o, Some(&engine.snmp_agent.config.server_name)) {
                Ok(ev) => ev,
                Err(e) => return (400, json!({"error": e})),
            };
            let target = match o.get("target") {
                None | Some(Value::Null) => snmp_agent::DEFAULT_TRAP_TARGET.to_string(),
                Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
                Some(Value::String(_)) => return (400, json!({"error": "target must not be empty"})),
                Some(_) => return (400, json!({"error": "target must be a string host:port"})),
            };
            let community = match o.get("community") {
                None | Some(Value::Null) => engine.snmp_agent.config.community.clone(),
                Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
                Some(Value::String(_)) => return (400, json!({"error": "community must not be empty"})),
                Some(_) => return (400, json!({"error": "community must be a string"})),
            };
            let addr = match snmp_agent::resolve_target(&target) {
                Ok(a) => a,
                Err(e) => return (400, json!({"error": e})),
            };
            match snmp_agent::send_trap_to_addr(&ev, addr, &community) {
                Ok(sent) => {
                    let target_str = addr.to_string();
                    engine.snmp_agent.record_trap_sent(&target_str);
                    (200, json!({
                        "ok": true,
                        "sent": sent,
                        "bytes_sent": sent,
                        "target": target_str,
                        "community": community,
                        "trapOid": ev.oid(),
                        "kind": ev.kind.name(),
                        "varbinds": ev.varbinds().into_iter()
                            .map(|(oid, value)| json!({"oid": oid, "value": value}))
                            .collect::<Vec<_>>(),
                        "trap": ev.to_json(),
                    }))
                }
                Err(e) => (502, json!({"error": e, "target": addr.to_string()})),
            }
        }
        ("GET", ["api", "snmp", "agent"]) => (200, engine.snmp_agent.status_json(engine)),
        ("POST", ["api", "snmp", "agent"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "agent body must be a JSON object"}));
            };
            let mut cfg = engine.snmp_agent.config.clone();
            if let Some(x) = o.get("bind") {
                match x {
                    Value::String(s) if !s.trim().is_empty() => {
                        let t = s.trim();
                        cfg.bind = if t.eq_ignore_ascii_case("localhost") { "127.0.0.1".to_string() } else { t.to_string() };
                    }
                    Value::String(_) => return (400, json!({"error": "bind must not be empty"})),
                    _ => return (400, json!({"error": "bind must be an IP address string"})),
                }
            }
            if let Some(x) = o.get("port") {
                match x.as_u64().and_then(|n| u16::try_from(n).ok()) {
                    Some(p) if p > 0 => cfg.port = p,
                    _ => return (400, json!({"error": "port must be an integer 1..=65535"})),
                }
            }
            if let Some(x) = o.get("community") {
                match x {
                    Value::String(s) if !s.trim().is_empty() => cfg.community = s.trim().to_string(),
                    Value::String(_) => return (400, json!({"error": "community must not be empty"})),
                    _ => return (400, json!({"error": "community must be a string"})),
                }
            }
            if let Some(x) = o.get("server_name") {
                match x {
                    Value::String(s) if !s.trim().is_empty() => cfg.server_name = s.trim().to_string(),
                    Value::String(_) => return (400, json!({"error": "server_name must not be empty"})),
                    _ => return (400, json!({"error": "server_name must be a string"})),
                }
            }
            if let Some(x) = o.get("enabled") {
                match x {
                    Value::Bool(b) => cfg.enabled = *b,
                    _ => return (400, json!({"error": "enabled must be a boolean"})),
                }
            }
            if let Err(e) = cfg.validate() {
                return (400, json!({"error": e}));
            }
            let changed = cfg != engine.snmp_agent.config;
            let was_running = engine.snmp_agent.is_running();
            engine.snmp_agent.config = cfg.clone();
            if !cfg.enabled {
                engine.snmp_agent.stop();
            } else if changed || !was_running {
                let view = snmp_agent::AgentView::from_engine(engine, &cfg.server_name);
                if let Err(e) = engine.snmp_agent.start(view) {
                    return (409, json!({"error": e, "running": false, "config": cfg.to_json()}));
                }
            }
            (200, engine.snmp_agent.status_json(engine))
        }
        // ---------------- DAI rules ----------------
        ("POST", ["api", "dai", "rules", "parse"]) => {
            match parse_dai_rules_request(body) {
                Ok(rules) => {
                    let list: Vec<Value> = rules.iter().map(dai_rule_json).collect();
                    (200, json!({"ok": true, "count": list.len(), "rules": list}))
                }
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("POST", ["api", "dai", "match"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "match body must be a JSON object"}));
            };
            let rules = match dai_rules_from_value(&v) {
                Ok(r) => r,
                Err(e) => return (400, json!({"error": e})),
            };
            let segmentation_type_id = match opt_u64(o, "segmentation_type_id") {
                Ok(Some(n)) => match u16::try_from(n) {
                    Ok(x) => x,
                    Err(_) => return (400, json!({"error": "segmentation_type_id must be 0..=65535"})),
                },
                Ok(None) => 0,
                Err(e) => return (400, json!({"error": e})),
            };
            let event_id = match opt_u64(o, "event_id") {
                Ok(Some(n)) => n,
                Ok(None) => 0,
                Err(e) => return (400, json!({"error": e})),
            };
            if let Err(e) = opt_nonneg_number(o, "duration") {
                return (400, json!({"error": e}));
            }
            let mut trigger = DaiTrigger::new(rules);
            match trigger.on_marker(segmentation_type_id, event_id) {
                Some(m) => {
                    let rule = trigger.rules.get(m.rule_index).map(dai_rule_json).unwrap_or(Value::Null);
                    (200, json!({
                        "matched": true,
                        "action": dai_action_str(&m.action),
                        "rule_index": m.rule_index,
                        "extracted": m.extracted.as_ref().map(dai_extracted_json),
                        "rule": rule,
                        "recording": trigger.is_recording(),
                        "armed_event_id": trigger.armed_event_id(),
                    }))
                }
                None => (200, json!({
                    "matched": false,
                    "action": Value::Null,
                    "rule_index": Value::Null,
                    "extracted": Value::Null,
                    "rule": Value::Null,
                    "recording": trigger.is_recording(),
                    "armed_event_id": trigger.armed_event_id(),
                })),
            }
        }
        // ---------------- Mimir output writer ----------------
        ("GET", ["api", "mimir"]) => (200, engine.mimir.to_json()),
        ("POST", ["api", "mimir", "start"]) => {
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "start body must be a JSON object"}));
            };
            let base_name = match o.get("base_name") {
                Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
                Some(Value::String(_)) => return (400, json!({"error": "base_name must not be empty"})),
                Some(_) => return (400, json!({"error": "base_name must be a string"})),
                None => return (400, json!({"error": "base_name is required"})),
            };
            let mut real_report: Option<Value> = None;
            if let Some(source) = o.get("source_file").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                let out_dir = match o.get("out_dir").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                    Some(d) => std::path::PathBuf::from(d.trim()),
                    None => std::path::PathBuf::from("data").join("mimir").join(&base_name),
                };
                let encode_opts = match parse_encode_options(o) {
                    Ok(v) => v.unwrap_or_default(),
                    Err(e) => return (400, json!({"error": e})),
                };
                match crate::mimir_exec::record_mimir_with_options(std::path::Path::new(source), &out_dir, &base_name, &encode_opts) {
                    Ok(report) => real_report = Some(report),
                    Err(e) => {
                        let status = if e.starts_with("capacity:") { 429 } else { 400 };
                        return (status, json!({"error": e}));
                    }
                }
            }
            engine.mimir_real_base = engine.mimir.next_index;
            engine.mimir.start(&base_name);
            engine.mimir_real = real_report.clone();
            let mut out = engine.mimir.to_json();
            if let Some(m) = out.as_object_mut() {
                m.insert("ok".into(), json!(true));
                if let Some(real) = &real_report {
                    m.insert("real".into(), real.clone());
                }
            }
            (200, out)
        }
        ("POST", ["api", "mimir", "emit"]) => match engine.mimir.emit_segment() {
            Ok(seg) => {
                let mut out = seg.to_json();
                if let Some(real) = &engine.mimir_real {
                    if let Some(obj) = out.as_object_mut() {
                        let idx = (seg.index as usize).saturating_sub(engine.mimir_real_base as usize);
                        obj.insert("file".into(), real["segments"].get(idx).cloned().unwrap_or(Value::Null));
                        obj.insert("webproxy_file".into(), real["webproxy_segments"].get(idx).cloned().unwrap_or(Value::Null));
                        obj.insert("thumbnail_file".into(), real["thumbnails"].get(idx).cloned().unwrap_or(Value::Null));
                    }
                }
                (200, out)
            }
            Err(e) => (409, json!({"error": e})),
        },
        ("POST", ["api", "mimir", "stop"]) => {
            engine.mimir.stop();
            let mut out = engine.mimir.to_json();
            if let Some(m) = out.as_object_mut() {
                m.insert("ok".into(), json!(true));
            }
            (200, out)
        }
        ("GET", ["api", "jobs"]) => {
            let filter = match action_filter(query) { Ok(f) => f, Err(e) => return e };
            let list: Vec<Value> = engine.jobs.iter().filter(|j| match &filter {
                None => true,
                Some(action) => engine.channel(j.channel_id).map(|ch| {
                    engine.workflows.iter().any(|w| w.name == ch.name && w.actions.iter().any(|a| a == action))
                }).unwrap_or(false),
            }).map(|j| j.to_json()).collect();
            (200, json!({"jobs": list}))
        }
        ("GET", ["api", "workflows"]) => {
            let filter = match action_filter(query) { Ok(f) => f, Err(e) => return e };
            let list: Vec<Value> = engine.workflows.iter()
                .filter(|w| match &filter {
                    None => true,
                    Some(action) => w.actions.iter().any(|a| a == action),
                })
                .map(|w| w.to_json()).collect();
            (200, json!({"workflows": list, "count": list.len()}))
        }
        ("POST", ["api", "jobs", id, "start"]) => {
            let Ok(jid) = id.parse::<u64>() else { return (400, json!({"error": "bad job id"})); };
            match engine.start_job(jid) {
                Ok(()) => {
                    let st = engine.jobs.iter().find(|j| j.id == jid).map(|j| j.state.as_str()).unwrap_or("");
                    let cid = engine.jobs.iter().find(|j| j.id == jid).map(|j| j.channel_id);
                    let cstate = cid.and_then(|c| engine.channel(c)).map(|c| c.state.as_str()).unwrap_or("");
                    let mut out = json!({"ok": true, "job": jid, "state": st, "channel_state": cstate});
                    if let Some(cid) = cid {
                        if let Some(worker) = ensure_channel_ingest(engine, cid) {
                            out["ingest"] = worker;
                        }
                    }
                    (200, out)
                }
                Err(e) => (409, json!({"error": e})),
            }
        }
        ("POST", ["api", "workflows"]) => {
            if body.trim().is_empty() { return (400, json!({"error": "request body is empty"})); }
            let v: Value = match serde_json::from_str(body) {
                Ok(v) => v,
                Err(e) => return (400, json!({"error": format!("invalid JSON: {e}")})),
            };
            match engine.add_workflow_json(&v) {
                Ok(wf) => (201, json!({"ok": true, "id": wf.id, "workflow": wf.to_json()})),
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("GET", ["api", "workflows", id]) => {
            let Ok(wid) = id.parse::<u32>() else { return (400, json!({"error": "bad workflow id"})); };
            match engine.workflow(wid) {
                Some(wf) => (200, wf.to_json()),
                None => (404, json!({"error": "workflow not found"})),
            }
        }
        ("PUT", ["api", "workflows", id]) => {
            let Ok(wid) = id.parse::<u32>() else { return (400, json!({"error": "bad workflow id"})); };
            if engine.workflow(wid).is_none() { return (404, json!({"error": "workflow not found"})); }
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            match engine.update_workflow_json(wid, &v) {
                Ok(wf) => (200, json!({"ok": true, "id": wf.id, "workflow": wf.to_json()})),
                Err(e) if e.contains("already exists") => (409, json!({"error": e})),
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("DELETE", ["api", "workflows", id]) => {
            let Ok(wid) = id.parse::<u32>() else { return (400, json!({"error": "bad workflow id"})); };
            if engine.remove_workflow(wid) {
                (200, json!({"ok": true, "deleted": wid}))
            } else {
                (404, json!({"error": "workflow not found"}))
            }
        }
        ("POST", ["api", "workflows", id, "run"]) => {
            let Ok(wid) = id.parse::<u32>() else { return (400, json!({"error": "bad workflow id"})); };
            if engine.workflow(wid).is_none() { return (404, json!({"error": "workflow not found"})); }
            let opts = if body.trim().is_empty() {
                RecordOptions::default()
            } else {
                let v: Value = match serde_json::from_str(body) {
                    Ok(v) => v,
                    Err(e) => return (400, json!({"error": format!("invalid JSON: {e}")})),
                };
                match RecordOptions::from_json(&v) {
                    Ok(o) => o,
                    Err(e) => return (400, json!({"error": e})),
                }
            };
            match engine.run_workflow_with_options(wid, &opts) {
                Ok((cid, jid)) => {
                    if let Some(wf) = engine.workflow(wid).cloned() {
                        let vars = resolve_tape_variables(&wf, None, jid, "", "", false, wf.tape_action.stitch_clips);
                        let filename = render_tape_output_filename(&wf, &opts.base_name, &vars);
                        let base = capture_base_output_path(engine, cid, &wf, filename.as_deref(), &opts.base_name);
                        engine.console.reset_discontinuity_session(cid, Some(jid), &base.to_string_lossy(), false);
                    }
                    let job = engine.job(jid).cloned();
                    let mut out = json!({
                        "ok": true, "workflow_id": wid, "channel_id": cid, "job_id": jid,
                        "state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
                        "discontinuity_session": engine.console.discontinuity_session(cid).map(|s| s.to_json()),
                    });
                    if let Some(j) = job {
                        out["job_state"] = json!(j.state.as_str());
                        out["timed"] = json!(j.timed);
                        out["start_offset_secs"] = json!(j.start_offset_secs);
                        out["next_day"] = json!(j.next_day);
                        out["scheduled_start_secs"] = json!(j.scheduled_start_secs);
                    }
                    if let Some(worker) = ensure_channel_ingest(engine, cid) {
                        out["ingest"] = worker;
                    }
                    (200, out)
                }
                Err(e) => (409, json!({"error": e})),
            }
        }
        ("POST", ["api", "channels", id, "dai"]) => {
            let Ok(cid) = id.parse::<u32>() else { return (400, json!({"error": "bad channel id"})); };
            if engine.channel(cid).is_none() {
                return (404, json!({"error": "channel not found"}));
            }
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "dai body must be a JSON object"}));
            };
            let has_rules = o.get("xml").is_some() || o.get("rules_xml").is_some() || o.get("rules").is_some();
            let rules = if has_rules {
                match dai_rules_from_value(&v) {
                    Ok(r) => Some(r),
                    Err(e) => return (400, json!({"error": e})),
                }
            } else {
                None
            };
            if rules.is_none() && !engine.dai_triggers.contains_key(&cid) {
                return (400, json!({"error": "rules XML is required (xml, rules_xml or rules)"}));
            }
            let segmentation_type_id = match opt_u64(o, "segmentation_type_id") {
                Ok(Some(n)) => match u16::try_from(n) {
                    Ok(x) => x,
                    Err(_) => return (400, json!({"error": "segmentation_type_id must be 0..=65535"})),
                },
                Ok(None) => 0,
                Err(e) => return (400, json!({"error": e})),
            };
            let event_id = match opt_u64(o, "event_id") {
                Ok(Some(n)) => n,
                Ok(None) => 0,
                Err(e) => return (400, json!({"error": e})),
            };
            if let Err(e) = opt_nonneg_number(o, "duration") {
                return (400, json!({"error": e}));
            }
            // Persist per-channel trigger state (armed event id / recording flag); when rules
            // are supplied again they replace the rule list without dropping the armed state.
            let (matched, recording, armed_event_id, rule_json, extracted, action) = {
                let trigger = engine.dai_triggers.entry(cid).or_default();
                if let Some(rules) = rules {
                    trigger.rules = rules;
                }
                let m = trigger.on_marker(segmentation_type_id, event_id);
                let rule_json = m.as_ref()
                    .and_then(|mm| trigger.rules.get(mm.rule_index))
                    .map(dai_rule_json)
                    .unwrap_or(Value::Null);
                let extracted = m.as_ref().and_then(|mm| mm.extracted.clone());
                let action = m.as_ref().map(|mm| mm.action.clone());
                (m, trigger.is_recording(), trigger.armed_event_id(), rule_json, extracted, action)
            };
            let current_state = |e: &CaptureEngine| e.channel(cid).map(|c| c.state.as_str()).unwrap_or("").to_string();
            match matched {
                Some(m) => {
                    let mut job: Option<u64> = None;
                    let mut applied = false;
                    let mut reason: Option<String> = None;
                    match action.unwrap_or(DaiAction::Start) {
                        DaiAction::Start => {
                            let st = engine.channel(cid).unwrap().state;
                            if st == ChannelState::Waiting {
                                match engine.start_channel_now(cid) {
                                    Ok(jid) => { job = Some(jid); applied = true; }
                                    Err(e) => reason = Some(e),
                                }
                            } else {
                                reason = Some(format!("channel is {}", st.as_str()));
                            }
                        }
                        DaiAction::Stop => {
                            let st = engine.channel(cid).unwrap().state;
                            if st == ChannelState::Recording {
                                match engine.stop_channel(cid) {
                                    Ok(()) => { stop_channel_worker(engine.instance_id, cid); applied = true; }
                                    Err(e) => reason = Some(e),
                                }
                            } else {
                                reason = Some(format!("channel is {}", st.as_str()));
                            }
                        }
                    }
                    let ingest = if job.is_some() { ensure_channel_ingest(engine, cid) } else { None };
                    let state = current_state(engine);
                    let job_state = job.and_then(|j| engine.job(j)).map(|j| j.state.as_str());
                    let mut out = json!({
                        "ok": true,
                        "channel_id": cid,
                        "matched": true,
                        "match": true,
                        "action": dai_action_str(&m.action),
                        "rule_index": m.rule_index,
                        "extracted": extracted.as_ref().map(dai_extracted_json),
                        "rule": rule_json,
                        "recording": recording,
                        "armed_event_id": armed_event_id,
                        "applied": applied,
                        "job": job,
                        "job_state": job_state,
                        "state": state,
                        "channel_state": state,
                        "reason": reason,
                    });
                    if let Some(w) = ingest {
                        out["ingest"] = w;
                    }
                    (200, out)
                }
                None => {
                    let state = current_state(engine);
                    (200, json!({
                        "ok": true,
                        "channel_id": cid,
                        "matched": false,
                        "match": false,
                        "action": Value::Null,
                        "rule_index": Value::Null,
                        "extracted": Value::Null,
                        "rule": Value::Null,
                        "recording": recording,
                        "armed_event_id": armed_event_id,
                        "applied": false,
                        "job": Value::Null,
                        "job_state": Value::Null,
                        "state": state,
                        "channel_state": state,
                        "reason": Value::Null,
                    }))
                }
            }
        }
        ("POST", ["api", "channels", id, "caldav", "event"]) => {
            let Ok(cid) = id.parse::<u32>() else { return (400, json!({"error": "bad channel id"})); };
            if engine.channel(cid).is_none() {
                return (404, json!({"error": "channel not found"}));
            }
            let v = match json_body(body) { Ok(v) => v, Err(e) => return e };
            let Some(o) = v.as_object() else {
                return (400, json!({"error": "caldav event body must be a JSON object"}));
            };
            let event_start_secs = match opt_u64(o, "event_start_secs") {
                Ok(Some(n)) => n,
                Ok(None) => return (400, json!({"error": "event_start_secs is required"})),
                Err(e) => return (400, json!({"error": e})),
            };
            let duration_minutes = match opt_u64(o, "duration_minutes") {
                Ok(Some(n)) => n,
                Ok(None) => return (400, json!({"error": "duration_minutes is required"})),
                Err(e) => return (400, json!({"error": e})),
            };
            let now_secs = match o.get("now_secs") {
                None | Some(Value::Null) => crate::workflow::unix_now_secs(),
                Some(x) => match x.as_f64() {
                    Some(n) if n.is_finite() && n >= 0.0 => n,
                    _ => return (400, json!({"error": "now_secs must be a non-negative number"})),
                },
            };
            let now_u64 = now_secs.floor() as u64;
            let duration_valid = u32::try_from(duration_minutes).map(schedule::valid_caldav_duration).unwrap_or(false);
            let queue_window_allows = schedule::caldav_queue_allows(event_start_secs, now_u64);
            if !duration_valid || !queue_window_allows {
                let reason = if !duration_valid {
                    format!(
                        "event duration {} minutes is outside CalDAV limits {}..={} minutes",
                        duration_minutes, schedule::CALDAV_MIN_MINUTES, schedule::CALDAV_MAX_MINUTES
                    )
                } else if event_start_secs < now_u64 {
                    format!("event start {} is in the past (now {})", event_start_secs, now_u64)
                } else {
                    format!(
                        "event start {} is more than {} hour(s) ahead of now {} (CalDAV queue window)",
                        event_start_secs, schedule::CALDAV_QUEUE_WINDOW_HOURS, now_u64
                    )
                };
                let state = engine.channel(cid).map(|c| c.state.as_str()).unwrap_or("");
                return (409, json!({
                    "ok": false,
                    "error": reason.clone(),
                    "reason": reason,
                    "allowed": false,
                    "duration_valid": duration_valid,
                    "queue_window_allows": queue_window_allows,
                    "state": state,
                    "channel_state": state,
                }));
            }
            let duration_secs = duration_minutes.saturating_mul(60);
            let outcome: Result<(u64, &'static str), String> = if event_start_secs <= now_u64 {
                engine.start_channel_now(cid).map(|jid| (jid, "started"))
            } else {
                engine
                    .schedule_channel_job(cid, "", event_start_secs, Some(duration_secs), now_secs)
                    .map(|jid| (jid, "queued"))
            };
            match outcome {
                Ok((jid, action)) => {
                    let ingest = if action == "started" { ensure_channel_ingest(engine, cid) } else { None };
                    let state = engine.channel(cid).map(|c| c.state.as_str()).unwrap_or("");
                    let job = engine.job(jid);
                    let mut out = json!({
                        "ok": true,
                        "allowed": true,
                        "action": action,
                        "state": state,
                        "channel_state": state,
                        "job": jid,
                        "job_state": job.map(|j| j.state.as_str()),
                        "scheduled_start_secs": job.and_then(|j| j.scheduled_start_secs),
                        "duration_minutes": duration_minutes,
                        "duration_secs": duration_secs,
                        "event_start_secs": event_start_secs,
                        "now_secs": now_secs,
                        "duration_valid": duration_valid,
                        "queue_window_allows": queue_window_allows,
                    });
                    if let Some(w) = ingest {
                        out["ingest"] = w;
                    }
                    (200, out)
                }
                Err(e) => {
                    let state = engine.channel(cid).map(|c| c.state.as_str()).unwrap_or("");
                    (409, json!({
                        "ok": false,
                        "error": e.clone(),
                        "reason": e,
                        "allowed": true,
                        "duration_valid": duration_valid,
                        "queue_window_allows": queue_window_allows,
                        "state": state,
                        "channel_state": state,
                    }))
                }
            }
        }
        ("POST", ["api", "channels", id, action]) => {
            let Ok(cid) = id.parse::<u32>() else { return (400, json!({"error": "bad channel id"})); };
            if engine.channel(cid).is_none() { return (404, json!({"error": "channel not found"})); }
            let res = match *action {
                "record" => {
                    let raw_body: Value = serde_json::from_str(body).unwrap_or(Value::Null);
                    let opts = match record_options(body) { Ok(o) => o, Err(e) => return e };
                    if let Err(e) = crate::workflow::plan_record(&opts, crate::workflow::now_seconds_of_day()) {
                        return (400, json!({"error": e}));
                    }
                    // Capture binding: explicit body input/out/seconds/copy override the
                    // channel's capture_* fields; the bound ffmpeg ingest worker starts
                    // automatically once the channel is Recording (scheduled/queued plans
                    // start later from tick_time / job start, which read the channel fields).
                    let ch = engine.channel(cid).cloned();
                    let explicit_input = raw_body.get("input").and_then(Value::as_str)
                        .map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
                    let input = explicit_input.clone().or_else(|| ch.as_ref().and_then(|c| c.capture_input.clone()));
                    let out_path = match raw_body.get("out").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                        Some(p) => std::path::PathBuf::from(p),
                        None => channel_capture_out(engine, cid),
                    };
                    let seconds = match raw_body.get("seconds").and_then(Value::as_f64) {
                        Some(s) => Some(s),
                        None => ch.as_ref().and_then(|c| c.capture_seconds),
                    };
                    // Explicit `copy` wins; an explicit body input keeps the historical copy
                    // default (transcoding lavfi specs); channel-bound bindings transcode.
                    let copy = match raw_body.get("copy").and_then(Value::as_bool) {
                        Some(c) => c,
                        None => match &explicit_input {
                            Some(i) => !i.starts_with("lavfi:"),
                            None => false,
                        },
                    };
                    engine.start_channel_recording(cid, &opts).map(|jid| {
                        engine.console.reset_discontinuity_session(cid, Some(jid), &out_path.to_string_lossy(), false);
                        let job = engine.job(jid).cloned();
                        let mut worker_snapshot: Option<Value> = None;
                        if engine.channel(cid).map(|c| c.state) == Some(ChannelState::Recording) {
                            if let Some(input) = input.as_deref() {
                                match start_channel_worker(engine.instance_id, cid, input, &out_path, seconds, copy) {
                                    Ok(snapshot) => worker_snapshot = Some(snapshot),
                                    Err(e) => eprintln!("opencapture: channel {cid} ingest start failed: {e}"),
                                }
                            }
                        }
                        let mut out = json!({
                            "ok": true, "job": jid,
                            "state": engine.channel(cid).unwrap().state.as_str(),
                        });
                        if let Some(w) = worker_snapshot {
                            out["ingest"] = w;
                        }
                        if let Some(j) = job {
                            out["base_name"] = json!(j.base_name);
                            out["timed"] = json!(j.timed);
                            out["start_timecode"] = json!(j.start_timecode);
                            out["stop_timecode"] = json!(j.stop_timecode);
                            out["duration_secs"] = json!(j.duration_secs);
                            out["ignore_discontinuity"] = json!(j.ignore_discontinuity);
                            out["start_offset_secs"] = json!(j.start_offset_secs);
                            out["next_day"] = json!(j.next_day);
                            out["scheduled_start_secs"] = json!(j.scheduled_start_secs);
                            out["primary_output"] = json!(j.primary_output);
                            out["secondary_output"] = json!(j.secondary_output);
                            out["disable_cue"] = json!(j.disable_cue);
                            out["job_state"] = json!(j.state.as_str());
                        }
                        out
                    })
                }
                "queue" => {
                    let base = serde_json::from_str::<Value>(body).ok()
                        .and_then(|v| v.get("base_name").and_then(Value::as_str).map(str::to_string))
                        .unwrap_or_default();
                    engine.queue_job(cid, &base).map(|jid| json!({"ok": true, "job": jid, "state": engine.channel(cid).unwrap().state.as_str()}))
                }
                "stop" => {
                    let r = engine.stop_channel(cid);
                    let stopped_ingest = if r.is_ok() { stop_channel_worker(engine.instance_id, cid) } else { false };
                    r.map(|_| json!({"ok": true, "state": engine.channel(cid).unwrap().state.as_str(), "stopped_ingest": stopped_ingest}))
                }
                "complete" => {
                    let r = engine.complete_channel(cid);
                    let stopped_ingest = if r.is_ok() { stop_channel_worker(engine.instance_id, cid) } else { false };
                    r.map(|_| json!({"ok": true, "state": engine.channel(cid).unwrap().state.as_str(), "stopped_ingest": stopped_ingest}))
                }
                "reset" => {
                    let r = engine.reset_channel(cid);
                    let stopped_ingest = if r.is_ok() { stop_channel_worker(engine.instance_id, cid) } else { false };
                    r.map(|_| json!({"ok": true, "state": engine.channel(cid).unwrap().state.as_str(), "stopped_ingest": stopped_ingest}))
                }
                "fail" => {
                    let r = engine.fail_channel(cid);
                    let stopped_ingest = if r.is_ok() { stop_channel_worker(engine.instance_id, cid) } else { false };
                    r.map(|_| json!({"ok": true, "state": engine.channel(cid).unwrap().state.as_str(), "stopped_ingest": stopped_ingest}))
                }
                "resume" => match engine.resume_channel(cid) {
                    Ok(()) => {
                        // Keep a waiting multi-tape capture run in sync when the channel is
                        // resumed through the generic channel action.
                        let waiting_run: Option<(u64, usize)> = engine
                            .console
                            .tape_runs
                            .iter()
                            .find(|r| r.channel_id == cid && r.status == "waiting_for_tape")
                            .map(|r| (r.id, r.current));
                        if let Some((rid, idx)) = waiting_run {
                            let run_after = {
                                let run = engine.console.tape_run_mut(rid).unwrap();
                                run.status = "recording".into();
                                run.resumes += 1;
                                if let Some(stage) = run.stages.get_mut(idx) {
                                    stage.status = "recording".into();
                                }
                                run.clone()
                            };
                            mark_tape_stage_clips(engine, &run_after, idx, "", "", false);
                        }
                        let ingest = ensure_channel_ingest(engine, cid);
                        let mut out = json!({"ok": true, "state": engine.channel(cid).unwrap().state.as_str()});
                        if let Some(w) = ingest {
                            out["ingest"] = w;
                        }
                        Ok(out)
                    }
                    Err(e) => Err(e),
                },
                _ => return (404, json!({"error": "unknown action"})),
            };
            match res { Ok(v) => (200, v), Err(e) => (409, json!({"error": e})) }
        }
        _ => (404, json!({"error": "not found"})),
    }
}

/// Serve the generated channel preview slate at `GET /api/channels/{id}/slate.svg`.
/// Returns `None` for any other path so the caller falls through to the JSON router.
pub fn slate_response(engine: &CaptureEngine, method: &str, path: &str) -> Option<(u16, &'static str, String)> {
    let path_only = path.split('?').next().unwrap_or(path);
    let segs: Vec<&str> = path_only.trim_matches('/').split('/').collect();
    if segs.len() != 4 || segs[0] != "api" || segs[1] != "channels" || segs[3] != "slate.svg" {
        return None;
    }
    if method != "GET" {
        return Some((405, ui::JSON, r#"{"error":"method not allowed"}"#.to_string()));
    }
    let Ok(cid) = segs[2].parse::<u32>() else {
        return Some((400, ui::JSON, json!({"error": "bad channel id"}).to_string()));
    };
    match engine.channel(cid) {
        Some(c) => Some((200, slate::CONTENT_TYPE, slate::channel_slate(c))),
        None => Some((404, ui::JSON, json!({"error": "channel not found"}).to_string())),
    }
}

/// Read one HTTP/1.1 request (headers + `Content-Length` body) from the stream.
fn read_http_request(stream: &mut TcpStream) -> (String, String) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut header_end = None;
    loop {
        match stream.read(&mut tmp) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = Some(pos + 4);
                    break;
                }
                if buf.len() > 64 * 1024 { break; }
            }
        }
    }
    let Some(he) = header_end else {
        return (String::from_utf8_lossy(&buf).to_string(), String::new());
    };
    let head = String::from_utf8_lossy(&buf[..he]).to_string();
    let content_length = head.lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            if k.trim().eq_ignore_ascii_case("content-length") { v.trim().parse::<usize>().ok() } else { None }
        })
        .unwrap_or(0)
        .min(1024 * 1024);
    while buf.len() < he + content_length {
        match stream.read(&mut tmp) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
        }
    }
    let end = (he + content_length).min(buf.len());
    let body = String::from_utf8_lossy(&buf[he..end]).to_string();
    (head, body)
}

fn handle_client(stream: &mut TcpStream, engine: &mut CaptureEngine, state_path: Option<&Path>) {
    let (head, body) = read_http_request(stream);
    let mut first = head.lines().next().unwrap_or("").split_whitespace();
    let method = first.next().unwrap_or("");
    let path = first.next().unwrap_or("/");
    // Generated SVG slates, exported EDL CSV and the embedded Web GUI routes first; everything else is JSON API.
    let (status, content_type, text) = match slate_response(engine, method, path) {
        Some((status, content_type, svg)) => (status, content_type, svg),
        None => match csv_response(engine, method, path) {
            Some((status, content_type, csv)) => (status, content_type, csv),
            None => match ui::asset(method, path) {
                Some((status, content_type, asset_body)) => (status, content_type, asset_body.to_string()),
                None => {
                    let (status, out) = route_with_body(engine, method, path, &body);
                    let text = serde_json::to_string(&out).unwrap_or_else(|_| "{}".into());
                    (status, ui::JSON, text)
                }
            },
        },
    };
    if let Some(path) = state_path {
        if let Err(e) = engine.save_state_file(path) {
            eprintln!("opencapture: could not save state file {}: {e}", path.display());
        }
    }
    let reason = match status {
        200 => "OK", 201 => "Created", 400 => "Bad Request", 404 => "Not Found",
        405 => "Method Not Allowed", 409 => "Conflict", _ => "Error",
    };
    let headers = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        text.len()
    );
    let _ = stream.write_all(headers.as_bytes());
    let _ = stream.write_all(text.as_bytes());
    let _ = stream.flush();
}

/// Synchronous helper kept for direct callers/tests: probe every due group now and return
/// the updated group ids. The `serve` loop uses `GroupProbeScheduler` so idle iterations are
/// not blocked by network probes.
pub fn poll_due_group_probes(engine: &mut CaptureEngine, now_epoch: u64) -> Vec<u32> {
    let due: Vec<(u32, String, u16, String)> = engine
        .groups
        .iter()
        .filter(|g| g.probe_interval_secs > 0)
        .filter(|g| match engine.console.group_probes.get(&g.id) {
            None => true,
            Some(p) => now_epoch.saturating_sub(p.probed_at_epoch) >= u64::from(g.probe_interval_secs),
        })
        .map(|g| (g.id, g.address.clone(), g.port, g.probe_mode.clone()))
        .collect();
    let mut probed = Vec::new();
    for (id, address, port, mode) in due {
        let probe = console::probe_group_peer_mode(&address, port, 600, &mode);
        engine.console.group_probes.insert(id, probe);
        probed.push(id);
    }
    probed
}

/// Bounded background probe scheduler used by the `serve` idle loop: due groups are probed
/// concurrently on short-lived worker threads (at most `max_parallel` in flight, each probe
/// bounded by its timeout), and completed results are drained back into engine state on a
/// later idle iteration. Network latency never blocks request handling or the scheduler tick.
pub struct GroupProbeScheduler {
    results: Arc<Mutex<Vec<(u32, console::GroupProbe)>>>,
    in_flight: HashSet<u32>,
    max_parallel: usize,
}

impl GroupProbeScheduler {
    pub fn new(max_parallel: usize) -> Self {
        Self {
            results: Arc::new(Mutex::new(Vec::new())),
            in_flight: HashSet::new(),
            max_parallel: max_parallel.max(1),
        }
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight.len()
    }

    /// Collect finished background probes into `engine.console.group_probes`; returns the
    /// ids that were updated.
    pub fn drain_results(&mut self, engine: &mut CaptureEngine) -> Vec<u32> {
        let drained: Vec<(u32, console::GroupProbe)> = {
            let mut guard = self.results.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *guard)
        };
        let mut updated = Vec::with_capacity(drained.len());
        for (id, probe) in drained {
            engine.console.group_probes.insert(id, probe);
            self.in_flight.remove(&id);
            updated.push(id);
        }
        updated
    }

    /// Dispatch due groups to bounded background probes. Returns the ids dispatched now.
    pub fn dispatch_due(&mut self, engine: &CaptureEngine, now_epoch: u64, timeout_ms: u64) -> Vec<u32> {
        if self.in_flight.len() >= self.max_parallel {
            return Vec::new();
        }
        let capacity = self.max_parallel - self.in_flight.len();
        let due: Vec<(u32, String, u16, String)> = engine
            .groups
            .iter()
            .filter(|g| g.probe_interval_secs > 0 && !self.in_flight.contains(&g.id))
            .filter(|g| match engine.console.group_probes.get(&g.id) {
                None => true,
                Some(p) => now_epoch.saturating_sub(p.probed_at_epoch) >= u64::from(g.probe_interval_secs),
            })
            .take(capacity)
            .map(|g| (g.id, g.address.clone(), g.port, g.probe_mode.clone()))
            .collect();
        let timeout_ms = timeout_ms.clamp(50, 5_000);
        let mut dispatched = Vec::new();
        for (id, address, port, mode) in due {
            let results = Arc::clone(&self.results);
            let spawn = std::thread::Builder::new()
                .name(format!("group-probe-{id}"))
                .spawn(move || {
                    let probe = console::probe_group_peer_mode(&address, port, timeout_ms, &mode);
                    let mut guard = results.lock().unwrap_or_else(|e| e.into_inner());
                    guard.push((id, probe));
                });
            if spawn.is_ok() {
                self.in_flight.insert(id);
                dispatched.push(id);
            }
        }
        dispatched
    }
}

pub fn serve(engine: &mut CaptureEngine, listener: TcpListener) -> std::io::Result<()> {
    listener.set_nonblocking(true)?;
    let _push_daemon = crate::push_daemon::maybe_spawn_from_env();
    let state_path = std::env::var_os("OC_CAPTURE_STATE_FILE").map(PathBuf::from);
    if let Some(path) = &state_path {
        if path.exists() {
            if let Err(e) = engine.load_state_file(path) {
                eprintln!("opencapture: could not load state file {}: {e}", path.display());
            }
        }
    }
    let mut probe_scheduler = GroupProbeScheduler::new(8);
    loop {
        match listener.accept() {
            Ok((mut s, _peer)) => {
                let _ = s.set_nonblocking(false);
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                handle_client(&mut s, engine, state_path.as_deref());
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                let started = engine.tick_time(crate::workflow::unix_now_secs());
                let _ = spawn_ingest_for_started_jobs(engine, &started);
                let now_u64 = now_epoch_secs();
                let fired_triggers = triggers::tick_recurring_triggers(engine, now_u64);
                let cleaned_stores = engine.run_auto_store_cleanups(now_u64);
                let probed = probe_scheduler.drain_results(engine);
                let _ = probe_scheduler.dispatch_due(engine, crate::workflow::unix_now_secs() as u64, 600);
                engine.snmp_agent.refresh(engine);
                if !started.is_empty() || !probed.is_empty() || !fired_triggers.is_empty() || !cleaned_stores.is_empty() {
                    if let Some(path) = &state_path {
                        let _ = engine.save_state_file(path);
                    }
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::{CaptureEngine, TriggerKind};

    #[test]
    fn snmp_route_exposes_mib_oids() {
        let mut e = CaptureEngine::new();
        let _ = e.add_channel("SDI 1 - Capture", "SDI 1", TriggerKind::Manual, 0);
        let (status, body) = route(&mut e, "GET", "/api/snmp");
        assert_eq!(status, 200);
        assert_eq!(body["enterprise"], "1.3.6.1.4.1.47445");
        assert_eq!(body["scalars"]["1.3.6.1.4.1.47445.1.1.1.1.1.1.1"], "1.3.6.1.4.1.47445");
        assert_eq!(body["scalars"]["1.3.6.1.4.1.47445.1.1.1.1.1.1.2"], "opencapture");
        let src = &body["sources"][0];
        assert_eq!(src["1.3.6.1.4.1.47445.1.1.1.1.3.1.1"], "SDI 1");
        assert_eq!(src["1.3.6.1.4.1.47445.1.1.1.1.3.1.2"], "false");
        assert_eq!(src["1.3.6.1.4.1.47445.1.1.1.1.3.1.5"], "Low");
        let notifs = body["notifications"].as_array().unwrap();
        assert_eq!(notifs.len(), 3);
        assert_eq!(notifs[0], "1.3.6.1.4.1.47445.1.1.1.1.10.0.1");
        assert_eq!(body["status_group"].as_array().unwrap().len(), 5);
        // health & unknown route unchanged
        assert_eq!(route(&mut e, "GET", "/health").0, 200);
        assert_eq!(route(&mut e, "GET", "/api/none").0, 404);
    }

    #[test]
    fn workflow_routes_crud_and_run() {
        let mut e = CaptureEngine::new();
        let body = r#"{"name":"SDI 1 - Capture","source":"SDI 1","trigger":{"kind":"Manual"},"actions":["Capture"],"outputs":[{"name":"Primary","kind":"Mimir","template":"{base}.{index}"}]}"#;
        let (st, out) = route_with_body(&mut e, "POST", "/api/workflows", body);
        assert_eq!(st, 201);
        assert_eq!(out["id"], 1);
        assert_eq!(route(&mut e, "GET", "/api/workflows").1["workflows"].as_array().unwrap().len(), 1);
        assert_eq!(route(&mut e, "GET", "/api/workflows/1").0, 200);
        assert_eq!(route(&mut e, "GET", "/api/workflows/9").0, 404);
        // duplicate name rejected
        assert_eq!(route_with_body(&mut e, "POST", "/api/workflows", body).0, 400);
        // malformed JSON -> 400
        assert_eq!(route_with_body(&mut e, "POST", "/api/workflows", "{").0, 400);
        // run creates channel + records
        let (st, out) = route_with_body(&mut e, "POST", "/api/workflows/1/run", "{}");
        assert_eq!(st, 200);
        assert_eq!(out["state"], "Recording");
        // second run conflicts (channel already Recording)
        assert_eq!(route_with_body(&mut e, "POST", "/api/workflows/1/run", "{}").0, 409);
        assert_eq!(route(&mut e, "DELETE", "/api/workflows/1").0, 200);
        assert_eq!(route(&mut e, "GET", "/api/workflows/1").0, 404);
    }

    #[test]
    fn channel_routes_direct() {
        let mut e = CaptureEngine::new();
        let cid = e.add_channel("ch1", "SDI 1", TriggerKind::Manual, 0).unwrap();
        assert_eq!(route(&mut e, "POST", &format!("/api/channels/{cid}/record")).0, 200);
        assert_eq!(route(&mut e, "POST", &format!("/api/channels/{cid}/record")).0, 409);
        assert_eq!(route(&mut e, "POST", "/api/channels/999/stop").0, 404);
        assert_eq!(route(&mut e, "GET", "/api/jobs").0, 200);
    }

    #[test]
    fn channel_create_get_and_record_routes() {
        let mut e = CaptureEngine::new();
        let (st, out) = route_with_body(&mut e, "POST", "/api/channels",
            r#"{"name":"SDI 1 - Capture","source":"SDI 1","trigger":"Manual"}"#);
        assert_eq!(st, 201);
        assert_eq!(out["ok"], true);
        assert_eq!(out["id"], 1);
        let ch = &out["channel"];
        assert_eq!(ch["id"], 1);
        assert_eq!(ch["name"], "SDI 1 - Capture");
        assert_eq!(ch["source"], "SDI 1");
        assert_eq!(ch["trigger"], "Manual");
        assert_eq!(ch["state"], "Waiting");
        assert_eq!(ch["segment_minutes"], 60);

        // same channel shape as GET /api/channels
        let (st, list) = route(&mut e, "GET", "/api/channels");
        assert_eq!(st, 200);
        assert_eq!(list["channels"].as_array().unwrap().len(), 1);
        assert_eq!(&list["channels"][0], ch);

        // GET /api/channels/{id}
        let (st, got) = route(&mut e, "GET", "/api/channels/1");
        assert_eq!(st, 200);
        assert_eq!(&got, ch);
        assert_eq!(route(&mut e, "GET", "/api/channels/abc").0, 400);
        assert_eq!(route(&mut e, "GET", "/api/channels/999").0, 404);

        // recurring trigger carries validated segment_minutes
        let (st, out) = route_with_body(&mut e, "POST", "/api/channels",
            r#"{"name":"SRT 1 - Seg","source":"SRT 1","trigger":"RecurringSegment","segment_minutes":30}"#);
        assert_eq!(st, 201);
        assert_eq!(out["id"], 2);
        assert_eq!(out["channel"]["trigger"], "RecurringSegment");
        assert_eq!(out["channel"]["segment_minutes"], 30);
        assert_eq!(route(&mut e, "GET", "/api/channels/2").1["name"], "SRT 1 - Seg");

        // existing POST /api/channels/{id}/record still works on created channel
        let (st, rec) = route(&mut e, "POST", "/api/channels/1/record");
        assert_eq!(st, 200);
        assert_eq!(rec["ok"], true);
        assert_eq!(rec["state"], "Recording");
        assert_eq!(route(&mut e, "GET", "/api/channels/1").1["state"], "Recording");
        assert_eq!(route(&mut e, "POST", "/api/channels/1/record").0, 409);
    }

    #[test]
    fn channel_create_duplicate_name_conflicts() {
        let mut e = CaptureEngine::new();
        let body = r#"{"name":"SDI 1 - Capture","source":"SDI 1","trigger":"Manual"}"#;
        assert_eq!(route_with_body(&mut e, "POST", "/api/channels", body).0, 201);
        let (st, out) = route_with_body(&mut e, "POST", "/api/channels",
            r#"{"name":"SDI 1 - Capture","source":"SRT 1","trigger":"WebService"}"#);
        assert_eq!(st, 409);
        assert!(out["error"].as_str().unwrap().contains("already exists"));
        // duplicate against a channel added directly on the engine
        e.add_channel("Direct", "SDI 2", TriggerKind::Manual, 0).unwrap();
        assert_eq!(route_with_body(&mut e, "POST", "/api/channels",
            r#"{"name":"Direct","source":"SDI 2","trigger":"Manual"}"#).0, 409);
        assert_eq!(route(&mut e, "GET", "/api/channels").1["channels"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn channel_create_rejects_bad_fields_and_trigger() {
        let mut e = CaptureEngine::new();
        for body in [
            r#"{"name":"ch1","source":"SDI 1","trigger":"Cron"}"#,
            r#"{"name":"ch1","source":"SDI 1","trigger":"manual"}"#,
            r#"{"name":"ch1","source":"SDI 1","trigger":5}"#,
            r#"{"name":"ch1","source":"SDI 1"}"#,
            r#"{"name":"bad/name","source":"SDI 1","trigger":"Manual"}"#,
            r#"{"name":"","source":"SDI 1","trigger":"Manual"}"#,
            r#"{"name":"ch1","source":"a:b","trigger":"Manual"}"#,
            r#"{"name":"ch1","source":"SDI 1","trigger":"Manual","segment_minutes":15}"#,
            r#"{"name":"ch1","source":"SDI 1","trigger":"Manual","segment_minutes":-1}"#,
            r#"{"name":"ch1","source":"SDI 1","trigger":"Manual","segment_minutes":1.5}"#,
            r#"{"name":"ch1","source":"SDI 1","trigger":"Manual","segment_minutes":"30"}"#,
            "{",
            "[]",
            "",
        ] {
            let (st, out) = route_with_body(&mut e, "POST", "/api/channels", body);
            assert_eq!(st, 400, "body {body:?} -> {out}");
            assert!(out["error"].is_string());
        }
        assert!(e.channels.is_empty());
    }

    #[test]
    fn channel_create_validates_recurring_segment_minutes() {
        let mut e = CaptureEngine::new();
        for (i, bad) in [r#"{"name":"r0","source":"SDI 1","trigger":"RecurringSegment"}"#,
            r#"{"name":"r1","source":"SDI 1","trigger":"RecurringSegment","segment_minutes":4}"#,
            r#"{"name":"r2","source":"SDI 1","trigger":"RecurringSegment","segment_minutes":481}"#,
            r#"{"name":"r3","source":"SDI 1","trigger":"RecurringSegment","segment_minutes":0}"#,
            r#"{"name":"r4","source":"SDI 1","trigger":"RecurringSegment","segment_minutes":30.5}"#]
            .iter().enumerate()
        {
            let (st, out) = route_with_body(&mut e, "POST", "/api/channels", bad);
            assert_eq!(st, 400, "case {i}: {out}");
        }
        assert!(e.channels.is_empty());
        for (name, minutes) in [("rmin", 5), ("rmax", 480)] {
            let body = format!(r#"{{"name":"{name}","source":"SDI 1","trigger":"RecurringSegment","segment_minutes":{minutes}}}"#);
            let (st, out) = route_with_body(&mut e, "POST", "/api/channels", &body);
            assert_eq!(st, 201);
            assert_eq!(out["channel"]["segment_minutes"], minutes);
        }
    }

    #[test]
    fn openapi_route_returns_openapi31_document() {
        let mut e = CaptureEngine::new();
        let (status, body) = route(&mut e, "GET", "/api/openapi.json");
        assert_eq!(status, 200);
        assert_eq!(body["openapi"], "3.1.0");
        assert_eq!(body["info"]["title"], "OpenCapture API");
        assert_eq!(body["info"]["version"], env!("CARGO_PKG_VERSION"));
        for path in [
            "/health", "/api/version", "/api/sources", "/api/channels",
            "/api/channels/{id}", "/api/channels/{id}/{action}", "/api/jobs", "/api/snmp",
            "/api/snmp/traps", "/api/snmp/traps/preview", "/api/snmp/traps/send", "/api/snmp/agent",
            "/api/channels/{id}/dai", "/api/channels/{id}/caldav/event",
            "/api/dai/rules/parse", "/api/dai/match",
            "/api/mimir", "/api/mimir/start", "/api/mimir/emit", "/api/mimir/stop",
            "/api/stores/{name}/usage", "/api/schedule/plan", "/api/schedule/tick",
            "/api/workflows", "/api/workflows/{id}", "/api/workflows/{id}/run",
            "/api/source-types", "/api/dib/catalog", "/api/hardware", "/api/hardware/devices", "/api/hardware/record", "/api/ingest/capture",
            "/api/tape/stitch", "/api/pipeline/plan", "/api/mimir/record", "/api/mimir/gop-plan", "/api/push/plan", "/api/push/run",
            "/api/webhooks/test", "/api/dib/probe", "/api/dib/encode",
            "/api/openapi.json",
        ] {
            assert!(body["paths"].get(path).is_some(), "openapi missing {path}");
        }
    }

    #[test]
    fn source_types_route_lists_all_kinds_and_srt_defaults() {
        let mut e = CaptureEngine::new();
        let (status, body) = route(&mut e, "GET", "/api/source-types");
        assert_eq!(status, 200);
        let kinds: Vec<&str> = body["source_types"].as_array().unwrap().iter()
            .map(|v| v["kind"].as_str().unwrap()).collect();
        assert_eq!(
            kinds,
            [
                "SDI", "TS", "RTMP", "SRT", "NDI", "ST2110", "RTP", "FILELOOP", "SLATE", "ATSSD",
                "ST2022", "MEMMAPPED"
            ]
        );
        let rtp = body["source_types"].as_array().unwrap().iter()
            .find(|v| v["kind"] == "RTP").unwrap();
        assert!(rtp["defaults"]["multicast_ip"].is_string());
        assert!(rtp["defaults"]["port"].is_number());
        let srt = body["source_types"].as_array().unwrap().iter()
            .find(|v| v["kind"] == "SRT").unwrap();
        assert_eq!(srt["defaults"]["latency_ms"], 120);
        assert_eq!(srt["defaults"]["buffer_bytes"], 120000000);
        assert_eq!(srt["defaults"]["flow_control_packets"], 81920);
        assert_eq!(body["srt_defaults"]["latency_ms"], 120);
        assert_eq!(body["srt_defaults"]["buffer_bytes"], 120000000);
        assert_eq!(body["srt_defaults"]["flow_control_packets"], 81920);
        let ts = body["source_types"].as_array().unwrap().iter()
            .find(|v| v["kind"] == "TS").unwrap();
        assert!(ts["defaults"]["multicast_ip"].is_string());
        assert!(ts["defaults"]["port"].is_number());
        assert_eq!(route(&mut e, "POST", "/api/source-types").0, 404);
    }

    // ------------------------- new stores & actions -------------------------

    #[test]
    fn source_defs_crud_validates_name_kind_and_srt_tuning() {
        let mut e = CaptureEngine::new();
        let (st, list) = route(&mut e, "GET", "/api/source-defs");
        assert_eq!(st, 200);
        assert_eq!(list["source_defs"].as_array().unwrap().len(), 0);

        // create with defaults
        let (st, out) = route_with_body(&mut e, "POST", "/api/source-defs", r#"{"name":"SRT 1","kind":"SRT"}"#);
        assert_eq!(st, 201, "{out}");
        assert_eq!(out["id"], 1);
        assert_eq!(out["source_def"]["kind"], "SRT");
        assert_eq!(out["source_def"]["config"]["latency_ms"], 120);
        assert_eq!(out["source_def"]["config"]["buffer_bytes"], 120000000);
        assert_eq!(out["source_def"]["config"]["flow_control_packets"], 81920);

        // create with config overlay (case-insensitive kind alias)
        let (st, out) = route_with_body(&mut e, "POST", "/api/source-defs",
            r#"{"name":"TS Main","kind":"mpegts","config":{"port":5000,"ts_over_rtp":true}}"#);
        assert_eq!(st, 201, "{out}");
        assert_eq!(out["id"], 2);
        assert_eq!(out["source_def"]["kind"], "TS");
        assert_eq!(out["source_def"]["config"]["port"], 5000);
        assert_eq!(out["source_def"]["config"]["ts_over_rtp"], true);
        assert_eq!(out["source_def"]["config"]["multicast_ip"], "239.0.0.1");

        // duplicates and validation errors
        assert_eq!(route_with_body(&mut e, "POST", "/api/source-defs", r#"{"name":"SRT 1","kind":"SRT"}"#).0, 409);
        for bad in [
            r#"{"name":"","kind":"SRT"}"#,
            r#"{"name":"bad/name","kind":"SRT"}"#,
            r#"{"name":"cam:1","kind":"SDI"}"#,
            r#"{"name":"x","kind":"UnknownKind"}"#,
            r#"{"name":"x"}"#,
            r#"{"kind":"SDI"}"#,
            r#"{"name":"x","kind":"SRT","config":{"latency_ms":0}}"#,
            r#"{"name":"x","kind":"SRT","config":{"buffer_bytes":0}}"#,
            r#"{"name":"x","kind":"SRT","config":{"buffer_bytes":120000000,"flow_control_packets":80000}}"#,
            r#"{"name":"x","kind":"SRT","config":{"latency_ms":"fast"}}"#,
            r#"{"name":"x","kind":"SRT","config":{"bogus":1}}"#,
            r#"{"name":"x","kind":"SDI","config":[]}"#,
            r#"{"name":"x","kind":"TS","config":{"port":70000}}"#,
            r#"{"name":"x","kind":"ST2110","config":{"max_audio_streams":5}}"#,
            "{",
            "",
        ] {
            let (st, out) = route_with_body(&mut e, "POST", "/api/source-defs", bad);
            assert_eq!(st, 400, "{bad} -> {out}");
            assert!(out["error"].is_string());
        }
        assert_eq!(route(&mut e, "GET", "/api/source-defs").1["source_defs"].as_array().unwrap().len(), 2);

        // GET one
        assert_eq!(route(&mut e, "GET", "/api/source-defs/1").1["name"], "SRT 1");
        assert_eq!(route(&mut e, "GET", "/api/source-defs/99").0, 404);
        assert_eq!(route(&mut e, "GET", "/api/source-defs/abc").0, 400);

        // PUT partial update keeps other fields
        let (st, out) = route_with_body(&mut e, "PUT", "/api/source-defs/1",
            r#"{"config":{"latency_ms":200,"buffer_bytes":120000000,"flow_control_packets":90000}}"#);
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["source_def"]["name"], "SRT 1");
        assert_eq!(out["source_def"]["config"]["latency_ms"], 200);
        assert_eq!(out["source_def"]["config"]["flow_control_packets"], 90000);
        // invalid PUT rejected and leaves the stored def untouched
        assert_eq!(route_with_body(&mut e, "PUT", "/api/source-defs/1", r#"{"config":{"latency_ms":0}}"#).0, 400);
        assert_eq!(route_with_body(&mut e, "PUT", "/api/source-defs/1", r#"{"name":"TS Main"}"#).0, 409);
        assert_eq!(route_with_body(&mut e, "PUT", "/api/source-defs/1", r#"{"name":"bad:name"}"#).0, 400);
        assert_eq!(route_with_body(&mut e, "PUT", "/api/source-defs/99", r#"{"name":"n"}"#).0, 404);
        assert_eq!(route(&mut e, "GET", "/api/source-defs/1").1["config"]["latency_ms"], 200);
        // changing kind with no config resets to that kind's defaults
        let (st, out) = route_with_body(&mut e, "PUT", "/api/source-defs/1", r#"{"kind":"NDI"}"#);
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["source_def"]["kind"], "NDI");
        assert_eq!(out["source_def"]["config"]["discovery_port"], 5960);

        // DELETE
        assert_eq!(route(&mut e, "DELETE", "/api/source-defs/1").0, 200);
        assert_eq!(route(&mut e, "DELETE", "/api/source-defs/1").0, 404);
        assert_eq!(route(&mut e, "GET", "/api/source-defs").1["source_defs"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn stores_crud_unc_alias_and_disk_state() {
        let mut e = CaptureEngine::new();
        let (st, list) = route(&mut e, "GET", "/api/stores");
        assert_eq!(st, 200);
        assert_eq!(list["stores"].as_array().unwrap().len(), 0);
        assert_eq!(list["thresholds"]["warn_pct"], 90);
        assert_eq!(list["thresholds"]["critical_pct"], 98);
        assert_eq!(list["thresholds"]["job_expiry_hours"], 24);
        assert_eq!(list["defaults"]["live_store_drive"], "D:\\");

        let (st, out) = route_with_body(&mut e, "POST", "/api/stores", r#"{"name":"Local","location":"D:\\media"}"#);
        assert_eq!(st, 201, "{out}");
        assert_eq!(out["store"]["name"], "Local");
        assert_eq!(out["store"]["location"], "D:\\media");
        assert_eq!(out["store"]["alias"], "");
        assert_eq!(out["store"]["enabled"], true);
        assert_eq!(out["store"]["used_pct"], 0.0);
        assert_eq!(out["store"]["disk_state"], "Ok");

        // duplicate -> 409
        assert_eq!(route_with_body(&mut e, "POST", "/api/stores", r#"{"name":"Local","location":"E:\\x"}"#).0, 409);

        // validation errors: required fields, alias needs both UNC
        for bad in [
            r#"{"location":"D:\\m"}"#,
            r#"{"name":"s"}"#,
            r#"{"name":"","location":"D:\\m"}"#,
            r#"{"name":"s","location":"  "}"#,
            r#"{"name":"s","location":"D:\\m","alias":"\\\\srv\\alias"}"#,
            r#"{"name":"s","location":"\\\\srv\\share","alias":"D:\\alias"}"#,
            r#"{"name":"s","location":"\\\\srv\\share","alias":"\\\\"}"#,
            r#"{"name":"s","location":"\\\\srv\\share","alias":"//srv/alias"}"#,
            r#"{"name":"s","location":"D:\\m","used_pct":150}"#,
            r#"{"name":"s","location":"D:\\m","used_pct":-1}"#,
            r#"{"name":"s","location":"D:\\m","used_pct":"x"}"#,
            r#"{"name":"s","location":"D:\\m","enabled":"yes"}"#,
            r#"{"name":5,"location":"D:\\m"}"#,
            r#"[]"#,
            "",
        ] {
            let (st, out) = route_with_body(&mut e, "POST", "/api/stores", bad);
            assert_eq!(st, 400, "{bad} -> {out}");
            assert!(out["error"].is_string());
        }

        // UNC location + UNC alias accepted; disk_state from thresholds
        let (st, out) = route_with_body(&mut e, "POST", "/api/stores",
            r#"{"name":"Array A","location":"\\\\srv\\share\\media","alias":"\\\\srv\\alias\\media","used_pct":91.5}"#);
        assert_eq!(st, 201, "{out}");
        assert_eq!(out["store"]["alias"], "\\\\srv\\alias\\media");
        assert_eq!(out["store"]["disk_state"], "Warning");

        let (st, out) = route_with_body(&mut e, "POST", "/api/stores",
            r#"{"name":"Array B","location":"\\\\srv\\share2","used_pct":98}"#);
        assert_eq!(st, 201, "{out}");
        assert_eq!(out["store"]["disk_state"], "Critical");

        let (_, list) = route(&mut e, "GET", "/api/stores");
        assert_eq!(list["stores"].as_array().unwrap().len(), 3);
        assert_eq!(list["stores"][1]["name"], "Array A");
        assert_eq!(list["stores"][2]["disk_state"], "Critical");

        // thresholds follow settings
        let (st, _) = route_with_body(&mut e, "POST", "/api/settings", r#"{"warn_pct":95,"critical_pct":99}"#);
        assert_eq!(st, 200);
        let (_, list) = route(&mut e, "GET", "/api/stores");
        assert_eq!(list["stores"][1]["disk_state"], "Ok");
        assert_eq!(list["stores"][2]["disk_state"], "Warning");

        // DELETE by name (percent-decoded) and 404 when unknown
        assert_eq!(route(&mut e, "DELETE", "/api/stores/Array%20A").0, 200);
        assert_eq!(route(&mut e, "DELETE", "/api/stores/Array%20A").0, 404);
        assert_eq!(route(&mut e, "GET", "/api/stores").1["stores"].as_array().unwrap().len(), 2);
        // DELETE with a JSON body {name} targets the same store
        assert_eq!(route_with_body(&mut e, "DELETE", "/api/stores", r#"{"name":"Array B"}"#).0, 200);
        assert_eq!(route_with_body(&mut e, "DELETE", "/api/stores", r#"{"name":"Array B"}"#).0, 404);
        assert_eq!(route_with_body(&mut e, "DELETE", "/api/stores", r#"{}"#).0, 400);
        assert_eq!(route(&mut e, "GET", "/api/stores").1["stores"].as_array().unwrap().len(), 1);
        assert_eq!(route_with_body(&mut e, "POST", "/api/stores", r#"{"name":"Array A","location":"D:\\x"}"#).0, 201);
    }

    #[test]
    fn groups_crud_and_validation() {
        let mut e = CaptureEngine::new();
        let (st, list) = route(&mut e, "GET", "/api/groups");
        assert_eq!(st, 200);
        assert_eq!(list["groups"].as_array().unwrap().len(), 0);
        assert_eq!(list["roles"].as_array().unwrap().len(), 4);

        let (st, out) = route_with_body(&mut e, "POST", "/api/groups",
            r#"{"name":"Studio A","address":"10.0.0.20","port":8084,"users":[{"name":"alice","role":"Administrator"},"bob"]}"#);
        assert_eq!(st, 201, "{out}");
        assert_eq!(out["id"], 1);
        assert_eq!(out["group"]["name"], "Studio A");
        assert_eq!(out["group"]["address"], "10.0.0.20");
        assert_eq!(out["group"]["port"], 8084);
        assert_eq!(out["group"]["users"].as_array().unwrap().len(), 2);
        assert_eq!(out["group"]["users"][0]["role"], "Administrator");
        assert_eq!(out["group"]["users"][1]["role"], "Operator");

        // port defaults to 8084
        let (st, out) = route_with_body(&mut e, "POST", "/api/groups", r#"{"name":"Gallery","address":"gallery.local"}"#);
        assert_eq!(st, 201, "{out}");
        assert_eq!(out["group"]["port"], 8084);
        assert_eq!(out["group"]["users"], json!([]));

        // duplicate name -> 409
        assert_eq!(route_with_body(&mut e, "POST", "/api/groups", r#"{"name":"Studio A","address":"x"}"#).0, 409);

        for bad in [
            r#"{"address":"a"}"#,
            r#"{"name":"g"}"#,
            r#"{"name":"","address":"a"}"#,
            r#"{"name":"g","address":""}"#,
            r#"{"name":"g","address":"a b"}"#,
            r#"{"name":"g","address":"a","port":0}"#,
            r#"{"name":"g","address":"a","port":65536}"#,
            r#"{"name":"g","address":"a","port":"8084"}"#,
            r#"{"name":"g","address":"a","users":"alice"}"#,
            r#"{"name":"g","address":"a","users":[{"name":"alice","role":"Root"}]}"#,
            r#"{"name":"g","address":"a","users":[{"name":"a"},{"name":"a"}]}"#,
            r#"[]"#,
            "",
        ] {
            let (st, out) = route_with_body(&mut e, "POST", "/api/groups", bad);
            assert_eq!(st, 400, "{bad} -> {out}");
        }

        // PUT updates fields; duplicate rename -> 409; missing -> 404
        let (st, out) = route_with_body(&mut e, "PUT", "/api/groups/1", r#"{"port":9000,"users":["carol"]}"#);
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["group"]["name"], "Studio A");
        assert_eq!(out["group"]["port"], 9000);
        assert_eq!(out["group"]["users"][0]["name"], "carol");
        assert_eq!(route_with_body(&mut e, "PUT", "/api/groups/1", r#"{"name":"Gallery"}"#).0, 409);
        assert_eq!(route_with_body(&mut e, "PUT", "/api/groups/1", r#"{"port":0}"#).0, 400);
        assert_eq!(route_with_body(&mut e, "PUT", "/api/groups/77", r#"{"name":"x"}"#).0, 404);

        // DELETE by id and by (decoded) name
        assert_eq!(route(&mut e, "DELETE", "/api/groups/1").0, 200);
        assert_eq!(route(&mut e, "DELETE", "/api/groups/1").0, 404);
        assert_eq!(route(&mut e, "DELETE", "/api/groups/Gallery").0, 200);
        assert_eq!(route(&mut e, "GET", "/api/groups").1["groups"].as_array().unwrap().len(), 0);
        // DELETE with a JSON body {name} (or {id}) targets the same group
        let (st, out) = route_with_body(&mut e, "POST", "/api/groups", r#"{"name":"Body Group","address":"h"}"#);
        assert_eq!(st, 201, "{out}");
        assert_eq!(route_with_body(&mut e, "DELETE", "/api/groups", r#"{"name":"Body Group"}"#).0, 200);
        assert_eq!(route_with_body(&mut e, "DELETE", "/api/groups", r#"{"name":"Body Group"}"#).0, 404);
        assert_eq!(route_with_body(&mut e, "DELETE", "/api/groups", r#"{}"#).0, 400);
        assert_eq!(route_with_body(&mut e, "POST", "/api/groups", "").0, 400);
    }

    #[test]
    fn settings_route_live_stream_url_and_thresholds() {
        let mut e = CaptureEngine::new();
        let (st, s) = route(&mut e, "GET", "/api/settings");
        assert_eq!(st, 200);
        assert_eq!(s["live_stream_url"], "http://localhost:8089/");
        assert_eq!(s["thresholds"]["warn_pct"], 90);
        assert_eq!(s["defaults"]["live_stream_url"], "http://localhost:8089/");

        let (st, s) = route_with_body(&mut e, "POST", "/api/settings",
            r#"{"live_stream_url":"https://stream.example:8443/live","warn_pct":85,"critical_pct":96,"job_expiry_hours":48}"#);
        assert_eq!(st, 200, "{s}");
        assert_eq!(s["live_stream_url"], "https://stream.example:8443/live");
        assert_eq!(s["thresholds"]["warn_pct"], 85);
        assert_eq!(s["thresholds"]["critical_pct"], 96);
        assert_eq!(s["thresholds"]["job_expiry_hours"], 48);

        // partial update keeps other values
        let (st, s) = route_with_body(&mut e, "POST", "/api/settings", r#"{"live_stream_url":"http://10.0.0.5:8089/"}"#);
        assert_eq!(st, 200);
        assert_eq!(s["live_stream_url"], "http://10.0.0.5:8089/");
        assert_eq!(s["thresholds"]["job_expiry_hours"], 48);

        for bad in [
            r#"{"live_stream_url":""}"#,
            r#"{"live_stream_url":"ftp://host/"}"#,
            r#"{"live_stream_url":"javascript:alert(1)"}"#,
            r#"{"live_stream_url":"localhost:8089"}"#,
            r#"{"live_stream_url":"http://bad host/"}"#,
            r#"{"live_stream_url":5}"#,
            r#"{"warn_pct":96}"#,
            r#"{"critical_pct":85}"#,
            r#"{"warn_pct":0}"#,
            r#"{"job_expiry_hours":-1}"#,
            r#"{"thresholds":[]}"#,
            "[]",
            "",
            "{",
        ] {
            let (st, out) = route_with_body(&mut e, "POST", "/api/settings", bad);
            assert_eq!(st, 400, "{bad} -> {out}");
        }
        let (_, s) = route(&mut e, "GET", "/api/settings");
        assert_eq!(s["live_stream_url"], "http://10.0.0.5:8089/");
        assert_eq!(s["thresholds"]["warn_pct"], 85);
    }

    #[test]
    fn channel_groups_route_and_tape_filtering() {
        let mut e = CaptureEngine::new();
        let (st, g) = route(&mut e, "GET", "/api/channel-groups");
        assert_eq!(st, 200);
        assert_eq!(g["groups"].as_array().unwrap().len(), 1);
        assert_eq!(g["groups"][0]["key"], "all");
        assert_eq!(g["groups"][0]["count"], 0);

        route_with_body(&mut e, "POST", "/api/channels", r#"{"name":"SDI 1 - Capture","source":"SDI 1","trigger":"Manual"}"#);
        route_with_body(&mut e, "POST", "/api/channels", r#"{"name":"SDI 2 - Capture","source":"SDI 2","trigger":"Manual"}"#);
        route_with_body(&mut e, "POST", "/api/channels", r#"{"name":"SRT 1 - WebService","source":"SRT 1","trigger":"WebService"}"#);
        let (_, g) = route(&mut e, "GET", "/api/channel-groups");
        let groups = g["groups"].as_array().unwrap();
        let keys: Vec<&str> = groups.iter().map(|x| x["key"].as_str().unwrap()).collect();
        assert_eq!(keys, ["all", "trigger:Manual", "trigger:WebService", "source:SDI 1", "source:SDI 2", "source:SRT 1"]);
        assert_eq!(groups[0]["name"], "All Channels");
        assert_eq!(groups[0]["count"], 3);
        assert_eq!(groups[0]["channel_ids"], json!([1, 2, 3]));
        assert_eq!(groups[1]["kind"], "trigger");
        assert_eq!(groups[1]["channel_ids"], json!([1, 2]));
        assert_eq!(groups[3]["kind"], "source");
        assert_eq!(groups[3]["name"], "SDI 1");
        assert_eq!(groups[3]["count"], 1);

        // workflows: Tape action allowed; filter by ?action=
        let tape = r#"{"name":"VTR 1 - Tape","source":"VTR 1","trigger":"Manual","actions":["Tape"]}"#;
        let (st, _) = route_with_body(&mut e, "POST", "/api/workflows", tape);
        assert_eq!(st, 201);
        let cap = r#"{"name":"SDI 1 - Capture","source":"SDI 1","trigger":"Manual","actions":["Capture"],"outputs":[{"name":"Primary","kind":"Mimir","template":"{base}.{index}"}]}"#;
        assert_eq!(route_with_body(&mut e, "POST", "/api/workflows", cap).0, 201);
        let (st, all) = route(&mut e, "GET", "/api/workflows");
        assert_eq!(st, 200);
        assert_eq!(all["workflows"].as_array().unwrap().len(), 2);
        let (st, tape_only) = route(&mut e, "GET", "/api/workflows?action=Tape");
        assert_eq!(st, 200);
        assert_eq!(tape_only["workflows"].as_array().unwrap().len(), 1);
        assert_eq!(tape_only["workflows"][0]["name"], "VTR 1 - Tape");
        let (st, cap_only) = route(&mut e, "GET", "/api/workflows?action=Capture");
        assert_eq!(st, 200);
        assert_eq!(cap_only["workflows"].as_array().unwrap().len(), 1);
        assert_eq!(route(&mut e, "GET", "/api/workflows?action=Nope").0, 400);

        // run the tape workflow -> creates channel + job; jobs can be filtered by Tape
        let (st, run) = route_with_body(&mut e, "POST", "/api/workflows/1/run", r#"{"base_name":"tapejob"}"#);
        assert_eq!(st, 200, "{run}");
        assert_eq!(run["state"], "Recording");
        let (_, tape_jobs) = route(&mut e, "GET", "/api/jobs?action=Tape");
        assert_eq!(tape_jobs["jobs"].as_array().unwrap().len(), 1);
        assert_eq!(tape_jobs["jobs"][0]["base_name"], "tapejob");
        assert_eq!(tape_jobs["jobs"][0]["timed"], false);
        let (_, cap_jobs) = route(&mut e, "GET", "/api/jobs?action=Capture");
        assert_eq!(cap_jobs["jobs"].as_array().unwrap().len(), 0);
        assert_eq!(route(&mut e, "GET", "/api/jobs?action=Nope").0, 400);

        // PUT workflow edits in place and keeps the id / uniqueness
        let edited = r#"{"name":"VTR 1 - Tape","source":"VTR 1","trigger":"Manual","actions":["Tape","Push"]}"#;
        let (st, out) = route_with_body(&mut e, "PUT", "/api/workflows/1", edited);
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["id"], 1);
        assert_eq!(out["workflow"]["actions"], json!(["Tape", "Push"]));
        assert_eq!(route_with_body(&mut e, "PUT", "/api/workflows/1", cap).0, 409);
        assert_eq!(route_with_body(&mut e, "PUT", "/api/workflows/1", r#"{"name":"x"}"#).0, 400);
        assert_eq!(route_with_body(&mut e, "PUT", "/api/workflows/99", edited).0, 404);
        assert_eq!(route(&mut e, "GET", "/api/workflows").1["workflows"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn record_action_accepts_base_name_and_timing_options() {
        let mut e = CaptureEngine::new();
        e.add_channel("ch1", "SDI 1", TriggerKind::Manual, 0).unwrap();
        e.add_channel("ch2", "SDI 2", TriggerKind::Manual, 0).unwrap();

        // base name only
        let (st, out) = route_with_body(&mut e, "POST", "/api/channels/1/record", r#"{"base_name":"Take 1"}"#);
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["base_name"], "Take 1");
        assert_eq!(out["timed"], false);
        assert_eq!(out["start_offset_secs"], 0);
        let jid = out["job"].as_u64().unwrap();
        let (_, jobs) = route(&mut e, "GET", "/api/jobs");
        let job = jobs["jobs"].as_array().unwrap().iter().find(|j| j["id"] == jid).unwrap();
        assert_eq!(job["base_name"], "Take 1");
        assert_eq!(job["state"], "Recording");
        assert_eq!(job["timed"], false);
        assert_eq!(job["start_timecode"], Value::Null);

        // timing fields with stop timecode (duration derived from start/stop)
        let (st, out) = route_with_body(&mut e, "POST", "/api/channels/2/record",
            r#"{"base_name":"Timed Take","timed":true,"start_timecode":"02:00:00:00","stop_timecode":"02:00:30:00","ignore_discontinuity":true}"#);
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["base_name"], "Timed Take");
        assert_eq!(out["timed"], true);
        assert_eq!(out["duration_secs"], 30);
        assert_eq!(out["start_timecode"], "02:00:00:00");
        assert_eq!(out["stop_timecode"], "02:00:30:00");
        assert_eq!(out["ignore_discontinuity"], true);
        assert_eq!(out["next_day"], out["start_offset_secs"].as_u64().unwrap() > 0);

        // invalid bodies are rejected with 400 and leave the channel recording
        for bad in [
            r#"{"timed":true}"#,
            r#"{"timed":true,"start_timecode":"99:00:00:00"}"#,
            r#"{"timed":true,"start_timecode":"01:00:00:00","duration_secs":0}"#,
            r#"{"timed":true,"start_timecode":"01:00:00:00","duration_secs":-5}"#,
            r#"{"timed":"yes"}"#,
            r#"{"base_name":5}"#,
            r#"{"base_name":"bad/name"}"#,
            r#"{"timed":true,"start_timecode":"01:00:00:00","stop_timecode":"01:00:00:00"}"#,
            r#"[]"#,
            "{",
        ] {
            let (st, out) = route_with_body(&mut e, "POST", "/api/channels/1/record", bad);
            assert_eq!(st, 400, "{bad} -> {out}");
            assert!(out["error"].is_string());
        }
        assert_eq!(route(&mut e, "GET", "/api/channels/1").1["state"], "Recording");
        assert_eq!(route(&mut e, "GET", "/api/jobs").1["jobs"].as_array().unwrap().len(), 2);

        // return channel 1 to Waiting, then start a timed recording with explicit duration
        assert_eq!(route(&mut e, "POST", "/api/channels/1/stop").0, 200);
        assert_eq!(route(&mut e, "POST", "/api/channels/1/complete").0, 200);
        assert_eq!(route(&mut e, "POST", "/api/channels/1/reset").0, 200);
        let (st, out) = route_with_body(&mut e, "POST", "/api/channels/1/record",
            r#"{"base_name":"dur","timed":true,"start_timecode":"02:00:00:00","stop_timecode":"02:00:10:00","duration_secs":120}"#);
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["duration_secs"], 120);
    }

    #[test]
    fn slate_response_serves_svg_and_errors() {
        let mut e = CaptureEngine::new();
        e.add_channel("SDI 1 - Capture", "SDI 1", TriggerKind::Manual, 0).unwrap();
        let (st, ct, svg) = slate_response(&e, "GET", "/api/channels/1/slate.svg").expect("slate route");
        assert_eq!(st, 200);
        assert!(ct.starts_with("image/svg+xml"), "content-type was {ct}");
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("SDI 1 - Capture"));
        assert!(svg.contains("Manual"));
        assert!(svg.contains("WAITING"));
        // query strings are ignored
        assert_eq!(slate_response(&e, "GET", "/api/channels/1/slate.svg?v=2").unwrap().0, 200);
        // missing channel/bad id -> JSON errors
        let (st, ct, body) = slate_response(&e, "GET", "/api/channels/99/slate.svg").unwrap();
        assert_eq!(st, 404);
        assert_eq!(ct, ui::JSON);
        assert!(body.contains("channel not found"));
        assert_eq!(slate_response(&e, "GET", "/api/channels/abc/slate.svg").unwrap().0, 400);
        assert_eq!(slate_response(&e, "POST", "/api/channels/1/slate.svg").unwrap().0, 405);
        // other paths fall through
        assert!(slate_response(&e, "GET", "/api/channels/1").is_none());
        assert!(slate_response(&e, "GET", "/api/channels/1/other.svg").is_none());
        assert!(slate_response(&e, "GET", "/api/channels/1/slate.svg/extra").is_none());
    }

    #[test]
    fn webhook_test_route_validates_and_delivers_over_plain_http() {
        let server = crate::push_exec::test_support::TestServer::start_plain();
        let mut e = CaptureEngine::new();
        let url = server.url("http", "/hook");
        let body = json!({"url": url, "payload": {"hello": "world", "n": 1}}).to_string();
        let (st, out) = route_with_body(&mut e, "POST", "/api/webhooks/test", &body);
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["ok"], true, "{out}");
        assert_eq!(out["delivered"], true);
        assert_eq!(out["status"], 200);
        assert_eq!(out["attempts"], 1);
        assert_eq!(out["response_body"], r#"{"ok":true}"#);
        assert!(out["error"].is_null());
        let got = server.requests.lock().unwrap().clone();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].method, "POST");
        assert_eq!(got[0].path, "/hook");
        assert_eq!(got[0].content_type.as_deref(), Some("application/json"));
        assert_eq!(
            serde_json::from_slice::<Value>(&got[0].body).unwrap(),
            json!({"hello": "world", "n": 1})
        );
        // Validation errors -> 400.
        for bad in [
            r#"{}"#,
            r#"{"url": 5}"#,
            r#"{"url": "ftp://example.test/x"}"#,
            r#"{"url": "http://"}"#,
            r#"{"url": "http://127.0.0.1:1/x", "timeout_ms": 50}"#,
            r#"{"url": "http://127.0.0.1:1/x", "timeout_ms": 30001}"#,
            r#"{"url": "http://127.0.0.1:1/x", "extra": true}"#,
            r#"[]"#,
        ] {
            let (st, out) = route_with_body(&mut e, "POST", "/api/webhooks/test", bad);
            assert_eq!(st, 400, "{bad} -> {out}");
            assert!(out["error"].is_string());
        }
        // Transport failure is a diagnostic report (ok:false, status null), not a 5xx.
        let (st, out) = route_with_body(
            &mut e,
            "POST",
            "/api/webhooks/test",
            r#"{"url":"http://127.0.0.1:1/hook","timeout_ms":500}"#,
        );
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["ok"], false);
        assert!(out["status"].is_null());
        assert!(!out["error"].as_str().unwrap_or("").is_empty());
    }

    #[test]
    fn https_push_run_and_webhook_use_custom_ca_env_and_reject_untrusted_cert() {
        let server = crate::push_exec::test_support::TestServer::start_tls(&["localhost", "127.0.0.1"]);
        let mut e = CaptureEngine::new();
        let tmp = std::env::temp_dir().join(format!(
            "oc-push-https-{}-{}",
            std::process::id(),
            crate::workflow::unix_now_secs()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("seg000.ts");
        std::fs::write(&file, b"tls-segment").unwrap();

        // /api/push/run validation now accepts https URLs and rejects other schemes.
        let (st, out) = route_with_body(&mut e, "POST", "/api/push/run", r#"{"base_url":"ftp://example.test","files":[]}"#);
        assert_eq!(st, 400);
        assert!(out["error"].as_str().unwrap_or("").contains("http:// or https://"), "{out}");
        let (st, out) = route_with_body(&mut e, "POST", "/api/push/run", r#"{"base_url":"https://127.0.0.1:1","files":[]}"#);
        assert_eq!(st, 200, "https base_url must pass validation: {out}");

        let prev = std::env::var_os(crate::push_exec::TLS_CA_ENV);
        let ca_path = server.ca_file.clone().expect("test TLS server has a CA PEM");
        std::env::set_var(crate::push_exec::TLS_CA_ENV, &ca_path);
        // push/run over HTTPS with OC_CAPTURE_TLS_CA_FILE
        let body = json!({
            "base_url": format!("https://{}", server.addr),
            "workers": 2,
            "files": [{"path": file.to_string_lossy(), "key": "pkg/seg000.ts"}]
        })
        .to_string();
        let (st, out) = route_with_body(&mut e, "POST", "/api/push/run", &body);
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["ok"], true, "{out}");
        assert_eq!(out["succeeded"], 1);
        assert_eq!(out["items"][0]["status"], 200);
        assert_eq!(out["items"][0]["attempts"], 1);
        let got = server.requests.lock().unwrap().clone();
        assert!(got
            .iter()
            .any(|r| r.method == "PUT" && r.path == "/pkg/seg000.ts" && r.body == b"tls-segment"));

        // webhook test endpoint over HTTPS with OC_CAPTURE_TLS_CA_FILE
        let body = json!({"url": format!("https://{}/hook", server.addr), "payload": {"tls": true}}).to_string();
        let (st, out) = route_with_body(&mut e, "POST", "/api/webhooks/test", &body);
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["ok"], true, "{out}");
        assert_eq!(out["status"], 200);
        assert_eq!(out["response_body"], r#"{"ok":true}"#);
        let got = server.requests.lock().unwrap().clone();
        assert!(got.iter().any(|r| r.method == "POST" && r.path == "/hook"));

        match prev {
            Some(v) => std::env::set_var(crate::push_exec::TLS_CA_ENV, v),
            None => std::env::remove_var(crate::push_exec::TLS_CA_ENV),
        }

        // Untrusted local TLS certificate (default public roots only) -> clear TLS error.
        let untrusted = crate::push_exec::test_support::TestServer::start_tls(&["localhost", "127.0.0.1"]);
        let body = json!({"url": format!("https://{}/hook", untrusted.addr), "timeout_ms": 4000}).to_string();
        let (st, out) = route_with_body(&mut e, "POST", "/api/webhooks/test", &body);
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["ok"], false, "{out}");
        assert!(out["error"].as_str().unwrap_or("").starts_with("TLS error:"), "{out}");
        assert!(untrusted.requests.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn dib_probe_and_encode_routes() {
        let mut e = CaptureEngine::new();
        let (st, out) = route_with_body(&mut e, "POST", "/api/dib/probe", "{}");
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["ok"], true);
        assert_eq!(out["ffmpeg"]["available"], true, "{out}");
        let (st, out) = route_with_body(&mut e, "POST", "/api/dib/probe", r#"{"package":"HlsPackage"}"#);
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["mapping"]["supported"], true);
        assert_eq!(out["mapping"]["muxer"], "hls");
        let (st, out) = route_with_body(
            &mut e,
            "POST",
            "/api/dib/probe",
            r#"{"input":"lavfi:testsrc=size=160x90:rate=10:duration=0.2"}"#,
        );
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["input"]["probe"]["video_streams"], 1);
        let (st, out) = route_with_body(&mut e, "POST", "/api/dib/probe", r#"{"bogus":1}"#);
        assert_eq!(st, 400);
        assert!(out["error"].is_string());

        let tmp = std::env::temp_dir().join(format!(
            "oc-dib-route-{}-{}",
            std::process::id(),
            crate::workflow::unix_now_secs()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        // Unsupported valid catalog package -> 422, no output dir created.
        let body = json!({
            "input": "lavfi:testsrc=size=160x90:rate=10:duration=0.2",
            "package": "AtsPackage", "out_dir": tmp.to_string_lossy()
        })
        .to_string();
        let (st, out) = route_with_body(&mut e, "POST", "/api/dib/encode", &body);
        assert_eq!(st, 422, "{out}");
        assert_eq!(out["code"], "unsupported");
        assert!(!tmp.exists());
        // Invalid catalog name -> 400.
        let body = json!({
            "input": "lavfi:testsrc=size=160x90:rate=10:duration=0.2",
            "package": "NopePackage", "out_dir": tmp.to_string_lossy()
        })
        .to_string();
        let (st, out) = route_with_body(&mut e, "POST", "/api/dib/encode", &body);
        assert_eq!(st, 400, "{out}");
        assert_eq!(out["code"], "invalid_request");
        assert!(!tmp.exists());
        // FFmpeg failure -> 500, output dir cleaned up.
        let body = json!({
            "input": "lavfi:this_filter_does_not_exist=1",
            "package": "HlsPackage", "duration_secs": 0.2, "out_dir": tmp.to_string_lossy()
        })
        .to_string();
        let (st, out) = route_with_body(&mut e, "POST", "/api/dib/encode", &body);
        assert_eq!(st, 500, "{out}");
        assert_eq!(out["ok"], false);
        assert_eq!(out["code"], "encode_failed");
        assert!(!tmp.exists());
        // Successful real GIF encode through the route.
        let body = json!({
            "input": "lavfi:testsrc=size=160x90:rate=10:duration=0.2",
            "container": "GIF", "duration_secs": 0.2, "out_dir": tmp.to_string_lossy()
        })
        .to_string();
        let (st, out) = route_with_body(&mut e, "POST", "/api/dib/encode", &body);
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["ok"], true);
        assert_eq!(out["verified"], true, "{out}");
        assert!(tmp.join("output.gif").is_file());
        assert_eq!(out["files"][0]["magic"]["kind"], "gif");
        assert_eq!(out["files"][0]["ffprobe"]["ok"], true, "{out}");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
