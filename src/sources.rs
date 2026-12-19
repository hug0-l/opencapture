//! Source-type model for Source Manager (cleanroom-spec/30 §5, cleanroom-spec/31 §1).
//!
//! Documented source kinds: SDI, MPEG-2 TS over UDP/RTP, RTMP, SRT, NDI and
//! ST 2110 + NMOS, plus the broader SourceType set observed across the evidence
//! (RTP, FileLoop, Slate, ATSSD, ST2022, Memmapped). Per-kind defaults are
//! OpenCapture config defaults; where the clean-room register closes a value
//! (LC-04: SRT latency 120 ms, buffer 120000000 B, flow control 81920 packets)
//! that value is normative here.
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::rules;

/// SRT defaults: documented buffer 120 MB + flow-control example 81920 packets; latency own default.
pub const SRT_DEFAULT_LATENCY_MS: u64 = 120;
pub const SRT_DEFAULT_BUFFER_BYTES: u64 = 120_000_000;
pub const SRT_DEFAULT_FLOW_CONTROL_PACKETS: u64 = 81920;

/// TS-over-UDP defaults (own defaults; configurable per source).
pub const TS_DEFAULT_MULTICAST_IP: &str = "239.0.0.1";
pub const TS_DEFAULT_PORT: u16 = 1234;

/// RTMP defaults (cleanroom-spec/31 §1.3: stream name `myStream`, listener port 1935).
pub const RTMP_DEFAULT_STREAM_NAME: &str = "myStream";
pub const RTMP_DEFAULT_LISTENER_PORT: u16 = 1935;

/// NDI Access Discovery port (cleanroom-spec/30 §4).
pub const NDI_DISCOVERY_PORT: u16 = 5960;

/// NMOS defaults (cleanroom-spec/30 §5.6 / 31 §2: IS-04 Query API 1.3, node 4212, IS-05 3215).
pub const NMOS_DEFAULT_REGISTRY_API_VERSION: &str = "1.3";
pub const NMOS_DEFAULT_NODE_PORT: u16 = 4212;
pub const NMOS_DEFAULT_CONNECTION_PORT: u16 = 3215;
/// Up to 4 discrete NMOS audio receivers (cleanroom-spec/31 §1.6).
pub const ST2110_DEFAULT_MAX_AUDIO_STREAMS: u8 = 4;

/// Maximum time-shift in seconds documented for SDI/IP sources (cleanroom-spec/31 §1).
pub const MAX_TIME_SHIFT_SECS: u8 = 10;

/// SRT packet payload size used by the documented flow-control rule
/// (`flow_control_packets * 1472 > buffer_bytes`, conformance L-33).
pub const SRT_PACKET_PAYLOAD_BYTES: u64 = 1472;
/// Upper bound accepted for SRT receiver latency (ms) — own guard against absurd tuning.
pub const SRT_MAX_LATENCY_MS: u64 = 60_000;

/// RTP-over-UDP defaults (own defaults; configurable per source).
pub const RTP_DEFAULT_MULTICAST_IP: &str = "239.0.0.2";
pub const RTP_DEFAULT_PORT: u16 = 1234;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SourceKind {
    Sdi,
    Ts,
    Rtmp,
    Srt,
    Ndi,
    St2110,
    Rtp,
    FileLoop,
    Slate,
    Atssd,
    St2022,
    Memmapped,
}

impl SourceKind {
    /// All twelve kinds in documentation order.
    pub const ALL: [SourceKind; 12] = [
        SourceKind::Sdi,
        SourceKind::Ts,
        SourceKind::Rtmp,
        SourceKind::Srt,
        SourceKind::Ndi,
        SourceKind::St2110,
        SourceKind::Rtp,
        SourceKind::FileLoop,
        SourceKind::Slate,
        SourceKind::Atssd,
        SourceKind::St2022,
        SourceKind::Memmapped,
    ];

