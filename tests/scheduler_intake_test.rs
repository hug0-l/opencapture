//! Timed recording scheduler (`tick_time` + `POST /api/schedule/tick`), DAI channel intake
//! (`POST /api/channels/{id}/dai`) and CalDAV calendar event intake
//! (`POST /api/channels/{id}/caldav/event`).
use opencapture_core::http::{route, route_with_body};
use opencapture_core::workflow::{CaptureEngine, ChannelState, RecordOptions, TriggerKind};
use serde_json::{json, Value};

const RULES: &str = r#"<triggers>
  <rule>
    <description>Default Start - Program Start</description>
    <captureaction>Start</captureaction>
    <ignoreeventids/>
    <extracttovariable variablename="segmentation_upid_name">segmentation_upid</extracttovariable>
    <scte104><multiple_operation_message>
      <insert_segmentation_descriptor_request_data><segmentation_type_id>16</segmentation_type_id></insert_segmentation_descriptor_request_data>
    </multiple_operation_message></scte104>
  </rule>
  <rule>
    <description>Default Stop - Program End</description>
    <captureaction>Stop</captureaction>
    <ignoreeventids/>
    <scte104><multiple_operation_message>
      <insert_segmentation_descriptor_request_data><segmentation_type_id>17</segmentation_type_id></insert_segmentation_descriptor_request_data>
    </multiple_operation_message></scte104>
  </rule>
</triggers>"#;

fn create_channel(e: &mut CaptureEngine, name: &str, source: &str, trigger: &str) -> u64 {
    let body = json!({"name": name, "source": source, "trigger": trigger}).to_string();
    let (st, out) = route_with_body(e, "POST", "/api/channels", &body);
    assert_eq!(st, 201, "{out}");
    out["id"].as_u64().unwrap()
}

fn post_json(e: &mut CaptureEngine, path: &str, body: Value) -> (u16, Value) {
    route_with_body(e, "POST", path, &body.to_string())
}

// ---------------- timed recording scheduler ----------------

#[test]
fn tick_time_due_future_and_no_double_start() {
    let mut e = CaptureEngine::new();
    let cid = e.add_channel("ch1", "SDI 1", TriggerKind::Manual, 0).unwrap();

    // now_secs = 03:00:00 on the 24h clock, start = 02:00:00 (>60 s in the past) -> next day,
    // offset 86_400 - 3600 = 82_800 s anchored at epoch 1000 -> due at 83_800.
    let opts = RecordOptions::from_json(&json!({
        "base_name": "timer1", "timed": true, "start_timecode": "02:00:00:00", "duration_secs": 60
    })).unwrap();
    let jid = e.start_channel_recording_at_epoch(cid, &opts, 3.0 * 3600.0, 1000.0).unwrap();
    let job = e.job(jid).unwrap();
    assert_eq!(job.state, ChannelState::Queued);
    assert_eq!(job.channel_id, cid);
    assert_eq!(job.base_name, "timer1");
    assert!(job.timed && job.next_day);
    assert_eq!(job.start_offset_secs, 82_800);
    assert_eq!(job.scheduled_start_secs, Some(1000 + 82_800));
    assert_eq!(job.duration_secs, Some(60));
    assert_eq!(e.channel(cid).unwrap().state, ChannelState::Waiting);
    let j = job.to_json();
    assert_eq!(j["scheduled_start_secs"], 83_800);
    assert_eq!(j["start_offset_secs"], 82_800);
    assert_eq!(j["next_day"], true);

    // future tick: nothing starts, channel stays Waiting
    assert!(e.tick_time(0.0).is_empty());
    assert!(e.tick_time(1000.0).is_empty());
    assert!(e.tick_time(83_799.999).is_empty());
    assert_eq!(e.channel(cid).unwrap().state, ChannelState::Waiting);
    assert_eq!(e.job(jid).unwrap().state, ChannelState::Queued);

    // due tick: channel Waiting -> Recording, job -> Recording
    assert_eq!(e.tick_time(83_800.0), vec![jid]);
    assert_eq!(e.channel(cid).unwrap().state, ChannelState::Recording);
    assert_eq!(e.job(jid).unwrap().state, ChannelState::Recording);

    // no double start on repeated / later ticks
    assert!(e.tick_time(83_800.0).is_empty());
    assert!(e.tick_time(1_000_000.0).is_empty());
    assert_eq!(e.job(jid).unwrap().state, ChannelState::Recording);
    // manual start of an already-started job is rejected
    assert!(e.start_job(jid).is_err());

    // invalid tick values are harmless
    assert!(e.tick_time(f64::NAN).is_empty());
    assert!(e.tick_time(-1.0).is_empty());
    assert!(e.tick_time(f64::INFINITY).is_empty());
}

