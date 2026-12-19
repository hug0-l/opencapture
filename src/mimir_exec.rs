//! Real Mimir segment writer: ffmpeg segment muxer for `highres.%06d.ts` plus
//! one thumbnail per second as `live.%05d.jpg` (320x180, JPEG q≈85).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

fn ffmpeg() -> String {
    std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".to_string())
}

/// Cut `source_file` into fixed-length MPEG-TS segments and thumbnail JPEGs.
pub fn record_mimir(source_file: &Path, out_dir: &Path, base_name: &str) -> Result<Value, String> {
    if !source_file.is_file() {
        return Err(format!("source not found: {}", source_file.display()));
    }
    std::fs::create_dir_all(out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;
    let pattern = out_dir.join(format!("{base_name}.%06d.ts"));
    let seg = Command::new(ffmpeg())
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(source_file)
        .args(["-map", "0:v:0", "-map", "0:a?", "-c", "copy", "-f", "segment", "-segment_time", "2", "-reset_timestamps", "1"])
        .arg(&pattern)
        .output()
        .map_err(|e| format!("run ffmpeg segment: {e}"))?;
    if !seg.status.success() {
        return Err(format!("ffmpeg segment failed: {}", String::from_utf8_lossy(&seg.stderr).trim()));
    }
    let thumb_pattern = out_dir.join("live.%05d.jpg");
    let thumb = Command::new(ffmpeg())
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(source_file)
        .args(["-vf", "fps=1,scale=320:180", "-q:v", "3"])
        .arg(&thumb_pattern)
        .output()
        .map_err(|e| format!("run ffmpeg thumbnails: {e}"))?;
    if !thumb.status.success() {
        return Err(format!("ffmpeg thumbnails failed: {}", String::from_utf8_lossy(&thumb.stderr).trim()));
    }
    let mut segments: Vec<String> = Vec::new();
    let mut thumbnails: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(out_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(&format!("{base_name}.")) && name.ends_with(".ts") {
                segments.push(name);
            } else if name.starts_with("live.") && name.ends_with(".jpg") {
                thumbnails.push(name);
            }
        }
    }
    segments.sort();
    thumbnails.sort();
    if segments.is_empty() {
        return Err("ffmpeg produced no Mimir segments".into());
    }
    Ok(json!({
        "ok": true,
        "base_name": base_name,
        "out_dir": out_dir.display().to_string(),
        "segments": segments,
        "thumbnails": thumbnails,
    }))
}

/// Convenience wrapper returning only the paths written (for callers that just
/// need the file list).
pub fn record_mimir_paths(source_file: &Path, out_dir: &Path, base_name: &str) -> Result<Vec<PathBuf>, String> {
    let report = record_mimir(source_file, out_dir, base_name)?;
    let mut out = Vec::new();
    for key in ["segments", "thumbnails"] {
        if let Some(arr) = report[key].as_array() {
            for name in arr {
                if let Some(name) = name.as_str() {
                    out.push(out_dir.join(name));
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_real_segments_and_thumbnails() {
        let tmp = std::env::temp_dir().join(format!("oc-mimir-exec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let src = tmp.join("source.ts");
        let status = Command::new(ffmpeg())
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25:duration=4", "-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=48000:duration=4", "-c:v", "mpeg2video", "-c:a", "mp2", "-f", "mpegts"])
            .arg(&src)
            .status()
            .expect("ffmpeg available");
        assert!(status.success());
        let out_dir = tmp.join("out");
        let report = record_mimir(&src, &out_dir, "highres").unwrap();
        let segs = report["segments"].as_array().unwrap();
        let thumbs = report["thumbnails"].as_array().unwrap();
        assert!(segs.len() >= 2, "{segs:?}");
        let first_seg = segs[0].as_str().unwrap();
        let first_thumb = thumbs[0].as_str().unwrap();
        assert!(first_seg.starts_with("highres.") && first_seg.ends_with(".ts"), "{segs:?}");
        assert!(!thumbs.is_empty());
        assert!(first_thumb.starts_with("live.") && first_thumb.ends_with(".jpg"), "{thumbs:?}");
        assert!(out_dir.join(first_seg).metadata().unwrap().len() > 1000);
        assert!(out_dir.join(first_thumb).metadata().unwrap().len() > 500);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rejects_missing_source() {
        assert!(record_mimir(Path::new("no-such-source.ts"), Path::new("unused"), "highres").is_err());
    }
}
