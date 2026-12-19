//! Real network/file capture ingest via ffmpeg: records a stream or local file
//! into a local MPEG-TS (or container) file for a bounded duration.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

fn ffmpeg() -> String {
    std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".to_string())
}

/// Record `input` for `seconds` into `out`.
///
/// `input` may be a local path, an `http://`/`rtmp://`/`srt://`/`udp://` URL, or
/// a `lavfi:<filtergraph>` specification. When `copy` is true the source streams
/// are copied without re-encoding (must already be MPEG-TS compatible); otherwise
/// they are transcoded to MPEG-2 video + MP2 audio.
pub fn record_input(input: &str, out: &Path, seconds: f64, copy: bool) -> Result<Value, String> {
    record_input_with_options(input, out, seconds, copy, &crate::hwaccel::EncodeOptions::default())
}

/// Record a bounded capture with optional hardware-accelerated encode policy.
/// `opts.codec` (`h264`/`hevc`/`av1`) selects a real encoder; when omitted the
/// legacy MPEG-2/MP2 software encode is kept. `force_gpu` fails instead of
/// falling back to CPU when no usable hardware encoder matches.
pub fn record_input_with_options(
    input: &str,
    out: &Path,
    seconds: f64,
    copy: bool,
    opts: &crate::hwaccel::EncodeOptions,
) -> Result<Value, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("input is required".into());
    }
    if !(0.1..=86_400.0).contains(&seconds) {
        return Err("seconds must be between 0.1 and 86400".into());
    }
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
    }
    let codec_choice = if copy {
        None
    } else if let Some(codec) = crate::hwaccel::requested_codec(opts) {
        Some((codec.clone(), crate::hwaccel::resolve_encoder(&codec, opts)?))
    } else {
        None
    };
    let capacity_label = if copy {
        "copy".to_string()
    } else if let Some((_, (enc, _, _))) = &codec_choice {
        enc.clone()
    } else {
        "mpeg2video".to_string()
    };
    let _slot = crate::hwaccel::acquire_job(&capacity_label, opts.threads, None)?;
    let build_and_run = |encoder: Option<&str>, hardware: bool| -> Result<(), String> {
        let mut cmd = Command::new(crate::hwaccel::ffmpeg_bin());
        cmd.args(["-hide_banner", "-loglevel", "error", "-y"]);
        for arg in opts.global_args() {
            cmd.arg(arg);
        }
        if let Some(spec) = input.strip_prefix("lavfi:") {
            cmd.args(["-re", "-f", "lavfi", "-i", spec]);
        } else {
            cmd.args(["-re", "-i", input]);
        }
        cmd.arg("-t").arg(format!("{seconds}"));
        if copy {
            cmd.args(["-c", "copy"]);
        } else if let Some(enc) = encoder {
            cmd.args(["-c:v", enc]);
            if hardware {
                for arg in opts.encoder_args(enc)? {
                    cmd.arg(arg);
                }
            }
            cmd.args(["-c:a", "mp2"]);
            if !hardware && (enc == "libx264" || enc == "libx265") {
                cmd.args(["-preset", "veryfast", "-pix_fmt", "yuv420p"]);
            }
            if let Some(bitrate) = &opts.bitrate {
                cmd.args(["-b:v", bitrate, "-maxrate", bitrate, "-bufsize", bitrate]);
            }
        } else {
            cmd.args(["-c:v", "mpeg2video", "-c:a", "mp2"]);
        }
        cmd.args(["-threads", &opts.threads.max(1).to_string()]);
        if out.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("ts")).unwrap_or(true) {
            cmd.args(["-f", "mpegts"]);
        }
        cmd.arg(out);
        crate::hwaccel::apply_low_priority(&mut cmd, opts.low_priority);
        let output = cmd.output().map_err(|e| format!("run ffmpeg: {e}"))?;
        if !output.status.success() {
            return Err(format!("ffmpeg ingest failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
        }
        Ok(())
    };
    let mut used_encoder: Option<String> = None;
    let mut used_hw = false;
    let mut used_vendor = "cpu".to_string();
    match &codec_choice {
        Some((codec, (enc, hw, vendor))) => {
            used_encoder = Some(enc.clone());
            used_hw = *hw;
            used_vendor = vendor.clone();
            if let Err(first_err) = build_and_run(Some(enc), *hw) {
                if *hw && !opts.force_gpu {
                    let cpu = crate::hwaccel::cpu_encoder(codec).to_string();
                    build_and_run(Some(&cpu), false)?;
                    used_encoder = Some(cpu);
                    used_hw = false;
                    used_vendor = "cpu".into();
                } else {
                    return Err(first_err);
                }
            }
        }
        None => build_and_run(None, false)?,
    }
    let size = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        return Err("ffmpeg ingest produced an empty file".into());
    }
    let _ = PathBuf::from(out);
    Ok(json!({
        "ok": true,
        "input": input,
        "out": out.display().to_string(),
        "seconds": seconds,
        "copy": copy,
        "size_bytes": size,
        "encoder": used_encoder.unwrap_or_else(|| if copy { "copy".into() } else { "mpeg2video".into() }),
        "hardware": used_hw,
        "vendor": if codec_choice.is_some() { used_vendor } else { "cpu".into() },
        "threads": opts.threads,
        "filter_threads": opts.filter_threads,
        "force_gpu": opts.force_gpu,
        "low_priority": opts.low_priority,
    }))
}