#[test]
fn tick_time_handles_immediate_future_start_multiple_channels_and_manual_start() {
    let mut e = CaptureEngine::new();
    let c1 = e.add_channel("ch1", "SDI 1", TriggerKind::Manual, 0).unwrap();
    let c2 = e.add_channel("ch2", "SDI 2", TriggerKind::Manual, 0).unwrap();
    let c3 = e.add_channel("ch3", "SDI 3", TriggerKind::Manual, 0).unwrap();
    let c4 = e.add_channel("ch4", "SDI 4", TriggerKind::Manual, 0).unwrap();

    // non-timed -> immediate Recording (no scheduled start)
    let jid_immediate = e.start_channel_recording_at_epoch(c1, &RecordOptions::default(), 100.0, 5000.0).unwrap();
    assert_eq!(e.channel(c1).unwrap().state, ChannelState::Recording);
    assert_eq!(e.job(jid_immediate).unwrap().state, ChannelState::Recording);
    assert_eq!(e.job(jid_immediate).unwrap().scheduled_start_secs, None);

    // start in the future or <=60 s in the past is Immediate per the documented rule
    for (cid, start_tc, now) in [(c2, "04:00:00:00", 3.0 * 3600.0), (c3, "03:00:00:00", 3.0 * 3600.0 + 30.0)] {
        let opts = RecordOptions::from_json(&json!({"timed": true, "start_timecode": start_tc})).unwrap();
        let jid = e.start_channel_recording_at_epoch(cid, &opts, now, 5000.0).unwrap();
        assert_eq!(e.job(jid).unwrap().state, ChannelState::Recording, "{start_tc}");
        assert_eq!(e.job(jid).unwrap().start_offset_secs, 0);
        assert_eq!(e.channel(cid).unwrap().state, ChannelState::Recording);
    }

    // two channels with next-day jobs due at the same tick -> both start in job-id order
    let opts = RecordOptions::from_json(&json!({"timed": true, "start_timecode": "01:00:00:00"})).unwrap();
    let c5 = e.add_channel("ch5", "SDI 5", TriggerKind::Manual, 0).unwrap();
    let c6 = e.add_channel("ch6", "SDI 6", TriggerKind::Manual, 0).unwrap();
    let j5 = e.start_channel_recording_at_epoch(c5, &opts, 2.0 * 3600.0, 10_000.0).unwrap();
    let j6 = e.start_channel_recording_at_epoch(c6, &opts, 2.0 * 3600.0, 10_000.0).unwrap();
    let due = e.job(j5).unwrap().scheduled_start_secs.unwrap();
    assert_eq!(e.job(j6).unwrap().scheduled_start_secs, Some(due));
    assert!(e.tick_time(due as f64 - 1.0).is_empty());
    assert_eq!(e.tick_time(due as f64), vec![j5, j6]);
    assert_eq!(e.channel(c5).unwrap().state, ChannelState::Recording);
    assert_eq!(e.channel(c6).unwrap().state, ChannelState::Recording);

    // a scheduled job started manually before its due time is not started again by tick
    let j7 = e.start_channel_recording_at_epoch(c4, &opts, 2.0 * 3600.0, 20_000.0).unwrap();
    let due4 = e.job(j7).unwrap().scheduled_start_secs.unwrap();
    assert_eq!(e.channel(c4).unwrap().state, ChannelState::Waiting);
    e.start_job(j7).unwrap();
    assert_eq!(e.channel(c4).unwrap().state, ChannelState::Recording);
    assert!(e.tick_time(due4 as f64 + 10.0).is_empty());
}

