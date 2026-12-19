//! Tape record helpers: whole-tape detection, stitch behavior and a real
//! ffmpeg-backed clip stitcher (concat demuxer, stream copy).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

pub const DEFAULT_STITCHED_BASE: &str = "StitchedClip";
pub const STITCHED_PRIMARY: &str = "StitchedPrimary";
pub const STITCHED_SECONDARY: &str = "StitchedSecondary";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StitchBehavior {
    DirectConvert,
    ReferenceMovie,
}

impl StitchBehavior {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "direct" | "direct_convert" | "directconvert" | "direct convert" => Some(Self::DirectConvert),
            "reference" | "reference_movie" | "referencemovie" | "reference movie" => Some(Self::ReferenceMovie),
            _ => None,
        }
    }

    /// Default output extension: DirectConvert keeps the input container, the
    /// reference movie path defaults to mp4.
    pub fn default_extension(self, input_ext: Option<&str>) -> String {
        match self {
            Self::DirectConvert => input_ext.unwrap_or("mxf").trim_start_matches('.').to_string(),
            Self::ReferenceMovie => "mp4".to_string(),
        }
    }
}

/// Whole-tape detection: start at midnight and end at 23:59:59.
pub fn is_whole_tape(start: &str, end: &str) -> bool {
    start.starts_with("00:00:00") && end.starts_with("23:59:59")
}

/// Tape configuration defaults recovered from the study.
#[derive(Debug, Clone, PartialEq)]
pub struct TapeConfig {
    pub whole_tape: bool,
    pub abort_on_discontinuity: bool,
    pub new_file_on_discontinuity: bool,
    pub ignore_lost_frames: bool,
    pub discontinuity_threshold: u32,
    pub cooldown: u32,
}

impl Default for TapeConfig {
    fn default() -> Self {
        Self {
            whole_tape: true,
            abort_on_discontinuity: false,
            new_file_on_discontinuity: false,
            ignore_lost_frames: false,
            discontinuity_threshold: 2,
            cooldown: 0,
        }
    }
}

impl TapeConfig {
    /// Apply the StartRecording whole-tape rules: midnight → 23:59:59 sets
    /// whole_tape and clears abort_on_discontinuity.
    pub fn from_start_end(start: &str, end: &str) -> Self {
        let mut cfg = Self::default();
        if is_whole_tape(start, end) {
            cfg.whole_tape = true;
            cfg.abort_on_discontinuity = false;
        } else {
            cfg.whole_tape = false;
        }
        cfg
    }
}

/// Per-list default output names for a stitch operation.
pub fn stitched_names(count: usize, base: &str) -> Vec<String> {
    (0..count)
        .map(|i| {
            if i == 0 {
                format!("{base}_{STITCHED_PRIMARY}")
            } else if i == 1 {
                format!("{base}_{STITCHED_SECONDARY}")
            } else {
                format!("{base}_{}", i + 1)
            }
        })
        .collect()
}

/// Locate `ffmpeg` (PATH or `FFMPEG_BIN`).
pub fn ffmpeg_bin() -> String {
    std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".to_string())
}

fn escape_concat_path(path: &Path) -> String {
    path.to_string_lossy().replace('\'', "'\\''")
}

