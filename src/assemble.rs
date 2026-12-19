//! SubClipAssemble scheduling/order model plus a real ffmpeg-backed renderer.
//!
//! A composition has media segments with head/tail marks (in their own mark
//! time scale) and canvas filler segments. Media duration in sequence ticks is
//! `(tail - head) * sequence_time_scale / mark_time_scale`. Video/audio/locator
//! samples are interleaved by accumulated ticks with priority video < audio <
//! locator on ties.
//!
//! `render_segments` flattens such a composition with ffmpeg: each clip is trimmed
//! by head (`start`) and tail (`end`) seconds, clips lacking audio get a silent
//! filler of the trimmed duration, optional canvas fillers become black video +
//! silence, and all segments are concatenated in order (mp4 by default).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequenceSpec {
    pub time_scale: u64,
    pub container: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SegmentSpec {
    Media { source: String, head_ticks: u64, tail_ticks: u64, mark_time_scale: u64 },
    Canvas { duration_ticks: u64 },
}

/// Choose reference vs flatten container behavior from the container name:
/// `Mp4ReferenceContainerIdentifier` selects reference (`true`), otherwise flatten.
pub fn uses_reference_container(container: &str) -> bool {
    container.eq_ignore_ascii_case("Mp4ReferenceContainerIdentifier") || container.to_ascii_lowercase().contains("reference")
}

/// Duration of one segment in sequence ticks.
pub fn segment_ticks(seg: &SegmentSpec, seq_time_scale: u64) -> u64 {
    match seg {
        SegmentSpec::Canvas { duration_ticks } => *duration_ticks,
        SegmentSpec::Media { head_ticks, tail_ticks, mark_time_scale, .. } => {
            if *mark_time_scale == 0 || *tail_ticks <= *head_ticks {
                0
            } else {
                (tail_ticks - head_ticks).saturating_mul(seq_time_scale) / mark_time_scale
            }
        }
    }
}

/// Total program duration in sequence ticks.
pub fn total_ticks(segments: &[SegmentSpec], seq_time_scale: u64) -> u64 {
    segments.iter().map(|s| segment_ticks(s, seq_time_scale)).sum()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TrackKind {
    Video = 0,
    Audio = 1,
    Locator = 2,
}

/// Interleave samples given as `(ticks, payload)` per track: sorted by ticks,
/// ties ordered video -> audio -> locator.
pub fn interleave(
    video: &[(u64, String)],
    audio: &[(u64, String)],
    locator: &[(u64, String)],
) -> Vec<(TrackKind, u64, String)> {
    let mut all: Vec<(TrackKind, u64, String)> = Vec::new();
    for (t, p) in video {
        all.push((TrackKind::Video, *t, p.clone()));
    }
    for (t, p) in audio {
        all.push((TrackKind::Audio, *t, p.clone()));
    }
    for (t, p) in locator {
        all.push((TrackKind::Locator, *t, p.clone()));
    }
    all.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    all
}

/// Exclude video frames strictly after `start + duration` (inclusive end is kept).
pub fn trim_video_frames(frames: &[u64], start: u64, duration: u64) -> Vec<u64> {
    let end = start.saturating_add(duration);
    frames.iter().copied().filter(|t| *t <= end).collect()
}

/// Map progress state 0/1/2/3 to a percentage capped at 99 until success.
pub fn progress_percent(state: u8, progress: f64) -> u8 {
    if state >= 3 {
        100
    } else {
        progress.clamp(0.0, 1.0).mul_add(99.0, 0.0).round() as u8
    }
}

fn ffmpeg_bin() -> String {
    std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".to_string())
}

fn ffprobe_bin() -> String {
    std::env::var("FFPROBE_BIN").unwrap_or_else(|_| "ffprobe".to_string())
}

/// Head/tail trim of one source clip in seconds (`end = None` runs to clip end).
#[derive(Debug, Clone, PartialEq)]
pub struct ClipTrim {
    pub path: PathBuf,
    pub start: f64,
    pub end: Option<f64>,
}

/// One segment of an assembly render: a trimmed media clip or a black/silent
/// canvas filler of `seconds` duration.
#[derive(Debug, Clone, PartialEq)]
pub enum RenderSegment {
    Clip(ClipTrim),
    Canvas { seconds: f64 },
}

/// Basic probe result for a source/output clip.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipProbe {
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
    pub duration: Option<f64>,
}