#[test]
fn schedule_tick_route_uses_optional_now_secs() {
    let mut e = CaptureEngine::new();
    let cid = create_channel(&mut e, "Tick Ch", "SDI 1", "Manual");

    let opts = RecordOptions::from_json(&json!({"base_name": "rollover", "timed": true, "start_timecode": "02:00:00:00"})).unwrap();
    let jid = e.start_channel_recording_at_epoch(cid as u32, &opts, 4.0 * 3600.0, 1_000.0).unwrap();
    let due = e.job(jid).unwrap().scheduled_start_secs.unwrap();
    assert_eq!(due, 1_000 + 86_400 - 7_200);

    let (st, out) = post_json(&mut e, "/api/schedule/tick", json!({"now_secs": due - 1}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["started"], json!([]));
    assert_eq!(out["now_secs"], due - 1);
    let (st, out) = post_json(&mut e, "/api/schedule/tick", json!({"now_secs": due}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["started"], json!([jid]));
    assert_eq!(route(&mut e, "GET", &format!("/api/channels/{cid}")).1["state"], "Recording");
    let (st, out) = post_json(&mut e, "/api/schedule/tick", json!({"now_secs": due + 500}));
    assert_eq!(st, 200);
    assert_eq!(out["started"], json!([]));

    // empty body / {} use the system clock and report it back
    let (st, out) = route_with_body(&mut e, "POST", "/api/schedule/tick", "");
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["started"], json!([]));
    assert!(out["now_secs"].as_f64().unwrap() > 1_600_000_000.0);
    let (st, out) = route_with_body(&mut e, "POST", "/api/schedule/tick", "{}");
    assert_eq!(st, 200, "{out}");
    assert!(out["now_secs"].as_f64().unwrap() > 1_600_000_000.0);

    for bad in ["[]", r#"{"now_secs":"soon"}"#, r#"{"now_secs":-1}"#, r#"{"now_secs":true}"#, "{"] {
        let (st, out) = route_with_body(&mut e, "POST", "/api/schedule/tick", bad);
        assert_eq!(st, 400, "{bad:?} -> {out}");
        assert!(out["error"].is_string());
    }
    let (st, _) = route(&mut e, "GET", "/api/schedule/tick");
    assert_eq!(st, 404);
}

/// A 24h timecode guaranteed to be more than 60 s in the past at the current UTC time of
/// day (the documented rollover rule then schedules it for the next day).  `None` only in
/// the first two minutes after UTC midnight, where no such timecode exists on the clock.
fn next_day_timecode(now_tod: f64) -> Option<String> {
    let start = if now_tod >= 3720.0 {
        now_tod - 3600.0
    } else if now_tod > 120.0 {
        0.0
    } else {
        return None;
    };
    let s = start.floor() as u64;
    Some(format!("{:02}:{:02}:{:02}:00", s / 3600, (s % 3600) / 60, s % 60))
}

#[test]
fn record_route_next_day_job_is_queued_until_tick() {
    let mut e = CaptureEngine::new();
    let cid = create_channel(&mut e, "Record Rollover", "SDI 1", "Manual");
    let now_tod = opencapture_core::workflow::now_seconds_of_day();
    let Some(tc) = next_day_timecode(now_tod) else { return; };
    let body = json!({"base_name": "night", "timed": true, "start_timecode": tc, "duration_secs": 30});
    let (st, out) = post_json(&mut e, &format!("/api/channels/{cid}/record"), body);
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["state"], "Waiting");
    assert_eq!(out["job_state"], "Queued");
    assert_eq!(out["next_day"], true);
    assert_eq!(out["timed"], true);
    let offset = out["start_offset_secs"].as_u64().unwrap();
    assert!((82_700..=86_400).contains(&offset), "offset {offset}");
    let jid = out["job"].as_u64().unwrap();
    let due = out["scheduled_start_secs"].as_u64().unwrap();
    // while waiting, tick before due starts nothing; at due the queued job starts
    let (st, tick) = post_json(&mut e, "/api/schedule/tick", json!({"now_secs": due - 1}));
    assert_eq!(st, 200);
    assert_eq!(tick["started"], json!([]));
    let (st, out) = post_json(&mut e, "/api/schedule/tick", json!({"now_secs": due}));
    assert_eq!(st, 200);
    assert_eq!(out["started"], json!([jid]));
    // scheduling another next-day job on a Recording channel is rejected (409)
    let (st, _) = post_json(&mut e, &format!("/api/channels/{cid}/record"), json!({"timed": true, "start_timecode": tc}));
    assert_eq!(st, 409);
}

