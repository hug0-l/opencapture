//! Real CapturePush uploader: worker pool performing HTTP/HTTPS `PUT`s from disk
//! (ureq + rustls, verified TLS with public roots or an optional custom CA PEM),
//! directory-watch filtering and Mimir prior-segment scheduling. Also hosts the
//! shared outbound HTTPS client used by the webhook test/delivery endpoint.

use std::collections::{BTreeMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// Optional environment variable pointing at a PEM bundle of extra trusted root CAs.
pub const TLS_CA_ENV: &str = "OC_CAPTURE_TLS_CA_FILE";
/// Default per-attempt timeout for push uploads.
pub const DEFAULT_HTTP_TIMEOUT: Duration = Duration::from_secs(10);
/// Maximum response body bytes captured/reported (webhook responses, PUT responses).
pub const MAX_RESPONSE_BODY_BYTES: usize = 64 * 1024;

/// Custom CA PEM path from `OC_CAPTURE_TLS_CA_FILE` (if set and non-empty).
pub fn tls_ca_file_from_env() -> Option<PathBuf> {
    std::env::var_os(TLS_CA_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Validate an outbound HTTP(S) URL: only `http://` / `https://`, a non-empty host,
/// an optional numeric port in 1..=65535 and no whitespace/control/user-info characters.
pub fn validate_http_url(raw: &str) -> Result<String, String> {
    let url = raw.trim();
    if url.is_empty() {
        return Err("URL is empty; expected an http:// or https:// URL".into());
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("URL must not contain whitespace or control characters".into());
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err("URL must start with http:// or https://".into());
    };
    let scheme_l = scheme.to_ascii_lowercase();
    if scheme_l != "http" && scheme_l != "https" {
        return Err(format!(
            "unsupported URL scheme '{scheme}'; only http:// and https:// are supported"
        ));
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err("URL is missing a host".into());
    }
    if authority.contains('@') {
        return Err("URL must not contain user info (user@host)".into());
    }
    let (host, port) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let Some((h, tail)) = after_bracket.split_once(']') else {
            return Err("URL has an invalid IPv6 host".into());
        };
        if h.is_empty() {
            return Err("URL is missing a host".into());
        }
        let port = match tail.strip_prefix(':') {
            Some(p) => Some(p),
            None if tail.is_empty() => None,
            None => return Err("URL has an invalid host".into()),
        };
        (h, port)
    } else {
        match authority.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        }
    };
    if host.is_empty() {
        return Err("URL is missing a host".into());
    }
    if host.chars().any(|c| {
        matches!(c, '\\' | '"' | '\'' | '<' | '>' | '^' | '`' | '{' | '}' | '|' | '%')
    }) {
        return Err("URL host contains invalid characters".into());
    }
    if let Some(p) = port {
        if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) {
            return Err("URL has an invalid port".into());
        }
        match p.parse::<u16>() {
            Ok(n) if n > 0 => {}
            _ => return Err("URL port must be 1..=65535".into()),
        }
    }
    let tail = &rest[authority.len()..];
    if tail.is_empty() {
        Ok(format!("{url}/"))
    } else {
        Ok(url.to_string())
    }
}

