//! Persisted OpenCapture console settings (engine state; `GET/POST /api/settings`).
//!
//! `live_stream_url` points at the managed OpenCapture Stream web app (documented
//! default port 8089, cleanroom-spec/30 §4); the disk thresholds reuse the
//! documented Live Store values (warn 90%, critical 98%, job expiry 24 h).
//!
//! Also holds operator preferences (confirmation prompts and the immediate ganged
//! start/stop gates), Notification Settings resource thresholds (disk/CPU/GPU/GPU
//! memory/memory/NIC) with host metric evaluation, and typed network settings.
use serde_json::{json, Map, Value};

use crate::storage;

/// Default streaming service web-app URL (documented port 8089).
pub const DEFAULT_LIVE_STREAM_URL: &str = "http://localhost:8089/";
/// Typed network defaults: RTMP listener port, preview port range.
pub const DEFAULT_RTMP_PORT: u16 = 1935;
pub const DEFAULT_PREVIEW_PORT_MIN: u16 = 1024;
pub const DEFAULT_PREVIEW_PORT_MAX: u16 = 65534;
/// CPU thresholds accept up to 112% (documented maximum); other resources use 100%.
pub const CPU_THRESHOLD_MAX: f64 = 112.0;
pub const RESOURCE_THRESHOLD_MAX: f64 = 100.0;
/// Operator-reported resource metrics stay valid for this many seconds.
pub const REPORT_MAX_AGE_SECS: f64 = 300.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub live_stream_url: String,
    pub warn_pct: u8,
    pub critical_pct: u8,
    pub job_expiry_hours: u32,
    pub preferences: Preferences,
    pub notifications: NotificationSettings,
    pub network: NetworkSettings,
}

/// Operator notification/confirmation preferences (Preferences panel).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub confirm_before_start: bool,
    pub confirm_before_stop: bool,
    pub immediate_ganged_start: bool,
    pub immediate_ganged_stop: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            confirm_before_start: false,
            confirm_before_stop: false,
            immediate_ganged_start: true,
            immediate_ganged_stop: true,
        }
    }
}

impl Preferences {
    pub fn to_json(&self) -> Value {
        json!({
            "confirm_before_start": self.confirm_before_start,
            "confirm_before_stop": self.confirm_before_stop,
            "immediate_ganged_start": self.immediate_ganged_start,
            "immediate_ganged_stop": self.immediate_ganged_stop,
        })
    }

    pub fn apply_patch(&mut self, v: &Value) -> Result<(), String> {
        let o = v.as_object().ok_or_else(|| "preferences must be a JSON object".to_string())?;
        let mut next = self.clone();
        for (key, value) in o {
            let slot = match key.as_str() {
                "confirm_before_start" => &mut next.confirm_before_start,
                "confirm_before_stop" => &mut next.confirm_before_stop,
                "immediate_ganged_start" => &mut next.immediate_ganged_start,
                "immediate_ganged_stop" => &mut next.immediate_ganged_stop,
                other => return Err(format!("unknown preference '{other}'")),
            };
            *slot = value.as_bool().ok_or_else(|| format!("preferences.{key} must be a boolean"))?;
        }
        *self = next;
        Ok(())
    }
}

/// Typed network settings (System Settings > Network).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkSettings {
    pub rtmp_port: u16,
    pub preview_port_min: u16,
    pub preview_port_max: u16,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        Self {
            rtmp_port: DEFAULT_RTMP_PORT,
            preview_port_min: DEFAULT_PREVIEW_PORT_MIN,
            preview_port_max: DEFAULT_PREVIEW_PORT_MAX,
        }
    }
}

impl NetworkSettings {
    pub fn to_json(&self) -> Value {
        json!({
            "rtmp_port": self.rtmp_port,
            "preview_port_min": self.preview_port_min,
            "preview_port_max": self.preview_port_max,
        })
    }

    pub fn apply_patch(&mut self, v: &Value) -> Result<(), String> {
        let o = v.as_object().ok_or_else(|| "network must be a JSON object".to_string())?;
        let mut next = self.clone();
        for (key, value) in o {
            let raw = value.as_u64().ok_or_else(|| format!("network.{key} must be an integer 1..=65535"))?;
            let port = u16::try_from(raw).ok().filter(|p| *p >= 1).ok_or_else(|| format!("network.{key} must be 1..=65535"))?;
            match key.as_str() {
                "rtmp_port" => next.rtmp_port = port,
                "preview_port_min" => next.preview_port_min = port,
                "preview_port_max" => next.preview_port_max = port,
                other => return Err(format!("unknown network setting '{other}'")),
            }
        }
        if next.preview_port_min > next.preview_port_max {
            return Err("preview_port_min must not exceed preview_port_max".into());
        }
        *self = next;
        Ok(())
    }
}

/// High/critical threshold pair (percent).
#[derive(Clone, Debug, PartialEq)]
pub struct ThresholdPair {
    pub high: f64,
    pub critical: f64,
}

impl ThresholdPair {
    pub fn new(high: f64, critical: f64) -> Self {
        Self { high, critical }
    }

    pub fn to_json(&self) -> Value {
        json!({ "high": num_json(self.high), "critical": num_json(self.critical) })
    }

    fn validate(&self, label: &str, max: f64) -> Result<(), String> {
        for (name, value) in [("high", self.high), ("critical", self.critical)] {
            if !value.is_finite() || value <= 0.0 || value > max {
                return Err(format!("{label} {name} threshold must be greater than 0 and at most {max}"));
            }
        }
        if self.high >= self.critical {
            return Err(format!("{label} high threshold must be lower than the critical threshold"));
        }
        Ok(())
    }

    fn apply_patch(&mut self, v: &Value, label: &str, max: f64) -> Result<(), String> {
        let o = v.as_object().ok_or_else(|| format!("{label} thresholds must be a JSON object"))?;
        let mut next = self.clone();
        for (key, value) in o {
            let n = value.as_f64().ok_or_else(|| format!("{label} {key} must be a number"))?;
            match key.as_str() {
                "high" => next.high = n,
                "critical" => next.critical = n,
                other => return Err(format!("unknown {label} threshold '{other}'")),
            }
        }
        next.validate(label, max)?;
        *self = next;
        Ok(())
    }
}

fn num_json(n: f64) -> Value {
    if n.fract() == 0.0 && n >= 0.0 && n <= u64::MAX as f64 {
        json!(n as u64)
    } else {
        json!(n)
    }
}

fn fmt_num(n: f64) -> String {
    if n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        format!("{n:.1}")
    }
}

/// Notification Settings (More > Notification Settings): defaults from the evidence
/// 90/98 disk, 80/90 CPU, 90/100 GPU utilization, 90/95 GPU memory, 90/95 memory, 90/95 NIC.
#[derive(Clone, Debug, PartialEq)]
pub struct NotificationSettings {
    pub enabled: bool,
    pub file_drive: String,
    pub disk: ThresholdPair,
    pub cpu: ThresholdPair,
    pub gpu_util: ThresholdPair,
    pub gpu_memory: ThresholdPair,
    pub memory: ThresholdPair,
    pub nic: ThresholdPair,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            file_drive: storage::DEFAULT_LIVE_STORE_DRIVE.to_string(),
            disk: ThresholdPair::new(90.0, 98.0),
            cpu: ThresholdPair::new(80.0, 90.0),
            gpu_util: ThresholdPair::new(90.0, 100.0),
            gpu_memory: ThresholdPair::new(90.0, 95.0),
            memory: ThresholdPair::new(90.0, 95.0),
            nic: ThresholdPair::new(90.0, 95.0),
        }
    }
}