/// Background capture process used by channel recording hooks.
#[derive(Debug)]
pub struct IngestProcess {
    pub channel_id: u32,
    pub input: String,
    pub out: std::path::PathBuf,
    pub pid: u32,
    pub encoder: String,
    pub hardware: bool,
    pub vendor: String,
    permit: crate::hwaccel::JobPermit,
    child: std::process::Child,
}

impl IngestProcess {
    pub fn start(channel_id: u32, input: &str, out: &Path, seconds: Option<f64>, copy: bool) -> Result<Self, String> {
        Self::start_with_options(channel_id, input, out, seconds, copy, &crate::hwaccel::EncodeOptions::default())
    }

    /// Start a background capture with optional hardware-accelerated encode
    /// policy. An early hardware init failure falls back to CPU unless
    /// `force_gpu` is set.
    pub fn start_with_options(
        channel_id: u32,
        input: &str,
        out: &Path,
        seconds: Option<f64>,
        copy: bool,
        opts: &crate::hwaccel::EncodeOptions,
    ) -> Result<Self, String> {
        let input = input.trim();
        if input.is_empty() {
            return Err("input is required".into());
        }
        if let Some(parent) = out.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
            }
        }
        let codec_choice = if copy {
            None
        } else if let Some(codec) = crate::hwaccel::requested_codec(opts) {
            Some((codec.clone(), crate::hwaccel::resolve_encoder(&codec, opts)?))
        } else {
            None
        };
        let capacity_label = if copy {
            "copy".to_string()
        } else if let Some((_, (enc, _, _))) = &codec_choice {
            enc.clone()
        } else {
            "mpeg2video".to_string()
        };
        let permit = crate::hwaccel::acquire_job(&capacity_label, opts.threads, None)?;
        let spawn_once = |enc: Option<&str>, hw: bool| -> Result<(std::process::Child, String, bool, String), String> {
            let mut cmd = Command::new(crate::hwaccel::ffmpeg_bin());
            cmd.args(["-hide_banner", "-loglevel", "error", "-y"]);
            for arg in opts.global_args() {
                cmd.arg(arg);
            }
            if let Some(spec) = input.strip_prefix("lavfi:") {
                cmd.args(["-re", "-f", "lavfi", "-i", spec]);
            } else {
                cmd.args(["-re", "-i", input]);
            }
            if let Some(s) = seconds {
                cmd.arg("-t").arg(format!("{s}"));
            }
            let enc_name;
            if copy {
                cmd.args(["-c", "copy"]);
                enc_name = "copy".to_string();
            } else if let Some(enc) = enc {
                cmd.args(["-c:v", enc]);
                if hw {
                    for arg in opts.encoder_args(enc)? {
                        cmd.arg(arg);
                    }
                }
                cmd.args(["-c:a", "mp2"]);
                if !hw && (enc == "libx264" || enc == "libx265") {
                    cmd.args(["-preset", "veryfast", "-pix_fmt", "yuv420p"]);
                }
                if let Some(bitrate) = &opts.bitrate {
                    cmd.args(["-b:v", bitrate, "-maxrate", bitrate, "-bufsize", bitrate]);
                }
                enc_name = enc.to_string();
            } else {
                cmd.args(["-c:v", "mpeg2video", "-c:a", "mp2"]);
                enc_name = "mpeg2video".to_string();
            }
            cmd.args(["-threads", &opts.threads.max(1).to_string()]);
            cmd.args(["-f", "mpegts", "-flush_packets", "1"]).arg(out);
            cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
            crate::hwaccel::apply_low_priority(&mut cmd, opts.low_priority);
            let child = cmd.spawn().map_err(|e| format!("spawn ffmpeg: {e}"))?;
            Ok((child, enc_name, hw, if hw { String::new() } else { "cpu".into() }))
        };
        let (mut child, mut encoder, mut hardware, mut vendor) = match &codec_choice {
            Some((_, (enc, hw, ven))) => {
                let (child, name, h, v) = spawn_once(Some(enc), *hw)?;
                (child, name, h, if h { ven.clone() } else { v })
            }
            None => spawn_once(None, false)?,
        };
        if hardware {
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(900);
            let mut exited = None;
            while std::time::Instant::now() < deadline {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        exited = Some(status);
                        break;
                    }
                    Ok(None) => std::thread::sleep(std::time::Duration::from_millis(40)),
                    Err(_) => break,
                }
            }
            if let Some(status) = exited {
                if opts.force_gpu {
                    return Err(format!("forced GPU ingest encoder {encoder} exited during startup ({status})"));
                }
                let codec = codec_choice.as_ref().map(|(c, _)| c.as_str()).unwrap_or("h264");
                let cpu = crate::hwaccel::cpu_encoder(codec).to_string();
                let (child2, name, _, _) = spawn_once(Some(&cpu), false)?;
                child = child2;
                encoder = name;
                hardware = false;
                vendor = "cpu".into();
            }
        }
        let pid = child.id();
        Ok(Self { channel_id, input: input.to_string(), out: out.to_path_buf(), pid, encoder, hardware, vendor, permit, child })
    }

    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn to_json(&mut self) -> Value {
        let size = std::fs::metadata(&self.out).map(|m| m.len()).unwrap_or(0);
        json!({
            "channel_id": self.channel_id,
            "input": self.input,
            "out": self.out.display().to_string(),
            "pid": self.pid,
            "running": self.is_running(),
            "size_bytes": size,
            "encoder": self.encoder,
            "hardware": self.hardware,
            "vendor": self.vendor,
        })
    }
}

