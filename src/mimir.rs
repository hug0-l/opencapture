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
