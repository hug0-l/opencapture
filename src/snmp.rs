//! SNMP OIDs for the the original vendor-Live MIB branch (cleanroom-spec/30 §11.3; evidence table).
//! telestream(47445) . enterpriseProducts(1) . enterpriseLiveProduct(1) . MIB(1) . rest
pub const ENTERPRISE_BASE: &str = "1.3.6.1.4.1.47445";
pub const TELP: &str = "1.3.6.1.4.1.47445.1.1";
pub const MIB_ROOT: &str = "1.3.6.1.4.1.47445.1.1.1";

pub const LIVE_ST_CFG_MANUFACTURER: &str = "1.3.6.1.4.1.47445.1.1.1.1.1.1.1";
pub const LIVE_ST_CFG_SERVER_NAME: &str = "1.3.6.1.4.1.47445.1.1.1.1.1.1.2";
pub const LIVE_SOURCE_NAME: &str = "1.3.6.1.4.1.47445.1.1.1.1.3.1.1";
pub const LIVE_LOSS_OF_SIGNAL_STATE: &str = "1.3.6.1.4.1.47445.1.1.1.1.3.1.2";
pub const LIVE_ENCODER_NAME: &str = "1.3.6.1.4.1.47445.1.1.1.1.3.1.3";
pub const LIVE_ENCODER_FAILED_STATE: &str = "1.3.6.1.4.1.47445.1.1.1.1.3.1.4";
pub const LIVE_DISK_SPACE_STATE: &str = "1.3.6.1.4.1.47445.1.1.1.1.3.1.5";

pub const NOTIF_LOSS_OF_SIGNAL: &str = "1.3.6.1.4.1.47445.1.1.1.1.10.0.1";
pub const NOTIF_ENCODER_FAILED: &str = "1.3.6.1.4.1.47445.1.1.1.1.10.0.2";
pub const NOTIF_DISK_SPACE: &str = "1.3.6.1.4.1.47445.1.1.1.1.10.0.3";

/// Status object OIDs used in the liveProdStatusGroup conformance group.
pub const STATUS_GROUP: [(&str, &str); 5] = [
    ("liveStCfgManufacturer", LIVE_ST_CFG_MANUFACTURER),
    ("liveStCfgServerName", LIVE_ST_CFG_SERVER_NAME),
    ("liveSourceName", LIVE_SOURCE_NAME),
    ("liveLossOfSignalState", LIVE_LOSS_OF_SIGNAL_STATE),
    ("liveDiskSpaceState", LIVE_DISK_SPACE_STATE),
];

/// Loss-of-signal value convention: "true" = lost, "false" = gained (README).
pub fn los_value(lost: bool) -> &'static str { if lost { "true" } else { "false" } }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiskSpaceState { Low, Critical, Exhausted }
impl DiskSpaceState {
    pub fn as_str(&self) -> &'static str {
        match self { DiskSpaceState::Low => "Low", DiskSpaceState::Critical => "Critical", DiskSpaceState::Exhausted => "Exhausted" }
    }
}

/// Notification types defined by TELESTREAM-ENTERPRISE-LIVE-MIB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrapKind { LossOfSignal, EncoderFailed, DiskSpace }

impl TrapKind {
    pub fn name(self) -> &'static str {
        match self {
            TrapKind::LossOfSignal => "liveLossOfSignalEv",
            TrapKind::EncoderFailed => "liveEncoderFailedEv",
            TrapKind::DiskSpace => "liveDiskSpaceEv",
        }
    }

    pub fn oid(self) -> &'static str {
        match self {
            TrapKind::LossOfSignal => NOTIF_LOSS_OF_SIGNAL,
            TrapKind::EncoderFailed => NOTIF_ENCODER_FAILED,
            TrapKind::DiskSpace => NOTIF_DISK_SPACE,
        }
    }

    /// Varbind object OIDs in the order listed by the MIB notification definitions.
    pub fn varbind_oids(self) -> &'static [&'static str] {
        match self {
            TrapKind::LossOfSignal => &[
                LIVE_ST_CFG_MANUFACTURER,
                LIVE_ST_CFG_SERVER_NAME,
                LIVE_SOURCE_NAME,
                LIVE_LOSS_OF_SIGNAL_STATE,
            ],
            TrapKind::EncoderFailed => &[
                LIVE_ST_CFG_MANUFACTURER,
                LIVE_ST_CFG_SERVER_NAME,
                LIVE_ENCODER_NAME,
                LIVE_ENCODER_FAILED_STATE,
            ],
            TrapKind::DiskSpace => &[
                LIVE_ST_CFG_MANUFACTURER,
                LIVE_ST_CFG_SERVER_NAME,
                LIVE_DISK_SPACE_STATE,
            ],
        }
    }
}

