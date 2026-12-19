//! Real FFmpeg-backed native DIB codec/muxer/package backend (R-047).
//!
//! Turns validated DIB catalog identifiers (`crate::dib`: package types, container
//! formats, video formats, audio formats) into concrete FFmpeg muxer/encoder choices
//! through explicit mapping tables and capability probing (`ffmpeg -encoders` /
//! `ffmpeg -muxers`). Every FFmpeg/ffprobe call uses argument arrays (never a shell),
//! bounded timeouts and an empty/new output directory that is cleaned on failure.
//!
//! Public API:
//! * [`probe_request`] - `POST /api/dib/probe`: FFmpeg capability + mapping report,
//!   optional mapping resolution and optional input probe (ffprobe).
//! * [`encode_request`] - `POST /api/dib/encode`: encode a local file/URL/`lavfi:<graph>`
//!   input into real outputs and return a report with files, magic bytes, ffprobe
//!   summaries and native OpenCapture manifest inspection.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;
pub const MIN_TIMEOUT_MS: u64 = 1_000;
pub const MAX_TIMEOUT_MS: u64 = 120_000;
pub const MAX_VARIANTS: usize = 4;
pub const DEFAULT_SEGMENT_DURATION: f64 = 2.0;
pub const MIN_SEGMENT_DURATION: f64 = 0.25;
pub const MAX_SEGMENT_DURATION: f64 = 60.0;
pub const MAX_DURATION_SECS: f64 = 600.0;

#[derive(Debug, Clone)]
pub enum DibError {
    BadRequest(String),
    Unsupported(String),
    Failed(String),
}

impl DibError {
    pub fn status(&self) -> u16 {
        match self {
            DibError::BadRequest(_) => 400,
            DibError::Unsupported(_) => 422,
            DibError::Failed(_) => 500,
        }
    }
    pub fn message(&self) -> &str {
        match self {
            DibError::BadRequest(m) | DibError::Unsupported(m) | DibError::Failed(m) => m,
        }
    }
    pub fn code(&self) -> &'static str {
        match self {
            DibError::BadRequest(_) => "invalid_request",
            DibError::Unsupported(_) => "unsupported",
            DibError::Failed(_) => "encode_failed",
        }
    }
    pub fn to_json(&self) -> Value {
        json!({ "ok": false, "error": self.message(), "code": self.code() })
    }
}

pub fn ffmpeg_bin() -> String {
    std::env::var("FFMPEG_BIN")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "ffmpeg".into())
}

pub fn ffprobe_bin() -> String {
    if let Ok(v) = std::env::var("FFPROBE_BIN") {
        if !v.trim().is_empty() {
            return v;
        }
    }
    if let Ok(v) = std::env::var("FFMPEG_BIN") {
        if !v.trim().is_empty() {
            let p = Path::new(&v);
            if let Some(parent) = p.parent() {
                let mut name = std::ffi::OsString::from("ffprobe");
                if cfg!(windows) {
                    name.push(".exe");
                }
                let cand = parent.join(name);
                if cand.is_file() {
                    return cand.to_string_lossy().into_owned();
                }
            }
        }
    }
    "ffprobe".into()
}

fn tail(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    if trimmed.len() <= max {
        return trimmed.to_string();
    }
    let mut start = trimmed.len() - max;
    while !trimmed.is_char_boundary(start) {
        start += 1;
    }
    trimmed[start..].to_string()
}

struct ProcOutput {
    status: std::process::ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    timed_out: bool,
}

/// Run a child process with piped stdio drained on helper threads and a hard timeout.
fn run_command(cmd: &mut Command, timeout: Duration) -> Result<ProcOutput, String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to start {}: {e}", cmd.get_program().to_string_lossy()))?;
    let mut stdout_pipe = child.stdout.take().ok_or("stdout pipe unavailable")?;
    let mut stderr_pipe = child.stderr.take().ok_or("stderr pipe unavailable")?;
    let out_thread = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = stdout_pipe.read_to_end(&mut b);
        b
    });
    let err_thread = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut b);
        b
    });
    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Ok(st),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    timed_out = true;
                    let _ = child.kill();
                    break child.wait().map_err(|e| format!("wait after kill failed: {e}"));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("wait failed: {e}"));
            }
        }
    };
    let stdout = out_thread.join().unwrap_or_default();
    let stderr = err_thread.join().unwrap_or_default();
    let status = status?;
    Ok(ProcOutput { status, stdout, stderr, timed_out })
}

// ---------------------------------------------------------------------------
// FFmpeg capability probing
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct FfmpegCaps {
    pub available: bool,
    pub version: String,
    pub encoders: BTreeSet<String>,
    pub muxers: BTreeSet<String>,
    pub error: Option<String>,
}

fn parse_encoders(stdout: &str) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    let mut in_section = false;
    for line in stdout.lines() {
        let t = line.trim();
        if t.starts_with("------") {
            in_section = true;
            continue;
        }
        if !in_section {
            continue;
        }
        let mut it = t.split_whitespace();
        let (Some(flags), Some(name)) = (it.next(), it.next()) else { continue };
        if flags.len() >= 4
            && flags.chars().all(|c| "VASFXBD.".contains(c))
            && flags.chars().any(|c| c == 'V' || c == 'A' || c == 'S')
        {
            set.insert(name.trim_end_matches('=').to_string());
        }
    }
    set
}

fn parse_muxers(stdout: &str) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for line in stdout.lines() {
        let t = line.trim();
        let mut it = t.split_whitespace();
        let (Some(flags), Some(name)) = (it.next(), it.next()) else { continue };
        if !flags.is_empty()
            && flags.len() <= 3
            && flags.chars().all(|c| c == 'E' || c == 'D')
            && flags.contains('E')
        {
            set.insert(name.trim_end_matches('=').to_string());
        }
    }
    set
}

/// Probe the configured FFmpeg binary: version, encoders and muxers.
pub fn probe_ffmpeg_caps() -> FfmpegCaps {
    let mut caps = FfmpegCaps::default();
    let mut vcmd = Command::new(ffmpeg_bin());
    vcmd.args(["-hide_banner", "-version"]);
    match run_command(&mut vcmd, Duration::from_secs(5)) {
        Ok(out) if out.status.success() => {
            let text = String::from_utf8_lossy(&out.stdout);
            caps.version = text.lines().next().unwrap_or("").trim().to_string();
        }
        Ok(out) => {
            caps.error = Some(format!(
                "ffmpeg -version failed: {}",
                tail(&String::from_utf8_lossy(&out.stderr), 300)
            ));
            return caps;
        }
        Err(e) => {
            caps.error = Some(format!("FFmpeg binary is not available: {e}"));
            return caps;
        }
    }
    let mut ecmd = Command::new(ffmpeg_bin());
    ecmd.args(["-hide_banner", "-encoders"]);
    match run_command(&mut ecmd, Duration::from_secs(5)) {
        Ok(out) if out.status.success() => {
            caps.encoders = parse_encoders(&String::from_utf8_lossy(&out.stdout));
        }
        Ok(out) => {
            caps.error = Some(format!(
                "ffmpeg -encoders failed: {}",
                tail(&String::from_utf8_lossy(&out.stderr), 300)
            ));
            return caps;
        }
        Err(e) => {
            caps.error = Some(format!("ffmpeg -encoders failed: {e}"));
            return caps;
        }
    }
    let mut mcmd = Command::new(ffmpeg_bin());
    mcmd.args(["-hide_banner", "-muxers"]);
    match run_command(&mut mcmd, Duration::from_secs(5)) {
        Ok(out) if out.status.success() => {
            caps.muxers = parse_muxers(&String::from_utf8_lossy(&out.stdout));
        }
        Ok(out) => {
            caps.error = Some(format!(
                "ffmpeg -muxers failed: {}",
                tail(&String::from_utf8_lossy(&out.stderr), 300)
            ));
            return caps;
        }
        Err(e) => {
            caps.error = Some(format!("ffmpeg -muxers failed: {e}"));
            return caps;
        }
    }
    caps.available = true;
    caps
}

// ---------------------------------------------------------------------------
// Explicit mapping tables (DIB catalog identifiers -> FFmpeg muxers/encoders)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariantKind {
    Single,
    Hls { fmp4: bool, live: bool },
    Dash { live: bool },
}

#[derive(Debug, Clone, Copy)]
pub struct VideoEnc {
    pub encoder: &'static str,
    pub args: &'static [&'static str],
    pub pix_fmt: Option<&'static str>,
}

#[derive(Debug, Clone, Copy)]
pub struct AudioEnc {
    pub encoder: &'static str,
    pub args: &'static [&'static str],
}

#[derive(Debug, Clone, Copy)]
pub struct ContainerSpec {
    pub canonical: &'static str,
    pub muxer: &'static str,
    pub ext: &'static str,
    pub image_pattern: Option<&'static str>,
    pub video_only: bool,
    pub audio_only: bool,
    pub default_video: Option<&'static str>,
    pub default_audio: Option<&'static str>,
    pub allowed_video: &'static [&'static str],
    pub allowed_audio: &'static [&'static str],
    pub flags: &'static [&'static str],
    pub notes: &'static str,
    pub variant_kind: VariantKind,
}

const PCM_ANY: &[&str] = &["pcm_*"];
const NO_V: &[&str] = &[];
const NO_A: &[&str] = &[];

