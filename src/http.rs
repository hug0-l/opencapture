//! Tiny std-only HTTP JSON API for OpenCapture (cleanroom REST contract; own OpenAPI).
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use crate::workflow::CaptureEngine;
use serde_json::{json, Value};

pub fn route(engine: &mut CaptureEngine, method: &str, path: &str) -> (u16, Value) {
    let path = path.split('?').next().unwrap_or(path);
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    match (method, parts.as_slice()) {
        ("GET", ["health"]) => (200, json!({"status": "ok", "service": "opencapture"})),
        ("GET", ["api", "channels"]) => {
            let list: Vec<Value> = engine.channels.iter().map(|c| json!({
                "id": c.id, "name": c.name, "source": c.source,
                "trigger": c.trigger.as_str(), "state": c.state.as_str(),
                "segment_minutes": c.segment_minutes
            })).collect();
            (200, json!({"channels": list}))
        }
        ("POST", ["api", "channels"]) => (405, json!({"error": "use config file; channel creation via /api/channels/add"})),
        ("GET", ["api", "jobs"]) => {
            let list: Vec<Value> = engine.jobs.iter().map(|j| json!({
                "id": j.id, "channel_id": j.channel_id, "base_name": j.base_name, "state": j.state.as_str()
            })).collect();
            (200, json!({"jobs": list}))
        }
        ("POST", ["api", "channels", id, action]) => {
            let Ok(cid) = id.parse::<u32>() else { return (400, json!({"error": "bad channel id"})) };
            if engine.channel(cid).is_none() { return (404, json!({"error": "channel not found"})); }
            let res = match *action {
                "record" => engine.start_channel_now(cid).map(|jid| json!({"ok": true, "job": jid, "state": engine.channel(cid).unwrap().state.as_str()})),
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

fn handle_client(stream: &mut TcpStream, engine: &mut CaptureEngine) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    loop {
        match stream.read(&mut tmp) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 32 * 1024 { break; }
            }
        }
    }
    let req = String::from_utf8_lossy(&buf);
    let mut first = req.lines().next().unwrap_or("").split_whitespace();
    let method = first.next().unwrap_or("");
    let path = first.next().unwrap_or("/");
    let (status, body) = route(engine, method, path);
    let reason = match status { 200 => "OK", 400 => "Bad Request", 404 => "Not Found", 405 => "Method Not Allowed", 409 => "Conflict", _ => "Error" };
    let text = serde_json::to_string(&body).unwrap_or_else(|_| "{}".into());
    let resp = format!("HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", text.len(), text);
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

pub fn serve(engine: &mut CaptureEngine, listener: TcpListener) -> std::io::Result<()> {
    for incoming in listener.incoming() {
        if let Ok(mut s) = incoming { handle_client(&mut s, engine); }
    }
    Ok(())
}
