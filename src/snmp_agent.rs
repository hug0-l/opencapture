//! Own minimal SNMPv2c agent (std-only UDP + BER): GetRequest (0xA0), GetNextRequest (0xA1),
//! Response (0xA2) and Trapv2 (0xA7) over UDP.
//!
//! Transport (bind address, UDP port, community, trap port) is not specified by the vendor
//! evidence (G-S09); the defaults here are OpenCapture-defined: agent `127.0.0.1:163`,
//! community `public`, trap target `127.0.0.1:162`.
//!
//! Object tree: all 26 symbols of `TELESTREAM-ENTERPRISE-LIVE-MIB` from the evidence TSV are
//! listed in [`MIB_OBJECTS`] with their exact OIDs.  The seven `OBJECT-TYPE` scalars are
//! readable; GET accepts the assigned OID from the TSV as well as its `.0` scalar instance
//! suffix.  GETNEXT walks the seven scalar OIDs in lexicographic order (the MIB defines no
//! `INDEX`/table, G-S06, so no per-source row indexing is invented).
use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{json, Value};

use crate::snmp::{
    self, DiskSpaceState, TrapEvent, LIVE_DISK_SPACE_STATE, LIVE_ENCODER_FAILED_STATE,
    LIVE_ENCODER_NAME, LIVE_LOSS_OF_SIGNAL_STATE, LIVE_SOURCE_NAME, LIVE_ST_CFG_MANUFACTURER,
    LIVE_ST_CFG_SERVER_NAME,
};
use crate::workflow::{CaptureEngine, ChannelState};

// ---------------- OpenCapture-defined transport defaults ----------------

pub const DEFAULT_BIND: &str = "127.0.0.1";
pub const DEFAULT_AGENT_PORT: u16 = 163;
pub const DEFAULT_COMMUNITY: &str = "public";
pub const DEFAULT_SERVER_NAME: &str = "opencapture";
pub const DEFAULT_TRAP_TARGET: &str = "127.0.0.1:162";
pub const DEFAULT_TRAP_PORT: u16 = 162;
pub const MANUFACTURER: &str = "OpenCapture";

// ---------------- SNMP/BER constants ----------------

pub const SNMP_VERSION_2C: i64 = 1;
pub const TAG_INTEGER: u8 = 0x02;
pub const TAG_OCTET_STRING: u8 = 0x04;
pub const TAG_NULL: u8 = 0x05;
pub const TAG_OID: u8 = 0x06;
pub const TAG_SEQUENCE: u8 = 0x30;
pub const TAG_IPADDRESS: u8 = 0x40;
pub const TAG_COUNTER32: u8 = 0x41;
pub const TAG_GAUGE32: u8 = 0x42;
pub const TAG_TIMETICKS: u8 = 0x43;
pub const TAG_OPAQUE: u8 = 0x44;
pub const TAG_COUNTER64: u8 = 0x46;
pub const TAG_NO_SUCH_OBJECT: u8 = 0x80;
pub const TAG_NO_SUCH_INSTANCE: u8 = 0x81;
pub const TAG_END_OF_MIB_VIEW: u8 = 0x82;
pub const PDU_GET_REQUEST: u8 = 0xA0;
pub const PDU_GET_NEXT_REQUEST: u8 = 0xA1;
pub const PDU_RESPONSE: u8 = 0xA2;
pub const PDU_INFORM_REQUEST: u8 = 0xA6;
pub const PDU_TRAP_V2: u8 = 0xA7;

pub const SYS_UPTIME_OID: &str = "1.3.6.1.2.1.1.3.0";
pub const SNMP_TRAP_OID: &str = "1.3.6.1.6.3.1.1.4.1.0";

// ---------------- MIB catalog (evidence/capture-snmp-mib-objects.tsv, 26 rows) ----------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MibObject {
    pub name: &'static str,
    pub kind: &'static str,
    pub oid: &'static str,
    pub syntax: &'static str,
}

const fn obj(name: &'static str, kind: &'static str, oid: &'static str, syntax: &'static str) -> MibObject {
    MibObject { name, kind, oid, syntax }
}

/// All 26 symbols of the MIB evidence table (exact `full_oid_base` values).
pub const MIB_OBJECTS: [MibObject; 26] = [
    obj("telestream", "MODULE-IDENTITY", "1.3.6.1.4.1.47445", ""),
    obj("telestreamEnterpriseProducts", "OBJECT-IDENTITY", "1.3.6.1.4.1.47445.1", ""),
    obj("telestreamDesktopProducts", "OBJECT-IDENTITY", "1.3.6.1.4.1.47445.2", ""),
    obj("telestreamEnterpriseLiveProduct", "OBJECT-IDENTITY", "1.3.6.1.4.1.47445.1.1", ""),
    obj("telestreamEnterpriseLiveProductMIB", "MODULE-IDENTITY", "1.3.6.1.4.1.47445.1.1.1", ""),
    obj("liveProductConfig", "OBJECT-IDENTITY", "1.3.6.1.4.1.47445.1.1.1.1", ""),
    obj("liveStaticConfig", "OBJECT-IDENTITY", "1.3.6.1.4.1.47445.1.1.1.1.1", ""),
    obj("liveStCfgManufacturer", "OBJECT-TYPE", LIVE_ST_CFG_MANUFACTURER, "OBJECT IDENTIFIER"),
    obj("liveStCfgServerName", "OBJECT-TYPE", LIVE_ST_CFG_SERVER_NAME, "DisplayString"),
    obj("liveProdStatus", "OBJECT-IDENTITY", "1.3.6.1.4.1.47445.1.1.1.3", ""),
    obj("liveSourceStatus", "OBJECT-IDENTITY", "1.3.6.1.4.1.47445.1.1.1.3.1", ""),
    obj("liveSourceName", "OBJECT-TYPE", LIVE_SOURCE_NAME, "DisplayString"),
    obj("liveLossOfSignalState", "OBJECT-TYPE", LIVE_LOSS_OF_SIGNAL_STATE, "DisplayString"),
    obj("liveEncoderName", "OBJECT-TYPE", LIVE_ENCODER_NAME, "DisplayString"),
    obj("liveEncoderFailedState", "OBJECT-TYPE", LIVE_ENCODER_FAILED_STATE, "DisplayString"),
    obj("liveDiskSpaceState", "OBJECT-TYPE", LIVE_DISK_SPACE_STATE, "DisplayString"),
    obj("liveProdEvents", "OBJECT-IDENTITY", "1.3.6.1.4.1.47445.1.1.1.10", ""),
    obj("liveEventList", "OBJECT-IDENTITY", "1.3.6.1.4.1.47445.1.1.1.10.0", ""),
    obj("liveLossOfSignalEv", "NOTIFICATION-TYPE", snmp::NOTIF_LOSS_OF_SIGNAL, ""),
    obj("liveEncoderFailedEv", "NOTIFICATION-TYPE", snmp::NOTIF_ENCODER_FAILED, ""),
    obj("liveDiskSpaceEv", "NOTIFICATION-TYPE", snmp::NOTIF_DISK_SPACE, ""),
    obj("liveProdConformance", "OBJECT-IDENTITY", "1.3.6.1.4.1.47445.1.1.1.20", ""),
    obj("liveConformanceGroups", "OBJECT-IDENTITY", "1.3.6.1.4.1.47445.1.1.1.20.1", ""),
    obj("liveProdStatusGroup", "OBJECT-GROUP", "1.3.6.1.4.1.47445.1.1.1.20.1.3", ""),
    obj("liveProdNotificationGroup", "NOTIFICATION-GROUP", "1.3.6.1.4.1.47445.1.1.1.20.1.5", ""),
    obj("liveCompliance", "MODULE-COMPLIANCE", "1.3.6.1.4.1.47445.1.1.1.20.2", ""),
];

pub fn mib_object_by_name(name: &str) -> Option<&'static MibObject> {
    MIB_OBJECTS.iter().find(|o| o.name == name)
}

