//! Trigger scheduling helpers (Recurring Segment rollover, CalDAV/Web Service constraints,
//! reserved Web Service trigger ports) — evidence from capture-api-port-gaps.md.
use serde_json::{json, Value};

use crate::rules::{start_timecode_decision, StartDecision};

/// CalDAV trigger window limits (documented 15 min .. 9 h) and 1 h queue window.
pub const CALDAV_MIN_MINUTES: u32 = 15;
pub const CALDAV_MAX_MINUTES: u32 = 9 * 60;
pub const CALDAV_QUEUE_WINDOW_HOURS: u64 = 1;

/// Default action ports from the docs.
pub const RECURRING_DEFAULT_PORT: u16 = 19000;
pub const WEB_SERVICE_DEFAULT_PORT: u16 = 17000;

/// Ports that a Web Service trigger rejects silently (reserved by other services).
pub const RESERVED_WEB_SERVICE_PORTS: [u16; 6] = [8083, 8084, 8089, 8090, 15000, 18000];

pub fn web_service_port_allowed(port: u16) -> bool {
    !RESERVED_WEB_SERVICE_PORTS.contains(&port)
}

pub fn valid_caldav_duration(minutes: u32) -> bool {
    (CALDAV_MIN_MINUTES..=CALDAV_MAX_MINUTES).contains(&minutes)
}

/// CalDAV queue window: an event is queued only when it starts within the next hour.
pub fn caldav_queue_allows(event_start_secs: u64, now_secs: u64) -> bool {
    event_start_secs >= now_secs
        && event_start_secs - now_secs <= CALDAV_QUEUE_WINDOW_HOURS * 3600
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledWindow {
    /// Seconds from now until the window opens (0 = immediate).
    pub start_offset_secs: u64,
    pub duration_secs: u64,
    /// True when the start timecode was more than 60 s in the past (next-day rollover).
    pub next_day: bool,
}

/// Plan a timed recording window from a start timecode and duration.
pub fn plan_window(now_secs: f64, start_secs: f64, duration_secs: u64) -> ScheduledWindow {
    match start_timecode_decision(now_secs, start_secs) {
        StartDecision::Immediate => ScheduledWindow {
            start_offset_secs: 0,
            duration_secs,
            next_day: false,
        },
        StartDecision::NextDay => {
            let past = (now_secs - start_secs).max(0.0);
            let offset = (86_400.0 - past).max(0.0);
            ScheduledWindow {
                start_offset_secs: offset.round() as u64,
                duration_secs,
                next_day: true,
            }
        }
    }
}

/// Number of segment files a recording of `duration_secs` produces at `segment_minutes`.
pub fn recurring_segment_count(duration_secs: u64, segment_minutes: u32) -> u32 {
    let seg = (segment_minutes as u64) * 60;
    if seg == 0 || duration_secs == 0 {
        return 0;
    }
    ((duration_secs + seg - 1) / seg) as u32
}

pub fn window_to_json(w: &ScheduledWindow) -> Value {
    json!({
        "startOffsetSecs": w.start_offset_secs,
        "durationSecs": w.duration_secs,
        "nextDay": w.next_day,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_ports_and_defaults() {
        for p in RESERVED_WEB_SERVICE_PORTS {
            assert!(!web_service_port_allowed(p), "{p} must be reserved");
        }
        assert!(web_service_port_allowed(WEB_SERVICE_DEFAULT_PORT));
        assert!(web_service_port_allowed(RECURRING_DEFAULT_PORT));
        assert!(web_service_port_allowed(18080));
        assert_eq!(RECURRING_DEFAULT_PORT, 19000);
        assert_eq!(WEB_SERVICE_DEFAULT_PORT, 17000);
    }

    #[test]
    fn caldav_limits_and_queue_window() {
        assert!(!valid_caldav_duration(14));
        assert!(valid_caldav_duration(15));
        assert!(valid_caldav_duration(540));
        assert!(!valid_caldav_duration(541));
        assert!(!caldav_queue_allows(999, 1000)); // already past
        assert!(caldav_queue_allows(1000, 1000));
        assert!(caldav_queue_allows(4600, 1000)); // exactly 1 h ahead
        assert!(!caldav_queue_allows(4601, 1000));
    }

    #[test]
    fn window_rollover_and_segment_count() {
        // 30 s in the past -> immediate
        let w = plan_window(1000.0, 970.0, 3600);
        assert!(!w.next_day);
        assert_eq!(w.start_offset_secs, 0);
        assert_eq!(w.duration_secs, 3600);
        // 120 s in the past -> next day (+24h minus 120s)
        let w = plan_window(1000.0, 880.0, 600);
        assert!(w.next_day);
        assert_eq!(w.start_offset_secs, 86_400 - 120);
        let j = window_to_json(&w);
        assert_eq!(j["nextDay"], true);
        assert_eq!(j["durationSecs"], 600);
        // segment counts
        assert_eq!(recurring_segment_count(3600, 60), 1);
        assert_eq!(recurring_segment_count(3601, 60), 2);
        assert_eq!(recurring_segment_count(0, 60), 0);
        assert_eq!(recurring_segment_count(600, 0), 0);
    }
}