/// Mapped DIB container formats. Identifiers are the catalog names from `crate::dib`.
pub const CONTAINERS: &[ContainerSpec] = &[
    ContainerSpec {
        canonical: "HLS", muxer: "hls", ext: "m3u8", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("AVC"), default_audio: Some("AAC"),
        allowed_video: &["libx264", "libx265", "mpeg2video"],
        allowed_audio: &["aac", "libmp3lame", "ac3", "mp2"],
        flags: &[], notes: "HLS VOD (MPEG-TS segments); use CmafPackage/HlsLivePackage for fMP4 or live-style playlists",
        variant_kind: VariantKind::Hls { fmp4: false, live: false },
    },
    ContainerSpec {
        canonical: "DASH", muxer: "dash", ext: "mpd", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("AVC"), default_audio: Some("AAC"),
        allowed_video: &["libx264", "libx265", "libvpx", "libvpx-vp9", "libsvtav1"],
        allowed_audio: &["aac", "libmp3lame", "ac3", "libopus", "libvorbis"],
        flags: &[], notes: "DASH VOD (fragmented MP4 segments + MPD)",
        variant_kind: VariantKind::Dash { live: false },
    },
    ContainerSpec {
        canonical: "MPEG2_TS", muxer: "mpegts", ext: "ts", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("AVC"), default_audio: Some("AAC"),
        allowed_video: &["libx264", "libx265", "mpeg2video"],
        allowed_audio: &["aac", "mp2", "libmp3lame", "ac3"],
        flags: &[], notes: "MPEG-2 transport stream",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "MPEG4", muxer: "mp4", ext: "mp4", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("AVC"), default_audio: Some("AAC"),
        allowed_video: &["libx264", "libx265", "mpeg4", "libsvtav1"],
        allowed_audio: &["aac", "libmp3lame", "ac3"],
        flags: &["-movflags", "+faststart"],
        notes: "MP4 file (ISO BMFF) with faststart; MP4 is accepted as an alias for the catalog name MPEG4",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "FragmentedMPEG4", muxer: "mp4", ext: "mp4", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("AVC"), default_audio: Some("AAC"),
        allowed_video: &["libx264", "libx265", "mpeg4", "libsvtav1"],
        allowed_audio: &["aac", "libmp3lame", "ac3"],
        flags: &["-movflags", "frag_keyframe+empty_moov+default_base_moof"],
        notes: "Fragmented MP4 (empty moov + moof fragments); FMP4 is accepted as an alias for FragmentedMPEG4",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "MOV", muxer: "mov", ext: "mov", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("AVC"), default_audio: Some("AAC"),
        allowed_video: &["libx264", "libx265", "prores_ks", "mjpeg", "mpeg4", "dnxhd"],
        allowed_audio: &["aac", "pcm_*", "libmp3lame", "ac3"],
        flags: &[], notes: "QuickTime MOV container",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "OPEN_MOV", muxer: "mov", ext: "mov", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("AVC"), default_audio: Some("AAC"),
        allowed_video: &["libx264", "libx265", "prores_ks", "mjpeg", "mpeg4", "dnxhd"],
        allowed_audio: &["aac", "pcm_*", "libmp3lame", "ac3"],
        flags: &[], notes: "Open MOV variant mapped to the FFmpeg mov muxer",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "ProRes", muxer: "mov", ext: "mov", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("ProRes422"), default_audio: Some("LPCM"),
        allowed_video: &["prores_ks"],
        allowed_audio: &["pcm_*", "aac"],
        flags: &[], notes: "ProRes-in-MOV container mapping (FFmpeg prores_ks encoder); ProResRaw profiles are not mapped",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "MXF", muxer: "mxf", ext: "mxf", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("MPEG2"), default_audio: Some("LPCM"),
        allowed_video: &["mpeg2video", "dnxhd"],
        allowed_audio: &["pcm_*", "mp2"],
        flags: &[],
        notes: "MXF OP1a via the FFmpeg mxf muxer; MPEG-2 video uses 4:2:2 and PCM is written at 48 kHz; DNxHD requires valid frame geometry",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "MXF_OP1A", muxer: "mxf", ext: "mxf", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("MPEG2"), default_audio: Some("LPCM"),
        allowed_video: &["mpeg2video", "dnxhd"],
        allowed_audio: &["pcm_*", "mp2"],
        flags: &[],
        notes: "MXF OP1a via the FFmpeg mxf muxer (same generic mapping as MXF)",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "MXF_OP1A_PROGRAM", muxer: "mxf", ext: "mxf", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("MPEG2"), default_audio: Some("LPCM"),
        allowed_video: &["mpeg2video", "dnxhd"],
        allowed_audio: &["pcm_*", "mp2"],
        flags: &[],
        notes: "MXF OP1a program mapping via the FFmpeg mxf muxer",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "AVI", muxer: "avi", ext: "avi", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("AVC"), default_audio: Some("MP3"),
        allowed_video: &["libx264", "mpeg4", "mjpeg", "mpeg2video"],
        allowed_audio: &["libmp3lame", "aac", "ac3", "pcm_*", "mp2"],
        flags: &[], notes: "AVI container",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "MKV", muxer: "matroska", ext: "mkv", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("AVC"), default_audio: Some("AAC"),
        allowed_video: &["libx264", "libx265", "libvpx", "libvpx-vp9", "libsvtav1", "mpeg4", "mpeg2video", "mjpeg"],
        allowed_audio: &["aac", "libmp3lame", "flac", "libvorbis", "libopus", "ac3", "pcm_*", "mp2"],
        flags: &[], notes: "Matroska container",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "WEBM", muxer: "webm", ext: "webm", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("VP8"), default_audio: Some("Vorbis"),
        allowed_video: &["libvpx", "libvpx-vp9", "libsvtav1"],
        allowed_audio: &["libvorbis", "libopus"],
        flags: &[], notes: "WebM container (VP8/VP9/AV1 + Vorbis/Opus)",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "FLV", muxer: "flv", ext: "flv", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("AVC"), default_audio: Some("AAC"),
        allowed_video: &["libx264"],
        allowed_audio: &["aac", "libmp3lame"],
        flags: &[], notes: "FLV container (H.264 + AAC/MP3)",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "ASF", muxer: "asf", ext: "asf", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("WMV2"), default_audio: Some("WMA2"),
        allowed_video: &["wmv2"],
        allowed_audio: &["wmav2", "libmp3lame"],
        flags: &[], notes: "ASF container (WMV2 + WMA2/MP3)",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "Y4M", muxer: "yuv4mpegpipe", ext: "y4m", image_pattern: None,
        video_only: true, audio_only: false,
        default_video: Some("YUV"), default_audio: None,
        allowed_video: &["rawvideo"], allowed_audio: NO_A,
        flags: &[], notes: "Uncompressed YUV4MPEG2 video only",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "GIF", muxer: "gif", ext: "gif", image_pattern: None,
        video_only: true, audio_only: false,
        default_video: Some("Gif"), default_audio: None,
        allowed_video: &["gif"], allowed_audio: NO_A,
        flags: &["-loop", "0"], notes: "Animated GIF, video only",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "DPX", muxer: "image2", ext: "dpx", image_pattern: Some("frame_%05d.dpx"),
        video_only: true, audio_only: false,
        default_video: Some("DPX"), default_audio: None,
        allowed_video: &["dpx"], allowed_audio: NO_A,
        flags: &[], notes: "DPX image sequence (frame_%05d.dpx), video only",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "PNG", muxer: "image2", ext: "png", image_pattern: Some("frame_%05d.png"),
        video_only: true, audio_only: false,
        default_video: Some("Png"), default_audio: None,
        allowed_video: &["png"], allowed_audio: NO_A,
        flags: &[], notes: "PNG image sequence (frame_%05d.png), video only",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "TIFF", muxer: "image2", ext: "tiff", image_pattern: Some("frame_%05d.tiff"),
        video_only: true, audio_only: false,
        default_video: Some("TIFF"), default_audio: None,
        allowed_video: &["tiff"], allowed_audio: NO_A,
        flags: &[], notes: "TIFF image sequence (frame_%05d.tiff), video only",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "BMP", muxer: "image2", ext: "bmp", image_pattern: Some("frame_%05d.bmp"),
        video_only: true, audio_only: false,
        default_video: Some("Bitmap"), default_audio: None,
        allowed_video: &["bmp"], allowed_audio: NO_A,
        flags: &[], notes: "BMP image sequence (frame_%05d.bmp), video only",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "WAV", muxer: "wav", ext: "wav", image_pattern: None,
        video_only: false, audio_only: true,
        default_video: None, default_audio: Some("LPCM"),
        allowed_video: NO_V, allowed_audio: PCM_ANY,
        flags: &[], notes: "WAV audio only (PCM)",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "WAV64", muxer: "w64", ext: "w64", image_pattern: None,
        video_only: false, audio_only: true,
        default_video: None, default_audio: Some("LPCM"),
        allowed_video: NO_V, allowed_audio: PCM_ANY,
        flags: &[], notes: "Wave64 audio only (PCM)",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "AIFF", muxer: "aiff", ext: "aiff", image_pattern: None,
        video_only: false, audio_only: true,
        default_video: None, default_audio: Some("LPCM"),
        allowed_video: NO_V, allowed_audio: PCM_ANY,
        flags: &[], notes: "AIFF audio only (big-endian PCM)",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "CAF", muxer: "caf", ext: "caf", image_pattern: None,
        video_only: false, audio_only: true,
        default_video: None, default_audio: Some("LPCM"),
        allowed_video: NO_V, allowed_audio: PCM_ANY,
        flags: &[], notes: "Core Audio Format audio only (PCM)",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "AAC", muxer: "adts", ext: "aac", image_pattern: None,
        video_only: false, audio_only: true,
        default_video: None, default_audio: Some("AAC"),
        allowed_video: NO_V, allowed_audio: &["aac"],
        flags: &[], notes: "ADTS AAC audio only",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "MPEG_AUDIO", muxer: "mp3", ext: "mp3", image_pattern: None,
        video_only: false, audio_only: true,
        default_video: None, default_audio: Some("MP3"),
        allowed_video: NO_V, allowed_audio: &["libmp3lame"],
        flags: &[], notes: "MPEG audio (MP3) file, audio only",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "FLAC", muxer: "flac", ext: "flac", image_pattern: None,
        video_only: false, audio_only: true,
        default_video: None, default_audio: Some("FLAC"),
        allowed_video: NO_V, allowed_audio: &["flac"],
        flags: &[], notes: "FLAC audio only",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "AC3", muxer: "ac3", ext: "ac3", image_pattern: None,
        video_only: false, audio_only: true,
        default_video: None, default_audio: Some("AC3"),
        allowed_video: NO_V, allowed_audio: &["ac3"],
        flags: &[], notes: "Raw AC-3 audio only",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "PCM", muxer: "s16le", ext: "pcm", image_pattern: None,
        video_only: false, audio_only: true,
        default_video: None, default_audio: Some("LPCM"),
        allowed_video: NO_V, allowed_audio: PCM_ANY,
        flags: &[], notes: "Headerless PCM audio only (default signed 16-bit little-endian)",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "AMR", muxer: "amr", ext: "amr", image_pattern: None,
        video_only: false, audio_only: true,
        default_video: None, default_audio: Some("AMRNarrowBand"),
        allowed_video: NO_V, allowed_audio: &["libopencore_amrnb"],
        flags: &[], notes: "AMR-NB audio only (8 kHz mono)",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "MPEG1", muxer: "mpeg", ext: "mpg", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("MPEG1"), default_audio: Some("MPEG"),
        allowed_video: &["mpeg1video"], allowed_audio: &["mp2"],
        flags: &[], notes: "MPEG-1 program stream",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "MPEG2_PS", muxer: "mpeg", ext: "mpg", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("MPEG2"), default_audio: Some("MPEG"),
        allowed_video: &["mpeg2video"], allowed_audio: &["mp2"],
        flags: &[], notes: "MPEG-2 program stream",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "MPEG2_VIDEO", muxer: "mpeg2video", ext: "m2v", image_pattern: None,
        video_only: true, audio_only: false,
        default_video: Some("MPEG2"), default_audio: None,
        allowed_video: &["mpeg2video"], allowed_audio: NO_A,
        flags: &[], notes: "Raw MPEG-2 video elementary stream",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "MPEG1_VIDEO", muxer: "mpeg1video", ext: "m1v", image_pattern: None,
        video_only: true, audio_only: false,
        default_video: Some("MPEG1"), default_audio: None,
        allowed_video: &["mpeg1video"], allowed_audio: NO_A,
        flags: &[], notes: "Raw MPEG-1 video elementary stream",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "MPEG4_AVC", muxer: "h264", ext: "h264", image_pattern: None,
        video_only: true, audio_only: false,
        default_video: Some("AVC"), default_audio: None,
        allowed_video: &["libx264"], allowed_audio: NO_A,
        flags: &[], notes: "Raw H.264/AVC video elementary stream",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "MPEG_HEVC", muxer: "hevc", ext: "hevc", image_pattern: None,
        video_only: true, audio_only: false,
        default_video: Some("HEVC"), default_audio: None,
        allowed_video: &["libx265"], allowed_audio: NO_A,
        flags: &[], notes: "Raw HEVC video elementary stream",
        variant_kind: VariantKind::Single,
    },
    ContainerSpec {
        canonical: "MSS", muxer: "smoothstreaming", ext: "ism", image_pattern: None,
        video_only: false, audio_only: false,
        default_video: Some("AVC"), default_audio: Some("AAC"),
        allowed_video: &["libx264"], allowed_audio: &["aac"],
        flags: &[],
        notes: "Smooth Streaming presentation: FFmpeg smoothstreaming muxer writes an ism/ directory with Manifest and fragment files",
        variant_kind: VariantKind::Single,
    },
];

#[derive(Debug, Clone, Copy)]
pub struct PackageSpec {
    pub name: &'static str,
    pub container: &'static str,
    pub profile: &'static str,
    pub variant_kind: VariantKind,
    pub description: &'static str,
}

/// Mapped DIB package types. `variant_kind` selects HLS/CMAF/DASH muxer options.
pub const PACKAGES: &[PackageSpec] = &[
    PackageSpec {
        name: "HlsPackage", container: "HLS", profile: "hls_vod_mpegts",
        variant_kind: VariantKind::Hls { fmp4: false, live: false },
        description: "HLS VOD playlist with MPEG-TS segments",
    },
    PackageSpec {
        name: "Hls2Package", container: "HLS", profile: "hls2_vod_mpegts",
        variant_kind: VariantKind::Hls { fmp4: false, live: false },
        description: "HLS VOD playlist with MPEG-TS segments (same FFmpeg hls muxer mapping as HlsPackage)",
    },
    PackageSpec {
        name: "HlsOptimizedPackage", container: "HLS", profile: "hls_optimized_vod_mpegts",
        variant_kind: VariantKind::Hls { fmp4: false, live: false },
        description: "HLS VOD playlist with MPEG-TS segments (same FFmpeg hls muxer mapping as HlsPackage)",
    },
    PackageSpec {
        name: "HlsLivePackage", container: "HLS", profile: "hls_live_mpegts",
        variant_kind: VariantKind::Hls { fmp4: false, live: true },
        description: "HLS EVENT playlist with MPEG-TS segments (live-style; bounded encode finalized at EOF)",
    },
    PackageSpec {
        name: "CmafPackage", container: "HLS", profile: "cmaf_vod_fmp4",
        variant_kind: VariantKind::Hls { fmp4: true, live: false },
        description: "CMAF-style HLS VOD playlist with fMP4 init + .m4s segments",
    },
    PackageSpec {
        name: "CmafLivePackage", container: "HLS", profile: "cmaf_live_fmp4",
        variant_kind: VariantKind::Hls { fmp4: true, live: true },
        description: "CMAF-style HLS EVENT playlist with fMP4 init + .m4s segments (live-style; bounded encode finalized at EOF)",
    },
    PackageSpec {
        name: "DashPackage", container: "DASH", profile: "dash_vod",
        variant_kind: VariantKind::Dash { live: false },
        description: "DASH VOD MPD with fMP4 segments",
    },
    PackageSpec {
        name: "Dash2Package", container: "DASH", profile: "dash2_vod",
        variant_kind: VariantKind::Dash { live: false },
        description: "DASH VOD MPD (same FFmpeg dash muxer mapping as DashPackage)",
    },
    PackageSpec {
        name: "DashLivePackage", container: "DASH", profile: "dash_live",
        variant_kind: VariantKind::Dash { live: true },
        description: "DASH streaming mode; a bounded encode that reaches EOF finalizes a static MPD",
    },
    PackageSpec {
        name: "HssPackage", container: "MSS", profile: "smooth_streaming",
        variant_kind: VariantKind::Single,
        description: "Smooth Streaming presentation via the FFmpeg smoothstreaming muxer (ism/ directory)",
    },
];

pub const UNSUPPORTED_PACKAGES: &[(&str, &str)] = &[
    ("AtsPackage", "no FFmpeg muxer mapping for this package type in this backend"),
    ("MssPackage", "no distinct FFmpeg muxer mapping in this backend; use HssPackage for Smooth Streaming output"),
];

pub const UNSUPPORTED_CONTAINER_NOTES: &[(&str, &str)] = &[
    ("MXF_AS02", "MXF AS-02 profile is not produced by the generic FFmpeg mxf muxer"),
    ("MXF_AS03", "MXF AS-03 profile is not produced by the generic FFmpeg mxf muxer"),
    ("MXF_AS10", "MXF AS-10 profile is not produced by the generic FFmpeg mxf muxer"),
    ("MXF_AS11", "MXF AS-11 profile is not produced by the generic FFmpeg mxf muxer"),
    ("MXF_AS12", "MXF AS-12 profile is not produced by the generic FFmpeg mxf muxer"),
    ("MXF_ARD_ZDF", "broadcaster-specific MXF profile not mapped"),
    ("MXF_DCP", "Digital Cinema MXF packaging not mapped"),
    ("MXF_IMF", "IMF MXF packaging not mapped"),
    ("MXF_IMF_TIMED_TEXT", "IMF timed-text packaging not mapped"),
    ("MXF_OP1B_EXT", "MXF OP1b external essence not mapped"),
    ("MXF_OP1B_INT", "MXF OP1b internal essence not mapped"),
    ("MXF_OPATOM", "MXF OP-Atom not mapped in this backend"),
    ("MXF_OPPD", "MXF OP-PD not mapped in this backend"),
    ("MXF_RD25", "MXF RD25 profile not mapped"),
    ("MXF_RD9", "MXF RD9 profile not mapped"),
    ("MPEG2_FragmentedTS", "no standalone FFmpeg muxer for fragmented MPEG-TS; use an HLS/CMAF package"),
    ("DV", "DV container not mapped in this backend"),
    ("GXF", "GXF container not mapped in this backend"),
    ("LXF", "LXF container not mapped in this backend"),
    ("P2", "P2 (MXF OP-Atom) not mapped in this backend"),
    ("JFIF", "single-image JFIF not mapped; use PNG/DPX/GIF/BMP/TIFF image containers"),
    ("JPEG2000", "JPEG 2000 sequence not mapped; use PNG/DPX/GIF/BMP/TIFF image containers"),
    ("OpenExr", "no FFmpeg encoder mapped for OpenEXR"),
    ("PSD", "no FFmpeg encoder mapped for Photoshop documents"),
    ("SVG", "no FFmpeg encoder mapped for SVG"),
    ("DolbyVision", "Dolby Vision packaging not mapped"),
    ("DolbyAtmos", "Dolby Atmos packaging not mapped"),
    ("AAF", "AAF container not mapped"),
    ("EDL", "EDL container not mapped"),
    ("SCC", "SCC container not mapped"),
    ("MCC", "MCC container not mapped"),
    ("SRT", "SRT subtitle container not mapped"),
    ("TTML", "TTML subtitle container not mapped"),
    ("VTT", "WebVTT subtitle container not mapped"),
    ("DFXP", "DFXP subtitle container not mapped"),
    ("STL", "STL subtitle container not mapped"),
    ("SubtitleDocument", "subtitle document container not mapped"),
    ("DCP_SUBTITLE", "DCP subtitle container not mapped"),
    ("Hdr10Plus", "HDR10+ metadata container not mapped"),
    ("Manzanita", "Manzanita container not mapped"),
    ("Petasite", "Petasite container not mapped"),
    ("LambdaCAP", "LambdaCAP container not mapped"),
    ("Abekas", "Abekas container not mapped"),
    ("AvidMedia", "Avid media container not mapped"),
    ("DirectShow", "DirectShow container not mapped"),
    ("DAMF", "DAMF container not mapped"),
    ("MXF_D10", "MXF D-10 profile not mapped in this backend"),
];

