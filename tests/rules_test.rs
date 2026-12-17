use opencapture_core::rules::{
    start_timecode_decision, stop_exclusive_frame_count, validate_source_name,
    validate_workflow_name, StartDecision, RECURRING_MAX_MINUTES, RECURRING_MIN_MINUTES,
    WEB_SERVICE_QUEUE_LIMIT,
};

#[test]
fn source_name_prohibited_characters() {
    for good in ["SDI 1", "cam-A_01", "Lightspeed1-SDI-1", "SRT Source 2"] {
        assert!(validate_source_name(good).is_ok(), "{good} should be valid");
    }
    for bad in ["", "  ", "a/b", "a\\b", "cam:1", "x*y", "q?", "a|b", "semi;colon", "quote\"d", "lt<gt>", "tick`"] {
        assert!(validate_source_name(bad).is_err(), "{bad:?} should be rejected");
    }
    assert!(validate_workflow_name("wf / bad").is_err());
    assert!(validate_workflow_name("Capture News 18:00").is_err());
    assert!(validate_workflow_name("Capture News 1800").is_ok());
}

#[test]
fn timed_recording_rollover() {
    assert_eq!(start_timecode_decision(100.0, 100.0), StartDecision::Immediate);
    assert_eq!(start_timecode_decision(100.0, 70.0), StartDecision::Immediate);   // 30 s past
    assert_eq!(start_timecode_decision(100.0, 40.0), StartDecision::Immediate);   // exactly 60 s past
    assert_eq!(start_timecode_decision(100.0, 39.0), StartDecision::NextDay);     // 61 s past
    assert_eq!(start_timecode_decision(100.0, 1000.0), StartDecision::Immediate); // future start
    assert_eq!(stop_exclusive_frame_count(100, 250), 150);
    assert_eq!(stop_exclusive_frame_count(100, 90), 0);
}

#[test]
fn documented_limits_constants() {
    assert_eq!(WEB_SERVICE_QUEUE_LIMIT, 16);
    assert_eq!((RECURRING_MIN_MINUTES, RECURRING_MAX_MINUTES), (5, 480));
}
