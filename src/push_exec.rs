//! Real CapturePush uploader: worker pool performing HTTP `PUT`s from disk,
//! directory-watch filtering and Mimir prior-segment scheduling.

use std::collections::{BTreeMap, VecDeque};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

/// Minimal HTTP/1.1 PUT over a fresh TCP connection. Returns the status code.
pub fn http_put(url: &str, body: &[u8], attempts: u32) -> Result<(u16, u32), String> {
    let rest = url.strip_prefix("http://").ok_or("only http:// URLs are supported")?;
    let (hostport, path) = match rest.split_once('/') {
        Some((h, p)) => (h, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    let mut last_err = String::new();
    let tries = attempts.max(1);
    for attempt in 1..=tries {
        let mut stream = match TcpStream::connect(hostport) {
            Ok(s) => s,
            Err(e) => {
                last_err = format!("connect {hostport}: {e}");
                continue;
            }
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
        let req_head = format!(
            "PUT {path} HTTP/1.1\r\nHost: {hostport}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        if let Err(e) = stream.write_all(req_head.as_bytes()).and_then(|_| stream.write_all(body)) {
            last_err = format!("write: {e}");
            continue;
        }
        let mut resp = Vec::new();
        let _ = stream.read_to_end(&mut resp);
        let text = String::from_utf8_lossy(&resp);
        let status = text
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok());
        match status {
            Some(code) if (200..300).contains(&code) => return Ok((code, attempt)),
            Some(code) => {
                last_err = format!("HTTP {code}");
                if (400..500).contains(&code) && code != 408 && code != 429 {
                    return Err(last_err);
                }
            }
            None => last_err = "empty or malformed response".to_string(),
        }
    }
    Err(last_err)
}

/// Upload `(local_path, key)` pairs with a bounded worker pool. Each file is
/// PUT to `<base_url>/<key>`. Returns per-file results plus summary counts.
pub fn run_uploads(files: &[(PathBuf, String)], base_url: &str, workers: usize) -> Value {
    let workers = workers.clamp(1, 64);
    let queue: Arc<Mutex<VecDeque<usize>>> = Arc::new(Mutex::new((0..files.len()).collect()));
    let results: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(
        (0..files.len()).map(|_| Value::Null).collect(),
    ));
    let base = base_url.trim_end_matches('/').to_string();
    let files = Arc::new(files.to_vec());
    let mut handles = Vec::new();
    for _ in 0..workers {
        let queue = Arc::clone(&queue);
        let results = Arc::clone(&results);
        let files = Arc::clone(&files);
        let base = base.clone();
        handles.push(std::thread::spawn(move || loop {
            let idx = {
                let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                match q.pop_front() {
                    Some(i) => i,
                    None => break,
                }
            };
            let (path, key) = &files[idx];
            let url = format!("{base}/{}", key.trim_start_matches('/'));
            let outcome = match std::fs::read(path) {
                Err(e) => json!({"ok": false, "path": path.display().to_string(), "key": key, "error": format!("read: {e}")}),
                Ok(bytes) => match http_put(&url, &bytes, 3) {
                    Ok((status, attempts)) => json!({
                        "ok": true, "path": path.display().to_string(), "key": key,
                        "url": url, "status": status, "attempts": attempts, "bytes": bytes.len(),
                    }),
                    Err(e) => json!({"ok": false, "path": path.display().to_string(), "key": key, "url": url, "error": e}),
                },
            };
            results.lock().unwrap_or_else(|e| e.into_inner())[idx] = outcome;
        }));
    }
    for h in handles {
        let _ = h.join();
    }
    let items = results.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let succeeded = items.iter().filter(|v| v["ok"] == true).count();
    json!({
        "ok": succeeded == items.len(),
        "workers": workers,
        "total": items.len(),
        "succeeded": succeeded,
        "failed": items.len() - succeeded,
        "items": items,
    })
}

/// Directory-watch filter: only `.m3u8` / `.mpd` files, relative paths sorted.
pub fn scan_watch_files(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    if name.ends_with(".m3u8") || name.ends_with(".mpd") {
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MimirName {
    pub prefix: String,
    pub index: u32,
    pub ext: String,
}

/// Parse names like `highres.000042.ts` / `live.00000.jpg`.
pub fn parse_mimir_name(name: &str) -> Option<MimirName> {
    let (stem, ext) = name.rsplit_once('.')?;
    if ext != "ts" && ext != "jpg" {
        return None;
    }
    let (prefix, digits) = stem.rsplit_once('.')?;
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(MimirName {
        prefix: prefix.to_string(),
        index: digits.parse().ok()?,
        ext: ext.to_string(),
    })
}

/// Plan the files a newly observed batch should enqueue.
///
/// * `.jpg` files are enqueued directly.
/// * On first (initial) scan, per prefix group every `.ts` except the newest is
///   enqueued; on later scans, a newly seen `prefix.N.ts` enqueues up to the 5
///   missing previous segments (`N-1`..`N-5`) and skips the current file.
/// * Result is sorted case-insensitively and de-duplicated.
pub fn plan_mimir_pending(known: &[String], new_files: &[String], initial: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // Directories: `.jpg` files are always enqueued when new (or on initial scan).
    for name in new_files {
        if let Some(m) = parse_mimir_name(name) {
            if m.ext == "jpg" {
                out.push(name.clone());
            }
        }
    }
    if initial {
        let mut groups: BTreeMap<String, Vec<u32>> = BTreeMap::new();
        for name in known.iter().chain(new_files.iter()) {
            if let Some(m) = parse_mimir_name(name) {
                if m.ext == "ts" {
                    groups.entry(m.prefix).or_default().push(m.index);
                }
            }
        }
        for (prefix, mut indices) in groups {
            indices.sort_unstable();
            indices.dedup();
            let Some(&max) = indices.last() else { continue };
            for i in indices {
                if i != max {
                    out.push(format!("{prefix}.{i:06}.ts"));
                }
            }
        }
    } else {
        // A newly observed `prefix.N.ts` skips itself and enqueues up to 5 missing
        // previous segments.
        for name in new_files {
            let Some(m) = parse_mimir_name(name) else { continue };
            if m.ext != "ts" {
                continue;
            }
            for back in 1..=5u32 {
                if let Some(prev) = m.index.checked_sub(back) {
                    let prev_name = format!("{}.{prev:06}.ts", m.prefix);
                    if !known.contains(&prev_name) && !out.contains(&prev_name) {
                        out.push(prev_name);
                    }
                }
            }
        }
    }
    let mut dedup: Vec<String> = Vec::new();
    for n in out {
        if !dedup.contains(&n) {
            dedup.push(n);
        }
    }
    dedup.sort_by(|a, b| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()));
    dedup
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn parses_mimir_names() {
        assert_eq!(
            parse_mimir_name("highres.000042.ts"),
            Some(MimirName { prefix: "highres".into(), index: 42, ext: "ts".into() })
        );
        assert_eq!(parse_mimir_name("live.00000.jpg").unwrap().index, 0);
        assert!(parse_mimir_name("index.m3u8").is_none());
        assert!(parse_mimir_name("highres.ts").is_none());
    }

    #[test]
    fn mimir_initial_and_incremental_scheduling() {
        let files: Vec<String> = ["highres.000000.ts", "highres.000001.ts", "highres.000002.ts", "live.00000.jpg"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let initial = plan_mimir_pending(&[], &files, true);
        assert_eq!(initial, vec!["highres.000000.ts", "highres.000001.ts", "live.00000.jpg"]);
        // New segment 5 appears: enqueue missing previous ones (0,1,2 exist in known; 3,4 missing).
        let known: Vec<String> = ["highres.000000.ts", "highres.000002.ts", "highres.000005.ts", "live.00000.jpg"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let new = vec!["highres.000005.ts".to_string()];
        let inc = plan_mimir_pending(&known, &new, false);
        assert_eq!(inc, vec!["highres.000001.ts", "highres.000003.ts", "highres.000004.ts"]);
    }

    #[test]
    fn directory_scan_filters_manifests() {
        let tmp = std::env::temp_dir().join(format!("oc-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("sub")).unwrap();
        for name in ["index.m3u8", "sub/manifest.mpd", "seg.ts", "note.txt"] {
            std::fs::write(tmp.join(name), b"x").unwrap();
        }
        let found = scan_watch_files(&tmp);
        assert_eq!(found, vec!["index.m3u8", "sub/manifest.mpd"]);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn worker_pool_uploads_files_over_http_put() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let received: Arc<Mutex<Vec<(String, usize)>>> = Arc::new(Mutex::new(Vec::new()));
        let recv_clone = Arc::clone(&received);
        let server = std::thread::spawn(move || {
            for _ in 0..12 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = Vec::new();
                let mut tmp = [0u8; 1024];
                // Read until headers + content-length body arrive.
                let mut header_end = None;
                let mut content_len = 0usize;
                loop {
                    let n = stream.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if header_end.is_none() {
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = Some(pos + 4);
                            let head = String::from_utf8_lossy(&buf[..pos]);
                            for line in head.lines() {
                                if line.to_ascii_lowercase().starts_with("content-length:") {
                                    content_len = line.split(':').nth(1).unwrap_or("0").trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                    if let Some(he) = header_end {
                        if buf.len() >= he + content_len {
                            break;
                        }
                    }
                }
                let he = header_end.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..he]);
                let path = head.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("").to_string();
                recv_clone.lock().unwrap().push((path, content_len));
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
            }
        });
        let tmp = std::env::temp_dir().join(format!("oc-upload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let mut files = Vec::new();
        for i in 0..12 {
            let p = tmp.join(format!("seg{i:02}.ts"));
            std::fs::write(&p, vec![i as u8; 100 + i]).unwrap();
            files.push((p, format!("pkg/seg{i:02}.ts")));
        }
        let report = run_uploads(&files, &format!("http://{addr}"), 32);
        server.join().unwrap();
        assert_eq!(report["total"], 12);
        assert_eq!(report["succeeded"], 12);
        assert_eq!(report["failed"], 0);
        assert_eq!(report["workers"], 32);
        let got = received.lock().unwrap().clone();
        assert_eq!(got.len(), 12);
        assert!(got.contains(&("/pkg/seg00.ts".to_string(), 100)));
        assert!(got.contains(&("/pkg/seg11.ts".to_string(), 111)));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