impl NotificationSettings {
    pub fn to_json(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "file_drive": self.file_drive,
            "disk": self.disk.to_json(),
            "cpu": self.cpu.to_json(),
            "gpu_util": self.gpu_util.to_json(),
            "gpu_memory": self.gpu_memory.to_json(),
            "memory": self.memory.to_json(),
            "nic": self.nic.to_json(),
        })
    }

    pub fn apply_patch(&mut self, v: &Value) -> Result<(), String> {
        let o = v.as_object().ok_or_else(|| "notifications must be a JSON object".to_string())?;
        let mut next = self.clone();
        for (key, value) in o {
            match key.as_str() {
                "enabled" => {
                    next.enabled = value.as_bool().ok_or_else(|| "notifications.enabled must be a boolean".to_string())?;
                }
                "file_drive" => {
                    let raw = value.as_str().ok_or_else(|| "notifications.file_drive must be a string".to_string())?;
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        return Err("notifications.file_drive is required".into());
                    }
                    if trimmed.chars().count() > 260 || trimmed.chars().any(|c| c.is_control()) {
                        return Err("notifications.file_drive must be at most 260 characters without control characters".into());
                    }
                    next.file_drive = trimmed.to_string();
                }
                "disk" => next.disk.apply_patch(value, "disk", RESOURCE_THRESHOLD_MAX)?,
                "cpu" => next.cpu.apply_patch(value, "cpu", CPU_THRESHOLD_MAX)?,
                "gpu_util" => next.gpu_util.apply_patch(value, "gpu_util", RESOURCE_THRESHOLD_MAX)?,
                "gpu_memory" => next.gpu_memory.apply_patch(value, "gpu_memory", RESOURCE_THRESHOLD_MAX)?,
                "memory" => next.memory.apply_patch(value, "memory", RESOURCE_THRESHOLD_MAX)?,
                "nic" => next.nic.apply_patch(value, "nic", RESOURCE_THRESHOLD_MAX)?,
                other => return Err(format!("unknown notification setting '{other}'")),
            }
        }
        *self = next;
        Ok(())
    }
}

/// Resource readings in percent. `None` = not available on this host / not reported.
#[derive(Clone, Debug, PartialEq)]
pub struct ResourceMetrics {
    pub disk_pct: Option<f64>,
    pub cpu_pct: Option<f64>,
    pub gpu_util_pct: Option<f64>,
    pub gpu_mem_pct: Option<f64>,
    pub memory_pct: Option<f64>,
    pub nic_pct: Option<f64>,
}

impl Default for ResourceMetrics {
    fn default() -> Self {
        Self {
            disk_pct: None,
            cpu_pct: None,
            gpu_util_pct: None,
            gpu_mem_pct: None,
            memory_pct: None,
            nic_pct: None,
        }
    }
}

impl ResourceMetrics {
    pub fn to_json(&self) -> Value {
        json!({
            "disk_pct": self.disk_pct,
            "cpu_pct": self.cpu_pct,
            "gpu_util_pct": self.gpu_util_pct,
            "gpu_mem_pct": self.gpu_mem_pct,
            "memory_pct": self.memory_pct,
            "nic_pct": self.nic_pct,
        })
    }

    /// Apply an operator/host-agent report (`POST /api/resources/report`): each known key is
    /// an optional percentage 0..=100 (`null` clears the reported reading).
    pub fn apply_report(&mut self, v: &Value) -> Result<(), String> {
        let o = v.as_object().ok_or_else(|| "resource report must be a JSON object".to_string())?;
        let mut next = self.clone();
        let mut any = false;
        for key in ["disk_pct", "cpu_pct", "gpu_util_pct", "gpu_mem_pct", "memory_pct", "nic_pct"] {
            let Some(value) = o.get(key) else { continue };
            any = true;
            let slot = match key {
                "disk_pct" => &mut next.disk_pct,
                "cpu_pct" => &mut next.cpu_pct,
                "gpu_util_pct" => &mut next.gpu_util_pct,
                "gpu_mem_pct" => &mut next.gpu_mem_pct,
                "memory_pct" => &mut next.memory_pct,
                _ => &mut next.nic_pct,
            };
            if value.is_null() {
                *slot = None;
                continue;
            }
            let n = value.as_f64().ok_or_else(|| format!("{key} must be a number 0..=100"))?;
            if !n.is_finite() || !(0.0..=100.0).contains(&n) {
                return Err(format!("{key} must be a number 0..=100"));
            }
            *slot = Some(n);
        }
        if !any {
            return Err("resource report must contain at least one of disk_pct, cpu_pct, gpu_util_pct, gpu_mem_pct, memory_pct, nic_pct".into());
        }
        *self = next;
        Ok(())
    }
}

/// Last operator/host-agent resource report kept in engine state.
#[derive(Clone, Debug, PartialEq)]
pub struct ResourceReport {
    pub metrics: ResourceMetrics,
    pub at_epoch: f64,
}

/// One non-blocking resource warning produced by comparing readings to Notification Settings.
#[derive(Clone, Debug, PartialEq)]
pub struct ResourceWarning {
    pub resource: &'static str,
    pub label: &'static str,
    pub level: &'static str,
    pub value: f64,
    pub threshold: f64,
    pub message: String,
}

impl ResourceWarning {
    pub fn to_json(&self) -> Value {
        json!({
            "resource": self.resource,
            "label": self.label,
            "level": self.level,
            "value": num_json(self.value),
            "threshold": num_json(self.threshold),
            "message": self.message,
        })
    }
}

fn eval_one(out: &mut Vec<ResourceWarning>, resource: &'static str, label: &'static str, value: Option<f64>, pair: &ThresholdPair) {
    let Some(v) = value else { return };
    if v >= pair.critical {
        out.push(ResourceWarning {
            resource, label, level: "Critical", value: v, threshold: pair.critical,
            message: format!("{label} usage {}% reached the critical threshold ({}%).", fmt_num(v), fmt_num(pair.critical)),
        });
    } else if v >= pair.high {
        out.push(ResourceWarning {
            resource, label, level: "High", value: v, threshold: pair.high,
            message: format!("{label} usage {}% reached the high threshold ({}%).", fmt_num(v), fmt_num(pair.high)),
        });
    }
}

/// Evaluate resource warnings against Notification Settings. Non-blocking: returns a list.
pub fn evaluate_resources(n: &NotificationSettings, m: &ResourceMetrics) -> Vec<ResourceWarning> {
    if !n.enabled {
        return Vec::new();
    }
    let mut out = Vec::new();
    eval_one(&mut out, "disk", "Disk", m.disk_pct, &n.disk);
    eval_one(&mut out, "cpu", "CPU", m.cpu_pct, &n.cpu);
    eval_one(&mut out, "gpu_util", "GPU utilization", m.gpu_util_pct, &n.gpu_util);
    eval_one(&mut out, "gpu_memory", "GPU memory", m.gpu_mem_pct, &n.gpu_memory);
    eval_one(&mut out, "memory", "Memory", m.memory_pct, &n.memory);
    eval_one(&mut out, "nic", "NIC", m.nic_pct, &n.nic);
    out
}

/// Read real host metrics with std / OS APIs: disk usage of the configured drive, CPU load,
/// memory load, and (where OS counters exist) GPU utilization, GPU memory and NIC load.
/// Missing counters stay `None` and can be supplied by `POST /api/resources/report`.
pub fn host_metrics(file_drive: &str) -> ResourceMetrics {
    host::metrics(file_drive)
}

/// GPU memory percentage from used bytes over a memory pool's capacity (0..=100).
pub fn gpu_memory_percent(used_bytes: f64, capacity_bytes: u64) -> Option<f64> {
    if !used_bytes.is_finite() || used_bytes < 0.0 || capacity_bytes == 0 {
        return None;
    }
    Some(((used_bytes / capacity_bytes as f64) * 100.0).clamp(0.0, 100.0))
}