    /// Canonical uppercase wire/display name.
    pub fn as_str(self) -> &'static str {
        match self {
            SourceKind::Sdi => "SDI",
            SourceKind::Ts => "TS",
            SourceKind::Rtmp => "RTMP",
            SourceKind::Srt => "SRT",
            SourceKind::Ndi => "NDI",
            SourceKind::St2110 => "ST2110",
            SourceKind::Rtp => "RTP",
            SourceKind::FileLoop => "FILELOOP",
            SourceKind::Slate => "SLATE",
            SourceKind::Atssd => "ATSSD",
            SourceKind::St2022 => "ST2022",
            SourceKind::Memmapped => "MEMMAPPED",
        }
    }

    /// Parse a kind name (trimmed, ASCII case-insensitive; accepts a few spacing/alias forms).
    pub fn parse(s: &str) -> Result<Self, String> {
        let norm: String = s.trim().to_ascii_uppercase();
        match norm.as_str() {
            "SDI" => Ok(SourceKind::Sdi),
            "TS" | "MPEGTS" | "MPEG-TS" | "MPEG-2 TS" => Ok(SourceKind::Ts),
            "RTMP" => Ok(SourceKind::Rtmp),
            "SRT" => Ok(SourceKind::Srt),
            "NDI" => Ok(SourceKind::Ndi),
            "ST2110" | "ST-2110" | "ST 2110" => Ok(SourceKind::St2110),
            "RTP" | "RTP/UDP" | "UDP/RTP" => Ok(SourceKind::Rtp),
            "FILELOOP" | "FILE_LOOP" | "FILE LOOP" | "FILE-LOOP" | "FILE" => {
                Ok(SourceKind::FileLoop)
            }
            "SLATE" => Ok(SourceKind::Slate),
            "ATSSD" | "AT-SSD" | "AT SSD" => Ok(SourceKind::Atssd),
            "ST2022" | "ST-2022" | "ST 2022" | "SMPTE2022" | "SMPTE-2022" => {
                Ok(SourceKind::St2022)
            }
            "MEMMAPPED" | "MEM-MAPPED" | "MEM MAPPED" | "MEMMAP" => Ok(SourceKind::Memmapped),
            _ => Err(format!("unknown source kind '{s}'")),
        }
    }
}

/// Default configuration for a source kind, keyed by BTreeMap-safe canonical field names.
pub fn default_config_map(kind: SourceKind) -> BTreeMap<String, Value> {
    let mut m = BTreeMap::new();
    match kind {
        SourceKind::Sdi => {
            m.insert("input_port".into(), json!(1));
            m.insert("force_8bit_video".into(), json!(false));
            m.insert("max_time_shift_secs".into(), json!(0));
        }
        SourceKind::Ts => {
            m.insert("multicast_ip".into(), json!(TS_DEFAULT_MULTICAST_IP));
            m.insert("port".into(), json!(TS_DEFAULT_PORT));
            m.insert("enable_ssm".into(), json!(false));
            m.insert("ts_over_rtp".into(), json!(false));
            m.insert("max_time_shift_secs".into(), json!(0));
        }
        SourceKind::Rtmp => {
            m.insert("stream_name".into(), json!(RTMP_DEFAULT_STREAM_NAME));
            m.insert("listener_port".into(), json!(RTMP_DEFAULT_LISTENER_PORT));
        }
        SourceKind::Srt => {
            m.insert("latency_ms".into(), json!(SRT_DEFAULT_LATENCY_MS));
            m.insert("buffer_bytes".into(), json!(SRT_DEFAULT_BUFFER_BYTES));
            m.insert(
                "flow_control_packets".into(),
                json!(SRT_DEFAULT_FLOW_CONTROL_PACKETS),
            );
        }
        SourceKind::Ndi => {
            m.insert("stream".into(), json!(""));
            m.insert("discovery_port".into(), json!(NDI_DISCOVERY_PORT));
        }
        SourceKind::St2110 => {
            m.insert("nmos".into(), json!(false));
            m.insert(
                "registry_api_version".into(),
                json!(NMOS_DEFAULT_REGISTRY_API_VERSION),
            );
            m.insert("node_port".into(), json!(NMOS_DEFAULT_NODE_PORT));
            m.insert(
                "connection_port".into(),
                json!(NMOS_DEFAULT_CONNECTION_PORT),
            );
            m.insert(
                "max_audio_streams".into(),
                json!(ST2110_DEFAULT_MAX_AUDIO_STREAMS),
            );
        }
        SourceKind::Rtp => {
            m.insert("multicast_ip".into(), json!(RTP_DEFAULT_MULTICAST_IP));
            m.insert("port".into(), json!(RTP_DEFAULT_PORT));
            m.insert("enable_ssm".into(), json!(false));
            m.insert("max_time_shift_secs".into(), json!(0));
        }
        SourceKind::FileLoop => {
            m.insert("path".into(), json!(""));
            m.insert("loop".into(), json!(true));
            m.insert("realtime".into(), json!(true));
        }
        SourceKind::Slate => {
            m.insert("text".into(), json!(""));
            m.insert("background".into(), json!("#000000"));
            m.insert("duration_secs".into(), json!(0));
        }
        SourceKind::Atssd => {
            m.insert("input_port".into(), json!(1));
            m.insert("card_index".into(), json!(0));
            m.insert("standard".into(), json!("auto"));
        }
        SourceKind::St2022 => {
            m.insert("multicast_ip".into(), json!("239.0.0.3"));
            m.insert("port".into(), json!(20000));
            m.insert("redundant_port".into(), json!(20001));
            m.insert("hitless_merge".into(), json!(false));
        }
        SourceKind::Memmapped => {
            m.insert("channel".into(), json!(""));
            m.insert("size_bytes".into(), json!(1048576));
            m.insert("width".into(), json!(1920));
            m.insert("height".into(), json!(1080));
        }
    }
    m
}

