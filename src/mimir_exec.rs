//! Real Mimir segment writer: ffmpeg segment muxer for `highres.%06d.ts` and the
//! scaled/transcoded proxy `webproxy.%06d.ts` (640x360 H.264/AAC) plus one
//! thumbnail per second as `live.%05d.jpg` (320x180, JPEG q≈85).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

fn ffmpeg() -> String {
    std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".to_string())
}

/// Proxy rendition geometry/settings (webproxy segments are 640x360 H.264/AAC).
pub const WEBPROXY_WIDTH: u32 = 640;
pub const WEBPROXY_HEIGHT: u32 = 360;
pub const WEBPROXY_SEGMENT_SECS: u32 = 2;

/// Cut `source_file` into fixed-length highres MPEG-TS segments, scaled/transcoded
/// webproxy MPEG-TS segments and thumbnail JPEGs (one per second).
pub fn record_mimir(source_file: &Path, out_dir: &Path, base_name: &str) -> Result<Value, String> {
    let opts = crate::hwaccel::EncodeOptions {
        codec: Some("h264".into()),
        ..Default::default()
    };
    record_mimir_with_options(source_file, out_dir, base_name, &opts)
}

/// Same as [`record_mimir`] with an explicit encode policy for the webproxy
/// rendition (hardware preference, forced GPU, thread caps, low priority).
pub fn record_mimir_with_options(
    source_file: &Path,
    out_dir: &Path,
    base_name: &str,
    opts: &crate::hwaccel::EncodeOptions,
) -> Result<Value, String> {
    if !source_file.is_file() {
        return Err(format!("source not found: {}", source_file.display()));
    }
    let base_name = base_name.trim();
    if base_name.is_empty() {
        return Err("base_name must not be empty".into());
    }
    if base_name.eq_ignore_ascii_case("webproxy") {
        return Err("base_name 'webproxy' is reserved for the proxy segments".into());
    }
    std::fs::create_dir_all(out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;
    // 1) highres segments: stream copy into 2 s MPEG-TS parts.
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
    // 2) webproxy segments: scaled/transcoded 640x360 H.264 + AAC, aligned on 2 s GOPs.
    let proxy_pattern = out_dir.join("webproxy.%06d.ts");
    let codec = crate::hwaccel::requested_codec(opts).unwrap_or_else(|| "h264".into());
    let (mut encoder, mut hardware, mut vendor) = crate::hwaccel::resolve_encoder(&codec, opts)?;
    let _slot = crate::hwaccel::acquire_job(&encoder, opts.threads, None)?;
    let run_proxy = |encoder: &str, hardware: bool| -> Result<(), String> {
        let mut cmd = Command::new(ffmpeg());
        cmd.args(["-hide_banner", "-loglevel", "error", "-y"]);
        for arg in opts.global_args() {
            cmd.arg(arg);
        }
        cmd.arg("-i").arg(source_file);
        cmd.args([
            "-map", "0:v:0", "-map", "0:a?",
            "-vf", "scale=640:360:force_original_aspect_ratio=decrease,pad=640:360:(ow-iw)/2:(oh-ih)/2,setsar=1",
            "-c:v", encoder,
        ]);
        if hardware {
            for arg in opts.encoder_args(encoder)? {
                cmd.arg(arg);
            }
        }
        if !hardware && (encoder == "libx264" || encoder == "libx265") {
            cmd.args(["-preset", "veryfast", "-crf", "28", "-pix_fmt", "yuv420p"]);
        }
        if let Some(bitrate) = &opts.bitrate {
            cmd.args(["-b:v", bitrate, "-maxrate", bitrate, "-bufsize", bitrate]);
        }
        if hardware {
            // Hardware encoders may not honour expression-based forced keyframes;
            // pin a 2 s GOP at the 25 fps Mimir cadence so segmenting matches.
            cmd.args(["-g", "50", "-keyint_min", "50"]);
        }
        cmd.args([
            "-force_key_frames", "expr:gte(t,n_forced*2)",
            "-c:a", "aac", "-b:a", "64k", "-ac", "2",
            "-f", "segment", "-segment_time", "2", "-reset_timestamps", "1",
            "-threads", &opts.threads.max(1).to_string(),
        ]);
        cmd.arg(&proxy_pattern);
        crate::hwaccel::apply_low_priority(&mut cmd, opts.low_priority);
        let proxy = cmd
            .output()
            .map_err(|e| format!("run ffmpeg webproxy: {e}"))?;
        if !proxy.status.success() {
            return Err(format!("ffmpeg webproxy failed: {}", String::from_utf8_lossy(&proxy.stderr).trim()));
        }
        Ok(())
    };
    if let Err(first_err) = run_proxy(&encoder, hardware) {
        if hardware && !opts.force_gpu {
            encoder = crate::hwaccel::cpu_encoder(&codec).to_string();
            hardware = false;
            vendor = "cpu".into();
            run_proxy(&encoder, hardware)?;
        } else {
            return Err(first_err);
        }
    }
    // 3) thumbnails: one JPEG per second, 320x180.
    let thumb_pattern = out_dir.join("live.%05d.jpg");
    let thumb = Command::new(ffmpeg())
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(source_file)
        .args(["-vf", "fps=1,scale=320:180", "-q:v", "3", "-start_number", "0"])
        .arg(&thumb_pattern)
        .output()
        .map_err(|e| format!("run ffmpeg thumbnails: {e}"))?;
    if !thumb.status.success() {
        return Err(format!("ffmpeg thumbnails failed: {}", String::from_utf8_lossy(&thumb.stderr).trim()));
    }
    let mut segments: Vec<String> = Vec::new();
    let mut webproxy: Vec<String> = Vec::new();
    let mut thumbnails: Vec<String> = Vec::new();
    let base_prefix = format!("{base_name}.");
    if let Ok(entries) = std::fs::read_dir(out_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("live.") && name.ends_with(".jpg") {
                thumbnails.push(name);
            } else if name.starts_with("webproxy.") && name.ends_with(".ts") {
                webproxy.push(name);
            } else if name.starts_with(&base_prefix) && name.ends_with(".ts") {
                segments.push(name);
            }
        }
    }
    segments.sort();
    webproxy.sort();
    thumbnails.sort();
    if segments.is_empty() {
        return Err("ffmpeg produced no Mimir segments".into());
    }
    if webproxy.is_empty() {
        return Err("ffmpeg produced no Mimir webproxy segments".into());
    }
    Ok(json!({
        "ok": true,
        "base_name": base_name,
        "out_dir": out_dir.display().to_string(),
        "segments": segments,
        "webproxy_segments": webproxy,
        "thumbnails": thumbnails,
        "webproxy": {"width": WEBPROXY_WIDTH, "height": WEBPROXY_HEIGHT, "segment_secs": WEBPROXY_SEGMENT_SECS},
        "codec": codec,
        "encoder": encoder,
        "vendor": vendor,
        "hardware": hardware,
        "force_gpu": opts.force_gpu,
        "threads": opts.threads,
        "filter_threads": opts.filter_threads,
        "low_priority": opts.low_priority,
        "prefer": opts.prefer,
        "device": opts.device,
    }))
}