/// Combine dedicated VRAM and shared GPU memory readings into one GPU memory pressure
/// percentage for threshold evaluation. The busier pool wins, so shared-memory spillover on
/// a discrete adapter raises usage without diluting a nearly full dedicated pool, and
/// adapters that expose shared memory only (no dedicated capacity) still report a value.
pub fn combine_gpu_memory_percent(
    dedicated_used_bytes: f64,
    dedicated_capacity_bytes: u64,
    shared_used_bytes: f64,
    shared_capacity_bytes: u64,
) -> Option<f64> {
    let dedicated = gpu_memory_percent(dedicated_used_bytes, dedicated_capacity_bytes);
    let shared = gpu_memory_percent(shared_used_bytes, shared_capacity_bytes);
    match (dedicated, shared) {
        (Some(d), Some(s)) => Some(d.max(s)),
        (Some(d), None) => Some(d),
        (None, Some(s)) => Some(s),
        (None, None) => None,
    }
}

/// NIC utilization percentage from `(bytes_per_sec, bandwidth_bps)` interface readings. Returns
/// the busiest interface, or `None` when no interface has a positive bandwidth.
pub fn nic_utilization_percent(interfaces: &[(f64, f64)]) -> Option<f64> {
    let mut best: Option<f64> = None;
    for (rate, bandwidth) in interfaces {
        if !rate.is_finite() || !bandwidth.is_finite() || *rate <= 0.0 || *bandwidth <= 0.0 {
            continue;
        }
        let pct = (rate * 8.0 / bandwidth * 100.0).clamp(0.0, 100.0);
        best = Some(best.map_or(pct, |b: f64| b.max(pct)));
    }
    best
}

