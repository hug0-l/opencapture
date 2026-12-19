//! SubClipAssemble scheduling/order model (pure logic; actual encoding is done
//! by external media tools).
//!
//! A composition has media segments with head/tail marks (in their own mark
//! time scale) and canvas filler segments. Media duration in sequence ticks is
//! `(tail - head) * sequence_time_scale / mark_time_scale`. Video/audio/locator
//! samples are interleaved by accumulated ticks with priority video < audio <
//! locator on ties.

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
}
