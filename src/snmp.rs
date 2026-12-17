//! SNMP OIDs for the Telestream-Live MIB branch (cleanroom-spec/30 §11.3; evidence table).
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