#[cfg(windows)]
mod host {
    use super::{combine_gpu_memory_percent, nic_utilization_percent, ResourceMetrics};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    #[repr(C)]
    struct FileTime { low: u32, high: u32 }
    impl FileTime {
        fn value(&self) -> u64 { ((self.high as u64) << 32) | self.low as u64 }
    }
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }
    #[repr(C)]
    struct PdhFmtCounterValue { status: u32, _pad: u32, double_value: f64 }
    #[repr(C)]
    struct PdhItem { name: *const u16, value: PdhFmtCounterValue }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            lp_directory_name: *const u16,
            lp_free_bytes_available_to_caller: *mut u64,
            lp_total_number_of_bytes: *mut u64,
            lp_total_number_of_free_bytes: *mut u64,
        ) -> i32;
        fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
        fn GetSystemTimes(lp_idle_time: *mut FileTime, lp_kernel_time: *mut FileTime, lp_user_time: *mut FileTime) -> i32;
    }
    #[link(name = "pdh")]
    extern "system" {
        fn PdhOpenQueryW(sz_data_source: *const u16, dw_user_data: usize, ph_query: *mut isize) -> u32;
        fn PdhAddEnglishCounterW(h_query: isize, sz_full_counter_path: *const u16, dw_user_data: usize, ph_counter: *mut isize) -> u32;
        fn PdhCollectQueryData(h_query: isize) -> u32;
        fn PdhGetFormattedCounterArrayW(
            h_counter: isize,
            dw_format: u32,
            lpdw_buffer_size: *mut u32,
            lpdw_item_count: *mut u32,
            item_buffer: *mut u8,
        ) -> u32;
        fn PdhRemoveCounter(h_counter: isize) -> u32;
        fn PdhCloseQuery(h_query: isize) -> u32;
    }
    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(hkey: isize, lpsubkey: *const u16, uloptions: u32, samdesired: u32, phkresult: *mut isize) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
        fn RegEnumKeyExW(
            hkey: isize,
            dwindex: u32,
            lpname: *mut u16,
            lpcchname: *mut u32,
            lpreserved: *mut u32,
            lpclass: *mut u16,
            lpcchclass: *mut u32,
            lpftlastwritetime: *mut u8,
        ) -> i32;
        fn RegQueryValueExW(
            hkey: isize,
            lpvaluename: *const u16,
            lpreserved: *mut u32,
            lptype: *mut u32,
            lpdata: *mut u8,
            lpcbdata: *mut u32,
        ) -> i32;
    }

    static LAST_CPU: Mutex<Option<(u64, u64)>> = Mutex::new(None);
    static GPU_CACHE: Mutex<Option<(Instant, Option<f64>)>> = Mutex::new(None);
    static GPU_MEM_CACHE: Mutex<Option<(Instant, Option<f64>)>> = Mutex::new(None);
    static NIC_CACHE: Mutex<Option<(Instant, Option<f64>)>> = Mutex::new(None);
    const PDH_MORE_DATA: u32 = 0x8000_07D2;
    const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
    const HKEY_LOCAL_MACHINE: isize = 0x8000_0002usize as isize;
    const KEY_READ: u32 = 0x0002_0019;
    const REG_QWORD: u32 = 11;
    const REG_DWORD: u32 = 4;
    const REG_BINARY: u32 = 3;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn disk_pct(path: &str) -> Option<f64> {
        let w = wide(path);
        let mut free = 0u64;
        let mut total = 0u64;
        let mut total_free = 0u64;
        let ok = unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, &mut total, &mut total_free) };
        if ok == 0 || total == 0 {
            return None;
        }
        let used = total.saturating_sub(total_free) as f64;
        Some((used / total as f64) * 100.0)
    }

    fn memory_pct() -> Option<f64> {
        let mut status = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
        if ok == 0 { None } else { Some(f64::from(status.dw_memory_load)) }
    }

    fn cpu_pct() -> Option<f64> {
        let (mut idle, mut kernel, mut user) = (FileTime { low: 0, high: 0 }, FileTime { low: 0, high: 0 }, FileTime { low: 0, high: 0 });
        let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        if ok == 0 {
            return None;
        }
        let idle = idle.value();
        let total = kernel.value().saturating_add(user.value());
        let mut guard = LAST_CPU.lock().unwrap_or_else(|e| e.into_inner());
        let (d_idle, d_total) = match *guard {
            Some((prev_idle, prev_total)) if total >= prev_total && idle >= prev_idle => (idle - prev_idle, total - prev_total),
            _ => (idle, total),
        };
        *guard = Some((idle, total));
        if d_total == 0 {
            return None;
        }
        Some((1.0 - d_idle as f64 / d_total as f64) * 100.0)
    }

    fn utf16_to_string(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut units = Vec::new();
        for i in 0..512 {
            let unit = unsafe { *ptr.add(i) };
            if unit == 0 {
                break;
            }
            units.push(unit);
        }
        String::from_utf16_lossy(&units)
    }

    fn query_counter_array(counter: isize) -> Option<Vec<(String, f64)>> {
        let mut size = 0u32;
        let mut count = 0u32;
        let first = unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, std::ptr::null_mut()) };
        if first == 0 && count == 0 {
            return Some(Vec::new());
        }
        if first != PDH_MORE_DATA || size == 0 || count == 0 {
            return None;
        }
        let words = (size as usize + 7) / 8 + 1;
        let mut buf: Vec<u64> = vec![0; words];
        let mut size2 = size;
        let mut count2 = count;
        let rc = unsafe {
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size2, &mut count2, buf.as_mut_ptr() as *mut u8)
        };
        if rc != 0 || count2 == 0 {
            return None;
        }
        let mut out = Vec::with_capacity(count2 as usize);
        let base = buf.as_ptr() as *const PdhItem;
        for i in 0..count2 as usize {
            let item = unsafe { std::ptr::read_unaligned(base.add(i)) };
            let status = item.value.status;
            // PDH_CSTATUS_VALID_DATA = 0, PDH_CSTATUS_NEW_DATA = 1.
            if status > 1 || !item.value.double_value.is_finite() {
                continue;
            }
            out.push((utf16_to_string(item.name), item.value.double_value));
        }
        Some(out)
    }

    /// Collect one or more wildcard PDH counters (two samples, ~120 ms apart).
    fn sample_pdh(paths: &[&str]) -> Option<Vec<Vec<(String, f64)>>> {
        let mut query: isize = 0;
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut handles: Vec<isize> = Vec::new();
        for path in paths {
            let w = wide(path);
            let mut h: isize = 0;
            if unsafe { PdhAddEnglishCounterW(query, w.as_ptr(), 0, &mut h) } != 0 {
                for old in handles {
                    unsafe { let _ = PdhRemoveCounter(old); }
                }
                unsafe { let _ = PdhCloseQuery(query); }
                return None;
            }
            handles.push(h);
        }
        let mut ok = unsafe { PdhCollectQueryData(query) } == 0;
        if ok {
            std::thread::sleep(Duration::from_millis(120));
            ok = unsafe { PdhCollectQueryData(query) } == 0;
        }
        let mut arrays = Vec::new();
        if ok {
            for h in &handles {
                match query_counter_array(*h) {
                    Some(items) => arrays.push(items),
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
        }
        for h in handles {
            unsafe { let _ = PdhRemoveCounter(h); }
        }
        unsafe { let _ = PdhCloseQuery(query); }
        if ok { Some(arrays) } else { None }
    }

    /// GPU utilization from the Windows PDH `GPU Engine(*)\Utilization Percentage` counter
    /// (max across engine instances). Cached briefly; `None` when no GPU counters exist.
    fn gpu_util_pct() -> Option<f64> {
        let mut guard = GPU_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, value)) = *guard {
            if at.elapsed() < Duration::from_millis(1_500) {
                return value;
            }
        }
        let value = (|| -> Option<f64> {
            let arrays = sample_pdh(&[r"\GPU Engine(*)\Utilization Percentage"])?;
            let items = arrays.into_iter().next()?;
            if items.is_empty() {
                return None;
            }
            let mut best: f64 = 0.0;
            for (_name, val) in items {
                if val.is_finite() {
                    best = best.max(val);
                }
            }
            Some(best.clamp(0.0, 100.0))
        })();
        *guard = Some((Instant::now(), value));
        value
    }

    fn reg_query_u64(hkey: isize, value_name: &str) -> Option<u64> {
        let w = wide(value_name);
        let mut typ = 0u32;
        let mut data = [0u8; 16];
        let mut cb = data.len() as u32;
        let rc = unsafe {
            RegQueryValueExW(hkey, w.as_ptr(), std::ptr::null_mut(), &mut typ, data.as_mut_ptr(), &mut cb)
        };
        if rc != 0 {
            return None;
        }
        let n = cb as usize;
        let le_u64 = || -> Option<u64> { data.get(0..8).and_then(|s| <[u8; 8]>::try_from(s).ok()).map(u64::from_le_bytes) };
        let le_u32 = || -> Option<u64> { data.get(0..4).and_then(|s| <[u8; 4]>::try_from(s).ok()).map(|b| u32::from_le_bytes(b) as u64) };
        match typ {
            REG_QWORD if n >= 8 => le_u64(),
            REG_DWORD if n >= 4 => le_u32(),
            REG_BINARY if n >= 8 => le_u64(),
            REG_BINARY if n >= 4 => le_u32(),
            _ => None,
        }
    }

    /// Sum the dedicated GPU memory capacity advertised by Windows display-class adapters.
    fn gpu_capacity_bytes() -> u64 {
        static CAP: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        *CAP.get_or_init(|| unsafe {
            let sub = wide(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}");
            let mut root: isize = 0;
            if RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub.as_ptr(), 0, KEY_READ, &mut root) != 0 {
                return 0;
            }
            let mut total = 0u64;
            let mut idx = 0u32;
            loop {
                let mut name = [0u16; 256];
                let mut len = name.len() as u32;
                let rc = RegEnumKeyExW(
                    root, idx, name.as_mut_ptr(), &mut len, std::ptr::null_mut(),
                    std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(),
                );
                if rc != 0 {
                    break;
                }
                idx += 1;
                let key = String::from_utf16_lossy(&name[..len as usize]);
                if key.len() == 4 && key.chars().all(|c| c.is_ascii_digit()) {
                    let subkey = wide(&key);
                    let mut hk: isize = 0;
                    if RegOpenKeyExW(root, subkey.as_ptr(), 0, KEY_READ, &mut hk) == 0 {
                        let mem = reg_query_u64(hk, "HardwareInformation.qwMemorySize")
                            .filter(|v| *v > 0)
                            .or_else(|| reg_query_u64(hk, "HardwareInformation.MemorySize").filter(|v| *v > 0))
                            .unwrap_or(0);
                        if mem > 0 && mem <= (1u64 << 50) {
                            total = total.saturating_add(mem);
                        }
                        let _ = RegCloseKey(hk);
                    }
                }
            }
            let _ = RegCloseKey(root);
            total
        })
    }

    fn total_phys_bytes() -> u64 {
        let mut status = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
        if ok == 0 { 0 } else { status.ull_total_phys }
    }

    /// GPU memory usage from PDH `GPU Adapter Memory(*)\Dedicated Usage` and
    /// `Shared Usage` (falling back to `GPU Process Memory(*)\Dedicated Usage`/`Shared Usage`),
    /// combining dedicated VRAM against the display-class registry capacity with shared GPU
    /// memory against the Windows shared GPU budget (half of physical RAM). Cached briefly;
    /// `None` when counters/capacity are unavailable.
    fn gpu_mem_pct() -> Option<f64> {
        let mut guard = GPU_MEM_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, value)) = *guard {
            if at.elapsed() < Duration::from_millis(1_500) {
                return value;
            }
        }
        let value = (|| -> Option<f64> {
            let dedicated_capacity = gpu_capacity_bytes();
            let shared_capacity = total_phys_bytes() / 2;
            if dedicated_capacity == 0 && shared_capacity == 0 {
                return None;
            }
            let sum_items = |items: Vec<(String, f64)>| -> f64 {
                items.into_iter()
                    .filter(|(_, v)| v.is_finite() && *v > 0.0)
                    .map(|(_, v)| v)
                    .sum::<f64>()
            };
            let sample_pair = |dedicated_path: &str, shared_path: &str| -> Option<(f64, f64)> {
                let arrays = sample_pdh(&[dedicated_path, shared_path])?;
                let mut arrays = arrays.into_iter();
                let dedicated = sum_items(arrays.next()?);
                let shared = sum_items(arrays.next()?);
                Some((dedicated, shared))
            };
            let (dedicated_used, shared_used) = match sample_pair(
                r"\GPU Adapter Memory(*)\Dedicated Usage",
                r"\GPU Adapter Memory(*)\Shared Usage",
            )
            .or_else(|| sample_pair(
                r"\GPU Process Memory(*)\Dedicated Usage",
                r"\GPU Process Memory(*)\Shared Usage",
            )) {
                Some(pair) => pair,
                None => {
                    // Older counter sets may expose only dedicated usage; still use it.
                    let dedicated = sample_pdh(&[r"\GPU Adapter Memory(*)\Dedicated Usage"])
                        .or_else(|| sample_pdh(&[r"\GPU Process Memory(*)\Dedicated Usage"]))
                        .and_then(|mut arrays| arrays.pop())
                        .map(sum_items)?;
                    (dedicated, 0.0)
                }
            };
            combine_gpu_memory_percent(dedicated_used, dedicated_capacity, shared_used, shared_capacity)
        })();
        *guard = Some((Instant::now(), value));
        value
    }

    /// NIC utilization from PDH `Network Interface(*)\Bytes Total/sec` against
    /// `Network Interface(*)\Current Bandwidth` (max interface percentage). Interface names
    /// are matched case-insensitively/trimmed, with positional fallback when arrays align.
    fn nic_pct() -> Option<f64> {
        let mut guard = NIC_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, value)) = *guard {
            if at.elapsed() < Duration::from_millis(1_500) {
                return value;
            }
        }
        let value = (|| -> Option<f64> {
            let arrays = sample_pdh(&[
                r"\Network Interface(*)\Bytes Total/sec",
                r"\Network Interface(*)\Current Bandwidth",
            ])?;
            let bytes = arrays.first()?;
            let bandwidth = arrays.get(1)?;
            let mut pairs: Vec<(f64, f64)> = Vec::new();
            for (name, rate) in bytes {
                if let Some((_, speed)) = bandwidth
                    .iter()
                    .find(|(n, _)| n.trim().eq_ignore_ascii_case(name.trim()))
                {
                    pairs.push((*rate, *speed));
                }
            }
            if pairs.is_empty() && bytes.len() == bandwidth.len() && !bytes.is_empty() {
                for (i, (_, rate)) in bytes.iter().enumerate() {
                    pairs.push((*rate, bandwidth[i].1));
                }
            }
            nic_utilization_percent(&pairs)
        })();
        *guard = Some((Instant::now(), value));
        value
    }

    pub fn metrics(file_drive: &str) -> ResourceMetrics {
        ResourceMetrics {
            disk_pct: disk_pct(file_drive),
            cpu_pct: cpu_pct(),
            gpu_util_pct: gpu_util_pct(),
            gpu_mem_pct: gpu_mem_pct(),
            memory_pct: memory_pct(),
            nic_pct: nic_pct(),
        }
    }
}

