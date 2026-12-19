//! OpenCapture CLI — `serve <port>` (HTTP JSON API), `snmp-agent <bind_port> [community]`,
//! `suite`, `version`.
use std::net::TcpListener;
use std::process::ExitCode;

use opencapture_core::snmp_agent::{self, AgentView};
use opencapture_core::workflow::{CaptureEngine, TriggerKind};
use opencapture_core::http;

const USAGE: &str = "usage: opencapture serve <port> | opencapture snmp-agent <bind_port> [community] | opencapture suite | opencapture version";

fn cmd_serve(port: &str) -> ExitCode {
    let port_num: u16 = match port.parse() {
        Ok(p) if p > 1023 => p,
        _ => { eprintln!("opencapture: port must be an integer > 1023"); return ExitCode::from(64); }
    };
    let mut engine = CaptureEngine::new();
    let _ = engine.add_channel("SDI 1 - Capture", "SDI 1", TriggerKind::Manual, 0);
    let _ = engine.add_channel("SRT 1 - WebService", "SRT 1", TriggerKind::WebService, 0);
    let listener = match TcpListener::bind(("127.0.0.1", port_num)) {
        Ok(l) => l,
        Err(e) => { eprintln!("opencapture: cannot bind 127.0.0.1:{port_num}: {e}"); return ExitCode::from(6); }
    };
    eprintln!("opencapture: HTTP API listening on http://127.0.0.1:{port_num} (Ctrl+C to stop)");
    let _ = http::serve(&mut engine, listener);
    ExitCode::SUCCESS
}

/// `opencapture snmp-agent <bind_port> [community]`: own minimal SNMPv2c agent on
/// 127.0.0.1:<bind_port> (default config bind 127.0.0.1, port 163, community "public").
fn cmd_snmp_agent(port: &str, community: Option<&str>) -> ExitCode {
    let port_num: u16 = match port.parse() {
        Ok(p) if p > 0 => p,
        _ => { eprintln!("opencapture: bind port must be an integer 1..=65535"); return ExitCode::from(64); }
    };
    let community = match community {
        Some(c) if !c.trim().is_empty() => c.trim().to_string(),
        Some(_) => { eprintln!("opencapture: community must not be empty"); return ExitCode::from(64); }
        None => snmp_agent::DEFAULT_COMMUNITY.to_string(),
    };
    let mut engine = CaptureEngine::new();
    let _ = engine.add_channel("SDI 1 - Capture", "SDI 1", TriggerKind::Manual, 0);
    let _ = engine.add_channel("SRT 1 - WebService", "SRT 1", TriggerKind::WebService, 0);
    engine.snmp_agent.config.bind = snmp_agent::DEFAULT_BIND.to_string();
    engine.snmp_agent.config.port = port_num;
    engine.snmp_agent.config.community = community.clone();
    engine.snmp_agent.config.enabled = true;
    let server_name = engine.snmp_agent.config.server_name.clone();
    let view = AgentView::from_engine(&engine, &server_name);
    if let Err(e) = engine.snmp_agent.start(view) {
        eprintln!("opencapture: {e}");
        return ExitCode::from(6);
    }
    eprintln!(
        "opencapture: SNMPv2c agent listening on udp://{}:{} (community '{}', Ctrl+C to stop)",
        snmp_agent::DEFAULT_BIND, port_num, community
    );
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}

fn cmd_suite() -> ExitCode {
    use opencapture_core::suite::*;
    let products: Vec<serde_json::Value> = PRODUCTS.iter().map(|p| serde_json::json!({
        "id": p.id, "display_name": p.display_name, "spec_ref": p.spec_ref,
        "service_name": p.service_name, "exe_name": p.exe_name,
        "install_dir": p.install_dir, "requirement_prefix": p.requirement_prefix,
        "bundled": p.bundled,
    })).collect();
    let out = serde_json::json!({
        "bundle": BUNDLE_NAME,
        "version": BUNDLE_VERSION,
        "persistence_service": PERSISTENCE_SERVICE,
        "service_account_default": SERVICE_ACCOUNT_DEFAULT,
        "products": products,
        "services": installed_services(),
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("serve") => match args.get(1) {
            Some(p) => cmd_serve(p),
            None => { eprintln!("{USAGE}"); ExitCode::from(64) }
        },
        Some("snmp-agent") => match args.get(1) {
            Some(p) => cmd_snmp_agent(p, args.get(2).map(String::as_str)),
            None => { eprintln!("{USAGE}"); ExitCode::from(64) }
        },
        Some("suite") => cmd_suite(),
        Some("version") | Some("--version") => { println!("opencapture {}", env!("CARGO_PKG_VERSION")); ExitCode::SUCCESS }
        _ => { eprintln!("{USAGE}"); ExitCode::from(64) }
    }
}
