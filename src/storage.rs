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
/// Documented defaults/bounds for Live Store lifecycle policies.
pub const DEFAULT_CLEANUP_BATCH_LIMIT: u32 = 100;
pub const MAX_CLEANUP_BATCH_LIMIT: u32 = 1000;
pub const MAX_STORE_EXPIRY_HOURS: u32 = 8760;
/// Retained cleanup run history per store (newest first).
pub const MAX_CLEANUP_HISTORY: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PurgePolicy {
    /// Purge only terminal jobs at or beyond the effective expiry age.
    ExpiredOnly,
    /// Purge expired terminal jobs, then - under Critical reported usage - the oldest
    /// remaining terminal jobs until the cleanup batch limit is reached.
    OldestFirst,
}

impl PurgePolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            PurgePolicy::ExpiredOnly => "ExpiredOnly",
            PurgePolicy::OldestFirst => "OldestFirst",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ExpiredOnly" => Some(PurgePolicy::ExpiredOnly),
            "OldestFirst" => Some(PurgePolicy::OldestFirst),
            _ => None,
        }
    }
}

/// Persisted cleanup policy for one Live Store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorePolicy {
    /// `None` inherits the global `settings.job_expiry_hours`; `Some(0)` disables expiry
    /// for this store; `Some(n)` expires terminal jobs at `n` hours.
    pub job_expiry_hours: Option<u32>,
    /// Include this store in automatic cleanup during scheduler ticks.
    pub auto_cleanup: bool,
    /// Maximum terminal jobs purged by one cleanup run (1..=1000).
    pub cleanup_batch_limit: u32,
    pub purge_policy: PurgePolicy,
}

impl Default for StorePolicy {
    fn default() -> Self {
        Self {
            job_expiry_hours: None,
            auto_cleanup: false,
            cleanup_batch_limit: DEFAULT_CLEANUP_BATCH_LIMIT,
            purge_policy: PurgePolicy::ExpiredOnly,
        }
    }
}

impl StorePolicy {
    pub fn to_json(&self) -> Value {
        json!({
            "job_expiry_hours": self.job_expiry_hours,
            "auto_cleanup": self.auto_cleanup,
            "cleanup_batch_limit": self.cleanup_batch_limit,
            "purge_policy": self.purge_policy.as_str(),
        })
    }

    /// Apply a partial policy object. Validation is atomic.
    pub fn apply_patch(&mut self, v: &Value) -> Result<(), String> {
        let o = v.as_object().ok_or_else(|| "store policy must be a JSON object".to_string())?;
        let mut next = self.clone();
        for (key, value) in o {
            match key.as_str() {
                "job_expiry_hours" => match value {
                    Value::Null => next.job_expiry_hours = None,
                    Value::Number(n) => {
                        let h = n.as_u64().ok_or_else(|| "policy.job_expiry_hours must be null or a non-negative integer".to_string())?;
                        if h > MAX_STORE_EXPIRY_HOURS as u64 {
                            return Err(format!("policy.job_expiry_hours must be 0..={MAX_STORE_EXPIRY_HOURS} or null"));
                        }
                        next.job_expiry_hours = Some(h as u32);
                    }
                    _ => return Err("policy.job_expiry_hours must be null or a non-negative integer".into()),
                },
                "auto_cleanup" => {
                    next.auto_cleanup = value.as_bool().ok_or_else(|| "policy.auto_cleanup must be a boolean".to_string())?;
                }
                "cleanup_batch_limit" => {
                    let n = value.as_u64().ok_or_else(|| "policy.cleanup_batch_limit must be an integer".to_string())?;
                    if n == 0 || n > MAX_CLEANUP_BATCH_LIMIT as u64 {
                        return Err(format!("policy.cleanup_batch_limit must be 1..={MAX_CLEANUP_BATCH_LIMIT}"));
                    }
                    next.cleanup_batch_limit = n as u32;
                }
                "purge_policy" => {
                    let s = value.as_str().ok_or_else(|| "policy.purge_policy must be a string".to_string())?;
                    next.purge_policy = PurgePolicy::parse(s)
                        .ok_or_else(|| format!("policy.purge_policy must be ExpiredOnly or OldestFirst (got '{s}')"))?;
                }
                other => return Err(format!("unknown store policy field '{other}'")),
            }
        }
        *self = next;
        Ok(())
    }
}