/// Map a canonical DIB video format name to an FFmpeg encoder choice.
pub fn video_mapping(canonical: &str) -> Option<VideoEnc> {
    let m = |encoder, args: &'static [&'static str], pix_fmt| Some(VideoEnc { encoder, args, pix_fmt });
    match canonical {
        "AVC" | "H264" => m("libx264", &["-preset", "veryfast"], Some("yuv420p")),
        "HEVC" | "H265" => m("libx265", &["-preset", "ultrafast", "-x265-params", "log-level=error"], Some("yuv420p")),
        "AV1" => m("libsvtav1", &["-preset", "12", "-b:v", "600k"], Some("yuv420p")),
        "MPEG1" => m("mpeg1video", &["-b:v", "3M"], Some("yuv420p")),
        "MPEG2" | "XDCAM" => m("mpeg2video", &["-b:v", "6M"], Some("yuv420p")),
        "MPEG4" | "DivxMPEG4" | "XvidMPEG4" => m("mpeg4", &["-q:v", "4"], Some("yuv420p")),
        "ProRes" | "ProRes422" | "ProRes422_SQ" => m("prores_ks", &["-profile:v", "2"], Some("yuv422p10le")),
        "ProRes422_HQ" => m("prores_ks", &["-profile:v", "3"], Some("yuv422p10le")),
        "ProRes422_LT" => m("prores_ks", &["-profile:v", "1"], Some("yuv422p10le")),
        "ProRes422_Proxy" => m("prores_ks", &["-profile:v", "0"], Some("yuv422p10le")),
        "ProRes4444" => m("prores_ks", &["-profile:v", "4"], Some("yuva444p10le")),
        "ProRes4444_XQ" => m("prores_ks", &["-profile:v", "5"], Some("yuva444p10le")),
        n if n == "DNxHD" || n.starts_with("DNxHD_") => m("dnxhd", &[], None),
        "MJPEG" | "JPEG" | "MJPEGA" | "MJPEGB" => m("mjpeg", &["-q:v", "3"], None),
        "Gif" => m("gif", &[], None),
        "Png" => m("png", &[], None),
        "DPX" => m("dpx", &[], None),
        "TIFF" => m("tiff", &[], None),
        "Bitmap" => m("bmp", &[], None),
        "VP8" => m("libvpx", &["-deadline", "realtime", "-cpu-used", "8", "-b:v", "600k"], Some("yuv420p")),
        "VP9" => m("libvpx-vp9", &["-deadline", "realtime", "-cpu-used", "8", "-b:v", "600k", "-row-mt", "1"], Some("yuv420p")),
        "YUV" => m("rawvideo", &[], Some("yuv420p")),
        "WMV2" => m("wmv2", &["-b:v", "800k"], Some("yuv420p")),
        "XiphTheora" => m("libtheora", &["-b:v", "800k"], Some("yuv420p")),
        _ => None,
    }
}

/// Map a canonical DIB audio format name to an FFmpeg encoder choice.
pub fn audio_mapping(canonical: &str) -> Option<AudioEnc> {
    let m = |encoder, args: &'static [&'static str]| Some(AudioEnc { encoder, args });
    match canonical {
        "AAC" | "ADTS" => m("aac", &["-b:a", "128k"]),
        "MP3" => m("libmp3lame", &["-b:a", "128k"]),
        "MPEG" => m("mp2", &["-b:a", "128k"]),
        "AC3" => m("ac3", &["-b:a", "192k"]),
        "EC3" => m("eac3", &["-b:a", "192k"]),
        "FLAC" => m("flac", &[]),
        "Opus" => m("libopus", &["-b:a", "96k"]),
        "Vorbis" => m("libvorbis", &["-b:a", "128k"]),
        "WMA2" => m("wmav2", &["-b:a", "128k"]),
        "LPCM" | "PCM" | "Int16L" | "UInt16L" => m("pcm_s16le", &[]),
        "Int24L" | "UInt24L" => m("pcm_s24le", &[]),
        "Int32L" | "UInt32L" => m("pcm_s32le", &[]),
        "Float32L" => m("pcm_f32le", &[]),
        "Float64L" => m("pcm_f64le", &[]),
        "Int16B" | "UInt16B" => m("pcm_s16be", &[]),
        "Int24B" | "UInt24B" => m("pcm_s24be", &[]),
        "Int32B" | "UInt32B" => m("pcm_s32be", &[]),
        "Float32B" => m("pcm_f32be", &[]),
        "aLaw" => m("pcm_alaw", &[]),
        "muLaw" | "uLaw" => m("pcm_mulaw", &[]),
        "AMRNarrowBand" => m("libopencore_amrnb", &["-ar", "8000", "-ac", "1", "-b:a", "12.2k"]),
        _ => None,
    }
}

pub fn container_spec(canonical: &str) -> Option<&'static ContainerSpec> {
    CONTAINERS.iter().find(|c| c.canonical == canonical)
}

fn lookup_container(raw: &str) -> Option<String> {
    let t = raw.trim();
    if let Some(c) = crate::dib::lookup(&crate::dib::CONTAINER_FORMATS, t) {
        return Some(c.to_string());
    }
    match t.to_ascii_uppercase().as_str() {
        "MP4" => Some("MPEG4".into()),
        "FMP4" => Some("FragmentedMPEG4".into()),
        _ => None,
    }
}

fn encoder_allowed(allowed: &[&str], encoder: &str) -> bool {
    allowed.iter().any(|a| match a.strip_suffix('*') {
        Some(prefix) => encoder.starts_with(prefix),
        None => *a == encoder,
    })
}

fn supported_video_names(spec: &ContainerSpec) -> Vec<&'static str> {
    crate::dib::VIDEO_FORMATS
        .iter()
        .copied()
        .filter(|n| video_mapping(n).map(|v| encoder_allowed(spec.allowed_video, v.encoder)).unwrap_or(false))
        .collect()
}

fn supported_audio_names(spec: &ContainerSpec) -> Vec<&'static str> {
    crate::dib::AUDIO_FORMATS
        .iter()
        .copied()
        .filter(|n| audio_mapping(n).map(|a| encoder_allowed(spec.allowed_audio, a.encoder)).unwrap_or(false))
        .collect()
}

fn unsupported_container_error(canonical: &str) -> DibError {
    let reason = UNSUPPORTED_CONTAINER_NOTES
        .iter()
        .find(|(n, _)| *n == canonical)
        .map(|(_, r)| *r)
        .unwrap_or("no FFmpeg muxer mapping in this backend");
    DibError::Unsupported(format!("container '{canonical}' is not supported by the FFmpeg DIB backend: {reason}"))
}

fn canonical_video(raw: &str) -> Result<String, DibError> {
    let t = raw.trim();
    crate::dib::lookup(&crate::dib::VIDEO_FORMATS, t)
        .map(|s| s.to_string())
        .ok_or_else(|| DibError::BadRequest(format!("video_codec '{raw}' is not a DIB catalog video format")))
}

fn canonical_audio(raw: &str) -> Result<String, DibError> {
    let t = raw.trim();
    crate::dib::lookup(&crate::dib::AUDIO_FORMATS, t)
        .map(|s| s.to_string())
        .ok_or_else(|| DibError::BadRequest(format!("audio_codec '{raw}' is not a DIB catalog audio format")))
}

fn profile_for(container: &str, vk: VariantKind, pkg_profile: Option<&str>) -> String {
    if let Some(p) = pkg_profile {
        return p.to_string();
    }
    match (container, vk) {
        ("HLS", VariantKind::Hls { fmp4: false, live: false }) => "hls_vod_mpegts",
        ("HLS", VariantKind::Hls { fmp4: false, live: true }) => "hls_live_mpegts",
        ("HLS", VariantKind::Hls { fmp4: true, live: false }) => "cmaf_vod_fmp4",
        ("HLS", VariantKind::Hls { fmp4: true, live: true }) => "cmaf_live_fmp4",
        ("DASH", VariantKind::Dash { live: false }) => "dash_vod",
        ("DASH", VariantKind::Dash { live: true }) => "dash_live",
        ("MSS", _) => "smooth_streaming",
        _ => return container.to_string(),
    }
    .to_string()
}

#[derive(Debug, Clone)]
struct ResolvedPlan {
    package: Option<String>,
    container: String,
    profile: String,
    muxer: &'static str,
    variant_kind: VariantKind,
    video_only: bool,
    audio_only: bool,
    video: Option<(String, VideoEnc)>,
    audio: Option<(String, AudioEnc)>,
    spec: &'static ContainerSpec,
    notes: Vec<String>,
}

impl ResolvedPlan {
    fn video_json(&self, caps: Option<&FfmpegCaps>) -> Value {
        match &self.video {
            Some((dib, enc)) => json!({
                "format": dib,
                "encoder": enc.encoder,
                "args": enc.args,
                "pix_fmt": enc.pix_fmt,
                "encoder_available": caps.map(|c| c.available && c.encoders.contains(enc.encoder)),
            }),
            None => Value::Null,
        }
    }
    fn audio_json(&self, caps: Option<&FfmpegCaps>) -> Value {
        match &self.audio {
            Some((dib, enc)) => json!({
                "format": dib,
                "encoder": enc.encoder,
                "args": enc.args,
                "encoder_available": caps.map(|c| c.available && c.encoders.contains(enc.encoder)),
            }),
            None => Value::Null,
        }
    }
    fn to_json(&self, caps: Option<&FfmpegCaps>) -> Value {
        json!({
            "supported": true,
            "package": self.package,
            "container": self.container,
            "profile": self.profile,
            "muxer": self.muxer,
            "muxer_available": caps.map(|c| c.available && c.muxers.contains(self.muxer)),
            "video_only": self.video_only,
            "audio_only": self.audio_only,
            "video_codec": self.video_json(caps),
            "audio_codec": self.audio_json(caps),
            "defaults": { "video": self.spec.default_video, "audio": self.spec.default_audio },
            "supported_video_formats": supported_video_names(self.spec),
            "supported_audio_formats": supported_audio_names(self.spec),
            "notes": self.notes,
        })
    }
}