/// A notification event ready to be emitted by the (own) SNMP agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrapEvent {
    pub kind: TrapKind,
    pub manufacturer: String,
    pub server_name: String,
    /// Source name for LossOfSignal, encoder name for EncoderFailed, empty for DiskSpace.
    pub subject: String,
    /// `"true"`/`"false"` for LOS/encoder booleans; Low/Critical/Exhausted for disk.
    pub state: String,
    pub timestamp_ms: u64,
}

impl TrapEvent {
    pub fn new(kind: TrapKind, server_name: &str, subject: &str, state: &str, timestamp_ms: u64) -> Self {
        Self {
            kind,
            manufacturer: "OpenCapture".to_string(),
            server_name: server_name.to_string(),
            subject: subject.to_string(),
            state: state.to_string(),
            timestamp_ms,
        }
    }

    pub fn oid(&self) -> &'static str { self.kind.oid() }

    /// `(oid, value)` varbind list in MIB order.
    pub fn varbinds(&self) -> Vec<(String, String)> {
        let sl = |s: &str| s.to_string();
        match self.kind {
            TrapKind::LossOfSignal => vec![
                (sl(LIVE_ST_CFG_MANUFACTURER), self.manufacturer.clone()),
                (sl(LIVE_ST_CFG_SERVER_NAME), self.server_name.clone()),
                (sl(LIVE_SOURCE_NAME), self.subject.clone()),
                (sl(LIVE_LOSS_OF_SIGNAL_STATE), self.state.clone()),
            ],
            TrapKind::EncoderFailed => vec![
                (sl(LIVE_ST_CFG_MANUFACTURER), self.manufacturer.clone()),
                (sl(LIVE_ST_CFG_SERVER_NAME), self.server_name.clone()),
                (sl(LIVE_ENCODER_NAME), self.subject.clone()),
                (sl(LIVE_ENCODER_FAILED_STATE), self.state.clone()),
            ],
            TrapKind::DiskSpace => vec![
                (sl(LIVE_ST_CFG_MANUFACTURER), self.manufacturer.clone()),
                (sl(LIVE_ST_CFG_SERVER_NAME), self.server_name.clone()),
                (sl(LIVE_DISK_SPACE_STATE), self.state.clone()),
            ],
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "kind": self.kind.name(),
            "trapOid": self.oid(),
            "timestampMs": self.timestamp_ms,
            "varbinds": self.varbinds().into_iter()
                .map(|(oid, value)| serde_json::json!({"oid": oid, "value": value}))
                .collect::<Vec<_>>(),
        })
    }
}

pub fn loss_of_signal_trap(server_name: &str, source: &str, lost: bool, timestamp_ms: u64) -> TrapEvent {
    TrapEvent::new(TrapKind::LossOfSignal, server_name, source, los_value(lost), timestamp_ms)
}

pub fn encoder_failed_trap(server_name: &str, encoder: &str, failed: bool, timestamp_ms: u64) -> TrapEvent {
    TrapEvent::new(TrapKind::EncoderFailed, server_name, encoder, los_value(failed), timestamp_ms)
}

pub fn disk_space_trap(server_name: &str, state: DiskSpaceState, timestamp_ms: u64) -> TrapEvent {
    TrapEvent::new(TrapKind::DiskSpace, server_name, "", state.as_str(), timestamp_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trap_oids_and_varbind_orders_match_mib() {
        let ev = loss_of_signal_trap("cap1", "SDI 1", true, 1234);
        assert_eq!(ev.oid(), NOTIF_LOSS_OF_SIGNAL);
        assert_eq!(ev.kind.name(), "liveLossOfSignalEv");
        let vb: Vec<String> = ev.varbinds().into_iter().map(|(o, _)| o).collect();
        assert_eq!(vb, vec![LIVE_ST_CFG_MANUFACTURER, LIVE_ST_CFG_SERVER_NAME, LIVE_SOURCE_NAME, LIVE_LOSS_OF_SIGNAL_STATE]);
        assert_eq!(ev.varbinds()[3].1, "true");
        let j = ev.to_json();
        assert_eq!(j["trapOid"], NOTIF_LOSS_OF_SIGNAL);
        assert_eq!(j["varbinds"].as_array().unwrap().len(), 4);

        let enc = encoder_failed_trap("cap1", "enc-A", false, 5);
        assert_eq!(enc.oid(), NOTIF_ENCODER_FAILED);
        assert_eq!(enc.varbinds().len(), 4);
        assert_eq!(enc.varbinds()[2].1, "enc-A");
        assert_eq!(enc.varbinds()[3].1, "false");

        let dsk = disk_space_trap("cap1", DiskSpaceState::Critical, 9);
        assert_eq!(dsk.oid(), NOTIF_DISK_SPACE);
        assert_eq!(dsk.kind.name(), "liveDiskSpaceEv");
        let vb = dsk.varbinds();
        assert_eq!(vb.len(), 3);
        assert_eq!(vb[2], (LIVE_DISK_SPACE_STATE.to_string(), "Critical".to_string()));
    }
}
