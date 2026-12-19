//! Background CapturePush directory monitor: watches a directory tree for new
//! `.m3u8` / `.mpd` manifests and Mimir `.ts` / `.jpg` files and uploads each once
//! with HTTP `PUT` to `<base_url>/<relative_path>`.
//!
//! Mimir scheduling follows the captured `push_exec::plan_mimir_pending` rules:
//! the initial scan skips the newest `.ts` per prefix group (enqueuing the older
//! ones and every `.jpg`); a newly observed `prefix.N.ts` enqueues up to 5 missing
//! previous segments (`N-1..N-5`) and skips the current file; `.jpg` files are
//! enqueued directly.  Successful uploads are de-duplicated through `seen`, failed
//! Mimir uploads stay pending for the next pass, and failed manifests stay unseen
//! so they are retried.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use crate::push_exec::{http_put, plan_mimir_pending, scan_watch_files};

pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_millis(500);

/// Mimir-only extensions monitored in addition to HLS/DASH manifests.
pub const MIMIR_EXTENSIONS: [&str; 2] = [".ts", ".jpg"];

/// Recursive scan for Mimir segment/thumbnail files (`.ts`, `.jpg`), relative
/// paths with `/` separators, sorted.
pub fn scan_mimir_files(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    let lower = name.to_ascii_lowercase();
                    if MIMIR_EXTENSIONS.iter().any(|ext| lower.ends_with(ext)) {
                        if let Ok(rel) = path.strip_prefix(root) {
                            out.push(rel.to_string_lossy().replace('\\', "/"));
                        }
                    }
                }
            }
        }
    }
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// Persistent monitor state between scan passes.
#[derive(Debug, Default, Clone)]
pub struct SyncState {
    /// Relative paths already uploaded (manifests and Mimir files) — de-dupe set.
    pub seen: HashSet<String>,
    /// Mimir files already observed on disk (used to detect new arrivals).
    pub mimir_observed: HashSet<String>,
    /// Mimir names already scheduled/handled (the `known` list for `plan_mimir_pending`).
    pub mimir_queued: Vec<String>,
    /// Mimir files scheduled for upload that have not succeeded yet.
    pub mimir_pending: Vec<String>,
    /// True after the first Mimir pass (the initial scan skips the newest `.ts` per prefix).
    pub mimir_initialized: bool,
}

fn upload_one(dir: &Path, base_url: &str, rel: &str, attempts: u32) -> Result<(u16, u32, usize), String> {
    let path = dir.join(rel);
    let bytes = std::fs::read(&path).map_err(|e| format!("read: {e}"))?;
    let url = format!("{}/{}", base_url.trim_end_matches('/'), rel);
    let (status, used) = http_put(&url, &bytes, attempts)?;
    Ok((status, used, bytes.len()))
}

/// One scan pass: upload any manifest or Mimir file not yet in `state.seen`,
/// scheduling Mimir files with `plan_mimir_pending`.  Returns reports for files
/// attempted in this pass; successful uploads are added to `seen`, failed Mimir
/// files stay pending and failed manifests stay unseen so the next pass retries them.
pub fn sync_once(dir: &Path, state: &mut SyncState, base_url: &str) -> Vec<Value> {
    let mut out = Vec::new();

    // ---- HLS/DASH manifests (`.m3u8` / `.mpd`) ----
    for rel in scan_watch_files(dir) {
        if state.seen.contains(&rel) {
            continue;
        }
        match upload_one(dir, base_url, &rel, 2) {
            Ok((status, attempts, bytes)) => {
                state.seen.insert(rel.clone());
                out.push(json!({
                    "ok": true, "kind": "manifest", "key": rel,
                    "status": status, "attempts": attempts, "bytes": bytes,
                }));
            }
            Err(e) => out.push(json!({"ok": false, "kind": "manifest", "key": rel, "error": e})),
        }
    }

    // ---- Mimir segments and thumbnails (`.ts` / `.jpg`) ----
    let files = scan_mimir_files(dir);
    let new_files: Vec<String> = files
        .iter()
        .filter(|f| !state.mimir_observed.contains(*f))
        .cloned()
        .collect();
    if !new_files.is_empty() {
        let initial = !state.mimir_initialized;
        let planned = plan_mimir_pending(&state.mimir_queued, &new_files, initial);
        for name in planned {
            if !state.mimir_queued.contains(&name) {
                state.mimir_queued.push(name.clone());
            }
            if !state.mimir_pending.contains(&name) {
                state.mimir_pending.push(name);
            }
        }
        state.mimir_initialized = true;
        for name in &new_files {
            state.mimir_observed.insert(name.clone());
        }
    }
    if !state.mimir_pending.is_empty() {
        let pending = std::mem::take(&mut state.mimir_pending);
        let mut still_pending = Vec::new();
        for rel in pending {
            if state.seen.contains(&rel) {
                continue;
            }
            if !dir.join(&rel).is_file() {
                // Scheduled prior name that never materialized on disk: drop it.
                continue;
            }
            match upload_one(dir, base_url, &rel, 2) {
                Ok((status, attempts, bytes)) => {
                    state.seen.insert(rel.clone());
                    out.push(json!({
                        "ok": true, "kind": "mimir", "key": rel,
                        "status": status, "attempts": attempts, "bytes": bytes,
                    }));
                }
                Err(e) => {
                    out.push(json!({"ok": false, "kind": "mimir", "key": rel, "error": e}));
                    still_pending.push(rel);
                }
            }
        }
        state.mimir_pending = still_pending;
    }
    out
}

