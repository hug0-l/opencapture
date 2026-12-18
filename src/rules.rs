//! Source naming rules, timed-recording rollover and other documented behaviour rules
//! (cleanroom-spec/31 §1, cleanroom-spec/30 §6).

/// Source names must be non-empty, unique per host, and must not contain
/// ` ` * | \ : ; " ' < > ? / ` (documented prohibited character set).
pub fn validate_source_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("source name is empty".into());
    }
    const PROHIBITED: &[char] = &['`', '*', '|', '\\', ':', ';', '"', '\'', '<', '>', '?', '/'];
    if let Some(c) = name.chars().find(|c| PROHIBITED.contains(c)) {
        return Err(format!("prohibited character '{c}' in source name"));
    }
    Ok(())
}

/// Same prohibited-character set applies to workflow names.
pub fn validate_workflow_name(name: &str) -> Result<(), String> { validate_source_name(name) }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartDecision {
    /// Start timecode is <= 60 s in the past (or in the future): begin immediately.
    Immediate,
    /// Start timecode is more than 60 s in the past: schedule for the next day (~24 h later).
    NextDay,
}

/// Timed recording rollover rule: `now` and `start` are seconds on the 24h timecode clock.
pub fn start_timecode_decision(now_secs: f64, start_secs: f64) -> StartDecision {
    let past = now_secs - start_secs;
    if past > 60.0 { StartDecision::NextDay } else { StartDecision::Immediate }
}

/// Stop timecode is exclusive (Mark-OUT frame is not included); Record Duration overrides Stop.
/// Returns the inclusive frame span [start, end) given a stop frame index.
pub fn stop_exclusive_frame_count(start_frame: u64, stop_frame: u64) -> u64 {
    stop_frame.saturating_sub(start_frame)
}

/// Recurring Segment duration validation (documented range 5 min .. 8 h).
pub fn validate_recurring_segment(minutes: u32) -> Result<(), String> {
    if (RECURRING_MIN_MINUTES..=RECURRING_MAX_MINUTES).contains(&minutes) {
        Ok(())
    } else {
        Err("Recurring Segment duration must be 5..=480 minutes".into())
    }
}

/// Web Service trigger queue limit per host (documented 16).
pub const WEB_SERVICE_QUEUE_LIMIT: usize = 16;
/// Recurring Segment duration range in minutes (documented 5 min .. 8 h).
pub const RECURRING_MIN_MINUTES: u32 = 5;
pub const RECURRING_MAX_MINUTES: u32 = 480;
