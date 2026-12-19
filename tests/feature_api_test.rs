//! End-to-end HTTP tests for the console feature APIs: source definitions, Live Stores,
//! Group Portal groups, settings/streaming service, tape workflows + action filters, derived
//! channel groups, record options with base name/timing, and generated SVG slates.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn raw(port: u16, method: &str, path: &str, body: Option<&str>) -> (u16, String, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let body = body.unwrap_or("");
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).unwrap();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf).to_string();
    let status = text.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let (head, resp_body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let ctype = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            if k.trim().eq_ignore_ascii_case("content-type") { Some(v.trim().to_ascii_lowercase()) } else { None }
        })
        .unwrap_or_default();
    (status, ctype, resp_body.to_string())
}

fn json(port: u16, method: &str, path: &str, body: Option<&str>) -> (u16, serde_json::Value) {
    let (st, ct, text) = raw(port, method, path, body);
    assert!(ct.starts_with("application/json"), "{method} {path} -> content-type {ct}");
    (st, serde_json::from_str(&text).unwrap_or(serde_json::Value::Null))
}

fn spawn_server() -> (Child, u16) {
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let exe = env!("CARGO_BIN_EXE_opencapture");
    let mut child = Command::new(exe)
        .args(["serve", &port.to_string()])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().unwrap();
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        if start.elapsed() > Duration::from_secs(5) {
            let _ = child.kill();
            panic!("server did not start");
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    (child, port)
}

#[test]
fn feature_apis_work_over_http() {
    let (mut child, port) = spawn_server();

    // ---- settings: default streaming service URL, then update ----
    let (st, s) = json(port, "GET", "/api/settings", None);
    assert_eq!(st, 200);
    assert_eq!(s["live_stream_url"], "http://localhost:8089/");
    assert_eq!(s["thresholds"]["warn_pct"], 90);
    assert_eq!(s["thresholds"]["critical_pct"], 98);
    let (st, s) = json(port, "POST", "/api/settings", Some(r#"{"live_stream_url":"https://stream.local:8443/live","job_expiry_hours":12}"#));
    assert_eq!(st, 200);
    assert_eq!(s["live_stream_url"], "https://stream.local:8443/live");
    assert_eq!(s["thresholds"]["job_expiry_hours"], 12);
    assert_eq!(json(port, "POST", "/api/settings", Some(r#"{"live_stream_url":"ftp://nope"}"#)).0, 400);
    assert_eq!(json(port, "POST", "/api/settings", Some(r#"{"warn_pct":99}"#)).0, 400);

    // ---- source definitions store ----
    let (st, out) = json(port, "POST", "/api/source-defs", Some(r#"{"name":"SRT Main","kind":"SRT"}"#));
    assert_eq!(st, 201, "{out}");
    assert_eq!(out["id"], 1);
    assert_eq!(out["source_def"]["config"]["latency_ms"], 120);
    let (st, out) = json(port, "POST", "/api/source-defs", Some(r#"{"name":"Bad SRT","kind":"SRT","config":{"flow_control_packets":80000}}"#));
    assert_eq!(st, 400, "{out}");
    assert!(out["error"].as_str().unwrap().contains("1472"));
    assert_eq!(json(port, "POST", "/api/source-defs", Some(r#"{"name":"SRT Main","kind":"SRT"}"#)).0, 409);
    let (st, out) = json(port, "PUT", "/api/source-defs/1", Some(r#"{"config":{"latency_ms":250}}"#));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["source_def"]["config"]["latency_ms"], 250);
    assert_eq!(out["source_def"]["config"]["buffer_bytes"], 120000000);
    assert_eq!(json(port, "PUT", "/api/source-defs/1", Some(r#"{"name":"bad/name"}"#)).0, 400);
    let (_, list) = json(port, "GET", "/api/source-defs", None);
    assert_eq!(list["source_defs"][0]["name"], "SRT Main");
    let (st, _) = json(port, "DELETE", "/api/source-defs/1", None);
    assert_eq!(st, 200);
    assert_eq!(json(port, "DELETE", "/api/source-defs/1", None).0, 404);

    // ---- Live Stores store with UNC alias validation + disk_state ----
    let (st, out) = json(port, "POST", "/api/stores", Some(r#"{"name":"Local","location":"D:\\media"}"#));
    assert_eq!(st, 201, "{out}");
    assert_eq!(out["store"]["disk_state"], "Ok");
    let (st, out) = json(port, "POST", "/api/stores", Some(r#"{"name":"Bad","location":"D:\\media","alias":"\\\\srv\\alias"}"#));
    assert_eq!(st, 400, "{out}");
    assert!(out["error"].as_str().unwrap().contains("UNC"));
    let (st, out) = json(port, "POST", "/api/stores", Some(r#"{"name":"Array","location":"\\\\srv\\share","alias":"\\\\srv\\alias","used_pct":99}"#));
    assert_eq!(st, 201, "{out}");
    assert_eq!(out["store"]["disk_state"], "Critical");
    let (_, list) = json(port, "GET", "/api/stores", None);
    assert_eq!(list["stores"].as_array().unwrap().len(), 2);
    assert_eq!(list["stores"][1]["disk_state"], "Critical");
    assert_eq!(json(port, "DELETE", "/api/stores/Array", None).0, 200);
    assert_eq!(json(port, "DELETE", "/api/stores/Array", None).0, 404);

    // ---- Group Portal groups ----
    let (st, out) = json(port, "POST", "/api/groups", Some(r#"{"name":"Studio A","address":"10.0.0.20","port":8084,"users":[{"name":"alice","role":"Administrator"},"bob"]}"#));
    assert_eq!(st, 201, "{out}");
    assert_eq!(out["group"]["port"], 8084);
    assert_eq!(out["group"]["users"].as_array().unwrap().len(), 2);
    assert_eq!(json(port, "POST", "/api/groups", Some(r#"{"name":"G","address":"h","users":[{"name":"x","role":"Root"}]}"#)).0, 400);
    let (st, out) = json(port, "PUT", "/api/groups/1", Some(r#"{"port":9000}"#));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["group"]["port"], 9000);
    assert_eq!(out["group"]["name"], "Studio A");

    // ---- Tape workflows, action filters, derived channel groups ----
    let tape = r#"{"name":"VTR 1 - Tape","source":"VTR 1","trigger":"Manual","actions":["Tape"]}"#;
    let (st, out) = json(port, "POST", "/api/workflows", Some(tape));
    assert_eq!(st, 201, "{out}");
    assert_eq!(out["id"], 1);
    let (st, out) = json(port, "PUT", "/api/workflows/1", Some(r#"{"name":"VTR 1 - Tape","source":"VTR 1","trigger":"Manual","actions":["Tape","Push"]}"#));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["workflow"]["actions"], serde_json::json!(["Tape", "Push"]));
    let (_, all) = json(port, "GET", "/api/workflows", None);
    assert_eq!(all["workflows"].as_array().unwrap().len(), 1);
    let (_, tapes) = json(port, "GET", "/api/workflows?action=Tape", None);
    assert_eq!(tapes["workflows"].as_array().unwrap().len(), 1);
    assert_eq!(json(port, "GET", "/api/workflows?action=Unknown", None).0, 400);
    let (st, run) = json(port, "POST", "/api/workflows/1/run", Some(r#"{"base_name":"tape-clip"}"#));
    assert_eq!(st, 200, "{run}");
    let tape_channel = run["channel_id"].as_u64().unwrap();
    let (_, tape_jobs) = json(port, "GET", "/api/jobs?action=Tape", None);
    assert_eq!(tape_jobs["jobs"].as_array().unwrap().len(), 1);
    assert_eq!(tape_jobs["jobs"][0]["base_name"], "tape-clip");
    let (_, other_jobs) = json(port, "GET", "/api/jobs?action=Deploy", None);
    assert_eq!(other_jobs["jobs"].as_array().unwrap().len(), 0);

    let (st, groups) = json(port, "GET", "/api/channel-groups", None);
    assert_eq!(st, 200);
    let keys: Vec<&str> = groups["groups"].as_array().unwrap().iter().map(|g| g["key"].as_str().unwrap()).collect();
    assert!(keys.contains(&"all"));
    assert!(keys.contains(&"trigger:Manual"));
    assert!(keys.contains(&"source:VTR 1"));
    let source_group = groups["groups"].as_array().unwrap().iter().find(|g| g["key"] == "source:VTR 1").unwrap();
    assert_eq!(source_group["count"], 1);
    assert_eq!(source_group["channel_ids"], serde_json::json!([tape_channel]));

    // ---- record with base name + timed options persists on the job ----
    // Timecodes are derived from the current UTC clock so the documented rollover rule is
    // deterministic: start at "now" (<= 60 s in the past) = immediate, start 1 h in the past
    // = next day (+24 h window), which is queued until POST /api/schedule/tick starts it.
    let now_tod = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        % 86_400) as u64;
    let tc = |secs: u64| {
        let s = secs % 86_400;
        format!("{:02}:{:02}:{:02}:00", s / 3600, (s % 3600) / 60, s % 60)
    };
    let (st, out) = json(port, "POST", "/api/channels", Some(r#"{"name":"Record Demo","source":"SDI 9","trigger":"Manual"}"#));
    assert_eq!(st, 201, "{out}");
    let ch = out["id"].as_u64().unwrap();
    let start_tc = tc(now_tod);
    let stop_tc = tc(now_tod + 12);
    let body = format!(r#"{{"base_name":"Take 7","timed":true,"start_timecode":"{start_tc}","stop_timecode":"{stop_tc}","ignore_discontinuity":true}}"#);
    let (st, rec) = json(port, "POST", &format!("/api/channels/{ch}/record"), Some(&body));
    assert_eq!(st, 200, "{rec}");
    assert_eq!(rec["state"], "Recording");
    assert_eq!(rec["job_state"], "Recording");
    assert_eq!(rec["base_name"], "Take 7");
    assert_eq!(rec["timed"], true);
    assert_eq!(rec["duration_secs"], 12);
    assert_eq!(rec["ignore_discontinuity"], true);
    assert_eq!(rec["start_offset_secs"], 0);
    assert_eq!(rec["scheduled_start_secs"], serde_json::Value::Null);
    let (_, jobs) = json(port, "GET", "/api/jobs", None);
    let job = jobs["jobs"].as_array().unwrap().iter().find(|j| j["base_name"] == "Take 7").unwrap();
    assert_eq!(job["timed"], true);
    assert_eq!(job["start_timecode"], start_tc);
    assert_eq!(job["stop_timecode"], stop_tc);
    assert_eq!(job["duration_secs"], 12);
    assert_eq!(job["state"], "Recording");
    // invalid record body -> 400; another record on the recording channel -> 409
    assert_eq!(json(port, "POST", &format!("/api/channels/{ch}/record"), Some(r#"{"timed":true}"#)).0, 400);
    assert_eq!(json(port, "POST", &format!("/api/channels/{ch}/record"), None).0, 409);

    // ---- next-day timed recording is queued and started by the scheduler tick ----
    let (st, out) = json(port, "POST", "/api/channels", Some(r#"{"name":"Next Day","source":"SDI 10","trigger":"Manual"}"#));
    assert_eq!(st, 201, "{out}");
    let nd = out["id"].as_u64().unwrap();
    // A timecode >60 s in the past on the 24h clock (none exists in the first two minutes
    // after UTC midnight, so that tiny window is skipped).
    let past_tod = if now_tod >= 3720 {
        Some(now_tod - 3600)
    } else if now_tod > 120 {
        Some(0)
    } else {
        None
    };
    if let Some(past_tod) = past_tod {
        let past_tc = tc(past_tod);
        let nd_body = format!(r#"{{"base_name":"Next Day Take","timed":true,"start_timecode":"{past_tc}","duration_secs":60}}"#);
        let (st, rec) = json(port, "POST", &format!("/api/channels/{nd}/record"), Some(&nd_body));
        assert_eq!(st, 200, "{rec}");
        assert_eq!(rec["state"], "Waiting");
        assert_eq!(rec["job_state"], "Queued");
        assert_eq!(rec["timed"], true);
        assert_eq!(rec["next_day"], true);
        let offset = rec["start_offset_secs"].as_u64().unwrap();
        assert!((82_700..=86_400).contains(&offset), "next-day offset {offset} should be ~23 h");
        let due = rec["scheduled_start_secs"].as_u64().unwrap();
        let nd_job = rec["job"].as_u64().unwrap();
        // tick before the due time starts nothing; at due time starts the job; a repeat tick is a no-op
        let (st, tick) = json(port, "POST", "/api/schedule/tick", Some(&format!(r#"{{"now_secs":{}}}"#, due - 1)));
        assert_eq!(st, 200, "{tick}");
        assert_eq!(tick["started"], serde_json::json!([]));
        assert_eq!(tick["now_secs"], due - 1);
        assert_eq!(json(port, "GET", &format!("/api/channels/{nd}"), None).1["state"], "Waiting");
        let (st, tick) = json(port, "POST", "/api/schedule/tick", Some(&format!(r#"{{"now_secs":{due}}}"#)));
        assert_eq!(st, 200, "{tick}");
        assert_eq!(tick["started"], serde_json::json!([nd_job]));
        assert_eq!(json(port, "GET", &format!("/api/channels/{nd}"), None).1["state"], "Recording");
        let (_, jobs) = json(port, "GET", "/api/jobs", None);
        let job = jobs["jobs"].as_array().unwrap().iter().find(|j| j["id"] == nd_job).unwrap();
        assert_eq!(job["state"], "Recording");
        let (st, tick) = json(port, "POST", "/api/schedule/tick", Some(&format!(r#"{{"now_secs":{due}}}"#)));
        assert_eq!(st, 200);
        assert_eq!(tick["started"], serde_json::json!([]), "no double start");
    }
    assert_eq!(json(port, "POST", "/api/schedule/tick", Some(r#"{"now_secs":-1}"#)).0, 400);
    assert_eq!(json(port, "POST", "/api/schedule/tick", Some("{")).0, 400);

    // ---- the nonblocking serve loop ticks the scheduler with current epoch seconds ----
    let (st, out) = json(port, "POST", "/api/channels", Some(r#"{"name":"Auto Tick","source":"SRT 3","trigger":"CalDav"}"#));
    assert_eq!(st, 201, "{out}");
    let at_ch = out["id"].as_u64().unwrap();
    let real_now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let ev_start = real_now + 1;
    let (st, ev) = json(port, "POST", &format!("/api/channels/{at_ch}/caldav/event"),
        Some(&format!(r#"{{"event_start_secs":{ev_start},"duration_minutes":30,"now_secs":{}}}"#, real_now - 10)));
    assert_eq!(st, 200, "{ev}");
    assert_eq!(ev["action"], "queued");
    assert_eq!(ev["state"], "Waiting");
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let (_, ch) = json(port, "GET", &format!("/api/channels/{at_ch}"), None);
        if ch["state"] == "Recording" {
            break;
        }
        assert!(Instant::now() < deadline, "serve loop did not tick the scheduled job: {ch}");
        std::thread::sleep(Duration::from_millis(100));
    }

    // ---- generated SVG slate ----
    let (st, ct, svg) = raw(port, "GET", &format!("/api/channels/{ch}/slate.svg"), None);
    assert_eq!(st, 200);
    assert!(ct.starts_with("image/svg+xml"), "slate content-type was {ct}");
    assert!(svg.contains("<svg"));
    assert!(svg.contains("Record Demo"));
    assert!(svg.contains("RECORDING"));
    assert!(svg.contains("SDI 9"));
    let (st, ct, _) = raw(port, "GET", "/api/channels/999/slate.svg", None);
    assert_eq!(st, 404);
    assert!(ct.starts_with("application/json"));
    let (st, _, _) = raw(port, "POST", &format!("/api/channels/{ch}/slate.svg"), Some("{}"));
    assert_eq!(st, 405);

    // ---- OpenAPI advertises the new routes ----
    let (_, doc) = json(port, "GET", "/api/openapi.json", None);
    for path in [
        "/api/source-defs", "/api/source-defs/{id}", "/api/stores", "/api/stores/{name}",
        "/api/groups", "/api/groups/{id}", "/api/settings", "/api/channel-groups",
        "/api/channels/{id}/slate.svg", "/api/snmp/agent", "/api/snmp/traps/send",
        "/api/schedule/tick", "/api/channels/{id}/dai", "/api/channels/{id}/caldav/event",
    ] {
        assert!(doc["paths"].get(path).is_some(), "openapi missing {path}");
    }
    assert!(doc["paths"]["/api/workflows/{id}"].get("put").is_some());

    // ---- GUI assets carry the functional panels ----
    let (st, ct, html) = raw(port, "GET", "/", None);
    assert_eq!(st, 200);
    assert!(ct.starts_with("text/html"));
    for label in ["Tape Capture", "Group Portal", "Live Stream", "Source definitions", "Add Live Store", "OpenCapture Stream", "live_stream_url"] {
        assert!(html.contains(label), "index.html missing {label}");
    }
    assert!(!html.contains("Not available in this build"));
    let (_, _, js) = raw(port, "GET", "/ui/app.js", None);
    for token in ["/api/source-defs", "/api/stores", "/api/groups", "/api/settings", "/api/channel-groups", "slate.svg", "?action=Tape"] {
        assert!(js.contains(token), "app.js missing {token}");
    }

    // ---- delete group ----
    assert_eq!(json(port, "DELETE", "/api/groups/1", None).0, 200);
    assert_eq!(json(port, "GET", "/api/groups", None).1["groups"].as_array().unwrap().len(), 0);

    let _ = child.kill();
    let _ = child.wait();
}
