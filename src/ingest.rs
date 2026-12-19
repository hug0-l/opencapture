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
    let mut cmd = Command::new(ffmpeg());
    cmd.args(["-hide_banner", "-loglevel", "error", "-y"]);
    if let Some(spec) = input.strip_prefix("lavfi:") {
        cmd.args(["-re", "-f", "lavfi", "-i", spec]);
    } else {
        cmd.args(["-re", "-i", input]);
    }
    cmd.arg("-t").arg(format!("{seconds}"));
    if copy {
        cmd.args(["-c", "copy"]);
    } else {
        cmd.args(["-c:v", "mpeg2video", "-c:a", "mp2"]);
    }
    if out.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("ts")).unwrap_or(true) {
        cmd.args(["-f", "mpegts"]);
    }
    cmd.arg(out);
    let output = cmd.output().map_err(|e| format!("run ffmpeg: {e}"))?;
    if !output.status.success() {
        return Err(format!("ffmpeg ingest failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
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
    }))
}

/// Background capture process used by channel recording hooks.
#[derive(Debug)]
pub struct IngestProcess {
    pub channel_id: u32,
    pub input: String,
    pub out: std::path::PathBuf,
    pub pid: u32,
    child: std::process::Child,
}

impl IngestProcess {
    pub fn start(channel_id: u32, input: &str, out: &Path, seconds: Option<f64>, copy: bool) -> Result<Self, String> {
        let input = input.trim();
        if input.is_empty() {
            return Err("input is required".into());
        }
        if let Some(parent) = out.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
            }
        }
        let mut cmd = Command::new(ffmpeg());
        cmd.args(["-hide_banner", "-loglevel", "error", "-y"]);
        if let Some(spec) = input.strip_prefix("lavfi:") {
            cmd.args(["-re", "-f", "lavfi", "-i", spec]);
        } else {
            cmd.args(["-re", "-i", input]);
        }
        if let Some(s) = seconds {
            cmd.arg("-t").arg(format!("{s}"));
        }
        if copy {
            cmd.args(["-c", "copy"]);
        } else {
            cmd.args(["-c:v", "mpeg2video", "-c:a", "mp2"]);
        }
        cmd.args(["-f", "mpegts", "-flush_packets", "1"]).arg(out);
        cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        let child = cmd.spawn().map_err(|e| format!("spawn ffmpeg: {e}"))?;
        Ok(Self { channel_id, input: input.to_string(), out: out.to_path_buf(), pid: child.id(), child })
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