/// Convenience wrapper returning only the paths written (for callers that just
/// need the file list).
pub fn record_mimir_paths(source_file: &Path, out_dir: &Path, base_name: &str) -> Result<Vec<PathBuf>, String> {
    let report = record_mimir(source_file, out_dir, base_name)?;
    let mut out = Vec::new();
    for key in ["segments", "webproxy_segments", "thumbnails"] {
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
        let proxies = report["webproxy_segments"].as_array().unwrap();
        let thumbs = report["thumbnails"].as_array().unwrap();
        assert!(segs.len() >= 2, "{segs:?}");
        let first_seg = segs[0].as_str().unwrap();
        let first_proxy = proxies[0].as_str().unwrap();
        let first_thumb = thumbs[0].as_str().unwrap();
        assert!(first_seg.starts_with("highres.") && first_seg.ends_with(".ts"), "{segs:?}");
        assert!(!proxies.is_empty(), "webproxy segments must be produced");
        let first_proxy_bytes = out_dir.join(first_proxy).metadata().unwrap().len();
        assert!(first_proxy.starts_with("webproxy.") && first_proxy.ends_with(".ts"), "{proxies:?}");
        assert!(first_proxy_bytes > 500, "webproxy segment too small: {first_proxy_bytes}");
        assert!(!thumbs.is_empty());
        assert!(first_thumb.starts_with("live.") && first_thumb.ends_with(".jpg"), "{thumbs:?}");
        assert!(out_dir.join(first_seg).metadata().unwrap().len() > 1000);
        assert!(out_dir.join(first_thumb).metadata().unwrap().len() > 500);
        // Webproxy segments are MPEG-TS (0x47 sync byte) and distinct from the highres copy.
        let proxy_head = std::fs::read(out_dir.join(first_proxy)).unwrap();
        assert_eq!(proxy_head.first(), Some(&0x47u8));
        let proxy_set: Vec<&str> = proxies.iter().filter_map(Value::as_str).collect();
        assert!(!proxy_set.contains(&first_seg));
        let paths = record_mimir_paths(&src, &out_dir.join("paths"), "highres").unwrap();
        assert!(paths.iter().any(|p| p.file_name().unwrap().to_string_lossy().starts_with("webproxy.")));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rejects_missing_source() {
        assert!(record_mimir(Path::new("no-such-source.ts"), Path::new("unused"), "highres").is_err());
    }
}