pub fn mib_object_by_oid(oid: &str) -> Option<&'static MibObject> {
    if let Some(o) = MIB_OBJECTS.iter().find(|o| o.oid == oid) {
        return Some(o);
    }
    let base = oid.strip_suffix(".0")?;
    MIB_OBJECTS.iter().find(|o| o.oid == base)
}

/// The seven readable scalar `OBJECT-TYPE` symbols in OID order.
pub fn scalar_objects() -> Vec<&'static MibObject> {
    let mut v: Vec<&'static MibObject> = MIB_OBJECTS.iter().filter(|o| o.kind == "OBJECT-TYPE").collect();
    v.sort_by(|a, b| parse_oid(a.oid).cmp(&parse_oid(b.oid)));
    v
}

// ---------------- BER encoding / decoding ----------------

pub fn encode_length(len: usize) -> Vec<u8> {
    if len < 0x80 {
        return vec![len as u8];
    }
    let mut bytes = Vec::new();
    let mut n = len;
    while n > 0 {
        bytes.push((n & 0xFF) as u8);
        n >>= 8;
    }
    bytes.reverse();
    let mut out = Vec::with_capacity(1 + bytes.len());
    out.push(0x80 | bytes.len() as u8);
    out.extend(bytes);
    out
}

pub fn encode_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + content.len());
    out.push(tag);
    out.extend(encode_length(content.len()));
    out.extend_from_slice(content);
    out
}

/// Parse one TLV; returns `(tag, content, rest)`.
pub fn parse_tlv(input: &[u8]) -> Result<(u8, &[u8], &[u8]), String> {
    if input.len() < 2 {
        return Err("truncated TLV".into());
    }
    let tag = input[0];
    let first = input[1];
    let (len, header) = if first & 0x80 == 0 {
        (first as usize, 2usize)
    } else {
        let n = (first & 0x7F) as usize;
        if n == 0 {
            return Err("indefinite length is not supported".into());
        }
        if n > 4 || input.len() < 2 + n {
            return Err("truncated length".into());
        }
        let mut len = 0usize;
        for &b in &input[2..2 + n] {
            len = (len << 8) | b as usize;
        }
        (len, 2 + n)
    };
    if input.len() < header + len {
        return Err("truncated content".into());
    }
    Ok((tag, &input[header..header + len], &input[header + len..]))
}

pub fn encode_integer(value: i64) -> Vec<u8> {
    let mut bytes = value.to_be_bytes().to_vec();
    while bytes.len() > 1 {
        let first = bytes[0];
        let second = bytes[1];
        if (first == 0x00 && second & 0x80 == 0) || (first == 0xFF && second & 0x80 != 0) {
            bytes.remove(0);
        } else {
            break;
        }
    }
    encode_tlv(TAG_INTEGER, &bytes)
}

pub fn decode_integer(content: &[u8]) -> Result<i64, String> {
    if content.is_empty() || content.len() > 8 {
        return Err("INTEGER content must be 1..=8 bytes".into());
    }
    let mut v: i64 = if content[0] & 0x80 != 0 { -1 } else { 0 };
    for &b in content {
        v = (v << 8) | b as i64;
    }
    Ok(v)
}

/// Minimal big-endian unsigned value with a leading 0x00 when the high bit is set.
pub fn encode_unsigned_bytes(value: u64) -> Vec<u8> {
    let mut bytes = value.to_be_bytes().to_vec();
    while bytes.len() > 1 && bytes[0] == 0 {
        bytes.remove(0);
    }
    if bytes[0] & 0x80 != 0 {
        bytes.insert(0, 0);
    }
    bytes
}

pub fn encode_unsigned(tag: u8, value: u64) -> Vec<u8> {
    encode_tlv(tag, &encode_unsigned_bytes(value))
}

pub fn decode_unsigned(content: &[u8]) -> Result<u64, String> {
    if content.is_empty() || content.len() > 9 {
        return Err("unsigned INTEGER content must be 1..=9 bytes".into());
    }
    if content[0] & 0x80 != 0 {
        return Err("unsigned value is negative".into());
    }
    let mut v: u64 = 0;
    for &b in content {
        v = v.checked_shl(8).ok_or_else(|| "unsigned value overflow".to_string())? | b as u64;
    }
    Ok(v)
}

pub fn encode_octet_string(bytes: &[u8]) -> Vec<u8> {
    encode_tlv(TAG_OCTET_STRING, bytes)
}

pub fn encode_null() -> Vec<u8> {
    encode_tlv(TAG_NULL, &[])
}

/// Parse dotted-decimal OID text into numeric arcs.
pub fn parse_oid(oid: &str) -> Result<Vec<u64>, String> {
    let s = oid.trim().trim_matches('.');
    if s.is_empty() {
        return Err("empty OID".into());
    }
    let mut arcs = Vec::new();
    for part in s.split('.') {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return Err(format!("invalid OID '{oid}'"));
        }
        let v: u64 = part.parse().map_err(|_| format!("invalid OID arc in '{oid}'"))?;
        arcs.push(v);
    }
    if arcs.len() < 2 {
        return Err(format!("OID '{oid}' must have at least two arcs"));
    }
    if arcs[0] > 2 {
        return Err(format!("OID '{oid}' first arc must be 0..=2"));
    }
    if arcs[0] < 2 && arcs[1] >= 40 {
        return Err(format!("OID '{oid}' second arc must be < 40"));
    }
    Ok(arcs)
}

pub fn format_oid(arcs: &[u64]) -> String {
    arcs.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(".")
}

fn encode_subid(mut v: u64, out: &mut Vec<u8>) {
    let mut tmp = vec![(v & 0x7F) as u8];
    v >>= 7;
    while v > 0 {
        tmp.push(((v & 0x7F) as u8) | 0x80);
        v >>= 7;
    }
    tmp.reverse();
    out.extend(tmp);
}

/// Encode an OID TLV (`0x06`).
pub fn encode_oid(oid: &str) -> Result<Vec<u8>, String> {
    let arcs = parse_oid(oid)?;
    let mut content = Vec::new();
    encode_subid(arcs[0] * 40 + arcs[1], &mut content);
    for &a in &arcs[2..] {
        encode_subid(a, &mut content);
    }
    Ok(encode_tlv(TAG_OID, &content))
}

/// Decode OID content bytes (without TLV header) into dotted-decimal text.
pub fn decode_oid_bytes(content: &[u8]) -> Result<String, String> {
    if content.is_empty() {
        return Err("empty OID content".into());
    }
    let mut vals = Vec::new();
    let mut cur: u64 = 0;
    let mut in_progress = false;
    for &b in content {
        cur = cur.checked_shl(7).ok_or_else(|| "OID arc overflow".to_string())? | (b & 0x7F) as u64;
        if b & 0x80 != 0 {
            in_progress = true;
        } else {
            vals.push(cur);
            cur = 0;
            in_progress = false;
        }
    }
    if in_progress {
        return Err("truncated OID subidentifier".into());
    }
    if vals.is_empty() {
        return Err("empty OID".into());
    }
    let first = vals[0];
    let (a, b) = if first < 40 {
        (0, first)
    } else if first < 80 {
        (1, first - 40)
    } else {
        (2, first - 80)
    };
    let mut arcs = vec![a, b];
    arcs.extend_from_slice(&vals[1..]);
    Ok(format_oid(&arcs))
}

// ---------------- Message model ----------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VarBindValue {
    Null,
    Integer(i64),
    OctetString(Vec<u8>),
    Oid(String),
    TimeTicks(u64),
    Counter32(u64),
    Gauge32(u64),
    IpAddress(Vec<u8>),
    NoSuchObject,
    NoSuchInstance,
    EndOfMibView,
    Unknown(u8, Vec<u8>),
}

