//! Background CapturePush directory monitor: watches a directory tree for new
//! `.m3u8` / `.mpd` manifests and uploads each once with HTTP `PUT` to
//! `<base_url>/<relative_path>`.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use crate::push_exec::{http_put, scan_watch_files};

pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_millis(500);

/// One scan pass: upload any manifest not yet in `seen`. Returns reports for
/// files attempted in this pass. Successful uploads are added to `seen`; failed
/// ones stay unseen so the next pass retries them.
pub fn sync_once(dir: &Path, seen: &mut HashSet<String>, base_url: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for rel in scan_watch_files(dir) {
        if seen.contains(&rel) {
            continue;
        }
        let path = dir.join(&rel);
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                out.push(json!({"ok": false, "key": rel, "error": format!("read: {e}")}));
                continue;
            }
        };
        let url = format!("{}/{}", base_url.trim_end_matches('/'), rel);
        match http_put(&url, &bytes, 2) {
            Ok((status, attempts)) => {
                seen.insert(rel.clone());
                out.push(json!({"ok": true, "key": rel, "status": status, "attempts": attempts, "bytes": bytes.len()}));
            }
            Err(e) => out.push(json!({"ok": false, "key": rel, "error": e})),
        }
    }
    out
}

/// Spawn the monitor thread. Stop it by setting the returned flag.
pub fn spawn_daemon(dir: String, base_url: String, interval: Duration) -> (Arc<AtomicBool>, std::thread::JoinHandle<()>) {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_t = Arc::clone(&stop);
    let handle = std::thread::spawn(move || {
        let mut seen = HashSet::new();
        let dir = std::path::PathBuf::from(dir);
        while !stop_t.load(Ordering::SeqCst) {
            let reports = sync_once(&dir, &mut seen, &base_url);
            for report in reports {
                if report["ok"] != true {
                    eprintln!("opencapture push daemon: upload failed: {report}");
                }
            }
            let mut slept = Duration::ZERO;
            while slept < interval && !stop_t.load(Ordering::SeqCst) {
                let step = Duration::from_millis(50).min(interval - slept);
                std::thread::sleep(step);
                slept += step;
            }
        }
    });
    (stop, handle)
}

/// Start the push daemon when `OC_CAPTURE_PUSH_DIR` and `OC_CAPTURE_PUSH_URL`
/// are both set. Returns the stop flag/handle when started.
pub fn maybe_spawn_from_env() -> Option<(Arc<AtomicBool>, std::thread::JoinHandle<()>)> {
    let dir = std::env::var("OC_CAPTURE_PUSH_DIR").ok().filter(|s| !s.trim().is_empty())?;
    let url = std::env::var("OC_CAPTURE_PUSH_URL").ok().filter(|s| !s.trim().is_empty())?;
    let interval_ms = std::env::var("OC_CAPTURE_PUSH_INTERVAL_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(500)
        .max(50);
    Some(spawn_daemon(dir, url, Duration::from_millis(interval_ms)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Mutex;

    #[test]
    fn daemon_sync_uploads_new_manifests_once() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let got: Arc<Mutex<Vec<(String, usize)>>> = Arc::new(Mutex::new(Vec::new()));
        let got_c = Arc::clone(&got);
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = Vec::new();
                let mut tmp = [0u8; 1024];
                let mut he = None;
                let mut cl = 0usize;
                loop {
                    let n = stream.read(&mut tmp).unwrap_or(0);
                    if n == 0 { break; }
                    buf.extend_from_slice(&tmp[..n]);
                    if he.is_none() {
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            he = Some(pos + 4);
                            let head = String::from_utf8_lossy(&buf[..pos]);
                            for line in head.lines() {
                                if line.to_ascii_lowercase().starts_with("content-length:") {
                                    cl = line.split(':').nth(1).unwrap().trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                    if let Some(h) = he { if buf.len() >= h + cl { break; } }
                }
                let h = he.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..h]);
                let path = head.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("").to_string();
                let body_len = buf.len().saturating_sub(h);
                got_c.lock().unwrap().push((path, body_len));
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        let tmp = std::env::temp_dir().join(format!("oc-push-daemon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("sub")).unwrap();
        std::fs::write(tmp.join("index.m3u8"), b"#EXTM3U\n").unwrap();
        std::fs::write(tmp.join("sub/live.mpd"), b"<MPD/>").unwrap();
        std::fs::write(tmp.join("seg.ts"), b"ignored").unwrap();
        let base = format!("http://{addr}");
        let mut seen = HashSet::new();
        let first = sync_once(&tmp, &mut seen, &base);
        assert_eq!(first.len(), 2);
        assert!(first.iter().all(|r| r["ok"] == true), "{first:?}");
        // Second pass uploads nothing new.
        assert!(sync_once(&tmp, &mut seen, &base).is_empty());
        server.join().unwrap();
        let got = got.lock().unwrap().clone();
        assert_eq!(got.len(), 2);
        assert!(got.contains(&("/index.m3u8".to_string(), 8)));
        assert!(got.contains(&("/sub/live.mpd".to_string(), 6)));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn spawned_daemon_uploads_in_background_and_stops() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut tmp = [0u8; 2048];
            let _ = stream.read(&mut tmp);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        });
        let tmp = std::env::temp_dir().join(format!("oc-push-spawn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("index.m3u8"), b"#EXTM3U\n").unwrap();
        let (stop, handle) = spawn_daemon(
            tmp.to_string_lossy().to_string(),
            format!("http://{addr}"),
            Duration::from_millis(100),
        );
        std::thread::sleep(Duration::from_millis(400));
        stop.store(true, Ordering::SeqCst);
        handle.join().unwrap();
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