/// Probe a clip with ffprobe: first video dimensions, audio presence, container duration.
pub fn probe_clip(path: &Path) -> Result<ClipProbe, String> {
    let output = Command::new(ffprobe_bin())
        .args(["-v", "error", "-show_entries", "stream=codec_type,width,height:format=duration", "-of", "json"])
        .arg(path)
        .output()
        .map_err(|e| format!("run ffprobe: {e}"))?;
    if !output.status.success() {
        return Err(format!("ffprobe failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let v: Value = serde_json::from_slice(&output.stdout).map_err(|e| format!("ffprobe output: {e}"))?;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut has_audio = false;
    if let Some(streams) = v["streams"].as_array() {
        for s in streams {
            match s["codec_type"].as_str() {
                Some("video") if width == 0 => {
                    width = s["width"].as_u64().unwrap_or(0) as u32;
                    height = s["height"].as_u64().unwrap_or(0) as u32;
                }
                Some("audio") => has_audio = true,
                _ => {}
            }
        }
    }
    let raw_dur = &v["format"]["duration"];
    let duration = raw_dur
        .as_str()
        .and_then(|d| d.trim().parse::<f64>().ok())
        .or_else(|| raw_dur.as_f64())
        .filter(|d| d.is_finite() && *d > 0.0);
    if width == 0 || height == 0 {
        return Err(format!("no video stream in {}", path.display()));
    }
    Ok(ClipProbe { width, height, has_audio, duration })
}

/// Parse `POST /api/assemble/render` request JSON:
/// `{"clips":[{"path":"a.ts","start":0.5,"end":1.5},{"canvas":1.0}],"out":"out.mp4"}`.
/// `start`/`end` are seconds into the source clip (`end` omitted = clip end);
/// canvas fillers accept `{"canvas": seconds}` or `{"type":"canvas","seconds"|"duration": s}`.
pub fn parse_render_request(v: &Value) -> Result<(Vec<RenderSegment>, PathBuf), String> {
    let o = v.as_object().ok_or_else(|| "assemble body must be a JSON object".to_string())?;
    let out_str = o
        .get("out")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "out is required".to_string())?;
    let out = PathBuf::from(out_str);
    let arr = o
        .get("clips")
        .and_then(Value::as_array)
        .ok_or_else(|| "clips must be an array".to_string())?;
    if arr.is_empty() {
        return Err("clips must contain at least one segment".into());
    }
    let mut segs = Vec::new();
    for (i, item) in arr.iter().enumerate() {
        let obj = item.as_object().ok_or_else(|| format!("clips[{i}] must be an object"))?;
        let is_canvas = obj.contains_key("canvas")
            || obj.get("type").and_then(Value::as_str).map(|t| t.eq_ignore_ascii_case("canvas")).unwrap_or(false);
        if is_canvas {
            let raw = obj
                .get("canvas")
                .or_else(|| obj.get("seconds"))
                .or_else(|| obj.get("duration"))
                .or_else(|| obj.get("canvas_seconds"));
            let seconds = raw
                .and_then(Value::as_f64)
                .filter(|x| x.is_finite() && *x > 0.0 && *x <= 86_400.0)
                .ok_or_else(|| format!("clips[{i}].canvas must be a positive number of seconds (0 < s <= 86400)"))?;
            segs.push(RenderSegment::Canvas { seconds });
            continue;
        }
        let path_str = obj
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("clips[{i}].path is required"))?;
        let start = match obj.get("start") {
            None | Some(Value::Null) => 0.0,
            Some(x) => x
                .as_f64()
                .filter(|n| n.is_finite() && *n >= 0.0)
                .ok_or_else(|| format!("clips[{i}].start must be a non-negative number of seconds"))?,
        };
        let end = match obj.get("end") {
            None | Some(Value::Null) => None,
            Some(x) => {
                let e = x
                    .as_f64()
                    .filter(|n| n.is_finite() && *n > start)
                    .ok_or_else(|| format!("clips[{i}].end must be a number greater than start"))?;
                Some(e)
            }
        };
        segs.push(RenderSegment::Clip(ClipTrim { path: PathBuf::from(path_str), start, end }));
    }
    Ok((segs, out))
}

/// Render an ordered composition with ffmpeg (`trim`/`atrim` + `concat` filter graph).
/// Each clip is trimmed to `[start, end]` seconds, normalized to the first clip's
/// canvas (scale + pad, 25 fps yuv420p) with stereo 48 kHz audio, optional canvas
/// fillers become black/silent segments, and the result is encoded as H.264/AAC.
pub fn render_segments(segments: &[RenderSegment], out: &Path) -> Result<Value, String> {
    render_segments_with_options(segments, out, &crate::hwaccel::EncodeOptions::default())
}

/// Render assembled sub-clips with optional hardware-acceleration / resource
/// policy. Resolves the video encoder (`h264`/`hevc`/`av1`), caps threads,
/// runs at below-normal priority and falls back to CPU unless `force_gpu`.
pub fn render_segments_with_options(
    segments: &[RenderSegment],
    out: &Path,
    opts: &crate::hwaccel::EncodeOptions,
) -> Result<Value, String> {
    if segments.is_empty() {
        return Err("assemble requires at least one segment".into());
    }
    for seg in segments {
        if let RenderSegment::Clip(c) = seg {
            if !c.path.is_file() {
                return Err(format!("clip not found: {}", c.path.display()));
            }
        }
    }
    // Probe clips; the first video clip defines the output canvas size.
    let mut probes: Vec<Option<ClipProbe>> = Vec::with_capacity(segments.len());
    let mut canvas_w = 1280u32;
    let mut canvas_h = 720u32;
    let mut have_canvas = false;
    for seg in segments {
        match seg {
            RenderSegment::Clip(c) => {
                let p = probe_clip(&c.path)?;
                if !have_canvas {
                    canvas_w = (p.width & !1).max(16);
                    canvas_h = (p.height & !1).max(16);
                    have_canvas = true;
                }
                probes.push(Some(p));
            }
            RenderSegment::Canvas { .. } => probes.push(None),
        }
    }
    let codec = crate::hwaccel::requested_codec(opts).unwrap_or_else(|| "h264".into());
    let (mut encoder, mut hardware, mut vendor) = crate::hwaccel::resolve_encoder(&codec, opts)?;
    let _slot = crate::hwaccel::acquire_job(&encoder, opts.threads, None)?;
    let mut filters: Vec<String> = Vec::new();
    let mut concat_inputs = String::new();
    let mut expected = 0.0f64;
    let mut clip_count = 0usize;
    let mut canvas_count = 0usize;
    let mut input_idx = 0usize;
    for (idx, seg) in segments.iter().enumerate() {
        match seg {
            RenderSegment::Clip(c) => {
                let p = probes[idx].as_ref().expect("probed clip");
                let s = c.start;
                let mut vtrim = format!("trim=start={s:.6}");
                let mut atrim = format!("atrim=start={s:.6}");
                let mut seg_dur = p.duration.map(|d| (d - s).max(0.0));
                if let Some(e) = c.end {
                    vtrim.push_str(&format!(":end={e:.6}"));
                    atrim.push_str(&format!(":end={e:.6}"));
                    seg_dur = Some((e - s).max(0.0));
                }
                filters.push(format!(
                    "[{input_idx}:v:0]{vtrim},setpts=PTS-STARTPTS,scale={canvas_w}:{canvas_h}:force_original_aspect_ratio=decrease,pad={canvas_w}:{canvas_h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=25,format=yuv420p[v{idx}]"
                ));
                if p.has_audio {
                    filters.push(format!(
                        "[{input_idx}:a:0]{atrim},asetpts=PTS-STARTPTS,aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo[a{idx}]"
                    ));
                } else {
                    let d = seg_dur.filter(|d| *d > 0.0).ok_or_else(|| {
                        format!("clip {} has no audio and its trimmed duration is unknown", c.path.display())
                    })?;
                    filters.push(format!(
                        "anullsrc=r=48000:cl=stereo,atrim=duration={d:.6},aformat=sample_fmts=fltp:channel_layouts=stereo[a{idx}]"
                    ));
                }
                if let Some(d) = seg_dur {
                    expected += d.max(0.0);
                }
                clip_count += 1;
                input_idx += 1;
                concat_inputs.push_str(&format!("[v{idx}][a{idx}]"));
            }
            RenderSegment::Canvas { seconds } => {
                filters.push(format!(
                    "color=c=black:s={canvas_w}x{canvas_h}:r=25:d={seconds:.6},setsar=1,format=yuv420p[v{idx}]"
                ));
                filters.push(format!(
                    "anullsrc=r=48000:cl=stereo,atrim=duration={seconds:.6},aformat=sample_fmts=fltp:channel_layouts=stereo[a{idx}]"
                ));
                expected += seconds;
                canvas_count += 1;
                concat_inputs.push_str(&format!("[v{idx}][a{idx}]"));
            }
        }
    }
    filters.push(format!(
        "{concat_inputs}concat=n={}:v=1:a=1[vout][aout]",
        segments.len()
    ));
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
    }
    let run = |encoder: &str, hardware: bool| -> Result<(), String> {
        let mut cmd = Command::new(ffmpeg_bin());
        cmd.args(["-hide_banner", "-loglevel", "error", "-y"]);
        for arg in opts.global_args() {
            cmd.arg(arg);
        }
        for seg in segments {
            if let RenderSegment::Clip(c) = seg {
                cmd.arg("-i").arg(&c.path);
            }
        }
        cmd.arg("-filter_complex").arg(filters.join(";"));
        cmd.args(["-map", "[vout]", "-map", "[aout]", "-c:v", encoder]);
        if hardware {
            for arg in opts.encoder_args(encoder)? {
                cmd.arg(arg);
            }
        }
        if !hardware && (encoder == "libx264" || encoder == "libx265") {
            cmd.args(["-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p"]);
        }
        if let Some(bitrate) = &opts.bitrate {
            cmd.args(["-b:v", bitrate, "-maxrate", bitrate, "-bufsize", bitrate]);
        }
        cmd.args(["-c:a", "aac", "-b:a", "128k", "-threads", &opts.threads.max(1).to_string()]);
        cmd.arg(out);
        crate::hwaccel::apply_low_priority(&mut cmd, opts.low_priority);
        let output = cmd.output().map_err(|e| format!("run ffmpeg assemble: {e}"))?;
        if !output.status.success() {
            return Err(format!("ffmpeg assemble failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
        }
        Ok(())
    };
    if let Err(first_err) = run(&encoder, hardware) {
        if hardware && !opts.force_gpu {
            encoder = crate::hwaccel::cpu_encoder(&codec).to_string();
            hardware = false;
            vendor = "cpu".into();
            run(&encoder, hardware)?;
        } else {
            return Err(first_err);
        }
    }
    let size = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        return Err("ffmpeg assemble produced an empty file".into());
    }
    let duration = probe_clip(out).ok().and_then(|p| p.duration);
    Ok(json!({
        "ok": true,
        "out": out.display().to_string(),
        "size_bytes": size,
        "segments": segments.len(),
        "clip_count": clip_count,
        "canvas_count": canvas_count,
        "canvas": {"width": canvas_w, "height": canvas_h},
        "expected_duration_secs": (expected * 1000.0).round() / 1000.0,
        "duration_secs": duration,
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

fn encode_options_from_json(v: &Value) -> Result<crate::hwaccel::EncodeOptions, String> {
    let Some(o) = v.as_object() else {
        return Ok(crate::hwaccel::EncodeOptions::default());
    };
    if let Some(enc) = o.get("encode") {
        return match enc {
            Value::Null => Ok(crate::hwaccel::EncodeOptions::default()),
            Value::Object(map) => crate::hwaccel::EncodeOptions::from_json(map),
            _ => Err("field 'encode' must be an object".into()),
        };
    }
    crate::hwaccel::EncodeOptions::from_json(o)
}

/// Parse and render in one step (used by `POST /api/assemble/render`).
pub fn render_from_json(v: &Value) -> Result<Value, String> {
    let (segments, out) = parse_render_request(v)?;
    let opts = encode_options_from_json(v)?;
    render_segments_with_options(&segments, &out, &opts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_and_canvas_durations_use_sequence_time_scale() {
        let seg = SegmentSpec::Media {
            source: "cam1".into(),
            head_ticks: 100,
            tail_ticks: 400,
            mark_time_scale: 30_000,
        };
        // (400-100) * 25 / 30000 = 0 due integer scaling; use realistic 60000 scale.
        assert_eq!(segment_ticks(&seg, 25), 0);
        let seg = SegmentSpec::Media {
            source: "cam1".into(),
            head_ticks: 30_000,
            tail_ticks: 90_000,
            mark_time_scale: 30_000,
        };
        assert_eq!(segment_ticks(&seg, 25), 50);
        let canvas = SegmentSpec::Canvas { duration_ticks: 25 };
        assert_eq!(segment_ticks(&canvas, 25), 25);
        assert_eq!(total_ticks(&[seg, canvas], 25), 75);
        assert_eq!(segment_ticks(&SegmentSpec::Canvas { duration_ticks: 9 }, 0), 9);
    }

    #[test]
    fn container_choice_interleave_and_trim() {
        assert!(uses_reference_container("Mp4ReferenceContainerIdentifier"));
        assert!(!uses_reference_container("Mp4FlattenContainerIdentifier"));
        let video = vec![(0, "v0".into()), (40, "v40".into()), (80, "v80".into())];
        let audio = vec![(0, "a0".into()), (40, "a40".into())];
        let loc = vec![(0, "l0".into()), (40, "l40".into()), (80, "l80".into())];
        let out = interleave(&video, &audio, &loc);
        let order: Vec<(TrackKind, u64)> = out.iter().map(|(k, t, _)| (*k, *t)).collect();
        assert_eq!(
            order,
            vec![
                (TrackKind::Video, 0),
                (TrackKind::Audio, 0),
                (TrackKind::Locator, 0),
                (TrackKind::Video, 40),
                (TrackKind::Audio, 40),
                (TrackKind::Locator, 40),
                (TrackKind::Video, 80),
                (TrackKind::Locator, 80),
            ]
        );
        assert_eq!(trim_video_frames(&[0, 40, 80, 120], 40, 40), vec![0, 40, 80]);
        assert_eq!(progress_percent(2, 0.5), 50);
        assert_eq!(progress_percent(2, 1.0), 99);
        assert_eq!(progress_percent(3, 0.2), 100);
    }

    #[test]
    fn render_request_parses_and_validates() {
        let (segs, out) = parse_render_request(&json!({
            "clips": [
                {"path": "a.ts", "start": 0.5, "end": 1.5},
                {"canvas": 1.0},
                {"path": "b.ts"},
                {"type": "canvas", "duration": 0.5}
            ],
            "out": "dir/out.mp4"
        }))
        .unwrap();
        assert_eq!(out, PathBuf::from("dir/out.mp4"));
        assert_eq!(segs.len(), 4);
        assert_eq!(segs[0], RenderSegment::Clip(ClipTrim { path: "a.ts".into(), start: 0.5, end: Some(1.5) }));
        assert_eq!(segs[1], RenderSegment::Canvas { seconds: 1.0 });
        assert_eq!(segs[2], RenderSegment::Clip(ClipTrim { path: "b.ts".into(), start: 0.0, end: None }));
        assert_eq!(segs[3], RenderSegment::Canvas { seconds: 0.5 });
        for bad in [
            json!([]),
            json!({}),
            json!({"clips": [], "out": "x.mp4"}),
            json!({"clips": [{"path": "a.ts"}]}),
            json!({"clips": [{"path": "a.ts", "start": -1}], "out": "x.mp4"}),
            json!({"clips": [{"path": "a.ts", "start": 2, "end": 2}], "out": "x.mp4"}),
            json!({"clips": [{"path": "a.ts", "start": 2, "end": 1}], "out": "x.mp4"}),
            json!({"clips": [{"path": ""}], "out": "x.mp4"}),
            json!({"clips": [{"canvas": 0}], "out": "x.mp4"}),
            json!({"clips": [{"canvas": -1}], "out": "x.mp4"}),
            json!({"clips": ["a.ts"], "out": "x.mp4"}),
            json!({"clips": [{"path": "a.ts"}], "out": "  "}),
        ] {
            assert!(parse_render_request(&bad).is_err(), "{bad} must be rejected");
        }
    }

    fn make_clip(out: &Path, seconds: f64, audio: bool, size: &str) {
        let mut cmd = Command::new(ffmpeg_bin());
        cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=size={size}:rate=25:duration={seconds}"));
        if audio {
            cmd.args(["-f", "lavfi", "-i"])
                .arg(format!("sine=frequency=440:sample_rate=48000:duration={seconds}"))
                .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac"]);
        } else {
            cmd.args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"]);
        }
        cmd.arg(out);
        let status = cmd.status().expect("ffmpeg available");
        assert!(status.success());
    }

    #[test]
    fn renders_trimmed_clips_and_canvas_with_ffmpeg() {
        let tmp = std::env::temp_dir().join(format!("oc-assemble-render-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let clip0 = tmp.join("clip0.mp4");
        let clip1 = tmp.join("clip1.mp4");
        let video_only = tmp.join("video_only.mp4");
        make_clip(&clip0, 2.0, true, "320x180");
        make_clip(&clip1, 2.0, true, "320x180");
        make_clip(&video_only, 1.5, false, "320x180");

        // 0.5..1.5 of clip0 (1.0 s) + 1.0 s canvas + 0..1.0 of clip1 (1.0 s) = 3.0 s.
        let req = json!({
            "clips": [
                {"path": clip0, "start": 0.5, "end": 1.5},
                {"canvas": 1.0},
                {"path": clip1, "start": 0.0, "end": 1.0}
            ],
            "out": tmp.join("out.mp4")
        });
        let report = render_from_json(&req).unwrap();
        assert_eq!(report["ok"], true);
        assert_eq!(report["clip_count"], 2);
        assert_eq!(report["canvas_count"], 1);
        assert_eq!(report["canvas"]["width"], 320);
        assert_eq!(report["canvas"]["height"], 180);
        assert_eq!(report["expected_duration_secs"], 3.0);
        assert!(report["size_bytes"].as_u64().unwrap() > 5_000, "{report}");
        let out = tmp.join("out.mp4");
        let probed = probe_clip(&out).unwrap();
        assert!(probed.has_audio);
        let dur = probed.duration.unwrap_or(0.0);
        assert!((2.7..=3.4).contains(&dur), "assembled duration {dur}");
        let reported = report["duration_secs"].as_f64().unwrap_or(0.0);
        assert!((2.7..=3.4).contains(&reported), "reported duration {reported}");

        // Video-only clip: silent audio filler keeps the concat valid; 0..1 s -> 1.0 s.
        let req2 = json!({
            "clips": [{"path": video_only, "start": 0, "end": 1.0}],
            "out": tmp.join("vo.mp4")
        });
        let report2 = render_from_json(&req2).unwrap();
        assert_eq!(report2["clip_count"], 1);
        assert_eq!(report2["canvas_count"], 0);
        let p2 = probe_clip(&tmp.join("vo.mp4")).unwrap();
        assert!(p2.has_audio);
        let d2 = p2.duration.unwrap_or(0.0);
        assert!((0.8..=1.3).contains(&d2), "video-only assembled duration {d2}");

        // Missing clip is a validation error before ffmpeg runs.
        let missing = json!({"clips": [{"path": tmp.join("nope.mp4")}], "out": tmp.join("x.mp4")});
        let err = render_from_json(&missing).unwrap_err();
        assert!(err.contains("not found"), "{err}");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
