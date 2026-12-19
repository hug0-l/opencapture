//! OpenCapture core: clean-room reimplementation of the the original capture platform-class suite.
#![recursion_limit = "512"]
pub mod assemble;
pub mod burn_in;
pub mod capture_mode;
pub mod console;
pub mod dai;
pub mod dib;
pub mod dib_exec;
pub mod graph;
pub mod groups;
pub mod hardware;
pub mod hwaccel;
pub mod http;
pub mod ingest;
pub mod mimir;
pub mod mimir_exec;
pub mod mimir_writer;
pub mod openapi;
pub mod push;
pub mod push_daemon;
pub mod push_exec;
pub mod rules;
pub mod schedule;
pub mod settings;
pub mod slate;
pub mod snmp;
pub mod snmp_agent;
pub mod sources;
pub mod spec;
pub mod storage;
pub mod suite;
pub mod tape;
pub mod triggers;
pub mod ui;
pub mod workflow;
pub use workflow::{
    next_state, parse_timecode, plan_record, valid_recurring_duration_minutes, CaptureEngine,
    Channel, ChannelGroup, ChannelState, Job, RecordOptions, RecordPlan, TriggerKind,
};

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

    #[test]
    fn mimir_names_and_snmp_oids() {
        assert_eq!(mimir::highres(0), "highres.000000.ts");
        assert_eq!(mimir::highres(42), "highres.000042.ts");
        assert_eq!(mimir::webproxy(7), "webproxy.000007.ts");
        assert_eq!(mimir::thumbnail(0), "live.00000.jpg");
        assert_eq!(mimir::THUMB_WIDTH, 320);
        assert_eq!(snmp::ENTERPRISE_BASE, "1.3.6.1.4.1.47445");
        assert_eq!(snmp::MIB_ROOT, "1.3.6.1.4.1.47445.1.1.1");
        assert_eq!(snmp::LIVE_LOSS_OF_SIGNAL_STATE, "1.3.6.1.4.1.47445.1.1.1.1.3.1.2");
        assert_eq!(snmp::NOTIF_LOSS_OF_SIGNAL, "1.3.6.1.4.1.47445.1.1.1.1.10.0.1");
        assert_eq!(snmp::NOTIF_ENCODER_FAILED, "1.3.6.1.4.1.47445.1.1.1.1.10.0.2");
        assert_eq!(snmp::NOTIF_DISK_SPACE, "1.3.6.1.4.1.47445.1.1.1.1.10.0.3");
        assert_eq!(snmp::los_value(true), "true");
        assert_eq!(snmp::DiskSpaceState::Critical.as_str(), "Critical");
    }

    #[test]
    fn web_service_queue_limit_16() {
        let mut e = CaptureEngine::new();
        let cid = e.add_channel("ch1", "SDI 1", TriggerKind::WebService, 0).unwrap();
        let mut last = 0;
        for i in 0..16 {
            last = e.queue_job(cid, &format!("job{i}")).unwrap();
        }
        assert!(e.queue_job(cid, "job16").is_err());
        assert_eq!(e.channel(cid).unwrap().state, ChannelState::Queued);
        e.start_job(last).unwrap();
        assert_eq!(e.channel(cid).unwrap().state, ChannelState::Recording);
        // starting one job leaves 15 queued, so one more job on another channel fits (16), the next fails
        let cid2 = e.add_channel("ch2", "SRT 1", TriggerKind::WebService, 0).unwrap();
        assert!(e.queue_job(cid2, "a").is_ok());
        assert!(e.queue_job(cid2, "b").is_err());
    }

    #[test]
    fn channel_lifecycle_via_engine() {
        let mut e = CaptureEngine::new();
        assert!(e.add_channel("bad", "SDI 1", TriggerKind::RecurringSegment, 4).is_err());
        let cid = e.add_channel("ch1", "SDI 1", TriggerKind::Manual, 0).unwrap();
        assert_eq!(e.channel(cid).unwrap().state, ChannelState::Waiting);
        e.start_channel_now(cid).unwrap();
        assert_eq!(e.channel(cid).unwrap().state, ChannelState::Recording);
        e.stop_channel(cid).unwrap();
        assert_eq!(e.channel(cid).unwrap().state, ChannelState::Pending);
        e.complete_channel(cid).unwrap();
        assert_eq!(e.channel(cid).unwrap().state, ChannelState::Complete);
        e.reset_channel(cid).unwrap();
        assert_eq!(e.channel(cid).unwrap().state, ChannelState::Waiting);
    }
}
