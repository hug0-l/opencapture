//! Hardware capture/playout bridge to the `avio` crate/binary.
//!
//! Third-party capture hardware (Blackmagic DeckLink, AJA NTV2, DirectShow /
//! Magewell / Elgato) is reached at runtime through `avio capabilities` and
//! `avio record`. When no hardware is present, `avio` always exposes the
//! `virtual` lavfi test source so the capture pipeline still produces real
//! media. Nothing here probes the hardware directly; all detection is delegated
//! to `avio` so both products share one capability report.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

/// Locate the `avio` binary: explicit `AVIO_BIN`, PATH, or a sibling checkout
/// under the user's `Projects/avio/target/{debug,release}` directory.
pub fn avio_bin() -> Option<PathBuf> {
    if let Some(raw) = std::env::var_os("AVIO_BIN") {
        let p = PathBuf::from(raw);
        if p.is_file() {
            return Some(p);
        }
    }
    let exe_name = if cfg!(windows) { "avio.exe" } else { "avio" };
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            let cand = dir.join(exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        roots.push(PathBuf::from(home).join("Projects").join("avio"));
    }
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors().skip(1).take(6) {
            let cand = anc.join("avio");
            if cand.is_dir() {
                roots.push(cand);
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.join("avio"));
        if let Some(parent) = cwd.parent() {
            roots.push(parent.join("avio"));
        }
    }
    for root in roots {
        for profile in ["debug", "release"] {
            let cand = root.join("target").join(profile).join(exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn run_avio(args: &[&str]) -> Result<(String, String, bool), String> {
    let bin = avio_bin().ok_or_else(|| {
        "avio binary not found (set AVIO_BIN, add avio to PATH, or build ../avio)".to_string()
    })?;
    let out = Command::new(&bin)
        .args(args)
        .output()
        .map_err(|e| format!("failed to run {}: {e}", bin.display()))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    Ok((stdout, stderr, out.status.success()))
}

/// Run `avio capabilities` and return the parsed JSON. Never fails: when
/// `avio` is missing or errors, a disabled capability report is returned with
/// `virtual` fallback information so callers can still show a coherent state.
pub fn capabilities() -> Value {
    let bin = avio_bin().map(|p| p.display().to_string());
    match run_avio(&["capabilities"]) {
        Ok((stdout, stderr, ok)) if ok => match serde_json::from_str::<Value>(&stdout) {
            Ok(mut v) => {
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("avio_binary".into(), json!(bin));
                }
                v
            }
            Err(e) => json!({
                "available": false,
                "avio_binary": bin,
                "error": format!("invalid capabilities JSON: {e}"),
                "virtual_fallback": true,
                "stdout": stdout.chars().take(400).collect::<String>(),
            }),
        },
        Ok((_, stderr, _)) => json!({
            "available": false,
            "avio_binary": bin,
            "error": stderr.trim(),
            "virtual_fallback": true,
        }),
        Err(e) => json!({
            "available": false,
            "avio_binary": bin,
            "error": e,
            "virtual_fallback": true,
        }),
    }
}

/// Run `avio devices --json`.
pub fn devices() -> Value {
    match run_avio(&["devices", "--json"]) {
        Ok((stdout, stderr, ok)) if ok => serde_json::from_str::<Value>(&stdout).unwrap_or_else(|e| {
            json!({"error": format!("invalid devices JSON: {e}"), "stderr": stderr})
        }),
        Ok((stdout, stderr, _)) => json!({"error": stderr.trim(), "stdout": stdout.chars().take(400).collect::<String>()}),
        Err(e) => json!({"error": e}),
    }
}

/// Pick the first hardware device advertised by `avio capabilities`, falling
/// back to the always-available `virtual` lavfi test source.
pub fn resolve_auto_device(caps: &Value) -> String {
    let deck = &caps["decklink"];
    if deck["available"].as_bool().unwrap_or(false) {
        if let Some(dev) = deck["devices"].as_array().and_then(|a| a.first()) {
            if let Some(name) = dev["name"].as_str().or_else(|| dev["id"].as_str()) {
                return format!("decklink:{name}");
            }
            return "decklink:0".to_string();
        }
    }
    let aja = &caps["aja"];
    if aja["available"].as_bool().unwrap_or(false) {
        if let Some(dev) = aja["devices"].as_array().and_then(|a| a.first()) {
            if let Some(name) = dev["name"].as_str().or_else(|| dev["id"].as_str()) {
                return format!("aja:{name}");
            }
            return "aja:0".to_string();
        }
    }
    if let Some(dev) = caps["dshow"]["devices"]
        .as_array()
        .and_then(|a| a.iter().find(|d| d["medium"].as_str() == Some("video")))
    {
        if let Some(name) = dev["name"].as_str() {
            return format!("dshow:video={name}");
        }
    }
    "virtual".to_string()
}

/// Record from `device` for `seconds` into `out_dir/out_name` using `avio`.
/// Returns the parsed record JSON (which includes the ffprobe details).
pub fn record(
    device: &str,
    seconds: f64,
    out_dir: &Path,
    out_name: &str,
    width: Option<u32>,
    height: Option<u32>,
    fps: Option<u32>,
) -> Result<Value, String> {
    if out_name.is_empty() || out_name.contains('/') || out_name.contains('\\') || out_name.contains("..") {
        return Err("out must be a plain file name".into());
    }
    if !(0.5..=60.0).contains(&seconds) {
        return Err("seconds must be between 0.5 and 60".into());
    }
    std::fs::create_dir_all(out_dir).map_err(|e| format!("create output dir: {e}"))?;
    let out_path = out_dir.join(out_name);
    let out_str = out_path.to_string_lossy().to_string();
    let secs = format!("{seconds}");
    let mut args: Vec<String> = vec![
        "record".into(),
        "--device".into(),
        device.into(),
        "--seconds".into(),
        secs,
        "--out".into(),
        out_str.clone(),
    ];
    if let Some(w) = width {
        args.push("--width".into());
        args.push(w.to_string());
    }
    if let Some(h) = height {
        args.push("--height".into());
        args.push(h.to_string());
    }
    if let Some(f) = fps {
        args.push("--fps".into());
        args.push(f.to_string());
    }
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (stdout, stderr, ok) = run_avio(&arg_refs)?;
    if !ok {
        return Err(format!(
            "avio record failed for device '{device}': {}",
            if stderr.trim().is_empty() { stdout.trim() } else { stderr.trim() }
        ));
    }
    let mut report: Value = match serde_json::from_str(&stdout) {
        Ok(v) => v,
        Err(e) => return Err(format!("invalid avio record JSON: {e}; stdout={}", stdout.trim())),
    };
    if let Some(obj) = report.as_object_mut() {
        obj.insert("output_path".into(), json!(out_str));
        obj.insert(
            "size_bytes".into(),
            json!(std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0)),
        );
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_auto_prefers_hardware_then_virtual() {
        let empty = json!({"decklink": {"available": false}, "aja": {"available": false}, "dshow": {"devices": []}});
        assert_eq!(resolve_auto_device(&empty), "virtual");
        let dshow = json!({"decklink": {"available": false}, "aja": {"available": false}, "dshow": {"devices": [{"medium": "audio", "name": "Mic"}, {"medium": "video", "name": "Cam"}]}});
        assert_eq!(resolve_auto_device(&dshow), "dshow:video=Cam");
        let deck = json!({"decklink": {"available": true, "devices": [{"name": "DeckLink Duo (1)"}]}, "aja": {"available": false}, "dshow": {"devices": []}});
        assert_eq!(resolve_auto_device(&deck), "decklink:DeckLink Duo (1)");
    }

    #[test]
    fn record_rejects_bad_inputs_before_spawning() {
        let dir = std::env::temp_dir();
        assert!(record("virtual", 0.1, &dir, "x.ts", None, None, None).is_err());
        assert!(record("virtual", 1.0, &dir, "../x.ts", None, None, None).is_err());
        assert!(record("virtual", 1.0, &dir, "a\\b.ts", None, None, None).is_err());
    }
}