impl VarBindValue {
    pub fn as_text(&self) -> Option<String> {
        match self {
            VarBindValue::OctetString(b) => Some(String::from_utf8_lossy(b).to_string()),
            VarBindValue::Oid(o) => Some(o.clone()),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarBind {
    pub oid: String,
    pub value: VarBindValue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnmpMessage {
    pub version: i64,
    pub community: String,
    pub pdu_tag: u8,
    pub request_id: i64,
    pub error_status: i64,
    pub error_index: i64,
    pub varbinds: Vec<VarBind>,
}

fn decode_value(tag: u8, content: &[u8]) -> Result<VarBindValue, String> {
    Ok(match tag {
        TAG_NULL => VarBindValue::Null,
        TAG_INTEGER => VarBindValue::Integer(decode_integer(content)?),
        TAG_OCTET_STRING => VarBindValue::OctetString(content.to_vec()),
        TAG_OID => VarBindValue::Oid(decode_oid_bytes(content)?),
        TAG_TIMETICKS => VarBindValue::TimeTicks(decode_unsigned(content)?),
        TAG_COUNTER32 => VarBindValue::Counter32(decode_unsigned(content)?),
        TAG_GAUGE32 => VarBindValue::Gauge32(decode_unsigned(content)?),
        TAG_IPADDRESS => VarBindValue::IpAddress(content.to_vec()),
        TAG_NO_SUCH_OBJECT => VarBindValue::NoSuchObject,
        TAG_NO_SUCH_INSTANCE => VarBindValue::NoSuchInstance,
        TAG_END_OF_MIB_VIEW => VarBindValue::EndOfMibView,
        other => VarBindValue::Unknown(other, content.to_vec()),
    })
}

/// Decode a complete SNMPv2c message (GetRequest / GetNextRequest / Response / Trapv2).
pub fn parse_message(packet: &[u8]) -> Result<SnmpMessage, String> {
    let (tag, content, rest) = parse_tlv(packet)?;
    if tag != TAG_SEQUENCE {
        return Err("SNMP message must be a SEQUENCE".into());
    }
    if !rest.is_empty() {
        return Err("trailing bytes after SNMP message".into());
    }
    let (t, v, r) = parse_tlv(content)?;
    if t != TAG_INTEGER {
        return Err("version must be INTEGER".into());
    }
    let version = decode_integer(v)?;
    let (t, c, r) = parse_tlv(r)?;
    if t != TAG_OCTET_STRING {
        return Err("community must be OCTET STRING".into());
    }
    let community = String::from_utf8_lossy(c).to_string();
    let (pdu_tag, pdu, r) = parse_tlv(r)?;
    if !r.is_empty() {
        return Err("trailing bytes after PDU".into());
    }
    if !matches!(pdu_tag, PDU_GET_REQUEST | PDU_GET_NEXT_REQUEST | PDU_RESPONSE | PDU_INFORM_REQUEST | PDU_TRAP_V2) {
        return Err(format!("unsupported PDU tag 0x{pdu_tag:02X}"));
    }
    let (t, v, r) = parse_tlv(pdu)?;
    if t != TAG_INTEGER {
        return Err("request-id must be INTEGER".into());
    }
    let request_id = decode_integer(v)?;
    let (t, v, r) = parse_tlv(r)?;
    if t != TAG_INTEGER {
        return Err("error-status must be INTEGER".into());
    }
    let error_status = decode_integer(v)?;
    let (t, v, r) = parse_tlv(r)?;
    if t != TAG_INTEGER {
        return Err("error-index must be INTEGER".into());
    }
    let error_index = decode_integer(v)?;
    let (t, vbl, r) = parse_tlv(r)?;
    if t != TAG_SEQUENCE {
        return Err("varbind list must be SEQUENCE".into());
    }
    if !r.is_empty() {
        return Err("trailing bytes after varbind list".into());
    }
    let mut varbinds = Vec::new();
    let mut rest = vbl;
    while !rest.is_empty() {
        let (t, vb, r) = parse_tlv(rest)?;
        if t != TAG_SEQUENCE {
            return Err("varbind must be SEQUENCE".into());
        }
        let (t, oid_b, r2) = parse_tlv(vb)?;
        if t != TAG_OID {
            return Err("varbind name must be OID".into());
        }
        let oid = decode_oid_bytes(oid_b)?;
        let (vt, vv, r3) = parse_tlv(r2)?;
        if !r3.is_empty() {
            return Err("trailing bytes in varbind".into());
        }
        varbinds.push(VarBind { oid, value: decode_value(vt, vv)? });
        rest = r;
    }
    Ok(SnmpMessage { version, community, pdu_tag, request_id, error_status, error_index, varbinds })
}

/// Encode one varbind SEQUENCE from an OID and an already-encoded value TLV.
pub fn encode_varbind_raw(oid: &str, encoded_value: &[u8]) -> Result<Vec<u8>, String> {
    let oid_tlv = encode_oid(oid)?;
    let mut content = Vec::with_capacity(oid_tlv.len() + encoded_value.len());
    content.extend_from_slice(&oid_tlv);
    content.extend_from_slice(encoded_value);
    Ok(encode_tlv(TAG_SEQUENCE, &content))
}

pub fn encode_pdu(pdu_tag: u8, request_id: i64, error_status: i64, error_index: i64, varbinds: &[Vec<u8>]) -> Vec<u8> {
    let vbl = encode_tlv(TAG_SEQUENCE, &varbinds.concat());
    let mut content = Vec::new();
    content.extend(encode_integer(request_id));
    content.extend(encode_integer(error_status));
    content.extend(encode_integer(error_index));
    content.extend(vbl);
    encode_tlv(pdu_tag, &content)
}

pub fn encode_message(community: &str, pdu: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend(encode_integer(SNMP_VERSION_2C));
    body.extend(encode_octet_string(community.as_bytes()));
    body.extend_from_slice(pdu);
    encode_tlv(TAG_SEQUENCE, &body)
}

fn request_pdu(community: &str, request_id: i64, pdu_tag: u8, oids: &[&str]) -> Result<Vec<u8>, String> {
    let mut vbs = Vec::new();
    for oid in oids {
        vbs.push(encode_varbind_raw(oid, &encode_null())?);
    }
    let pdu = encode_pdu(pdu_tag, request_id, 0, 0, &vbs);
    Ok(encode_message(community, &pdu))
}

/// Build a GetRequest (0xA0) packet with NULL varbinds.
pub fn build_get_request(community: &str, request_id: i64, oids: &[&str]) -> Result<Vec<u8>, String> {
    request_pdu(community, request_id, PDU_GET_REQUEST, oids)
}

/// Build a GetNextRequest (0xA1) packet with NULL varbinds.
pub fn build_get_next_request(community: &str, request_id: i64, oids: &[&str]) -> Result<Vec<u8>, String> {
    request_pdu(community, request_id, PDU_GET_NEXT_REQUEST, oids)
}

/// Re-encode a decoded varbind value as a BER TLV.
pub fn encode_value(value: &VarBindValue) -> Result<Vec<u8>, String> {
    Ok(match value {
        VarBindValue::Null => encode_null(),
        VarBindValue::Integer(v) => encode_integer(*v),
        VarBindValue::OctetString(b) => encode_octet_string(b),
        VarBindValue::Oid(o) => encode_oid(o)?,
        VarBindValue::TimeTicks(v) => encode_unsigned(TAG_TIMETICKS, *v),
        VarBindValue::Counter32(v) => encode_unsigned(TAG_COUNTER32, *v),
        VarBindValue::Gauge32(v) => encode_unsigned(TAG_GAUGE32, *v),
        VarBindValue::IpAddress(b) => encode_tlv(TAG_IPADDRESS, b),
        VarBindValue::NoSuchObject => encode_tlv(TAG_NO_SUCH_OBJECT, &[]),
        VarBindValue::NoSuchInstance => encode_tlv(TAG_NO_SUCH_INSTANCE, &[]),
        VarBindValue::EndOfMibView => encode_tlv(TAG_END_OF_MIB_VIEW, &[]),
        VarBindValue::Unknown(tag, b) => encode_tlv(*tag, b),
    })
}

fn trap_varbinds(uptime_ticks: u64, trap_oid: &str, varbinds: &[(String, String)]) -> Result<Vec<Vec<u8>>, String> {
    let mut vbs = Vec::new();
    vbs.push(encode_varbind_raw(SYS_UPTIME_OID, &encode_unsigned(TAG_TIMETICKS, uptime_ticks))?);
    vbs.push(encode_varbind_raw(SNMP_TRAP_OID, &encode_oid(trap_oid)?)?);
    for (oid, value) in varbinds {
        vbs.push(encode_varbind_raw(oid, &encode_octet_string(value.as_bytes()))?);
    }
    Ok(vbs)
}

/// Encode a TrapEvent as an SNMPv2c Trapv2 (0xA7): `sysUpTime.0` (TimeTicks from
/// `timestamp_ms`), `snmpTrapOID.0` (the MIB notification OID), then the event varbinds
/// as OCTET STRING DisplayString values in MIB order.
pub fn encode_trap_event(event: &TrapEvent, community: &str, request_id: i64) -> Result<Vec<u8>, String> {
    let vbs = trap_varbinds(event.timestamp_ms, event.oid(), &event.varbinds())?;
    let pdu = encode_pdu(PDU_TRAP_V2, request_id, 0, 0, &vbs);
    Ok(encode_message(community, &pdu))
}

/// Encode an InformRequest (0xA6, same PDU layout as Trapv2 with the notification varbinds).
/// An SNMPv2c agent acknowledges it with a Response echoing the same varbinds.
pub fn build_inform_request(
    community: &str,
    request_id: i64,
    uptime_ticks: u64,
    trap_oid: &str,
    varbinds: &[(String, String)],
) -> Result<Vec<u8>, String> {
    let vbs = trap_varbinds(uptime_ticks, trap_oid, varbinds)?;
    let pdu = encode_pdu(PDU_INFORM_REQUEST, request_id, 0, 0, &vbs);
    Ok(encode_message(community, &pdu))
}

fn next_request_id() -> i64 {
    use std::sync::atomic::AtomicI64;
    static COUNTER: AtomicI64 = AtomicI64::new(0);
    let c = COUNTER.fetch_add(1, Ordering::Relaxed);
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    ((ms & 0x3fff_ffff) + (c & 0x3fff) + 1) & 0x7fff_ffff
}

// ---------------- Agent view (engine/channels state -> scalar values) ----------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentView {
    pub server_name: String,
    /// Value by scalar base OID (the seven `OBJECT-TYPE` OIDs).
    pub values: BTreeMap<String, String>,
}

fn base_values(server_name: &str) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    values.insert(LIVE_ST_CFG_MANUFACTURER.to_string(), MANUFACTURER.to_string());
    values.insert(LIVE_ST_CFG_SERVER_NAME.to_string(), server_name.to_string());
    values.insert(LIVE_SOURCE_NAME.to_string(), String::new());
    values.insert(LIVE_LOSS_OF_SIGNAL_STATE.to_string(), "false".to_string());
    values.insert(LIVE_ENCODER_NAME.to_string(), String::new());
    values.insert(LIVE_ENCODER_FAILED_STATE.to_string(), "false".to_string());
    values.insert(LIVE_DISK_SPACE_STATE.to_string(), DiskSpaceState::Low.as_str().to_string());
    values
}

impl Default for AgentView {
    fn default() -> Self {
        Self { server_name: DEFAULT_SERVER_NAME.to_string(), values: base_values(DEFAULT_SERVER_NAME) }
    }
}

fn disk_rank(s: &DiskSpaceState) -> u8 {
    match s {
        DiskSpaceState::Low => 0,
        DiskSpaceState::Critical => 1,
        DiskSpaceState::Exhausted => 2,
    }
}

/// `liveDiskSpaceState` derived from the Live Store usage reports and the active
/// warn/critical thresholds: no store / below critical -> `Low` (warnings included),
/// at/above the critical threshold -> `Critical`, 100% -> `Exhausted`.
pub fn disk_space_state(engine: &CaptureEngine) -> DiskSpaceState {
    let mut state = DiskSpaceState::Low;
    for store in &engine.stores {
        if !store.enabled {
            continue;
        }
        let used = engine.store_usage.get(&store.name).copied().unwrap_or(0.0);
        let next = if used >= 100.0 {
            DiskSpaceState::Exhausted
        } else if used >= engine.settings.critical_pct as f32 {
            DiskSpaceState::Critical
        } else {
            DiskSpaceState::Low
        };
        if disk_rank(&next) > disk_rank(&state) {
            state = next;
        }
    }
    state
}

impl AgentView {
    /// Map engine/channel state to the seven status scalars.
    pub fn from_engine(engine: &CaptureEngine, server_name: &str) -> Self {
        let mut values = base_values(server_name);
        if let Some(ch) = engine.channels.first() {
            values.insert(LIVE_SOURCE_NAME.to_string(), ch.source.clone());
            values.insert(LIVE_ENCODER_NAME.to_string(), ch.name.clone());
        }
        let encoder_failed = engine.channels.iter().any(|c| c.state == ChannelState::Failed);
        values.insert(LIVE_ENCODER_FAILED_STATE.to_string(), if encoder_failed { "true" } else { "false" }.to_string());
        values.insert(LIVE_DISK_SPACE_STATE.to_string(), disk_space_state(engine).as_str().to_string());
        Self { server_name: server_name.to_string(), values }
    }

    /// Value lookup: accepts the assigned base OID or its `.0` scalar instance suffix.
    pub fn value(&self, oid: &str) -> Option<&str> {
        if let Some(v) = self.values.get(oid) {
            return Some(v);
        }
        if let Some(base) = oid.strip_suffix(".0") {
            if let Some(v) = self.values.get(base) {
                return Some(v);
            }
        }
        None
    }

    pub fn scalars_json(&self) -> Value {
        let mut m = serde_json::Map::new();
        for (k, v) in &self.values {
            m.insert(k.clone(), json!(v));
        }
        Value::Object(m)
    }
}

// ---------------- Request processing ----------------

#[derive(Clone, Debug)]
pub enum RequestOutcome {
    Get(Vec<u8>),
    GetNext(Vec<u8>),
    /// Response acknowledging an InformRequest (0xA6) by echoing its varbinds.
    Inform(Vec<u8>),
    BadCommunity,
    NotRequest,
    Malformed(String),
}

fn build_inform_response(msg: &SnmpMessage) -> Vec<u8> {
    let mut vbs = Vec::new();
    for vb in &msg.varbinds {
        match encode_varbind_raw(&vb.oid, &encode_value(&vb.value).unwrap_or_else(|_| encode_tlv(TAG_NULL, &[]))) {
            Ok(b) => vbs.push(b),
            Err(_) => {}
        }
    }
    let pdu = encode_pdu(PDU_RESPONSE, msg.request_id, 0, 0, &vbs);
    encode_message(&msg.community, &pdu)
}

fn get_varbind(oid: &str, view: &AgentView) -> Result<Vec<u8>, String> {
    if let Some(val) = view.value(oid) {
        return encode_varbind_raw(oid, &encode_octet_string(val.as_bytes()));
    }
    let base = oid.strip_suffix(".0").unwrap_or(oid);
    let tag = if mib_object_by_oid(base).is_some() { TAG_NO_SUCH_INSTANCE } else { TAG_NO_SUCH_OBJECT };
    encode_varbind_raw(oid, &encode_tlv(tag, &[]))
}

fn get_next_varbind(oid: &str, view: &AgentView) -> Result<Vec<u8>, String> {
    let req_arcs = parse_oid(oid).unwrap_or_default();
    let mut best: Option<(Vec<u64>, &'static str)> = None;
    for obj in scalar_objects() {
        let Ok(arcs) = parse_oid(obj.oid) else { continue };
        if arcs > req_arcs && best.as_ref().map_or(true, |(b, _)| arcs < *b) {
            best = Some((arcs, obj.oid));
        }
    }
    match best {
        Some((_, next_oid)) => {
            let val = view.values.get(next_oid).map(String::as_str).unwrap_or("");
            encode_varbind_raw(next_oid, &encode_octet_string(val.as_bytes()))
        }
        None => encode_varbind_raw(oid, &encode_tlv(TAG_END_OF_MIB_VIEW, &[])),
    }
}

fn build_response(msg: &SnmpMessage, view: &AgentView, next: bool) -> Vec<u8> {
    let mut vbs = Vec::new();
    for vb in &msg.varbinds {
        let enc = if next { get_next_varbind(&vb.oid, view) } else { get_varbind(&vb.oid, view) };
        match enc {
            Ok(b) => vbs.push(b),
            Err(_) => {
                if let Ok(b) = encode_varbind_raw(&vb.oid, &encode_tlv(TAG_NO_SUCH_OBJECT, &[])) {
                    vbs.push(b);
                }
            }
        }
    }
    let pdu = encode_pdu(PDU_RESPONSE, msg.request_id, 0, 0, &vbs);
    encode_message(&msg.community, &pdu)
}

/// Process one received UDP datagram: decode, community check, GET/GETNEXT dispatch and
/// encode the Response packet.  Anything else (bad community, response/trap PDU, malformed
/// BER) is ignored with a reason.
pub fn process_packet(packet: &[u8], community: &str, view: &AgentView) -> RequestOutcome {
    let msg = match parse_message(packet) {
        Ok(m) => m,
        Err(e) => return RequestOutcome::Malformed(e),
    };
    if msg.version != SNMP_VERSION_2C {
        return RequestOutcome::Malformed(format!("unsupported SNMP version {}", msg.version));
    }
    if msg.community != community {
        return RequestOutcome::BadCommunity;
    }
    match msg.pdu_tag {
        PDU_GET_REQUEST => RequestOutcome::Get(build_response(&msg, view, false)),
        PDU_GET_NEXT_REQUEST => RequestOutcome::GetNext(build_response(&msg, view, true)),
        PDU_INFORM_REQUEST => RequestOutcome::Inform(build_inform_response(&msg)),
        _ => RequestOutcome::NotRequest,
    }
}

/// Convenience wrapper returning the Response bytes for Get/GetNext/Inform requests only.
pub fn handle_request(packet: &[u8], community: &str, view: &AgentView) -> Option<Vec<u8>> {
    match process_packet(packet, community, view) {
        RequestOutcome::Get(b) | RequestOutcome::GetNext(b) | RequestOutcome::Inform(b) => Some(b),
        _ => None,
    }
}

// ---------------- Trap sending over UDP ----------------

pub fn resolve_target(target: &str) -> Result<SocketAddr, String> {
    let t = target.trim();
    if t.is_empty() {
        return Err("trap target must not be empty".into());
    }
    let mut addrs = t
        .to_socket_addrs()
        .map_err(|e| format!("invalid trap target '{t}': {e}"))?;
    addrs.next().ok_or_else(|| format!("invalid trap target '{t}': no address resolved"))
}

/// Encode `event` as a Trapv2 packet and send it to `addr` from an ephemeral UDP socket.
pub fn send_trap_to_addr(event: &TrapEvent, addr: SocketAddr, community: &str) -> Result<usize, String> {
    let packet = encode_trap_event(event, community, next_request_id())?;
    let bind_addr: SocketAddr = if addr.is_ipv6() { "[::]:0".parse().unwrap() } else { "0.0.0.0:0".parse().unwrap() };
    let socket = UdpSocket::bind(bind_addr).map_err(|e| format!("cannot open UDP socket: {e}"))?;
    socket.send_to(&packet, addr).map_err(|e| format!("UDP send to {addr} failed: {e}"))
}

/// Resolve `target` (`host:port`) and send the TrapEvent; returns `(bytes_sent, addr)`.
pub fn send_trap(event: &TrapEvent, target: &str, community: &str) -> Result<(usize, SocketAddr), String> {
    let addr = resolve_target(target)?;
    let n = send_trap_to_addr(event, addr, community)?;
    Ok((n, addr))
}

// ---------------- Runtime state stored in the engine ----------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentConfig {
    pub bind: String,
    pub port: u16,
    pub community: String,
    pub enabled: bool,
    pub server_name: String,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            bind: DEFAULT_BIND.to_string(),
            port: DEFAULT_AGENT_PORT,
            community: DEFAULT_COMMUNITY.to_string(),
            enabled: false,
            server_name: DEFAULT_SERVER_NAME.to_string(),
        }
    }
}

