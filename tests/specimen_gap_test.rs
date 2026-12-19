//! Specimen-gap coverage: channel capture binding (auto-spawned ffmpeg ingest worker on
//! tick / manual record / workflow run, stopped on stop/complete/reset), Mimir webproxy
//! segment mapping through the HTTP API, and SubClipAssemble ffmpeg render endpoint.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use opencapture_core::http::{route, route_with_body};
use opencapture_core::workflow::{CaptureEngine, ChannelState, RecordOptions};
use serde_json::{json, Value};

fn unique_tmp(tag: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("oc-gap-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ffmpeg_bin() -> String {
    std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".to_string())
}

fn ffprobe_bin() -> String {
    std::env::var("FFPROBE_BIN").unwrap_or_else(|_| "ffprobe".to_string())
}

fn wait_for(timeout: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if cond() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn file_nonzero(path: &Path) -> bool {
    std::fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false)
}

fn worker_status(e: &mut CaptureEngine) -> Value {
    let (st, out) = route_with_body(e, "POST", "/api/ingest/worker", r#"{"action":"status"}"#);
    assert_eq!(st, 200, "{out}");
    out
}

fn worker_count(e: &mut CaptureEngine) -> usize {
    worker_status(e)["count"].as_u64().unwrap_or(0) as usize
}

/// Generate a short test clip with ffmpeg lavfi sources.
fn make_clip(out: &Path, seconds: f64, audio: bool, size: &str) {
    let mut cmd = Command::new(ffmpeg_bin());
    cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size={size}:rate=25:duration={seconds}"));
    if audio {
        cmd.args(["-f", "lavfi", "-i"])
            .arg(format!("sine=frequency=1000:sample_rate=48000:duration={seconds}"))
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac"]);
    } else {
        cmd.args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"]);
    }
    cmd.arg(out);
    let status = cmd.status().expect("ffmpeg available");
    assert!(status.success(), "ffmpeg failed to generate {}", out.display());
}

fn probe_duration(path: &Path) -> f64 {
    let out = Command::new(ffprobe_bin())
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1"])
        .arg(path)
        .output()
        .expect("ffprobe available");
    String::from_utf8_lossy(&out.stdout).trim().parse::<f64>().unwrap_or(0.0)
}

// ---------------- 1. channel capture binding ----------------

#[test]
fn channel_capture_binding_crud_and_validation() {
    let tmp = unique_tmp("crud");
    let out_path = tmp.join("capture.ts");
    let mut e = CaptureEngine::new();

    // Defaults are null for channels created without capture fields.
    let (st, out) = route_with_body(&mut e, "POST", "/api/channels",
        r#"{"name":"Plain","source":"SDI 1","trigger":"Manual"}"#);
    assert_eq!(st, 201, "{out}");
    assert_eq!(out["channel"]["capture_input"], Value::Null);
    assert_eq!(out["channel"]["capture_out"], Value::Null);
    assert_eq!(out["channel"]["capture_seconds"], Value::Null);

    // Create with capture fields.
    let body = json!({
        "name": "Bound Ch", "source": "SRT 1", "trigger": "Manual",
        "capture_input": " lavfi:testsrc2=size=160x90:rate=25 ",
        "capture_out": out_path.to_string_lossy(),
        "capture_seconds": 12.5
    });
    let (st, out) = route_with_body(&mut e, "POST", "/api/channels", &body.to_string());
    assert_eq!(st, 201, "{out}");
    let cid = out["id"].as_u64().unwrap();
    assert_eq!(out["channel"]["capture_input"], "lavfi:testsrc2=size=160x90:rate=25");
    assert_eq!(out["channel"]["capture_out"], out_path.to_string_lossy().as_ref());
    assert_eq!(out["channel"]["capture_seconds"], 12.5);
    let (st, got) = route(&mut e, "GET", &format!("/api/channels/{cid}"));
    assert_eq!(st, 200);
    assert_eq!(got, out["channel"]);

    // PUT partial update keeps other fields.
    let (st, upd) = route_with_body(&mut e, "PUT", &format!("/api/channels/{cid}"), r#"{"capture_seconds":30}"#);
    assert_eq!(st, 200, "{upd}");
    assert_eq!(upd["channel"]["capture_seconds"], 30.0);
    assert_eq!(upd["channel"]["capture_input"], "lavfi:testsrc2=size=160x90:rate=25");
    assert_eq!(route(&mut e, "GET", &format!("/api/channels/{cid}")).1["capture_seconds"], 30.0);

    // PUT change input and clear out + seconds with null / blank.
    let (st, upd) = route_with_body(&mut e, "PUT", &format!("/api/channels/{cid}"),
        r#"{"capture_input":"lavfi:sine=frequency=440:sample_rate=48000","capture_out":null,"capture_seconds":""}"#);
    assert_eq!(st, 400, "{upd}"); // blank string is not a number
    let (st, upd) = route_with_body(&mut e, "PUT", &format!("/api/channels/{cid}"),
        r#"{"capture_input":"lavfi:sine=frequency=440:sample_rate=48000","capture_out":null,"capture_seconds":null}"#);
    assert_eq!(st, 200, "{upd}");
    assert_eq!(upd["channel"]["capture_input"], "lavfi:sine=frequency=440:sample_rate=48000");
    assert_eq!(upd["channel"]["capture_out"], Value::Null);
    assert_eq!(upd["channel"]["capture_seconds"], Value::Null);
    let (st, upd) = route_with_body(&mut e, "PUT", &format!("/api/channels/{cid}"), r#"{"capture_out":"  "}"#);
    assert_eq!(st, 200, "{upd}");
    assert_eq!(upd["channel"]["capture_out"], Value::Null);
    assert_eq!(upd["channel"]["capture_input"], "lavfi:sine=frequency=440:sample_rate=48000");

    // Channel list exposes the fields too.
    let (_, list) = route(&mut e, "GET", "/api/channels");
    assert_eq!(list["channels"][1]["capture_input"], "lavfi:sine=frequency=440:sample_rate=48000");

    // PUT errors.
    assert_eq!(route_with_body(&mut e, "PUT", "/api/channels/999", r#"{"capture_seconds":5}"#).0, 404);
    assert_eq!(route_with_body(&mut e, "PUT", "/api/channels/abc", r#"{"capture_seconds":5}"#).0, 400);
    for bad in [
        "", "{}", "[]", "{",
        r#"{"capture_seconds":0}"#,
        r#"{"capture_seconds":90000}"#,
        r#"{"capture_seconds":"5"}"#,
        r#"{"capture_input":5}"#,
        r#"{"capture_out":[]}"#,
        r#"{"name":"renamed"}"#,
    ] {
        let (st, out) = route_with_body(&mut e, "PUT", &format!("/api/channels/{cid}"), bad);
        assert_eq!(st, 400, "{bad:?} -> {out}");
        assert!(out["error"].is_string());
    }
    // Failed updates leave the channel intact.
    assert_eq!(route(&mut e, "GET", &format!("/api/channels/{cid}")).1["capture_input"],
        "lavfi:sine=frequency=440:sample_rate=48000");

    // POST validation failures create nothing.
    let before = e.channels.len();
    for bad in [
        json!({"name":"b1","source":"SDI 1","trigger":"Manual","capture_seconds":0}),
        json!({"name":"b2","source":"SDI 1","trigger":"Manual","capture_seconds":90000}),
        json!({"name":"b3","source":"SDI 1","trigger":"Manual","capture_seconds":"5"}),
        json!({"name":"b4","source":"SDI 1","trigger":"Manual","capture_input":5}),
        json!({"name":"b5","source":"SDI 1","trigger":"Manual","capture_out":true}),
    ] {
        let (st, out) = route_with_body(&mut e, "POST", "/api/channels", &bad.to_string());
        assert_eq!(st, 400, "{bad} -> {out}");
    }
    assert_eq!(e.channels.len(), before);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn scheduled_tick_starts_ingest_worker_and_stop_kills_it() {
    let tmp = unique_tmp("tick-ingest");
    let out_file = tmp.join("tick-capture.ts");
    let mut e = CaptureEngine::new();
    let (st, ch) = route_with_body(&mut e, "POST", "/api/channels", &json!({
        "name": "Ingest Tick", "source": "SDI 1", "trigger": "Manual",
        "capture_input": "lavfi:testsrc2=size=160x90:rate=25",
        "capture_out": out_file.to_string_lossy(),
        "capture_seconds": 20
    }).to_string());
    assert_eq!(st, 201, "{ch}");
    let cid = ch["id"].as_u64().unwrap() as u32;

    // Next-day rollover job: Waiting until the scheduler tick reaches `due`.
    let opts = RecordOptions::from_json(&json!({
        "base_name": "tickcap", "timed": true, "start_timecode": "02:00:00:00", "duration_secs": 5
    })).unwrap();
    let jid = e.start_channel_recording_at_epoch(cid, &opts, 4.0 * 3600.0, 1000.0).unwrap();
    let due = e.job(jid).unwrap().scheduled_start_secs.unwrap();
    assert_eq!(due, 1000 + 86_400 - 7_200);
    assert_eq!(e.channel(cid).unwrap().state, ChannelState::Waiting);
    assert_eq!(worker_count(&mut e), 0);

    // Early tick: nothing starts, no worker is spawned.
    let (st, out) = route_with_body(&mut e, "POST", "/api/schedule/tick", &json!({"now_secs": due - 1}).to_string());
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["started"], json!([]));
    assert!(out.get("ingest").is_none(), "no ingest worker before the job is due: {out}");
    assert_eq!(worker_count(&mut e), 0);
    assert!(!out_file.exists());

    // Due tick: channel starts Recording and the bound ffmpeg ingest worker spawns.
    let (st, out) = route_with_body(&mut e, "POST", "/api/schedule/tick", &json!({"now_secs": due}).to_string());
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["started"], json!([jid]));
    let ingest = &out["ingest"][0];
    assert_eq!(ingest["channel_id"], cid);
    assert_eq!(ingest["running"], true, "{ingest}");
    assert_eq!(ingest["input"], "lavfi:testsrc2=size=160x90:rate=25");
    assert_eq!(ingest["out"], out_file.to_string_lossy().as_ref());
    let pid = ingest["pid"].as_u64().unwrap();
    assert!(pid > 0);
    let status = worker_status(&mut e);
    assert_eq!(status["count"], 1, "{status}");
    assert_eq!(status["workers"][0]["channel_id"], cid);
    assert_eq!(status["workers"][0]["running"], true);

    // The real ffmpeg worker writes MPEG-TS bytes to the configured output.
    assert!(wait_for(Duration::from_secs(10), || file_nonzero(&out_file)),
        "ingest worker did not write {}", out_file.display());
    let first_bytes = std::fs::read(&out_file).unwrap();
    assert_eq!(first_bytes.first(), Some(&0x47u8), "output should be MPEG-TS");

    // Stop: worker is removed and the ffmpeg process is killed.
    let (st, out) = route_with_body(&mut e, "POST", &format!("/api/channels/{cid}/stop"), "");
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["state"], "Pending");
    assert_eq!(out["stopped_ingest"], true, "{out}");
    assert_eq!(worker_count(&mut e), 0);
    let size_after_stop = std::fs::metadata(&out_file).map(|m| m.len()).unwrap_or(0);
    std::thread::sleep(Duration::from_millis(700));
    let size_later = std::fs::metadata(&out_file).map(|m| m.len()).unwrap_or(0);
    assert_eq!(size_after_stop, size_later, "output must stop growing after stop killed ffmpeg");

    // complete / reset keep the worker registry clean.
    let (st, out) = route_with_body(&mut e, "POST", &format!("/api/channels/{cid}/complete"), "");
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["state"], "Complete");
    let (st, out) = route_with_body(&mut e, "POST", &format!("/api/channels/{cid}/reset"), "");
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["state"], "Waiting");
    assert_eq!(out["stopped_ingest"], false);
    assert_eq!(worker_count(&mut e), 0);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn manual_record_job_start_and_workflow_run_spawn_bound_ingest() {
    let tmp = unique_tmp("start-ingest");
    let mut e = CaptureEngine::new();

    // ---- manual record with channel capture fields (no input in the request body) ----
    let out1 = tmp.join("manual.ts");
    let (st, ch) = route_with_body(&mut e, "POST", "/api/channels", &json!({
        "name": "Manual Bound", "source": "SDI 2", "trigger": "Manual",
        "capture_input": "lavfi:testsrc2=size=160x90:rate=25",
        "capture_out": out1.to_string_lossy(),
        "capture_seconds": 20
    }).to_string());
    assert_eq!(st, 201, "{ch}");
    let cid1 = ch["id"].as_u64().unwrap();
    let (st, rec) = route_with_body(&mut e, "POST", &format!("/api/channels/{cid1}/record"), "{}");
    assert_eq!(st, 200, "{rec}");
    assert_eq!(rec["state"], "Recording");
    assert_eq!(rec["ingest"]["running"], true, "{rec}");
    assert_eq!(rec["ingest"]["out"], out1.to_string_lossy().as_ref());
    assert_eq!(rec["ingest"]["input"], "lavfi:testsrc2=size=160x90:rate=25");
    assert!(wait_for(Duration::from_secs(10), || file_nonzero(&out1)));
    assert_eq!(worker_count(&mut e), 1);
    let (st, stopped) = route_with_body(&mut e, "POST", &format!("/api/channels/{cid1}/stop"), "");
    assert_eq!(st, 200, "{stopped}");
    assert_eq!(stopped["stopped_ingest"], true);
    assert_eq!(worker_count(&mut e), 0);
    let (st, done) = route_with_body(&mut e, "POST", &format!("/api/channels/{cid1}/complete"), "");
    assert_eq!(st, 200, "{done}");
    let (st, res) = route_with_body(&mut e, "POST", &format!("/api/channels/{cid1}/reset"), "");
    assert_eq!(st, 200, "{res}");

    // ---- explicit body input still works without channel capture fields ----
    let out_explicit = tmp.join("explicit.ts");
    let (st, ch2) = route_with_body(&mut e, "POST", "/api/channels", r#"{"name":"Explicit","source":"SDI 3","trigger":"Manual"}"#);
    assert_eq!(st, 201, "{ch2}");
    let cid2 = ch2["id"].as_u64().unwrap();
    let body = json!({
        "input": "lavfi:testsrc2=size=160x90:rate=25",
        "out": out_explicit.to_string_lossy(),
        "seconds": 20
    });
    let (st, rec) = route_with_body(&mut e, "POST", &format!("/api/channels/{cid2}/record"), &body.to_string());
    assert_eq!(st, 200, "{rec}");
    assert_eq!(rec["ingest"]["out"], out_explicit.to_string_lossy().as_ref());
    assert!(wait_for(Duration::from_secs(10), || file_nonzero(&out_explicit)));
    let (st, stopped) = route_with_body(&mut e, "POST", &format!("/api/channels/{cid2}/stop"), "");
    assert_eq!(st, 200);
    assert_eq!(stopped["stopped_ingest"], true);

    // ---- queue + /api/jobs/{id}/start spawns the bound ingest ----
    let out_q = tmp.join("queued.ts");
    let (st, chq) = route_with_body(&mut e, "POST", "/api/channels", &json!({
        "name": "Queued Bound", "source": "SRT 2", "trigger": "WebService",
        "capture_input": "lavfi:testsrc2=size=160x90:rate=25",
        "capture_out": out_q.to_string_lossy(),
        "capture_seconds": 20
    }).to_string());
    assert_eq!(st, 201, "{chq}");
    let cidq = chq["id"].as_u64().unwrap();
    let (st, queued) = route_with_body(&mut e, "POST", &format!("/api/channels/{cidq}/queue"), r#"{"base_name":"qjob"}"#);
    assert_eq!(st, 200, "{queued}");
    assert_eq!(worker_count(&mut e), 0, "queueing does not start recording");
    let jid = queued["job"].as_u64().unwrap();
    let (st, started) = route_with_body(&mut e, "POST", &format!("/api/jobs/{jid}/start"), "");
    assert_eq!(st, 200, "{started}");
    assert_eq!(started["state"], "Recording");
    assert_eq!(started["ingest"]["running"], true, "{started}");
    assert!(wait_for(Duration::from_secs(10), || file_nonzero(&out_q)));
    let (st, stopped) = route_with_body(&mut e, "POST", &format!("/api/channels/{cidq}/stop"), "");
    assert_eq!(st, 200);
    assert_eq!(stopped["stopped_ingest"], true);

    // ---- workflow run reuses the channel named after the workflow and starts its ingest ----
    let out_wf = tmp.join("workflow.ts");
    let (st, chw) = route_with_body(&mut e, "POST", "/api/channels", &json!({
        "name": "WF Ingest", "source": "SRT 1", "trigger": "Manual",
        "capture_input": "lavfi:testsrc2=size=160x90:rate=25",
        "capture_out": out_wf.to_string_lossy(),
        "capture_seconds": 20
    }).to_string());
    assert_eq!(st, 201, "{chw}");
    let cidw = chw["id"].as_u64().unwrap();
    let (st, wf) = route_with_body(&mut e, "POST", "/api/workflows",
        r#"{"name":"WF Ingest","source":"SRT 1","trigger":"Manual","actions":["Tape"]}"#);
    assert_eq!(st, 201, "{wf}");
    let wid = wf["id"].as_u64().unwrap();
    let (st, run) = route_with_body(&mut e, "POST", &format!("/api/workflows/{wid}/run"), r#"{"base_name":"wfr"}"#);
    assert_eq!(st, 200, "{run}");
    assert_eq!(run["channel_id"], cidw);
    assert_eq!(run["state"], "Recording");
    assert_eq!(run["ingest"]["running"], true, "{run}");
    assert_eq!(run["ingest"]["out"], out_wf.to_string_lossy().as_ref());
    assert!(wait_for(Duration::from_secs(10), || file_nonzero(&out_wf)));
    assert_eq!(worker_count(&mut e), 1);
    let (st, stopped) = route_with_body(&mut e, "POST", &format!("/api/channels/{cidw}/stop"), "");
    assert_eq!(st, 200);
    assert_eq!(stopped["stopped_ingest"], true);
    assert_eq!(worker_count(&mut e), 0);
    let _ = std::fs::remove_dir_all(&tmp);
}

fn raw_http(port: u16, method: &str, path: &str, body: Option<&str>) -> (u16, Value) {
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
    let resp_body = text.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
    (status, serde_json::from_str(resp_body).unwrap_or(Value::Null))
}

/// Test server child that is always killed and reaped when dropped (even on panic).
struct ServerGuard(Child);

impl Drop for ServerGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn spawn_server() -> (ServerGuard, u16) {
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
            let _ = child.wait();
            panic!("server did not start");
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    (ServerGuard(child), port)
}

#[test]
fn serve_loop_tick_starts_channel_ingest_worker() {
    let tmp = unique_tmp("serve-tick");
    let out_file = tmp.join("serve-tick.ts");
    let (_server, port) = spawn_server();

    let create = json!({
        "name": "Auto Ingest", "source": "SRT 3", "trigger": "CalDav",
        "capture_input": "lavfi:testsrc2=size=160x90:rate=25",
        "capture_out": out_file.to_string_lossy(),
        "capture_seconds": 20
    });
    let (st, out) = raw_http(port, "POST", "/api/channels", Some(&create.to_string()));
    assert_eq!(st, 201, "{out}");
    let cid = out["id"].as_u64().unwrap();

    // CalDAV event one second in the future: queued until the serve loop's tick_time fires.
    let real_now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let ev = json!({"event_start_secs": real_now + 1, "duration_minutes": 30, "now_secs": real_now - 10});
    let (st, ev_out) = raw_http(port, "POST", &format!("/api/channels/{cid}/caldav/event"), Some(&ev.to_string()));
    assert_eq!(st, 200, "{ev_out}");
    assert_eq!(ev_out["action"], "queued");
    assert_eq!(ev_out["state"], "Waiting");

    assert!(wait_for(Duration::from_secs(8), || {
        raw_http(port, "GET", &format!("/api/channels/{cid}"), None).1["state"] == "Recording"
    }), "serve loop did not tick the scheduled channel into Recording");

    let mut found = false;
    let mut saw_pid = 0u64;
    assert!(wait_for(Duration::from_secs(8), || {
        let (_, status) = raw_http(port, "POST", "/api/ingest/worker", Some(r#"{"action":"status"}"#));
        if let Some(w) = status["workers"].as_array().and_then(|a| a.iter().find(|w| w["channel_id"] == cid)) {
            saw_pid = w["pid"].as_u64().unwrap_or(0);
            found = w["running"] == true && w["out"] == out_file.to_string_lossy().as_ref();
        }
        found
    }), "serve loop tick did not spawn the bound ingest worker");
    assert!(saw_pid > 0);
    assert!(wait_for(Duration::from_secs(10), || file_nonzero(&out_file)),
        "serve-loop ingest worker did not write {}", out_file.display());

    let (st, stopped) = raw_http(port, "POST", &format!("/api/channels/{cid}/stop"), None);
    assert_eq!(st, 200, "{stopped}");
    assert_eq!(stopped["state"], "Pending");
    assert_eq!(stopped["stopped_ingest"], true);
    let (_, status) = raw_http(port, "POST", "/api/ingest/worker", Some(r#"{"action":"status"}"#));
    assert_eq!(status["count"], 0, "{status}");
    let size_after_stop = std::fs::metadata(&out_file).map(|m| m.len()).unwrap_or(0);
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(size_after_stop, std::fs::metadata(&out_file).map(|m| m.len()).unwrap_or(0));

    let _ = std::fs::remove_dir_all(&tmp);
}

// ---------------- 2. Mimir webproxy mapping ----------------

#[test]
fn mimir_routes_expose_highres_webproxy_and_thumbnail_files() {
    let tmp = unique_tmp("mimir-api");
    let src = tmp.join("source.ts");
    let status = Command::new(ffmpeg_bin())
        .args([
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25:duration=4",
            "-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=48000:duration=4",
            "-c:v", "mpeg2video", "-c:a", "mp2", "-f", "mpegts",
        ])
        .arg(&src)
        .status()
        .expect("ffmpeg available");
    assert!(status.success());

    let out_dir = tmp.join("mimir-out");
    let mut e = CaptureEngine::new();
    let (st, started) = route_with_body(&mut e, "POST", "/api/mimir/start", &json!({
        "base_name": "highres", "source_file": src.to_string_lossy(), "out_dir": out_dir.to_string_lossy()
    }).to_string());
    assert_eq!(st, 200, "{started}");
    assert_eq!(started["recording"], true);
    let real = &started["real"];
    assert_eq!(real["ok"], true, "{real}");
    let segs = real["segments"].as_array().unwrap();
    let proxies = real["webproxy_segments"].as_array().unwrap();
    let thumbs = real["thumbnails"].as_array().unwrap();
    assert!(segs.len() >= 2, "{segs:?}");
    assert!(proxies.len() >= 2, "webproxy segments missing: {proxies:?}");
    assert!(!thumbs.is_empty());
    assert_eq!(real["webproxy"]["width"], 640);
    assert_eq!(real["webproxy"]["height"], 360);
    assert!(out_dir.join(segs[0].as_str().unwrap()).metadata().unwrap().len() > 1000);
    assert!(out_dir.join(proxies[0].as_str().unwrap()).metadata().unwrap().len() > 500);

    // emit #0 maps the highres file, the webproxy file and the thumbnail.
    let (st, seg0) = route_with_body(&mut e, "POST", "/api/mimir/emit", "");
    assert_eq!(st, 200, "{seg0}");
    assert_eq!(seg0["index"], 0);
    assert_eq!(seg0["highres"], "highres.000000.ts");
    assert_eq!(seg0["webproxy"], "webproxy.000000.ts");
    assert_eq!(seg0["thumbnail"], "live.00000.jpg");
    assert_eq!(seg0["file"], "highres.000000.ts");
    assert_eq!(seg0["webproxy_file"], "webproxy.000000.ts");
    assert_eq!(seg0["thumbnail_file"], "live.00000.jpg");
    assert!(file_nonzero(&out_dir.join(seg0["file"].as_str().unwrap())));
    assert!(file_nonzero(&out_dir.join(seg0["webproxy_file"].as_str().unwrap())));
    assert!(file_nonzero(&out_dir.join(seg0["thumbnail_file"].as_str().unwrap())));

    // emit #1 maps the next segment/proxy/thumbnail (real files must exist and be nonempty).
    let (st, seg1) = route_with_body(&mut e, "POST", "/api/mimir/emit", "");
    assert_eq!(st, 200, "{seg1}");
    assert_eq!(seg1["file"], "highres.000001.ts");
    assert_eq!(seg1["webproxy_file"], "webproxy.000001.ts");
    assert!(file_nonzero(&out_dir.join("highres.000001.ts")));
    assert!(file_nonzero(&out_dir.join("webproxy.000001.ts")));

    let (st, stopped) = route_with_body(&mut e, "POST", "/api/mimir/stop", "");
    assert_eq!(st, 200);
    assert_eq!(stopped["recording"], false);
    let _ = std::fs::remove_dir_all(&tmp);
}

// ---------------- 4. SubClipAssemble render endpoint ----------------

#[test]
fn assemble_render_route_trims_concats_and_inserts_canvas() {
    let tmp = unique_tmp("assemble-api");
    let clip0 = tmp.join("clip0.mp4");
    let clip1 = tmp.join("clip1.mp4");
    make_clip(&clip0, 1.5, true, "160x90");
    make_clip(&clip1, 1.5, true, "160x90");
    let out = tmp.join("assembled.mp4");
    let mut e = CaptureEngine::new();

    let body = json!({
        "clips": [
            {"path": clip0.to_string_lossy(), "start": 0.2, "end": 0.9},
            {"canvas": 0.5},
            {"path": clip1.to_string_lossy(), "start": 0.0, "end": 0.8}
        ],
        "out": out.to_string_lossy()
    });
    let (st, report) = route_with_body(&mut e, "POST", "/api/assemble/render", &body.to_string());
    assert_eq!(st, 200, "{report}");
    assert_eq!(report["ok"], true);
    assert_eq!(report["clip_count"], 2);
    assert_eq!(report["canvas_count"], 1);
    assert_eq!(report["expected_duration_secs"], 2.0);
    assert_eq!(report["canvas"]["width"], 160);
    assert_eq!(report["canvas"]["height"], 90);
    assert!(report["size_bytes"].as_u64().unwrap() > 2000, "{report}");
    let duration = probe_duration(&out);
    assert!((1.7..=2.4).contains(&duration), "assembled duration {duration}");
    let reported = report["duration_secs"].as_f64().unwrap_or(0.0);
    assert!((1.7..=2.4).contains(&reported), "reported duration {reported}");

    // Validation and error mapping.
    for bad in [
        "", "[]", "{}", "{",
        r#"{"clips":[],"out":"x.mp4"}"#,
        r#"{"clips":[{"path":"x.mp4"}],"out":""}"#,
        r#"{"clips":[{"path":"x.mp4","start":2,"end":1}],"out":"x.mp4"}"#,
        r#"{"clips":[{"canvas":-1}],"out":"x.mp4"}"#,
    ] {
        let (st, out_json) = route_with_body(&mut e, "POST", "/api/assemble/render", bad);
        assert_eq!(st, 400, "{bad:?} -> {out_json}");
        assert!(out_json["error"].is_string());
    }
    let missing = json!({"clips": [{"path": tmp.join("missing.mp4").to_string_lossy()}], "out": tmp.join("m.mp4").to_string_lossy()});
    let (st, out_json) = route_with_body(&mut e, "POST", "/api/assemble/render", &missing.to_string());
    assert_eq!(st, 400, "{out_json}");
    assert!(out_json["error"].as_str().unwrap().contains("not found"));
    let _ = std::fs::remove_dir_all(&tmp);
}
