//! Smoke test for the embedded Web GUI served by `opencapture serve <port>`.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Send a raw HTTP/1.1 request and return `(status, content-type, body)`.
fn raw_http(port: u16, method: &str, path: &str) -> (u16, String, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).unwrap();
    let mut buf = String::new();
    let _ = s.read_to_string(&mut buf);
    let status: u16 = buf.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let (head, body) = buf.split_once("\r\n\r\n").unwrap_or((&buf, ""));
    let ctype = head
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            if k.trim().eq_ignore_ascii_case("content-type") {
                Some(v.trim().to_ascii_lowercase())
            } else {
                None
            }
        })
        .unwrap_or_default();
    (status, ctype, body.to_string())
}

fn spawn_server() -> (std::process::Child, u16) {
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let exe = env!("CARGO_BIN_EXE_opencapture");
    let mut child = Command::new(exe)
        .args(["serve", &port.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        if start.elapsed() > Duration::from_secs(5) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("server did not start");
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    (child, port)
}

#[test]
fn web_gui_assets_are_served_alongside_json_api() {
    let (mut child, port) = spawn_server();

    // GET / -> embedded index.html
    let (st, ct, body) = raw_http(port, "GET", "/");
    assert_eq!(st, 200);
    assert!(ct.starts_with("text/html"), "content-type was {ct}");
    assert!(body.contains("OpenCapture"));
    assert!(body.contains("<title>OpenCapture Console</title>"));
    assert!(body.contains("/ui/app.js") && body.contains("/ui/style.css"));
    for label in [
        "Live Capture", "Tape Capture", "Source Manager", "Group Portal", "Live Stream",
        "System Settings", "Live Stores", "Triggers", "SNMP",
    ] {
        assert!(body.contains(label), "index.html missing top-level app {label}");
    }
    assert!(body.contains("Selection Panel"));
    assert!(body.contains("Channel Previews"));
    assert!(body.contains("Channel Display and Information"));
    assert!(body.contains("Workflows &amp; Jobs"));
    assert!(body.contains("record-dialog"));
    assert!(body.contains("next day / +24 h"));

    // GET /ui/app.js -> embedded script
    let (st, ct, js) = raw_http(port, "GET", "/ui/app.js");
    assert_eq!(st, 200);
    assert!(ct.starts_with("text/javascript"), "content-type was {ct}");
    assert!(js.contains("/api/channels") && js.contains("/api/workflows") && js.contains("/api/snmp"));
    assert!(js.contains("Program") && js.contains("Encode") && js.contains("Preview"));
    assert!(js.contains("Configure Source - SDI") && js.contains("Configure Source - ST 2110"));

    // GET /ui/style.css -> embedded stylesheet
    let (st, ct, css) = raw_http(port, "GET", "/ui/style.css");
    assert_eq!(st, 200);
    assert!(ct.starts_with("text/css"), "content-type was {ct}");
    assert!(css.contains("--accent") && !css.is_empty());

    // Existing API routes keep returning JSON.
    let (st, ct, body) = raw_http(port, "GET", "/api/channels");
    assert_eq!(st, 200);
    assert!(ct.starts_with("application/json"), "content-type was {ct}");
    assert!(body.contains("\"channels\""));
    let (st, ct, body) = raw_http(port, "GET", "/health");
    assert_eq!(st, 200);
    assert!(ct.starts_with("application/json"));
    assert!(body.contains("\"ok\""));
    let (st, _, body) = raw_http(port, "POST", "/api/channels/1/record");
    assert_eq!(st, 200);
    assert!(body.contains("Recording"));

    // Unknown asset paths fall through to the JSON 404, unknown API paths stay JSON.
    let (st, ct, _) = raw_http(port, "GET", "/ui/missing.js");
    assert_eq!(st, 404);
    assert!(ct.starts_with("application/json"));
    let (st, ct, _) = raw_http(port, "GET", "/api/nope");
    assert_eq!(st, 404);
    assert!(ct.starts_with("application/json"));

    // Non-GET on a GUI route is rejected with JSON 405.
    let (st, ct, _) = raw_http(port, "POST", "/");
    assert_eq!(st, 405);
    assert!(ct.starts_with("application/json"));

    let _ = child.kill();
    let _ = child.wait();
}
