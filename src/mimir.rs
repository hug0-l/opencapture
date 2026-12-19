//! Mimir container naming and defaults (cleanroom-spec/30 §8.1).
pub const THUMB_WIDTH: u32 = 320;
pub const THUMB_HEIGHT: u32 = 180;
pub const DEFAULT_SEGMENT_SECONDS: u32 = 2;
pub const DEFAULT_GOPS_PER_SEGMENT: u32 = 1;
pub const MAX_WEB_SERVICE_QUEUE: usize = 16;

pub fn highres(n: u32) -> String { format!("highres.{n:06}.ts") }
pub fn webproxy(n: u32) -> String { format!("webproxy.{n:06}.ts") }
pub fn thumbnail(n: u32) -> String { format!("live.{n:05}.jpg") }

/// Effective segment duration clamp: gops_per_segment * gop_duration must land in 2..=10 s.
pub fn effective_segment_secs(segment_secs: u32) -> u32 { segment_secs.clamp(2, 10) }

pub const THUMB_QUALITY: u8 = 85;
pub const DEFAULT_SEGMENT_DURATION_SECS: u32 = 300;
pub const SEGMENT_LENGTH_FALLBACK_FRAMES: u32 = 200;
pub const HLS_DEFAULT_GOP_LENGTH: u32 = 100;
pub const HLS_DEFAULT_GOPS_PER_SEGMENT: u32 = 2;

/// Recovered Mimir GOP sizing used by the record configuration:
/// `gop_len = round(seg_dur / gops * time_scale / frame_duration)` then a single
/// +/-1 nudge of `gops` if the resulting duration is outside `[2, 10]` seconds
/// (`> 10` with `gops > 1` lowers it by one, `< 2` raises it by one).
pub fn plan_mimir_gop(
    seg_dur: f64,
    gops: u32,
    time_scale: u32,
    frame_duration: u32,
) -> (u32, u32) {
    let gops = gops.max(1);
    let time_scale = time_scale.max(1) as f64;
    let frame_duration = frame_duration.max(1) as f64;
    let gop_len = ((seg_dur / gops as f64) * time_scale / frame_duration).round().max(1.0) as u32;
    let real_dur = gop_len as f64 * gops as f64 * frame_duration / time_scale;
    let adjusted = if real_dur > 10.0 && gops > 1 {
        gops - 1
    } else if real_dur < 2.0 {
        gops + 1
    } else {
        gops
    };
    (adjusted, gop_len)
}

/// Segment duration from `gops * gop_len * frame_duration / time_scale`.
pub fn segment_duration_secs(gops: u32, gop_len: u32, time_scale: u32, frame_duration: u32) -> f64 {
    if time_scale == 0 {
        return 0.0;
    }
    gops as f64 * gop_len as f64 * frame_duration as f64 / time_scale as f64
}

/// The recurring-mode completion quirk: completes only when elapsed time is
/// strictly greater than `segment_duration_secs * 2.0`.
pub fn recurring_mode_completes(elapsed_secs: f64, segment_duration_secs: f64) -> bool {
    elapsed_secs > segment_duration_secs * 2.0
}

/// Recurring segment-count file name: `basefilename.0001.mxf` with 1..=6 digits.
pub fn recurring_segment_filename(base: &str, index: u32, digits: u32) -> String {
    let digits = digits.clamp(1, 6);
    format!("{base}.{index:0width$}.mxf", width = digits as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gop_sizing_matches_recovered_single_nudge() {
        // 25 fps, time_scale 25, frame_duration 1, 2 s, 1 gop -> gop_len 50, real 2 s.
        assert_eq!(plan_mimir_gop(2.0, 1, 25, 1), (1, 50));
        // gops=1 with tiny seg_dur -> real duration < 2 -> gops raised by one.
        let (gops, gop_len) = plan_mimir_gop(1.0, 1, 25, 1);
        assert_eq!(gops, 2);
        assert_eq!(gop_len, 25);
        // real duration > 10 with gops > 1 -> gops lowered by one (single nudge).
        let (gops, gop_len) = plan_mimir_gop(30.0, 3, 25, 1);
        assert_eq!(gop_len, 250);
        assert_eq!(gops, 2);
        assert!(segment_duration_secs(gops, gop_len, 25, 1) > 10.0);
        // gops=1 > 10 s stays at 1 (condition gops > 1).
        let (gops, _) = plan_mimir_gop(11.0, 1, 25, 1);
        assert_eq!(gops, 1);
    }

    #[test]
    fn recurring_completion_uses_doubled_duration_quirk() {
        assert!(!recurring_mode_completes(300.0, 300.0));
        assert!(!recurring_mode_completes(600.0, 300.0));
        assert!(recurring_mode_completes(600.01, 300.0));
        assert!(!recurring_mode_completes(10.0, 5.0));
        assert!(recurring_mode_completes(10.1, 5.0));
    }

    #[test]
    fn segment_filenames_and_constants() {
        assert_eq!(recurring_segment_filename("basefilename", 1, 4), "basefilename.0001.mxf");
        assert_eq!(recurring_segment_filename("x", 12, 0), "x.12.mxf");
        assert_eq!(recurring_segment_filename("x", 12, 9), "x.000012.mxf");
        assert_eq!(THUMB_QUALITY, 85);
        assert_eq!(DEFAULT_SEGMENT_DURATION_SECS, 300);
        assert_eq!(SEGMENT_LENGTH_FALLBACK_FRAMES, 200);
        assert_eq!(HLS_DEFAULT_GOP_LENGTH, 100);
        assert_eq!(HLS_DEFAULT_GOPS_PER_SEGMENT, 2);
    }
}