fn resolve_plan(
    package: Option<&str>,
    container: Option<&str>,
    video: Option<&str>,
    audio: Option<&str>,
    caps: Option<&FfmpegCaps>,
) -> Result<ResolvedPlan, DibError> {
    let pkg_raw = package.map(str::trim).filter(|s| !s.is_empty());
    let ctr_raw = container.map(str::trim).filter(|s| !s.is_empty());
    let pkg_spec: Option<PackageSpec> = match pkg_raw {
        Some(raw) => {
            let canonical = match crate::dib::lookup(&crate::dib::PACKAGE_TYPES, raw) {
                Some(c) => c,
                None => {
                    return Err(DibError::BadRequest(format!(
                        "package '{raw}' is not a DIB catalog package type; valid package types: {}",
                        crate::dib::PACKAGE_TYPES.join(", ")
                    )));
                }
            };
            match PACKAGES.iter().find(|p| p.name == canonical) {
                Some(p) => Some(*p),
                None => {
                    let reason = UNSUPPORTED_PACKAGES
                        .iter()
                        .find(|(n, _)| *n == canonical)
                        .map(|(_, r)| *r)
                        .unwrap_or("no FFmpeg mapping");
                    return Err(DibError::Unsupported(format!(
                        "package '{canonical}' is not supported by the FFmpeg DIB backend: {reason}"
                    )));
                }
            }
        }
        None => None,
    };
    let container_input = match ctr_raw {
        Some(raw) => match lookup_container(raw) {
            Some(c) => Some(c),
            None => {
                return Err(DibError::BadRequest(format!(
                    "container '{raw}' is not a DIB catalog container format; examples of supported containers: {}",
                    CONTAINERS.iter().map(|c| c.canonical).collect::<Vec<_>>().join(", ")
                )));
            }
        },
        None => None,
    };
    let (container_canonical, mut variant_kind, pkg_profile, pkg_name): (
        String,
        VariantKind,
        Option<&'static str>,
        Option<String>,
    ) = match (&pkg_spec, container_input) {
        (Some(p), Some(c)) => {
            if c != p.container {
                return Err(DibError::Unsupported(format!(
                    "package '{}' cannot produce container '{}' with the FFmpeg backend; its mapping uses container '{}'",
                    p.name, c, p.container
                )));
            }
            (
                p.container.to_string(),
                p.variant_kind,
                Some(p.profile),
                Some(p.name.to_string()),
            )
        }
        (Some(p), None) => (
            p.container.to_string(),
            p.variant_kind,
            Some(p.profile),
            Some(p.name.to_string()),
        ),
        (None, Some(c)) => {
            let spec = match container_spec(&c) {
                Some(s) => s,
                None => return Err(unsupported_container_error(&c)),
            };
            (c, spec.variant_kind, None, None)
        }
        (None, None) => {
            return Err(DibError::BadRequest(
                "package or container is required (DIB package type or container format)".into(),
            ));
        }
    };
    let spec = match container_spec(&container_canonical) {
        Some(s) => s,
        None => return Err(unsupported_container_error(&container_canonical)),
    };
    if pkg_spec.is_none() {
        variant_kind = spec.variant_kind;
    }
    let profile = profile_for(&container_canonical, variant_kind, pkg_profile);

    let video_input = video.map(str::trim).filter(|s| !s.is_empty());
    let audio_input = audio.map(str::trim).filter(|s| !s.is_empty());
    let video_none = video_input.map(|v| v.eq_ignore_ascii_case("none")).unwrap_or(false);
    let audio_none = audio_input.map(|v| v.eq_ignore_ascii_case("none")).unwrap_or(false);

    let video_opt: Option<String> = if spec.audio_only {
        if let Some(v) = video_input {
            if !video_none {
                return Err(DibError::Unsupported(format!(
                    "container '{}' is audio-only; video_codec '{}' is not supported",
                    container_canonical, v
                )));
            }
        }
        None
    } else if video_none {
        None
    } else {
        match video_input {
            Some(v) => Some(canonical_video(v)?),
            None => spec.default_video.map(|s| s.to_string()),
        }
    };

    let audio_opt: Option<String> = if spec.video_only {
        if let Some(a) = audio_input {
            if !audio_none {
                return Err(DibError::Unsupported(format!(
                    "container '{}' is video-only; audio_codec '{}' is not supported",
                    container_canonical, a
                )));
            }
        }
        None
    } else if audio_none {
        None
    } else {
        match audio_input {
            Some(a) => Some(canonical_audio(a)?),
            None => spec.default_audio.map(|s| s.to_string()),
        }
    };

    if spec.audio_only && audio_opt.is_none() {
        return Err(DibError::Unsupported(format!(
            "container '{}' is audio-only; audio_codec cannot be disabled",
            container_canonical
        )));
    }
    if spec.video_only && video_opt.is_none() {
        return Err(DibError::Unsupported(format!(
            "container '{}' is video-only; video_codec cannot be disabled",
            container_canonical
        )));
    }
    if !spec.audio_only && !spec.video_only && video_opt.is_none() && audio_opt.is_none() {
        return Err(DibError::Unsupported(format!(
            "container '{}' needs at least one of video_codec or audio_codec enabled",
            container_canonical
        )));
    }

    let mut notes: Vec<String> = Vec::new();
    if !spec.notes.is_empty() {
        notes.push(spec.notes.to_string());
    }

    let video = match video_opt {
        Some(dib) => {
            let enc = match video_mapping(&dib) {
                Some(e) => e,
                None => {
                    return Err(DibError::Unsupported(format!(
                        "video format '{}' has no FFmpeg encoder mapping in this backend",
                        dib
                    )));
                }
            };
            if !encoder_allowed(spec.allowed_video, enc.encoder) {
                return Err(DibError::Unsupported(format!(
                    "video format '{}' (FFmpeg encoder '{}') is not supported in container '{}'; supported video formats: {}",
                    dib,
                    enc.encoder,
                    container_canonical,
                    supported_video_names(spec).join(", ")
                )));
            }
            if let Some(c) = caps {
                if c.available && !c.encoders.contains(enc.encoder) {
                    return Err(DibError::Unsupported(format!(
                        "FFmpeg encoder '{}' required for video format '{}' is not available in this FFmpeg build",
                        enc.encoder, dib
                    )));
                }
            }
            Some((dib, enc))
        }
        None => None,
    };

    let audio = match audio_opt {
        Some(dib) => {
            let mut enc = match audio_mapping(&dib) {
                Some(e) => e,
                None => {
                    return Err(DibError::Unsupported(format!(
                        "audio format '{}' has no FFmpeg encoder mapping in this backend",
                        dib
                    )));
                }
            };
            if container_canonical == "AIFF" {
                enc.encoder = match enc.encoder {
                    "pcm_s16le" => "pcm_s16be",
                    "pcm_s24le" => "pcm_s24be",
                    "pcm_s32le" => "pcm_s32be",
                    "pcm_f32le" => "pcm_f32be",
                    "pcm_f64le" => "pcm_f64be",
                    other => other,
                };
                notes.push("AIFF uses big-endian PCM; little-endian PCM formats are mapped to their big-endian encoder".into());
            }
            if !encoder_allowed(spec.allowed_audio, enc.encoder) {
                return Err(DibError::Unsupported(format!(
                    "audio format '{}' (FFmpeg encoder '{}') is not supported in container '{}'; supported audio formats: {}",
                    dib,
                    enc.encoder,
                    container_canonical,
                    supported_audio_names(spec).join(", ")
                )));
            }
            if let Some(c) = caps {
                if c.available && !c.encoders.contains(enc.encoder) {
                    return Err(DibError::Unsupported(format!(
                        "FFmpeg encoder '{}' required for audio format '{}' is not available in this FFmpeg build",
                        enc.encoder, dib
                    )));
                }
            }
            Some((dib, enc))
        }
        None => None,
    };

    if let Some(c) = caps {
        if c.available && !c.muxers.contains(spec.muxer) {
            return Err(DibError::Unsupported(format!(
                "FFmpeg muxer '{}' required for container '{}' is not available in this FFmpeg build",
                spec.muxer, container_canonical
            )));
        }
    }
    match variant_kind {
        VariantKind::Dash { live: true } => notes.push(
            "DASH live/streaming mode: FFmpeg dash muxer runs with -streaming 1; a bounded encode that reaches EOF finalizes a static MPD".into(),
        ),
        VariantKind::Hls { live: true, .. } => notes.push(
            "HLS live mode: playlist is EVENT-style; a bounded encode that reaches EOF is finalized by FFmpeg with #EXT-X-ENDLIST".into(),
        ),
        _ => {}
    }

    Ok(ResolvedPlan {
        package: pkg_name,
        container: container_canonical,
        profile,
        muxer: spec.muxer,
        variant_kind,
        video_only: spec.video_only,
        audio_only: spec.audio_only,
        video,
        audio,
        spec,
        notes,
    })
}

fn capability_report(caps: &FfmpegCaps) -> Value {
    let packages: Vec<Value> = PACKAGES
        .iter()
        .map(|p| {
            let spec = container_spec(p.container);
            json!({
                "package": p.name,
                "supported": true,
                "container": p.container,
                "profile": p.profile,
                "muxer": spec.map(|s| s.muxer).unwrap_or(""),
                "muxer_available": caps.available && spec.map(|s| caps.muxers.contains(s.muxer)).unwrap_or(false),
                "default_video": spec.and_then(|s| s.default_video),
                "default_audio": spec.and_then(|s| s.default_audio),
                "description": p.description,
            })
        })
        .chain(UNSUPPORTED_PACKAGES.iter().map(|(n, r)| {
            json!({"package": n, "supported": false, "reason": r})
        }))
        .collect();
    let containers: Vec<Value> = CONTAINERS
        .iter()
        .map(|c| {
            json!({
                "container": c.canonical,
                "muxer": c.muxer,
                "extension": c.ext,
                "video_only": c.video_only,
                "audio_only": c.audio_only,
                "default_video": c.default_video,
                "default_audio": c.default_audio,
                "supported_video_formats": supported_video_names(c),
                "supported_audio_formats": supported_audio_names(c),
                "muxer_available": caps.available && caps.muxers.contains(c.muxer),
                "notes": c.notes,
            })
        })
        .collect();
    let unmapped_containers: Vec<&str> = crate::dib::CONTAINER_FORMATS
        .iter()
        .copied()
        .filter(|c| container_spec(c).is_none())
        .collect();
    let video: Vec<Value> = crate::dib::VIDEO_FORMATS
        .iter()
        .filter_map(|name| {
            video_mapping(name).map(|v| {
                json!({
                    "format": name,
                    "encoder": v.encoder,
                    "args": v.args,
                    "pix_fmt": v.pix_fmt,
                    "encoder_available": caps.available && caps.encoders.contains(v.encoder),
                })
            })
        })
        .collect();
    let unmapped_video: Vec<&str> = crate::dib::VIDEO_FORMATS
        .iter()
        .copied()
        .filter(|n| video_mapping(n).is_none())
        .collect();
    let audio: Vec<Value> = crate::dib::AUDIO_FORMATS
        .iter()
        .filter_map(|name| {
            audio_mapping(name).map(|a| {
                json!({
                    "format": name,
                    "encoder": a.encoder,
                    "args": a.args,
                    "encoder_available": caps.available && caps.encoders.contains(a.encoder),
                })
            })
        })
        .collect();
    let unmapped_audio: Vec<&str> = crate::dib::AUDIO_FORMATS
        .iter()
        .copied()
        .filter(|n| audio_mapping(n).is_none())
        .collect();
    let notes_map: BTreeMap<&str, &str> = UNSUPPORTED_CONTAINER_NOTES.iter().copied().collect();
    json!({
        "ok": true,
        "ffmpeg": {
            "available": caps.available,
            "version": caps.version,
            "error": caps.error,
            "encoder_count": caps.encoders.len(),
            "muxer_count": caps.muxers.len(),
        },
        "mappings": {
            "packages": packages,
            "supported_packages": PACKAGES.iter().map(|p| p.name).collect::<Vec<_>>(),
            "unsupported_packages": UNSUPPORTED_PACKAGES.iter().map(|(n, r)| json!({"package": n, "reason": r})).collect::<Vec<_>>(),
            "containers": containers,
            "supported_containers": CONTAINERS.iter().map(|c| c.canonical).collect::<Vec<_>>(),
            "unmapped_containers": unmapped_containers,
            "unsupported_container_notes": notes_map,
            "video": video,
            "unmapped_video_formats": unmapped_video,
            "audio": audio,
            "unmapped_audio_formats": unmapped_audio,
            "aliases": {"MP4": "MPEG4", "FMP4": "FragmentedMPEG4"},
        },
        "notes": [
            "Only identifiers present in the DIB catalog (src/dib.rs) are accepted; MP4 and FMP4 are convenience aliases for MPEG4 and FragmentedMPEG4.",
            "Mapping support is checked against `ffmpeg -muxers` and `ffmpeg -encoders` at request time; a mapped combination whose muxer or encoder is missing from the local FFmpeg build is rejected with 422.",
            "Live package mappings (HLS live, CMAF live, DASH live) emit EVENT playlists or streaming fragments while running; a bounded encode that reaches EOF is finalized by FFmpeg (HLS EVENT playlist gains #EXT-X-ENDLIST, DASH MPD is written as type=static).",
        ],
    })
}

// ---------------------------------------------------------------------------
// Input validation and ffprobe helpers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct InputSpec {
    arg: String,
    is_lavfi: bool,
}

fn validate_input(raw: &str) -> Result<InputSpec, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("input is required (file path, URL or lavfi:<graph>)".into());
    }
    if raw.chars().any(|c| c.is_control()) {
        return Err("input must not contain control characters".into());
    }
    if let Some(graph) = raw.strip_prefix("lavfi:") {
        let g = graph.trim();
        if g.is_empty() {
            return Err("lavfi input graph is empty".into());
        }
        return Ok(InputSpec { arg: g.to_string(), is_lavfi: true });
    }
    if let Some((scheme, rest)) = raw.split_once("://") {
        let scheme_l = scheme.to_ascii_lowercase();
        let allowed = ["http", "https", "rtmp", "rtmps", "srt", "udp", "rtp", "tcp", "file"];
        if !allowed.contains(&scheme_l.as_str()) {
            return Err(format!(
                "unsupported input URL scheme '{scheme}'; allowed schemes: http, https, rtmp, rtmps, srt, udp, rtp, tcp, file or lavfi:<graph>"
            ));
        }
        if rest.trim().is_empty() {
            return Err(format!("input URL '{raw}' has no address after '://'"));
        }
        return Ok(InputSpec { arg: raw.to_string(), is_lavfi: false });
    }
    if raw.starts_with('-') {
        return Err("input file path must not start with '-'".into());
    }
    let p = Path::new(raw);
    let abs = std::path::absolute(p).map_err(|e| format!("cannot resolve input path '{}': {e}", p.display()))?;
    if !abs.is_file() {
        return Err(format!("input file not found: {}", p.display()));
    }
    Ok(InputSpec { arg: abs.to_string_lossy().into_owned(), is_lavfi: false })
}

fn summarize_probe(v: &Value) -> Value {
    let fmt = &v["format"];
    let streams: Vec<Value> = v["streams"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|s| {
                    let mut o = serde_json::Map::new();
                    for key in [
                        "index", "codec_type", "codec_name", "codec_long_name", "profile", "width",
                        "height", "pix_fmt", "sample_aspect_ratio", "display_aspect_ratio",
                        "r_frame_rate", "avg_frame_rate", "time_base", "start_time", "duration",
                        "bit_rate", "nb_frames", "sample_rate", "channels", "channel_layout",
                    ] {
                        if let Some(val) = s.get(key) {
                            if !val.is_null() {
                                o.insert(key.to_string(), val.clone());
                            }
                        }
                    }
                    Value::Object(o)
                })
                .collect()
        })
        .unwrap_or_default();
    let mut format = serde_json::Map::new();
    for key in [
        "format_name", "format_long_name", "start_time", "duration", "size", "bit_rate",
        "nb_streams", "probe_score",
    ] {
        if let Some(val) = fmt.get(key) {
            if !val.is_null() {
                format.insert(key.to_string(), val.clone());
            }
        }
    }
    let video = streams.iter().filter(|s| s["codec_type"] == "video").count();
    let audio = streams.iter().filter(|s| s["codec_type"] == "audio").count();
    json!({
        "format": Value::Object(format),
        "streams": streams,
        "stream_count": streams.len(),
        "video_streams": video,
        "audio_streams": audio,
    })
}

fn probe_input(spec: &InputSpec, timeout: Duration) -> Result<Value, String> {
    let mut cmd = Command::new(ffprobe_bin());
    cmd.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]);
    if spec.is_lavfi {
        cmd.args(["-f", "lavfi", "-i"]).arg(&spec.arg);
    } else {
        cmd.arg("-i").arg(&spec.arg);
    }
    let out = run_command(&mut cmd, timeout)?;
    if out.timed_out {
        return Err(format!("ffprobe timed out after {} ms", timeout.as_millis()));
    }
    if !out.status.success() {
        return Err(format!(
            "ffprobe exit {}: {}",
            out.status.code().map(|c| c.to_string()).unwrap_or_else(|| "terminated".into()),
            tail(&String::from_utf8_lossy(&out.stderr), 500)
        ));
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("invalid ffprobe JSON: {e}"))?;
    Ok(summarize_probe(&v))
}