/// Spawn the monitor thread. Stop it by setting the returned flag.
pub fn spawn_daemon(dir: String, base_url: String, interval: Duration) -> (Arc<AtomicBool>, std::thread::JoinHandle<()>) {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_t = Arc::clone(&stop);
    let handle = std::thread::spawn(move || {
        let mut state = SyncState::default();
        let dir = std::path::PathBuf::from(dir);
        while !stop_t.load(Ordering::SeqCst) {
            let reports = sync_once(&dir, &mut state, &base_url);
            for report in reports {
                if report["ok"] != true {
                    eprintln!("opencapture push daemon: upload failed: {report}");
                }
            }
            let mut slept = Duration::ZERO;
            let interval = interval.max(Duration::from_millis(10));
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
    let raw_url = std::env::var("OC_CAPTURE_PUSH_URL").ok().filter(|s| !s.trim().is_empty())?;
    let url = match crate::push_exec::validate_http_url(&raw_url) {
        Ok(u) => u,
        Err(e) => {
            eprintln!("opencapture: ignoring OC_CAPTURE_PUSH_URL: {e}");
            return None;
        }
    };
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

    /// Loopback HTTP PUT mock: records `(path, body)` for every upload and answers 200.
    struct PutServer {
        addr: std::net::SocketAddr,
        got: Arc<Mutex<Vec<(String, Vec<u8>)>>>,
        stop: Arc<AtomicBool>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    impl PutServer {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let addr = listener.local_addr().unwrap();
            let got: Arc<Mutex<Vec<(String, Vec<u8>)>>> = Arc::new(Mutex::new(Vec::new()));
            let stop = Arc::new(AtomicBool::new(false));
            let got_c = Arc::clone(&got);
            let stop_c = Arc::clone(&stop);
            let handle = std::thread::spawn(move || loop {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let mut buf = Vec::new();
                        let mut tmp = [0u8; 4096];
                        let mut header_end = None;
                        let mut content_len = 0usize;
                        loop {
                            let n = match stream.read(&mut tmp) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => n,
                            };
                            buf.extend_from_slice(&tmp[..n]);
                            if header_end.is_none() {
                                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                    header_end = Some(pos + 4);
                                    let head = String::from_utf8_lossy(&buf[..pos]);
                                    for line in head.lines() {
                                        if line.to_ascii_lowercase().starts_with("content-length:") {
                                            content_len = line.split(':').nth(1).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
                                        }
                                    }
                                }
                            }
                            if let Some(h) = header_end {
                                if buf.len() >= h + content_len {
                                    break;
                                }
                                if buf.len() > 128 * 1024 * 1024 {
                                    break;
                                }
                            }
                        }
                        let Some(h) = header_end else { continue; };
                        let head = String::from_utf8_lossy(&buf[..h]);
                        let path = head.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("").to_string();
                        let end = (h + content_len).min(buf.len());
                        got_c.lock().unwrap().push((path, buf[h..end].to_vec()));
                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        if stop_c.load(Ordering::SeqCst) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            });
            Self { addr, got, stop, handle: Some(handle) }
        }

        fn base(&self) -> String {
            format!("http://{}", self.addr)
        }

        fn take(&self) -> Vec<(String, Vec<u8>)> {
            let mut g = self.got.lock().unwrap();
            std::mem::take(&mut *g)
        }

        fn finish(mut self) -> Vec<(String, Vec<u8>)> {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
            self.take()
        }
    }

    impl Drop for PutServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }

    fn unique_tmp(tag: &str) -> std::path::PathBuf {
        use std::sync::atomic::AtomicU64;
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!("oc-push-{tag}-{}-{n}", std::process::id()))
    }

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
        let tmp = unique_tmp("daemon");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("sub")).unwrap();
        std::fs::write(tmp.join("index.m3u8"), b"#EXTM3U\n").unwrap();
        std::fs::write(tmp.join("sub/live.mpd"), b"<MPD/>").unwrap();
        std::fs::write(tmp.join("seg.ts"), b"ignored").unwrap();
        let base = format!("http://{addr}");
        let mut state = SyncState::default();
        let first = sync_once(&tmp, &mut state, &base);
        assert_eq!(first.len(), 2, "{first:?}");
        assert!(first.iter().all(|r| r["ok"] == true && r["kind"] == "manifest"), "{first:?}");
        // Second pass uploads nothing new.
        assert!(sync_once(&tmp, &mut state, &base).is_empty());
        server.join().unwrap();
        let got = got.lock().unwrap().clone();
        assert_eq!(got.len(), 2);
        assert!(got.contains(&("/index.m3u8".to_string(), 8)));
        assert!(got.contains(&("/sub/live.mpd".to_string(), 6)));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn daemon_sync_uploads_mimir_segments_with_prior_scheduling() {
        let server = PutServer::start();
        let tmp = unique_tmp("mimir");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("index.m3u8"), b"#EXTM3U\n").unwrap();
        for i in 0..3u32 {
            std::fs::write(tmp.join(format!("highres.{i:06}.ts")), format!("H{i}")).unwrap();
            std::fs::write(tmp.join(format!("webproxy.{i:06}.ts")), format!("P{i}")).unwrap();
        }
        std::fs::write(tmp.join("live.00000.jpg"), b"J0").unwrap();
        std::fs::write(tmp.join("notes.txt"), b"ignored").unwrap();

        let mut state = SyncState::default();
        let first = sync_once(&tmp, &mut state, &server.base());
        // manifest + older highres (0,1) + older webproxy (0,1) + direct jpg; newest .ts skipped.
        assert_eq!(first.len(), 6, "{first:?}");
        assert!(first.iter().all(|r| r["ok"] == true), "{first:?}");
        let mut first_keys: Vec<String> = first.iter().map(|r| r["key"].as_str().unwrap().to_string()).collect();
        first_keys.sort();
        assert_eq!(first_keys, vec![
            "highres.000000.ts", "highres.000001.ts", "index.m3u8", "live.00000.jpg",
            "webproxy.000000.ts", "webproxy.000001.ts",
        ]);
        let got_first = server.take();
        assert_eq!(got_first.len(), 6);
        assert!(got_first.contains(&("/index.m3u8".to_string(), b"#EXTM3U\n".to_vec())));
        assert!(got_first.contains(&("/highres.000000.ts".to_string(), b"H0".to_vec())));
        assert!(got_first.contains(&("/highres.000001.ts".to_string(), b"H1".to_vec())));
        assert!(got_first.contains(&("/webproxy.000000.ts".to_string(), b"P0".to_vec())));
        assert!(got_first.contains(&("/webproxy.000001.ts".to_string(), b"P1".to_vec())));
        assert!(got_first.contains(&("/live.00000.jpg".to_string(), b"J0".to_vec())));
        // Nothing new on a second pass (dedupe via seen).
        assert!(sync_once(&tmp, &mut state, &server.base()).is_empty());

        // A new segment 000003 appears: enqueue the missing previous segments (000002, the
        // previously skipped newest), skip the current 000003, and upload the new jpg directly.
        std::fs::write(tmp.join("highres.000003.ts"), b"H3").unwrap();
        std::fs::write(tmp.join("webproxy.000003.ts"), b"P3").unwrap();
        std::fs::write(tmp.join("live.00001.jpg"), b"J1").unwrap();
        let second = sync_once(&tmp, &mut state, &server.base());
        let mut second_keys: Vec<String> = second.iter().map(|r| r["key"].as_str().unwrap().to_string()).collect();
        second_keys.sort();
        assert_eq!(second_keys, vec![
            "highres.000002.ts", "live.00001.jpg", "webproxy.000002.ts",
        ]);
        let got_second = server.take();
        assert_eq!(got_second.len(), 3);
        assert!(got_second.contains(&("/highres.000002.ts".to_string(), b"H2".to_vec())));
        assert!(got_second.contains(&("/webproxy.000002.ts".to_string(), b"P2".to_vec())));
        assert!(got_second.contains(&("/live.00001.jpg".to_string(), b"J1".to_vec())));
        // Current segment 000003 and seen files are not re-uploaded.
        assert!(sync_once(&tmp, &mut state, &server.base()).is_empty());

        // Next segment 000004 makes 000003 eligible as a prior segment.
        std::fs::write(tmp.join("highres.000004.ts"), b"H4").unwrap();
        std::fs::write(tmp.join("webproxy.000004.ts"), b"P4").unwrap();
        let third = sync_once(&tmp, &mut state, &server.base());
        let mut third_keys: Vec<String> = third.iter().map(|r| r["key"].as_str().unwrap().to_string()).collect();
        third_keys.sort();
        assert_eq!(third_keys, vec!["highres.000003.ts", "webproxy.000003.ts"]);
        let got_third = server.take();
        assert_eq!(got_third.len(), 2);
        assert!(sync_once(&tmp, &mut state, &server.base()).is_empty());

        let all: Vec<(String, Vec<u8>)> = got_first.into_iter().chain(got_second).chain(got_third).collect();
        assert_eq!(all.len(), 11, "6 + 3 + 2 uploads total: {all:?}");
        for (path, body) in &all {
            assert!(path.starts_with('/'), "key must be root-relative: {path}");
            assert!(!path.contains("/notes.txt"), "non-Mimir files are ignored");
            assert!(!path.contains("000004.ts"), "the current newest segment stays for the next arrival");
            assert!(!body.is_empty(), "uploaded body for {path} must not be empty");
        }
        assert!(server.finish().is_empty());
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
        let tmp = unique_tmp("spawn");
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
