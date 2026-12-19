//! Integration tests for the own minimal SNMPv2c agent: HTTP config/status routes, UDP
//! loopback GET/GETNEXT, unknown-OID varbinds, trap sending to a local UDP receiver and
//! the `opencapture snmp-agent <bind_port> [community]` CLI.
use std::net::{SocketAddr, UdpSocket};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use opencapture_core::http::{route, route_with_body};
use opencapture_core::snmp::{self, DiskSpaceState, TrapEvent};
use opencapture_core::snmp_agent::*;
use opencapture_core::workflow::CaptureEngine;
use serde_json::{json, Value};

fn free_udp_port() -> u16 {
    let s = UdpSocket::bind("127.0.0.1:0").unwrap();
    s.local_addr().unwrap().port()
}

fn exchange(sock: &UdpSocket, addr: SocketAddr, packet: &[u8]) -> Option<SnmpMessage> {
    sock.send_to(packet, addr).ok()?;
    let mut buf = [0u8; 8192];
    match sock.recv_from(&mut buf) {
        Ok((n, _)) => parse_message(&buf[..n]).ok(),
        Err(_) => None,
    }
}

fn text(msg: &SnmpMessage, idx: usize) -> String {
    msg.varbinds[idx].value.as_text().unwrap_or_default()
}

