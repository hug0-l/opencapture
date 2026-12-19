//! Recovery-faithful capture mode machine, timeline events and DAI rule matching.
//!
//! Captures the enum order, the recurring-mode completion quirk
//! (`elapsed > segment_duration * 2`), timeline event ordering and the DAI
//! matching rules (Start only in Remove mode, Stop only in Include mode, ignored
//! event ids, preroll applied to the sample timecode, sample timecode required).

use crate::mimir::recurring_mode_completes;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    Manual = 1,
    Schedule = 2,
    Dai = 3,
    Web = 4,
    Recurring = 5,
    Tape = 6,
    Vdcp = 7,
}

impl CaptureMode {
    pub fn from_u32(v: u32) -> Option<Self> {
        Some(match v {
            1 => Self::Manual,
            2 => Self::Schedule,
            3 => Self::Dai,
            4 => Self::Web,
            5 => Self::Recurring,
            6 => Self::Tape,
            7 => Self::Vdcp,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::Schedule => "Schedule",
            Self::Dai => "Dai",
            Self::Web => "Web",
            Self::Recurring => "Recurring",
            Self::Tape => "Tape",
            Self::Vdcp => "Vdcp",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleMode {
    Include = 0,
    EditOut = 1,
    Remove = 2,
    Complete = 3,
    MarkOut = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventType {
    Start = 0,
    EditOut = 1,
    Include = 2,
    UnscheduledStop = 3,
    MarkOut = 4,
    ScheduledStop = 5,
    Trigger = 6,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineEvent {
    pub time: i64,
    pub event: EventType,
}

/// Timeline state: ordered events keyed by timecode, plus inclusion sample mode.
#[derive(Debug, Clone, Default)]
pub struct Timeline {
    pub events: Vec<TimelineEvent>,
    pub sample_mode: Option<SampleMode>,
    pub start_timecode: Option<i64>,
    pub end_timecode: Option<i64>,
    pub included_frames: u64,
}

impl Timeline {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&mut self, time: i64, event: EventType) {
        self.events.push(TimelineEvent { time, event });
        match event {
            EventType::Start => self.start_timecode = Some(time),
            EventType::ScheduledStop | EventType::UnscheduledStop => self.end_timecode = Some(time),
            _ => {}
        }
    }

    /// Sample inclusion decision: events with the latest time <= `tc` set the
    /// sample mode; Include/Complete accumulate included frames.
    pub fn mode_at(&self, tc: i64) -> SampleMode {
        let latest = self.events.iter().filter(|e| e.time <= tc).max_by_key(|e| e.time);
        match latest.map(|e| e.event) {
            Some(EventType::Start | EventType::Include) => SampleMode::Include,
            Some(EventType::EditOut) => SampleMode::EditOut,
            Some(EventType::MarkOut) => SampleMode::MarkOut,
            Some(EventType::UnscheduledStop | EventType::ScheduledStop) => SampleMode::Complete,
            _ => SampleMode::Remove,
        }
    }

    pub fn on_sample(&mut self, tc: i64) {
        let mode = self.mode_at(tc);
        if mode == SampleMode::Include {
            self.included_frames += 1;
        }
        self.sample_mode = Some(mode);
    }
}

/// Deck status used by Tape/VDCP modes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeckStatus {
    pub play: bool,
    pub servo_lock: bool,
    pub timecode: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateMode {
    Include,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaiAction {
    Start,
    Stop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaiRuleSpec {
    pub action: DaiAction,
    pub segmentation_type_id: Option<u16>,
    pub event_id: Option<i64>,
    pub ignore_event_ids: Vec<i64>,
    pub preroll_frames: i64,
}

/// `MatchesRuleActionAndId` model:
/// * a sample timecode is required;
/// * ignored event ids never match;
/// * Start matches only in Remove mode when `sample_tc + preroll >= trigger_tc`;
/// * Stop matches only in Include mode when `sample_tc >= trigger_tc`.
pub fn dai_rule_matches(rule: &DaiRuleSpec, gate_mode: GateMode, sample_tc: Option<i64>, trigger_tc: i64) -> bool {
    let Some(tc) = sample_tc else { return false };
    if let Some(event_id) = rule.event_id {
        if rule.ignore_event_ids.contains(&event_id) {
            return false;
        }
    }
    match (rule.action, gate_mode) {
        (DaiAction::Start, GateMode::Remove) => tc.saturating_add(rule.preroll_frames) >= trigger_tc,
        (DaiAction::Stop, GateMode::Include) => tc >= trigger_tc,
        _ => false,
    }
}

/// Capture manager state machine.
#[derive(Debug, Clone)]
pub struct CaptureManager {
    pub mode: CaptureMode,
    pub running: bool,
    pub completed: bool,
    pub segment_duration_secs: f64,
    pub elapsed_secs: f64,
    pub timeline: Timeline,
    pub deck: DeckStatus,
}

impl CaptureManager {
    pub fn new(mode: CaptureMode) -> Self {
        Self {
            mode,
            running: false,
            completed: false,
            segment_duration_secs: 300.0,
            elapsed_secs: 0.0,
            timeline: Timeline::new(),
            deck: DeckStatus::default(),
        }
    }

    /// Start a trigger at `tc`.
    pub fn on_trigger(&mut self, tc: i64) -> EventType {
        self.elapsed_secs = 0.0;
        self.completed = false;
        if !self.running {
            self.running = true;
            self.timeline.record(tc, EventType::Start);
        }
        EventType::Start
    }

    /// Manual/web/scheduled stop at `tc`.
    pub fn on_stop(&mut self, tc: i64, scheduled: bool) -> EventType {
        let event = if scheduled { EventType::ScheduledStop } else { EventType::UnscheduledStop };
        if self.running {
            self.running = false;
            self.timeline.record(tc, event);
        }
        event
    }

    /// Feed a sample. For Recurring mode the recovered completion check
    /// `elapsed > segment_duration_secs * 2.0` ends the recording with an
    /// unscheduled stop and marks the job complete.
    pub fn on_video_sample(&mut self, tc: i64, elapsed_secs: f64) -> Option<EventType> {
        if !self.running {
            return None;
        }
        self.elapsed_secs = elapsed_secs;
        if self.mode == CaptureMode::Recurring
            && recurring_mode_completes(self.elapsed_secs, self.segment_duration_secs)
        {
            self.running = false;
            self.completed = true;
            self.timeline.record(tc, EventType::UnscheduledStop);
            self.timeline.on_sample(tc);
            return Some(EventType::UnscheduledStop);
        }
        self.timeline.on_sample(tc);
        None
    }

    /// Tape/VDCP deck state feeding: a recording only proceeds while playing.
    pub fn on_deck_status(&mut self, status: DeckStatus) {
        self.deck = status;
        if self.mode == CaptureMode::Tape || self.mode == CaptureMode::Vdcp {
            if status.play && !self.running {
                let tc = status.timecode.unwrap_or(0);
                self.on_trigger(tc);
            } else if !status.play && self.running {
                let tc = status.timecode.unwrap_or(0);
                self.on_stop(tc, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_orders_match_recovered_tables() {
        assert_eq!(CaptureMode::Manual as u32, 1);
        assert_eq!(CaptureMode::Schedule as u32, 2);
        assert_eq!(CaptureMode::Dai as u32, 3);
        assert_eq!(CaptureMode::Web as u32, 4);
        assert_eq!(CaptureMode::Recurring as u32, 5);
        assert_eq!(CaptureMode::Tape as u32, 6);
        assert_eq!(CaptureMode::Vdcp as u32, 7);
        assert_eq!(CaptureMode::from_u32(7), Some(CaptureMode::Vdcp));
        assert_eq!(CaptureMode::from_u32(0), None);
        assert_eq!(SampleMode::Include as u32, 0);
        assert_eq!(SampleMode::MarkOut as u32, 4);
        assert_eq!(EventType::Start as u32, 0);
        assert_eq!(EventType::Trigger as u32, 6);
    }

    #[test]
    fn recurring_completes_at_doubled_segment_duration() {
        let mut mgr = CaptureManager::new(CaptureMode::Recurring);
        mgr.segment_duration_secs = 300.0;
        assert_eq!(mgr.on_video_sample(0, 1.0), None); // not running yet
        mgr.on_trigger(0);
        assert_eq!(mgr.on_video_sample(100, 600.0), None);
        assert!(mgr.running);
        assert_eq!(mgr.on_video_sample(101, 600.1), Some(EventType::UnscheduledStop));
        assert!(!mgr.running);
        assert!(mgr.completed);
        assert_eq!(mgr.timeline.end_timecode, Some(101));
    }

    #[test]
    fn manual_stop_and_timeline_modes() {
        let mut mgr = CaptureManager::new(CaptureMode::Manual);
        mgr.on_trigger(10);
        assert_eq!(mgr.on_video_sample(10, 1.0), None);
        assert_eq!(mgr.timeline.included_frames, 1);
        mgr.timeline.record(20, EventType::EditOut);
        mgr.on_video_sample(20, 2.0);
        assert_eq!(mgr.timeline.sample_mode, Some(SampleMode::EditOut));
        mgr.timeline.record(30, EventType::Include);
        mgr.on_video_sample(30, 3.0);
        assert_eq!(mgr.timeline.included_frames, 2);
        assert_eq!(mgr.on_stop(40, true), EventType::ScheduledStop);
        assert_eq!(mgr.timeline.end_timecode, Some(40));
    }

    #[test]
    fn dai_matching_respects_action_gate_preroll_and_ignored_ids() {
        let start = DaiRuleSpec {
            action: DaiAction::Start,
            segmentation_type_id: Some(0x30),
            event_id: Some(42),
            ignore_event_ids: vec![99],
            preroll_frames: 90,
        };
        // Start only in Remove mode and only once sample+preroll reaches the trigger.
        assert!(!dai_rule_matches(&start, GateMode::Include, Some(1000), 1000));
        assert!(!dai_rule_matches(&start, GateMode::Remove, Some(900), 1000));
        assert!(dai_rule_matches(&start, GateMode::Remove, Some(910), 1000));
        assert!(!dai_rule_matches(&start, GateMode::Remove, None, 1000));
        let stop = DaiRuleSpec {
            action: DaiAction::Stop,
            segmentation_type_id: None,
            event_id: Some(99),
            ignore_event_ids: vec![99],
            preroll_frames: 0,
        };
        // Stop requires Include mode; ignored event id prevents any match.
        assert!(!dai_rule_matches(&stop, GateMode::Include, Some(2000), 1000));
        assert!(!dai_rule_matches(&stop, GateMode::Remove, Some(2000), 1000));
        let stop_ok = DaiRuleSpec { event_id: Some(5), ignore_event_ids: vec![99], ..stop.clone() };
        assert!(dai_rule_matches(&stop_ok, GateMode::Include, Some(1000), 1000));
        assert!(!dai_rule_matches(&stop_ok, GateMode::Include, Some(999), 1000));
    }

    #[test]
    fn tape_mode_follows_deck_play_state() {
        let mut mgr = CaptureManager::new(CaptureMode::Tape);
        mgr.on_deck_status(DeckStatus { play: true, servo_lock: true, timecode: Some(100) });
        assert!(mgr.running);
        assert_eq!(mgr.timeline.start_timecode, Some(100));
        mgr.on_deck_status(DeckStatus { play: false, servo_lock: false, timecode: Some(200) });
        assert!(!mgr.running);
        assert_eq!(mgr.timeline.end_timecode, Some(200));
    }
}