/// One recorded cleanup run (manual/all/automatic), retained newest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanupRun {
    pub at_secs: u64,
    pub mode: String,
    pub purged: usize,
    pub expired_purged: usize,
    pub pressure_purged: usize,
    pub remaining_terminal: usize,
    pub batch_limit: u32,
    pub disk_state: String,
}

impl CleanupRun {
    pub fn to_json(&self) -> Value {
        json!({
            "at_secs": self.at_secs,
            "mode": self.mode,
            "purged": self.purged,
            "expired_purged": self.expired_purged,
            "pressure_purged": self.pressure_purged,
            "remaining_terminal": self.remaining_terminal,
            "batch_limit": self.batch_limit,
            "disk_state": self.disk_state,
        })
    }

    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "cleanup run must be an object".to_string())?;
        let read_u64 = |key: &str| -> Result<u64, String> {
            o.get(key).and_then(Value::as_u64).ok_or_else(|| format!("cleanup run {key} must be a non-negative integer"))
        };
        let read_usize = |key: &str| -> Result<usize, String> {
            o.get(key).and_then(Value::as_u64).map(|n| n as usize).ok_or_else(|| format!("cleanup run {key} must be a non-negative integer"))
        };
        let read_str = |key: &str| -> Result<String, String> {
            o.get(key).and_then(Value::as_str).map(str::to_string).ok_or_else(|| format!("cleanup run {key} must be a string"))
        };
        let limit = read_u64("batch_limit")?;
        if limit == 0 || limit > MAX_CLEANUP_BATCH_LIMIT as u64 {
            return Err("cleanup run batch_limit is out of range".into());
        }
        Ok(Self {
            at_secs: read_u64("at_secs")?,
            mode: read_str("mode")?,
            purged: read_usize("purged")?,
            expired_purged: read_usize("expired_purged")?,
            pressure_purged: read_usize("pressure_purged")?,
            remaining_terminal: read_usize("remaining_terminal")?,
            batch_limit: limit as u32,
            disk_state: read_str("disk_state")?,
        })
    }
}

/// Persisted cleanup counters/history for one Live Store.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct StoreCleanupStats {
    pub total_runs: u64,
    pub total_purged: u64,
    pub last_cleanup_secs: Option<u64>,
    pub last_purged_jobs: usize,
    pub history: Vec<CleanupRun>,
}

impl StoreCleanupStats {
    pub fn to_json(&self) -> Value {
        json!({
            "total_runs": self.total_runs,
            "total_purged": self.total_purged,
            "last_cleanup_secs": self.last_cleanup_secs,
            "last_purged_jobs": self.last_purged_jobs,
            "history": self.history.iter().map(CleanupRun::to_json).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "store cleanup stats must be an object".to_string())?;
        let read_u64 = |key: &str| -> Result<u64, String> {
            o.get(key).and_then(Value::as_u64).ok_or_else(|| format!("store cleanup {key} must be a non-negative integer"))
        };
        let history = match o.get("history") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(a)) => {
                if a.len() > MAX_CLEANUP_HISTORY {
                    return Err(format!("store cleanup history exceeds {MAX_CLEANUP_HISTORY} runs"));
                }
                a.iter().map(CleanupRun::from_json).collect::<Result<Vec<_>, _>>()?
            }
            Some(_) => return Err("store cleanup history must be an array".into()),
        };
        let last_cleanup_secs = match o.get("last_cleanup_secs") {
            None | Some(Value::Null) => None,
            Some(_) => Some(read_u64("last_cleanup_secs")?),
        };
        let last_purged_jobs = o.get("last_purged_jobs").and_then(Value::as_u64).unwrap_or(0) as usize;
        Ok(Self {
            total_runs: read_u64("total_runs")?,
            total_purged: read_u64("total_purged")?,
            last_cleanup_secs,
            last_purged_jobs,
            history,
        })
    }
}

/// One job selected for a Live Store cleanup run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanupCandidate {
    pub job_id: u64,
    pub created_secs: u64,
    /// True when the job is at/beyond the effective expiry age; false when selected by
    /// the OldestFirst critical-pressure rule.
    pub expired: bool,
}

/// Seconds of job age at which a terminal job expires for `expiry_hours`; `None` when
/// expiry is disabled (0 hours).
pub fn expiry_age_secs(expiry_hours: u32) -> Option<u64> {
    if expiry_hours == 0 { None } else { Some(expiry_hours as u64 * 3600) }
}