#[test]
fn agent_config_catalog_and_udp_get_getnext_loopback() {
    let mut e = CaptureEngine::new();
    let (st, out) = route_with_body(&mut e, "POST", "/api/channels",
        r#"{"name":"SDI 1 - Capture","source":"SDI 1","trigger":"Manual"}"#);
    assert_eq!(st, 201, "{out}");

    // defaults: bind 127.0.0.1:163, community public, stopped until enabled
    let (st, status) = route(&mut e, "GET", "/api/snmp/agent");
    assert_eq!(st, 200, "{status}");
    assert_eq!(status["config"]["bind"], "127.0.0.1");
    assert_eq!(status["config"]["port"], 163);
    assert_eq!(status["config"]["address"], "127.0.0.1:163");
    assert_eq!(status["config"]["community"], "public");
    assert_eq!(status["config"]["enabled"], false);
    assert_eq!(status["config"]["server_name"], "opencapture");
    assert_eq!(status["running"], false);
    assert_eq!(status["defaults"]["port"], 163);
    assert_eq!(status["defaults"]["bind"], "127.0.0.1");
    assert_eq!(status["defaults"]["trap_port"], 162);
    assert_eq!(status["mib"]["count"], 26);
    let objects = status["mib"]["objects"].as_array().unwrap();
    assert_eq!(objects.len(), 26);
    for (name, oid) in [
        ("telestream", "1.3.6.1.4.1.47445"),
        ("telestreamDesktopProducts", "1.3.6.1.4.1.47445.2"),
        ("liveStCfgManufacturer", snmp::LIVE_ST_CFG_MANUFACTURER),
        ("liveStCfgServerName", snmp::LIVE_ST_CFG_SERVER_NAME),
        ("liveSourceName", snmp::LIVE_SOURCE_NAME),
        ("liveLossOfSignalState", snmp::LIVE_LOSS_OF_SIGNAL_STATE),
        ("liveEncoderName", snmp::LIVE_ENCODER_NAME),
        ("liveEncoderFailedState", snmp::LIVE_ENCODER_FAILED_STATE),
        ("liveDiskSpaceState", snmp::LIVE_DISK_SPACE_STATE),
        ("liveLossOfSignalEv", snmp::NOTIF_LOSS_OF_SIGNAL),
        ("liveEncoderFailedEv", snmp::NOTIF_ENCODER_FAILED),
        ("liveDiskSpaceEv", snmp::NOTIF_DISK_SPACE),
        ("liveProdStatusGroup", "1.3.6.1.4.1.47445.1.1.1.20.1.3"),
        ("liveProdNotificationGroup", "1.3.6.1.4.1.47445.1.1.1.20.1.5"),
        ("liveCompliance", "1.3.6.1.4.1.47445.1.1.1.20.2"),
    ] {
        let obj = objects.iter().find(|o| o["name"] == name).unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(obj["oid"], oid, "wrong OID for {name}");
    }
    assert_eq!(status["mib"]["objects"].as_array().unwrap().iter().filter(|o| o["readable"] == true).count(), 7);

    // invalid config bodies -> 400
    for bad in ["", "[]", r#"{"port":0}"#, r#"{"port":70000}"#, r#"{"bind":"nope"}"#, r#"{"community":""}"#,
        r#"{"server_name":" "}"#, r#"{"enabled":"yes"}"#, r#"{"bind":5}"#] {
        let (st, out) = route_with_body(&mut e, "POST", "/api/snmp/agent", bad);
        assert_eq!(st, 400, "{bad} -> {out}");
        assert!(out["error"].is_string());
    }
    assert_eq!(route(&mut e, "GET", "/api/snmp/agent").1["running"], false);

    // bind conflict -> 409, agent stays stopped
    let blocker = UdpSocket::bind("127.0.0.1:0").unwrap();
    let blocked_port = blocker.local_addr().unwrap().port();
    let (st, out) = route_with_body(&mut e, "POST", "/api/snmp/agent",
        &json!({"enabled": true, "port": blocked_port}).to_string());
    assert_eq!(st, 409, "{out}");
    assert_eq!(out["running"], false);
    drop(blocker);

    // enable on a free loopback port with custom community/server name
    let port = free_udp_port();
    let (st, out) = route_with_body(&mut e, "POST", "/api/snmp/agent",
        &json!({"enabled": true, "bind": "127.0.0.1", "port": port, "community": "secret", "server_name": "cap-snmp"}).to_string());
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["running"], true);
    assert_eq!(out["bound"], format!("127.0.0.1:{port}"));
    assert_eq!(out["config"]["community"], "secret");
    assert_eq!(out["config"]["server_name"], "cap-snmp");
    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();

    let client = UdpSocket::bind("127.0.0.1:0").unwrap();
    client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();

    // GET all seven mapped scalars in one request
    let oids = [
        snmp::LIVE_ST_CFG_MANUFACTURER,
        snmp::LIVE_ST_CFG_SERVER_NAME,
        snmp::LIVE_SOURCE_NAME,
        snmp::LIVE_LOSS_OF_SIGNAL_STATE,
        snmp::LIVE_ENCODER_NAME,
        snmp::LIVE_ENCODER_FAILED_STATE,
        snmp::LIVE_DISK_SPACE_STATE,
    ];
    let req = build_get_request("secret", 501, &oids).unwrap();
    let msg = exchange(&client, addr, &req).expect("agent response");
    assert_eq!(msg.version, 1);
    assert_eq!(msg.community, "secret");
    assert_eq!(msg.pdu_tag, PDU_RESPONSE);
    assert_eq!(msg.request_id, 501);
    assert_eq!(msg.error_status, 0);
    assert_eq!(msg.varbinds.len(), 7);
    let values: Vec<String> = (0..7).map(|i| text(&msg, i)).collect();
    assert_eq!(values, vec!["OpenCapture", "cap-snmp", "SDI 1", "false", "SDI 1 - Capture", "false", "Low"]);
    for (i, oid) in oids.iter().enumerate() {
        assert_eq!(msg.varbinds[i].oid, *oid);
    }

    // unknown OID -> noSuchObject; known non-scalar MIB node -> noSuchInstance
    let req = build_get_request("secret", 502, &["1.3.6.1.4.1.47445.9.9", "1.3.6.1.4.1.47445.1.1.1.3.1"]).unwrap();
    let msg = exchange(&client, addr, &req).unwrap();
    assert_eq!(msg.varbinds[0].value, VarBindValue::NoSuchObject);
    assert_eq!(msg.varbinds[1].value, VarBindValue::NoSuchInstance);

    // GETNEXT walk from the enterprise root returns all 7 scalars then endOfMibView
    let mut oid = "1.3.6.1.4.1.47445".to_string();
    let mut walked = Vec::new();
    for i in 0..10 {
        let req = build_get_next_request("secret", 600 + i, &[&oid]).unwrap();
        let msg = exchange(&client, addr, &req).unwrap();
        assert_eq!(msg.pdu_tag, PDU_RESPONSE);
        if msg.varbinds[0].value == VarBindValue::EndOfMibView {
            break;
        }
        assert_ne!(msg.varbinds[0].oid, oid);
        oid = msg.varbinds[0].oid.clone();
        walked.push(oid.clone());
    }
    assert_eq!(walked, oids.iter().map(|s| s.to_string()).collect::<Vec<_>>());

    // wrong community gets no reply; a following valid request still works
    client.set_read_timeout(Some(Duration::from_millis(250))).unwrap();
    let bad = build_get_request("public", 700, &[snmp::LIVE_ST_CFG_MANUFACTURER]).unwrap();
    client.send_to(&bad, addr).unwrap();
    let mut buf = [0u8; 2048];
    assert!(client.recv_from(&mut buf).is_err(), "wrong community must be ignored");
    client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let ok = build_get_request("secret", 701, &[snmp::LIVE_ST_CFG_MANUFACTURER]).unwrap();
    let msg = exchange(&client, addr, &ok).unwrap();
    assert_eq!(msg.request_id, 701);
    assert_eq!(text(&msg, 0), "OpenCapture");

    // state changes propagate to the live view (channel Failed -> encoder failed true):
    // the view is refreshed by route_with_body and by the HTTP serve loop tick.
    e.channels[0].state = opencapture_core::workflow::ChannelState::Failed;
    let (st, status) = route(&mut e, "GET", "/api/snmp/agent");
    assert_eq!(st, 200);
    assert_eq!(status["scalars"][snmp::LIVE_ENCODER_FAILED_STATE], "true");
    let req = build_get_request("secret", 702, &[snmp::LIVE_ENCODER_FAILED_STATE]).unwrap();
    let msg = exchange(&client, addr, &req).unwrap();
    assert_eq!(text(&msg, 0), "true");

    // status counters
    let (st, status) = route(&mut e, "GET", "/api/snmp/agent");
    assert_eq!(st, 200);
    assert_eq!(status["running"], true);
    let stats = &status["stats"];
    assert!(stats["received"].as_u64().unwrap() >= 6);
    assert_eq!(stats["get_requests"].as_u64().unwrap(), 4);
    assert!(stats["getnext_requests"].as_u64().unwrap() >= 8);
    assert_eq!(stats["bad_community"].as_u64().unwrap(), 1);
    assert!(stats["responses"].as_u64().unwrap() >= 12);

    // disable -> thread stops and socket is released
    let (st, out) = route_with_body(&mut e, "POST", "/api/snmp/agent", r#"{"enabled":false}"#);
    assert_eq!(st, 200);
    assert_eq!(out["running"], false);
    assert_eq!(out["bound"], Value::Null);
    client.set_read_timeout(Some(Duration::from_millis(250))).unwrap();
    client.send_to(&ok, addr).unwrap();
    assert!(client.recv_from(&mut buf).is_err(), "disabled agent must not reply");
}

#[test]
fn traps_send_route_encodes_trapv2_to_local_udp_receiver() {
    let mut e = CaptureEngine::new();
    let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
    receiver.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let target = receiver.local_addr().unwrap().to_string();
    let mut buf = [0u8; 4096];

    // LOS trap with explicit target/community/server/subject/state/timestamp
    let body = json!({
        "kind": "los", "target": target, "community": "public",
        "server_name": "cap1", "subject": "SDI 1", "lost": true, "timestamp_ms": 1234
    });
    let (st, out) = route_with_body(&mut e, "POST", "/api/snmp/traps/send", &body.to_string());
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["ok"], true);
    assert_eq!(out["trapOid"], snmp::NOTIF_LOSS_OF_SIGNAL);
    assert_eq!(out["kind"], "liveLossOfSignalEv");
    assert_eq!(out["target"], target);
    let sent = out["sent"].as_u64().unwrap();
    assert!(sent > 0);
    let (n, peer) = receiver.recv_from(&mut buf).unwrap();
    assert_eq!(n as u64, sent);
    assert_eq!(peer.ip().to_string(), "127.0.0.1");
    assert_ne!(peer.port(), 0);
    let msg = parse_message(&buf[..n]).unwrap();
    assert_eq!(msg.version, 1);
    assert_eq!(msg.community, "public");
    assert_eq!(msg.pdu_tag, PDU_TRAP_V2);
    assert_eq!(msg.varbinds.len(), 6);
    assert_eq!(msg.varbinds[0].oid, SYS_UPTIME_OID);
    assert_eq!(msg.varbinds[0].value, VarBindValue::TimeTicks(1234));
    assert_eq!(msg.varbinds[1].oid, SNMP_TRAP_OID);
    assert_eq!(msg.varbinds[1].value, VarBindValue::Oid(snmp::NOTIF_LOSS_OF_SIGNAL.to_string()));
    let expected = TrapEvent::new(snmp::TrapKind::LossOfSignal, "cap1", "SDI 1", "true", 1234).varbinds();
    let got: Vec<(String, String)> = msg.varbinds[2..].iter().map(|vb| (vb.oid.clone(), vb.value.as_text().unwrap())).collect();
    assert_eq!(got, expected);
    assert_eq!(got[0].1, "OpenCapture");
    assert_eq!(got[3], (snmp::LIVE_LOSS_OF_SIGNAL_STATE.to_string(), "true".to_string()));

    // encoder trap: varbind OIDs in MIB order, state false
    let body = json!({"kind": "encoder", "target": target, "server_name": "cap1", "subject": "enc-A", "failed": false, "timestamp_ms": 55});
    let (st, out) = route_with_body(&mut e, "POST", "/api/snmp/traps/send", &body.to_string());
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["trapOid"], snmp::NOTIF_ENCODER_FAILED);
    let (n, _) = receiver.recv_from(&mut buf).unwrap();
    let msg = parse_message(&buf[..n]).unwrap();
    assert_eq!(msg.pdu_tag, PDU_TRAP_V2);
    assert_eq!(msg.varbinds.len(), 6);
    assert_eq!(msg.varbinds[1].value, VarBindValue::Oid(snmp::NOTIF_ENCODER_FAILED.to_string()));
    let oids: Vec<&str> = msg.varbinds[2..].iter().map(|vb| vb.oid.as_str()).collect();
    assert_eq!(oids, vec![
        snmp::LIVE_ST_CFG_MANUFACTURER, snmp::LIVE_ST_CFG_SERVER_NAME, snmp::LIVE_ENCODER_NAME, snmp::LIVE_ENCODER_FAILED_STATE
    ]);
    assert_eq!(text(&msg, 4), "enc-A");
    assert_eq!(text(&msg, 5), "false");

    // disk trap: 3 event varbinds; server_name defaults to the agent config, community to agent community
    let (st, _) = route_with_body(&mut e, "POST", "/api/snmp/agent", r#"{"server_name":"agent-srv","community":"trapcom"}"#);
    assert_eq!(st, 200);
    let body = json!({"kind": "disk", "target": target, "disk_state": "Exhausted", "timestamp_ms": 9});
    let (st, out) = route_with_body(&mut e, "POST", "/api/snmp/traps/send", &body.to_string());
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["trapOid"], snmp::NOTIF_DISK_SPACE);
    assert_eq!(out["community"], "trapcom");
    let (n, _) = receiver.recv_from(&mut buf).unwrap();
    let msg = parse_message(&buf[..n]).unwrap();
    assert_eq!(msg.community, "trapcom");
    assert_eq!(msg.pdu_tag, PDU_TRAP_V2);
    assert_eq!(msg.varbinds.len(), 5);
    assert_eq!(msg.varbinds[1].value, VarBindValue::Oid(snmp::NOTIF_DISK_SPACE.to_string()));
    assert_eq!(text(&msg, 3), "agent-srv");
    assert_eq!(msg.varbinds[4].oid, snmp::LIVE_DISK_SPACE_STATE);
    assert_eq!(text(&msg, 4), "Exhausted");
    assert_eq!(DiskSpaceState::Exhausted.as_str(), "Exhausted");

    // trap counter recorded on the agent status
    let (_, status) = route(&mut e, "GET", "/api/snmp/agent");
    assert_eq!(status["stats"]["traps_sent"], 3);
    assert_eq!(status["stats"]["last_target"], target);

    // validation failures -> 400; nothing sent
    for bad in [
        "",
        "[]",
        "{}",
        r#"{"kind":"power","target":"127.0.0.1:9"}"#,
        r#"{"kind":"los","target":""}"#,
        r#"{"kind":"los","target":"not a target"}"#,
        r#"{"kind":"los","target":"127.0.0.1:9","community":""}"#,
        r#"{"kind":"los","target":"127.0.0.1:9","timestamp_ms":-1}"#,
        r#"{"kind":"disk","target":"127.0.0.1:9","disk_state":"Full"}"#,
        r#"{"kind":"encoder","target":"127.0.0.1:9","failed":"maybe"}"#,
        r#"{"kind":"los","target":"127.0.0.1:9","server_name":""}"#,
        "{",
    ] {
        let (st, out) = route_with_body(&mut e, "POST", "/api/snmp/traps/send", bad);
        assert_eq!(st, 400, "{bad:?} -> {out}");
        assert!(out["error"].is_string());
    }
}