/// Default configuration for a source kind as a JSON object.
pub fn default_config(kind: SourceKind) -> Value {
    Value::Object(default_config_map(kind).into_iter().collect())
}

fn check_bool(kind: SourceKind, cfg: &BTreeMap<String, Value>, key: &str) -> Result<(), String> {
    match cfg.get(key) {
        None => Ok(()),
        Some(Value::Bool(_)) => Ok(()),
        Some(_) => Err(format!("config.{key} for {} must be a boolean", kind.as_str())),
    }
}

fn check_int(kind: SourceKind, cfg: &BTreeMap<String, Value>, key: &str, min: u64, max: u64) -> Result<(), String> {
    match cfg.get(key) {
        None => Ok(()),
        Some(v) => match v.as_u64() {
            Some(n) if n >= min && n <= max => Ok(()),
            Some(n) => Err(format!("config.{key} for {} must be in {min}..={max} (got {n})", kind.as_str())),
            None => Err(format!("config.{key} for {} must be an integer in {min}..={max}", kind.as_str())),
        },
    }
}

fn check_text(kind: SourceKind, cfg: &BTreeMap<String, Value>, key: &str, allow_empty: bool) -> Result<(), String> {
    match cfg.get(key) {
        None => Ok(()),
        Some(Value::String(s)) => {
            if s.chars().any(|c| c.is_control()) {
                Err(format!("config.{key} for {} must not contain control characters", kind.as_str()))
            } else if !allow_empty && s.trim().is_empty() {
                Err(format!("config.{key} for {} must not be empty", kind.as_str()))
            } else {
                Ok(())
            }
        }
        Some(_) => Err(format!("config.{key} for {} must be a string", kind.as_str())),
    }
}

