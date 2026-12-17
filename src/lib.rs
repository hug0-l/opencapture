//! OpenCapture core (scaffold): capture channel trigger state machine.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerKind { Manual, Dai, RecurringSegment, CalDav, WebService }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelState { Waiting, Queued, Recording, Pending, Complete, Failed }

/// Documented legal transitions (see cleanroom-spec/30 §6–7).
pub fn next_state(from: ChannelState, event: &str) -> Option<ChannelState> {
    use ChannelState::*;
    Some(match (from, event) {
        (Waiting, "queue") | (Waiting, "start") => Queued,
        (Queued, "record") | (Waiting, "record_now") => Recording,
        (Recording, "stop") | (Recording, "timecode_out") => Pending,
        (Pending, "finalize") => Complete,
        (_, "error") | (_, "fail") => Failed,
        (Failed, "reset") | (Complete, "reset") => Waiting,
        _ => return None,
    })
}

pub fn valid_recurring_duration_minutes(min: u32) -> bool { (5..=480).contains(&min) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transitions_and_recurring_bounds() {
        assert_eq!(next_state(ChannelState::Waiting, "queue"), Some(ChannelState::Queued));
        assert_eq!(next_state(ChannelState::Recording, "stop"), Some(ChannelState::Pending));
        assert_eq!(next_state(ChannelState::Pending, "finalize"), Some(ChannelState::Complete));
        assert_eq!(next_state(ChannelState::Queued, "stop"), None);
        assert!(!valid_recurring_duration_minutes(4));
        assert!(valid_recurring_duration_minutes(5));
        assert!(valid_recurring_duration_minutes(480));
        assert!(!valid_recurring_duration_minutes(481));
    }
}