/// Resolve the effective per-store expiry: a `Some` policy override wins over the global
/// `settings.job_expiry_hours`; 0 means disabled.
pub fn effective_expiry_hours(policy: &StorePolicy, global_job_expiry_hours: u32) -> u32 {
    policy.job_expiry_hours.unwrap_or(global_job_expiry_hours)
}

/// Expiry check in whole seconds (`created_secs == 0` means unknown creation time and is
/// never expired).
pub fn job_expired_at(created_secs: u64, now_secs: u64, expiry_hours: u32) -> bool {
    if created_secs == 0 {
        return false;
    }
    match expiry_age_secs(expiry_hours) {
        None => false,
        Some(age) => now_secs.saturating_sub(created_secs) >= age,
    }
}

/// Deterministically select terminal jobs to purge.  `terminal` is `(job_id, created_secs)`
/// for finished (Complete/Failed) jobs; entries with `created_secs == 0` are ineligible.
/// Expired jobs are selected oldest-first, then (for `OldestFirst` while the reported disk
/// state is Critical) the oldest remaining terminal jobs fill the remaining batch budget.
/// Returns the bounded selection in purge order.
pub fn select_cleanup_jobs(
    terminal: &[(u64, u64)],
    now_secs: u64,
    expiry_hours: u32,
    purge_policy: PurgePolicy,
    critical: bool,
    limit: usize,
) -> Vec<CleanupCandidate> {
    let mut eligible: Vec<(u64, u64)> = terminal.iter().copied().filter(|(_, c)| *c > 0).collect();
    eligible.sort_by_key(|(id, created)| (*created, *id));
    let mut out = Vec::new();
    for (id, created) in &eligible {
        if out.len() >= limit {
            break;
        }
        if job_expired_at(*created, now_secs, expiry_hours) {
            out.push(CleanupCandidate { job_id: *id, created_secs: *created, expired: true });
        }
    }
    if purge_policy == PurgePolicy::OldestFirst && critical {
        for (id, created) in &eligible {
            if out.len() >= limit {
                break;
            }
            if !job_expired_at(*created, now_secs, expiry_hours) {
                out.push(CleanupCandidate { job_id: *id, created_secs: *created, expired: false });
            }
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveStore {
    pub name: String,
    pub location: String,
    /// Optional alias; when present the documented recycling rule requires both paths UNC.
    pub alias: String,
    pub enabled: bool,
    pub policy: StorePolicy,
}

impl LiveStore {
    pub fn new(name: &str, location: &str) -> Self {
        Self {
            name: name.to_string(),
            location: location.to_string(),
            alias: String::new(),
            enabled: true,
            policy: StorePolicy::default(),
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
            "policy": self.policy.to_json(),
        })
    }

    /// Parse a complete persisted Live Store (snapshot form).
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or_else(|| "live store must be a JSON object".to_string())?;
        let read_str = |key: &str, required: bool| -> Result<String, String> {
            match o.get(key) {
                Some(Value::String(s)) => Ok(s.trim().to_string()),
                None if !required => Ok(String::new()),
                _ => Err(format!("live store {key} must be a string")),
            }
        };
        let mut store = LiveStore::new(&read_str("name", true)?, &read_str("location", true)?);
        store.alias = read_str("alias", false)?;
        store.enabled = match o.get("enabled") {
            None | Some(Value::Null) => true,
            Some(Value::Bool(b)) => *b,
            _ => return Err("live store enabled must be a boolean".into()),
        };
        if let Some(p) = o.get("policy") {
            if !p.is_null() {
                store.policy.apply_patch(p)?;
            }
        }
        validate_live_store(&store)?;
        Ok(store)
    }

    /// Apply a partial Live Store update body.  The name is immutable (a mismatch is an
    /// error); `location`, `alias`, `enabled` and `policy` may be changed.
    pub fn apply_patch(base: &LiveStore, v: &Value) -> Result<LiveStore, String> {
        let o = v.as_object().ok_or_else(|| "store update must be a JSON object".to_string())?;
        let mut next = base.clone();
        let mut touched = false;
        for (key, value) in o {
            match key.as_str() {
                "name" => {
                    let s = value.as_str().ok_or_else(|| "store name must be a string".to_string())?;
                    if s.trim() != base.name {
                        return Err("store name cannot be changed".into());
                    }
                }
                "location" => {
                    let s = value.as_str().ok_or_else(|| "store location must be a string".to_string())?;
                    next.location = s.trim().to_string();
                    touched = true;
                }
                "alias" => {
                    next.alias = match value {
                        Value::Null => String::new(),
                        Value::String(s) => s.trim().to_string(),
                        _ => return Err("store alias must be a string".into()),
                    };
                    touched = true;
                }
                "enabled" => {
                    next.enabled = value.as_bool().ok_or_else(|| "store enabled must be a boolean".to_string())?;
                    touched = true;
                }
                "policy" => {
                    next.policy.apply_patch(value)?;
                    touched = true;
                }
                other => return Err(format!("unknown store field '{other}'")),
            }
        }
        if !touched {
            return Err("store update must set at least one of location, alias, enabled, policy".into());
        }
        validate_live_store(&next)?;
        Ok(next)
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

    #[test]
    fn store_policy_patch_is_validated_and_atomic() {
        let mut p = StorePolicy::default();
        assert_eq!(p.job_expiry_hours, None);
        assert!(!p.auto_cleanup);
        assert_eq!(p.cleanup_batch_limit, DEFAULT_CLEANUP_BATCH_LIMIT);
        assert_eq!(p.purge_policy, PurgePolicy::ExpiredOnly);
        p.apply_patch(&json!({"job_expiry_hours": 12, "auto_cleanup": true, "cleanup_batch_limit": 25, "purge_policy": "OldestFirst"})).unwrap();
        assert_eq!(p.job_expiry_hours, Some(12));
        assert!(p.auto_cleanup);
        assert_eq!(p.cleanup_batch_limit, 25);
        assert_eq!(p.purge_policy, PurgePolicy::OldestFirst);
        assert_eq!(effective_expiry_hours(&p, 48), 12);
        p.apply_patch(&json!({"job_expiry_hours": null})).unwrap();
        assert_eq!(p.job_expiry_hours, None);
        assert_eq!(effective_expiry_hours(&p, 48), 48);
        p.apply_patch(&json!({"job_expiry_hours": 0})).unwrap();
        assert_eq!(effective_expiry_hours(&p, 48), 0);
        // invalid patch must leave the policy untouched
        let before = p.clone();
        for bad in [
            json!([]),
            json!({"cleanup_batch_limit": 0}),
            json!({"cleanup_batch_limit": MAX_CLEANUP_BATCH_LIMIT + 1}),
            json!({"job_expiry_hours": MAX_STORE_EXPIRY_HOURS + 1}),
            json!({"job_expiry_hours": -1}),
            json!({"job_expiry_hours": "24"}),
            json!({"auto_cleanup": "yes"}),
            json!({"purge_policy": "Newest"}),
            json!({"purge_policy": 1}),
            json!({"unknown": true}),
            json!({"auto_cleanup": true, "cleanup_batch_limit": 0}),
        ] {
            assert!(p.apply_patch(&bad).is_err(), "{bad} must be rejected");
            assert_eq!(p, before, "failed patch {bad} must be atomic");
        }
        // round-trip through LiveStore JSON
        let mut store = LiveStore::new("Archive", "\\\\srv\\share").with_alias("\\\\srv\\alias");
        store.policy = StorePolicy { job_expiry_hours: Some(6), auto_cleanup: true, cleanup_batch_limit: 10, purge_policy: PurgePolicy::OldestFirst };
        let round = LiveStore::from_json(&store.to_json()).unwrap();
        assert_eq!(round, store);
        let patched = LiveStore::apply_patch(&store, &json!({"enabled": false, "policy": {"job_expiry_hours": 3}})).unwrap();
        assert!(!patched.enabled);
        assert_eq!(patched.policy.job_expiry_hours, Some(3));
        assert_eq!(patched.policy.purge_policy, PurgePolicy::OldestFirst);
        for bad in [
            json!({"name": "Other"}),
            json!({"location": "D:\\media"}),
            json!({}),
            json!({"bogus": 1}),
            json!({"enabled": "no"}),
            json!({"policy": {"cleanup_batch_limit": 5000}}),
            json!({"alias": "D:\\alias"}),
        ] {
            assert!(LiveStore::apply_patch(&store, &bad).is_err(), "{bad} must be rejected");
        }
        assert_eq!(store.enabled, true);
        assert_eq!(store.policy, StorePolicy { job_expiry_hours: Some(6), auto_cleanup: true, cleanup_batch_limit: 10, purge_policy: PurgePolicy::OldestFirst });
    }

    #[test]
    fn expiry_and_cleanup_selection_rules() {
        // 24h expiry; created_secs 0 is unknown and never expires
        assert_eq!(expiry_age_secs(0), None);
        assert_eq!(expiry_age_secs(24), Some(86_400));
        assert!(!job_expired_at(0, 10_000_000, 24));
        assert!(!job_expired_at(1_000, 1_000 + 86_399, 24));
        assert!(job_expired_at(1_000, 1_000 + 86_400, 24));
        assert!(!job_expired_at(1_000, 9_999_999, 0)); // 0 disables expiry

        let now = 100_000u64;
        let hour = 3_600u64;
        // terminal jobs: (id, created) - id1 expired, id2 old not expired, id3 recent, id4 unknown (0)
        let terminal = vec![(1, now - 25 * hour), (2, now - 10 * hour), (3, now - 1 * hour), (4, 0)];
        // ExpiredOnly at 24h: only id1
        let got = select_cleanup_jobs(&terminal, now, 24, PurgePolicy::ExpiredOnly, true, 100);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].job_id, 1);
        assert!(got[0].expired);
        // ExpiredOnly ignores critical pressure
        let got = select_cleanup_jobs(&terminal, now, 24, PurgePolicy::ExpiredOnly, false, 100);
        assert_eq!(got.len(), 1);
        // OldestFirst under Critical: expired first (id1), then oldest remaining non-expired (id2, id3), id4 unknown ineligible
        let got = select_cleanup_jobs(&terminal, now, 24, PurgePolicy::OldestFirst, true, 100);
        let ids: Vec<u64> = got.iter().map(|c| c.job_id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
        assert_eq!(got.iter().map(|c| c.expired).collect::<Vec<_>>(), vec![true, false, false]);
        // OldestFirst without Critical behaves like ExpiredOnly
        let got = select_cleanup_jobs(&terminal, now, 24, PurgePolicy::OldestFirst, false, 100);
        assert_eq!(got.len(), 1);
        // batch limit bounds the selection (expired first, then pressure)
        let got = select_cleanup_jobs(&terminal, now, 24, PurgePolicy::OldestFirst, true, 2);
        assert_eq!(got.iter().map(|c| c.job_id).collect::<Vec<_>>(), vec![1, 2]);
        assert!(select_cleanup_jobs(&terminal, now, 24, PurgePolicy::OldestFirst, true, 1).iter().all(|c| c.job_id == 1));
        // critical pressure still refuses unknown creation times
        let got = select_cleanup_jobs(&[(9, 0)], now, 24, PurgePolicy::OldestFirst, true, 10);
        assert!(got.is_empty());
        // expiry disabled -> no expired selection, but OldestFirst critical pressure still works
        let got = select_cleanup_jobs(&terminal, now, 0, PurgePolicy::ExpiredOnly, true, 100);
        assert!(got.is_empty());
        let got = select_cleanup_jobs(&terminal, now, 0, PurgePolicy::OldestFirst, true, 100);
        assert_eq!(got.iter().map(|c| c.job_id).collect::<Vec<_>>(), vec![1, 2, 3]);
        // ties in creation time break by job id ascending
        let got = select_cleanup_jobs(&[(7, now - 25 * hour), (3, now - 25 * hour)], now, 24, PurgePolicy::ExpiredOnly, false, 10);
        assert_eq!(got.iter().map(|c| c.job_id).collect::<Vec<_>>(), vec![3, 7]);
    }

    #[test]
    fn cleanup_stats_roundtrip_and_bounds() {
        let run = CleanupRun {
            at_secs: 1234, mode: "manual".into(), purged: 2, expired_purged: 1, pressure_purged: 1,
            remaining_terminal: 5, batch_limit: 10, disk_state: "Critical".into(),
        };
        let stats = StoreCleanupStats {
            total_runs: 1, total_purged: 2, last_cleanup_secs: Some(1234), last_purged_jobs: 2,
            history: vec![run.clone()],
        };
        assert_eq!(StoreCleanupStats::from_json(&stats.to_json()).unwrap(), stats);
        let mut too_many = stats.clone();
        for _ in 0..MAX_CLEANUP_HISTORY { too_many.history.push(run.clone()); }
        assert!(StoreCleanupStats::from_json(&too_many.to_json()).is_err());
        let mut bad = run.to_json();
        bad["batch_limit"] = json!(0);
        assert!(CleanupRun::from_json(&bad).is_err());
        assert!(StoreCleanupStats::from_json(&json!({"total_runs": "x", "total_purged": 0})).is_err());
    }
}