#[test]
fn workflow_run_accepts_record_options_and_schedules_rollover() {
    let mut e = CaptureEngine::new();
    let wf = json!({
        "name": "WF Timed", "source": "SDI 2", "trigger": "Manual", "actions": ["Tape"]
    });
    let (st, out) = post_json(&mut e, "/api/workflows", wf);
    assert_eq!(st, 201, "{out}");
    // non-timed run body still works and records immediately
    let (st, out) = route_with_body(&mut e, "POST", "/api/workflows/1/run", r#"{"base_name":"plain"}"#);
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["state"], "Recording");
    assert_eq!(out["timed"], false);
    assert_eq!(out["start_offset_secs"], 0);
    let cid = out["channel_id"].as_u64().unwrap();
    // stop, complete and reset so the channel can be scheduled
    assert_eq!(route(&mut e, "POST", &format!("/api/channels/{cid}/stop")).0, 200);
    assert_eq!(route(&mut e, "POST", &format!("/api/channels/{cid}/complete")).0, 200);
    assert_eq!(route(&mut e, "POST", &format!("/api/channels/{cid}/reset")).0, 200);
    // invalid run body -> 400
    assert_eq!(route_with_body(&mut e, "POST", "/api/workflows/1/run", r#"{"timed":true}"#).0, 400);
    assert_eq!(route_with_body(&mut e, "POST", "/api/workflows/1/run", "{").0, 400);
    let now_tod = opencapture_core::workflow::now_seconds_of_day();
    let Some(tc) = next_day_timecode(now_tod) else { return; };
    // next-day timed run body: job carries start_offset_secs and is queued
    let run = json!({"base_name": "timed-wf", "timed": true, "start_timecode": tc, "duration_secs": 45});
    let (st, out) = route_with_body(&mut e, "POST", "/api/workflows/1/run", &run.to_string());
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["state"], "Waiting");
    assert_eq!(out["job_state"], "Queued");
    assert_eq!(out["timed"], true);
    assert_eq!(out["next_day"], true);
    assert!(out["start_offset_secs"].as_u64().unwrap() > 82_000);
    assert!(out["scheduled_start_secs"].as_u64().is_some());
    let jid = out["job_id"].as_u64().unwrap();
    let due = out["scheduled_start_secs"].as_u64().unwrap();
    let (st, tick) = post_json(&mut e, "/api/schedule/tick", json!({"now_secs": due - 1}));
    assert_eq!(st, 200);
    assert_eq!(tick["started"], json!([]));
    let (st, tick) = post_json(&mut e, "/api/schedule/tick", json!({"now_secs": due}));
    assert_eq!(st, 200);
    assert_eq!(tick["started"], json!([jid]));
    assert_eq!(route(&mut e, "GET", &format!("/api/channels/{cid}")).1["state"], "Recording");
}

// ---------------- DAI channel intake ----------------

#[test]
fn dai_channel_route_drives_start_and_stop() {
    let mut e = CaptureEngine::new();
    let cid = create_channel(&mut e, "DAI Ch", "SDI 1", "DAI");
    let path = format!("/api/channels/{cid}/dai");

    // errors: unknown channel, bad id, bad bodies, missing rules on first call, bad rules
    assert_eq!(route_with_body(&mut e, "POST", "/api/channels/999/dai", "{}").0, 404);
    assert_eq!(route_with_body(&mut e, "POST", "/api/channels/abc/dai", "{}").0, 400);
    for bad in ["", "[]", "{}", r#"{"rules_xml":"<other/>","segmentation_type_id":16,"event_id":1}"#,
        r#"{"rules_xml":"<triggers><rule/></triggers>","segmentation_type_id":70000}"#,
        r#"{"rules_xml":"<triggers><rule/></triggers>","event_id":-1}"#,
        r#"{"rules_xml":"<triggers><rule/></triggers>","duration":-2}"#, "{"] {
        let (st, out) = route_with_body(&mut e, "POST", &path, bad);
        assert_eq!(st, 400, "{bad:?} -> {out}");
        assert!(out["error"].is_string());
    }
    assert_eq!(route(&mut e, "GET", &path).0, 404);
    assert_eq!(route(&mut e, "GET", &format!("/api/channels/{cid}")).1["state"], "Waiting");

    // Stop marker before any Start is ignored (trigger not armed)
    let (st, out) = post_json(&mut e, &path, json!({"rules_xml": RULES, "segmentation_type_id": 17, "event_id": 42}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["matched"], false);
    assert_eq!(out["action"], Value::Null);
    assert_eq!(out["recording"], false);
    assert_eq!(out["state"], "Waiting");
    assert_eq!(route(&mut e, "GET", "/api/jobs").1["jobs"].as_array().unwrap().len(), 0);

    // unmatched marker type
    let (st, out) = post_json(&mut e, &path, json!({"rules_xml": RULES, "segmentation_type_id": 18, "event_id": 42}));
    assert_eq!(st, 200);
    assert_eq!(out["matched"], false);
    assert_eq!(out["state"], "Waiting");

    // Start marker: Waiting -> Recording via start_channel_now, job created
    let (st, out) = post_json(&mut e, &path, json!({
        "rules_xml": RULES, "segmentation_type_id": 16, "event_id": 42, "duration": 30, "extracted": "hint"
    }));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["matched"], true);
    assert_eq!(out["action"], "Start");
    assert_eq!(out["rule_index"], 0);
    assert_eq!(out["rule"]["description"], "Default Start - Program Start");
    assert_eq!(out["extracted"]["variable_name"], "segmentation_upid_name");
    assert_eq!(out["extracted"]["value"], "segmentation_upid");
    assert_eq!(out["recording"], true);
    assert_eq!(out["armed_event_id"], 42);
    assert_eq!(out["applied"], true);
    assert_eq!(out["state"], "Recording");
    assert_eq!(out["channel_state"], "Recording");
    let jid = out["job"].as_u64().unwrap();
    assert_eq!(out["job_state"], "Recording");
    assert_eq!(route(&mut e, "GET", &format!("/api/channels/{cid}")).1["state"], "Recording");
    assert_eq!(route(&mut e, "GET", "/api/jobs").1["jobs"].as_array().unwrap().len(), 1);

    // duplicate Start while recording is ignored by DaiTrigger; no second job
    let (st, out) = post_json(&mut e, &path, json!({"rules_xml": RULES, "segmentation_type_id": 16, "event_id": 43}));
    assert_eq!(st, 200);
    assert_eq!(out["matched"], false);
    assert_eq!(out["recording"], true);
    assert_eq!(out["armed_event_id"], 42);
    assert_eq!(out["state"], "Recording");
    assert_eq!(route(&mut e, "GET", "/api/jobs").1["jobs"].as_array().unwrap().len(), 1);

    // Stop with a different event id does not match and keeps recording
    let (st, out) = post_json(&mut e, &path, json!({"segmentation_type_id": 17, "event_id": 43}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["matched"], false);
    assert_eq!(out["state"], "Recording");

    // matching Stop (rules omitted -> stored rules reused): Recording -> Pending, job Pending
    let (st, out) = post_json(&mut e, &path, json!({"segmentation_type_id": 17, "event_id": 42}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["matched"], true);
    assert_eq!(out["action"], "Stop");
    assert_eq!(out["rule_index"], 1);
    assert_eq!(out["recording"], false);
    assert_eq!(out["armed_event_id"], Value::Null);
    assert_eq!(out["applied"], true);
    assert_eq!(out["job"], Value::Null);
    assert_eq!(out["state"], "Pending");
    let jobs = route(&mut e, "GET", "/api/jobs").1;
    let job = jobs["jobs"].as_array().unwrap().iter().find(|j| j["id"] == jid).unwrap();
    assert_eq!(job["state"], "Pending");

    // Stop again is unmatched; finish and reset for a new event id
    let (st, out) = post_json(&mut e, &path, json!({"segmentation_type_id": 17, "event_id": 42}));
    assert_eq!(st, 200);
    assert_eq!(out["matched"], false);
    assert_eq!(route(&mut e, "POST", &format!("/api/channels/{cid}/complete")).0, 200);
    assert_eq!(route(&mut e, "POST", &format!("/api/channels/{cid}/reset")).0, 200);

    // rules supplied as a JSON rules array (from /api/dai/rules/parse) also work
    let (st, parsed) = route_with_body(&mut e, "POST", "/api/dai/rules/parse", RULES);
    assert_eq!(st, 200);
    let (st, out) = post_json(&mut e, &path, json!({"rules": parsed["rules"], "segmentation_type_id": 16, "event_id": 100}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["matched"], true);
    assert_eq!(out["action"], "Start");
    assert_eq!(out["state"], "Recording");
    let (st, out) = post_json(&mut e, &path, json!({"xml": RULES, "segmentation_type_id": 17, "event_id": 100}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["matched"], true);
    assert_eq!(out["action"], "Stop");
    assert_eq!(out["state"], "Pending");

    // Start marker on a channel that is not Waiting: trigger matches but no state change
    let (st, out) = post_json(&mut e, &path, json!({"rules_xml": RULES, "segmentation_type_id": 16, "event_id": 200}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["matched"], true);
    assert_eq!(out["action"], "Start");
    assert_eq!(out["applied"], false);
    assert_eq!(out["job"], Value::Null);
    assert_eq!(out["state"], "Pending");
    assert!(out["reason"].as_str().unwrap().contains("Pending"));
}

// ---------------- CalDAV intake ----------------

#[test]
fn caldav_event_route_validates_duration_and_queue_window() {
    let mut e = CaptureEngine::new();
    let cid = create_channel(&mut e, "Cal One", "SRT 1", "CalDav");
    let path = format!("/api/channels/{cid}/caldav/event");

    // errors: bad id / unknown channel / malformed bodies
    assert_eq!(route_with_body(&mut e, "POST", "/api/channels/abc/caldav/event", "{}").0, 400);
    assert_eq!(route_with_body(&mut e, "POST", "/api/channels/999/caldav/event", "{}").0, 404);
    for bad in ["", "[]", "{}", r#"{"event_start_secs":1000}"#, r#"{"duration_minutes":30}"#,
        r#"{"event_start_secs":-1,"duration_minutes":30}"#, r#"{"event_start_secs":1000,"duration_minutes":30.5}"#,
        r#"{"event_start_secs":"1000","duration_minutes":30}"#, r#"{"event_start_secs":1000,"duration_minutes":30,"now_secs":-5}"#,
        r#"{"event_start_secs":1000,"duration_minutes":30,"now_secs":"now"}"#, "{"] {
        let (st, out) = route_with_body(&mut e, "POST", &path, bad);
        assert_eq!(st, 400, "{bad:?} -> {out}");
        assert!(out["error"].is_string());
    }
    assert_eq!(route(&mut e, "GET", &path).0, 404);
    assert_eq!(route(&mut e, "GET", &format!("/api/channels/{cid}")).1["state"], "Waiting");

    // duration outside 15..=540 -> 409 with reason
    for (mins, why) in [(14u64, "duration"), (0, "duration"), (541, "duration"), (100_000, "duration")] {
        let (st, out) = post_json(&mut e, &path, json!({"event_start_secs": 1000, "duration_minutes": mins, "now_secs": 1000}));
        assert_eq!(st, 409, "{mins} -> {out}");
        assert_eq!(out["allowed"], false);
        assert_eq!(out["duration_valid"], false);
        assert_eq!(out["queue_window_allows"], true);
        assert_eq!(out["state"], "Waiting");
        assert!(out["reason"].as_str().unwrap().contains(why), "{out}");
        assert!(out["error"].as_str().is_some());
    }
    // outside the 1 h queue window: past (now 1000 -> 999) and > 1 h ahead (4601)
    for start in [999u64, 4601, 100_000] {
        let (st, out) = post_json(&mut e, &path, json!({"event_start_secs": start, "duration_minutes": 30, "now_secs": 1000}));
        assert_eq!(st, 409, "start {start} -> {out}");
        assert_eq!(out["allowed"], false);
        assert_eq!(out["duration_valid"], true);
        assert_eq!(out["queue_window_allows"], false);
        assert!(out["reason"].as_str().is_some());
        assert_eq!(out["state"], "Waiting");
    }
    assert_eq!(route(&mut e, "GET", "/api/jobs").1["jobs"].as_array().unwrap().len(), 0);

    // allowed event starting now -> starts the channel now
    let (st, out) = post_json(&mut e, &path, json!({"event_start_secs": 1000, "duration_minutes": 30, "now_secs": 1000}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["ok"], true);
    assert_eq!(out["allowed"], true);
    assert_eq!(out["action"], "started");
    assert_eq!(out["state"], "Recording");
    assert_eq!(out["channel_state"], "Recording");
    assert_eq!(out["job_state"], "Recording");
    assert_eq!(out["duration_valid"], true);
    assert_eq!(out["queue_window_allows"], true);
    assert_eq!(out["scheduled_start_secs"], Value::Null);
    let jid = out["job"].as_u64().unwrap();
    assert_eq!(route(&mut e, "GET", &format!("/api/channels/{cid}")).1["state"], "Recording");
    let jobs = route(&mut e, "GET", "/api/jobs").1;
    assert_eq!(jobs["jobs"][0]["id"], jid);
    assert_eq!(jobs["jobs"][0]["state"], "Recording");

    // a Recording channel rejects further events with 409 + reason
    let (st, out) = post_json(&mut e, &path, json!({"event_start_secs": 1000, "duration_minutes": 30, "now_secs": 1000}));
    assert_eq!(st, 409, "{out}");
    assert_eq!(out["allowed"], true);
    assert!(out["reason"].as_str().unwrap().contains("Recording"));
    let (st, out) = post_json(&mut e, &path, json!({"event_start_secs": 1600, "duration_minutes": 30, "now_secs": 1000}));
    assert_eq!(st, 409, "{out}");
    assert!(out["reason"].as_str().unwrap().contains("Recording"));

    // stop/complete/reset; event within 1 h but in the future is queued until tick
    assert_eq!(route(&mut e, "POST", &format!("/api/channels/{cid}/stop")).0, 200);
    assert_eq!(route(&mut e, "POST", &format!("/api/channels/{cid}/complete")).0, 200);
    assert_eq!(route(&mut e, "POST", &format!("/api/channels/{cid}/reset")).0, 200);
    let (st, out) = post_json(&mut e, &path, json!({"event_start_secs": 1600, "duration_minutes": 30, "now_secs": 1000}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["allowed"], true);
    assert_eq!(out["action"], "queued");
    assert_eq!(out["state"], "Waiting");
    assert_eq!(out["job_state"], "Queued");
    assert_eq!(out["scheduled_start_secs"], 1600);
    let qjid = out["job"].as_u64().unwrap();
    let job = route(&mut e, "GET", "/api/jobs").1["jobs"].as_array().unwrap().iter()
        .find(|j| j["id"] == qjid).unwrap().clone();
    assert_eq!(job["start_offset_secs"], 600);
    assert_eq!(job["duration_secs"], 1800);
    assert_eq!(job["state"], "Queued");
    // tick before start: still Waiting; at start: Recording
    let (st, tick) = post_json(&mut e, "/api/schedule/tick", json!({"now_secs": 1599}));
    assert_eq!(st, 200);
    assert_eq!(tick["started"], json!([]));
    assert_eq!(route(&mut e, "GET", &format!("/api/channels/{cid}")).1["state"], "Waiting");
    let (st, tick) = post_json(&mut e, "/api/schedule/tick", json!({"now_secs": 1600}));
    assert_eq!(st, 200);
    assert_eq!(tick["started"], json!([qjid]));
    assert_eq!(route(&mut e, "GET", &format!("/api/channels/{cid}")).1["state"], "Recording");
    let (st, tick) = post_json(&mut e, "/api/schedule/tick", json!({"now_secs": 1600}));
    assert_eq!(st, 200);
    assert_eq!(tick["started"], json!([]));

    // boundary durations 15 and 540 and the exactly-1h-ahead queue edge on fresh channels
    let c2 = create_channel(&mut e, "Cal Min", "SRT 2", "CalDav");
    let (st, out) = post_json(&mut e, &format!("/api/channels/{c2}/caldav/event"),
        json!({"event_start_secs": 1000, "duration_minutes": 15, "now_secs": 1000}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["action"], "started");
    assert_eq!(out["duration_secs"], 900);
    let c3 = create_channel(&mut e, "Cal Max", "SRT 3", "CalDav");
    let (st, out) = post_json(&mut e, &format!("/api/channels/{c3}/caldav/event"),
        json!({"event_start_secs": 1000, "duration_minutes": 540, "now_secs": 1000}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["action"], "started");
    assert_eq!(out["duration_secs"], 32_400);
    let c4 = create_channel(&mut e, "Cal Edge", "SRT 4", "CalDav");
    let (st, out) = post_json(&mut e, &format!("/api/channels/{c4}/caldav/event"),
        json!({"event_start_secs": 4600, "duration_minutes": 30, "now_secs": 1000}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["action"], "queued");
    assert_eq!(out["queue_window_allows"], true);
    assert_eq!(out["scheduled_start_secs"], 4600);

    // omitted now_secs falls back to the system clock: an event 60 s ahead is queued
    let c5 = create_channel(&mut e, "Cal Clock", "SRT 5", "CalDav");
    let real_now = opencapture_core::workflow::unix_now_secs().floor() as u64;
    let start = real_now + 60;
    let (st, out) = post_json(&mut e, &format!("/api/channels/{c5}/caldav/event"),
        json!({"event_start_secs": start, "duration_minutes": 30}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["action"], "queued");
    assert_eq!(out["scheduled_start_secs"], start);
}