/// Stitch clips in slice order with ffmpeg's concat demuxer and stream copy.
/// A large enough `.ts`/MP4 clip list produces one continuous file at `out`.
pub fn stitch_clips(clips: &[PathBuf], out: &Path) -> Result<Value, String> {
    if clips.is_empty() {
        return Err("stitch requires at least one clip".into());
    }
    for clip in clips {
        if !clip.is_file() {
            return Err(format!("clip not found: {}", clip.display()));
        }
    }
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
    }
    let list_path = out.with_extension(format!(
        "concat-{}.txt",
        std::process::id()
    ));
    let mut list = String::from("ffconcat version 1.0\n");
    for clip in clips {
        let abs = std::fs::canonicalize(clip).map_err(|e| format!("resolve {}: {e}", clip.display()))?;
        // Windows canonical paths use \\?\ prefixes that concat rejects; strip them.
        let text = abs.to_string_lossy().trim_start_matches(r"\\?\").to_string();
        list.push_str(&format!("file '{}'\n", escape_concat_path(Path::new(&text))));
    }
    std::fs::write(&list_path, list).map_err(|e| format!("write concat list: {e}"))?;
    let status = Command::new(ffmpeg_bin())
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list_path)
        .args(["-c", "copy"])
        .arg(out)
        .output();
    let _ = std::fs::remove_file(&list_path);
    let output = status.map_err(|e| format!("failed to run ffmpeg: {e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffmpeg concat failed: {}", err.trim()));
    }
    let size = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        return Err("ffmpeg produced an empty stitched file".into());
    }
    Ok(json!({
        "ok": true,
        "out": out.display().to_string(),
        "size_bytes": size,
        "clip_count": clips.len(),
        "clips": clips.iter().map(|c| c.display().to_string()).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_tape_and_stitch_behavior_defaults() {
        assert!(is_whole_tape("00:00:00:00", "23:59:59:00"));
        assert!(!is_whole_tape("01:00:00:00", "23:59:59:00"));
        assert!(!is_whole_tape("00:00:00:00", "23:59:58:00"));
        let cfg = TapeConfig::from_start_end("00:00:00:00", "23:59:59:00");
        assert!(cfg.whole_tape);
        assert!(!cfg.abort_on_discontinuity);
        let cfg = TapeConfig::from_start_end("10:00:00:00", "11:00:00:00");
        assert!(!cfg.whole_tape);
        assert_eq!(StitchBehavior::parse("direct convert"), Some(StitchBehavior::DirectConvert));
        assert_eq!(StitchBehavior::parse("reference_movie"), Some(StitchBehavior::ReferenceMovie));
        assert_eq!(StitchBehavior::ReferenceMovie.default_extension(Some("mxf")), "mp4");
        assert_eq!(StitchBehavior::DirectConvert.default_extension(Some(".mov")), "mov");
        assert_eq!(
            stitched_names(3, DEFAULT_STITCHED_BASE),
            vec!["StitchedClip_StitchedPrimary", "StitchedClip_StitchedSecondary", "StitchedClip_3"]
        );
    }

    #[test]
    fn stitcher_rejects_bad_inputs_before_running_ffmpeg() {
        let tmp = std::env::temp_dir().join(format!("oc-tape-stitch-bad-{}", std::process::id()));
        let out = tmp.join("out.ts");
        assert!(stitch_clips(&[], &out).is_err());
        assert!(stitch_clips(&[tmp.join("missing.ts")], &out).is_err());
    }

    #[test]
    fn stitcher_concatenates_real_ts_clips() {
        let tmp = std::env::temp_dir().join(format!("oc-tape-stitch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let mut clips = Vec::new();
        for i in 0..2 {
            let clip = tmp.join(format!("part{i}.ts"));
            let status = Command::new(ffmpeg_bin())
                .args([
                    "-hide_banner", "-loglevel", "error", "-y",
                    "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25:duration=1",
                    "-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=48000:duration=1",
                    "-c:v", "mpeg2video", "-c:a", "mp2", "-f", "mpegts",
                ])
                .arg(&clip)
                .status()
                .expect("ffmpeg available");
            assert!(status.success());
            clips.push(clip);
        }
        let out = tmp.join("stitched.ts");
        let report = stitch_clips(&clips, &out).unwrap();
        assert!(report["size_bytes"].as_u64().unwrap() > 10_000);
        assert!(out.is_file());
        let probe = Command::new("ffprobe")
            .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1"])
            .arg(&out)
            .output()
            .expect("ffprobe available");
        let dur: f64 = String::from_utf8_lossy(&probe.stdout).trim().parse().unwrap_or(0.0);
        assert!(dur > 1.8 && dur < 2.4, "stitched duration {dur}");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
