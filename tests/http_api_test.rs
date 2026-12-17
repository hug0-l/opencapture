use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn http(port: u16, method: &str, path: &str) -> (u16, serde_json::Value) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).unwrap();
    let mut buf = String::new();
    let _ = s.read_to_string(&mut buf);
    let status: u16 = buf.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let body = buf.split("\r\n\r\n").nth(1).unwrap_or("{}");
    (status, serde_json::from_str(body).unwrap_or(serde_json::Value::Null))
}

#[test]
fn http_api_channel_lifecycle() {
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
        if start.elapsed() > Duration::from_secs(5) { let _ = child.kill(); panic!("server did not start"); }
        std::thread::sleep(Duration::from_millis(30));
    }

    let (st, v) = http(port, "GET", "/health");
    assert_eq!(st, 200);
    assert_eq!(v["status"], "ok");

    let (st, v) = http(port, "GET", "/api/channels");
    assert_eq!(st, 200);
    let chans = v["channels"].as_array().unwrap();
    assert_eq!(chans.len(), 2);
    assert_eq!(chans[0]["name"], "SDI 1 - Capture");
    assert_eq!(chans[0]["state"], "Waiting");
    assert_eq!(chans[1]["trigger"], "WebService");
    let id = chans[0]["id"].as_u64().unwrap();

    // record -> stop -> complete -> reset
    let (st, v) = http(port, "POST", &format!("/api/channels/{id}/record"));
    assert_eq!(st, 200);
    assert_eq!(v["state"], "Recording");
    let (st, v) = http(port, "GET", "/api/channels");
    assert_eq!(st, 200);
    assert_eq!(v["channels"][0]["state"], "Recording");
    let (_, v) = http(port, "POST", &format!("/api/channels/{id}/stop"));
    assert_eq!(v["state"], "Pending");
    let (_, v) = http(port, "POST", &format!("/api/channels/{id}/complete"));
    assert_eq!(v["state"], "Complete");
    let (_, v) = http(port, "POST", &format!("/api/channels/{id}/reset"));
    assert_eq!(v["state"], "Waiting");

    // jobs were recorded
    let (st, v) = http(port, "GET", "/api/jobs");
    assert_eq!(st, 200);
    assert!(v["jobs"].as_array().unwrap().len() >= 1);

    // errors
    let (st, _) = http(port, "POST", "/api/channels/999/record");
    assert_eq!(st, 404);
    let (st, _) = http(port, "GET", "/api/nope");
    assert_eq!(st, 404);
    // illegal transition: stop while Waiting -> 409
    let (st, _) = http(port, "POST", &format!("/api/channels/{id}/stop"));
    assert_eq!(st, 409);

    let _ = child.kill();
    let _ = child.wait();
}