impl AgentConfig {
    pub fn address(&self) -> String {
        match self.bind.parse::<IpAddr>() {
            Ok(ip) => SocketAddr::new(ip, self.port).to_string(),
            Err(_) => format!("{}:{}", self.bind, self.port),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "bind": self.bind,
            "port": self.port,
            "address": self.address(),
            "community": self.community,
            "enabled": self.enabled,
            "server_name": self.server_name,
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        let t = self.bind.trim();
        if t.parse::<IpAddr>().is_err() {
            return Err(format!("bind must be an IP address (got '{}')", self.bind));
        }
        if self.port == 0 {
            return Err("port must be 1..=65535".into());
        }
        if self.community.trim().is_empty() {
            return Err("community must not be empty".into());
        }
        if self.server_name.trim().is_empty() {
            return Err("server_name must not be empty".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AgentStats {
    pub received: u64,
    pub requests: u64,
    pub get_requests: u64,
    pub getnext_requests: u64,
    pub responses: u64,
    pub dropped: u64,
    pub bad_community: u64,
    pub malformed: u64,
    pub inform_requests: u64,
    pub traps_sent: u64,
    pub last_peer: Option<String>,
    pub last_target: Option<String>,
    pub last_error: Option<String>,
}

impl AgentStats {
    pub fn to_json(&self) -> Value {
        json!({
            "received": self.received,
            "requests": self.requests,
            "get_requests": self.get_requests,
            "getnext_requests": self.getnext_requests,
            "responses": self.responses,
            "dropped": self.dropped,
            "bad_community": self.bad_community,
            "malformed": self.malformed,
            "inform_requests": self.inform_requests,
            "traps_sent": self.traps_sent,
            "last_peer": self.last_peer,
            "last_target": self.last_target,
            "last_error": self.last_error,
        })
    }
}

/// Blocking UDP serve loop; stops when `stop` becomes true (socket read timeout 150 ms).
pub fn serve_agent(
    socket: UdpSocket,
    community: String,
    view: Arc<Mutex<AgentView>>,
    stats: Arc<Mutex<AgentStats>>,
    stop: Arc<AtomicBool>,
) {
    let _ = socket.set_read_timeout(Some(Duration::from_millis(150)));
    let mut buf = [0u8; 65535];
    while !stop.load(Ordering::SeqCst) {
        match socket.recv_from(&mut buf) {
            Ok((n, peer)) => {
                let snapshot = match view.lock() {
                    Ok(v) => v.clone(),
                    Err(p) => p.into_inner().clone(),
                };
                let outcome = process_packet(&buf[..n], &community, &snapshot);
                let mut st = stats.lock().unwrap_or_else(|p| p.into_inner());
                st.received += 1;
                st.last_peer = Some(peer.to_string());
                match outcome {
                    RequestOutcome::Get(bytes) => {
                        let _ = socket.send_to(&bytes, peer);
                        st.requests += 1;
                        st.get_requests += 1;
                        st.responses += 1;
                    }
                    RequestOutcome::GetNext(bytes) => {
                        let _ = socket.send_to(&bytes, peer);
                        st.requests += 1;
                        st.getnext_requests += 1;
                        st.responses += 1;
                    }
                    RequestOutcome::Inform(bytes) => {
                        let _ = socket.send_to(&bytes, peer);
                        st.requests += 1;
                        st.inform_requests += 1;
                        st.responses += 1;
                    }
                    RequestOutcome::BadCommunity => {
                        st.dropped += 1;
                        st.bad_community += 1;
                        st.last_error = Some("community mismatch".into());
                    }
                    RequestOutcome::NotRequest => {
                        st.dropped += 1;
                        st.last_error = Some("not a GetRequest/GetNextRequest".into());
                    }
                    RequestOutcome::Malformed(e) => {
                        st.dropped += 1;
                        st.malformed += 1;
                        st.last_error = Some(e);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                let mut st = stats.lock().unwrap_or_else(|p| p.into_inner());
                st.dropped += 1;
                st.last_error = Some(e.to_string());
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

/// Spawn the UDP serve loop on a background thread.
pub fn spawn_agent(
    socket: UdpSocket,
    community: String,
    view: Arc<Mutex<AgentView>>,
    stats: Arc<Mutex<AgentStats>>,
    stop: Arc<AtomicBool>,
) -> JoinHandle<()> {
    std::thread::spawn(move || serve_agent(socket, community, view, stats, stop))
}

/// Engine-owned runtime: config, shared view/stats for the background thread and its handle.
pub struct AgentRuntime {
    pub config: AgentConfig,
    pub view: Arc<Mutex<AgentView>>,
    pub stats: Arc<Mutex<AgentStats>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    bound: Option<SocketAddr>,
}

impl Default for AgentRuntime {
    fn default() -> Self {
        Self {
            config: AgentConfig::default(),
            view: Arc::new(Mutex::new(AgentView::default())),
            stats: Arc::new(Mutex::new(AgentStats::default())),
            stop: Arc::new(AtomicBool::new(false)),
            handle: None,
            bound: None,
        }
    }
}

impl AgentRuntime {
    pub fn is_running(&self) -> bool {
        self.handle.is_some()
    }

    pub fn bound(&self) -> Option<SocketAddr> {
        self.bound
    }

    /// Stop the background agent thread (waits for the read timeout to elapse).
    pub fn stop(&mut self) {
        if let Some(h) = self.handle.take() {
            self.stop.store(true, Ordering::SeqCst);
            let _ = h.join();
        }
        self.bound = None;
    }

    /// Start (or restart) the UDP agent with the current `config` and the supplied view.
    pub fn start(&mut self, view: AgentView) -> Result<(), String> {
        self.stop();
        self.config.validate()?;
        let ip: IpAddr = self.config.bind.trim().parse().map_err(|e| format!("invalid bind address: {e}"))?;
        let addr = SocketAddr::new(ip, self.config.port);
        let socket = UdpSocket::bind(addr).map_err(|e| format!("cannot bind {addr}: {e}"))?;
        let local = socket.local_addr().ok();
        {
            let mut v = self.view.lock().unwrap_or_else(|p| p.into_inner());
            *v = view;
        }
        {
            let mut st = self.stats.lock().unwrap_or_else(|p| p.into_inner());
            *st = AgentStats::default();
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = stop.clone();
        let handle = spawn_agent(socket, self.config.community.clone(), self.view.clone(), self.stats.clone(), stop);
        self.handle = Some(handle);
        self.bound = local;
        Ok(())
    }

    /// Refresh the shared view from the live engine/channel state.
    pub fn refresh(&self, engine: &CaptureEngine) {
        let next = AgentView::from_engine(engine, &self.config.server_name);
        let mut v = self.view.lock().unwrap_or_else(|p| p.into_inner());
        *v = next;
    }

    pub fn record_trap_sent(&self, target: &str) {
        let mut st = self.stats.lock().unwrap_or_else(|p| p.into_inner());
        st.traps_sent += 1;
        st.last_target = Some(target.to_string());
    }

    /// `GET /api/snmp/agent` document: config, run state, counters, MIB catalog and scalars.
    pub fn status_json(&self, engine: &CaptureEngine) -> Value {
        self.refresh(engine);
        let scalars = self.view.lock().map(|v| v.scalars_json()).unwrap_or(Value::Null);
        let stats = self.stats.lock().map(|s| s.to_json()).unwrap_or(Value::Null);
        let objects: Vec<Value> = MIB_OBJECTS.iter().map(|o| json!({
            "name": o.name, "kind": o.kind, "oid": o.oid, "syntax": o.syntax,
            "readable": o.kind == "OBJECT-TYPE",
        })).collect();
        json!({
            "ok": true,
            "config": self.config.to_json(),
            "running": self.is_running(),
            "bound": self.bound.map(|a| a.to_string()),
            "stats": stats,
            "defaults": {
                "bind": DEFAULT_BIND,
                "port": DEFAULT_AGENT_PORT,
                "community": DEFAULT_COMMUNITY,
                "server_name": DEFAULT_SERVER_NAME,
                "trap_target": DEFAULT_TRAP_TARGET,
                "trap_port": DEFAULT_TRAP_PORT,
            },
            "mib": { "count": objects.len(), "objects": objects },
            "scalars": scalars,
        })
    }
}

impl Drop for AgentRuntime {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snmp::{loss_of_signal_trap, DiskSpaceState, LIVE_SOURCE_NAME};

    #[test]
    fn catalog_lists_all_26_evidence_objects_with_parseable_oids() {
        assert_eq!(MIB_OBJECTS.len(), 26);
        let mut names: Vec<&str> = MIB_OBJECTS.iter().map(|o| o.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 26, "names must be unique");
        let mut oids: Vec<Vec<u64>> = MIB_OBJECTS.iter().map(|o| parse_oid(o.oid).unwrap()).collect();
        oids.sort();
        oids.dedup();
        assert_eq!(oids.len(), 26, "OIDs must be unique");
        for o in &MIB_OBJECTS {
            assert_eq!(mib_object_by_name(o.name).unwrap().oid, o.oid);
            assert_eq!(mib_object_by_oid(o.oid).unwrap().name, o.name);
        }
        let scalars = scalar_objects();
        assert_eq!(scalars.len(), 7);
        for (name, oid) in snmp::STATUS_GROUP {
            assert_eq!(mib_object_by_name(name).unwrap().oid, oid);
        }
        assert_eq!(mib_object_by_name("liveEncoderName").unwrap().oid, snmp::LIVE_ENCODER_NAME);
        assert_eq!(mib_object_by_name("liveEncoderFailedState").unwrap().oid, snmp::LIVE_ENCODER_FAILED_STATE);
        assert_eq!(mib_object_by_name("liveDiskSpaceEv").unwrap().oid, snmp::NOTIF_DISK_SPACE);
        // every OID from the MIB constants is in the table
        assert!(mib_object_by_oid(LIVE_ST_CFG_MANUFACTURER).is_some());
        assert!(mib_object_by_oid(LIVE_ST_CFG_SERVER_NAME).is_some());
        assert!(mib_object_by_oid(LIVE_SOURCE_NAME).is_some());
        assert!(mib_object_by_oid(LIVE_LOSS_OF_SIGNAL_STATE).is_some());
        assert!(mib_object_by_oid(LIVE_ENCODER_NAME).is_some());
        assert!(mib_object_by_oid(LIVE_ENCODER_FAILED_STATE).is_some());
        assert!(mib_object_by_oid(LIVE_DISK_SPACE_STATE).is_some());
        assert!(mib_object_by_oid(snmp::NOTIF_LOSS_OF_SIGNAL).is_some());
        assert!(mib_object_by_oid(snmp::NOTIF_ENCODER_FAILED).is_some());
        assert!(mib_object_by_oid(snmp::NOTIF_DISK_SPACE).is_some());
    }

    #[test]
    fn ber_integer_length_and_oid_roundtrip() {
        for (v, expect) in [(0i64, vec![0x02u8, 0x01, 0x00]), (127, vec![0x02, 0x01, 0x7f]), (128, vec![0x02, 0x02, 0x00, 0x80]), (256, vec![0x02, 0x02, 0x01, 0x00]), (-1, vec![0x02, 0x01, 0xff])] {
            assert_eq!(encode_integer(v), expect);
            let (t, c, r) = parse_tlv(&expect).unwrap();
            assert_eq!(t, TAG_INTEGER);
            assert!(r.is_empty());
            assert_eq!(decode_integer(c).unwrap(), v);
        }
        // long-form length roundtrip
        let big = vec![0u8; 300];
        let tlv = encode_tlv(TAG_OCTET_STRING, &big);
        assert_eq!(&tlv[..4], &[TAG_OCTET_STRING, 0x82, 0x01, 0x2C]);
        let (t, c, r) = parse_tlv(&tlv).unwrap();
        assert_eq!(t, TAG_OCTET_STRING);
        assert_eq!(c.len(), 300);
        assert!(r.is_empty());
        // OIDs including long arcs
        for oid in [
            "1.3.6.1.4.1.47445",
            "1.3.6.1.4.1.47445.1.1.1.1.3.1.2",
            "1.3.6.1.2.1.1.3.0",
            "1.3.6.1.6.3.1.1.4.1.0",
            "1.3.6.1.4.1.47445.2.999.1000",
            "0.0",
            "2.100.3",
        ] {
            let enc = encode_oid(oid).unwrap();
            let (t, c, r) = parse_tlv(&enc).unwrap();
            assert_eq!(t, TAG_OID);
            assert!(r.is_empty());
            assert_eq!(decode_oid_bytes(c).unwrap(), oid);
        }
        for bad in ["", "1", "1.40", "3.1", "1.3.x", "1..3"] {
            assert!(parse_oid(bad).is_err(), "{bad:?} must be rejected");
        }
        assert_eq!(encode_unsigned(TAG_TIMETICKS, 1234), vec![TAG_TIMETICKS, 0x02, 0x04, 0xD2]);
        assert_eq!(encode_unsigned(TAG_TIMETICKS, 0x80), vec![TAG_TIMETICKS, 0x02, 0x00, 0x80]);
        let enc80 = encode_unsigned(TAG_TIMETICKS, 0x80);
        let (_, c, _) = parse_tlv(&enc80).unwrap();
        assert_eq!(decode_unsigned(c).unwrap(), 0x80);
    }

    #[test]
    fn get_request_response_contains_expected_varbinds() {
        let view = AgentView::from_engine(&CaptureEngine::new(), "cap-test");
        let req = build_get_request("public", 42, &[LIVE_ST_CFG_MANUFACTURER, LIVE_ST_CFG_SERVER_NAME]).unwrap();
        let parsed_req = parse_message(&req).unwrap();
        assert_eq!(parsed_req.pdu_tag, PDU_GET_REQUEST);
        assert_eq!(parsed_req.version, 1);
        assert_eq!(parsed_req.community, "public");
        assert_eq!(parsed_req.varbinds.len(), 2);
        assert_eq!(parsed_req.varbinds[0].value, VarBindValue::Null);

        let resp = handle_request(&req, "public", &view).expect("response");
        let msg = parse_message(&resp).unwrap();
        assert_eq!(msg.version, 1);
        assert_eq!(msg.community, "public");
        assert_eq!(msg.pdu_tag, PDU_RESPONSE);
        assert_eq!(msg.request_id, 42);
        assert_eq!(msg.error_status, 0);
        assert_eq!(msg.error_index, 0);
        assert_eq!(msg.varbinds.len(), 2);
        assert_eq!(msg.varbinds[0].oid, LIVE_ST_CFG_MANUFACTURER);
        assert_eq!(msg.varbinds[0].value, VarBindValue::OctetString(b"OpenCapture".to_vec()));
        assert_eq!(msg.varbinds[1].oid, LIVE_ST_CFG_SERVER_NAME);
        assert_eq!(msg.varbinds[1].value, VarBindValue::OctetString(b"cap-test".to_vec()));

        // .0 scalar instance suffix is accepted too
        let scalar0 = format!("{LIVE_ST_CFG_SERVER_NAME}.0");
        let req0 = build_get_request("public", 7, &[&scalar0]).unwrap();
        let msg0 = parse_message(&handle_request(&req0, "public", &view).unwrap()).unwrap();
        assert_eq!(msg0.varbinds[0].oid, scalar0);
        assert_eq!(msg0.varbinds[0].value.as_text().unwrap(), "cap-test");

        // unknown OID -> noSuchObject; known non-scalar MIB node -> noSuchInstance
        let req_bad = build_get_request("public", 8, &["1.3.6.1.4.1.47445.99.1", "1.3.6.1.4.1.47445.1.1.1.3.1"]).unwrap();
        let msg_bad = parse_message(&handle_request(&req_bad, "public", &view).unwrap()).unwrap();
        assert_eq!(msg_bad.varbinds[0].value, VarBindValue::NoSuchObject);
        assert_eq!(msg_bad.varbinds[1].value, VarBindValue::NoSuchInstance);

        // wrong community / non-request PDUs are ignored
        assert!(handle_request(&req, "private", &view).is_none());
        assert!(matches!(process_packet(&req, "private", &view), RequestOutcome::BadCommunity));
        assert!(matches!(process_packet(&resp, "public", &view), RequestOutcome::NotRequest));
        assert!(matches!(process_packet(&[0x30, 0x01], "public", &view), RequestOutcome::Malformed(_)));
    }

    #[test]
    fn getnext_walks_scalars_and_ends_with_end_of_mib_view() {
        let mut e = CaptureEngine::new();
        e.add_channel("SDI 1 - Capture", "SDI 1", crate::workflow::TriggerKind::Manual, 0).unwrap();
        let view = AgentView::from_engine(&e, "cap1");
        let mut oid = "1.3.6.1.4.1.47445".to_string();
        let mut seen: Vec<String> = Vec::new();
        for i in 0..10 {
            let req = build_get_next_request("public", 100 + i, &[&oid]).unwrap();
            let msg = parse_message(&handle_request(&req, "public", &view).unwrap()).unwrap();
            assert_eq!(msg.pdu_tag, PDU_RESPONSE);
            let vb = &msg.varbinds[0];
            if vb.value == VarBindValue::EndOfMibView {
                break;
            }
            assert_ne!(vb.oid, oid, "GETNEXT must advance");
            seen.push(vb.oid.clone());
            oid = vb.oid.clone();
        }
        let expected: Vec<String> = scalar_objects().iter().map(|o| o.oid.to_string()).collect();
        assert_eq!(seen, expected);
        assert_eq!(seen.len(), 7);
        // values mapped from engine/channel state
        let get = |oid: &str| {
            let req = build_get_request("public", 1, &[oid]).unwrap();
            parse_message(&handle_request(&req, "public", &view).unwrap()).unwrap().varbinds[0].value.as_text().unwrap()
        };
        assert_eq!(get(LIVE_ST_CFG_MANUFACTURER), "OpenCapture");
        assert_eq!(get(LIVE_SOURCE_NAME), "SDI 1");
        assert_eq!(get(LIVE_LOSS_OF_SIGNAL_STATE), "false");
        assert_eq!(get(LIVE_ENCODER_NAME), "SDI 1 - Capture");
        assert_eq!(get(LIVE_ENCODER_FAILED_STATE), "false");
        assert_eq!(get(LIVE_DISK_SPACE_STATE), "Low");
        // past the end -> endOfMibView
        let end = build_get_next_request("public", 9, &[seen.last().unwrap()]).unwrap();
        let msg = parse_message(&handle_request(&end, "public", &view).unwrap()).unwrap();
        assert_eq!(msg.varbinds[0].value, VarBindValue::EndOfMibView);
    }

    #[test]
    fn view_reflects_channel_and_store_state() {
        let mut e = CaptureEngine::new();
        let cid = e.add_channel("ch-fail", "SRT 1", crate::workflow::TriggerKind::Manual, 0).unwrap();
        e.channels[0].state = ChannelState::Failed;
        e.stores.push(crate::storage::LiveStore::new("Local", "D:\\media"));
        e.store_usage.insert("Local".into(), 95.0);
        let view = AgentView::from_engine(&e, "cap2");
        assert_eq!(view.value(LIVE_ENCODER_FAILED_STATE), Some("true"));
        assert_eq!(view.value(LIVE_DISK_SPACE_STATE), Some("Low"));
        e.store_usage.insert("Local".into(), 98.0);
        assert_eq!(AgentView::from_engine(&e, "cap2").value(LIVE_DISK_SPACE_STATE), Some("Critical"));
        e.store_usage.insert("Local".into(), 100.0);
        assert_eq!(AgentView::from_engine(&e, "cap2").value(LIVE_DISK_SPACE_STATE), Some("Exhausted"));
        let _ = cid;
        let _ = DiskSpaceState::Low;
    }

    #[test]
    fn send_trap_encodes_trap_oid_and_varbinds_udp_loopback() {
        let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
        receiver.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let addr = receiver.local_addr().unwrap();
        let ev = loss_of_signal_trap("cap1", "SDI 1", true, 1234);
        let (sent, used) = send_trap(&ev, &addr.to_string(), "public").unwrap();
        assert_eq!(used, addr);
        assert!(sent > 0);
        let mut buf = [0u8; 4096];
        let (n, _peer) = receiver.recv_from(&mut buf).unwrap();
        assert_eq!(n, sent);
        let msg = parse_message(&buf[..n]).unwrap();
        assert_eq!(msg.version, 1);
        assert_eq!(msg.community, "public");
        assert_eq!(msg.pdu_tag, PDU_TRAP_V2);
        assert_eq!(msg.error_status, 0);
        assert_eq!(msg.error_index, 0);
        // sysUpTime.0, snmpTrapOID.0, then the 4 MIB varbinds
        assert_eq!(msg.varbinds.len(), 6);
        assert_eq!(msg.varbinds[0].oid, SYS_UPTIME_OID);
        assert_eq!(msg.varbinds[0].value, VarBindValue::TimeTicks(1234));
        assert_eq!(msg.varbinds[1].oid, SNMP_TRAP_OID);
        assert_eq!(msg.varbinds[1].value, VarBindValue::Oid(snmp::NOTIF_LOSS_OF_SIGNAL.to_string()));
        let tail: Vec<(String, String)> = msg.varbinds[2..]
            .iter()
            .map(|vb| (vb.oid.clone(), vb.value.as_text().unwrap()))
            .collect();
        assert_eq!(tail, ev.varbinds());
        assert_eq!(
            tail.iter().map(|(o, _)| o.as_str()).collect::<Vec<_>>(),
            ev.kind.varbind_oids()
        );
        assert_eq!(tail[0].1, "OpenCapture");
        assert_eq!(tail[1].1, "cap1");
        assert_eq!(tail[2].1, "SDI 1");
        assert_eq!(tail[3].1, "true");
        // disk trap has 3 event varbinds
        let disk = snmp::disk_space_trap("cap1", DiskSpaceState::Critical, 9);
        let packet = encode_trap_event(&disk, "public", 5).unwrap();
        let dm = parse_message(&packet).unwrap();
        assert_eq!(dm.varbinds.len(), 5);
        assert_eq!(dm.varbinds[1].value, VarBindValue::Oid(snmp::NOTIF_DISK_SPACE.to_string()));
        assert_eq!(dm.varbinds[4].value.as_text().unwrap(), "Critical");
        assert!(resolve_target("").is_err());
        assert!(resolve_target("not-a-target").is_err());
    }

    #[test]
    fn udp_loopback_agent_responds_to_get_and_getnext() {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = socket.local_addr().unwrap();
        let view = Arc::new(Mutex::new(AgentView::from_engine(&CaptureEngine::new(), "loop-agent")));
        let stats = Arc::new(Mutex::new(AgentStats::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let handle = spawn_agent(socket, "public".into(), view.clone(), stats.clone(), stop.clone());

        let client = UdpSocket::bind("127.0.0.1:0").unwrap();
        client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let req = build_get_request("public", 77, &[LIVE_ST_CFG_SERVER_NAME]).unwrap();
        client.send_to(&req, addr).unwrap();
        let mut buf = [0u8; 4096];
        let (n, _) = client.recv_from(&mut buf).unwrap();
        let msg = parse_message(&buf[..n]).unwrap();
        assert_eq!(msg.pdu_tag, PDU_RESPONSE);
        assert_eq!(msg.request_id, 77);
        assert_eq!(msg.varbinds[0].value.as_text().unwrap(), "loop-agent");

        // GETNEXT then a bad-community packet (ignored, counter incremented)
        let next = build_get_next_request("public", 78, &[LIVE_ST_CFG_SERVER_NAME]).unwrap();
        client.send_to(&next, addr).unwrap();
        let (n, _) = client.recv_from(&mut buf).unwrap();
        let msg = parse_message(&buf[..n]).unwrap();
        assert_eq!(msg.varbinds[0].oid, LIVE_SOURCE_NAME);
        let bad = build_get_request("wrong", 79, &[LIVE_ST_CFG_SERVER_NAME]).unwrap();
        client.send_to(&bad, addr).unwrap();
        let ok = build_get_request("public", 80, &[LIVE_ST_CFG_MANUFACTURER]).unwrap();
        client.send_to(&ok, addr).unwrap();
        let (n, _) = client.recv_from(&mut buf).unwrap();
        let msg = parse_message(&buf[..n]).unwrap();
        assert_eq!(msg.request_id, 80);
        assert_eq!(msg.varbinds[0].value.as_text().unwrap(), "OpenCapture");

        stop.store(true, Ordering::SeqCst);
        handle.join().unwrap();
        let st = stats.lock().unwrap().clone();
        assert_eq!(st.received, 4);
        assert_eq!(st.requests, 3);
        assert_eq!(st.get_requests, 2);
        assert_eq!(st.getnext_requests, 1);
        assert_eq!(st.responses, 3);
        assert_eq!(st.bad_community, 1);
        assert_eq!(st.dropped, 1);
    }

    #[test]
    fn inform_request_roundtrip_is_acknowledged_with_response() {
        let ev = snmp::disk_space_trap("cap1", DiskSpaceState::Critical, 77);
        let varbinds = ev.varbinds();
        let packet = build_inform_request("public", 900, 77, ev.oid(), &varbinds).unwrap();
        let req = parse_message(&packet).unwrap();
        assert_eq!(req.pdu_tag, PDU_INFORM_REQUEST);
        assert_eq!(req.request_id, 900);
        assert_eq!(req.varbinds.len(), 5);
        assert_eq!(req.varbinds[0].value, VarBindValue::TimeTicks(77));
        assert_eq!(req.varbinds[1].value, VarBindValue::Oid(snmp::NOTIF_DISK_SPACE.to_string()));

        let view = AgentView::default();
        let outcome = process_packet(&packet, "public", &view);
        let bytes = match outcome {
            RequestOutcome::Inform(b) => b,
            other => panic!("expected Inform outcome, got {other:?}"),
        };
        let resp = parse_message(&bytes).unwrap();
        assert_eq!(resp.pdu_tag, PDU_RESPONSE);
        assert_eq!(resp.request_id, 900);
        assert_eq!(resp.error_status, 0);
        assert_eq!(resp.varbinds.len(), 5);
        assert_eq!(resp.varbinds[1].value, VarBindValue::Oid(snmp::NOTIF_DISK_SPACE.to_string()));
        assert_eq!(resp.varbinds[4].value.as_text().unwrap(), "Critical");
        // wrong community ignores the inform
        assert!(matches!(process_packet(&packet, "nope", &view), RequestOutcome::BadCommunity));
    }
}