#[cfg(all(unix, not(windows)))]
mod host {
    use super::{gpu_memory_percent, ResourceMetrics};
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    static LAST_CPU: Mutex<Option<(u64, u64)>> = Mutex::new(None);
    static LAST_NIC: Mutex<Option<(Instant, BTreeMap<String, u64>, u64)>> = Mutex::new(None);

    fn memory_pct() -> Option<f64> {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let read = |key: &str| -> Option<f64> {
            text.lines().find(|l| l.starts_with(key)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<f64>().ok())
        };
        let total = read("MemTotal:")?;
        let avail = read("MemAvailable:").unwrap_or(read("MemFree:")?);
        if total <= 0.0 { None } else { Some(((total - avail) / total * 100.0).clamp(0.0, 100.0)) }
    }

    fn cpu_pct() -> Option<f64> {
        let text = std::fs::read_to_string("/proc/stat").ok()?;
        let line = text.lines().next()?;
        let nums: Vec<u64> = line.split_whitespace().skip(1).filter_map(|p| p.parse().ok()).collect();
        if nums.len() < 4 {
            return None;
        }
        let idle = nums[3].saturating_add(nums.get(4).copied().unwrap_or(0));
        let total: u64 = nums.iter().take(8).sum();
        let mut guard = LAST_CPU.lock().unwrap_or_else(|e| e.into_inner());
        let (d_idle, d_total) = match *guard {
            Some((pi, pt)) if total >= pt && idle >= pi => (idle - pi, total - pt),
            _ => (idle, total),
        };
        *guard = Some((idle, total));
        if d_total == 0 { None } else { Some((1.0 - d_idle as f64 / d_total as f64) * 100.0) }
    }

    /// GPU utilization from `/sys/class/drm/card*/device/gpu_busy_percent` when exposed.
    fn gpu_util_pct() -> Option<f64> {
        let dir = std::fs::read_dir("/sys/class/drm").ok()?;
        let mut best: Option<f64> = None;
        for entry in dir.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("card") || name.contains('-') {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(entry.path().join("device/gpu_busy_percent")) {
                if let Ok(v) = text.trim().parse::<f64>() {
                    if v.is_finite() {
                        best = Some(best.map_or(v, |b: f64| b.max(v)));
                    }
                }
            }
        }
        best.map(|v| v.clamp(0.0, 100.0))
    }

    /// GPU memory from DRM sysfs VRAM counters (`mem_info_vram_used` / `mem_info_vram_total`)
    /// summed across cards; `None` when the driver does not expose them (macOS falls back to
    /// report-only `None`).
    fn gpu_mem_pct() -> Option<f64> {
        let dir = std::fs::read_dir("/sys/class/drm").ok()?;
        let mut used_total = 0.0f64;
        let mut cap_total = 0u64;
        for entry in dir.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("card") || name.contains('-') {
                continue;
            }
            let device = entry.path().join("device");
            let used = std::fs::read_to_string(device.join("mem_info_vram_used")).ok()
                .and_then(|s| s.trim().parse::<f64>().ok());
            let total = std::fs::read_to_string(device.join("mem_info_vram_total")).ok()
                .and_then(|s| s.trim().parse::<u64>().ok());
            if let (Some(u), Some(c)) = (used, total) {
                if c > 0 && u.is_finite() && u >= 0.0 {
                    used_total += u;
                    cap_total = cap_total.saturating_add(c);
                }
            }
        }
        gpu_memory_percent(used_total, cap_total)
    }

    fn read_nic_counters() -> Option<(BTreeMap<String, u64>, BTreeMap<String, f64>)> {
        let text = std::fs::read_to_string("/proc/net/dev").ok()?;
        let mut counters: BTreeMap<String, u64> = BTreeMap::new();
        let mut speeds: BTreeMap<String, f64> = BTreeMap::new();
        for line in text.lines().skip(2) {
            let Some((name, rest)) = line.split_once(':') else { continue };
            let iface = name.trim().to_string();
            let nums: Vec<u64> = rest.split_whitespace().filter_map(|p| p.parse().ok()).collect();
            if nums.len() < 9 {
                continue;
            }
            let total = nums[0].saturating_add(nums[8]);
            counters.insert(iface.clone(), total);
            if let Ok(speed) = std::fs::read_to_string(format!("/sys/class/net/{iface}/speed")) {
                if let Ok(mbps) = speed.trim().parse::<f64>() {
                    if mbps.is_finite() && mbps > 0.0 {
                        speeds.insert(iface, mbps * 1_000_000.0);
                    }
                }
            }
        }
        Some((counters, speeds))
    }

    fn nic_util(prev: &BTreeMap<String, u64>, cur: &BTreeMap<String, u64>, speeds: &BTreeMap<String, f64>, elapsed: f64) -> Option<f64> {
        let total_bps: u64 = speeds.values().map(|v| *v as u64).sum();
        if total_bps == 0 || elapsed <= 0.05 {
            return None;
        }
        let mut delta = 0u64;
        for iface in speeds.keys() {
            if let (Some(c), Some(p)) = (cur.get(iface), prev.get(iface)) {
                if c >= p {
                    delta = delta.saturating_add(c - p);
                }
            }
        }
        let util = (delta as f64 * 8.0 / elapsed) / total_bps as f64 * 100.0;
        Some(util.clamp(0.0, 100.0))
    }

    fn nic_pct() -> Option<f64> {
        let (counters, speeds) = read_nic_counters()?;
        let total_bps: u64 = speeds.values().map(|v| *v as u64).sum();
        if total_bps == 0 {
            return None;
        }
        let mut guard = LAST_NIC.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((prev_at, prev, _)) = guard.as_ref() {
            let elapsed = prev_at.elapsed().as_secs_f64();
            let util = nic_util(prev, &counters, &speeds, elapsed);
            *guard = Some((Instant::now(), counters, total_bps));
            return util;
        }
        // First call: take a bounded 100 ms second sample so a reading is available immediately.
        let first = counters.clone();
        let t0 = Instant::now();
        *guard = Some((t0, counters, total_bps));
        drop(guard);
        std::thread::sleep(Duration::from_millis(100));
        let (counters2, speeds2) = read_nic_counters()?;
        let total2: u64 = speeds2.values().map(|v| *v as u64).sum();
        let util = nic_util(&first, &counters2, &speeds2, t0.elapsed().as_secs_f64());
        let mut guard = LAST_NIC.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some((Instant::now(), counters2, total2));
        util
    }

    pub fn metrics(_file_drive: &str) -> ResourceMetrics {
        ResourceMetrics {
            disk_pct: None,
            cpu_pct: cpu_pct(),
            gpu_util_pct: gpu_util_pct(),
            gpu_mem_pct: gpu_mem_pct(),
            memory_pct: memory_pct(),
            nic_pct: nic_pct(),
        }
    }
}

