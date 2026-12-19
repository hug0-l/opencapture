//! Mimir output writer state (cleanroom-spec 30 section 8.1).
//!
//! Mimir naming is `highres.NNNNNN.ts` + `webproxy.NNNNNN.ts` (same index) plus
//! `live.NNNNN.jpg` thumbnails.  Segment duration is clamped to 2..=10 s via
//! `mimir::effective_segment_secs`.  The writer keeps a monotonic segment index across
//! start/stop within one writer instance.
use serde_json::{json, Value};

use crate::mimir;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub index: u32,
    pub highres: String,
    pub webproxy: String,
    pub thumbnail: String,
    pub duration_secs: u32,
}

impl Segment {
    pub fn to_json(&self) -> Value {
        json!({
            "index": self.index,
            "highres": self.highres,
            "webproxy": self.webproxy,
            "thumbnail": self.thumbnail,
            "durationSecs": self.duration_secs,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MimirWriter {
    pub base_name: String,
    pub next_index: u32,
    pub recording: bool,
    pub segment_secs: u32,
    pub segments: Vec<Segment>,
}

impl Default for MimirWriter {
    fn default() -> Self {
        Self {
            base_name: String::new(),
            next_index: 0,
            recording: false,
            segment_secs: mimir::DEFAULT_SEGMENT_SECONDS,
            segments: Vec::new(),
        }
    }
}

impl MimirWriter {
    pub fn new() -> Self {
        Self::default()
    }

    /// New writer with a clamped segment duration (2..=10 s).
    pub fn with_segment_secs(secs: u32) -> Self {
        Self {
            segment_secs: mimir::effective_segment_secs(secs),
            ..Self::default()
        }
    }

    /// Begin a recording session.  The segment index is monotonic within the writer.
    pub fn start(&mut self, base_name: &str) {
        self.base_name = base_name.to_string();
        self.recording = true;
    }

    /// Stop recording; the next `start` continues from the current `next_index`.
    pub fn stop(&mut self) {
        self.recording = false;
    }

    /// Finalize one segment (advances the index).  Fails when not recording.
    pub fn emit_segment(&mut self) -> Result<Segment, String> {
        if !self.recording {
            return Err("writer is not recording".into());
        }
        let index = self.next_index;
        let seg = Segment {
            index,
            highres: mimir::highres(index),
            webproxy: mimir::webproxy(index),
            thumbnail: mimir::thumbnail(index),
            duration_secs: self.segment_secs,
        };
        self.next_index += 1;
        self.segments.push(seg.clone());
        Ok(seg)
    }

    /// Explicit index reset (new output session/file set).
    pub fn reset_index(&mut self) {
        self.next_index = 0;
    }

    pub fn to_json(&self) -> Value {
        json!({
            "baseName": self.base_name,
            "recording": self.recording,
            "nextIndex": self.next_index,
            "segmentSecs": self.segment_secs,
            "segments": self.segments.iter().map(Segment::to_json).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_mimir_scheme_and_indices_advance() {
        let mut w = MimirWriter::new();
        assert!(w.emit_segment().is_err(), "not recording yet");
        w.start("cam1");
        let s0 = w.emit_segment().unwrap();
        assert_eq!(s0.index, 0);
        assert_eq!(s0.highres, "highres.000000.ts");
        assert_eq!(s0.webproxy, "webproxy.000000.ts");
        assert_eq!(s0.thumbnail, "live.00000.jpg");
        let s1 = w.emit_segment().unwrap();
        assert_eq!(s1.index, 1);
        assert_eq!(s1.highres, "highres.000001.ts");
        assert_eq!(w.next_index, 2);
        assert_eq!(w.segments.len(), 2);
    }

    #[test]
    fn index_is_monotonic_across_stop_start_and_reset_clears() {
        let mut w = MimirWriter::new();
        w.start("a");
        for i in 0..3 {
            assert_eq!(w.emit_segment().unwrap().index, i);
        }
        w.stop();
        assert!(w.emit_segment().is_err());
        w.start("a");
        assert_eq!(w.emit_segment().unwrap().index, 3);
        w.reset_index();
        assert_eq!(w.emit_segment().unwrap().index, 0);
    }

    #[test]
    fn segment_secs_are_clamped_and_json_is_stable() {
        assert_eq!(MimirWriter::with_segment_secs(1).segment_secs, 2);
        assert_eq!(MimirWriter::with_segment_secs(2).segment_secs, 2);
        assert_eq!(MimirWriter::with_segment_secs(6).segment_secs, 6);
        assert_eq!(MimirWriter::with_segment_secs(99).segment_secs, 10);
        let mut w = MimirWriter::with_segment_secs(6);
        w.start("cam9");
        let seg = w.emit_segment().unwrap();
        let j = w.to_json();
        assert_eq!(j["baseName"], "cam9");
        assert_eq!(j["recording"], true);
        assert_eq!(j["nextIndex"], 1);
        assert_eq!(j["segmentSecs"], 6);
        assert_eq!(j["segments"][0]["highres"], seg.highres);
        assert_eq!(j["segments"][0]["durationSecs"], 6);
    }
}
