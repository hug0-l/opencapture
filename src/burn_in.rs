//! Time Code Burn-in rendering through ffmpeg's `drawtext` filter.
//!
//! Settings come from the workflow's Time Code Burn-in panel (`BurnInSettings`). Rendering
//! requires a local media input and an ffmpeg build with `drawtext`; when no TrueType font
//! is available the caller receives a clear "burn-in unavailable" error so tape capture can
//! skip rendering while keeping the metadata plan.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

use crate::spec::BurnInSettings;

/// ffmpeg executable (overridable with `FFMPEG_BIN`, matching the rest of the console).
pub fn ffmpeg_bin() -> String {
    std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".to_string())
}

fn preferred_font_paths() -> Vec<PathBuf> {
    let mut v = Vec::new();
    #[cfg(windows)]
    {
        let root = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let fonts = root.join("Fonts");
        for name in ["arial.ttf", "segoeui.ttf", "consola.ttf", "calibri.ttf", "verdana.ttf"] {
            v.push(fonts.join(name));
        }
    }
    #[cfg(not(windows))]
    {
        for p in [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/dejavu/DejaVuSans.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/System/Library/Fonts/Helvetica.ttc",
        ] {
            v.push(PathBuf::from(p));
        }
    }
    v
}

fn font_search_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    #[cfg(windows)]
    {
        let root = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        v.push(root.join("Fonts"));
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            v.push(PathBuf::from(local).join(r"Microsoft\Windows\Fonts"));
        }
    }
    #[cfg(not(windows))]
    {
        for p in [
            "/usr/share/fonts",
            "/usr/local/share/fonts",
            "/Library/Fonts",
            "/System/Library/Fonts",
            "/System/Library/Fonts/Supplemental",
        ] {
            v.push(PathBuf::from(p));
        }
        if let Some(home) = std::env::var_os("HOME") {
            v.push(PathBuf::from(home).join(".fonts"));
            v.push(PathBuf::from(home).join(".local/share/fonts"));
        }
    }
    v
}

/// Detect a drawtext-capable font: an explicit `OC_CAPTURE_BURN_IN_FONT` override, then
/// well-known system fonts, then any `.ttf`/`.otf`/`.ttc` found in the font directories.
/// The boolean reports whether the result came from the scanned fallback.
pub fn detect_font(override_path: Option<&Path>, preferred: &[PathBuf], dirs: &[PathBuf]) -> Option<(PathBuf, bool)> {
    if let Some(p) = override_path {
        if p.is_file() {
            return Some((p.to_path_buf(), false));
        }
    }
    for p in preferred {
        if p.is_file() {
            return Some((p.clone(), false));
        }
    }
    let mut found: Vec<PathBuf> = Vec::new();
    fn scan_dir(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_file() {
                let is_font = path.extension().and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf") || e.eq_ignore_ascii_case("ttc"))
                    .unwrap_or(false);
                if is_font {
                    found.push(path);
                }
            } else if depth > 0 && path.is_dir() {
                scan_dir(&path, depth - 1, found);
            }
        }
    }
    for dir in dirs {
        scan_dir(dir, 2, &mut found);
    }
    found.sort();
    found.into_iter().next().map(|p| (p, true))
}

/// Find a system font for burn-in rendering; returns `(path, used_scanned_fallback)`.
pub fn find_burn_in_font_detailed() -> Option<(PathBuf, bool)> {
    let env_path = std::env::var_os("OC_CAPTURE_BURN_IN_FONT").map(PathBuf::from);
    detect_font(env_path.as_deref(), &preferred_font_paths(), &font_search_dirs())
}

/// Find a system font path for burn-in rendering.
pub fn find_burn_in_font() -> Option<PathBuf> {
    find_burn_in_font_detailed().map(|(p, _)| p)
}

fn escape_drawtext(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ':' => out.push_str("\\:"),
            '\'' => out.push_str("\\'"),
            '%' => out.push_str("\\%"),
            ',' => out.push_str("\\,"),
            ';' => out.push_str("\\;"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            _ => out.push(ch),
        }
    }
    out
}