fn probe_media_file(path: &Path, timeout: Duration) -> Value {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let Some(name) = path.file_name() else {
        return json!({"ok": false, "error": "output file has no name"});
    };
    let mut cmd = Command::new(ffprobe_bin());
    cmd.current_dir(parent)
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(name);
    match run_command(&mut cmd, timeout) {
        Ok(out) if out.status.success() && !out.timed_out => {
            match serde_json::from_slice::<Value>(&out.stdout) {
                Ok(v) => {
                    let mut s = summarize_probe(&v);
                    s["ok"] = json!(true);
                    s
                }
                Err(e) => json!({"ok": false, "error": format!("invalid ffprobe JSON: {e}")}),
            }
        }
        Ok(out) if out.timed_out => json!({"ok": false, "error": format!("ffprobe timed out after {} ms", timeout.as_millis())}),
        Ok(out) => json!({
            "ok": false,
            "error": format!(
                "ffprobe exit {}: {}",
                out.status.code().map(|c| c.to_string()).unwrap_or_else(|| "terminated".into()),
                tail(&String::from_utf8_lossy(&out.stderr), 400)
            ),
        }),
        Err(e) => json!({"ok": false, "error": e}),
    }
}

// ---------------------------------------------------------------------------
// Probe request handler
// ---------------------------------------------------------------------------

fn optional_string(o: &serde_json::Map<String, Value>, key: &str) -> Result<Option<String>, DibError> {
    match o.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(DibError::BadRequest(format!("{key} must be a string"))),
    }
}

fn parse_timeout_ms(o: &serde_json::Map<String, Value>) -> Result<u64, DibError> {
    match o.get("timeout_ms") {
        None | Some(Value::Null) => Ok(DEFAULT_TIMEOUT_MS),
        Some(x) => match x.as_u64() {
            Some(n) if (MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS).contains(&n) => Ok(n),
            _ => Err(DibError::BadRequest(format!(
                "timeout_ms must be an integer {MIN_TIMEOUT_MS}..={MAX_TIMEOUT_MS}"
            ))),
        },
    }
}

/// `POST /api/dib/probe`: capability/mapping report, optional mapping resolution
/// (`package`/`container`/`video_codec`/`audio_codec`) and optional input probe (`input`).
pub fn probe_request(body: &Value) -> Result<Value, DibError> {
    let Some(o) = body.as_object() else {
        return Err(DibError::BadRequest("body must be a JSON object".into()));
    };
    for key in o.keys() {
        if !["input", "package", "container", "video_codec", "audio_codec", "timeout_ms"].contains(&key.as_str()) {
            return Err(DibError::BadRequest(format!("unknown probe field '{key}'")));
        }
    }
    let caps = probe_ffmpeg_caps();
    let mut out = capability_report(&caps);
    let has_mapping = ["package", "container", "video_codec", "audio_codec"]
        .iter()
        .any(|k| o.get(*k).map(|v| !v.is_null()).unwrap_or(false));
    if has_mapping {
        let package = optional_string(o, "package")?;
        let container = optional_string(o, "container")?;
        let video = optional_string(o, "video_codec")?;
        let audio = optional_string(o, "audio_codec")?;
        let mapping = match resolve_plan(
            package.as_deref(),
            container.as_deref(),
            video.as_deref(),
            audio.as_deref(),
            Some(&caps),
        ) {
            Ok(plan) => plan.to_json(Some(&caps)),
            Err(e) => json!({"supported": false, "code": e.code(), "error": e.message()}),
        };
        out["mapping"] = mapping;
    }
    let input_opt = optional_string(o, "input")?;
    if let Some(raw_input) = input_opt.filter(|s| !s.trim().is_empty()) {
        let timeout_ms = parse_timeout_ms(o)?;
        let spec = validate_input(&raw_input).map_err(|e| DibError::BadRequest(format!("input: {e}")))?;
        let probe = probe_input(&spec, Duration::from_millis(timeout_ms))
            .map_err(|e| DibError::Failed(format!("ffprobe failed: {e}")))?;
        out["input"] = json!({
            "source": raw_input,
            "lavfi": spec.is_lavfi,
            "probe": probe,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Encode request parsing / command building / execution
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct VariantSpec {
    name: String,
    width: Option<u32>,
    height: Option<u32>,
    video_bitrate: Option<String>,
}

struct EncodeRequest {
    raw_input: String,
    input: InputSpec,
    plan: ResolvedPlan,
    out_dir: PathBuf,
    duration_secs: Option<f64>,
    timeout_ms: u64,
    segment_duration: f64,
    video_bitrate: Option<String>,
    audio_bitrate: Option<String>,
    variants: Vec<VariantSpec>,
}

fn parse_bitrate_bps(s: &str) -> Option<u64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let (num, mult) = match t.chars().last()? {
        'k' | 'K' => (&t[..t.len() - 1], 1000u64),
        'm' | 'M' => (&t[..t.len() - 1], 1_000_000u64),
        _ => (t, 1u64),
    };
    if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n: u64 = num.parse().ok()?;
    if n == 0 {
        return None;
    }
    Some(n.saturating_mul(mult))
}

fn parse_bitrate_value(v: Option<&Value>, label: &str) -> Result<Option<String>, DibError> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.len() <= 16
                && t.chars().all(|c| c.is_ascii_digit() || matches!(c, 'k' | 'K' | 'm' | 'M'))
            {
                if let Some(bps) = parse_bitrate_bps(t) {
                    if bps <= 1_000_000_000 {
                        return Ok(Some(t.to_string()));
                    }
                }
            }
            Err(DibError::BadRequest(format!("{label} must look like 800k, 2M or 1500000")))
        }
        Some(_) => Err(DibError::BadRequest(format!(
            "{label} must be a string such as 800k or 1500000"
        ))),
    }
}

fn optional_even_dim(
    vo: &serde_json::Map<String, Value>,
    idx: usize,
    key: &str,
) -> Result<Option<u32>, DibError> {
    match vo.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => match x.as_u64() {
            Some(n) if (16..=7680).contains(&n) && n % 2 == 0 => Ok(Some(n as u32)),
            _ => Err(DibError::BadRequest(format!(
                "variants[{idx}].{key} must be an even integer 16..=7680"
            ))),
        },
    }
}

fn parse_variants(o: &serde_json::Map<String, Value>) -> Result<Vec<VariantSpec>, DibError> {
    let Some(v) = o.get("variants") else {
        return Ok(Vec::new());
    };
    if v.is_null() {
        return Ok(Vec::new());
    }
    let Some(arr) = v.as_array() else {
        return Err(DibError::BadRequest("variants must be an array of objects".into()));
    };
    if arr.is_empty() || arr.len() > MAX_VARIANTS {
        return Err(DibError::BadRequest(format!(
            "variants must contain 1..={MAX_VARIANTS} entries"
        )));
    }
    let mut out = Vec::new();
    let mut names = BTreeSet::new();
    for (i, item) in arr.iter().enumerate() {
        let Some(vo) = item.as_object() else {
            return Err(DibError::BadRequest(format!("variants[{i}] must be an object")));
        };
        for key in vo.keys() {
            if !["name", "width", "height", "video_bitrate"].contains(&key.as_str()) {
                return Err(DibError::BadRequest(format!(
                    "variants[{i}] has unknown field '{key}'"
                )));
            }
        }
        let name = match vo.get("name") {
            None | Some(Value::Null) => format!("v{i}"),
            Some(Value::String(s)) => s.trim().to_string(),
            Some(_) => return Err(DibError::BadRequest(format!("variants[{i}].name must be a string"))),
        };
        if name.is_empty()
            || name.len() > 24
            || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(DibError::BadRequest(format!(
                "variants[{i}].name must be 1..=24 characters of [A-Za-z0-9_-]"
            )));
        }
        if !names.insert(name.clone()) {
            return Err(DibError::BadRequest(format!(
                "variants[{i}].name '{name}' is duplicated"
            )));
        }
        let width = optional_even_dim(vo, i, "width")?;
        let height = optional_even_dim(vo, i, "height")?;
        let video_bitrate = parse_bitrate_value(vo.get("video_bitrate"), &format!("variants[{i}].video_bitrate"))?;
        out.push(VariantSpec { name, width, height, video_bitrate });
    }
    Ok(out)
}

fn fmt_secs(v: f64) -> String {
    if (v.fract()).abs() < 1e-9 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn single_output_name(spec: &ContainerSpec) -> String {
    if let Some(pattern) = spec.image_pattern {
        return pattern.to_string();
    }
    if spec.canonical == "MSS" {
        return "ism".to_string();
    }
    format!("output.{}", spec.ext)
}

fn variant_scale_filter(v: &VariantSpec) -> Option<String> {
    match (v.width, v.height) {
        (Some(w), Some(h)) => Some(format!("scale={w}:{h}")),
        (Some(w), None) => Some(format!("scale={w}:-2")),
        (None, Some(h)) => Some(format!("scale=-2:{h}")),
        (None, None) => None,
    }
}

fn variant_bandwidth(req: &EncodeRequest, v: &VariantSpec) -> u64 {
    let video_bps = v
        .video_bitrate
        .as_deref()
        .or(req.video_bitrate.as_deref())
        .and_then(parse_bitrate_bps)
        .unwrap_or(if req.plan.video.is_some() { 800_000 } else { 0 });
    let audio_bps = req
        .audio_bitrate
        .as_deref()
        .and_then(parse_bitrate_bps)
        .unwrap_or(if req.plan.audio.is_some() { 128_000 } else { 0 });
    video_bps.saturating_add(audio_bps)
}

/// Build the FFmpeg argument array for one pass (no shell interpolation anywhere).
fn build_pass_args(req: &EncodeRequest, variant: Option<&VariantSpec>, output_target: &str) -> Vec<String> {
    let plan = &req.plan;
    let mut a: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-y".into(),
    ];
    if req.input.is_lavfi {
        a.extend(["-f".to_string(), "lavfi".to_string(), "-i".to_string(), req.input.arg.clone()]);
    } else {
        a.extend(["-i".to_string(), req.input.arg.clone()]);
    }
    if let Some(d) = req.duration_secs {
        a.extend(["-t".to_string(), fmt_secs(d)]);
    }
    let video_on = plan.video.is_some();
    let audio_on = plan.audio.is_some();
    if video_on {
        a.extend(["-map".to_string(), "0:v:0".to_string()]);
    } else {
        a.push("-vn".to_string());
    }
    if audio_on {
        let spec = if video_on { "0:a:0?" } else { "0:a:0" };
        a.extend(["-map".to_string(), spec.to_string()]);
    } else {
        a.push("-an".to_string());
    }
    if let Some((_dib, enc)) = &plan.video {
        if let Some(v) = variant {
            if let Some(vf) = variant_scale_filter(v) {
                a.extend(["-vf".to_string(), vf]);
            }
        }
        a.extend(["-c:v".to_string(), enc.encoder.to_string()]);
        for arg in enc.args {
            a.push((*arg).to_string());
        }
        let pix = if plan.container == "MXF" && enc.encoder == "mpeg2video" {
            Some("yuv422p")
        } else {
            enc.pix_fmt
        };
        if let Some(p) = pix {
            a.extend(["-pix_fmt".to_string(), p.to_string()]);
        }
        let bitrate = variant
            .and_then(|v| v.video_bitrate.clone())
            .or_else(|| req.video_bitrate.clone());
        if let Some(b) = bitrate {
            a.extend(["-b:v".to_string(), b]);
        }
    }
    if let Some((_dib, enc)) = &plan.audio {
        a.extend(["-c:a".to_string(), enc.encoder.to_string()]);
        for arg in enc.args {
            a.push((*arg).to_string());
        }
        if plan.container == "MXF" && enc.encoder.starts_with("pcm_") {
            a.extend(["-ar".to_string(), "48000".to_string()]);
        }
        if let Some(b) = &req.audio_bitrate {
            if !enc.encoder.starts_with("pcm_") && enc.encoder != "flac" && enc.encoder != "libopencore_amrnb" {
                a.extend(["-b:a".to_string(), b.clone()]);
            }
        }
    }
    match plan.variant_kind {
        VariantKind::Hls { fmp4, live } => {
            a.extend([
                "-f".to_string(),
                "hls".to_string(),
                "-hls_time".to_string(),
                fmt_secs(req.segment_duration),
                "-hls_playlist_type".to_string(),
                if live { "event" } else { "vod" }.to_string(),
                "-hls_list_size".to_string(),
                "0".to_string(),
                "-hls_segment_type".to_string(),
                if fmp4 { "fmp4" } else { "mpegts" }.to_string(),
            ]);
            let dir_prefix = variant.map(|v| format!("{}/", v.name)).unwrap_or_default();
            if fmp4 {
                a.extend(["-hls_fmp4_init_filename".to_string(), "init.mp4".to_string()]);
                a.extend(["-hls_segment_filename".to_string(), format!("{dir_prefix}seg_%05d.m4s")]);
            } else {
                a.extend(["-hls_segment_filename".to_string(), format!("{dir_prefix}seg_%05d.ts")]);
            }
            a.push(output_target.to_string());
        }
        VariantKind::Dash { live } => {
            a.extend([
                "-f".to_string(),
                "dash".to_string(),
                "-seg_duration".to_string(),
                fmt_secs(req.segment_duration),
                "-use_template".to_string(),
                "1".to_string(),
                "-use_timeline".to_string(),
                "1".to_string(),
            ]);
            if live {
                a.extend(["-streaming".to_string(), "1".to_string()]);
            }
            a.extend([
                "-init_seg_name".to_string(),
                "init-$RepresentationID$.m4s".to_string(),
                "-media_seg_name".to_string(),
                "chunk-$RepresentationID$-$Number%05d$.m4s".to_string(),
            ]);
            a.push(output_target.to_string());
        }
        VariantKind::Single => {
            for flag in plan.spec.flags {
                a.push((*flag).to_string());
            }
            a.extend(["-f".to_string(), plan.spec.muxer.to_string()]);
            a.push(output_target.to_string());
        }
    }
    a
}

struct PassOutcome {
    args: Vec<String>,
    elapsed_ms: u64,
}

fn run_ffmpeg_pass(cwd: &Path, args: &[String], timeout: Duration) -> Result<PassOutcome, DibError> {
    let mut cmd = Command::new(ffmpeg_bin());
    cmd.current_dir(cwd).args(args);
    let started = Instant::now();
    let out = run_command(&mut cmd, timeout).map_err(|e| DibError::Failed(format!("run ffmpeg: {e}")))?;
    let elapsed_ms = started.elapsed().as_millis() as u64;
    if out.timed_out {
        return Err(DibError::Failed(format!(
            "ffmpeg timed out after {} ms",
            timeout.as_millis()
        )));
    }
    if !out.status.success() {
        let code = out
            .status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "terminated".into());
        return Err(DibError::Failed(format!(
            "ffmpeg failed (exit {code}): {}",
            tail(&String::from_utf8_lossy(&out.stderr), 800)
        )));
    }
    Ok(PassOutcome { args: args.to_vec(), elapsed_ms })
}

