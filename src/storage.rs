//! Live Store / storage rules (cleanroom-spec 30/31 evidence: disk thresholds, UNC alias
//! requirement for recycling, job expiry, default live-store drive).
use serde_json::{json, Value};

/// Documented disk-space thresholds (percent used): 90% and 98%.
pub const DEFAULT_WARN_PCT: u8 = 90;
pub const DEFAULT_CRITICAL_PCT: u8 = 98;
/// Documented default job expiry (hours).
pub const DEFAULT_JOB_EXPIRY_HOURS: u32 = 24;
/// Documented default live-store drive.
pub const DEFAULT_LIVE_STORE_DRIVE: &str = "D:\\";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveStore {
    pub name: String,
    pub location: String,
    /// Optional alias; when present the documented recycling rule requires both paths UNC.
    pub alias: String,
    pub enabled: bool,
}

impl LiveStore {
    pub fn new(name: &str, location: &str) -> Self {
        Self {
            name: name.to_string(),
            location: location.to_string(),
            alias: String::new(),
            enabled: true,
        }
    }

    pub fn with_alias(mut self, alias: &str) -> Self {
        self.alias = alias.to_string();
        self
    }

    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "location": self.location,
            "alias": self.alias,
            "enabled": self.enabled,
        })
    }
}

/// Windows UNC path (`\\server\share...`).
pub fn is_unc(path: &str) -> bool {
    path.starts_with("\\\\") && path.len() > 2
}

/// API representation of a stored Live Store: model fields plus the reported disk usage
/// and the classified disk state under the configured thresholds.
pub fn store_view(store: &LiveStore, used_pct: f32, warn_pct: u8, critical_pct: u8) -> Value {
    let mut v = store.to_json();
    if let Some(o) = v.as_object_mut() {
        let state = disk_state(used_pct, warn_pct, critical_pct).as_str();
        o.insert("used_pct".into(), json!(used_pct));
        o.insert("disk_state".into(), json!(state));
        o.insert("state".into(), json!(state));
    }
    v
}

/// Validate a reported disk usage percentage (finite, 0..=100).
pub fn validate_used_pct(used_pct: f64) -> Result<f32, String> {
    if !used_pct.is_finite() || used_pct < 0.0 || used_pct > 100.0 {
        return Err("used_pct must be a number between 0 and 100".into());
    }
    Ok(used_pct as f32)
}

/// Validate a Live Store.  Documented rules: non-empty name/location; when an alias is
/// configured both location and alias must be UNC paths (otherwise media recycling breaks).
pub fn validate_live_store(store: &LiveStore) -> Result<(), String> {
    if store.name.trim().is_empty() {
        return Err("live store name is required".into());
    }
    if store.location.trim().is_empty() {
        return Err("live store location is required".into());
    }
    if !store.alias.is_empty() {
        if !is_unc(&store.location) {
            return Err("live store location must be a UNC path when an alias is configured".into());
        }
        if !is_unc(&store.alias) {
            return Err("live store alias must be a UNC path".into());
        }
    }
    Ok(())
}

/// Disk threshold validation: 1..=100 percent and warn < critical.
pub fn validate_thresholds(warn_pct: u8, critical_pct: u8) -> Result<(), String> {
    if warn_pct == 0 || warn_pct > 100 {
        return Err("warn threshold must be 1..=100".into());
    }
    if critical_pct == 0 || critical_pct > 100 {
        return Err("critical threshold must be 1..=100".into());
    }
    if warn_pct >= critical_pct {
        return Err("warn threshold must be lower than critical threshold".into());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskState {
    Ok,
    Warning,
    Critical,
}

impl DiskState {
    pub fn as_str(self) -> &'static str {
        match self {
            DiskState::Ok => "Ok",
            DiskState::Warning => "Warning",
            DiskState::Critical => "Critical",
        }
    }
}

/// Classify used-percent against thresholds (inclusive: `>=` crosses a threshold).
pub fn disk_state(used_pct: f32, warn_pct: u8, critical_pct: u8) -> DiskState {
    if used_pct >= critical_pct as f32 {
        DiskState::Critical
    } else if used_pct >= warn_pct as f32 {
        DiskState::Warning
    } else {
        DiskState::Ok
    }
}

/// Job expiry check: a job older than or equal to `expiry_hours` is expired.
pub fn job_expired(age_hours: u32, expiry_hours: u32) -> bool {
    if expiry_hours == 0 {
        false
    } else {
        age_hours >= expiry_hours
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unc_and_alias_rules() {
        assert!(is_unc("\\\\server\\share\\media"));
        assert!(!is_unc("D:\\media"));
        assert!(!is_unc("\\\\"));
        let ok = LiveStore::new("store1", "D:\\media");
        assert!(validate_live_store(&ok).is_ok());
        // alias requires both UNC
        let bad = LiveStore::new("store1", "D:\\media").with_alias("\\\\srv\\alias");
        assert!(validate_live_store(&bad).is_err());
        let bad2 = LiveStore::new("store1", "\\\\srv\\media").with_alias("D:\\alias");
        assert!(validate_live_store(&bad2).is_err());
        let good = LiveStore::new("store1", "\\\\srv\\media").with_alias("\\\\srv\\alias");
        assert!(validate_live_store(&good).is_ok());
        assert!(validate_live_store(&LiveStore::new("", "D:\\m")).is_err());
        assert!(validate_live_store(&LiveStore::new("s", "")).is_err());
    }

    #[test]
    fn thresholds_and_disk_states() {
        assert_eq!(DEFAULT_WARN_PCT, 90);
        assert_eq!(DEFAULT_CRITICAL_PCT, 98);
        assert!(validate_thresholds(90, 98).is_ok());
        assert!(validate_thresholds(0, 98).is_err());
        assert!(validate_thresholds(98, 90).is_err());
        assert!(validate_thresholds(90, 90).is_err());
        assert!(validate_thresholds(50, 101).is_err());
        assert_eq!(disk_state(10.0, 90, 98), DiskState::Ok);
        assert_eq!(disk_state(89.9, 90, 98), DiskState::Ok);
        assert_eq!(disk_state(90.0, 90, 98), DiskState::Warning);
        assert_eq!(disk_state(97.9, 90, 98), DiskState::Warning);
        assert_eq!(disk_state(98.0, 90, 98), DiskState::Critical);
        assert_eq!(DiskState::Critical.as_str(), "Critical");
    }

    #[test]
    fn job_expiry_and_defaults() {
        assert_eq!(DEFAULT_JOB_EXPIRY_HOURS, 24);
        assert_eq!(DEFAULT_LIVE_STORE_DRIVE, "D:\\");
        assert!(!job_expired(23, 24));
        assert!(job_expired(24, 24));
        assert!(job_expired(48, 24));
        assert!(!job_expired(1000, 0)); // 0 disables expiry
        let j = LiveStore::new("s", "D:\\m").with_alias("\\\\a\\b").to_json();
        assert_eq!(j["name"], "s");
        assert_eq!(j["alias"], "\\\\a\\b");
    }
}