fn ffmpeg_color(raw: &str) -> String {
    let t = raw.trim();
    if let Some(hex) = t.strip_prefix('#') {
        format!("0x{}", hex.to_ascii_lowercase())
    } else {
        t.to_ascii_lowercase()
    }
}

/// Build the ffmpeg `drawtext` video filter for the configured Burn-in panel settings.
/// `x_position`/`y_position` are top-left text coordinates; `transparency` 1 is opaque and 0
/// fully transparent and scales both the text and its background box alpha.
pub fn drawtext_filter(settings: &BurnInSettings, text: &str, font_path: &Path) -> Result<String, String> {
    if text.is_empty() {
        return Err("burn-in timecode text is required".into());
    }
    if text.chars().count() > 512 || text.chars().any(|c| c.is_control()) {
        return Err("burn-in timecode text must be at most 512 characters without control characters".into());
    }
    let alpha = (settings.transparency_pct as f64 / 100.0).clamp(0.0, 1.0);
    let font = font_path.to_string_lossy().replace('\\', "/");
    let font_esc = escape_drawtext(&font);
    let text_esc = escape_drawtext(text);
    let fg = format!("{}@{alpha:.3}", ffmpeg_color(&settings.text_color));
    let bg = format!("{}@{alpha:.3}", ffmpeg_color(&settings.background_color));
    Ok(format!(
        "drawtext=fontfile='{font_esc}':text='{text_esc}':expansion=none:fontsize={}:fontcolor={}:x={}:y={}:box=1:boxcolor={}:boxborderw=6",
        settings.font_size, fg, settings.x_position, settings.y_position, bg
    ))
}

/// Whether the configured ffmpeg has the `drawtext` filter compiled in.
pub fn ffmpeg_has_drawtext() -> Result<bool, String> {
    let out = Command::new(ffmpeg_bin())
        .args(["-hide_banner", "-filters"])
        .output()
        .map_err(|e| format!("burn-in unavailable: could not run ffmpeg: {e}"))?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(combined.lines().any(|line| line.split_whitespace().any(|tok| tok == "drawtext")))
}

/// Metadata plan describing configured burn-in when no media input is rendered.
pub fn plan_json(settings: &BurnInSettings, applied: bool, reason: &str) -> Value {
    let font = find_burn_in_font();
    json!({
        "enable": settings.enable,
        "applied": applied,
        "reason": reason,
        "font_available": font.is_some(),
        "font": font.map(|p| p.display().to_string()),
        "settings": settings.to_json(),
    })
}

fn output_codec_args(ext: &str) -> Vec<&'static str> {
    match ext {
        "ts" | "m2ts" | "mts" => vec!["-c:v", "mpeg2video", "-b:v", "4M", "-c:a", "mp2", "-f", "mpegts"],
        "mp4" | "m4v" | "mov" => vec![
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart",
        ],
        "mkv" => vec![
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "128k",
        ],
        _ => vec![
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "128k",
        ],
    }
}