#[cfg(not(any(windows, unix)))]
mod host {
    use super::ResourceMetrics;
    pub fn metrics(_file_drive: &str) -> ResourceMetrics { ResourceMetrics::default() }
}

/// Merge host readings with a fresh operator report (reported values win).
pub fn merged_metrics(settings: &Settings, report: Option<&ResourceReport>, now_epoch: f64) -> ResourceMetrics {
    let mut m = host_metrics(&settings.notifications.file_drive);
    if let Some(report) = report {
        if now_epoch - report.at_epoch <= REPORT_MAX_AGE_SECS {
            let r = &report.metrics;
            if r.disk_pct.is_some() { m.disk_pct = r.disk_pct; }
            if r.cpu_pct.is_some() { m.cpu_pct = r.cpu_pct; }
            if r.gpu_util_pct.is_some() { m.gpu_util_pct = r.gpu_util_pct; }
            if r.gpu_mem_pct.is_some() { m.gpu_mem_pct = r.gpu_mem_pct; }
            if r.memory_pct.is_some() { m.memory_pct = r.memory_pct; }
            if r.nic_pct.is_some() { m.nic_pct = r.nic_pct; }
        }
    }
    m
}

/// Status document for `GET /api/notifications/status`.
pub fn resource_status_json(settings: &Settings, report: Option<&ResourceReport>) -> Value {
    let now = crate::workflow::unix_now_secs();
    let metrics = merged_metrics(settings, report, now);
    let warnings = evaluate_resources(&settings.notifications, &metrics);
    json!({
        "enabled": settings.notifications.enabled,
        "file_drive": settings.notifications.file_drive,
        "thresholds": settings.notifications.to_json(),
        "metrics": metrics.to_json(),
        "warnings": warnings.iter().map(ResourceWarning::to_json).collect::<Vec<_>>(),
        "detected": {
            "disk": metrics.disk_pct.is_some(),
            "cpu": metrics.cpu_pct.is_some(),
            "memory": metrics.memory_pct.is_some(),
            "gpu": metrics.gpu_util_pct.is_some() || metrics.gpu_mem_pct.is_some(),
            "nic": metrics.nic_pct.is_some(),
        },
        "generated_at_epoch": now,
    })
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            live_stream_url: DEFAULT_LIVE_STREAM_URL.to_string(),
            warn_pct: storage::DEFAULT_WARN_PCT,
            critical_pct: storage::DEFAULT_CRITICAL_PCT,
            job_expiry_hours: storage::DEFAULT_JOB_EXPIRY_HOURS,
            preferences: Preferences::default(),
            notifications: NotificationSettings::default(),
            network: NetworkSettings::default(),
        }
    }
}

/// Validate the configured streaming service URL: trimmed HTTP(S) URL with a host and no
/// whitespace/control characters.  Only `http://` and `https://` are accepted.
pub fn validate_live_stream_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("live_stream_url is required".into());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("live_stream_url must not contain whitespace or control characters".into());
    }
    let rest = if let Some(r) = trimmed.strip_prefix("http://") {
        r
    } else if let Some(r) = trimmed.strip_prefix("https://") {
        r
    } else {
        return Err("live_stream_url must start with http:// or https://".into());
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    if host.is_empty() || host.starts_with(':') {
        return Err("live_stream_url must include a host".into());
    }
    if host.chars().any(|c| c == '\\' || c == '"' || c == '\'' || c == '<' || c == '>') {
        return Err("live_stream_url contains characters that are not valid in a URL".into());
    }
    Ok(trimmed.to_string())
}

fn field<'a>(o: &'a Map<String, Value>, nested: Option<&'a Map<String, Value>>, key: &str) -> Option<&'a Value> {
    o.get(key).or_else(|| nested.and_then(|n| n.get(key)))
}

impl Settings {
    pub fn to_json(&self) -> Value {
        json!({
            "live_stream_url": self.live_stream_url,
            "thresholds": self.thresholds_json(),
            "preferences": self.preferences.to_json(),
            "notifications": self.notifications.to_json(),
            "network": self.network.to_json(),
        })
    }

    pub fn thresholds_json(&self) -> Value {
        json!({
            "warn_pct": self.warn_pct,
            "critical_pct": self.critical_pct,
            "job_expiry_hours": self.job_expiry_hours,
        })
    }

