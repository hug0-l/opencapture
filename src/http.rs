//! Tiny std-only HTTP JSON API for OpenCapture (cleanroom REST contract; own OpenAPI).
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use crate::openapi;
use crate::rules;
use crate::snmp;
use crate::sources::{self, SourceKind};
use crate::spec;
use crate::ui;
use crate::workflow::{CaptureEngine, Channel, TriggerKind};
use serde_json::{json, Value};

/// JSON representation of a channel (shared by list, get and create responses).
fn channel_json(c: &Channel) -> Value {
    json!({
        "id": c.id, "name": c.name, "source": c.source,
        "trigger": c.trigger.as_str(), "state": c.state.as_str(),
        "segment_minutes": c.segment_minutes
    })
}

/// Route a request without a body (GET/DELETE convenience).
pub fn route(engine: &mut CaptureEngine, method: &str, path: &str) -> (u16, Value) {
    route_with_body(engine, method, path, "")
}

/// Route a request with an optional JSON body (used by POST /api/workflows).
pub fn route_with_body(engine: &mut CaptureEngine, method: &str, path: &str, body: &str) -> (u16, Value) {
    let path = path.split('?').next().unwrap_or(path);
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    match (method, parts.as_slice()) {
        ("GET", ["health"]) => (200, json!({"status": "ok", "service": "opencapture"})),
        ("GET", ["api", "version"]) => (200, json!({"name": "opencapture", "version": env!("CARGO_PKG_VERSION")})),
        ("GET", ["api", "openapi.json"]) => (200, openapi::document()),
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
        ("GET", ["api", "sources"]) => {
            let list: Vec<Value> = engine.channels.iter().map(|c| json!({
                "channel_id": c.id, "name": c.source, "workflow": c.name,
                "trigger": c.trigger.as_str(), "state": c.state.as_str()
            })).collect();
            (200, json!({"sources": list}))
        }
        ("GET", ["api", "channels"]) => {
            let list: Vec<Value> = engine.channels.iter().map(channel_json).collect();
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
            if engine.channels.iter().any(|c| c.name == name) {
                return (409, json!({"error": format!("channel name '{name}' already exists")}));
            }
            match engine.add_channel(&name, &source, trigger, segment_minutes) {
                Ok(id) => {
                    let channel = channel_json(engine.channel(id).unwrap());
                    (201, json!({"ok": true, "id": id, "channel": channel}))
                }
                Err(e) => (400, json!({"error": e})),
            }
        }
        ("GET", ["api", "channels", id]) => {
            let Ok(cid) = id.parse::<u32>() else { return (400, json!({"error": "bad channel id"})); };
            match engine.channel(cid) {
                Some(c) => (200, channel_json(c)),
                None => (404, json!({"error": "channel not found"})),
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
        ("GET", ["api", "jobs"]) => {
            let list: Vec<Value> = engine.jobs.iter().map(|j| json!({
                "id": j.id, "channel_id": j.channel_id, "base_name": j.base_name, "state": j.state.as_str()
            })).collect();
            (200, json!({"jobs": list}))
        }
        ("GET", ["api", "workflows"]) => {
            let list: Vec<Value> = engine.workflows.iter().map(|w| w.to_json()).collect();
            (200, json!({"workflows": list}))
        }
        ("POST", ["api", "jobs", id, "start"]) => {
            let Ok(jid) = id.parse::<u64>() else { return (400, json!({"error": "bad job id"})); };
            match engine.start_job(jid) {
                Ok(()) => {
                    let st = engine.jobs.iter().find(|j| j.id == jid).map(|j| j.state.as_str()).unwrap_or("");
                    let cid = engine.jobs.iter().find(|j| j.id == jid).map(|j| j.channel_id);
                    let cstate = cid.and_then(|c| engine.channel(c)).map(|c| c.state.as_str()).unwrap_or("");
                    (200, json!({"ok": true, "job": jid, "state": st, "channel_state": cstate}))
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
            let base_name = serde_json::from_str::<Value>(body).ok()
                .and_then(|v| v.get("base_name").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_default();
            match engine.run_workflow(wid, &base_name) {
                Ok((cid, jid)) => (200, json!({
                    "ok": true, "workflow_id": wid, "channel_id": cid, "job_id": jid,
                    "state": engine.channel(cid).map(|c| c.state.as_str()).unwrap_or(""),
                })),
                Err(e) => (409, json!({"error": e})),
            }
        }
        ("POST", ["api", "channels", id, action]) => {
            let Ok(cid) = id.parse::<u32>() else { return (400, json!({"error": "bad channel id"})) };
            if engine.channel(cid).is_none() { return (404, json!({"error": "channel not found"})); }
            let res = match *action {
                "record" => engine.start_channel_now(cid).map(|jid| json!({"ok": true, "job": jid, "state": engine.channel(cid).unwrap().state.as_str()})),
                "queue" => {
                    let base = serde_json::from_str::<Value>(body).ok()
                        .and_then(|v| v.get("base_name").and_then(Value::as_str).map(str::to_string))
                        .unwrap_or_default();
                    engine.queue_job(cid, &base).map(|jid| json!({"ok": true, "job": jid, "state": engine.channel(cid).unwrap().state.as_str()}))
                }
                "stop" => engine.stop_channel(cid).map(|_| json!({"ok": true, "state": engine.channel(cid).unwrap().state.as_str()})),
                "complete" => engine.complete_channel(cid).map(|_| json!({"ok": true, "state": engine.channel(cid).unwrap().state.as_str()})),
                "reset" => engine.reset_channel(cid).map(|_| json!({"ok": true, "state": engine.channel(cid).unwrap().state.as_str()})),
                _ => return (404, json!({"error": "unknown action"})),
            };
            match res { Ok(v) => (200, v), Err(e) => (409, json!({"error": e})) }
        }
        _ => (404, json!({"error": "not found"})),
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

fn handle_client(stream: &mut TcpStream, engine: &mut CaptureEngine) {
    let (head, body) = read_http_request(stream);
    let mut first = head.lines().next().unwrap_or("").split_whitespace();
    let method = first.next().unwrap_or("");
    let path = first.next().unwrap_or("/");
    // Embedded Web GUI routes first (`/`, `/ui/app.js`, `/ui/style.css`); everything else is JSON API.
    let (status, content_type, text) = match ui::asset(method, path) {
        Some((status, content_type, asset_body)) => (status, content_type, asset_body.to_string()),
        None => {
            let (status, out) = route_with_body(engine, method, path, &body);
            let text = serde_json::to_string(&out).unwrap_or_else(|_| "{}".into());
            (status, ui::JSON, text)
        }
    };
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

pub fn serve(engine: &mut CaptureEngine, listener: TcpListener) -> std::io::Result<()> {
    for incoming in listener.incoming() {
        if let Ok(mut s) = incoming { handle_client(&mut s, engine); }
    }
    Ok(())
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
            "/api/workflows", "/api/workflows/{id}", "/api/workflows/{id}/run",
            "/api/source-types", "/api/openapi.json",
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
        assert_eq!(kinds, ["SDI", "TS", "RTMP", "SRT", "NDI", "ST2110"]);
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
}