fn collect_files(root: &Path) -> std::io::Result<Vec<(String, PathBuf)>> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out)?;
            } else if path.is_file() {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((rel, path));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(root, root, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn cleanup_out_dir(path: &Path, created: bool) {
    if created {
        let _ = std::fs::remove_dir_all(path);
    } else if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let _ = std::fs::remove_dir_all(&p);
            } else {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
}

fn sniff_kind(b: &[u8]) -> &'static str {
    if b.starts_with(b"#EXTM3U") {
        return "hls-playlist";
    }
    let head_txt = String::from_utf8_lossy(&b[..b.len().min(32)]).to_ascii_lowercase();
    if head_txt.starts_with("<?xml") || head_txt.contains("<mpd") || head_txt.contains("smoothstreamingmedia") {
        return "xml-manifest";
    }
    if b.len() >= 8 && matches!(&b[4..8], b"ftyp" | b"styp" | b"moov" | b"moof") {
        return match &b[4..8] {
            b"ftyp" => "mp4",
            b"styp" | b"moof" => "fmp4-segment",
            _ => "mov/mp4",
        };
    }
    if b.starts_with(b"\x1a\x45\xdf\xa3") {
        return "matroska/webm";
    }
    if b.starts_with(b"GIF8") {
        return "gif";
    }
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return "png";
    }
    if b.starts_with(b"RIFF") && b.len() >= 12 {
        return match &b[8..12] {
            b"WAVE" => "wav",
            b"AVI " => "avi",
            _ => "riff",
        };
    }
    if b.starts_with(b"riff\x2e\x91\xcf\x11") {
        return "w64";
    }
    if b.starts_with(b"fLaC") {
        return "flac";
    }
    if b.starts_with(b"OggS") {
        return "ogg";
    }
    if b.starts_with(b"FLV") {
        return "flv";
    }
    if b.starts_with(b"FORM") {
        return "aiff";
    }
    if b.starts_with(b"caff") {
        return "caf";
    }
    if b.starts_with(b"YUV4MPEG2") {
        return "yuv4mpeg";
    }
    if b.starts_with(b"SDPX") || b.starts_with(b"XPDS") {
        return "dpx";
    }
    if b.starts_with(b"II*\x00") || b.starts_with(b"MM\x00*") {
        return "tiff";
    }
    if b.starts_with(b"BM") {
        return "bmp";
    }
    if b.starts_with(b"ID3") || (b.len() >= 2 && b[0] == 0xff && (b[1] & 0xe0) == 0xe0) {
        return "mp3-or-adts";
    }
    if b.starts_with(b"\x30\x26\xb2\x75") {
        return "asf/wmv";
    }
    if b.starts_with(b"#!AMR") {
        return "amr";
    }
    if b.starts_with(b"\x06\x0e\x2b\x34") {
        return "mxf";
    }
    if b.starts_with(&[0, 0, 1, 0xba]) {
        return "mpeg-ps";
    }
    if b.starts_with(&[0, 0, 1, 0xb3]) {
        return "mpeg-video";
    }
    if b.starts_with(&[0, 0, 0, 1]) {
        return "raw-video";
    }
    if b.first() == Some(&0x47) {
        return "mpeg-ts";
    }
    if b.starts_with(b"\x0b\x77") {
        return "ac3";
    }
    "unknown"
}

fn read_magic(path: &Path) -> Value {
    let mut buf = [0u8; 32];
    let n = std::fs::File::open(path)
        .and_then(|mut f| f.read(&mut buf))
        .unwrap_or(0);
    let bytes = &buf[..n];
    let show = bytes.len().min(8);
    let hex: String = bytes[..show].iter().map(|b| format!("{b:02x}")).collect();
    let ascii: String = bytes[..show]
        .iter()
        .map(|&b| if (32..127).contains(&b) { b as char } else { '.' })
        .collect();
    json!({"hex": hex, "ascii": ascii, "kind": sniff_kind(bytes)})
}

fn is_image_ext(ext: &str) -> bool {
    matches!(ext, "dpx" | "png" | "tiff" | "tif" | "bmp")
}

fn is_probe_ext(ext: &str) -> bool {
    matches!(
        ext,
        "mp4" | "mxf" | "mov" | "avi" | "mkv" | "webm" | "flv" | "asf" | "gif" | "wav" | "w64"
            | "aiff" | "caf" | "aac" | "mp3" | "ac3" | "flac" | "amr" | "pcm" | "y4m" | "yuv"
            | "m2v" | "m1v" | "h264" | "hevc" | "mpg" | "m3u8" | "mpd" | "ts"
    )
}

fn inspect_manifest_file(rel: &str, path: &Path) -> Option<Value> {
    let lower = rel.to_ascii_lowercase();
    let is_smooth_manifest = rel == "Manifest" || rel.ends_with("/Manifest");
    if !(lower.ends_with(".m3u8") || lower.ends_with(".mpd") || is_smooth_manifest) {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    if lower.ends_with(".m3u8") {
        let master = crate::push::parse_master_playlist(&text);
        let playlist_type = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("#EXT-X-PLAYLIST-TYPE:").map(|s| s.trim().to_string()));
        let has_endlist = text.lines().any(|l| l.trim() == "#EXT-X-ENDLIST");
        let target_duration = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("#EXT-X-TARGETDURATION:").and_then(|s| s.trim().parse::<f64>().ok()));
        let uri_count = text
            .lines()
            .filter(|l| {
                let l = l.trim();
                !l.is_empty() && !l.starts_with('#')
            })
            .count();
        return Some(json!({
            "kind": "hls",
            "is_master": master.is_master,
            "variant_uris": master.variant_uris,
            "media_uris": master.media_uris,
            "uri_count": uri_count,
            "playlist_type": playlist_type,
            "has_endlist": has_endlist,
            "target_duration": target_duration,
            "has_map": text.lines().any(|l| l.trim().starts_with("#EXT-X-MAP:")),
        }));
    }
    if lower.ends_with(".mpd") {
        let tpl = crate::push::parse_mpd_segment_template(&text);
        let manifest_type = if text.contains("type=\"dynamic\"") {
            Some("dynamic")
        } else if text.contains("type=\"static\"") {
            Some("static")
        } else {
            None
        };
        let segment_template = match tpl {
            Some((init, media)) => json!({"initialization": init, "media": media}),
            None => Value::Null,
        };
        return Some(json!({
            "kind": "dash",
            "manifest_type": manifest_type,
            "segment_template": segment_template,
            "has_representation": text.contains("<Representation"),
            "has_adaptation_set": text.contains("<AdaptationSet"),
        }));
    }
    Some(json!({
        "kind": "smoothstreaming",
        "ism_manifest": text.contains("SmoothStreamingMedia"),
        "bytes": text.len(),
    }))
}

fn absorb_probe(
    p: &Value,
    formats: &mut BTreeSet<String>,
    video: &mut BTreeSet<String>,
    audio: &mut BTreeSet<String>,
    types: &mut BTreeSet<String>,
    ok: &mut usize,
    failed: &mut usize,
) {
    if p["ok"] == true {
        *ok += 1;
        if let Some(f) = p["format"]["format_name"].as_str() {
            for part in f.split(',') {
                formats.insert(part.to_string());
            }
        }
        if let Some(arr) = p["streams"].as_array() {
            for s in arr {
                if let Some(t) = s["codec_type"].as_str() {
                    types.insert(t.to_string());
                }
                match s["codec_type"].as_str() {
                    Some("video") => {
                        if let Some(c) = s["codec_name"].as_str() {
                            video.insert(c.to_string());
                        }
                    }
                    Some("audio") => {
                        if let Some(c) = s["codec_name"].as_str() {
                            audio.insert(c.to_string());
                        }
                    }
                    _ => {}
                }
            }
        }
    } else {
        *failed += 1;
    }
}

fn run_encode(req: &EncodeRequest, caps: &FfmpegCaps) -> Result<Value, DibError> {
    let plan = &req.plan;
    let out_dir = &req.out_dir;
    let timeout = Duration::from_millis(req.timeout_ms);
    let mut passes: Vec<Value> = Vec::new();
    let mut variants_report: Vec<Value> = Vec::new();
    let mut master_playlist: Option<String> = None;
    let mut warnings: Vec<String> = Vec::new();

    match plan.variant_kind {
        VariantKind::Hls { fmp4, .. } if !req.variants.is_empty() => {
            for v in &req.variants {
                let dir = out_dir.join(&v.name);
                std::fs::create_dir_all(&dir)
                    .map_err(|e| DibError::Failed(format!("create variant dir '{}': {e}", dir.display())))?;
                let playlist = format!("{}/playlist.m3u8", v.name);
                let args = build_pass_args(req, Some(v), &playlist);
                let pass = run_ffmpeg_pass(out_dir, &args, timeout)?;
                passes.push(json!({"variant": v.name, "args": pass.args, "elapsed_ms": pass.elapsed_ms}));
                let bw = variant_bandwidth(req, v);
                variants_report.push(json!({
                    "name": v.name,
                    "playlist": playlist,
                    "width": v.width,
                    "height": v.height,
                    "video_bitrate": v.video_bitrate.clone().or_else(|| req.video_bitrate.clone()),
                    "bandwidth_bps": bw,
                }));
            }
            let version = if fmp4 { 7 } else { 3 };
            let mut master = format!("#EXTM3U\n#EXT-X-VERSION:{version}\n");
            for (v, rep) in req.variants.iter().zip(variants_report.iter()) {
                let mut attrs = vec![format!("BANDWIDTH={}", rep["bandwidth_bps"].as_u64().unwrap_or(0))];
                if let (Some(w), Some(h)) = (v.width, v.height) {
                    attrs.push(format!("RESOLUTION={w}x{h}"));
                }
                attrs.push(format!("NAME=\"{}\"", v.name));
                master.push_str(&format!(
                    "#EXT-X-STREAM-INF:{}\n{}/playlist.m3u8\n",
                    attrs.join(","),
                    v.name
                ));
            }
            std::fs::write(out_dir.join("master.m3u8"), &master)
                .map_err(|e| DibError::Failed(format!("write master.m3u8: {e}")))?;
            master_playlist = Some("master.m3u8".to_string());
        }
        _ => {
            let output_target = match plan.variant_kind {
                VariantKind::Hls { .. } => "index.m3u8".to_string(),
                VariantKind::Dash { .. } => "index.mpd".to_string(),
                VariantKind::Single => single_output_name(plan.spec),
            };
            let args = build_pass_args(req, None, &output_target);
            let pass = run_ffmpeg_pass(out_dir, &args, timeout)?;
            passes.push(json!({"args": pass.args, "elapsed_ms": pass.elapsed_ms}));
            if !output_target.contains('%') && !out_dir.join(&output_target).exists() {
                return Err(DibError::Failed(format!(
                    "ffmpeg exited successfully but did not produce '{}'",
                    output_target
                )));
            }
        }
    }

    let files = collect_files(out_dir).map_err(|e| DibError::Failed(format!("collect outputs: {e}")))?;
    if files.is_empty() {
        return Err(DibError::Failed("ffmpeg produced no output files".into()));
    }
    if let Some(master) = &master_playlist {
        if !out_dir.join(master).is_file() {
            return Err(DibError::Failed("master playlist was not written".into()));
        }
    }

    let probe_timeout = Duration::from_millis(req.timeout_ms.clamp(MIN_TIMEOUT_MS, 10_000));
    let mut file_entries: Vec<Value> = Vec::new();
    let mut probe_ok = 0usize;
    let mut probe_failed = 0usize;
    let mut probe_skipped = 0usize;
    let mut formats: BTreeSet<String> = BTreeSet::new();
    let mut video_codecs: BTreeSet<String> = BTreeSet::new();
    let mut audio_codecs: BTreeSet<String> = BTreeSet::new();
    let mut stream_types: BTreeSet<String> = BTreeSet::new();
    let mut probed_image_exts: BTreeSet<String> = BTreeSet::new();
    let mut natives = serde_json::Map::new();
    let mut is_smooth = false;

    for (rel, abs) in &files {
        let size = std::fs::metadata(abs).map(|m| m.len()).unwrap_or(0);
        let magic = read_magic(abs);
        let ext = abs
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut entry = json!({"path": rel, "size_bytes": size, "magic": magic});
        if let Some(native) = inspect_manifest_file(rel, abs) {
            entry["native"] = native.clone();
            natives.insert(rel.clone(), native);
            if rel == "Manifest" || rel.ends_with("/Manifest") {
                is_smooth = true;
            }
        }
        if ext == "m4s" {
            entry["probed"] = json!(false);
            entry["note"] = json!("media segment (covered by playlist/MPD probe)");
            probe_skipped += 1;
        } else if is_image_ext(&ext) {
            if probed_image_exts.insert(ext.clone()) {
                let p = probe_media_file(abs, probe_timeout);
                absorb_probe(
                    &p,
                    &mut formats,
                    &mut video_codecs,
                    &mut audio_codecs,
                    &mut stream_types,
                    &mut probe_ok,
                    &mut probe_failed,
                );
                entry["probed"] = json!(true);
                entry["ffprobe"] = p;
            } else {
                entry["probed"] = json!(false);
                entry["note"] = json!("additional image-sequence frame (first frame probed)");
                probe_skipped += 1;
            }
        } else if is_probe_ext(&ext) {
            let p = probe_media_file(abs, probe_timeout);
            absorb_probe(
                &p,
                &mut formats,
                &mut video_codecs,
                &mut audio_codecs,
                &mut stream_types,
                &mut probe_ok,
                &mut probe_failed,
            );
            if p["ok"] != true {
                warnings.push(format!(
                    "ffprobe failed for {}: {}",
                    rel,
                    p["error"].as_str().unwrap_or("unknown error")
                ));
            }
            entry["probed"] = json!(true);
            entry["ffprobe"] = p;
        } else {
            entry["probed"] = json!(false);
            entry["note"] = json!("not a probed media file (manifest/fragment/auxiliary output)");
            probe_skipped += 1;
        }
        file_entries.push(entry);
    }

    let verified = probe_failed == 0 && (probe_ok > 0 || is_smooth);
    if is_smooth && probe_ok == 0 {
        warnings.push("smoothstreaming output has no single probeable media file; verified from Manifest and fragment files".into());
    }
    Ok(json!({
        "ok": true,
        "verified": verified,
        "out_dir": out_dir.display().to_string(),
        "package": plan.package,
        "container": plan.container,
        "profile": plan.profile,
        "muxer": plan.muxer,
        "mapping": plan.to_json(Some(caps)),
        "input": {"source": req.raw_input, "lavfi": req.input.is_lavfi},
        "duration_secs": req.duration_secs,
        "segment_duration": req.segment_duration,
        "master_playlist": master_playlist,
        "variants": if variants_report.is_empty() { Value::Null } else { json!(variants_report) },
        "passes": passes,
        "files": file_entries,
        "manifests": Value::Object(natives),
        "probe_summary": {
            "probed_files": probe_ok + probe_failed,
            "probe_ok": probe_ok,
            "probe_failed": probe_failed,
            "skipped_files": probe_skipped,
            "formats": formats.into_iter().collect::<Vec<_>>(),
            "stream_types": stream_types.into_iter().collect::<Vec<_>>(),
            "video_codecs": video_codecs.into_iter().collect::<Vec<_>>(),
            "audio_codecs": audio_codecs.into_iter().collect::<Vec<_>>(),
        },
        "warnings": warnings,
    }))
}