#[test]
fn cli_snmp_agent_serves_loopback_with_custom_community() {
    let port = free_udp_port();
    let exe = env!("CARGO_BIN_EXE_opencapture");
    let mut child = Command::new(exe)
        .args(["snmp-agent", &port.to_string(), "custom"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let client = UdpSocket::bind("127.0.0.1:0").unwrap();
    client.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    let req = build_get_request("custom", 11, &[snmp::LIVE_ST_CFG_MANUFACTURER, snmp::LIVE_ST_CFG_SERVER_NAME]).unwrap();
    let start = Instant::now();
    let mut reply = None;
    while start.elapsed() < Duration::from_secs(5) {
        if let Some(msg) = exchange(&client, addr, &req) {
            reply = Some(msg);
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let msg = reply.expect("snmp-agent CLI did not answer");
    assert_eq!(msg.pdu_tag, PDU_RESPONSE);
    assert_eq!(msg.request_id, 11);
    assert_eq!(text(&msg, 0), "OpenCapture");
    assert_eq!(text(&msg, 1), "opencapture");
    // default channels are wired into the CLI agent view
    let req = build_get_request("custom", 12, &[snmp::LIVE_SOURCE_NAME]).unwrap();
    client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let msg = exchange(&client, addr, &req).expect("second CLI reply");
    assert_eq!(text(&msg, 0), "SDI 1");
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn cli_snmp_agent_rejects_bad_usage() {
    let exe = env!("CARGO_BIN_EXE_opencapture");
    let out = Command::new(exe).args(["snmp-agent", "0"]).output().unwrap();
    assert_eq!(out.status.code(), Some(64));
    let out = Command::new(exe).args(["snmp-agent"]).output().unwrap();
    assert_eq!(out.status.code(), Some(64));
}