    /// Apply a partial settings patch: `live_stream_url` and the threshold fields either
    /// flat (`warn_pct`, `critical_pct`, `job_expiry_hours`) or inside `thresholds`, plus
    /// `preferences`, `notifications` and `network` objects. Validation is atomic: on error
    /// the settings are left unchanged.
    pub fn apply_patch(&mut self, v: &Value) -> Result<(), String> {
        let o = v.as_object().ok_or_else(|| "settings body must be a JSON object".to_string())?;
        let nested = match o.get("thresholds") {
            None | Some(Value::Null) => None,
            Some(Value::Object(m)) => Some(m),
            Some(_) => return Err("thresholds must be a JSON object".into()),
        };
        let mut next = self.clone();
        if let Some(v) = o.get("live_stream_url") {
            let raw = v.as_str().ok_or_else(|| "live_stream_url must be a string".to_string())?;
            next.live_stream_url = validate_live_stream_url(raw)?;
        }
        let read_int = |key: &str| -> Result<Option<u64>, String> {
            match field(o, nested, key) {
                None | Some(Value::Null) => Ok(None),
                Some(v) => v
                    .as_u64()
                    .map(Some)
                    .ok_or_else(|| format!("{key} must be a non-negative integer")),
            }
        };
        if let Some(n) = read_int("warn_pct")? {
            if n == 0 || n > 100 {
                return Err("warn threshold must be 1..=100".into());
            }
            next.warn_pct = n as u8;
        }
        if let Some(n) = read_int("critical_pct")? {
            if n == 0 || n > 100 {
                return Err("critical threshold must be 1..=100".into());
            }
            next.critical_pct = n as u8;
        }
        if let Some(n) = read_int("job_expiry_hours")? {
            next.job_expiry_hours = u32::try_from(n).map_err(|_| "job_expiry_hours is too large".to_string())?;
        }
        if let Some(v) = o.get("preferences") {
            next.preferences.apply_patch(v)?;
        }
        if let Some(v) = o.get("notifications") {
            next.notifications.apply_patch(v)?;
        }
        if let Some(v) = o.get("network") {
            next.network.apply_patch(v)?;
        }
        storage::validate_thresholds(next.warn_pct, next.critical_pct)?;
        *self = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_url_validation() {
        let s = Settings::default();
        assert_eq!(s.live_stream_url, "http://localhost:8089/");
        assert_eq!(s.warn_pct, 90);
        assert_eq!(s.critical_pct, 98);
        assert_eq!(s.job_expiry_hours, 24);
        let j = s.to_json();
        assert_eq!(j["live_stream_url"], "http://localhost:8089/");
        assert_eq!(j["thresholds"]["warn_pct"], 90);
        assert_eq!(j["thresholds"]["critical_pct"], 98);
        assert_eq!(j["thresholds"]["job_expiry_hours"], 24);

        // Preferences defaults: prompts off, immediate ganged start/stop enabled.
        assert_eq!(j["preferences"]["confirm_before_start"], false);
        assert_eq!(j["preferences"]["confirm_before_stop"], false);
        assert_eq!(j["preferences"]["immediate_ganged_start"], true);
        assert_eq!(j["preferences"]["immediate_ganged_stop"], true);
        // Notification threshold defaults from the evidence.
        let n = &j["notifications"];
        assert_eq!(n["enabled"], true);
        assert_eq!(n["file_drive"], "D:\\");
        assert_eq!((n["disk"]["high"].as_f64(), n["disk"]["critical"].as_f64()), (Some(90.0), Some(98.0)));
        assert_eq!((n["cpu"]["high"].as_f64(), n["cpu"]["critical"].as_f64()), (Some(80.0), Some(90.0)));
        assert_eq!((n["gpu_util"]["high"].as_f64(), n["gpu_util"]["critical"].as_f64()), (Some(90.0), Some(100.0)));
        assert_eq!((n["gpu_memory"]["high"].as_f64(), n["gpu_memory"]["critical"].as_f64()), (Some(90.0), Some(95.0)));
        assert_eq!((n["memory"]["high"].as_f64(), n["memory"]["critical"].as_f64()), (Some(90.0), Some(95.0)));
        assert_eq!((n["nic"]["high"].as_f64(), n["nic"]["critical"].as_f64()), (Some(90.0), Some(95.0)));
        // Network defaults.
        assert_eq!(j["network"], json!({"rtmp_port": 1935, "preview_port_min": 1024, "preview_port_max": 65534}));

        assert_eq!(validate_live_stream_url(" http://localhost:8089/ ").unwrap(), "http://localhost:8089/");
        assert!(validate_live_stream_url("https://stream.example:8443/live").is_ok());
        assert!(validate_live_stream_url("http://stream-host:8089").is_ok());
        for bad in [
            "", "   ", "localhost:8089", "ftp://host/", "javascript:alert(1)",
            "http://", "https:///path", "http://host with space/", "http://ho\"st/",
            "http://host\n/", "http://:8089/",
        ] {
            assert!(validate_live_stream_url(bad).is_err(), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn patch_is_partial_and_atomic() {
        let mut s = Settings::default();
        s.apply_patch(&json!({"live_stream_url": "https://stream.local:9000/"})).unwrap();
        assert_eq!(s.live_stream_url, "https://stream.local:9000/");
        assert_eq!(s.warn_pct, 90);
        s.apply_patch(&json!({"thresholds": {"warn_pct": 80, "critical_pct": 95, "job_expiry_hours": 12}})).unwrap();
        assert_eq!((s.warn_pct, s.critical_pct, s.job_expiry_hours), (80, 95, 12));
        s.apply_patch(&json!({"warn_pct": 70})).unwrap();
        assert_eq!(s.warn_pct, 70);
        s.apply_patch(&json!({"job_expiry_hours": 0})).unwrap();
        assert_eq!(s.job_expiry_hours, 0);

        let before = s.clone();
        for bad in [
            json!({"live_stream_url": "ftp://x/"}),
            json!({"live_stream_url": 5}),
            json!({"warn_pct": 0}),
            json!({"warn_pct": 101}),
            json!({"warn_pct": 96}), // >= critical 95
            json!({"critical_pct": 70}), // <= warn 70
            json!({"warn_pct": -1}),
            json!({"warn_pct": 10.5}),
            json!({"job_expiry_hours": "24"}),
            json!({"thresholds": 5}),
            json!([]),
            json!({"live_stream_url": "https://ok.local/", "warn_pct": 99}), // atomic: url must not stick
        ] {
            assert!(s.apply_patch(&bad).is_err(), "{bad} must be rejected");
            assert_eq!(s, before, "{bad} must not mutate settings");
        }
    }

    #[test]
    fn preferences_notifications_and_network_patch_atomically() {
        let mut s = Settings::default();
        s.apply_patch(&json!({
            "preferences": {"confirm_before_start": true, "immediate_ganged_stop": false}
        })).unwrap();
        assert!(s.preferences.confirm_before_start);
        assert!(!s.preferences.immediate_ganged_stop);
        assert!(s.preferences.immediate_ganged_start);
        s.apply_patch(&json!({
            "notifications": {
                "enabled": false,
                "file_drive": "C:\\",
                "cpu": {"high": 70, "critical": 112},
                "gpu_memory": {"high": 80, "critical": 90},
                "nic": {"high": 60, "critical": 70}
            }
        })).unwrap();
        assert!(!s.notifications.enabled);
        assert_eq!(s.notifications.file_drive, "C:\\");
        assert_eq!(s.notifications.cpu, ThresholdPair::new(70.0, 112.0));
        assert_eq!(s.notifications.gpu_memory, ThresholdPair::new(80.0, 90.0));
        assert_eq!(s.notifications.nic, ThresholdPair::new(60.0, 70.0));
        s.apply_patch(&json!({"network": {"rtmp_port": 1936, "preview_port_min": 2000, "preview_port_max": 3000}})).unwrap();
        assert_eq!(s.network.rtmp_port, 1936);
        assert_eq!(s.network.preview_port_min, 2000);
        assert_eq!(s.network.preview_port_max, 3000);

        let before = s.clone();
        for bad in [
            json!({"preferences": {"confirm_before_start": "yes"}}),
            json!({"preferences": {"unknown": true}}),
            json!({"preferences": 5}),
            json!({"notifications": {"enabled": 1}}),
            json!({"notifications": {"file_drive": "  "}}),
            json!({"notifications": {"file_drive": 5}}),
            json!({"notifications": {"disk": {"high": 99, "critical": 98}}}),
            json!({"notifications": {"disk": {"high": 90, "critical": 101}}}),
            json!({"notifications": {"cpu": {"critical": 113}}}),
            json!({"notifications": {"cpu": {"high": 0}}}),
            json!({"notifications": {"gpu_util": {"high": 91, "critical": 90}}}),
            json!({"notifications": {"bogus": {}}}),
            json!({"notifications": []}),
            json!({"network": {"rtmp_port": 0}}),
            json!({"network": {"rtmp_port": 70000}}),
            json!({"network": {"rtmp_port": 1.5}}),
            json!({"network": {"preview_port_min": 5000, "preview_port_max": 4000}}),
            json!({"network": {"other": 5}}),
            // Atomic: a valid change alongside an invalid one must not stick.
            json!({"preferences": {"confirm_before_stop": true}, "network": {"rtmp_port": 0}}),
            json!({"network": {"rtmp_port": 2000}, "notifications": {"cpu": {"high": 200}}}),
        ] {
            assert!(s.apply_patch(&bad).is_err(), "{bad} must be rejected");
            assert_eq!(s, before, "{bad} must not mutate settings");
        }
    }

    #[test]
    fn resource_evaluation_thresholds_and_report_merge() {
        let n = NotificationSettings::default();
        // Below thresholds -> no warnings.
        let low = ResourceMetrics { disk_pct: Some(10.0), cpu_pct: Some(20.0), memory_pct: Some(30.0), ..Default::default() };
        assert!(evaluate_resources(&n, &low).is_empty());
        // High vs critical boundary checks (inclusive >=).
        let m = ResourceMetrics {
            disk_pct: Some(90.0),
            cpu_pct: Some(90.0),
            gpu_util_pct: Some(100.0),
            gpu_mem_pct: Some(96.0),
            memory_pct: Some(95.0),
            nic_pct: Some(89.9),
        };
        let w = evaluate_resources(&n, &m);
        let get = |r: &str| w.iter().find(|x| x.resource == r).unwrap_or_else(|| panic!("missing warning for {r}"));
        assert_eq!((get("disk").level, get("disk").threshold), ("High", 90.0));
        assert_eq!((get("cpu").level, get("cpu").threshold), ("Critical", 90.0));
        assert_eq!((get("gpu_util").level, get("gpu_util").threshold), ("Critical", 100.0));
        assert_eq!((get("gpu_memory").level, get("gpu_memory").threshold), ("Critical", 95.0));
        assert_eq!((get("memory").level, get("memory").threshold), ("Critical", 95.0));
        assert!(w.iter().all(|x| x.resource != "nic"));
        assert_eq!(w.len(), 5);
        assert!(get("disk").message.contains("Disk usage 90%"));
        // Disabled -> empty.
        let mut off = n.clone();
        off.enabled = false;
        assert!(evaluate_resources(&off, &m).is_empty());

        // Report validation.
        let mut report = ResourceMetrics::default();
        assert!(report.apply_report(&json!({})).is_err());
        assert!(report.apply_report(&json!({"cpu_pct": 101})).is_err());
        assert!(report.apply_report(&json!({"cpu_pct": -1})).is_err());
        assert!(report.apply_report(&json!({"cpu_pct": "90"})).is_err());
        assert!(report.apply_report(&json!({"cpu_pct": 92.5, "gpu_util_pct": 40, "nic_pct": null})).is_ok());
        assert_eq!(report.cpu_pct, Some(92.5));
        assert_eq!(report.gpu_util_pct, Some(40.0));
        assert_eq!(report.nic_pct, None);
        report.apply_report(&json!({"cpu_pct": null})).unwrap();
        assert_eq!(report.cpu_pct, None);

        // merge: reported wins while fresh, expired report ignored.
        let mut s = Settings::default();
        s.notifications.file_drive = "Z:\\definitely-missing-drive".into();
        let rep = ResourceReport { metrics: ResourceMetrics { disk_pct: Some(99.0), cpu_pct: Some(85.0), ..Default::default() }, at_epoch: 1000.0 };
        let merged = merged_metrics(&s, Some(&rep), 1001.0);
        assert_eq!(merged.disk_pct, Some(99.0));
        assert_eq!(merged.cpu_pct, Some(85.0));
        let stale = merged_metrics(&s, Some(&rep), 1000.0 + REPORT_MAX_AGE_SECS + 1.0);
        assert_ne!(stale.disk_pct, Some(99.0));
        assert_ne!(stale.cpu_pct, Some(85.0));

        // status document includes warnings + detected flags from a fresh report.
        let now = crate::workflow::unix_now_secs();
        let fresh = ResourceReport { metrics: ResourceMetrics { gpu_util_pct: Some(95.0), gpu_mem_pct: Some(50.0), ..Default::default() }, at_epoch: now };
        let status = resource_status_json(&s, Some(&fresh));
        assert_eq!(status["detected"]["gpu"], true);
        assert!(status["detected"]["nic"].is_boolean());
        let warnings = status["warnings"].as_array().unwrap();
        assert!(warnings.iter().any(|w| w["resource"] == "gpu_util" && w["level"] == "High"));

        // Host readers return either None or a bounded percentage; reported values override.
        let host = host_metrics("Z:\\definitely-missing-drive");
        for value in [host.disk_pct, host.cpu_pct, host.gpu_util_pct, host.gpu_mem_pct, host.memory_pct, host.nic_pct] {
            if let Some(v) = value {
                assert!(v.is_finite() && (0.0..=100.0).contains(&v), "host metric out of range: {v}");
            }
        }
        let override_rep = ResourceReport {
            metrics: ResourceMetrics {
                disk_pct: Some(11.0), cpu_pct: Some(22.0), gpu_util_pct: Some(33.0),
                gpu_mem_pct: Some(44.0), memory_pct: Some(55.0), nic_pct: Some(66.0),
            },
            at_epoch: now,
        };
        let merged = merged_metrics(&Settings::default(), Some(&override_rep), now);
        assert_eq!(merged.disk_pct, Some(11.0));
        assert_eq!(merged.cpu_pct, Some(22.0));
        assert_eq!(merged.gpu_util_pct, Some(33.0));
        assert_eq!(merged.gpu_mem_pct, Some(44.0));
        assert_eq!(merged.memory_pct, Some(55.0));
        assert_eq!(merged.nic_pct, Some(66.0));
    }

    #[test]
    fn host_metric_parsers_bound_gpu_memory_and_nic_utilization() {
        assert_eq!(gpu_memory_percent(0.0, 0), None);
        assert_eq!(gpu_memory_percent(-1.0, 100), None);
        assert_eq!(gpu_memory_percent(f64::NAN, 100), None);
        assert_eq!(gpu_memory_percent(512.0, 1024), Some(50.0));
        assert_eq!(gpu_memory_percent(2048.0, 1024), Some(100.0));
        // Shared GPU memory is combined with dedicated memory by taking the busier pool.
        assert_eq!(combine_gpu_memory_percent(0.0, 0, 0.0, 0), None);
        assert_eq!(combine_gpu_memory_percent(512.0, 1024, 0.0, 0), Some(50.0));
        assert_eq!(combine_gpu_memory_percent(256.0, 1024, 0.0, 8192), Some(25.0));
        assert_eq!(combine_gpu_memory_percent(256.0, 1024, 6144.0, 8192), Some(75.0));
        assert_eq!(combine_gpu_memory_percent(512.0, 1024, 2048.0, 8192), Some(50.0));
        assert_eq!(combine_gpu_memory_percent(0.0, 0, 2048.0, 8192), Some(25.0));
        assert_eq!(combine_gpu_memory_percent(f64::NAN, 1024, 2048.0, 8192), Some(25.0));
        assert_eq!(combine_gpu_memory_percent(-1.0, 1024, 1024.0, 8192), Some(12.5));
        assert_eq!(combine_gpu_memory_percent(512.0, 1024, 16384.0, 8192), Some(100.0));
        assert_eq!(nic_utilization_percent(&[]), None);
        assert_eq!(nic_utilization_percent(&[(0.0, 1_000_000_000.0)]), None);
        assert_eq!(nic_utilization_percent(&[(1_000_000.0, 0.0)]), None);
        assert_eq!(nic_utilization_percent(&[(f64::NAN, 1.0)]), None);
        // 12.5 MB/s on a 1 Gbit/s link = 10%; second interface (1 MB/s on 100 Mbit/s = 8%) does not win max.
        assert!((nic_utilization_percent(&[(12_500_000.0, 1_000_000_000.0)]).unwrap() - 10.0).abs() < 1e-9);
        assert!((nic_utilization_percent(&[(12_500_000.0, 1_000_000_000.0), (1_000_000.0, 100_000_000.0)]).unwrap() - 10.0).abs() < 1e-9);
        // Saturating rate clamps to 100%.
        assert_eq!(nic_utilization_percent(&[(1_000_000_000.0, 1_000_000_000.0)]), Some(100.0));
    }
}