/// `POST /api/dib/encode`: encode `input` (file path, URL or `lavfi:<graph>`) using the
/// resolved DIB package/container/codec mapping into a new or empty `out_dir`.
pub fn encode_request(body: &Value) -> Result<Value, DibError> {
    let Some(o) = body.as_object() else {
        return Err(DibError::BadRequest("body must be a JSON object".into()));
    };
    const ALLOWED: &[&str] = &[
        "input", "package", "container", "video_codec", "audio_codec", "out_dir", "output_dir",
        "duration_secs", "timeout_ms", "segment_duration", "video_bitrate", "audio_bitrate",
        "variants",
    ];
    for key in o.keys() {
        if !ALLOWED.contains(&key.as_str()) {
            return Err(DibError::BadRequest(format!("unknown encode field '{key}'")));
        }
    }
    let raw_input = match o.get("input") {
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        None | Some(Value::Null) | Some(Value::String(_)) => {
            return Err(DibError::BadRequest(
                "input is required (file path, URL or lavfi:<graph>)".into(),
            ));
        }
        Some(_) => return Err(DibError::BadRequest("input must be a string".into())),
    };
    let input = validate_input(&raw_input).map_err(|e| DibError::BadRequest(format!("input: {e}")))?;
    let out_dir_raw = match o.get("out_dir").or_else(|| o.get("output_dir")) {
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        Some(Value::String(_)) | None | Some(Value::Null) => {
            return Err(DibError::BadRequest(
                "out_dir is required (a new or empty directory for the encoded outputs)".into(),
            ));
        }
        Some(_) => return Err(DibError::BadRequest("out_dir must be a string".into())),
    };
    if out_dir_raw.contains('\0') {
        return Err(DibError::BadRequest("out_dir must not contain NUL characters".into()));
    }
    let out_dir = PathBuf::from(&out_dir_raw);
    let package = optional_string(o, "package")?;
    let container = optional_string(o, "container")?;
    let video = optional_string(o, "video_codec")?;
    let audio = optional_string(o, "audio_codec")?;
    let timeout_ms = parse_timeout_ms(o)?;
    let duration_secs = match o.get("duration_secs") {
        None | Some(Value::Null) => {
            if input.is_lavfi {
                Some(1.0)
            } else {
                None
            }
        }
        Some(x) => match x.as_f64() {
            Some(n) if n.is_finite() && (0.1..=MAX_DURATION_SECS).contains(&n) => Some(n),
            _ => {
                return Err(DibError::BadRequest(format!(
                    "duration_secs must be a number 0.1..={MAX_DURATION_SECS}"
                )));
            }
        },
    };
    let segment_duration = match o.get("segment_duration") {
        None | Some(Value::Null) => DEFAULT_SEGMENT_DURATION,
        Some(x) => match x.as_f64() {
            Some(n) if n.is_finite() && (MIN_SEGMENT_DURATION..=MAX_SEGMENT_DURATION).contains(&n) => n,
            _ => {
                return Err(DibError::BadRequest(format!(
                    "segment_duration must be a number {MIN_SEGMENT_DURATION}..={MAX_SEGMENT_DURATION}"
                )));
            }
        },
    };
    let video_bitrate = parse_bitrate_value(o.get("video_bitrate"), "video_bitrate")?;
    let audio_bitrate = parse_bitrate_value(o.get("audio_bitrate"), "audio_bitrate")?;
    let variants = parse_variants(o)?;

    let caps = probe_ffmpeg_caps();
    let plan = resolve_plan(
        package.as_deref(),
        container.as_deref(),
        video.as_deref(),
        audio.as_deref(),
        Some(&caps),
    )?;
    if !variants.is_empty() && plan.container != "HLS" {
        return Err(DibError::Unsupported(format!(
            "variants are only supported for HLS/CMAF packages or container HLS; container '{}' uses a single rendition",
            plan.container
        )));
    }
    if !caps.available {
        return Err(DibError::Failed(format!(
            "FFmpeg is not available: {}",
            caps.error.clone().unwrap_or_else(|| "unknown error".into())
        )));
    }

    let created = if out_dir.exists() {
        if !out_dir.is_dir() {
            return Err(DibError::BadRequest(format!(
                "out_dir '{}' exists and is not a directory",
                out_dir.display()
            )));
        }
        let mut entries = std::fs::read_dir(&out_dir)
            .map_err(|e| DibError::Failed(format!("read out_dir '{}': {e}", out_dir.display())))?;
        if entries.next().is_some() {
            return Err(DibError::BadRequest(format!(
                "out_dir '{}' must be empty or not exist; refusing to mix outputs with existing files",
                out_dir.display()
            )));
        }
        false
    } else {
        std::fs::create_dir_all(&out_dir)
            .map_err(|e| DibError::Failed(format!("create out_dir '{}': {e}", out_dir.display())))?;
        true
    };

    let req = EncodeRequest {
        raw_input: raw_input.clone(),
        input,
        plan,
        out_dir: out_dir.clone(),
        duration_secs,
        timeout_ms,
        segment_duration,
        video_bitrate,
        audio_bitrate,
        variants,
    };
    match run_encode(&req, &caps) {
        Ok(report) => Ok(report),
        Err(e) => {
            cleanup_out_dir(&out_dir, created);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::OnceLock;

    static OUT_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_out(label: &str) -> PathBuf {
        let n = OUT_COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("oc-dib-{}-{}-{}", std::process::id(), n, label))
    }

    /// One-second H.264/AAC lavfi source generated once for the whole test module.
    fn test_source() -> &'static Path {
        static SRC: OnceLock<PathBuf> = OnceLock::new();
        SRC.get_or_init(|| {
            let dir = temp_out("source");
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("source.mp4");
            let out = Command::new(ffmpeg_bin())
                .args([
                    "-hide_banner", "-loglevel", "error", "-y",
                    "-f", "lavfi", "-i", "testsrc=size=160x90:rate=25:duration=1",
                    "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=1",
                    "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
                    "-c:a", "aac", "-shortest",
                ])
                .arg(&path)
                .output()
                .expect("spawn ffmpeg to generate test source");
            assert!(
                out.status.success(),
                "generate test source: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            path
        })
        .as_path()
    }

    fn encode(label: &str, mut body: Value) -> (PathBuf, Result<Value, DibError>) {
        let out = temp_out(label);
        let _ = std::fs::remove_dir_all(&out);
        body["out_dir"] = json!(out.to_string_lossy());
        let res = encode_request(&body);
        (out, res)
    }

    fn file_entry<'a>(report: &'a Value, path: &str) -> &'a Value {
        report["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["path"].as_str() == Some(path))
            .unwrap_or_else(|| panic!("missing file {path} in {:?}", report["files"]))
    }

    #[test]
    fn probe_reports_capabilities_mapping_and_input() {
        let caps = probe_request(&json!({})).unwrap();
        assert_eq!(caps["ok"], true);
        assert_eq!(caps["ffmpeg"]["available"], true, "ffmpeg required on this host: {}", caps["ffmpeg"]);
        let supported_packages: Vec<&str> = caps["mappings"]["supported_packages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        for p in [
            "HlsPackage", "HlsLivePackage", "CmafPackage", "CmafLivePackage", "DashPackage",
            "DashLivePackage", "HssPackage",
        ] {
            assert!(supported_packages.contains(&p), "missing package mapping {p}");
        }
        let supported_containers: Vec<&str> = caps["mappings"]["supported_containers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        for c in [
            "HLS", "DASH", "MPEG2_TS", "MPEG4", "FragmentedMPEG4", "MXF", "ProRes", "MOV", "AVI",
            "DPX", "PNG", "GIF", "WAV", "MPEG_AUDIO", "AAC", "FLAC", "MKV", "WEBM",
        ] {
            assert!(supported_containers.contains(&c), "missing container mapping {c}");
        }
        assert!(caps["mappings"]["unmapped_containers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "DV"));
        // Explicit mapping resolution: supported, valid-but-unsupported, invalid enum.
        let m = probe_request(&json!({"package": "HlsPackage"})).unwrap();
        assert_eq!(m["mapping"]["supported"], true);
        assert_eq!(m["mapping"]["muxer"], "hls");
        assert_eq!(m["mapping"]["video_codec"]["format"], "AVC");
        assert_eq!(m["mapping"]["video_codec"]["encoder"], "libx264");
        assert_eq!(m["mapping"]["audio_codec"]["encoder"], "aac");
        let m = probe_request(&json!({"package": "AtsPackage"})).unwrap();
        assert_eq!(m["mapping"]["supported"], false);
        assert_eq!(m["mapping"]["code"], "unsupported");
        let m = probe_request(&json!({"package": "NotAPackage"})).unwrap();
        assert_eq!(m["mapping"]["supported"], false);
        assert_eq!(m["mapping"]["code"], "invalid_request");
        assert!(probe_request(&json!({"bogus_field": 1})).is_err());
        // Input probe: lavfi and real file; missing file is a 400.
        let p = probe_request(&json!({"input": "lavfi:testsrc=size=160x90:rate=25:duration=0.3"})).unwrap();
        assert_eq!(p["input"]["lavfi"], true);
        assert_eq!(p["input"]["probe"]["video_streams"], 1);
        assert!(p["input"]["probe"]["streams"][0]["codec_name"].is_string());
        let src = test_source();
        let p = probe_request(&json!({"input": src.to_string_lossy()})).unwrap();
        assert_eq!(p["input"]["probe"]["video_streams"], 1);
        assert_eq!(p["input"]["probe"]["audio_streams"], 1);
        let err = probe_request(&json!({"input": "C:/definitely/missing/input.mp4"})).unwrap_err();
        assert_eq!(err.status(), 400);
    }

    #[test]
    fn encode_hls_live_cmaf_and_cmaf_live_outputs_are_real() {
        let src = test_source().to_string_lossy().to_string();
        // HLS VOD -> MPEG-TS segments + VOD playlist with ENDLIST.
        let (out, res) = encode(
            "hls",
            json!({"input": src, "package": "HlsPackage", "duration_secs": 1.0, "segment_duration": 1.0}),
        );
        let rep = res.unwrap();
        assert_eq!(rep["verified"], true, "{rep}");
        assert_eq!(rep["container"], "HLS");
        let e = file_entry(&rep, "index.m3u8");
        assert_eq!(e["magic"]["kind"], "hls-playlist");
        assert_eq!(e["native"]["kind"], "hls");
        assert_eq!(e["native"]["playlist_type"], "VOD");
        assert_eq!(e["native"]["has_endlist"], true);
        assert_eq!(e["ffprobe"]["ok"], true, "{e}");
        assert!(rep["probe_summary"]["video_codecs"].as_array().unwrap().iter().any(|v| v == "h264"));
        assert!(rep["probe_summary"]["audio_codecs"].as_array().unwrap().iter().any(|v| v == "aac"));
        let seg = rep["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["path"].as_str().unwrap().ends_with(".ts"))
            .expect("ts segment");
        assert_eq!(seg["magic"]["kind"], "mpeg-ts");
        assert_eq!(seg["ffprobe"]["ok"], true, "{seg}");
        let _ = std::fs::remove_dir_all(&out);

        // HLS live -> EVENT playlist; FFmpeg finalizes a bounded encode with ENDLIST at EOF.
        let (out, res) = encode(
            "hlslive",
            json!({"input": src, "package": "HlsLivePackage", "duration_secs": 1.0, "segment_duration": 1.0}),
        );
        let rep = res.unwrap();
        assert_eq!(rep["verified"], true, "{rep}");
        let e = file_entry(&rep, "index.m3u8");
        assert_eq!(e["native"]["playlist_type"], "EVENT");
        assert_eq!(e["native"]["has_endlist"], true);
        assert!(rep["mapping"]["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap().contains("EVENT-style")));
        let _ = std::fs::remove_dir_all(&out);

        // CMAF -> fMP4 init + .m4s segments + playlist with EXT-X-MAP.
        let (out, res) = encode(
            "cmaf",
            json!({"input": src, "package": "CmafPackage", "duration_secs": 1.0, "segment_duration": 1.0}),
        );
        let rep = res.unwrap();
        assert_eq!(rep["verified"], true, "{rep}");
        let e = file_entry(&rep, "index.m3u8");
        assert_eq!(e["native"]["has_map"], true);
        assert_eq!(e["ffprobe"]["ok"], true, "{e}");
        let init = file_entry(&rep, "init.mp4");
        assert_eq!(init["magic"]["kind"], "mp4");
        assert_eq!(init["ffprobe"]["ok"], true, "{init}");
        assert!(rep["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"].as_str().unwrap().ends_with(".m4s") && f["probed"] == false));
        let _ = std::fs::remove_dir_all(&out);

        // CMAF live -> EVENT playlist with fMP4 segments.
        let (out, res) = encode(
            "cmaflive",
            json!({"input": src, "package": "CmafLivePackage", "duration_secs": 1.0, "segment_duration": 1.0}),
        );
        let rep = res.unwrap();
        assert_eq!(rep["verified"], true, "{rep}");
        let e = file_entry(&rep, "index.m3u8");
        assert_eq!(e["native"]["playlist_type"], "EVENT");
        assert_eq!(e["native"]["has_map"], true);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn encode_dash_vod_and_live() {
        let src = test_source().to_string_lossy().to_string();
        let (out, res) = encode(
            "dash",
            json!({"input": src, "package": "DashPackage", "duration_secs": 1.0, "segment_duration": 1.0}),
        );
        let rep = res.unwrap();
        assert_eq!(rep["verified"], true, "{rep}");
        let mpd = file_entry(&rep, "index.mpd");
        assert_eq!(mpd["magic"]["kind"], "xml-manifest");
        assert_eq!(mpd["native"]["kind"], "dash");
        assert_eq!(mpd["native"]["manifest_type"], "static");
        assert!(mpd["native"]["segment_template"].is_object(), "{mpd}");
        assert_eq!(mpd["ffprobe"]["ok"], true, "{mpd}");
        assert!(rep["files"].as_array().unwrap().iter().any(|f| {
            f["path"].as_str().unwrap().starts_with("init-") && f["magic"]["kind"] == "mp4"
        }));
        assert!(rep["probe_summary"]["video_codecs"].as_array().unwrap().iter().any(|v| v == "h264"));
        let _ = std::fs::remove_dir_all(&out);

        let (out, res) = encode(
            "dashlive",
            json!({"input": src, "package": "DashLivePackage", "duration_secs": 1.0, "segment_duration": 1.0}),
        );
        let rep = res.unwrap();
        assert_eq!(rep["mapping"]["profile"], "dash_live");
        assert!(rep["passes"][0]["args"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a == "-streaming"));
        let mpd = file_entry(&rep, "index.mpd");
        assert_eq!(mpd["native"]["kind"], "dash");
        assert_eq!(mpd["ffprobe"]["ok"], true, "{mpd}");
        assert!(rep["mapping"]["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap().contains("static MPD")));
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn encode_mpegts_mp4_fragmented_mp4_mxf_and_prores() {
        let src = test_source().to_string_lossy().to_string();
        for (container, file, magic_kind, format_name, vcodec, acodec) in [
            ("MPEG2_TS", "output.ts", "mpeg-ts", "mpegts", "h264", "aac"),
            ("MPEG4", "output.mp4", "mp4", "mp4", "h264", "aac"),
            ("FragmentedMPEG4", "output.mp4", "mp4", "mp4", "h264", "aac"),
            ("MXF", "output.mxf", "mxf", "mxf", "mpeg2video", "pcm_s16le"),
        ] {
            let (out, res) = encode(
                &format!("ctr-{container}"),
                json!({"input": src, "container": container, "duration_secs": 1.0, "segment_duration": 1.0}),
            );
            let rep = res.unwrap();
            assert_eq!(rep["verified"], true, "{container}: {rep}");
            let e = file_entry(&rep, file);
            assert_eq!(e["magic"]["kind"], magic_kind, "{container}");
            assert_eq!(e["ffprobe"]["ok"], true, "{container}: {e}");
            let fmt = e["ffprobe"]["format"]["format_name"].as_str().unwrap_or("");
            assert!(fmt.contains(format_name), "{container}: format {fmt}");
            assert!(rep["probe_summary"]["video_codecs"].as_array().unwrap().iter().any(|v| v == vcodec), "{container}: {rep}");
            assert!(rep["probe_summary"]["audio_codecs"].as_array().unwrap().iter().any(|v| v == acodec), "{container}: {rep}");
            if container == "FragmentedMPEG4" {
                let bytes = std::fs::read(out.join("output.mp4")).unwrap();
                assert!(bytes.windows(4).any(|w| w == b"moof"), "fragmented MP4 must contain moof boxes");
                assert!(rep["passes"][0]["args"].as_array().unwrap().iter().any(|a| a.as_str().unwrap().contains("empty_moov")));
            }
            if container == "MXF" {
                let args = rep["passes"][0]["args"].as_array().unwrap();
                assert!(args.iter().any(|a| a == "yuv422p"), "{args:?}");
                assert!(args.iter().any(|a| a == "48000"), "{args:?}");
            }
            let _ = std::fs::remove_dir_all(&out);
        }
        // Regular MP4 is not fragmented (no moof boxes for this short encode).
        let (out, res) = encode("mp4-moof", json!({"input": src, "container": "MPEG4", "duration_secs": 0.5}));
        let _ = res.unwrap();
        let bytes = std::fs::read(out.join("output.mp4")).unwrap();
        assert!(!bytes.windows(4).any(|w| w == b"moof"), "non-fragmented MP4 should not contain moof boxes");
        let _ = std::fs::remove_dir_all(&out);

        // ProRes container -> MOV with prores_ks + PCM.
        let (out, res) = encode(
            "prores",
            json!({"input": src, "container": "ProRes", "duration_secs": 0.5}),
        );
        let rep = res.unwrap();
        assert_eq!(rep["verified"], true, "{rep}");
        assert_eq!(rep["mapping"]["video_codec"]["encoder"], "prores_ks");
        let e = file_entry(&rep, "output.mov");
        assert_eq!(e["ffprobe"]["ok"], true, "{e}");
        assert!(rep["probe_summary"]["video_codecs"].as_array().unwrap().iter().any(|v| v == "prores"));
        assert!(rep["probe_summary"]["audio_codecs"].as_array().unwrap().iter().any(|v| v == "pcm_s16le"));
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn encode_audio_image_gif_avi_and_y4m_outputs() {
        for (container, file, magic_kind, codec) in [
            ("WAV", "output.wav", "wav", "pcm_s16le"),
            ("MPEG_AUDIO", "output.mp3", "mp3-or-adts", "mp3"),
            ("AAC", "output.aac", "mp3-or-adts", "aac"),
            ("FLAC", "output.flac", "flac", "flac"),
        ] {
            let (out, res) = encode(
                &format!("aud-{container}"),
                json!({
                    "input": "lavfi:sine=frequency=440:sample_rate=48000",
                    "container": container, "duration_secs": 0.5
                }),
            );
            let rep = res.unwrap();
            assert_eq!(rep["verified"], true, "{container}: {rep}");
            assert_eq!(rep["mapping"]["audio_only"], true);
            let e = file_entry(&rep, file);
            assert_eq!(e["magic"]["kind"], magic_kind, "{container}");
            assert_eq!(e["ffprobe"]["ok"], true, "{container}: {e}");
            assert!(
                rep["probe_summary"]["audio_codecs"].as_array().unwrap().iter().any(|v| v == codec),
                "{container}: {rep}"
            );
            let _ = std::fs::remove_dir_all(&out);
        }
        for (container, file, magic_kind) in [
            ("GIF", "output.gif", "gif"),
            ("PNG", "frame_00001.png", "png"),
            ("DPX", "frame_00001.dpx", "dpx"),
            ("AVI", "output.avi", "avi"),
            ("Y4M", "output.y4m", "yuv4mpeg"),
        ] {
            let (out, res) = encode(
                &format!("vid-{container}"),
                json!({
                    "input": "lavfi:testsrc=size=160x90:rate=10",
                    "container": container, "duration_secs": 0.2
                }),
            );
            let rep = res.unwrap();
            assert_eq!(rep["verified"], true, "{container}: {rep}");
            let e = file_entry(&rep, file);
            assert_eq!(e["magic"]["kind"], magic_kind, "{container}");
            assert_eq!(e["ffprobe"]["ok"], true, "{container}: {e}");
            let _ = std::fs::remove_dir_all(&out);
        }
    }

    #[test]
    fn encode_hls_variants_writes_master_playlist_and_rejects_other_containers() {
        let src = test_source().to_string_lossy().to_string();
        let (out, res) = encode(
            "variants",
            json!({
                "input": src, "package": "HlsPackage", "duration_secs": 1.0, "segment_duration": 1.0,
                "variants": [
                    {"name": "high", "width": 160, "height": 90, "video_bitrate": "400k"},
                    {"name": "low", "width": 80, "height": 48, "video_bitrate": "200k"}
                ]
            }),
        );
        let rep = res.unwrap();
        assert_eq!(rep["verified"], true, "{rep}");
        assert_eq!(rep["master_playlist"], "master.m3u8");
        let master = file_entry(&rep, "master.m3u8");
        assert_eq!(master["native"]["is_master"], true);
        let uris: Vec<&str> = master["native"]["variant_uris"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(uris, vec!["high/playlist.m3u8", "low/playlist.m3u8"]);
        assert_eq!(master["ffprobe"]["ok"], true, "{master}");
        let text = std::fs::read_to_string(out.join("master.m3u8")).unwrap();
        assert!(text.contains("RESOLUTION=160x90"));
        assert!(text.contains("RESOLUTION=80x48"));
        assert!(text.contains("BANDWIDTH="));
        for v in ["high/playlist.m3u8", "low/playlist.m3u8"] {
            let e = file_entry(&rep, v);
            assert_eq!(e["ffprobe"]["ok"], true, "{v}: {e}");
        }
        assert!(rep["variants"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["bandwidth_bps"].as_u64().unwrap() > 0));
        for v in ["high/seg_00000.ts", "low/seg_00000.ts"] {
            assert_eq!(file_entry(&rep, v)["magic"]["kind"], "mpeg-ts");
        }
        let _ = std::fs::remove_dir_all(&out);

        // Variants on a non-HLS container are rejected with 422 and leave no output dir.
        let (out, res) = encode(
            "variants-bad",
            json!({
                "input": src, "container": "MPEG4", "duration_secs": 0.5,
                "variants": [{"name": "low", "width": 80, "height": 48}]
            }),
        );
        let err = res.unwrap_err();
        assert_eq!(err.status(), 422);
        assert!(err.message().contains("variants"), "{}", err.message());
        assert!(!out.exists(), "rejected request must not leave an output dir");
    }

    #[test]
    fn rejects_invalid_enums_unsupported_combinations_and_cleans_up_failures() {
        let src = test_source().to_string_lossy().to_string();
        // Invalid DIB catalog identifiers -> 400.
        let (out, res) = encode("bad-pkg", json!({"input": src, "package": "NotAPackage"}));
        let err = res.unwrap_err();
        assert_eq!(err.status(), 400);
        assert_eq!(err.code(), "invalid_request");
        assert!(!out.exists());
        let (_, res) = encode("bad-ctr", json!({"input": src, "container": "DefinitelyNotAContainer"}));
        assert_eq!(res.unwrap_err().status(), 400);
        let (_, res) = encode("bad-vid", json!({"input": src, "container": "MPEG4", "video_codec": "NotAVideoFormat"}));
        assert_eq!(res.unwrap_err().status(), 400);
        let (_, res) = encode("bad-aud", json!({"input": src, "container": "MPEG4", "audio_codec": "NotAnAudioFormat"}));
        assert_eq!(res.unwrap_err().status(), 400);
        // Valid catalog identifiers without a mapping -> 422.
        let (_, res) = encode("ats", json!({"input": src, "package": "AtsPackage"}));
        let err = res.unwrap_err();
        assert_eq!(err.status(), 422);
        assert!(err.message().contains("AtsPackage"), "{}", err.message());
        let (_, res) = encode("dv", json!({"input": src, "container": "DV"}));
        let err = res.unwrap_err();
        assert_eq!(err.status(), 422);
        assert!(err.message().contains("DV"), "{}", err.message());
        // Package/container mismatch -> 422.
        let (_, res) = encode("mismatch", json!({"input": src, "package": "HlsPackage", "container": "MPEG4"}));
        assert_eq!(res.unwrap_err().status(), 422);
        // Incompatible or unmapped codec/container combinations -> 422.
        let (_, res) = encode("prores-in-mp4", json!({"input": src, "container": "MPEG4", "video_codec": "ProRes4444"}));
        let err = res.unwrap_err();
        assert_eq!(err.status(), 422);
        assert!(err.message().contains("ProRes4444"), "{}", err.message());
        let (_, res) = encode("hap-in-hls", json!({"input": src, "package": "HlsPackage", "video_codec": "HAP"}));
        let err = res.unwrap_err();
        assert_eq!(err.status(), 422);
        assert!(err.message().contains("HAP"), "{}", err.message());
        // Stream direction mismatches -> 422.
        let (_, res) = encode("wav-video", json!({"input": src, "container": "WAV", "video_codec": "AVC"}));
        assert_eq!(res.unwrap_err().status(), 422);
        let (_, res) = encode("gif-audio", json!({"input": src, "container": "GIF", "audio_codec": "AAC"}));
        assert_eq!(res.unwrap_err().status(), 422);
        // Invalid input path / missing out_dir -> 400 before any output is created.
        let (_, res) = encode("missing-input", json!({"input": "C:/definitely/missing/input.mp4", "container": "MPEG4"}));
        assert_eq!(res.unwrap_err().status(), 400);
        let res = encode_request(&json!({"input": src, "container": "MPEG4"}));
        assert_eq!(res.unwrap_err().status(), 400);
        // Non-empty out_dir -> 400 and existing content preserved.
        let nonempty = temp_out("nonempty");
        let _ = std::fs::remove_dir_all(&nonempty);
        std::fs::create_dir_all(&nonempty).unwrap();
        std::fs::write(nonempty.join("keep.txt"), b"keep").unwrap();
        let res = encode_request(&json!({
            "input": src, "container": "MPEG4", "duration_secs": 0.5,
            "out_dir": nonempty.to_string_lossy()
        }));
        assert_eq!(res.unwrap_err().status(), 400);
        assert_eq!(std::fs::read(nonempty.join("keep.txt")).unwrap(), b"keep");
        let _ = std::fs::remove_dir_all(&nonempty);
        // FFmpeg runtime failure: invalid lavfi filtergraph -> 500 and full cleanup.
        let (out, res) = encode(
            "ffmpeg-fail",
            json!({"input": "lavfi:this_filter_does_not_exist=1", "package": "HlsPackage", "duration_secs": 0.5}),
        );
        let err = res.unwrap_err();
        assert_eq!(err.status(), 500, "{}", err.message());
        assert!(err.message().contains("ffmpeg failed"), "{}", err.message());
        assert!(!out.exists(), "failed encode must clean up its output directory");
        // Pre-existing empty out_dir is also cleaned on failure (no partial outputs).
        let empty = temp_out("empty-fail");
        let _ = std::fs::remove_dir_all(&empty);
        std::fs::create_dir_all(&empty).unwrap();
        let res = encode_request(&json!({
            "input": "lavfi:this_filter_does_not_exist=1", "package": "HlsPackage",
            "duration_secs": 0.5, "out_dir": empty.to_string_lossy()
        }));
        assert_eq!(res.unwrap_err().status(), 500);
        assert!(
            empty.exists() && std::fs::read_dir(&empty).unwrap().next().is_none(),
            "pre-existing empty out_dir must be cleaned"
        );
        let _ = std::fs::remove_dir_all(&empty);
    }
}