impl Drop for IngestProcess {
    fn drop(&mut self) {
        if self.is_running() {
            self.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_inputs() {
        let tmp = std::env::temp_dir().join(format!("oc-ingest-bad-{}", std::process::id()));
        assert!(record_input("", &tmp.join("x.ts"), 1.0, true).is_err());
        assert!(record_input("x", &tmp.join("x.ts"), 0.0, true).is_err());
    }

    #[test]
    fn captures_real_file_and_lavfi_sources() {
        let tmp = std::env::temp_dir().join(format!("oc-ingest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let src = tmp.join("src.ts");
        let status = Command::new(ffmpeg())
            .args([
                "-hide_banner", "-loglevel", "error", "-y",
                "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25:duration=3",
                "-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=48000:duration=3",
                "-c:v", "mpeg2video", "-c:a", "mp2", "-f", "mpegts",
            ])
            .arg(&src)
            .status()
            .expect("ffmpeg available");
        assert!(status.success());
        let out = tmp.join("capture.ts");
        let report = record_input(src.to_string_lossy().as_ref(), &out, 1.5, true).unwrap();
        assert_eq!(report["ok"], true);
        assert!(report["size_bytes"].as_u64().unwrap() > 10_000);
        assert!(out.is_file());
        // lavfi spec with transcode.
        let out2 = tmp.join("lavfi.ts");
        let report2 = record_input("lavfi:testsrc2=size=160x90:rate=25", &out2, 1.0, false).unwrap();
        assert!(report2["size_bytes"].as_u64().unwrap() > 1000);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