/// Validate a complete per-kind configuration map: value types, unknown keys and
/// documented ranges.  For SRT the receiver tuning must satisfy
/// `flow_control_packets * 1472 > buffer_bytes` (conformance L-33).
pub fn validate_config(kind: SourceKind, config: &BTreeMap<String, Value>) -> Result<(), String> {
    let defaults = default_config_map(kind);
    for (key, value) in config {
        if !defaults.contains_key(key) {
            return Err(format!("unknown config key '{key}' for {}", kind.as_str()));
        }
        if !(value.is_boolean() || value.is_number() || value.is_string()) {
            return Err(format!("config.{key} for {} must be a boolean, number or string", kind.as_str()));
        }
    }
    match kind {
        SourceKind::Sdi => {
            check_int(kind, config, "input_port", 1, 64)?;
            check_bool(kind, config, "force_8bit_video")?;
            check_int(kind, config, "max_time_shift_secs", 0, MAX_TIME_SHIFT_SECS as u64)?;
        }
        SourceKind::Ts => {
            check_text(kind, config, "multicast_ip", false)?;
            check_int(kind, config, "port", 1, 65535)?;
            check_bool(kind, config, "enable_ssm")?;
            check_bool(kind, config, "ts_over_rtp")?;
            check_int(kind, config, "max_time_shift_secs", 0, MAX_TIME_SHIFT_SECS as u64)?;
        }
        SourceKind::Rtmp => {
            check_text(kind, config, "stream_name", false)?;
            check_int(kind, config, "listener_port", 1, 65535)?;
        }
        SourceKind::Srt => {
            check_int(kind, config, "latency_ms", 1, SRT_MAX_LATENCY_MS)?;
            check_int(kind, config, "buffer_bytes", 1, u64::MAX)?;
            check_int(kind, config, "flow_control_packets", 1, u64::MAX)?;
            let buffer = config.get("buffer_bytes").and_then(Value::as_u64).unwrap_or(SRT_DEFAULT_BUFFER_BYTES);
            let flow = config.get("flow_control_packets").and_then(Value::as_u64).unwrap_or(SRT_DEFAULT_FLOW_CONTROL_PACKETS);
            if flow.saturating_mul(SRT_PACKET_PAYLOAD_BYTES) <= buffer {
                return Err(format!(
                    "SRT flow control must satisfy flow_control_packets * {SRT_PACKET_PAYLOAD_BYTES} > buffer_bytes ({} * {SRT_PACKET_PAYLOAD_BYTES} = {} <= {buffer})",
                    flow,
                    flow.saturating_mul(SRT_PACKET_PAYLOAD_BYTES)
                ));
            }
        }
        SourceKind::Ndi => {
            check_text(kind, config, "stream", true)?;
            check_int(kind, config, "discovery_port", 1, 65535)?;
        }
        SourceKind::St2110 => {
            check_bool(kind, config, "nmos")?;
            check_text(kind, config, "registry_api_version", false)?;
            check_int(kind, config, "node_port", 1, 65535)?;
            check_int(kind, config, "connection_port", 1, 65535)?;
            check_int(kind, config, "max_audio_streams", 1, ST2110_DEFAULT_MAX_AUDIO_STREAMS as u64)?;
        }
        SourceKind::Rtp => {
            check_text(kind, config, "multicast_ip", false)?;
            check_int(kind, config, "port", 1, 65535)?;
            check_bool(kind, config, "enable_ssm")?;
            check_int(kind, config, "max_time_shift_secs", 0, MAX_TIME_SHIFT_SECS as u64)?;
        }
        SourceKind::FileLoop => {
            check_text(kind, config, "path", true)?;
            check_bool(kind, config, "loop")?;
            check_bool(kind, config, "realtime")?;
        }
        SourceKind::Slate => {
            check_text(kind, config, "text", true)?;
            check_text(kind, config, "background", true)?;
            check_int(kind, config, "duration_secs", 0, 86_400)?;
        }
        SourceKind::Atssd => {
            check_int(kind, config, "input_port", 1, 64)?;
            check_int(kind, config, "card_index", 0, 64)?;
            check_text(kind, config, "standard", false)?;
        }
        SourceKind::St2022 => {
            check_text(kind, config, "multicast_ip", false)?;
            check_int(kind, config, "port", 1, 65535)?;
            check_int(kind, config, "redundant_port", 1, 65535)?;
            check_bool(kind, config, "hitless_merge")?;
        }
        SourceKind::Memmapped => {
            check_text(kind, config, "channel", true)?;
            check_int(kind, config, "size_bytes", 1, u64::MAX)?;
            check_int(kind, config, "width", 1, 16384)?;
            check_int(kind, config, "height", 1, 16384)?;
        }
    }
    Ok(())
}

/// Build a complete configuration for `kind` from its defaults overlaid with `overlay`.
/// Unknown keys, wrong types and out-of-range values are rejected.
pub fn resolve_config(
    kind: SourceKind,
    overlay: Option<&serde_json::Map<String, Value>>,
) -> Result<BTreeMap<String, Value>, String> {
    let mut cfg = default_config_map(kind);
    if let Some(o) = overlay {
        for (key, value) in o {
            if !cfg.contains_key(key) {
                return Err(format!("unknown config key '{key}' for {}", kind.as_str()));
            }
            cfg.insert(key.clone(), value.clone());
        }
    }
    validate_config(kind, &cfg)?;
    Ok(cfg)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub id: u32,
    pub name: String,
    pub kind: SourceKind,
    pub config: BTreeMap<String, Value>,
}

impl Source {
    /// Create a source with the per-kind default configuration.
    pub fn new(id: u32, name: impl Into<String>, kind: SourceKind) -> Result<Self, String> {
        let name = name.into();
        rules::validate_source_name(&name)?;
        Ok(Self {
            id,
            name,
            kind,
            config: default_config_map(kind),
        })
    }

    /// Create a source with an explicit configuration map (name is still validated).
    pub fn with_config(
        id: u32,
        name: impl Into<String>,
        kind: SourceKind,
        config: BTreeMap<String, Value>,
    ) -> Result<Self, String> {
        let name = name.into();
        rules::validate_source_name(&name)?;
        Ok(Self {
            id,
            name,
            kind,
            config,
        })
    }