#[allow(deprecated)]
fn ring_provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Build a ureq agent with verified rustls TLS: public webpki roots plus, when
/// `ca_file` is set, every PEM certificate in that file as an additional trust anchor.
fn build_agent(timeout: Duration, ca_file: Option<&Path>) -> Result<ureq::Agent, String> {
    let timeout = timeout.max(Duration::from_millis(50));
    let mut roots = rustls::RootCertStore::empty();
    roots
        .roots
        .extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let Some(path) = ca_file {
        let file = std::fs::File::open(path)
            .map_err(|e| format!("TLS CA file {}: cannot open: {e}", path.display()))?;
        let mut reader = std::io::BufReader::new(file);
        let mut added = 0usize;
        for cert in rustls_pemfile::certs(&mut reader) {
            let cert = cert
                .map_err(|e| format!("TLS CA file {}: invalid PEM: {e}", path.display()))?;
            roots.add(cert).map_err(|e| {
                format!("TLS CA file {}: rejected CA certificate: {e}", path.display())
            })?;
            added += 1;
        }
        if added == 0 {
            return Err(format!(
                "TLS CA file {}: no PEM certificates found",
                path.display()
            ));
        }
    }
    let provider = ring_provider();
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("TLS config error: {e}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(timeout)
        .timeout_read(timeout)
        .timeout_write(timeout)
        .redirects(0)
        .user_agent(&format!("opencapture/{}", env!("CARGO_PKG_VERSION")))
        .tls_config(Arc::new(tls))
        .build();
    Ok(agent)
}

fn describe_transport(err: &ureq::Transport) -> String {
    let msg = err.to_string();
    let lower = msg.to_ascii_lowercase();
    let tls_markers = [
        "certificate",
        "unknownissuer",
        "notvalidforname",
        "handshake",
        "tls",
        "alert",
        "invalid peer",
        "unknown ca",
        "bad certificate",
        "protocol version",
        "webpki",
    ];
    if tls_markers.iter().any(|m| lower.contains(m)) {
        format!("TLS error: {msg}")
    } else if lower.contains("timed out") || lower.contains("timeout") {
        format!("timeout: {msg}")
    } else {
        format!("transport: {msg}")
    }
}

/// Result of a single outbound HTTP(S) request (any HTTP status is `Ok`).
#[derive(Debug, Clone)]
pub struct HttpOutcome {
    pub status: u16,
    pub body: String,
    pub body_truncated: bool,
    pub content_type: Option<String>,
    pub elapsed_ms: u64,
}

fn read_outcome(resp: ureq::Response, started: Instant) -> HttpOutcome {
    let status = resp.status() as u16;
    let content_type = resp.header("content-type").map(|s| s.to_string());
    let mut buf = Vec::new();
    let mut reader = resp.into_reader().take((MAX_RESPONSE_BODY_BYTES + 1) as u64);
    let _ = reader.read_to_end(&mut buf);
    let truncated = buf.len() > MAX_RESPONSE_BODY_BYTES;
    if truncated {
        buf.truncate(MAX_RESPONSE_BODY_BYTES);
    }
    HttpOutcome {
        status,
        body: String::from_utf8_lossy(&buf).into_owned(),
        body_truncated: truncated,
        content_type,
        elapsed_ms: started.elapsed().as_millis() as u64,
    }
}

/// One HTTP(S) request through the shared verified-TLS client. Transport/TLS failures
/// are `Err` with a clear message (`TLS error: ...`, `timeout: ...`, `transport: ...`);
/// any HTTP response (including 4xx/5xx) is `Ok(HttpOutcome)`.
pub fn http_send_once_with_ca(
    method: &str,
    url: &str,
    body: &[u8],
    content_type: Option<&str>,
    timeout: Duration,
    ca_file: Option<&Path>,
) -> Result<HttpOutcome, String> {
    let url = validate_http_url(url)?;
    let agent = build_agent(timeout, ca_file)?;
    let started = Instant::now();
    let mut req = agent.request(method, &url);
    if let Some(ct) = content_type {
        req = req.set("Content-Type", ct);
    }
    match req.send_bytes(body) {
        Ok(resp) => Ok(read_outcome(resp, started)),
        Err(ureq::Error::Status(_, resp)) => Ok(read_outcome(resp, started)),
        Err(ureq::Error::Transport(t)) => Err(describe_transport(&t)),
    }
}

/// HTTP(S) PUT with retries. Returns `(status, attempts)` for 2xx responses; retries
/// transport/TLS errors, 408/429 and 5xx, and stops immediately on other 4xx statuses.
pub fn http_put_with_ca(
    url: &str,
    body: &[u8],
    attempts: u32,
    ca_file: Option<&Path>,
) -> Result<(u16, u32), String> {
    let url = validate_http_url(url)?;
    let tries = attempts.max(1);
    let mut last_err = String::new();
    for attempt in 1..=tries {
        match http_send_once_with_ca(
            "PUT",
            &url,
            body,
            Some("application/octet-stream"),
            DEFAULT_HTTP_TIMEOUT,
            ca_file,
        ) {
            Ok(out) if (200..300).contains(&out.status) => return Ok((out.status, attempt)),
            Ok(out) => {
                last_err = format!("HTTP {}", out.status);
                if (400..500).contains(&out.status) && out.status != 408 && out.status != 429 {
                    return Err(last_err);
                }
            }
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

/// HTTP(S) PUT using the process TLS configuration (`OC_CAPTURE_TLS_CA_FILE`).
pub fn http_put(url: &str, body: &[u8], attempts: u32) -> Result<(u16, u32), String> {
    let ca = tls_ca_file_from_env();
    http_put_with_ca(url, body, attempts, ca.as_deref())
}

/// Deliver a JSON webhook POST with the shared HTTPS client and report status/body.
/// Never retries (single attempt); transport/TLS errors are reported with `ok: false`.
pub fn deliver_webhook_with_ca(
    url: &str,
    payload: &Value,
    timeout: Duration,
    ca_file: Option<&Path>,
) -> Value {
    let body = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    let url = match validate_http_url(url) {
        Ok(u) => u,
        Err(e) => {
            return json!({
                "ok": false, "delivered": false, "url": url, "method": "POST", "status": Value::Null,
                "attempts": 0, "elapsed_ms": 0, "request_bytes": body.len(),
                "response_content_type": Value::Null, "response_body": Value::Null,
                "response_body_truncated": false, "error": e,
            });
        }
    };
    let started = Instant::now();
    match http_send_once_with_ca(
        "POST",
        &url,
        &body,
        Some("application/json"),
        timeout,
        ca_file,
    ) {
        Ok(out) => {
            let ok = (200..300).contains(&out.status);
            json!({
                "ok": ok,
                "delivered": ok,
                "url": url,
                "method": "POST",
                "status": out.status,
                "attempts": 1,
                "elapsed_ms": out.elapsed_ms,
                "request_bytes": body.len(),
                "response_content_type": out.content_type,
                "response_body": out.body,
                "response_body_truncated": out.body_truncated,
                "error": if ok { Value::Null } else { json!(format!("HTTP {}", out.status)) },
            })
        }
        Err(e) => json!({
            "ok": false, "delivered": false, "url": url, "method": "POST", "status": Value::Null,
            "attempts": 1, "elapsed_ms": started.elapsed().as_millis() as u64, "request_bytes": body.len(),
            "response_content_type": Value::Null, "response_body": Value::Null,
            "response_body_truncated": false, "error": e,
        }),
    }
}

/// Deliver a JSON webhook POST using the process TLS configuration.
pub fn deliver_webhook(url: &str, payload: &Value, timeout: Duration) -> Value {
    let ca = tls_ca_file_from_env();
    deliver_webhook_with_ca(url, payload, timeout, ca.as_deref())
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

/// Loopback HTTP/HTTPS test servers (unit tests only): plain TCP or rustls with a
/// freshly generated rcgen CA + server certificate written to a temp PEM file.
#[cfg(test)]
pub(crate) mod test_support {
    use std::collections::VecDeque;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;
    use std::time::Duration;

    use rcgen::{
        BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
        KeyUsagePurpose,
    };
    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};

    static NEXT_SERVER: AtomicU64 = AtomicU64::new(0);

    #[derive(Debug, Clone)]
    pub struct RecordedRequest {
        pub method: String,
        pub path: String,
        pub content_type: Option<String>,
        pub body: Vec<u8>,
    }

    pub struct TestServer {
        pub addr: SocketAddr,
        pub ca_file: Option<PathBuf>,
        pub requests: Arc<Mutex<Vec<RecordedRequest>>>,
        pub responses: Arc<Mutex<VecDeque<(u16, String)>>>,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
        tmp_dir: Option<PathBuf>,
    }

    fn read_request<S: Read>(stream: &mut S) -> Option<RecordedRequest> {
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
                            content_len = line
                                .split(':')
                                .nth(1)
                                .and_then(|v| v.trim().parse().ok())
                                .unwrap_or(0);
                        }
                    }
                }
            }
            if let Some(he) = header_end {
                if buf.len() >= he + content_len {
                    break;
                }
            }
            if buf.len() > 8 * 1024 * 1024 {
                break;
            }
        }
        let he = header_end?;
        let head = String::from_utf8_lossy(&buf[..he]).into_owned();
        let mut lines = head.lines();
        let first = lines.next()?;
        let mut parts = first.split_whitespace();
        let method = parts.next()?.to_string();
        let path = parts.next()?.to_string();
        let mut content_type = None;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("content-type") {
                    content_type = Some(v.trim().to_string());
                }
            }
        }
        let end = buf.len().min(he + content_len);
        let body = buf[he..end].to_vec();
        Some(RecordedRequest { method, path, content_type, body })
    }

    fn serve_one<S: Read + Write>(
        stream: &mut S,
        requests: &Arc<Mutex<Vec<RecordedRequest>>>,
        responses: &Arc<Mutex<VecDeque<(u16, String)>>>,
    ) -> bool {
        let Some(req) = read_request(stream) else {
            return false;
        };
        requests.lock().unwrap_or_else(|e| e.into_inner()).push(req);
        let (code, body) = responses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front()
            .unwrap_or((200, r#"{"ok":true}"#.to_string()));
        let reason = match code {
            200 => "OK",
            201 => "Created",
            204 => "No Content",
            400 => "Bad Request",
            404 => "Not Found",
            429 => "Too Many Requests",
            500 => "Internal Server Error",
            _ => "Status",
        };
        let resp = format!(
            "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.flush();
        true
    }

    fn make_tls(san: &[&str], tmp_dir: &PathBuf) -> (Arc<rustls::ServerConfig>, PathBuf) {
        let mut ca_params = CertificateParams::new(Vec::<String>::new()).unwrap();
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca_params
            .distinguished_name
            .push(DnType::CommonName, "OpenCapture Test Root CA");
        ca_params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        let ca_key = KeyPair::generate().unwrap();
        let ca_cert = ca_params.self_signed(&ca_key).unwrap();
        let issuer = Issuer::new(ca_params, ca_key);
        let mut params =
            CertificateParams::new(san.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
        params.distinguished_name.push(DnType::CommonName, san[0]);
        params.use_authority_key_identifier_extension = true;
        params.key_usages.push(KeyUsagePurpose::DigitalSignature);
        params
            .extended_key_usages
            .push(ExtendedKeyUsagePurpose::ServerAuth);
        let srv_key = KeyPair::generate().unwrap();
        let srv_cert = params.signed_by(&srv_key, &issuer).unwrap();
        std::fs::create_dir_all(tmp_dir).unwrap();
        let ca_path = tmp_dir.join("ca.pem");
        std::fs::write(&ca_path, ca_cert.pem()).unwrap();
        let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(srv_key.serialize_der()));
        let provider = super::ring_provider();
        let cfg = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![srv_cert.der().clone()], key_der)
            .unwrap();
        (Arc::new(cfg), ca_path)
    }

    impl TestServer {
        pub fn start_plain() -> Self {
            Self::start_inner(None)
        }

        /// TLS server whose leaf certificate is signed by a fresh test CA (PEM at `ca_file`)
        /// and carries the given subject alternative names (DNS names or IP addresses).
        pub fn start_tls(san: &[&str]) -> Self {
            Self::start_inner(Some(san))
        }

        fn start_inner(san: Option<&[&str]>) -> Self {
            let (tls_cfg, ca_file, tmp_dir) = match san {
                Some(names) => {
                    let n = NEXT_SERVER.fetch_add(1, Ordering::Relaxed);
                    let tmp = std::env::temp_dir()
                        .join(format!("oc-tls-test-{}-{}", std::process::id(), n));
                    let (cfg, ca_path) = make_tls(names, &tmp);
                    (Some(cfg), Some(ca_path), Some(tmp))
                }
                None => (None, None, None),
            };
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let addr = listener.local_addr().unwrap();
            let requests: Arc<Mutex<Vec<RecordedRequest>>> = Arc::new(Mutex::new(Vec::new()));
            let responses: Arc<Mutex<VecDeque<(u16, String)>>> =
                Arc::new(Mutex::new(VecDeque::new()));
            let stop = Arc::new(AtomicBool::new(false));
            let reqs = Arc::clone(&requests);
            let resps = Arc::clone(&responses);
            let stop_c = Arc::clone(&stop);
            let handle = std::thread::spawn(move || {
                while !stop_c.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                            if let Some(cfg) = &tls_cfg {
                                if let Ok(conn) = rustls::ServerConnection::new(Arc::clone(cfg)) {
                                    let mut tls_stream = rustls::StreamOwned::new(conn, stream);
                                    serve_one(&mut tls_stream, &reqs, &resps);
                                    let _ = tls_stream.conn.send_close_notify();
                                    let _ = tls_stream.flush();
                                }
                            } else {
                                let mut plain = stream;
                                serve_one(&mut plain, &reqs, &resps);
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(3));
                        }
                        Err(_) => break,
                    }
                }
            });
            TestServer {
                addr,
                ca_file,
                requests,
                responses,
                stop,
                handle: Some(handle),
                tmp_dir,
            }
        }

        pub fn url(&self, scheme: &str, path: &str) -> String {
            format!("{scheme}://{}{}", self.addr, path)
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
            if let Some(dir) = self.tmp_dir.take() {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::TestServer;
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    #[test]
    fn outbound_url_validation_accepts_http_https_and_rejects_other_forms() {
        assert_eq!(validate_http_url("http://127.0.0.1:8080/a/b").unwrap(), "http://127.0.0.1:8080/a/b");
        assert_eq!(validate_http_url("https://example.test").unwrap(), "https://example.test/");
        assert_eq!(validate_http_url("HTTPS://example.test/x?y=1").unwrap(), "HTTPS://example.test/x?y=1");
        assert_eq!(validate_http_url("https://[::1]:8443/x").unwrap(), "https://[::1]:8443/x");
        for bad in [
            "", "ftp://example.test/x", "example.test/x", "http://", "https:///path",
            "http://host with space/", "http://host\n/", "http://:8089/", "http://user@host/",
            "http://host:0/", "http://host:99999/", "http://host:abc/",
        ] {
            assert!(validate_http_url(bad).is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn https_put_with_trusted_ca_succeeds_and_sends_body() {
        let server = TestServer::start_tls(&["localhost", "127.0.0.1"]);
        let url = server.url("https", "/pkg/seg000.ts");
        let (status, attempts) =
            http_put_with_ca(&url, b"segment-bytes", 1, server.ca_file.as_deref())
                .expect("trusted local CA should verify");
        assert_eq!(status, 200);
        assert_eq!(attempts, 1);
        let got = server.requests.lock().unwrap().clone();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].method, "PUT");
        assert_eq!(got[0].path, "/pkg/seg000.ts");
        assert_eq!(got[0].body, b"segment-bytes");
        assert_eq!(got[0].content_type.as_deref(), Some("application/octet-stream"));
    }

    #[test]
    fn https_put_untrusted_cert_is_rejected_with_tls_error() {
        let server = TestServer::start_tls(&["localhost", "127.0.0.1"]);
        let url = server.url("https", "/pkg/seg000.ts");
        let err = http_put_with_ca(&url, b"x", 1, None).expect_err("self-signed CA must be rejected");
        assert!(err.starts_with("TLS error:"), "unexpected error: {err}");
        assert!(err.to_ascii_lowercase().contains("certificate") || err.to_ascii_lowercase().contains("unknown"), "unexpected error: {err}");
        assert!(server.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn https_put_hostname_mismatch_is_rejected() {
        let server = TestServer::start_tls(&["localhost"]);
        let url = server.url("https", "/pkg/seg000.ts");
        let err = http_put_with_ca(&url, b"x", 1, server.ca_file.as_deref())
            .expect_err("certificate for localhost must not verify for 127.0.0.1");
        assert!(err.starts_with("TLS error:"), "unexpected error: {err}");
        assert!(err.to_ascii_lowercase().contains("name") || err.to_ascii_lowercase().contains("certificate"), "unexpected error: {err}");
        assert!(server.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn https_webhook_delivers_json_and_reports_status_body() {
        let server = TestServer::start_tls(&["localhost", "127.0.0.1"]);
        // First response: 200 with a JSON acknowledgement.
        server.responses.lock().unwrap().push_back((200, r#"{"received":true}"#.into()));
        let url = server.url("https", "/hook");
        let payload = json!({"event": "test", "count": 2});
        let report = deliver_webhook_with_ca(&url, &payload, Duration::from_secs(5), server.ca_file.as_deref());
        assert_eq!(report["ok"], true, "{report}");
        assert_eq!(report["delivered"], true);
        assert_eq!(report["status"], 200);
        assert_eq!(report["attempts"], 1);
        assert_eq!(report["response_body"], r#"{"received":true}"#);
        assert!(report["error"].is_null());
        assert!(report["response_content_type"].as_str().unwrap_or("").contains("application/json"));
        let got = server.requests.lock().unwrap().clone();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].method, "POST");
        assert_eq!(got[0].path, "/hook");
        assert_eq!(got[0].content_type.as_deref(), Some("application/json"));
        assert_eq!(serde_json::from_slice::<Value>(&got[0].body).unwrap(), payload);

        // Non-2xx response still reports status/body, with ok:false.
        server.responses.lock().unwrap().push_back((500, r#"{"error":"boom"}"#.into()));
        let report = deliver_webhook_with_ca(&url, &payload, Duration::from_secs(5), server.ca_file.as_deref());
        assert_eq!(report["ok"], false);
        assert_eq!(report["status"], 500);
        assert_eq!(report["response_body"], r#"{"error":"boom"}"#);
        assert_eq!(report["error"], "HTTP 500");
    }

    #[test]
    fn https_webhook_rejects_untrusted_and_mismatched_certificates() {
        let server = TestServer::start_tls(&["localhost"]);
        let url = server.url("https", "/hook");
        let payload = json!({"ping": true});
        let untrusted = deliver_webhook_with_ca(&url, &payload, Duration::from_secs(5), None);
        assert_eq!(untrusted["ok"], false);
        assert!(untrusted["error"].as_str().unwrap_or("").starts_with("TLS error:"), "{untrusted}");
        let mismatch = deliver_webhook_with_ca(&url, &payload, Duration::from_secs(5), server.ca_file.as_deref());
        assert_eq!(mismatch["ok"], false);
        assert!(mismatch["error"].as_str().unwrap_or("").starts_with("TLS error:"), "{mismatch}");
        assert!(server.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn http_put_plain_http_retries_5xx_and_stops_on_4xx() {
        let server = TestServer::start_plain();
        server.responses.lock().unwrap().push_back((500, "err".into()));
        let url = server.url("http", "/a.ts");
        let (status, attempts) = http_put_with_ca(&url, b"abc", 3, None).unwrap();
        assert_eq!(status, 200);
        assert_eq!(attempts, 2);
        server.requests.lock().unwrap().clear();

        let server2 = TestServer::start_plain();
        server2.responses.lock().unwrap().push_back((400, "bad".into()));
        let url2 = server2.url("http", "/b.ts");
        let err = http_put_with_ca(&url2, b"abc", 3, None).unwrap_err();
        assert_eq!(err, "HTTP 400");
        assert_eq!(server2.requests.lock().unwrap().len(), 1);
    }

    #[test]
    fn missing_ca_file_is_a_clear_error() {
        let server = TestServer::start_tls(&["127.0.0.1"]);
        let url = server.url("https", "/x");
        let missing = std::env::temp_dir().join("oc-definitely-missing-ca-file.pem");
        let err = http_put_with_ca(&url, b"x", 1, Some(&missing)).unwrap_err();
        assert!(err.contains("TLS CA file"), "{err}");
    }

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
