//! Persisted OpenCapture console settings (engine state; `GET/POST /api/settings`).
//!
//! `live_stream_url` points at the managed OpenCapture Stream web app (documented
//! default port 8089, cleanroom-spec/30 §4); the disk thresholds reuse the
//! documented Live Store values (warn 90%, critical 98%, job expiry 24 h).
use serde_json::{json, Map, Value};

use crate::storage;

/// Default streaming service web-app URL (documented port 8089).
pub const DEFAULT_LIVE_STREAM_URL: &str = "http://localhost:8089/";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub live_stream_url: String,
    pub warn_pct: u8,
    pub critical_pct: u8,
    pub job_expiry_hours: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            live_stream_url: DEFAULT_LIVE_STREAM_URL.to_string(),
            warn_pct: storage::DEFAULT_WARN_PCT,
            critical_pct: storage::DEFAULT_CRITICAL_PCT,
            job_expiry_hours: storage::DEFAULT_JOB_EXPIRY_HOURS,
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
    /// flat (`warn_pct`, `critical_pct`, `job_expiry_hours`) or inside `thresholds`.
    /// Validation is atomic: on error the settings are left unchanged.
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
}
