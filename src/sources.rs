//! Source-type model for Source Manager (cleanroom-spec/30 §5, cleanroom-spec/31 §1).
//!
//! Six documented source kinds: SDI, MPEG-2 TS over UDP/RTP, RTMP, SRT, NDI and
//! ST 2110 + NMOS. Per-kind defaults are OpenCapture config defaults; where the
//! clean-room register closes a value (LC-04: SRT latency 120 ms, buffer 120000000 B,
//! flow control 81920 packets) that value is normative here.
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SourceKind {
    Sdi,
    Ts,
    Rtmp,
    Srt,
    Ndi,
    St2110,
}

impl SourceKind {
    /// All six kinds in documentation order.
    pub const ALL: [SourceKind; 6] = [
        SourceKind::Sdi,
        SourceKind::Ts,
        SourceKind::Rtmp,
        SourceKind::Srt,
        SourceKind::Ndi,
        SourceKind::St2110,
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
    }
    m
}

/// Default configuration for a source kind as a JSON object.
pub fn default_config(kind: SourceKind) -> Value {
    Value::Object(default_config_map(kind).into_iter().collect())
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
        assert_eq!(SourceKind::ALL.len(), 6);
        let names = ["SDI", "TS", "RTMP", "SRT", "NDI", "ST2110"];
        for (kind, name) in SourceKind::ALL.iter().zip(names) {
            assert_eq!(kind.as_str(), name);
            assert_eq!(SourceKind::parse(name).unwrap(), *kind);
            assert_eq!(SourceKind::parse(&name.to_lowercase()).unwrap(), *kind);
        }
        assert_eq!(SourceKind::parse(" ST 2110 ").unwrap(), SourceKind::St2110);
        assert_eq!(SourceKind::parse("st-2110").unwrap(), SourceKind::St2110);
        assert_eq!(SourceKind::parse("mpegts").unwrap(), SourceKind::Ts);
        assert!(SourceKind::parse("").is_err());
        assert!(SourceKind::parse("ndi5").is_err());
        // unique wire names
        let mut seen: Vec<&str> = SourceKind::ALL.iter().map(|k| k.as_str()).collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 6);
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
}