    /// Re-validate the current name (e.g. after rename).
    pub fn validate_name(&self) -> Result<(), String> {
        rules::validate_source_name(&self.name)
    }

    /// JSON representation used by the HTTP API.
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "kind": self.kind.as_str(),
            "config": Value::Object(self.config.clone().into_iter().collect()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_roundtrip_as_str_and_parse() {
        assert_eq!(SourceKind::ALL.len(), 12);
        let names = [
            "SDI", "TS", "RTMP", "SRT", "NDI", "ST2110", "RTP", "FILELOOP", "SLATE", "ATSSD",
            "ST2022", "MEMMAPPED",
        ];
        for (kind, name) in SourceKind::ALL.iter().zip(names) {
            assert_eq!(kind.as_str(), name);
            assert_eq!(SourceKind::parse(name).unwrap(), *kind);
            assert_eq!(SourceKind::parse(&name.to_lowercase()).unwrap(), *kind);
        }
        assert_eq!(SourceKind::parse(" ST 2110 ").unwrap(), SourceKind::St2110);
        assert_eq!(SourceKind::parse("st-2110").unwrap(), SourceKind::St2110);
        assert_eq!(SourceKind::parse("mpegts").unwrap(), SourceKind::Ts);
        assert_eq!(SourceKind::parse("rtp").unwrap(), SourceKind::Rtp);
        assert_eq!(SourceKind::parse("file_loop").unwrap(), SourceKind::FileLoop);
        assert_eq!(SourceKind::parse("st 2022").unwrap(), SourceKind::St2022);
        assert!(SourceKind::parse("").is_err());
        assert!(SourceKind::parse("ndi5").is_err());
        // unique wire names
        let mut seen: Vec<&str> = SourceKind::ALL.iter().map(|k| k.as_str()).collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 12);
    }

    #[test]
    fn srt_defaults_match_lc04_decision() {
        assert_eq!(SRT_DEFAULT_LATENCY_MS, 120);
        assert_eq!(SRT_DEFAULT_BUFFER_BYTES, 120_000_000);
        assert_eq!(SRT_DEFAULT_FLOW_CONTROL_PACKETS, 81920);
        let cfg = default_config(SourceKind::Srt);
        assert_eq!(cfg["latency_ms"], 120);
        assert_eq!(cfg["buffer_bytes"], 120_000_000);
        assert_eq!(cfg["flow_control_packets"], 81920);
    }

    #[test]
    fn ts_defaults_have_multicast_and_port() {
        let cfg = default_config(SourceKind::Ts);
        assert_eq!(cfg["multicast_ip"], TS_DEFAULT_MULTICAST_IP);
        assert_eq!(cfg["port"], TS_DEFAULT_PORT);
        assert_eq!(cfg["ts_over_rtp"], false);
        assert_eq!(cfg["enable_ssm"], false);
        assert!(SourceKind::parse(&cfg["multicast_ip"].to_string()).is_err());
    }

    #[test]
    fn other_kind_defaults_are_documented_values() {
        assert_eq!(default_config(SourceKind::Rtmp)["stream_name"], "myStream");
        assert_eq!(default_config(SourceKind::Rtmp)["listener_port"], 1935);
        assert_eq!(default_config(SourceKind::Ndi)["discovery_port"], 5960);
        let st = default_config(SourceKind::St2110);
        assert_eq!(st["registry_api_version"], "1.3");
        assert_eq!(st["node_port"], 4212);
        assert_eq!(st["connection_port"], 3215);
        assert_eq!(st["max_audio_streams"], 4);
        assert_eq!(st["nmos"], false);
        assert_eq!(default_config(SourceKind::Sdi)["input_port"], 1);
        // every kind exposes at least one default
        for k in SourceKind::ALL {
            assert!(!default_config_map(k).is_empty());
        }
    }