/// Render `text` over `input` into `output` with the configured burn-in settings.
///
/// Returns a JSON report on success and a clear `burn-in unavailable: ...` error when the
/// font or `drawtext` filter is missing, allowing capture flows to skip burn-in.
pub fn render_timecode_burn_in(
    input: &Path,
    output: &Path,
    settings: &BurnInSettings,
    text: &str,
    duration_secs: Option<f64>,
) -> Result<Value, String> {
    if !settings.enable {
        return Err("burn-in is disabled (enable must be true)".into());
    }
    let in_meta = std::fs::metadata(input)
        .map_err(|_| format!("burn-in input media not found: {}", input.display()))?;
    if !in_meta.is_file() || in_meta.len() == 0 {
        return Err(format!("burn-in input media is not a non-empty file: {}", input.display()));
    }
    if input == output {
        return Err("burn-in output must differ from the input media path".into());
    }
    if let Some(d) = duration_secs {
        if !d.is_finite() || !(0.1..=86_400.0).contains(&d) {
            return Err("duration_secs must be between 0.1 and 86400".into());
        }
    }
    let (font, font_fallback) = find_burn_in_font_detailed()
        .ok_or_else(|| "burn-in unavailable: no TrueType/OpenType font found for drawtext; burn-in skipped".to_string())?;
    if !ffmpeg_has_drawtext()? {
        return Err("burn-in unavailable: ffmpeg build has no drawtext filter; burn-in skipped".into());
    }
    let filter = drawtext_filter(settings, text, &font)?;
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create burn-in output directory {}: {e}", parent.display()))?;
        }
    }
    let ext = output.extension().and_then(|e| e.to_str()).unwrap_or("mp4").to_ascii_lowercase();
    let mut cmd = Command::new(ffmpeg_bin());
    cmd.args(["-hide_banner", "-loglevel", "error", "-y"]);
    if let Some(d) = duration_secs {
        cmd.arg("-t").arg(format!("{d}"));
    }
    cmd.arg("-i").arg(input);
    cmd.arg("-map").arg("0:v:0").arg("-map").arg("0:a:0?");
    cmd.arg("-vf").arg(&filter);
    cmd.args(output_codec_args(&ext));
    cmd.arg(output);
    let out = cmd.output().map_err(|e| format!("burn-in unavailable: could not run ffmpeg: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = err.trim().chars().take(600).collect::<String>();
        if msg.contains("No such filter") || msg.contains("Filter not found") {
            return Err(format!("burn-in unavailable: ffmpeg drawtext filter failed: {msg}"));
        }
        return Err(format!("burn-in render failed: {msg}"));
    }
    let size = std::fs::metadata(output).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        return Err("burn-in render failed: ffmpeg produced an empty output".into());
    }
    Ok(json!({
        "ok": true,
        "applied": true,
        "input": input.display().to_string(),
        "output": output.display().to_string(),
        "text": text,
        "font": font.display().to_string(),
        "font_fallback": font_fallback,
        "filter": filter,
        "size_bytes": size,
        "duration_secs": duration_secs,
        "burn_in": settings.to_json(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_includes_settings_and_escapes_timecode() {
        let settings = BurnInSettings {
            enable: true,
            x_position: 40,
            y_position: 120,
            font_size: 32,
            text_color: "#FFAA00".into(),
            background_color: "Black".into(),
            transparency_pct: 50,
        };
        let f = drawtext_filter(&settings, "01:00:00:00", Path::new("C:\\Windows\\Fonts\\arial.ttf")).unwrap();
        assert!(f.starts_with("drawtext="), "{f}");
        assert!(f.contains("fontfile='C\\:/Windows/Fonts/arial.ttf'"), "{f}");
        assert!(f.contains("text='01\\:00\\:00\\:00'"), "{f}");
        assert!(f.contains("fontsize=32"), "{f}");
        assert!(f.contains("x=40:y=120"), "{f}");
        assert!(f.contains("fontcolor=0xffaa00@0.500"), "{f}");
        assert!(f.contains("box=1:boxcolor=black@0.500"), "{f}");
        assert!(drawtext_filter(&BurnInSettings::default(), "", Path::new("x.ttf")).is_err());
        assert!(drawtext_filter(&BurnInSettings::default(), "bad\ntext", Path::new("x.ttf")).is_err());
    }

    #[test]
    fn font_detection_prefers_explicit_and_reports_scan_fallback() {
        let dir = std::env::temp_dir().join(format!("oc-burnin-font-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("nested")).unwrap();
        let font = dir.join("nested").join("Fallback.TTF");
        std::fs::write(&font, b"not-a-real-font").unwrap();
        assert!(detect_font(None, &[dir.join("missing.ttf")], &[dir.clone()]).unwrap().1);
        assert_eq!(detect_font(None, &[dir.join("missing.ttf")], &[dir.clone()]).unwrap().0, font);
        // Explicit override exists: reported as a preferred (non-fallback) choice.
        let (p, fb) = detect_font(Some(&font), &[], &[]).unwrap();
        assert_eq!(p, font);
        assert!(!fb);
        assert!(detect_font(Some(&dir.join("nope.ttf")), &[], &[dir.join("empty")]).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