    #[test]
    fn source_validates_name_and_exposes_defaults() {
        let s = Source::new(1, "SRT 1", SourceKind::Srt).unwrap();
        assert_eq!(s.id, 1);
        assert_eq!(s.name, "SRT 1");
        assert_eq!(s.kind, SourceKind::Srt);
        assert_eq!(s.config["latency_ms"], 120);
        assert!(s.validate_name().is_ok());
        let j = s.to_json();
        assert_eq!(j["kind"], "SRT");
        assert_eq!(j["config"]["buffer_bytes"], 120000000);

        // name validation reuses rules::validate_source_name
        for bad in ["", "  ", "cam:1", "a/b", "a|b", "q?"] {
            assert!(Source::new(2, bad, SourceKind::Sdi).is_err(), "{bad:?} must be rejected");
        }
        for good in ["SDI 1", "cam-A_01", "ST2110 1"] {
            assert!(Source::new(2, good, SourceKind::Sdi).is_ok(), "{good} must be accepted");
        }
        // with_config keeps caller config
        let mut cfg = BTreeMap::new();
        cfg.insert("latency_ms".into(), json!(200));
        let custom = Source::with_config(3, "SRT 2", SourceKind::Srt, cfg).unwrap();
        assert_eq!(custom.config.len(), 1);
        assert_eq!(custom.config["latency_ms"], 200);
        assert!(Source::with_config(4, "bad:name", SourceKind::Srt, BTreeMap::new()).is_err());
    }

    #[test]
    fn config_validation_enforces_srt_tuning_and_ranges() {
        // defaults are valid for every kind
        for k in SourceKind::ALL {
            let cfg = default_config_map(k);
            assert!(validate_config(k, &cfg).is_ok(), "{k:?} defaults must validate");
            assert_eq!(resolve_config(k, None).unwrap(), cfg);
        }
        // SRT defaults satisfy flow_control * 1472 > buffer (81920*1472 = 120,586,240 > 120,000,000)
        assert_eq!(SRT_DEFAULT_FLOW_CONTROL_PACKETS * SRT_PACKET_PAYLOAD_BYTES, 120_586_240);
        let mut m = serde_json::Map::new();
        m.insert("buffer_bytes".into(), json!(120_000_000));
        m.insert("flow_control_packets".into(), json!(81521)); // 81521*1472 = 119,998,912 <= buffer
        assert!(resolve_config(SourceKind::Srt, Some(&m)).is_err());
        m.insert("flow_control_packets".into(), json!(81522)); // 81522*1472 = 120,000,384 > 120,000,000
        assert_eq!(81522u64 * 1472, 120_000_384);
        assert!(resolve_config(SourceKind::Srt, Some(&m)).is_ok());
        for (key, bad) in [
            ("latency_ms", json!(0)),
            ("latency_ms", json!(-5)),
            ("latency_ms", json!(60_001)),
            ("latency_ms", json!(1.5)),
            ("latency_ms", json!("120")),
            ("buffer_bytes", json!(0)),
            ("buffer_bytes", json!(120_000_000.0)),
            ("flow_control_packets", json!(0)),
            ("flow_control_packets", json!(-1)),
            ("unknown_key", json!(1)),
        ] {
            let mut m = serde_json::Map::new();
            m.insert(key.into(), bad.clone());
            assert!(resolve_config(SourceKind::Srt, Some(&m)).is_err(), "{key}={bad} must be rejected");
        }
        // other kinds
        for (kind, key, bad) in [
            (SourceKind::Ts, "port", json!(0)),
            (SourceKind::Ts, "port", json!(70000)),
            (SourceKind::Ts, "enable_ssm", json!("yes")),
            (SourceKind::Ts, "multicast_ip", json!("")),
            (SourceKind::Sdi, "max_time_shift_secs", json!(11)),
            (SourceKind::Sdi, "force_8bit_video", json!(1)),
            (SourceKind::Rtmp, "stream_name", json!("")),
            (SourceKind::Rtmp, "listener_port", json!(0)),
            (SourceKind::Ndi, "discovery_port", json!(0)),
            (SourceKind::St2110, "max_audio_streams", json!(5)),
            (SourceKind::St2110, "max_audio_streams", json!(0)),
            (SourceKind::St2110, "nmos", json!("true")),
            (SourceKind::St2110, "connection_port", json!(0)),
        ] {
            let mut m = serde_json::Map::new();
            m.insert(key.into(), bad.clone());
            assert!(resolve_config(kind, Some(&m)).is_err(), "{kind:?} {key}={bad} must be rejected");
        }
        // valid overlays merge over defaults
        let mut m = serde_json::Map::new();
        m.insert("latency_ms".into(), json!(200));
        let cfg = resolve_config(SourceKind::Srt, Some(&m)).unwrap();
        assert_eq!(cfg["latency_ms"], 200);
        assert_eq!(cfg["buffer_bytes"], 120_000_000);
        assert_eq!(cfg["flow_control_packets"], 81920);
    }
}
