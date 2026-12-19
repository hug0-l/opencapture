//! UI-depth backend tests: channel options/gang/preview, Record dialog semantics,
//! Preferences/Notification Settings resource warnings, Tape Capture tapes/clips/EDL and
//! Group Portal details/users/import-export.
use opencapture_core::http::{csv_response, route, route_with_body};
use opencapture_core::workflow::{CaptureEngine, ChannelState, RecordOptions};
use serde_json::{json, Value};

fn post(e: &mut CaptureEngine, path: &str, body: Value) -> (u16, Value) {
    route_with_body(e, "POST", path, &body.to_string())
}
fn put(e: &mut CaptureEngine, path: &str, body: Value) -> (u16, Value) {
    route_with_body(e, "PUT", path, &body.to_string())
}
fn get(e: &mut CaptureEngine, path: &str) -> (u16, Value) {
    route(e, "GET", path)
}

#[test]
fn channel_options_gang_preview_and_fail_counts() {
    let mut e = CaptureEngine::new();
    let a = e.add_channel("A Capture", "SDI 1", opencapture_core::TriggerKind::Manual, 0).unwrap();
    let b = e.add_channel("B Capture", "SDI 2", opencapture_core::TriggerKind::Manual, 0).unwrap();
    let c = e.add_channel("C Recurring", "SRT 1", opencapture_core::TriggerKind::RecurringSegment, 30).unwrap();
    let d = e.add_channel("D DAI", "SDI 3", opencapture_core::TriggerKind::Dai, 0).unwrap();
    let ca = e.add_channel("E CalDAV", "SRT 2", opencapture_core::TriggerKind::CalDav, 0).unwrap();
    assert_eq!((a, b, c, d, ca), (1, 2, 3, 4, 5));

    // Channel options patch persists and is exposed on GET /api/channels.
    let (st, out) = put(&mut e, "/api/channels/1/options", json!({
        "gang": true, "timecode_source": "Computer Clock",
        "labels": {"Take": "1", "Camera": "A"},
        "variables": {"source_file": "reel1.mxf", "other": "x"},
        "audio_pair": 3, "audio_muted": false, "primary_output": " /media/out "
    }));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["options"]["gang"], true);
    assert_eq!(out["options"]["timecode_source"], "Computer Clock");
    assert_eq!(out["options"]["primary_output"], "/media/out");
    assert_eq!(out["channel"]["gang"], true);
    assert_eq!(out["channel"]["labels"]["Take"], "1");
    assert_eq!(out["channel"]["audio_pair"], 3);

    // Invalid option patches are rejected atomically.
    for bad in [
        json!({"timecode_source": "GPS"}),
        json!({"audio_pair": 9}),
        json!({"gang": "yes"}),
        json!({"labels": {"k": 5}}),
        json!({"bogus": true}),
    ] {
        let (st, _) = put(&mut e, "/api/channels/1/options", bad.clone());
        assert_eq!(st, 400, "{bad}");
    }
    assert_eq!(get(&mut e, "/api/channels/1").1["gang"], true);
    assert_eq!(put(&mut e, "/api/channels/99/options", json!({"gang": true})).0, 404);
    assert_eq!(put(&mut e, "/api/channels/abc/options", json!({"gang": true})).0, 400);

    // Gang All only gangs eligible trigger kinds; Ungang All clears everything.
    let (st, out) = post(&mut e, "/api/channels/gang", json!({"action": "gang_all"}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["ganged"], json!([1, 2, 3]));
    assert_eq!(out["skipped"].as_array().unwrap().len(), 2);
    assert_eq!(out["count"], 3);
    assert_eq!(get(&mut e, "/api/channels/4").1["gang"], false);
    assert_eq!(get(&mut e, "/api/channels/5").1["gang"], false);
    let (st, out) = post(&mut e, "/api/channels/gang", json!({"action": "ungang_all"}));
    assert_eq!(st, 200);
    assert_eq!(out["unganged"], json!([1, 2, 3, 4, 5]));
    for id in 1..=5 {
        assert_eq!(get(&mut e, &format!("/api/channels/{id}")).1["gang"], false);
    }
    assert_eq!(post(&mut e, "/api/channels/gang", json!({"action": "bogus"})).0, 400);
    assert_eq!(post(&mut e, "/api/channels/gang", json!({})).0, 400);

    // Re-gang 1 and 2 only.
    put(&mut e, "/api/channels/1/options", json!({"gang": true})).0;
    put(&mut e, "/api/channels/2/options", json!({"gang": true})).0;

    // Immediate ganged start preference gates Record Ganged and Record All.
    let (st, _) = post(&mut e, "/api/settings", json!({"preferences": {"immediate_ganged_start": false}}));
    assert_eq!(st, 200);
    let (st, out) = post(&mut e, "/api/channels/gang", json!({"action": "record_ganged"}));
    assert_eq!(st, 409, "{out}");
    assert_eq!(out["gated"], "immediate_ganged_start");
    let (st, out) = post(&mut e, "/api/channels/gang", json!({"action": "record_all"}));
    assert_eq!(st, 409, "{out}");
    assert_eq!(get(&mut e, "/api/channels/1").1["state"], "Waiting");
    post(&mut e, "/api/settings", json!({"preferences": {"immediate_ganged_start": true}}));

    // Record Ganged starts only ganged channels with the shared options.
    let (st, out) = post(&mut e, "/api/channels/gang", json!({
        "action": "record_ganged", "base_name": "GangTake", "primary_output": "/media/gang"
    }));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["ok"], true);
    assert_eq!(out["started"].as_array().unwrap().len(), 2);
    assert_eq!(out["started"][0]["channel_id"], 1);
    assert_eq!(out["started"][1]["channel_id"], 2);
    assert_eq!(get(&mut e, "/api/channels/1").1["state"], "Recording");
    assert_eq!(get(&mut e, "/api/channels/3").1["state"], "Waiting");
    let jobs = get(&mut e, "/api/jobs").1;
    let gang_job = jobs["jobs"].as_array().unwrap().iter().find(|j| j["base_name"] == "GangTake").unwrap();
    assert_eq!(gang_job["primary_output"], "/media/gang");

    // Immediate ganged stop preference gates Stop Ganged; then stop works.
    post(&mut e, "/api/settings", json!({"preferences": {"immediate_ganged_stop": false}}));
    let (st, out) = post(&mut e, "/api/channels/gang", json!({"action": "stop_ganged"}));
    assert_eq!(st, 409, "{out}");
    assert_eq!(out["gated"], "immediate_ganged_stop");
    post(&mut e, "/api/settings", json!({"preferences": {"immediate_ganged_stop": true}}));
    let (st, out) = post(&mut e, "/api/channels/gang", json!({"action": "stop_ganged"}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["stopped"].as_array().unwrap().len(), 2);
    assert_eq!(get(&mut e, "/api/channels/1").1["state"], "Pending");
    let (st, out) = post(&mut e, "/api/channels/gang", json!({"action": "stop_ganged"}));
    assert_eq!(st, 409, "{out}");

    // Preview payload uses real channel state + options.
    put(&mut e, "/api/channels/1", json!({"capture_input": "lavfi:testsrc2=size=640x360:rate=30"})).0;
    put(&mut e, "/api/channels/1/options", json!({"timecode_source": "Computer Clock", "audio_pair": 4})).0;
    let (st, p) = get(&mut e, "/api/channels/1/preview?now=3661.5");
    assert_eq!(st, 200, "{p}");
    assert_eq!(p["state"], "Pending");
    assert_eq!(p["timecode"], "01:01:01:15");
    assert_eq!(p["timecode_source"], "Computer Clock");
    assert_eq!(p["gang"], true);
    assert_eq!(p["queued_jobs"], 0);
    assert_eq!(p["audio"]["pairs"], 8);
    assert_eq!(p["audio"]["active_pair"], 4);
    assert_eq!(p["audio"]["levels"].as_array().unwrap().len(), 8);
    assert_eq!(p["video"]["resolution"], "640x360");
    assert_eq!(p["video"]["frame_rate"], 30);
    assert_eq!(p["labels"]["Take"], "1");
    assert_eq!(p["source_files"].as_array().unwrap().len(), 1);
    assert_eq!(p["outputs"]["primary"]["configured"], true);
    // The pending job's Record dialog output override wins over the channel option default.
    assert_eq!(p["outputs"]["primary"]["location"], "/media/gang");
    assert!(p["preview"]["thumbnail_url"].as_str().unwrap().contains("/api/channels/1/slate.svg?v="));
    assert_eq!(p["st2110"]["applicable"], false);
    // Timecode Source variants (channel #1 adds its 1 s source offset).
    for (src, expected) in [("Source", "01:01:02:15"), ("Analog LTC", "00:01:02:15"), ("RS422", "10:01:02:15"), ("None", "00:00:00:00")] {
        put(&mut e, "/api/channels/1/options", json!({"timecode_source": src})).0;
        let (_, p) = get(&mut e, "/api/channels/1/preview?now=3661.5");
        assert_eq!(p["timecode"], expected, "timecode source {src}");
    }
    assert_eq!(get(&mut e, "/api/channels/1/preview?now=bad").0, 400);
    assert_eq!(get(&mut e, "/api/channels/99/preview").0, 404);

    // Failed + queued job counts on channel JSON and preview.
    let (st, out) = post(&mut e, "/api/channels/1/fail", json!({}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["state"], "Failed");
    let ch1 = get(&mut e, "/api/channels/1").1;
    assert_eq!(ch1["failed_jobs"], 1);
    let (_, p) = get(&mut e, "/api/channels/1/preview?now=100");
    assert_eq!(p["failed_jobs"], 1);
    assert_eq!(p["outputs"]["primary"]["location"], "/media/out", "channel option default when no active job");
    // reset channel 1 to Waiting, then complete + reset channel 2, then queue two jobs.
    assert_eq!(post(&mut e, "/api/channels/1/reset", json!({})).0, 200);
    assert_eq!(post(&mut e, "/api/channels/2/complete", json!({})).0, 200);
    assert_eq!(post(&mut e, "/api/channels/2/reset", json!({})).0, 200);
    let (st, _) = post(&mut e, "/api/channels/2/queue", json!({"base_name": "q1"}));
    assert_eq!(st, 200);
    post(&mut e, "/api/channels/2/queue", json!({"base_name": "q2"}));
    assert_eq!(get(&mut e, "/api/channels/2").1["queued_jobs"], 2);
    let (_, p2) = get(&mut e, "/api/channels/2/preview?now=100");
    assert_eq!(p2["queued_jobs"], 2);
    assert_eq!(p2["state_word"], "Queued");
}

#[test]
fn record_dialog_semantics_and_timecode_rules() {
    let mut e = CaptureEngine::new();
    let manual = e.add_channel("Manual 1", "SDI 1", opencapture_core::TriggerKind::Manual, 0).unwrap();
    let rec = e.add_channel("Recurring 1", "SDI 2", opencapture_core::TriggerKind::RecurringSegment, 30).unwrap();

    // Record dialog options persist on the job: output locations + Disable Cue.
    let (st, out) = post(&mut e, &format!("/api/channels/{manual}/record"), json!({
        "base_name": "Take 9", "primary_output": "/store/primary", "secondary_output": "\\\\nas\\secondary",
        "disable_cue": true
    }));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["primary_output"], "/store/primary");
    assert_eq!(out["secondary_output"], "\\\\nas\\secondary");
    assert_eq!(out["disable_cue"], true);
    let jobs = get(&mut e, "/api/jobs").1;
    let job = &jobs["jobs"][0];
    assert_eq!(job["base_name"], "Take 9");
    assert_eq!(job["primary_output"], "/store/primary");
    assert_eq!(job["secondary_output"], "\\\\nas\\secondary");
    assert_eq!(job["disable_cue"], true);
    assert_eq!(post(&mut e, &format!("/api/channels/{manual}/stop"), json!({})).0, 200);
    assert_eq!(post(&mut e, &format!("/api/channels/{manual}/complete"), json!({})).0, 200);
    assert_eq!(post(&mut e, &format!("/api/channels/{manual}/reset"), json!({})).0, 200);

    // Invalid output location types / control characters -> 400.
    for bad in [
        json!({"primary_output": 5}),
        json!({"secondary_output": ["x"]}),
        json!({"primary_output": "bad\nloc"}),
        json!({"disable_cue": "yes"}),
        json!({"base_name": "bad/name"}),
    ] {
        let (st, out) = post(&mut e, &format!("/api/channels/{rec}/record"), bad.clone());
        assert_eq!(st, 400, "{bad} -> {out}");
    }

    // Timed Recording is not active for RecurringSegment channels (backend rule).
    let (st, out) = post(&mut e, &format!("/api/channels/{rec}/record"), json!({
        "timed": true, "start_timecode": "02:00:00:00", "duration_secs": 10
    }));
    assert_eq!(st, 409, "{out}");
    assert!(out["error"].as_str().unwrap().contains("Timed Recording is not active"));
    assert_eq!(get(&mut e, &format!("/api/channels/{rec}")).1["state"], "Waiting");
    // A non-timed immediate record still works on a RecurringSegment channel.
    let (st, out) = post(&mut e, &format!("/api/channels/{rec}/record"), json!({"base_name": "RecNow", "disable_cue": true}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["state"], "Recording");
    post(&mut e, &format!("/api/channels/{rec}/resume_does_not_exist"), json!({}));
    post(&mut e, &format!("/api/channels/{rec}/stop"), json!({}));
    post(&mut e, &format!("/api/channels/{rec}/complete"), json!({}));
    post(&mut e, &format!("/api/channels/{rec}/reset"), json!({}));

    // Deterministic timecode rules with the engine clock at 02:00:30.
    let now = 2.0 * 3600.0 + 30.0;
    let start_in_window = RecordOptions::from_json(&json!({
        "base_name": "TimedNow", "timed": true, "start_timecode": "02:00:00:00", "stop_timecode": "02:00:10:01"
    })).unwrap();
    let jid = e.start_channel_recording_at_epoch(manual, &start_in_window, now, 1000.0).unwrap();
    let j = e.job(jid).unwrap();
    assert_eq!(e.channel(manual).unwrap().state, ChannelState::Recording);
    assert!(!j.next_day);
    assert_eq!(j.start_offset_secs, 0);
    // Mark-OUT excluded: 10 s + 1 frame rounds up to 11 s.
    assert_eq!(j.duration_secs, Some(11));
    assert_eq!(j.scheduled_start_secs, None);
    e.stop_channel(manual).unwrap();
    e.complete_channel(manual).unwrap();
    e.reset_channel(manual).unwrap();

    // Record Duration overrides Stop.
    let dur_override = RecordOptions::from_json(&json!({
        "base_name": "RecDur", "timed": true, "start_timecode": "02:00:00:00",
        "stop_timecode": "02:00:50:00", "duration_secs": 7
    })).unwrap();
    let jid = e.start_channel_recording_at_epoch(manual, &dur_override, now, 1000.0).unwrap();
    assert_eq!(e.job(jid).unwrap().duration_secs, Some(7));
    e.stop_channel(manual).unwrap();
    e.complete_channel(manual).unwrap();
    e.reset_channel(manual).unwrap();

    // Start 61 s in the past schedules the next day (+24 h) and stays Waiting until tick_time.
    let start_past = RecordOptions::from_json(&json!({
        "base_name": "Tomorrow", "timed": true, "start_timecode": "01:59:29:00", "duration_secs": 30
    })).unwrap();
    let jid = e.start_channel_recording_at_epoch(manual, &start_past, 2.0 * 3600.0 + 30.0, 10_000.0).unwrap();
    let j = e.job(jid).unwrap();
    assert_eq!(e.channel(manual).unwrap().state, ChannelState::Waiting);
    assert_eq!(j.state, ChannelState::Queued);
    assert!(j.next_day);
    assert_eq!(j.start_offset_secs, 86_400 - 61);
    assert_eq!(j.scheduled_start_secs, Some(10_000 + 86_400 - 61));
    // Equal start/stop is rejected regardless of duration override absence.
    let bad = RecordOptions::from_json(&json!({"timed": true, "start_timecode": "02:00:00:00", "stop_timecode": "02:00:00:00"})).unwrap();
    assert!(e.start_channel_recording_at(manual, &bad, now).is_err());
}

#[test]
fn preferences_notifications_and_resource_status_routes() {
    let mut e = CaptureEngine::new();
    let (st, s) = get(&mut e, "/api/settings");
    assert_eq!(st, 200);
    assert_eq!(s["preferences"]["confirm_before_start"], false);
    assert_eq!(s["preferences"]["immediate_ganged_start"], true);
    assert_eq!(s["preferences"]["immediate_ganged_stop"], true);
    assert_eq!(s["notifications"]["disk"]["high"], 90);
    assert_eq!(s["notifications"]["disk"]["critical"], 98);
    assert_eq!(s["notifications"]["cpu"]["high"], 80);
    assert_eq!(s["notifications"]["cpu"]["critical"], 90);
    assert_eq!(s["notifications"]["gpu_util"]["high"], 90);
    assert_eq!(s["notifications"]["gpu_util"]["critical"], 100);
    assert_eq!(s["notifications"]["gpu_memory"]["critical"], 95);
    assert_eq!(s["notifications"]["memory"]["critical"], 95);
    assert_eq!(s["notifications"]["nic"]["critical"], 95);
    assert_eq!(s["network"]["rtmp_port"], 1935);

    // Preferences + Notification settings patch with validation and atomicity.
    let (st, s) = post(&mut e, "/api/settings", json!({
        "preferences": {"confirm_before_start": true, "confirm_before_stop": true},
        "notifications": {"disk": {"high": 85, "critical": 95}, "cpu": {"high": 70, "critical": 112}},
        "network": {"rtmp_port": 1940, "preview_port_min": 2000, "preview_port_max": 3000}
    }));
    assert_eq!(st, 200, "{s}");
    assert_eq!(s["preferences"]["confirm_before_start"], true);
    assert_eq!(s["preferences"]["confirm_before_stop"], true);
    assert_eq!(s["notifications"]["disk"]["high"], 85);
    assert_eq!(s["notifications"]["cpu"]["critical"], 112);
    assert_eq!(s["network"]["rtmp_port"], 1940);
    let before = get(&mut e, "/api/settings").1;
    for bad in [
        json!({"notifications": {"disk": {"high": 96, "critical": 95}}}),
        json!({"notifications": {"cpu": {"high": 80, "critical": 113}}}),
        json!({"notifications": {"nic": {"high": 95, "critical": 95}}}),
        json!({"preferences": {"confirm_before_stop": "yes"}}),
        json!({"network": {"preview_port_min": 4000, "preview_port_max": 3000}}),
        json!({"network": {"rtmp_port": 70000}}),
        json!({"preferences": {"confirm_before_start": false}, "network": {"rtmp_port": 0}}),
    ] {
        let (st, out) = post(&mut e, "/api/settings", bad.clone());
        assert_eq!(st, 400, "{bad} -> {out}");
    }
    assert_eq!(get(&mut e, "/api/settings").1, before, "failed patches must be atomic");

    // Initial status is always 200 with detected flags; no reported GPU yet.
    let (st, st0) = get(&mut e, "/api/notifications/status");
    assert_eq!(st, 200, "{st0}");
    assert_eq!(st0["enabled"], true);
    assert_eq!(st0["thresholds"]["disk"]["high"], 85);
    assert!(st0["detected"]["gpu"].is_boolean());
    assert!(st0["metrics"].as_object().unwrap().contains_key("cpu_pct"));

    // Report high disk / critical CPU -> non-blocking warnings.
    let (st, out) = post(&mut e, "/api/resources/report", json!({"disk_pct": 86, "cpu_pct": 95, "gpu_util_pct": 92, "memory_pct": 50}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["status"]["detected"]["gpu"], true);
    let w = out["status"]["warnings"].as_array().unwrap();
    assert_eq!(w.len(), 3, "{w:?}");
    assert!(w.iter().any(|x| x["resource"] == "disk" && x["level"] == "High" && x["threshold"] == 85));
    assert!(w.iter().any(|x| x["resource"] == "cpu" && x["level"] == "High" && x["value"] == 95 && x["threshold"] == 70));
    assert!(w.iter().any(|x| x["resource"] == "gpu_util" && x["level"] == "High" && x["threshold"] == 90));
    assert!(w.iter().all(|x| x["message"].as_str().unwrap().contains("threshold")));

    // Report merges over previous readings and null clears a value.
    let (st, out) = post(&mut e, "/api/resources/report", json!({"disk_pct": 10, "gpu_util_pct": null}));
    assert_eq!(st, 200, "{out}");
    let w = out["status"]["warnings"].as_array().unwrap();
    assert!(w.iter().all(|x| x["resource"] != "disk"));
    assert!(w.iter().all(|x| x["resource"] != "gpu_util"));
    assert!(w.iter().any(|x| x["resource"] == "cpu" && x["level"] == "High"));
    // Disabling notifications silences warnings without blocking anything.
    post(&mut e, "/api/settings", json!({"notifications": {"enabled": false}}));
    let (_, status) = get(&mut e, "/api/notifications/status");
    assert_eq!(status["enabled"], false);
    assert_eq!(status["warnings"], json!([]));
    post(&mut e, "/api/settings", json!({"notifications": {"enabled": true}}));

    // Invalid reports -> 400.
    for bad in [json!({}), json!({"disk_pct": 101}), json!({"cpu_pct": -1}), json!({"cpu_pct": 112}), json!({"nic_pct": "50"}), json!([])] {
        let (st, out) = post(&mut e, "/api/resources/report", bad.clone());
        assert_eq!(st, 400, "{bad} -> {out}");
    }
    // Recording still works while warnings are active.
    let cid = e.add_channel("Warn Ch", "SDI 1", opencapture_core::TriggerKind::Manual, 0).unwrap();
    let (st, out) = post(&mut e, &format!("/api/channels/{cid}/record"), json!({"disable_cue": true}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["state"], "Recording");
}

#[test]
fn tape_capture_tapes_clips_order_edl_and_jobs() {
    let mut e = CaptureEngine::new();
    // No Tape workflow yet -> capture fails cleanly.
    let (st, t1) = post(&mut e, "/api/tape/tapes", json!({"name": "Reel 1"}));
    assert_eq!(st, 201, "{t1}");
    let tape_id = t1["id"].as_u64().unwrap();
    assert_eq!(t1["tape"]["name"], "Reel 1");
    assert_eq!(post(&mut e, "/api/tape/tapes", json!({"name": "Reel 1"})).0, 409);
    assert_eq!(post(&mut e, "/api/tape/tapes", json!({"name": "  "})).0, 400);
    assert_eq!(post(&mut e, "/api/tape/capture/whole", json!({"tape_id": tape_id})).0, 400);

    // Tape workflow for job wiring.
    let (st, wf) = post(&mut e, "/api/workflows", json!({
        "name": "VTR 1 - Tape", "source": "VTR 1", "trigger": "Manual", "actions": ["Tape"],
        "outputs": [{"name": "Primary", "kind": "File", "template": "{base}.ts"}]
    }));
    assert_eq!(st, 201, "{wf}");
    let wf_id = wf["id"].as_u64().unwrap();

    // Clips: Mark In/Out, Duration derived, Duration override, Duration Lock.
    let (st, c1) = post(&mut e, "/api/tape/clips", json!({
        "tape_id": tape_id, "name": "Clip A", "mark_in": "01:00:00:00", "mark_out": "01:00:10:00",
        "metadata": {"label": "open"}, "log": {"note": "first"}
    }));
    assert_eq!(st, 201, "{c1}");
    let c1_id = c1["id"].as_u64().unwrap();
    assert_eq!(c1["clip"]["duration_secs"], 10);
    assert_eq!(c1["clip"]["tape_name"], "Reel 1");
    assert_eq!(c1["clip"]["metadata"]["label"], "open");
    let (st, c2) = post(&mut e, "/api/tape/clips", json!({
        "tape_id": tape_id, "name": "Clip B", "mark_in": "02:00:00:00", "duration_secs": 30
    }));
    assert_eq!(st, 201, "{c2}");
    let c2_id = c2["id"].as_u64().unwrap();
    assert_eq!(c2["clip"]["mark_out"], "02:00:30:00");
    assert_eq!(c2["clip"]["duration_secs"], 30);
    let (st, c3) = post(&mut e, "/api/tape/clips", json!({
        "tape_id": tape_id, "name": "Clip C", "mark_in": "03:00:00:00", "duration_secs": 15, "duration_locked": true
    }));
    assert_eq!(st, 201, "{c3}");
    let c3_id = c3["id"].as_u64().unwrap();
    // Duration Lock: moving Mark In shifts Mark Out keeping 15 s.
    let (st, c3u) = put(&mut e, &format!("/api/tape/clips/{c3_id}"), json!({"mark_in": "03:01:00:00"}));
    assert_eq!(st, 200, "{c3u}");
    assert_eq!(c3u["clip"]["mark_out"], "03:01:15:00");
    assert_eq!(c3u["clip"]["duration_secs"], 15);
    // Duration edit updates Mark Out; Mark-OUT excluded span wraps at midnight.
    let (st, c1u) = put(&mut e, &format!("/api/tape/clips/{c1_id}"), json!({"duration_secs": 12}));
    assert_eq!(st, 200, "{c1u}");
    assert_eq!(c1u["clip"]["mark_out"], "01:00:12:00");
    let (st, wrap) = post(&mut e, "/api/tape/clips", json!({"tape_id": tape_id, "name": "Wrap", "mark_in": "23:59:55:00", "mark_out": "00:00:05:00"}));
    assert_eq!(st, 201, "{wrap}");
    assert_eq!(wrap["clip"]["duration_secs"], 10);
    let wrap_id = wrap["id"].as_u64().unwrap();
    // Invalid clip bodies.
    for bad in [
        json!({"mark_in": "01:00:00:00"}),
        json!({"name": "x", "mark_in": "bad"}),
        json!({"name": "x", "mark_in": "01:00:00:00", "mark_out": "01:00:00:00"}),
        json!({"name": "x", "duration_secs": 0}),
        json!({"name": "x", "duration_secs": 5}),
        json!({"name": "x", "unknown": 1}),
    ] {
        let (st, out) = post(&mut e, "/api/tape/clips", bad.clone());
        assert_eq!(st, 400, "{bad} -> {out}");
    }
    assert_eq!(post(&mut e, "/api/tape/clips", json!({"tape_id": 999, "name": "x"})).0, 404);

    // Trash / restore + delete.
    let (st, tr) = put(&mut e, &format!("/api/tape/clips/{wrap_id}"), json!({"trashed": true}));
    assert_eq!(st, 200);
    assert_eq!(tr["clip"]["trashed"], true);
    put(&mut e, &format!("/api/tape/clips/{wrap_id}"), json!({"trashed": false})).0;

    // Clip stitch order + Timecode Override (default 01:00:00;00).
    let (_, clips0) = get(&mut e, "/api/tape/clips?tape_id=1");
    assert_eq!(clips0["timecode_override"], "01:00:00;00");
    let (st, ord) = post(&mut e, "/api/tape/order", json!({
        "tape_id": tape_id, "clip_ids": [c2_id, c1_id, c3_id, wrap_id], "timecode_override": "01:30:00;00"
    }));
    assert_eq!(st, 200, "{ord}");
    assert_eq!(ord["order"], json!([c2_id, c1_id, c3_id, wrap_id]));
    assert_eq!(ord["timecode_override"], "01:30:00;00");
    let (_, clips1) = get(&mut e, "/api/tape/clips?tape_id=1");
    assert_eq!(clips1["clips"][0]["id"], c2_id);
    assert_eq!(clips1["clips"][1]["id"], c1_id);
    assert_eq!(clips1["timecode_override"], "01:30:00;00");
    assert_eq!(post(&mut e, "/api/tape/order", json!({"tape_id": tape_id, "clip_ids": []})).0, 400);
    assert_eq!(post(&mut e, "/api/tape/order", json!({"tape_id": tape_id, "clip_ids": [c1_id, c1_id]})).0, 400);
    assert_eq!(post(&mut e, "/api/tape/order", json!({"tape_id": tape_id, "clip_ids": [9999]})).0, 404);
    // Invalid override must not persist partial order mutation.
    let before_clips = get(&mut e, "/api/tape/clips?tape_id=1").1;
    let (st, _) = post(&mut e, "/api/tape/order", json!({"tape_id": tape_id, "clip_ids": [c1_id, c2_id], "timecode_override": "nope"}));
    assert_eq!(st, 400);
    assert_eq!(get(&mut e, "/api/tape/clips?tape_id=1").1, before_clips);

    // EDL export JSON + CSV download handler.
    let (st, edl) = get(&mut e, "/api/tape/edl?tape_id=1&workflow=VTR%201%20-%20Tape");
    assert_eq!(st, 200, "{edl}");
    assert_eq!(edl["filename"], "VTR 1 - Tape.csv");
    assert_eq!(edl["rows"], 4);
    let csv = edl["csv"].as_str().unwrap();
    assert!(csv.starts_with("Tape Name,Clip Name,Mark In,Mark Out\r\n"));
    assert!(csv.contains("Reel 1,Clip B,02:00:00:00,02:00:30:00\r\n"));
    let (st, ct, body) = csv_response(&e, "GET", "/api/tape/edl.csv?tape_id=1&workflow=VTR%201%20-%20Tape").unwrap();
    assert_eq!(st, 200);
    assert!(ct.starts_with("text/csv"));
    assert_eq!(body, csv);
    assert_eq!(csv_response(&e, "GET", "/api/tape/edl.csv?tape_id=99").unwrap().0, 404);
    assert_eq!(csv_response(&e, "POST", "/api/tape/edl.csv").unwrap().0, 405);
    assert!(csv_response(&e, "GET", "/api/other").is_none());

    // EDL import: JSON {csv} and raw CSV body; creates missing tapes/quoted names.
    let import_csv = "Tape Name,Clip Name,Mark In,Mark Out\r\nReel 2,\"Clip, One\",00:00:00:00,00:00:05:00\r\nReel 1,\"Clip \"\"Two\"\"\",01:00:15:00,01:00:20:00\r\n";
    let (st, imp) = post(&mut e, "/api/tape/edl/import", json!({"csv": import_csv}));
    assert_eq!(st, 200, "{imp}");
    assert_eq!(imp["imported"], 2);
    assert_eq!(imp["tapes_created"], 1);
    assert_eq!(imp["clips_added"], 2);
    let (_, tapes) = get(&mut e, "/api/tape/tapes");
    assert_eq!(tapes["count"], 2);
    // Raw CSV body without header.
    let (st, imp2) = route_with_body(&mut e, "POST", "/api/tape/edl/import", "Reel 3,Clip Raw,00:00:00:00,00:00:02:00");
    assert_eq!(st, 200, "{imp2}");
    assert_eq!(imp2["imported"], 1);
    for bad in [
        "",
        "Tape,Clip,00:00:00:00",
        "Tape,Clip,00:00:05:00,00:00:05:00",
        r#"{"csv": 5}"#,
        r#"{"csv": ""}"#,
    ] {
        let (st, out) = route_with_body(&mut e, "POST", "/api/tape/edl/import", bad);
        assert_eq!(st, 400, "{bad:?} -> {out}");
    }

    // Whole Tape Capture records through the Tape workflow + creates the clip.
    let (st, whole) = post(&mut e, "/api/tape/capture/whole", json!({
        "tape_id": tape_id, "clip_name": "Whole Tape Capture", "workflow_id": wf_id, "output_location": "/media/tape"
    }));
    assert_eq!(st, 200, "{whole}");
    assert_eq!(whole["action"], "capture_whole_tape");
    assert_eq!(whole["workflow_id"], wf_id);
    assert_eq!(whole["job_state"], "Recording");
    assert_eq!(whole["state"], "Recording");
    assert_eq!(whole["base_name"], "Whole Tape Capture");
    assert_eq!(whole["clip"]["mark_in"], "00:00:00:00");
    assert_eq!(whole["clip"]["mark_out"], "23:59:59:00");
    assert_eq!(whole["clip"]["captured"], true);
    assert_eq!(whole["clip"]["metadata"]["mode"], "whole_tape");
    let jobs = get(&mut e, "/api/jobs?action=Tape").1;
    assert_eq!(jobs["jobs"].as_array().unwrap().len(), 1);
    assert_eq!(jobs["jobs"][0]["state"], "Recording");
    let ch_id = whole["channel_id"].as_u64().unwrap();
    // Channel is busy -> 409 for another capture attempt.
    let (st, out) = post(&mut e, "/api/tape/capture/clips", json!({"tape_id": tape_id, "clip_ids": [c2_id]}));
    assert_eq!(st, 409, "{out}");
    // Stop/complete/reset the channel so Capture Clips can run.
    post(&mut e, &format!("/api/channels/{ch_id}/stop"), json!({}));
    post(&mut e, &format!("/api/channels/{ch_id}/complete"), json!({}));
    post(&mut e, &format!("/api/channels/{ch_id}/reset"), json!({}));

    let (st, cap) = post(&mut e, "/api/tape/capture/clips", json!({
        "tape_id": tape_id, "clip_ids": [c2_id, c1_id], "workflow_id": wf_id,
        "base_name": "ReelTake", "output_location": "/media/reel",
        "primary_configuration": "MP4", "secondary_configuration": "Proxy", "disable_secondary": true
    }));
    assert_eq!(st, 200, "{cap}");
    assert_eq!(cap["action"], "capture_clips");
    assert_eq!(cap["clip_ids"], json!([c2_id, c1_id]));
    assert_eq!(cap["clips"].as_array().unwrap().len(), 2);
    assert_eq!(cap["clips"][0]["id"], c2_id);
    assert_eq!(cap["clips"][0]["captured"], true);
    assert_eq!(cap["clips"][0]["output_location"], "/media/reel");
    assert_eq!(cap["clips"][0]["metadata"]["mode"], "capture_clips");
    assert_eq!(cap["base_name"], "ReelTake");
    assert_eq!(cap["output_location"], "/media/reel");
    assert_eq!(cap["disable_secondary"], true);
    assert_eq!(cap["disable_secondary"], true);
    assert_eq!(cap["job_state"], "Recording");
    assert_eq!(cap["timecode_override"], "01:30:00;00");
    let jobs = get(&mut e, "/api/jobs?action=Tape").1;
    let job = jobs["jobs"].as_array().unwrap().iter().find(|j| j["base_name"] == "ReelTake").unwrap();
    assert_eq!(job["primary_output"], "/media/reel");
    assert_eq!(job["timed"], false);

    // Capture error cases: no clips, clip not on tape, trashed tape, missing tape.
    assert_eq!(post(&mut e, "/api/tape/capture/clips", json!({"tape_id": tape_id, "clip_ids": []})).0, 400);
    assert_eq!(post(&mut e, "/api/tape/capture/clips", json!({"tape_id": tape_id, "clip_ids": [9999]})).0, 404);
    assert_eq!(post(&mut e, "/api/tape/capture/whole", json!({"tape_id": 999})).0, 404);
    assert_eq!(post(&mut e, "/api/tape/capture/whole", json!({"tape_id": tape_id, "workflow_id": 999})).0, 400);
    // Non-Tape workflow is rejected.
    let (st, capw) = post(&mut e, "/api/workflows", json!({
        "name": "Capture Only", "source": "SDI 1", "trigger": "Manual", "actions": ["Capture"],
        "outputs": [{"name": "Primary", "kind": "Mimir", "template": "{base}.{index}"}]
    }));
    assert_eq!(st, 201, "{capw}");
    let capw_id = capw["id"].as_u64().unwrap();
    assert_eq!(post(&mut e, "/api/tape/capture/whole", json!({"tape_id": tape_id, "workflow_id": capw_id})).0, 400);

    // Tape rename/trash/delete; deleting a tape deletes its clips.
    let (st, t2) = post(&mut e, "/api/tape/tapes", json!({"name": "Temp Tape"}));
    assert_eq!(st, 201);
    let t2_id = t2["id"].as_u64().unwrap();
    assert_eq!(post(&mut e, "/api/tape/clips", json!({"tape_id": t2_id, "name": "Temp Clip", "mark_in": "00:00:00:00", "mark_out": "00:00:01:00"})).0, 201);
    let (st, ren) = put(&mut e, &format!("/api/tape/tapes/{t2_id}"), json!({"name": "Renamed Tape", "trashed": true}));
    assert_eq!(st, 200, "{ren}");
    assert_eq!(ren["tape"]["name"], "Renamed Tape");
    assert_eq!(ren["tape"]["trashed"], true);
    assert_eq!(put(&mut e, &format!("/api/tape/tapes/{t2_id}"), json!({"name": "Reel 1"})).0, 409);
    assert_eq!(post(&mut e, "/api/tape/capture/whole", json!({"tape_id": t2_id})).0, 409, "trashed tape cannot capture");
    let (st, del) = route(&mut e, "DELETE", &format!("/api/tape/tapes/{t2_id}"));
    assert_eq!(st, 200, "{del}");
    assert_eq!(del["clips_deleted"], 1);
    let (_, clips_all) = get(&mut e, "/api/tape/clips");
    assert!(clips_all["clips"].as_array().unwrap().iter().all(|c| c["tape_id"] != t2_id));
    assert_eq!(route(&mut e, "DELETE", "/api/tape/tapes/999").0, 404);
    assert_eq!(route(&mut e, "DELETE", &format!("/api/tape/clips/{wrap_id}")).0, 200);
    assert_eq!(route(&mut e, "DELETE", &format!("/api/tape/clips/{wrap_id}")).0, 404);
}

#[test]
fn group_portal_details_users_and_import_export() {
    let mut e = CaptureEngine::new();
    let (st, g) = post(&mut e, "/api/groups", json!({
        "name": "Studio A", "address": "10.0.0.20", "port": 8084,
        "users": [{"name": "alice", "role": "Administrator"}, "bob"],
        "extra_servers": ["srv-extra-1"], "inactive_specifications": ["legacy-1"]
    }));
    assert_eq!(st, 201, "{g}");
    let gid = g["id"].as_u64().unwrap();
    assert_eq!(g["group"]["extra_servers"], json!(["srv-extra-1"]));
    assert_eq!(g["group"]["inactive_specifications"], json!(["legacy-1"]));

    // Systems detail derives from real channels.
    e.add_channel("SDI 1 - Capture", "SDI 1", opencapture_core::TriggerKind::Manual, 0).unwrap();
    e.add_channel("SRT 1 - Capture", "SRT 1", opencapture_core::TriggerKind::WebService, 0).unwrap();
    let (st, detail) = get(&mut e, &format!("/api/groups/{gid}"));
    assert_eq!(st, 200, "{detail}");
    assert_eq!(detail["group"]["name"], "Studio A");
    assert_eq!(detail["details"]["connection"]["chiclet"], "Configured");
    assert_eq!(detail["details"]["connection"]["address"], "10.0.0.20");
    assert_eq!(detail["details"]["auth"]["chiclet"], "Configured");
    assert_eq!(detail["details"]["auth"]["users"], 2);
    assert_eq!(detail["details"]["redundancy"]["chiclet"], "Redundant");
    assert_eq!(detail["details"]["licensing"]["mode"], "Open Source");
    assert_eq!(detail["details"]["systems"].as_array().unwrap().len(), 2);
    assert_eq!(detail["details"]["systems"][0]["name"], "SDI 1 - Capture");
    assert_eq!(detail["details"]["extra_servers"], json!(["srv-extra-1"]));
    assert_eq!(detail["details"]["inactive_specifications"], json!(["legacy-1"]));
    assert_eq!(detail["details"]["peer_address"], "10.0.0.20");
    assert_eq!(get(&mut e, "/api/groups/999").0, 404);

    // User CRUD routes.
    let (st, added) = post(&mut e, &format!("/api/groups/{gid}/users"), json!({"name": "carol", "role": "Scheduler"}));
    assert_eq!(st, 201, "{added}");
    assert_eq!(added["user"]["role"], "Scheduler");
    assert_eq!(added["group"]["users"].as_array().unwrap().len(), 3);
    assert_eq!(post(&mut e, &format!("/api/groups/{gid}/users"), json!({"name": "carol", "role": "Monitor"})).0, 409);
    assert_eq!(post(&mut e, &format!("/api/groups/{gid}/users"), json!({"name": "dave", "role": "Root"})).0, 400);
    assert_eq!(post(&mut e, "/api/groups/999/users", json!({"name": "x"})).0, 404);
    let (st, updated) = put(&mut e, &format!("/api/groups/{gid}/users/carol"), json!({"role": "Monitor"}));
    assert_eq!(st, 200, "{updated}");
    assert_eq!(updated["user"]["role"], "Monitor");
    assert_eq!(updated["user"]["name"], "carol");
    let (st, renamed) = put(&mut e, &format!("/api/groups/{gid}/users/carol"), json!({"name": "carol2"}));
    assert_eq!(st, 200, "{renamed}");
    assert_eq!(renamed["user"]["name"], "carol2");
    assert_eq!(put(&mut e, &format!("/api/groups/{gid}/users/carol2"), json!({"role": "Root"})).0, 400);
    assert_eq!(put(&mut e, &format!("/api/groups/{gid}/users/missing"), json!({"role": "Operator"})).0, 404);
    let (st, removed) = route(&mut e, "DELETE", &format!("/api/groups/{gid}/users/carol2"));
    assert_eq!(st, 200, "{removed}");
    assert_eq!(removed["deleted"]["name"], "carol2");
    assert_eq!(route(&mut e, "DELETE", &format!("/api/groups/{gid}/users/carol2")).0, 404);
    // Other users intact.
    let (_, detail) = get(&mut e, &format!("/api/groups/{gid}"));
    assert_eq!(detail["group"]["users"].as_array().unwrap().len(), 2);

    // PUT group updates extra servers / inactive specs / address.
    let (st, upd) = put(&mut e, &format!("/api/groups/{gid}"), json!({
        "extra_servers": ["srv-extra-2", "srv-extra-3"], "inactive_specifications": [], "address": "10.0.0.99"
    }));
    assert_eq!(st, 200, "{upd}");
    assert_eq!(upd["group"]["address"], "10.0.0.99");
    assert_eq!(upd["group"]["extra_servers"], json!(["srv-extra-2", "srv-extra-3"]));
    assert_eq!(put(&mut e, &format!("/api/groups/{gid}"), json!({"extra_servers": ["a", "a"]})).0, 400);
    assert_eq!(put(&mut e, &format!("/api/groups/{gid}"), json!({"inactive_specifications": [5]})).0, 400);
    assert_eq!(get(&mut e, &format!("/api/groups/{gid}")).1["group"]["address"], "10.0.0.99");

    // Export -> groups.json shape; import merge + replace, validated atomically.
    let (st, exp) = get(&mut e, "/api/groups/export");
    assert_eq!(st, 200, "{exp}");
    assert_eq!(exp["version"], 1);
    assert_eq!(exp["count"], 1);
    assert_eq!(exp["groups"][0]["name"], "Studio A");
    assert_eq!(exp["groups"][0]["extra_servers"], json!(["srv-extra-2", "srv-extra-3"]));

    let (st, imp) = post(&mut e, "/api/groups/import", json!({
        "groups": [
            {"name": "Studio A", "address": "10.0.0.100", "users": ["alice"]},
            {"name": "Studio B", "address": "10.0.0.30", "port": 9000}
        ]
    }));
    assert_eq!(st, 200, "{imp}");
    assert_eq!(imp["imported"], 2);
    assert_eq!(imp["added"], 1);
    assert_eq!(imp["updated"], 1);
    assert_eq!(imp["count"], 2);
    let (_, list) = get(&mut e, "/api/groups");
    assert_eq!(list["count"], 2);
    let studio_a = list["groups"].as_array().unwrap().iter().find(|g| g["name"] == "Studio A").unwrap();
    assert_eq!(studio_a["address"], "10.0.0.100");
    assert_eq!(studio_a["id"], gid);

    // Invalid imports leave groups untouched.
    let before = get(&mut e, "/api/groups").1;
    for bad in [
        json!({"groups": "nope"}),
        json!({"groups": [{"name": "X", "address": "a"}, {"name": "X", "address": "b"}]}),
        json!({"groups": [{"name": "Y", "address": "a", "users": [{"name": "u", "role": "Root"}]}]}),
        json!({"groups": [{"name": "Y", "address": "a"}], "mode": "bogus"}),
    ] {
        let (st, out) = post(&mut e, "/api/groups/import", bad.clone());
        assert_eq!(st, 400, "{bad} -> {out}");
    }
    assert_eq!(get(&mut e, "/api/groups").1, before);

    // Replace mode replaces the whole store.
    let (st, rep) = post(&mut e, "/api/groups/import", json!({
        "mode": "replace",
        "groups": [{"name": "Only Group", "address": "10.0.0.50"}]
    }));
    assert_eq!(st, 200, "{rep}");
    assert_eq!(rep["count"], 1);
    assert_eq!(rep["groups"][0]["name"], "Only Group");
    assert_eq!(get(&mut e, "/api/groups").1["count"], 1);
    assert_eq!(post(&mut e, "/api/groups/import", json!({})).0, 400);
}

#[test]
fn serve_exposes_csv_edl_ui_assets_and_status_over_http() {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    fn raw_http(port: u16, method: &str, path: &str, body: &str) -> (u16, String, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        s.write_all(req.as_bytes()).unwrap();
        let mut buf = String::new();
        let _ = s.read_to_string(&mut buf);
        let status = buf.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
        let (head, resp) = buf.split_once("\r\n\r\n").unwrap_or((&buf, ""));
        let ctype = head.lines().find_map(|line| {
            let (k, v) = line.split_once(':')?;
            if k.trim().eq_ignore_ascii_case("content-type") { Some(v.trim().to_ascii_lowercase()) } else { None }
        }).unwrap_or_default();
        (status, ctype, resp.to_string())
    }

    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_opencapture"))
        .args(["serve", &port.to_string()])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().unwrap();
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        if start.elapsed() > Duration::from_secs(5) { let _ = child.kill(); let _ = child.wait(); panic!("server did not start"); }
        std::thread::sleep(Duration::from_millis(30));
    }

    // Tape + clip creation over HTTP.
    let (st, _, body) = raw_http(port, "POST", "/api/tape/tapes", r#"{"name":"Reel HTTP"}"#);
    assert_eq!(st, 201, "{body}");
    let (st, _, body) = raw_http(port, "POST", "/api/tape/clips", r#"{"tape_id":1,"name":"HTTP Clip","mark_in":"01:00:00:00","mark_out":"01:00:05:00"}"#);
    assert_eq!(st, 201, "{body}");
    // CSV export is served with text/csv (not JSON).
    let (st, ctype, csv) = raw_http(port, "GET", "/api/tape/edl.csv?tape_id=1", "");
    assert_eq!(st, 200, "{csv}");
    assert!(ctype.starts_with("text/csv"), "content-type was {ctype}");
    assert!(csv.starts_with("Tape Name,Clip Name,Mark In,Mark Out"));
    assert!(csv.contains("Reel HTTP,HTTP Clip,01:00:00:00,01:00:05:00"));
    // JSON EDL export names the file after the workflow query.
    let (st, ctype, body) = raw_http(port, "GET", "/api/tape/edl?tape_id=1&workflow=VTR%201%20-%20Tape", "");
    assert_eq!(st, 200);
    assert!(ctype.starts_with("application/json"));
    let json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["filename"], "VTR 1 - Tape.csv");
    // Console assets and notification status stay available over HTTP.
    let (st, ctype, html) = raw_http(port, "GET", "/", "");
    assert_eq!(st, 200);
    assert!(ctype.starts_with("text/html"));
    for label in ["Clip panel", "Whole Tape Capture", "Group Details", "Notification Settings", "Gang All"] {
        assert!(html.contains(label), "served index.html missing {label}");
    }
    let (st, ctype, status) = raw_http(port, "GET", "/api/notifications/status", "");
    assert_eq!(st, 200);
    assert!(ctype.starts_with("application/json"));
    let status: Value = serde_json::from_str(&status).unwrap();
    assert!(status["thresholds"]["disk"]["high"].is_number());
    assert!(status["metrics"].is_object());

    let _ = child.kill();
    let _ = child.wait();
}

fn wav_pcm16_stereo(sample_rate: u32, samples: &[(i16, i16)]) -> Vec<u8> {
    let data_len = (samples.len() * 4) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&2u16.to_le_bytes()); // channels
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for (l, r) in samples {
        out.extend_from_slice(&l.to_le_bytes());
        out.extend_from_slice(&r.to_le_bytes());
    }
    out
}

fn tone_frames(sample_rate: u32, secs: f64) -> Vec<(i16, i16)> {
    let n = (sample_rate as f64 * secs) as usize;
    (0..n).map(|i| {
        let v = ((i as f64 * 2.0 * std::f64::consts::PI * 440.0 / sample_rate as f64).sin() * 9000.0) as i16;
        (v, v)
    }).collect()
}

fn silence_frames(sample_rate: u32, secs: f64) -> Vec<(i16, i16)> {
    vec![(0, 0); (sample_rate as f64 * secs) as usize]
}

#[test]
fn audio_near_live_tail_tracks_growing_wav_and_tone_silence_transitions() {
    let tmp = std::env::temp_dir().join(format!("oc-audio-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let wav = tmp.join("growing.wav");
    let sr = 8_000u32;
    let mut e = CaptureEngine::new();
    let cid = e.add_channel("Growing Audio", "SDI 1", opencapture_core::TriggerKind::Manual, 0).unwrap();
    put(&mut e, &format!("/api/channels/{cid}"), json!({"capture_out": wav.to_string_lossy()})).0;
    post(&mut e, &format!("/api/channels/{cid}/record"), json!({}));

    // 1) 0.5 s tone -> analyzed as media and non-silent.
    let tone_half = tone_frames(sr, 0.5);
    std::fs::write(&wav, wav_pcm16_stereo(sr, &tone_half)).unwrap();
    let (st, p1) = get(&mut e, &format!("/api/channels/{cid}/preview?now=100"));
    assert_eq!(st, 200, "{p1}");
    assert_eq!(p1["audio"]["source"], "media");
    assert!(p1["audio"]["levels"].as_array().unwrap().iter().all(|l| l["left"].as_u64().unwrap() > 20), "{p1}");

    // 2) Grow the same file: 0.5 s tone + 1.2 s silence -> last-second tail is silent.
    let mut grown = tone_half.clone();
    grown.extend(silence_frames(sr, 1.2));
    std::fs::write(&wav, wav_pcm16_stereo(sr, &grown)).unwrap();
    let (st, p2) = get(&mut e, &format!("/api/channels/{cid}/preview?now=101"));
    assert_eq!(st, 200, "{p2}");
    assert_eq!(p2["audio"]["source"], "media");
    assert!(p2["audio"]["levels"].as_array().unwrap().iter().all(|l| l["left"] == 0 && l["right"] == 0), "tail should be silent: {p2}");

    // 3) Grow again: append 1.2 s tone -> last-second tail is non-silent again.
    grown.extend(tone_frames(sr, 1.2));
    std::fs::write(&wav, wav_pcm16_stereo(sr, &grown)).unwrap();
    let (st, p3) = get(&mut e, &format!("/api/channels/{cid}/preview?now=102"));
    assert_eq!(st, 200, "{p3}");
    assert_eq!(p3["audio"]["source"], "media");
    assert!(p3["audio"]["levels"].as_array().unwrap().iter().all(|l| l["left"].as_u64().unwrap() > 20), "tail should be tone: {p3}");

    // 4) Corrupt WAV (fails WAV + ffmpeg analysis) falls back to generated levels while Recording.
    std::fs::write(&wav, b"RIFF\x10\x00\x00\x00WAVEgarbage-not-audio").unwrap();
    let (st, p4) = get(&mut e, &format!("/api/channels/{cid}/preview?now=103"));
    assert_eq!(st, 200, "{p4}");
    assert_eq!(p4["audio"]["source"], "generated");
    assert!(p4["audio"]["levels"].as_array().unwrap().iter().all(|l| l["left"].as_u64().unwrap() >= 35));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn audio_near_live_ts_tail_tracks_growing_transport_stream() {
    use std::process::Command;
    let tmp = std::env::temp_dir().join(format!("oc-audio-ts-tail-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let ffmpeg = std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".to_string());
    let tone_ts = tmp.join("tone.ts");
    let silence_ts = tmp.join("silence.ts");
    let video = ["-f", "lavfi", "-i", "testsrc2=size=640x480:rate=25:duration=2"];
    let enc = ["-c:v", "mpeg2video", "-b:v", "15M", "-minrate", "15M", "-maxrate", "15M", "-bufsize", "8M", "-g", "12", "-c:a", "mp2", "-f", "mpegts"];
    let mut cmd = Command::new(&ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-y"]).args(video)
        .args(["-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=48000:duration=2"]).args(enc).arg(&tone_ts);
    assert!(cmd.status().expect("ffmpeg available").success());
    let mut cmd = Command::new(&ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-y"]).args(video)
        .args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "2"]).args(enc).arg(&silence_ts);
    assert!(cmd.status().expect("ffmpeg available").success());
    let tone_bytes = std::fs::read(&tone_ts).unwrap();
    let silence_bytes = std::fs::read(&silence_ts).unwrap();
    assert!(tone_bytes.len() > 524_288, "tone TS must exceed the 512 KiB tail window: {}", tone_bytes.len());
    assert!(silence_bytes.len() > 524_288, "silence TS must exceed the 512 KiB tail window: {}", silence_bytes.len());

    let count_tail_temps = || std::fs::read_dir(std::env::temp_dir())
        .map(|rd| rd.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("oc-audio-tail-")).count())
        .unwrap_or(0);
    let temp_before = count_tail_temps();
    let mut e = CaptureEngine::new();
    let cid = e.add_channel("Growing TS", "SDI 1", opencapture_core::TriggerKind::Manual, 0).unwrap();
    put(&mut e, &format!("/api/channels/{cid}"), json!({"capture_out": tone_ts.to_string_lossy()})).0;
    post(&mut e, &format!("/api/channels/{cid}/record"), json!({}));
    let (_, p1) = get(&mut e, &format!("/api/channels/{cid}/preview?now=100"));
    assert_eq!(p1["audio"]["source"], "media");
    assert!(p1["audio"]["levels"].as_array().unwrap().iter().all(|l| l["left"].as_u64().unwrap() > 20), "{p1}");

    // Grow the transport stream by appending a silent segment; the aligned tail is silent.
    let mut grown = tone_bytes.clone();
    grown.extend_from_slice(&silence_bytes);
    std::fs::write(&tone_ts, &grown).unwrap();
    let (_, p2) = get(&mut e, &format!("/api/channels/{cid}/preview?now=101"));
    assert_eq!(p2["audio"]["source"], "media");
    assert!(p2["audio"]["levels"].as_array().unwrap().iter().all(|l| l["left"] == 0 && l["right"] == 0), "TS tail should be silent: {p2}");

    // Append a tone segment again; the tail becomes non-silent once more.
    grown.extend_from_slice(&tone_bytes);
    // Also append an incomplete trailing packet (in-progress writer); it must be dropped
    // while the complete aligned packets still decode through ffmpeg stdin.
    grown.extend_from_slice(&[0x47u8; 97]);
    std::fs::write(&tone_ts, &grown).unwrap();
    let (_, p3) = get(&mut e, &format!("/api/channels/{cid}/preview?now=102"));
    assert_eq!(p3["audio"]["source"], "media");
    assert!(p3["audio"]["levels"].as_array().unwrap().iter().all(|l| l["left"].as_u64().unwrap() > 20), "TS tail should be tone again: {p3}");
    // The tracked temp dir must not gain `oc-audio-tail-*` sample files: the tail is piped.
    assert_eq!(count_tail_temps(), temp_before, "TS tail analysis must not write temp files");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn output_templates_crud_workflow_references_and_preview() {
    let mut e = CaptureEngine::new();
    let (st, t1) = post(&mut e, "/api/output-templates", json!({
        "name": "MP4 Main", "container": "mp4", "video_codec": "h264", "video_bitrate": "12M",
        "resolution": "1920x1080", "audio_codec": "aac", "audio_bitrate": "192k", "audio_channels": 2
    }));
    assert_eq!(st, 201, "{t1}");
    let tid = t1["id"].as_u64().unwrap();
    assert_eq!(t1["template"]["resolution"], "1920x1080");
    assert_eq!(t1["template"]["width"], 1920);
    assert_eq!(t1["template"]["video_bitrate"], "12M");
    assert_eq!(t1["template"]["audio_channels"], 2);
    assert_eq!(post(&mut e, "/api/output-templates", json!({"name": "MP4 Main", "container": "mp4"})).0, 409);
    let (st, t2) = post(&mut e, "/api/output-templates", json!({
        "config_name": "TS Proxy", "container": "ts", "video_codec": "mpeg2video", "video_bitrate": "8M",
        "resolution": "1280x720", "audio_codec": "mp2", "audio_bitrate": "128k", "audio_channels": 4
    }));
    assert_eq!(st, 201, "{t2}");
    assert_eq!(t2["template"]["name"], "TS Proxy");
    assert_eq!(t2["template"]["config_name"], "TS Proxy");
    let tid2 = t2["id"].as_u64().unwrap();
    for bad in [
        json!({}),
        json!({"name": ""}),
        json!({"name": "Bad", "container": "bogus"}),
        json!({"name": "Bad", "container": "mp4", "resolution": "1920"}),
        json!({"name": "Bad", "container": "mp4", "resolution": "1920x4321"}),
        json!({"name": "Bad", "container": "mp4", "video_bitrate": "fast"}),
        json!({"name": "Bad", "container": "mp4", "video_bitrate": "1k"}),
        json!({"name": "Bad", "container": "mp4", "audio_bitrate": "1k"}),
        json!({"name": "Bad", "container": "mp4", "audio_channels": 17}),
        json!({"name": "Bad", "container": "mp4", "video_codec": "bad codec"}),
        json!({"name": "Bad", "container": "mp4", "unknown": 1}),
    ] {
        let (st, out) = post(&mut e, "/api/output-templates", bad.clone());
        assert_eq!(st, 400, "{bad} -> {out}");
    }
    let (st, list) = get(&mut e, "/api/output-templates");
    assert_eq!(st, 200);
    assert_eq!(list["count"], 2);
    assert_eq!(list["templates"][0]["name"], "MP4 Main");
    let (st, got) = get(&mut e, &format!("/api/output-templates/{tid}"));
    assert_eq!(st, 200);
    assert_eq!(got["container"], "mp4");
    // Update partial fields; duplicate rename rejected; invalid values rejected.
    let (st, upd) = put(&mut e, &format!("/api/output-templates/{tid}"), json!({
        "video_bitrate": "8M", "resolution": "1280x720", "audio_channels": 4
    }));
    assert_eq!(st, 200, "{upd}");
    assert_eq!(upd["template"]["video_bitrate"], "8M");
    assert_eq!(upd["template"]["resolution"], "1280x720");
    assert_eq!(upd["template"]["audio_channels"], 4);
    assert_eq!(upd["template"]["container"], "mp4");
    assert_eq!(put(&mut e, &format!("/api/output-templates/{tid2}"), json!({"name": "MP4 Main"})).0, 409);
    assert_eq!(put(&mut e, &format!("/api/output-templates/{tid}"), json!({"resolution": "bad"})).0, 400);
    assert_eq!(put(&mut e, "/api/output-templates/999", json!({"video_bitrate": "8M"})).0, 404);
    assert_eq!(get(&mut e, "/api/output-templates/abc").0, 400);
    assert_eq!(get(&mut e, "/api/output-templates/999").0, 404);

    // Workflow and output reference template ids; missing references are rejected.
    let mut doc = json!({
        "name": "Template Flow", "source": "SDI 1", "trigger": "Manual", "actions": ["Capture"],
        "output_template_id": tid,
        "outputs": [{"name": "Primary", "kind": "File", "template": "{base}", "location": "/media/out", "template_id": tid}]
    });
    let (st, created) = post(&mut e, "/api/workflows", doc.clone());
    assert_eq!(st, 201, "{created}");
    let wid = created["id"].as_u64().unwrap();
    assert_eq!(created["workflow"]["output_template_id"], tid);
    assert_eq!(created["workflow"]["outputs"][0]["template_id"], tid);
    doc["outputs"][0]["template_id"] = json!(999);
    assert_eq!(post(&mut e, "/api/workflows", doc.clone()).0, 400, "missing output template ref");
    doc["outputs"][0]["template_id"] = json!(tid);
    doc["output_template_id"] = json!(999);
    assert_eq!(post(&mut e, "/api/workflows", doc.clone()).0, 400, "missing workflow template ref");
    doc["output_template_id"] = json!(tid);
    // DELETE referenced template -> 409; unreferenced template deletes cleanly.
    let (st, out) = route(&mut e, "DELETE", &format!("/api/output-templates/{tid}"));
    assert_eq!(st, 409, "{out}");
    assert!(out["error"].as_str().unwrap().contains("referenced"));
    let (st, del) = route(&mut e, "DELETE", &format!("/api/output-templates/{tid2}"));
    assert_eq!(st, 200, "{del}");
    assert_eq!(get(&mut e, &format!("/api/output-templates/{tid2}")).0, 404);

    // Run workflow and verify preview resolves the referenced template.
    let (st, run) = post(&mut e, &format!("/api/workflows/{wid}/run"), json!({"base_name": "TplTake"}));
    assert_eq!(st, 200, "{run}");
    let cid = run["channel_id"].as_u64().unwrap();
    let (_, p) = get(&mut e, &format!("/api/channels/{cid}/preview?now=100"));
    assert_eq!(p["outputs"]["primary"]["template_id"], tid);
    assert_eq!(p["outputs"]["primary"]["output_template"]["name"], "MP4 Main");
    assert_eq!(p["outputs"]["primary"]["output_template"]["container"], "mp4");
    assert_eq!(p["outputs"]["primary"]["output_template"]["video_bitrate"], "8M");
    assert_eq!(p["outputs"]["primary"]["output_template"]["resolution"], "1280x720");
    // Removing the workflow releases the template; persisted snapshot keeps templates/workflows.
    let (st, delwf) = route(&mut e, "DELETE", &format!("/api/workflows/{wid}"));
    assert_eq!(st, 200, "{delwf}");
    let (st, del) = route(&mut e, "DELETE", &format!("/api/output-templates/{tid}"));
    assert_eq!(st, 200, "{del}");
    assert_eq!(get(&mut e, "/api/output-templates").1["count"], 0);
}

#[test]
fn tape_action_settings_drive_execution_plan_policy_and_variables() {
    let mut e = CaptureEngine::new();
    let (st, wf) = post(&mut e, "/api/workflows", json!({
        "name": "TapeFlow", "source": "VTR 9", "trigger": "Manual", "actions": ["Tape"],
        "labels": ["Operator"],
        "generate_variables": ["Is Output Stitched", "Primary Configuration", "Secondary Configuration", "Master Mob ID", "Source Mob ID", "Workflow Name"],
        "outputs": [
            {"name": "Primary", "kind": "File", "template": "{workflow}_{var:Is Output Stitched}_{var:Master Mob ID}_{base}", "location": "/media/primary"},
            {"name": "Secondary", "kind": "File", "template": "{base}_proxy", "location": "/media/secondary", "config_name": "Proxy Cfg"}
        ],
        "tape_action": {
            "ignore_lost_frames": true, "pre_roll_secs": 4, "post_roll_secs": 2,
            "timecode_override_enable": true, "timecode_override": "02:00:00:00",
            "discontinuity_threshold": 5, "discontinuity_cooldown_enabled": true, "discontinuity_cooldown_secs": 12,
            "create_new_file_on_discontinuity": true, "abort_on_discontinuity": false,
            "ignore_frames_when_servo_not_locked": true, "create_new_file_when_servo_relocks": true,
            "use_duration_over_markout": true, "treat_input_as_progressive": true,
            "rs422_timecode_delay": 2, "rewind_tape": true, "stitch_clips": true,
            "stitch_clip_base_name": "MyStitch", "stitch_behavior": "Direct Convert",
            "allow_secondary_output_disabled": true, "disable_tape_reel_name": true,
            "ignore_discontinuity": true, "stop_at_end_of_tape": false
        }
    }));
    assert_eq!(st, 201, "{wf}");
    let wid = wf["id"].as_u64().unwrap();
    let (_, tape) = post(&mut e, "/api/tape/tapes", json!({"name": "Reel Meta"}));
    let taut = tape["id"].as_u64().unwrap();
    let (st, clip) = post(&mut e, "/api/tape/clips", json!({
        "tape_id": taut, "name": "Meta Clip", "mark_in": "01:00:00:00", "mark_out": "01:00:30:00",
        "metadata": {"Master Mob ID": "M-123", "Source Mob ID": "S-456"}
    }));
    assert_eq!(st, 201, "{clip}");
    let cid_clip = clip["id"].as_u64().unwrap();
    // Simulate a stored duration that differs from Mark Out (Use Duration Over Markout).
    if let Some(slot) = e.console.clips.iter_mut().find(|c| c.id == cid_clip as u32) {
        slot.duration_secs = Some(10);
    }
    let (st, cap) = post(&mut e, "/api/tape/capture/clips", json!({
        "tape_id": taut, "clip_ids": [cid_clip], "workflow_id": wid, "base_name": "ClipBase",
        "primary_configuration": "MP4 Main", "secondary_configuration": "Proxy"
    }));
    assert_eq!(st, 200, "{cap}");
    assert_eq!(cap["variables"]["Is Output Stitched"], "True");
    assert_eq!(cap["variables"]["Primary Configuration"], "MP4 Main");
    assert_eq!(cap["variables"]["Secondary Configuration"], "Proxy");
    assert_eq!(cap["variables"]["Master Mob ID"], "M-123");
    assert_eq!(cap["variables"]["Source Mob ID"], "S-456");
    assert_eq!(cap["variables"]["Workflow Name"], "TapeFlow");
    assert_eq!(cap["output_filename"], "TapeFlow_True_M-123_ClipBase");
    let plan = &cap["capture_plan"][0];
    assert_eq!(plan["rs422_timecode_delay_frames"], 2);
    assert_eq!(plan["effective_mark_in"], "01:00:00:02");
    assert_eq!(plan["effective_mark_out"], "01:00:10:02");
    assert_eq!(plan["effective_duration_secs"], 10);
    assert_eq!(plan["pre_roll_secs"], 4);
    assert_eq!(plan["post_roll_secs"], 2);
    assert_eq!(plan["roll_total_secs"], 16);
    assert_eq!(plan["use_duration_over_markout"], true);
    assert_eq!(cap["roll"]["pre_roll_secs"], 4);
    assert_eq!(cap["roll"]["post_roll_secs"], 2);
    assert_eq!(cap["rs422_timecode_delay_frames"], 2);
    assert_eq!(cap["rewind_tape"], true);
    assert_eq!(cap["stitch"]["enabled"], true);
    assert_eq!(cap["stitch"]["base_name"], "MyStitch");
    assert_eq!(cap["stitch"]["behavior"], "Direct Convert");
    assert_eq!(cap["stitch"]["names"], json!(["MyStitch_StitchedPrimary"]));
    assert_eq!(cap["stitch"]["timecode_override"], "02:00:00:00");
    assert_eq!(cap["tape_action"]["pre_roll_secs"], 4);
    assert_eq!(cap["tape_action"]["post_roll_secs"], 2);
    assert_eq!(cap["tape_action"]["use_duration_over_markout"], true);
    assert_eq!(cap["tape_action"]["create_new_file_on_discontinuity"], true);
    assert_eq!(cap["tape_action"]["abort_on_discontinuity"], false);
    assert_eq!(cap["tape_action"]["rewind_tape"], true);
    assert_eq!(cap["tape_action"]["stitch_clips"], true);
    assert_eq!(cap["tape_action"]["rs422_timecode_delay_frames"], 2);
    assert_eq!(cap["tape_action"]["ignore_lost_frames"], true);

    // The captured clip metadata carries the applied policy, plan and generated variables.
    let (_, clips) = get(&mut e, &format!("/api/tape/clips?tape_id={taut}"));
    let saved = &clips["clips"][0];
    let meta = &saved["metadata"];
    assert_eq!(meta["pre_roll_secs"], "4");
    assert_eq!(meta["post_roll_secs"], "2");
    assert_eq!(meta["effective_mark_in"], "01:00:00:02");
    assert_eq!(meta["effective_mark_out"], "01:00:10:02");
    assert_eq!(meta["use_duration_over_markout"], "true");
    assert_eq!(meta["rs422_timecode_delay_frames"], "2");
    assert_eq!(meta["output_filename"], "TapeFlow_True_M-123_ClipBase");
    assert_eq!(meta["Is Output Stitched"], "True");
    assert_eq!(meta["Master Mob ID"], "M-123");
    assert_eq!(meta["variable.Workflow Name"], "TapeFlow");
    assert_eq!(saved["log"]["output_filename"], "TapeFlow_True_M-123_ClipBase");

    // Stop/reset channel, then verify Abort precedence on clips vs Whole Tape Capture.
    let ch = cap["channel_id"].as_u64().unwrap();
    post(&mut e, &format!("/api/channels/{ch}/stop"), json!({}));
    post(&mut e, &format!("/api/channels/{ch}/complete"), json!({}));
    post(&mut e, &format!("/api/channels/{ch}/reset"), json!({}));
    let (st, wf2) = post(&mut e, "/api/workflows", json!({
        "name": "AbortFlow", "source": "VTR 8", "trigger": "Manual", "actions": ["Tape"],
        "generate_variables": ["Is Output Stitched", "Primary Configuration", "Secondary Configuration", "Workflow Name"],
        "outputs": [{"name": "Primary", "kind": "File", "template": "{base}.mxf", "location": "/media/abort"}],
        "tape_action": {
            "abort_on_discontinuity": true, "create_new_file_on_discontinuity": true,
            "pre_roll_secs": 0, "post_roll_secs": 0, "rs422_timecode_delay": -3
        }
    }));
    assert_eq!(st, 201, "{wf2}");
    let wid2 = wf2["id"].as_u64().unwrap();
    let (st, cap2) = post(&mut e, "/api/tape/capture/clips", json!({
        "tape_id": taut, "clip_ids": [cid_clip], "workflow_id": wid2, "disable_secondary": true,
        "primary_configuration": "", "output_location": "/media/abort"
    }));
    assert_eq!(st, 200, "{cap2}");
    assert_eq!(cap2["tape_action"]["abort_on_discontinuity"], true);
    assert_eq!(cap2["tape_action"]["create_new_file_on_discontinuity"], false, "abort takes precedence");
    assert_eq!(cap2["variables"]["Secondary Configuration"], "Disabled");
    assert_eq!(cap2["variables"]["Primary Configuration"], "Default");
    assert_eq!(cap2["capture_plan"][0]["rs422_timecode_delay_frames"], -3);
    assert_eq!(cap2["stitch"]["enabled"], false);
    assert_eq!(cap2["stitch"]["names"], json!([]));
    let ch2 = cap2["channel_id"].as_u64().unwrap();
    post(&mut e, &format!("/api/channels/{ch2}/stop"), json!({}));
    post(&mut e, &format!("/api/channels/{ch2}/complete"), json!({}));
    post(&mut e, &format!("/api/channels/{ch2}/reset"), json!({}));
    let (st, whole) = post(&mut e, "/api/tape/capture/whole", json!({
        "tape_id": taut, "workflow_id": wid2, "clip_name": "Whole Take", "output_location": "/media/abort"
    }));
    assert_eq!(st, 200, "{whole}");
    assert_eq!(whole["tape_action"]["abort_on_discontinuity"], false, "ignored for whole tape");
    assert_eq!(whole["tape_action"]["abort_on_discontinuity_ignored"], true);
    assert_eq!(whole["tape_action"]["create_new_file_on_discontinuity"], true);
    assert_eq!(whole["variables"]["Is Output Stitched"], "False");
    assert_eq!(whole["variables"]["Workflow Name"], "AbortFlow");
    assert_eq!(whole["output_filename"], "Whole Take.mxf");
    assert_eq!(whole["clip"]["metadata"]["output_filename"], "Whole Take.mxf");
    assert_eq!(whole["clip"]["metadata"]["Is Output Stitched"], "False");
    assert_eq!(whole["clip"]["metadata"]["Workflow Name"], "AbortFlow");
    assert_eq!(whole["clip"]["metadata"]["whole_tape"], "true");
}

#[test]
fn multi_tape_run_snapshot_restart_and_cancel() {
    let tmp = std::env::temp_dir().join(format!("oc-state-restart-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let state_file = tmp.join("state.json");
    let mut e = CaptureEngine::new();
    // Persisted template + workflow + tapes/clips.
    let (st, tpl) = post(&mut e, "/api/output-templates", json!({"name": "Persist MP4", "container": "mp4"}));
    assert_eq!(st, 201, "{tpl}");
    let tpl_id = tpl["id"].as_u64().unwrap();
    let (st, wf) = post(&mut e, "/api/workflows", json!({
        "name": "Persist Flow", "source": "VTR 7", "trigger": "Manual", "actions": ["Tape"],
        "outputs": [{"name": "Primary", "kind": "File", "template": "{base}.mxf", "location": "/media/persist", "template_id": tpl_id}],
        "tape_action": {"pre_roll_secs": 1, "post_roll_secs": 1, "stitch_clips": true}
    }));
    assert_eq!(st, 201, "{wf}");
    let wid = wf["id"].as_u64().unwrap();
    let (_, t1) = post(&mut e, "/api/tape/tapes", json!({"name": "R1"}));
    let (_, t2) = post(&mut e, "/api/tape/tapes", json!({"name": "R2"}));
    let (_, c1) = post(&mut e, "/api/tape/clips", json!({"tape_id": t1["id"], "name": "C1", "mark_in": "00:00:00:00", "mark_out": "00:00:05:00"}));
    let (_, c2) = post(&mut e, "/api/tape/clips", json!({"tape_id": t2["id"], "name": "C2", "mark_in": "00:00:00:00", "mark_out": "00:00:05:00"}));
    let c1_id = c1["id"].as_u64().unwrap();
    let c2_id = c2["id"].as_u64().unwrap();
    let (st, started) = post(&mut e, "/api/tape/capture/clips", json!({
        "tape_id": t1["id"], "clip_ids": [c1_id, c2_id], "workflow_id": wid, "multi_tape": true, "base_name": "PersistRun"
    }));
    assert_eq!(st, 200, "{started}");
    let run_id = started["run_id"].as_u64().unwrap();
    let cid = started["channel_id"].as_u64().unwrap();
    let (_, adv) = post(&mut e, &format!("/api/tape/capture/run/{run_id}/advance"), json!({}));
    assert_eq!(adv["status"], "waiting_for_tape");

    // Save engine state to disk, load into a fresh engine ("restart") and resume the run.
    e.save_state_file(&state_file).expect("save state file");
    assert!(state_file.is_file());
    let mut restarted = CaptureEngine::new();
    restarted.load_state_file(&state_file).expect("load state file");
    let (st, runs) = get(&mut restarted, "/api/tape/capture/runs");
    assert_eq!(st, 200, "{runs}");
    assert_eq!(runs["waiting"]["id"], run_id);
    assert_eq!(runs["waiting"]["status"], "waiting_for_tape");
    assert_eq!(runs["waiting"]["next_tape"], "R2");
    assert_eq!(get(&mut restarted, &format!("/api/channels/{cid}")).1["state"], "WaitingForTape");
    assert_eq!(get(&mut restarted, "/api/output-templates").1["count"], 1);
    assert_eq!(get(&mut restarted, &format!("/api/workflows/{wid}")).1["outputs"][0]["template_id"], tpl_id);
    let (st, resumed) = post(&mut restarted, &format!("/api/tape/capture/run/{run_id}/resume"), json!({}));
    assert_eq!(st, 200, "{resumed}");
    assert_eq!(resumed["status"], "recording");
    assert_eq!(resumed["channel_state"], "Recording");
    assert_eq!(get(&mut restarted, &format!("/api/channels/{cid}")).1["state"], "Recording");
    let (st, done) = post(&mut restarted, &format!("/api/tape/capture/run/{run_id}/advance"), json!({}));
    assert_eq!(st, 200, "{done}");
    assert_eq!(done["status"], "complete");
    assert_eq!(done["job_state"], "Complete");
    // Snapshot serialize/restore roundtrip on the engine API directly.
    let snap = restarted.snapshot_state();
    assert_eq!(snap["version"], 1);
    assert!(snap["console"]["tape_runs"].as_array().unwrap().iter().any(|r| r["id"] == run_id && r["status"] == "complete"));
    let mut restored = CaptureEngine::new();
    restored.restore_state(&snap).expect("restore snapshot");
    assert_eq!(post(&mut restored, &format!("/api/tape/capture/run/{run_id}/advance"), json!({})).0, 409);
    assert_eq!(get(&mut restored, &format!("/api/tape/capture/run/{run_id}/advance")).0, 404);
    // Malformed snapshots leave the engine unchanged.
    let before = restored.snapshot_state();
    assert!(restored.restore_state(&json!({"channels": "bad"})).is_err());
    assert_eq!(restored.snapshot_state(), before);

    // Cancel while recording: stops ingest, returns channel to Waiting, marks job Complete + run cancelled.
    let (st, started2) = post(&mut restarted, "/api/tape/capture/clips", json!({
        "tape_id": t1["id"], "clip_ids": [c1_id, c2_id], "workflow_id": wid, "base_name": "CancelRun"
    }));
    assert_eq!(st, 200, "{started2}");
    let run2 = started2["run_id"].as_u64().unwrap();
    let cid2 = started2["channel_id"].as_u64().unwrap();
    let (st, cancelled) = post(&mut restarted, &format!("/api/tape/capture/run/{run2}/cancel"), json!({}));
    assert_eq!(st, 200, "{cancelled}");
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(cancelled["run"]["status"], "cancelled");
    assert_eq!(cancelled["channel_state"], "Waiting");
    assert_eq!(cancelled["job_state"], "Complete");
    assert_eq!(cancelled["run"]["stages"][0]["status"], "cancelled");
    assert_eq!(cancelled["run"]["stages"][1]["status"], "cancelled");
    assert_eq!(get(&mut restarted, &format!("/api/channels/{cid2}")).1["state"], "Waiting");
    assert_eq!(post(&mut restarted, &format!("/api/tape/capture/run/{run2}/advance"), json!({})).0, 409);
    assert_eq!(post(&mut restarted, &format!("/api/tape/capture/run/{run2}/resume"), json!({})).0, 409);
    assert_eq!(post(&mut restarted, &format!("/api/tape/capture/run/{run2}/cancel"), json!({})).0, 409);
    // Cancel while waiting for the next tape: earlier captured stage stays captured, pending stage cancelled.
    let (st, started3) = post(&mut restarted, "/api/tape/capture/clips", json!({
        "tape_id": t1["id"], "clip_ids": [c1_id, c2_id], "workflow_id": wid, "base_name": "CancelWait"
    }));
    assert_eq!(st, 200, "{started3}");
    let run3 = started3["run_id"].as_u64().unwrap();
    let (_, w3) = post(&mut restarted, &format!("/api/tape/capture/run/{run3}/advance"), json!({}));
    assert_eq!(w3["status"], "waiting_for_tape");
    let (st, c3) = post(&mut restarted, &format!("/api/tape/capture/run/{run3}/cancel"), json!({}));
    assert_eq!(st, 200, "{c3}");
    assert_eq!(c3["run"]["status"], "cancelled");
    assert_eq!(c3["run"]["stages"][0]["status"], "captured");
    assert_eq!(c3["run"]["stages"][1]["status"], "cancelled");
    assert_eq!(c3["channel_state"], "Waiting");
    assert_eq!(post(&mut restarted, "/api/tape/capture/run/999/cancel", json!({})).0, 404);
    assert_eq!(post(&mut restarted, "/api/tape/capture/run/abc/cancel", json!({})).0, 400);
    assert_eq!(get(&mut restarted, "/api/tape/capture/runs").1["waiting"], Value::Null);
    let _ = std::fs::remove_dir_all(&tmp);
}

fn spawn_probe_mock(responses: usize) -> (u16, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        let mut served = 0usize;
        while served < responses && std::time::Instant::now() < deadline {
            match listener.accept() {
                Ok((mut s, _)) => {
                    let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(500)));
                    let mut buf = [0u8; 4096];
                    let mut n = 0usize;
                    loop {
                        match s.read(&mut buf[n..]) {
                            Ok(0) => break,
                            Ok(k) => {
                                n += k;
                                if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") || n >= buf.len() {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let resp = if req.starts_with("GET /health ") {
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_string()
                    } else if req.starts_with("GET /live/Test ") && req.to_ascii_lowercase().contains("upgrade: websocket") {
                        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n".to_string()
                    } else {
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                    };
                    let _ = s.write_all(resp.as_bytes());
                    let _ = s.flush();
                    served += 1;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });
    (port, handle)
}

fn spawn_raw_tcp_mock(accepts: usize) -> (u16, std::thread::JoinHandle<()>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        let mut count = 0usize;
        while count < accepts && std::time::Instant::now() < deadline {
            match listener.accept() {
                Ok((s, _)) => {
                    drop(s);
                    count += 1;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });
    (port, handle)
}

#[test]
fn group_probe_modes_http_websocket_auto_fallback_and_polling() {
    let (http_port, http_handle) = spawn_probe_mock(5);
    let mut e = CaptureEngine::new();
    // Invalid probe configuration is rejected on group create/update.
    for bad in [
        json!({"name": "BadProbe", "address": "127.0.0.1", "probe_mode": "icmp"}),
        json!({"name": "BadProbe", "address": "127.0.0.1", "probe_interval_secs": 3}),
        json!({"name": "BadProbe", "address": "127.0.0.1", "probe_interval_secs": 4}),
        json!({"name": "BadProbe", "address": "127.0.0.1", "probe_interval_secs": "5"}),
    ] {
        let (st, out) = post(&mut e, "/api/groups", bad.clone());
        assert_eq!(st, 400, "{bad} -> {out}");
    }

    // 1) Explicit HTTP /health probe (persisted via mode override from tcp -> http).
    let (st, g1) = post(&mut e, "/api/groups", json!({"name": "Http Group", "address": "127.0.0.1", "port": http_port, "probe_mode": "tcp"}));
    assert_eq!(st, 201, "{g1}");
    let g1_id = g1["id"].as_u64().unwrap();
    let (st, p1) = post(&mut e, &format!("/api/groups/{g1_id}/probe"), json!({"mode": "http"}));
    assert_eq!(st, 200, "{p1}");
    assert_eq!(p1["probe"]["reachable"], true);
    assert_eq!(p1["probe"]["method"], "http");
    assert_eq!(p1["probe"]["mode"], "http");
    assert_eq!(p1["probe"]["http_status"], 200);
    assert_eq!(p1["probe"]["fallback"], false);
    assert_eq!(p1["details"]["connection"]["chiclet"], "Online");
    assert_eq!(p1["details"]["connection"]["method"], "http");
    assert_eq!(p1["details"]["connection"]["http_status"], 200);
    let (_, detail1) = get(&mut e, &format!("/api/groups/{g1_id}"));
    assert_eq!(detail1["group"]["probe_mode"], "http", "probe mode override persisted");
    assert_eq!(detail1["details"]["connection"]["chiclet"], "Online");

    // 2) Explicit WebSocket /live/Test upgrade probe.
    let (st, g2) = post(&mut e, "/api/groups", json!({"name": "Ws Group", "address": "127.0.0.1", "port": http_port, "probe_mode": "websocket"}));
    assert_eq!(st, 201, "{g2}");
    let g2_id = g2["id"].as_u64().unwrap();
    let (st, p2) = post(&mut e, &format!("/api/groups/{g2_id}/probe"), json!({}));
    assert_eq!(st, 200, "{p2}");
    assert_eq!(p2["probe"]["reachable"], true);
    assert_eq!(p2["probe"]["method"], "websocket");
    assert_eq!(p2["probe"]["http_status"], 101);
    assert_eq!(p2["probe"]["mode"], "websocket");
    assert_eq!(p2["details"]["connection"]["chiclet"], "Online");

    // 3) Auto mode prefers HTTP /health.
    let (st, g3) = post(&mut e, "/api/groups", json!({"name": "Auto Group", "address": "127.0.0.1", "port": http_port, "probe_mode": "auto"}));
    assert_eq!(st, 201, "{g3}");
    let g3_id = g3["id"].as_u64().unwrap();
    let (st, p3) = post(&mut e, &format!("/api/groups/{g3_id}/probe"), json!({}));
    assert_eq!(st, 200, "{p3}");
    assert_eq!(p3["probe"]["reachable"], true);
    assert_eq!(p3["probe"]["method"], "http");
    assert_eq!(p3["probe"]["mode"], "auto");
    assert_eq!(p3["probe"]["fallback"], false);

    // 4) Background polling: a group configured with probe_interval_secs=5 is probed when due.
    let (st, g4) = post(&mut e, "/api/groups", json!({
        "name": "Poll Group", "address": "127.0.0.1", "port": http_port, "probe_mode": "http", "probe_interval_secs": 5
    }));
    assert_eq!(st, 201, "{g4}");
    let g4_id = g4["id"].as_u64().unwrap();
    let g4_key = g4_id as u32;
    let now = opencapture_core::workflow::unix_now_secs() as u64;
    let probed = opencapture_core::http::poll_due_group_probes(&mut e, now);
    assert_eq!(probed, vec![g4_key]);
    let cached = get(&mut e, &format!("/api/groups/{g4_id}")).1;
    assert_eq!(cached["details"]["connection"]["chiclet"], "Online");
    assert_eq!(cached["details"]["connection"]["mode"], "http");
    let last_at = e.console.group_probes.get(&g4_key).unwrap().probed_at_epoch;
    assert_eq!(opencapture_core::http::poll_due_group_probes(&mut e, last_at + 4), Vec::<u32>::new());
    assert_eq!(opencapture_core::http::poll_due_group_probes(&mut e, last_at + 5), vec![g4_key]);
    assert_eq!(e.console.group_probes.get(&g4_key).unwrap().method, "http");
    http_handle.join().unwrap();

    // 5) Auto mode falls back to plain TCP when HTTP/WebSocket are not spoken.
    let (raw_port, raw_handle) = spawn_raw_tcp_mock(3);
    let (st, g5) = post(&mut e, "/api/groups", json!({"name": "Raw Group", "address": "127.0.0.1", "port": raw_port, "probe_mode": "auto"}));
    assert_eq!(st, 201, "{g5}");
    let g5_id = g5["id"].as_u64().unwrap();
    let (st, p5) = post(&mut e, &format!("/api/groups/{g5_id}/probe"), json!({"timeout_ms": 400}));
    assert_eq!(st, 200, "{p5}");
    assert_eq!(p5["probe"]["reachable"], true);
    assert_eq!(p5["probe"]["method"], "tcp");
    assert_eq!(p5["probe"]["mode"], "auto");
    assert_eq!(p5["probe"]["fallback"], true);
    assert_eq!(p5["probe"]["http_status"], Value::Null);
    assert_eq!(p5["details"]["connection"]["chiclet"], "Online");
    raw_handle.join().unwrap();

    // 6) Explicit HTTP against a closed port -> Offline via http.
    let closed_port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        drop(l);
        p
    };
    let (st, g6) = post(&mut e, "/api/groups", json!({"name": "Off Group", "address": "127.0.0.1", "port": closed_port, "probe_mode": "http"}));
    assert_eq!(st, 201, "{g6}");
    let g6_id = g6["id"].as_u64().unwrap();
    let (st, p6) = post(&mut e, &format!("/api/groups/{g6_id}/probe"), json!({"timeout_ms": 250}));
    assert_eq!(st, 200, "{p6}");
    assert_eq!(p6["probe"]["reachable"], false);
    assert_eq!(p6["probe"]["status"], "offline");
    assert_eq!(p6["probe"]["method"], "http");
    assert_eq!(p6["details"]["connection"]["chiclet"], "Offline");
    // Invalid probe bodies.
    for bad in [
        json!({"mode": "icmp"}),
        json!({"mode": 5}),
        json!({"timeout_ms": 10}),
        json!({"poll_interval_secs": 3}),
        json!({"unknown": true}),
    ] {
        let (st, out) = post(&mut e, &format!("/api/groups/{g1_id}/probe"), bad.clone());
        assert_eq!(st, 400, "{bad} -> {out}");
    }
}

#[test]
fn serve_persists_multi_tape_run_across_restart_with_state_file() {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    fn spawn_with_state(state_file: &std::path::Path) -> (Child, u16) {
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let mut child = Command::new(env!("CARGO_BIN_EXE_opencapture"))
            .args(["serve", &port.to_string()])
            .env("OC_CAPTURE_STATE_FILE", state_file)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .spawn().unwrap();
        let start = Instant::now();
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            if start.elapsed() > Duration::from_secs(5) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("server did not start");
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        (child, port)
    }
    fn http(port: u16, method: &str, path: &str, body: &str) -> (u16, Value) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        s.write_all(req.as_bytes()).unwrap();
        let mut text = String::new();
        let _ = s.read_to_string(&mut text);
        let status = text.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
        let resp = text.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
        (status, serde_json::from_str(resp).unwrap_or(Value::Null))
    }

    let tmp = std::env::temp_dir().join(format!("oc-serve-restart-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let state_file = tmp.join("engine-state.json");
    let (mut child, port) = spawn_with_state(&state_file);
    let (st, wf) = http(port, "POST", "/api/workflows", r#"{"name":"Restart Flow","source":"VTR 5","trigger":"Manual","actions":["Tape"],"outputs":[{"name":"Primary","kind":"File","template":"{base}.mxf","location":"/media/r"}]}"#);
    assert_eq!(st, 201, "{wf}");
    let wid = wf["id"].as_u64().unwrap();
    let (st, t1) = http(port, "POST", "/api/tape/tapes", r#"{"name":"Restart A"}"#);
    assert_eq!(st, 201, "{t1}");
    let (st, t2) = http(port, "POST", "/api/tape/tapes", r#"{"name":"Restart B"}"#);
    assert_eq!(st, 201, "{t2}");
    let (_, c1) = http(port, "POST", "/api/tape/clips", &json!({"tape_id": t1["id"], "name": "RA", "mark_in": "00:00:00:00", "mark_out": "00:00:05:00"}).to_string());
    let (_, c2) = http(port, "POST", "/api/tape/clips", &json!({"tape_id": t2["id"], "name": "RB", "mark_in": "00:00:00:00", "mark_out": "00:00:05:00"}).to_string());
    let c1_id = c1["id"].as_u64().unwrap();
    let c2_id = c2["id"].as_u64().unwrap();
    let (st, started) = http(port, "POST", "/api/tape/capture/clips", &json!({
        "tape_id": t1["id"], "clip_ids": [c1_id, c2_id], "workflow_id": wid, "multi_tape": true, "base_name": "RestartRun"
    }).to_string());
    assert_eq!(st, 200, "{started}");
    let run_id = started["run_id"].as_u64().unwrap();
    let (st, adv) = http(port, "POST", &format!("/api/tape/capture/run/{run_id}/advance"), "{}");
    assert_eq!(st, 200, "{adv}");
    assert_eq!(adv["status"], "waiting_for_tape");
    assert!(state_file.is_file(), "state file must be written before the response returns");
    let _ = child.kill();
    let _ = child.wait();

    // Restart a new server process with the same state file: the waiting run survives.
    let (mut child2, port2) = spawn_with_state(&state_file);
    let (st, runs) = http(port2, "GET", "/api/tape/capture/runs", "");
    assert_eq!(st, 200, "{runs}");
    assert_eq!(runs["waiting"]["id"], run_id);
    assert_eq!(runs["waiting"]["next_tape"], "Restart B");
    assert_eq!(http(port2, "GET", &format!("/api/workflows/{wid}"), "").1["name"], "Restart Flow");
    let (st, resumed) = http(port2, "POST", &format!("/api/tape/capture/run/{run_id}/resume"), "{}");
    assert_eq!(st, 200, "{resumed}");
    assert_eq!(resumed["status"], "recording");
    assert_eq!(resumed["tape_name"], "Restart B");
    let (st, done) = http(port2, "POST", &format!("/api/tape/capture/run/{run_id}/advance"), "{}");
    assert_eq!(st, 200, "{done}");
    assert_eq!(done["status"], "complete");
    // Cancel a fresh run over HTTP after restart.
    let (st, started2) = http(port2, "POST", "/api/tape/capture/clips", &json!({
        "tape_id": t1["id"], "clip_ids": [c1_id, c2_id], "workflow_id": wid, "base_name": "RestartCancel"
    }).to_string());
    assert_eq!(st, 200, "{started2}");
    let run2 = started2["run_id"].as_u64().unwrap();
    let (st, cancelled) = http(port2, "POST", &format!("/api/tape/capture/run/{run2}/cancel"), "{}");
    assert_eq!(st, 200, "{cancelled}");
    assert_eq!(cancelled["status"], "cancelled");
    let _ = child2.kill();
    let _ = child2.wait();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn audio_meters_use_real_media_and_fallback() {
    use std::process::Command;
    let tmp = std::env::temp_dir().join(format!("oc-audio-media-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let ffmpeg = std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".to_string());
    let tone = tmp.join("tone.wav");
    let silence = tmp.join("silence.wav");
    let st = Command::new(&ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=48000:duration=1", "-ac", "2", "-c:a", "pcm_s16le"])
        .arg(&tone)
        .status()
        .expect("ffmpeg available");
    assert!(st.success());
    let st = Command::new(&ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "1", "-c:a", "pcm_s16le"])
        .arg(&silence)
        .status()
        .expect("ffmpeg available");
    assert!(st.success());

    let mut e = CaptureEngine::new();
    let tone_ch = e.add_channel("Tone Channel", "SDI 1", opencapture_core::TriggerKind::Manual, 0).unwrap();
    let silent_ch = e.add_channel("Silence Channel", "SDI 2", opencapture_core::TriggerKind::Manual, 0).unwrap();
    let fallback_ch = e.add_channel("Fallback Channel", "SDI 3", opencapture_core::TriggerKind::Manual, 0).unwrap();
    let missing = tmp.join("does-not-exist.wav");
    put(&mut e, &format!("/api/channels/{tone_ch}"), json!({"capture_out": tone.to_string_lossy()})).0;
    put(&mut e, &format!("/api/channels/{silent_ch}"), json!({"capture_out": silence.to_string_lossy()})).0;
    put(&mut e, &format!("/api/channels/{fallback_ch}"), json!({"capture_out": missing.to_string_lossy()})).0;
    for id in [tone_ch, silent_ch, fallback_ch] {
        let (st, out) = post(&mut e, &format!("/api/channels/{id}/record"), json!({}));
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["state"], "Recording");
    }

    // Tone media: analyzed levels are non-silent and reported as source "media".
    let (st, p) = get(&mut e, &format!("/api/channels/{tone_ch}/preview?now=100"));
    assert_eq!(st, 200, "{p}");
    assert_eq!(p["audio"]["source"], "media");
    assert_eq!(p["audio"]["media_path"], tone.to_string_lossy().as_ref());
    let levels = p["audio"]["levels"].as_array().unwrap();
    assert_eq!(levels.len(), 8);
    assert!(levels.iter().all(|l| l["left"].as_u64().unwrap() > 20 && l["right"].as_u64().unwrap() > 20), "{levels:?}");
    assert!(levels.iter().all(|l| l["peak"].as_u64().unwrap() <= 100));
    // Cached repeat returns the same analysis for the unchanged file.
    let (_, p_again) = get(&mut e, &format!("/api/channels/{tone_ch}/preview?now=200"));
    assert_eq!(p_again["audio"]["levels"], p["audio"]["levels"]);
    assert_eq!(p_again["audio"]["source"], "media");

    // Silent media: analyzed as real media with zero levels.
    let (st, p_silent) = get(&mut e, &format!("/api/channels/{silent_ch}/preview?now=100"));
    assert_eq!(st, 200, "{p_silent}");
    assert_eq!(p_silent["audio"]["source"], "media");
    let silent_levels = p_silent["audio"]["levels"].as_array().unwrap();
    assert!(silent_levels.iter().all(|l| l["left"] == 0 && l["right"] == 0 && l["peak"] == 0), "{silent_levels:?}");

    // Missing media: deterministic generated fallback with non-silent Recording levels.
    let (st, p_fallback) = get(&mut e, &format!("/api/channels/{fallback_ch}/preview?now=100"));
    assert_eq!(st, 200, "{p_fallback}");
    assert_eq!(p_fallback["audio"]["source"], "generated");
    assert_eq!(p_fallback["audio"]["media_path"], Value::Null);
    let fallback_levels = p_fallback["audio"]["levels"].as_array().unwrap();
    assert!(fallback_levels.iter().all(|l| l["left"].as_u64().unwrap() >= 35), "{fallback_levels:?}");

    // Muting zeroes levels while keeping the media source marker.
    put(&mut e, &format!("/api/channels/{tone_ch}/options"), json!({"audio_muted": true})).0;
    let (_, muted) = get(&mut e, &format!("/api/channels/{tone_ch}/preview?now=100"));
    assert_eq!(muted["audio"]["source"], "media");
    assert_eq!(muted["audio"]["muted"], true);
    assert!(muted["audio"]["levels"].as_array().unwrap().iter().all(|l| l["left"] == 0 && l["right"] == 0));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn multi_tape_capture_waiting_for_tape_and_resume_flow() {
    let mut e = CaptureEngine::new();
    let (st, wf) = post(&mut e, "/api/workflows", json!({
        "name": "Multi Tape Workflow", "source": "VTR 1", "trigger": "Manual", "actions": ["Tape"],
        "outputs": [{"name": "Primary", "kind": "File", "template": "{base}.mxf"}]
    }));
    assert_eq!(st, 201, "{wf}");
    let wf_id = wf["id"].as_u64().unwrap();
    let (_, t1) = post(&mut e, "/api/tape/tapes", json!({"name": "Reel 1"}));
    let (_, t2) = post(&mut e, "/api/tape/tapes", json!({"name": "Reel 2"}));
    let t1_id = t1["id"].as_u64().unwrap();
    let t2_id = t2["id"].as_u64().unwrap();
    let (_, c1) = post(&mut e, "/api/tape/clips", json!({"tape_id": t1_id, "name": "R1 Clip", "mark_in": "00:00:00:00", "mark_out": "00:00:05:00"}));
    let (_, c2) = post(&mut e, "/api/tape/clips", json!({"tape_id": t2_id, "name": "R2 Clip", "mark_in": "00:00:05:00", "mark_out": "00:00:10:00"}));
    let c1_id = c1["id"].as_u64().unwrap();
    let c2_id = c2["id"].as_u64().unwrap();

    // Multi-tape requires clips from at least two tapes when multi_tape=true.
    let (st, out) = post(&mut e, "/api/tape/capture/clips", json!({"tape_id": t1_id, "clip_ids": [c1_id], "multi_tape": true}));
    assert_eq!(st, 400, "{out}");
    // A single clip from a different tape is rejected for the requested tape context.
    let (st, out) = post(&mut e, "/api/tape/capture/clips", json!({"tape_id": t1_id, "clip_ids": [c2_id]}));
    assert_eq!(st, 400, "{out}");
    assert!(out["error"].as_str().unwrap().contains("is not on tape"));
    assert_eq!(post(&mut e, "/api/tape/capture/clips", json!({"tape_id": t1_id, "clip_ids": [c1_id, c2_id], "multi_tape": "yes"})).0, 400);

    // Start multi-tape capture run: stage 0 recording, stage 1 pending.
    let (st, started) = post(&mut e, "/api/tape/capture/clips", json!({
        "tape_id": t1_id, "clip_ids": [c1_id, c2_id], "multi_tape": true, "workflow_id": wf_id,
        "base_name": "MultiRun", "output_location": "/media/multi"
    }));
    assert_eq!(st, 200, "{started}");
    assert_eq!(started["multi_tape"], true);
    assert_eq!(started["action"], "capture_clips");
    let run_id = started["run_id"].as_u64().unwrap();
    let cid = started["channel_id"].as_u64().unwrap();
    let jid = started["job_id"].as_u64().unwrap();
    assert_eq!(started["state"], "Recording");
    assert_eq!(started["job_state"], "Recording");
    assert_eq!(started["stages"].as_array().unwrap().len(), 2);
    assert_eq!(started["stages"][0]["status"], "recording");
    assert_eq!(started["stages"][1]["status"], "pending");
    assert_eq!(started["stages"][0]["tape_name"], "Reel 1");
    assert_eq!(started["stages"][1]["tape_name"], "Reel 2");
    // Stage 0 clip is captured now; stage 1 clip is not yet captured.
    let (_, clips_after_start) = get(&mut e, "/api/tape/clips");
    let find_clip = |clips: &Value, id: u64| clips["clips"].as_array().unwrap().iter().find(|c| c["id"] == id).cloned().unwrap();
    let c1_now = find_clip(&clips_after_start, c1_id);
    let c2_now = find_clip(&clips_after_start, c2_id);
    assert_eq!(c1_now["captured"], true);
    assert_eq!(c1_now["metadata"]["run_id"], run_id.to_string());
    assert_eq!(c1_now["metadata"]["stage_index"], "0");
    assert_eq!(c1_now["output_location"], "/media/multi");
    assert_eq!(c2_now["captured"], false);

    // Runs list exposes the active recording run.
    let (st, runs) = get(&mut e, "/api/tape/capture/runs");
    assert_eq!(st, 200, "{runs}");
    assert_eq!(runs["count"], 1);
    assert_eq!(runs["active"]["id"], run_id);
    assert_eq!(runs["waiting"], Value::Null);

    // Advance stage 0 -> WaitingForTape state + prompt for Reel 2.
    let (st, adv) = post(&mut e, &format!("/api/tape/capture/run/{run_id}/advance"), json!({}));
    assert_eq!(st, 200, "{adv}");
    assert_eq!(adv["status"], "waiting_for_tape");
    assert_eq!(adv["next_tape"], "Reel 2");
    assert_eq!(adv["next_tape_id"], t2_id);
    assert_eq!(adv["prompt"], "Insert tape \"Reel 2\" and press Resume");
    assert_eq!(adv["channel_state"], "WaitingForTape");
    assert_eq!(adv["job_state"], "WaitingForTape");
    assert_eq!(adv["run"]["current"], 1);
    assert_eq!(adv["run"]["stages"][0]["status"], "captured");
    assert_eq!(get(&mut e, &format!("/api/channels/{cid}")).1["state"], "WaitingForTape");
    assert_eq!(get(&mut e, &format!("/api/channels/{cid}/preview?now=100")).1["state_word"], "Waiting for Tape");
    let jobs = get(&mut e, "/api/jobs?action=Tape").1;
    let job = jobs["jobs"].as_array().unwrap().iter().find(|j| j["id"] == jid).unwrap();
    assert_eq!(job["state"], "WaitingForTape");
    let (_, runs2) = get(&mut e, "/api/tape/capture/runs");
    assert_eq!(runs2["waiting"]["id"], run_id);
    assert_eq!(runs2["waiting"]["next_tape"], "Reel 2");
    assert_eq!(runs2["active"], Value::Null);
    // Advancing while waiting is rejected.
    assert_eq!(post(&mut e, &format!("/api/tape/capture/run/{run_id}/advance"), json!({})).0, 409);

    // Resume with the next tape: channel/job return to Recording and stage 1 clip is marked captured.
    let (st, resumed) = post(&mut e, &format!("/api/tape/capture/run/{run_id}/resume"), json!({}));
    assert_eq!(st, 200, "{resumed}");
    assert_eq!(resumed["status"], "recording");
    assert_eq!(resumed["resumed"], 1);
    assert_eq!(resumed["stage_index"], 1);
    assert_eq!(resumed["tape_name"], "Reel 2");
    assert_eq!(resumed["channel_state"], "Recording");
    assert_eq!(resumed["job_state"], "Recording");
    assert_eq!(resumed["clips"][0]["captured"], true);
    assert_eq!(resumed["clips"][0]["metadata"]["run_id"], run_id.to_string());
    assert_eq!(resumed["clips"][0]["metadata"]["stage_index"], "1");
    assert_eq!(get(&mut e, &format!("/api/channels/{cid}")).1["state"], "Recording");
    assert_eq!(post(&mut e, &format!("/api/tape/capture/run/{run_id}/resume"), json!({})).0, 409);
    // The generic channel action also resumes WaitingForTape channels (tested separately below).

    // Advance final stage -> run complete, channel reset to Waiting, job Complete.
    let (st, done) = post(&mut e, &format!("/api/tape/capture/run/{run_id}/advance"), json!({}));
    assert_eq!(st, 200, "{done}");
    assert_eq!(done["status"], "complete");
    assert_eq!(done["channel_state"], "Waiting");
    assert_eq!(done["job_state"], "Complete");
    assert_eq!(done["next_tape"], Value::Null);
    assert_eq!(done["run"]["status"], "complete");
    let jobs = get(&mut e, "/api/jobs?action=Tape").1;
    let job = jobs["jobs"].as_array().unwrap().iter().find(|j| j["id"] == jid).unwrap();
    assert_eq!(job["state"], "Complete");
    let (_, runs3) = get(&mut e, "/api/tape/capture/runs");
    assert_eq!(runs3["waiting"], Value::Null);
    assert_eq!(runs3["active"], Value::Null);
    assert_eq!(post(&mut e, &format!("/api/tape/capture/run/{run_id}/advance"), json!({})).0, 409);
    assert_eq!(post(&mut e, &format!("/api/tape/capture/run/{run_id}/resume"), json!({})).0, 409);
    assert_eq!(post(&mut e, "/api/tape/capture/run/999/advance", json!({})).0, 404);
    assert_eq!(post(&mut e, "/api/tape/capture/run/abc/advance", json!({})).0, 400);
    assert_eq!(post(&mut e, &format!("/api/tape/capture/run/{run_id}/bogus"), json!({})).0, 404);

    // Implicit multi-tape (selected clip_ids spanning tapes without explicit multi_tape flag)
    // and the channel `resume` action.
    let (st, auto) = post(&mut e, "/api/tape/capture/clips", json!({"tape_id": t1_id, "clip_ids": [c1_id, c2_id]}));
    assert_eq!(st, 200, "{auto}");
    assert_eq!(auto["multi_tape"], true);
    let run2 = auto["run_id"].as_u64().unwrap();
    assert_eq!(auto["stages"][0]["tape_name"], "Reel 1");
    assert_eq!(auto["stages"][1]["tape_name"], "Reel 2");
    let (_, adv2) = post(&mut e, &format!("/api/tape/capture/run/{run2}/advance"), json!({}));
    assert_eq!(adv2["status"], "waiting_for_tape");
    let cid2 = auto["channel_id"].as_u64().unwrap();
    let (st, ch_resume) = post(&mut e, &format!("/api/channels/{cid2}/resume"), json!({}));
    assert_eq!(st, 200, "{ch_resume}");
    assert_eq!(ch_resume["state"], "Recording");
    let (st, done2) = post(&mut e, &format!("/api/tape/capture/run/{run2}/advance"), json!({}));
    assert_eq!(st, 200, "{done2}");
    assert_eq!(done2["status"], "complete");
    assert_eq!(done2["run"]["resumes"], 1);
}

#[test]
fn group_probe_reports_cached_online_and_offline_chiclets() {
    use std::net::TcpListener;
    let mut e = CaptureEngine::new();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (st, g) = post(&mut e, "/api/groups", json!({"name": "Probe Group", "address": "127.0.0.1", "port": port}));
    assert_eq!(st, 201, "{g}");
    let gid = g["id"].as_u64().unwrap();
    // Without a probe the connection stays "Configured" (not probed yet).
    let (_, detail0) = get(&mut e, &format!("/api/groups/{gid}"));
    assert_eq!(detail0["details"]["connection"]["chiclet"], "Configured");
    assert_eq!(detail0["details"]["connection"]["status"], "Not Probed");
    assert_eq!(detail0["details"]["connection"]["probe"], Value::Null);

    // Active probe against the local listening socket -> Online with latency.
    let (st, probe) = post(&mut e, &format!("/api/groups/{gid}/probe"), json!({}));
    assert_eq!(st, 200, "{probe}");
    assert_eq!(probe["ok"], true);
    assert_eq!(probe["probe"]["reachable"], true);
    assert_eq!(probe["probe"]["status"], "online");
    assert!(probe["probe"]["latency_ms"].is_u64());
    assert_eq!(probe["probe"]["target"], format!("127.0.0.1:{port}"));
    assert_eq!(probe["probe"]["method"], "tcp");
    assert_eq!(probe["details"]["connection"]["chiclet"], "Online");
    assert_eq!(probe["details"]["connection"]["status"], "online");
    assert_eq!(probe["details"]["connection"]["reachable"], true);
    // Cached result is returned by GET group details and reflected in the chiclet.
    let (_, detail1) = get(&mut e, &format!("/api/groups/{gid}"));
    assert_eq!(detail1["details"]["connection"]["chiclet"], "Online");
    assert_eq!(detail1["details"]["connection"]["probe"]["status"], "online");

    // Invalid timeout values are rejected.
    assert_eq!(post(&mut e, &format!("/api/groups/{gid}/probe"), json!({"timeout_ms": 10})).0, 400);
    assert_eq!(post(&mut e, &format!("/api/groups/{gid}/probe"), json!({"timeout_ms": "fast"})).0, 400);
    assert_eq!(post(&mut e, &format!("/api/groups/{gid}/probe"), json!([])).0, 400);
    // Explicit bounded timeout accepted.
    let (st, ok_probe) = post(&mut e, &format!("/api/groups/{gid}/probe"), json!({"timeout_ms": 200}));
    assert_eq!(st, 200, "{ok_probe}");
    assert_eq!(ok_probe["probe"]["reachable"], true);

    // Closed local port -> Offline without hanging.
    drop(listener);
    let started = std::time::Instant::now();
    let (st, off) = post(&mut e, &format!("/api/groups/{gid}/probe"), json!({"timeout_ms": 300}));
    assert_eq!(st, 200, "{off}");
    assert!(started.elapsed().as_millis() < 1500, "probe must stay bounded");
    assert_eq!(off["probe"]["reachable"], false);
    assert_eq!(off["probe"]["status"], "offline");
    assert_eq!(off["probe"]["latency_ms"], Value::Null);
    assert!(off["probe"]["error"].is_string());
    assert_eq!(off["details"]["connection"]["chiclet"], "Offline");
    assert_eq!(get(&mut e, &format!("/api/groups/{gid}")).1["details"]["connection"]["chiclet"], "Offline");

    // Changing address/port invalidates the cached probe.
    let (st, upd) = put(&mut e, &format!("/api/groups/{gid}"), json!({"port": port.wrapping_add(1).max(1).min(65535)}));
    assert_eq!(st, 200, "{upd}");
    let (_, detail2) = get(&mut e, &format!("/api/groups/{gid}"));
    assert_eq!(detail2["details"]["connection"]["chiclet"], "Configured");
    assert_eq!(detail2["details"]["connection"]["probe"], Value::Null);

    // Unknown group -> 404; deleted group removes probe state.
    assert_eq!(post(&mut e, "/api/groups/999/probe", json!({})).0, 404);
    assert_eq!(route(&mut e, "DELETE", &format!("/api/groups/{gid}")).0, 200);
    assert_eq!(post(&mut e, &format!("/api/groups/{gid}/probe"), json!({})).0, 404);
}

#[test]
fn action_editor_workflow_docs_filename_preview_and_tertiary_outputs() {
    let mut e = CaptureEngine::new();
    let doc = json!({
        "name": "Editor Capture", "source": "SDI 1", "trigger": "Manual", "actions": ["Capture"],
        "channel_group": "Studio A", "labels": ["Operator", "Segment"],
        "program": {
            "cue_mode": "Enabled", "auto_recue": false, "time_shift_secs": 4,
            "timecode_override_enable": true, "timecode_override": "01:00:00:00",
            "ignore_lost_frames": true, "delete_files_on_failure": true,
            "enforce_required_labels": true, "create_708_caption_data": false,
            "process_stagger_secs": 2, "restrict_input": true, "frame_type": "1080i",
            "frame_rate": "25", "warning_only": true, "enable_labels": true,
            "generate_variables": ["Workflow Name", "Primary Filename", "Start Timecode"]
        },
        "generate_variables": ["Is Output Stitched", "Primary Configuration", "Workflow Name"],
        "outputs": [
            {"name": "Primary", "kind": "Mimir", "template": "{workflow} - {source}_{date}_{time}_{mmm}",
             "location": "/media/primary", "config_name": "Mimir Main", "container": "mimir",
             "video_codec": "h264", "audio_codec": "aac",
             "mimir": {"segment_duration_secs": 4, "gops_per_segment": 2, "highres_bitrate": "10M",
                       "webproxy_bitrate": "1500k", "webproxy_width": 640, "webproxy_height": 360,
                       "audio_bitrate": "192k", "audio_channels": 4, "audio_mapping": "stereo",
                       "jpeg_quality": 72}},
            {"name": "Secondary", "kind": "SRT", "template": "{var:reel}", "location": "/media/secondary",
             "srt": {"server": "192.0.2.10:9000", "mode": "Rendezvous", "password": "0123456789ab", "timeout_secs": 15}},
            {"name": "Tertiary", "kind": "File", "template": "{base}.ts", "location": "\\\\nas\\tertiary",
             "container": "ts", "video_codec": "mpeg2video", "audio_codec": "mp2"}
        ],
        "tape_action": {
            "ignore_lost_frames": true, "pre_roll_secs": 5, "post_roll_secs": 1,
            "timecode_override_enable": true, "timecode_override": "01:00:00:00",
            "discontinuity_threshold": 4, "discontinuity_cooldown_enabled": true,
            "discontinuity_cooldown_secs": 20, "create_new_file_on_discontinuity": true,
            "abort_on_discontinuity": false, "ignore_frames_when_servo_not_locked": true,
            "create_new_file_when_servo_relocks": true, "use_duration_over_markout": true,
            "treat_input_as_progressive": true, "rs422_timecode_delay": 2, "rewind_tape": true,
            "stitch_clips": true, "stitch_clip_base_name": "StitchedClip", "stitch_behavior": "Direct Convert",
            "allow_secondary_output_disabled": true, "disable_tape_reel_name": true,
            "ignore_discontinuity": true, "stop_at_end_of_tape": false
        },
        "burn_in": {
            "enable": true, "x_position": 100, "y_position": 200, "font_size": 32,
            "text_color": "White", "background_color": "Black", "transparency": 0.5
        },
        "output_configurations": [
            {"name": "MP4 Main", "container": "mp4", "video_codec": "h264", "audio_codec": "aac"},
            {"name": "TS Proxy", "container": "ts", "video_codec": "mpeg2video", "audio_codec": "mp2"}
        ]
    });
    let (st, created) = post(&mut e, "/api/workflows", doc.clone());
    assert_eq!(st, 201, "{created}");
    let wid = created["id"].as_u64().unwrap();
    let wf = &created["workflow"];
    assert_eq!(wf["outputs"].as_array().unwrap().len(), 3);
    assert_eq!(wf["outputs"][0]["mimir"]["jpeg_quality"], 72);
    assert_eq!(wf["outputs"][0]["mimir"]["highres_bitrate"], "10M");
    assert_eq!(wf["outputs"][1]["srt"]["mode"], "Rendezvous");
    assert_eq!(wf["outputs"][1]["srt"]["server"], "192.0.2.10:9000");
    assert_eq!(wf["outputs"][2]["name"], "Tertiary");
    assert_eq!(wf["outputs"][2]["location"], "\\\\nas\\tertiary");
    assert_eq!(wf["program"]["cue_mode"], "Enabled");
    assert_eq!(wf["program"]["frame_type"], "1080i");
    assert_eq!(wf["burn_in"]["transparency"], 0.5);
    assert_eq!(wf["burn_in"]["x_position"], 100);
    assert_eq!(wf["tape_action"].as_object().unwrap().len(), 23);
    assert_eq!(wf["tape_action"]["pre_roll_secs"], 5);
    assert_eq!(wf["output_configurations"].as_array().unwrap().len(), 2);
    assert_eq!(wf["channel_group"], "Studio A");
    assert_eq!(wf["labels"], json!(["Operator", "Segment"]));
    assert_eq!(wf["generate_variables"].as_array().unwrap().len(), 3);

    // GET returns the same persisted document; PUT updates it.
    let (st, got) = get(&mut e, &format!("/api/workflows/{wid}"));
    assert_eq!(st, 200);
    assert_eq!(&got, wf);
    let mut edited = doc.clone();
    edited["tape_action"]["pre_roll_secs"] = json!(9);
    edited["outputs"][2]["template"] = json!("{base}_{date}.ts");
    let (st, updated) = put(&mut e, &format!("/api/workflows/{wid}"), edited);
    assert_eq!(st, 200, "{updated}");
    assert_eq!(updated["workflow"]["tape_action"]["pre_roll_secs"], 9);
    assert_eq!(updated["workflow"]["outputs"][2]["template"], "{base}_{date}.ts");

    // Invalid workflow documents are rejected via the HTTP API.
    for mut bad in [
        { let mut d = doc.clone(); d["outputs"][0]["mimir"]["jpeg_quality"] = json!(101); d },
        { let mut d = doc.clone(); d["outputs"][1]["srt"]["password"] = json!("short"); d },
        { let mut d = doc.clone(); d["outputs"][2]["template"] = json!("{nope}"); d },
        { let mut d = doc.clone(); d["tape_action"]["rs422_timecode_delay"] = json!(4); d },
        { let mut d = doc.clone(); d["burn_in"]["font_size"] = json!(121); d },
        { let mut d = doc.clone(); d["program"]["generate_variables"] = json!(["Nope"]); d },
    ] {
        bad["name"] = json!(format!("Bad Editor {}", bad["name"].as_str().unwrap_or("x")));
        let (st, out) = post(&mut e, "/api/workflows", bad);
        assert_eq!(st, 400, "{out}");
    }

    // Run creates the channel named after the workflow; preview exposes Tertiary output.
    let (st, run) = post(&mut e, &format!("/api/workflows/{wid}/run"), json!({"base_name": "EditorTake"}));
    assert_eq!(st, 200, "{run}");
    let cid = run["channel_id"].as_u64().unwrap();
    let (_, p) = get(&mut e, &format!("/api/channels/{cid}/preview?now=100"));
    assert_eq!(p["outputs"]["primary"]["kind"], "Mimir");
    assert_eq!(p["outputs"]["primary"]["mimir"]["jpeg_quality"], 72);
    assert_eq!(p["outputs"]["secondary"]["kind"], "SRT");
    assert_eq!(p["outputs"]["secondary"]["srt"]["mode"], "Rendezvous");
    assert_eq!(p["outputs"]["tertiary"]["configured"], true);
    assert_eq!(p["outputs"]["tertiary"]["kind"], "File");
    assert_eq!(p["outputs"]["tertiary"]["location"], "\\\\nas\\tertiary");

    // Filename token catalog + deterministic preview endpoint.
    let (st, tokens) = get(&mut e, "/api/filename/tokens");
    assert_eq!(st, 200, "{tokens}");
    assert_eq!(tokens["tokens"].as_array().unwrap().len(), 9);
    assert!(tokens["tokens"].as_array().unwrap().iter().any(|t| t["token"] == "{mmm}" && t["label"] == "Milliseconds"));
    let (st, preview) = post(&mut e, "/api/filename/preview", json!({
        "pattern": "{workflow} - {source}_{date}_{time}_{mmm}_{var:reel}_{index}",
        "base_name": "Take 1", "workflow_name": "Editor Capture", "source_name": "SDI 1",
        "variables": {"reel": "Reel7", "index": "4"}, "epoch_ms": 1_797_642_123_456u64
    }));
    assert_eq!(st, 200, "{preview}");
    assert_eq!(preview["filename"], "Editor Capture - SDI 1_20261219_010203_456_Reel7_4");
    let (st, preview2) = post(&mut e, "/api/filename/preview", json!({"pattern": "{base}.{index}", "base_name": "Base", "epoch_ms": 0}));
    assert_eq!(st, 200, "{preview2}");
    assert_eq!(preview2["filename"], "Base.0");
    for bad in [
        json!({}),
        json!({"pattern": 5}),
        json!({"pattern": "{unknown}"}),
        json!({"pattern": "bad/name"}),
        json!({"pattern": "{var:reel}", "variables": {"reel": "a/b"}}),
        json!({"pattern": "{base}", "base_name": 5}),
        json!({"pattern": "{base}", "variables": "nope"}),
        json!({"pattern": "{base}", "variables": {"x": 5}}),
        json!({"pattern": "{base}", "epoch_ms": -1}),
    ] {
        let (st, out) = post(&mut e, "/api/filename/preview", bad.clone());
        assert_eq!(st, 400, "{bad} -> {out}");
    }
}

fn spawn_delayed_http_mock(delay_ms: u64, accepts: usize) -> (u16, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        let mut accepted = 0usize;
        while accepted < accepts && std::time::Instant::now() < deadline {
            match listener.accept() {
                Ok((mut s, _)) => {
                    accepted += 1;
                    std::thread::spawn(move || {
                        let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(400)));
                        let mut buf = [0u8; 1024];
                        let _ = s.read(&mut buf);
                        std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
                        let _ = s.flush();
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
    });
    (port, handle)
}

#[test]
fn discontinuity_splitting_honors_policy_cooldown_abort_precedence_and_whole_tape() {
    let tmp = std::env::temp_dir().join(format!("oc-disc-split-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let mut e = CaptureEngine::new();
    let dir1 = tmp.join("split");
    let (st, wf) = post(&mut e, "/api/workflows", json!({
        "name": "Disc Flow", "source": "VTR 1", "trigger": "Manual", "actions": ["Tape"],
        "outputs": [{"name": "Primary", "kind": "File", "template": "{base}.ts", "location": dir1.to_string_lossy()}],
        "tape_action": {
            "create_new_file_on_discontinuity": true, "abort_on_discontinuity": false,
            "discontinuity_threshold": 2, "discontinuity_cooldown_enabled": true,
            "discontinuity_cooldown_secs": 5, "ignore_discontinuity": false
        }
    }));
    assert_eq!(st, 201, "{wf}");
    let wid = wf["id"].as_u64().unwrap();
    let (st, tape) = post(&mut e, "/api/tape/tapes", json!({"name": "Disc Reel"}));
    assert_eq!(st, 201, "{tape}");
    let tid = tape["id"].as_u64().unwrap();
    let (st, clip) = post(&mut e, "/api/tape/clips", json!({
        "tape_id": tid, "name": "Disc Clip", "mark_in": "01:00:00:00", "mark_out": "01:00:10:00"
    }));
    assert_eq!(st, 201, "{clip}");
    let (st, cap) = post(&mut e, "/api/tape/capture/whole", json!({
        "tape_id": tid, "workflow_id": wid, "clip_name": "Run"
    }));
    assert_eq!(st, 200, "{cap}");
    assert_eq!(cap["state"], "Recording");
    assert_eq!(cap["output_filename"], "Run.ts");
    assert_eq!(cap["discontinuity_session"]["whole_tape"], true);
    assert_eq!(cap["discontinuity_session"]["current_part"], 1);
    assert_eq!(cap["clip"]["metadata"]["burn_in_enable"], "false");
    let cid = cap["channel_id"].as_u64().unwrap();
    let base = dir1.join("Run.ts");
    std::fs::create_dir_all(&dir1).unwrap();
    std::fs::write(&base, b"segment-one-bytes").unwrap();

    // 1) Explicit discontinuity -> current output closes into part001 and part002 opens.
    let (st, ev1) = post(&mut e, &format!("/api/channels/{cid}/discontinuity"), json!({"kind": "explicit", "at_epoch": 1000}));
    assert_eq!(st, 200, "{ev1}");
    assert_eq!(ev1["action"], "split");
    assert_eq!(ev1["part"], 2);
    assert_eq!(ev1["counters"]["splits"], 1);
    assert_eq!(ev1["counters"]["events"], 1);
    let part1 = dir1.join("Run_part001.ts");
    let part2 = dir1.join("Run_part002.ts");
    assert!(ev1["output_path"].as_str().unwrap().ends_with("Run_part002.ts"), "{ev1}");
    assert_eq!(ev1["session"]["parts"].as_array().unwrap().len(), 2);
    assert_eq!(ev1["session"]["parts"][0]["path"].as_str().unwrap(), part1.to_string_lossy());
    assert_eq!(std::fs::read(&part1).unwrap(), b"segment-one-bytes", "closed part preserves captured bytes");
    assert!(part2.is_file());
    assert!(!base.exists(), "base path was rotated into part001");

    // 2) Cooldown ignores a second qualifying event within 5 s.
    let (st, ev2) = post(&mut e, &format!("/api/channels/{cid}/discontinuity"), json!({"kind": "explicit", "at_epoch": 1003}));
    assert_eq!(st, 200, "{ev2}");
    assert_eq!(ev2["action"], "cooldown_ignore");
    assert_eq!(ev2["counters"]["cooldown_ignored"], 1);
    assert_eq!(ev2["counters"]["splits"], 1);
    assert!(!dir1.join("Run_part003.ts").exists());

    // 3) Timecode advancing one frame -> zero skipped frames, below threshold 2, ignored.
    let (st, ev3) = post(&mut e, &format!("/api/channels/{cid}/discontinuity"), json!({
        "previous_timecode": "01:00:00:00", "timecode": "01:00:00:01", "at_epoch": 1010
    }));
    assert_eq!(st, 200, "{ev3}");
    assert_eq!(ev3["action"], "ignore");
    assert_eq!(ev3["reason"], "below_discontinuity_threshold");
    assert_eq!(ev3["counters"]["ignored"], 1);

    // 4) Timecode jump over 29 frames after cooldown -> next split part003.
    let (st, ev4) = post(&mut e, &format!("/api/channels/{cid}/discontinuity"), json!({
        "previous_timecode": "01:00:00:00", "timecode": "01:00:01:00", "at_epoch": 1020
    }));
    assert_eq!(st, 200, "{ev4}");
    assert_eq!(ev4["action"], "split");
    assert_eq!(ev4["part"], 3);
    let part3 = dir1.join("Run_part003.ts");
    assert!(part3.is_file(), "{ev4}");
    let (st, sess) = get(&mut e, &format!("/api/channels/{cid}/discontinuity"));
    assert_eq!(st, 200, "{sess}");
    assert_eq!(sess["session"]["current_part"], 3);
    assert_eq!(sess["session"]["parts"].as_array().unwrap().len(), 3);
    assert_eq!(sess["counters"], json!({"events": 4, "splits": 2, "aborted": 0, "ignored": 1, "cooldown_ignored": 1}));
    assert!(sess["session"]["current_path"].as_str().unwrap().ends_with("Run_part003.ts"));

    // Split session survives snapshot save/restore.
    let snap = e.snapshot_state();
    let mut restored = CaptureEngine::new();
    restored.restore_state(&snap).unwrap();
    let rs = restored.console.discontinuity_session(cid as u32).unwrap();
    assert_eq!((rs.current_part, rs.splits, rs.parts.len()), (3, 2, 3));

    // 5) Abort takes precedence over Create New File for clip captures.
    let dir2 = tmp.join("abort");
    let (st, wf_abort) = post(&mut e, "/api/workflows", json!({
        "name": "Abort Flow", "source": "VTR 2", "trigger": "Manual", "actions": ["Tape"],
        "outputs": [{"name": "Primary", "kind": "File", "template": "{base}.ts", "location": dir2.to_string_lossy()}],
        "tape_action": {"create_new_file_on_discontinuity": true, "abort_on_discontinuity": true, "discontinuity_threshold": 2}
    }));
    assert_eq!(st, 201, "{wf_abort}");
    let wid_abort = wf_abort["id"].as_u64().unwrap();
    let (_, tape2) = post(&mut e, "/api/tape/tapes", json!({"name": "Abort Reel"}));
    let tid2 = tape2["id"].as_u64().unwrap();
    let (_, clip2) = post(&mut e, "/api/tape/clips", json!({
        "tape_id": tid2, "name": "Abort Clip", "mark_in": "02:00:00:00", "mark_out": "02:00:05:00"
    }));
    let (st, cap2) = post(&mut e, "/api/tape/capture/clips", json!({
        "tape_id": tid2, "clip_ids": [clip2["id"]], "workflow_id": wid_abort, "base_name": "Aborted"
    }));
    assert_eq!(st, 200, "{cap2}");
    let cid2 = cap2["channel_id"].as_u64().unwrap();
    let base2 = dir2.join("Aborted.ts");
    std::fs::create_dir_all(&dir2).unwrap();
    std::fs::write(&base2, b"abort-base-bytes").unwrap();
    let (st, ab) = post(&mut e, &format!("/api/channels/{cid2}/discontinuity"), json!({"kind": "explicit", "at_epoch": 2000}));
    assert_eq!(st, 200, "{ab}");
    assert_eq!(ab["action"], "abort");
    assert_eq!(ab["state"], "Failed");
    assert_eq!(ab["counters"]["aborted"], 1);
    assert_eq!(ab["counters"]["splits"], 0);
    assert!(base2.is_file() && !dir2.join("Aborted_part001.ts").exists(), "abort must not split");
    assert_eq!(get(&mut e, &format!("/api/channels/{cid2}")).1["state"], "Failed");
    assert_eq!(post(&mut e, &format!("/api/channels/{cid2}/discontinuity"), json!({})).0, 409);

    // 6) Whole tape ignores Abort on Discontinuity, so Create New File still applies.
    let dir3 = tmp.join("whole");
    let (st, wf_whole) = post(&mut e, "/api/workflows", json!({
        "name": "Whole Abort Flow", "source": "VTR 3", "trigger": "Manual", "actions": ["Tape"],
        "outputs": [{"name": "Primary", "kind": "File", "template": "{base}.ts", "location": dir3.to_string_lossy()}],
        "tape_action": {"create_new_file_on_discontinuity": true, "abort_on_discontinuity": true, "discontinuity_threshold": 2}
    }));
    assert_eq!(st, 201, "{wf_whole}");
    let (st, cap3) = post(&mut e, "/api/tape/capture/whole", json!({
        "tape_id": tid2, "workflow_id": wf_whole["id"], "clip_name": "WholeRun"
    }));
    assert_eq!(st, 200, "{cap3}");
    let cid3 = cap3["channel_id"].as_u64().unwrap();
    let base3 = dir3.join("WholeRun.ts");
    std::fs::create_dir_all(&dir3).unwrap();
    std::fs::write(&base3, b"whole-base").unwrap();
    let (st, evw) = post(&mut e, &format!("/api/channels/{cid3}/discontinuity"), json!({"kind": "explicit", "at_epoch": 3000}));
    assert_eq!(st, 200, "{evw}");
    assert_eq!(evw["action"], "split");
    assert_eq!(evw["whole_tape_abort_ignored"], true);
    assert_eq!(std::fs::read(dir3.join("WholeRun_part001.ts")).unwrap(), b"whole-base");
    assert_eq!(get(&mut e, &format!("/api/channels/{cid3}")).1["state"], "Recording");

    // 7) Ignore Discontinuity suppresses splitting and counts the ignored event.
    let dir4 = tmp.join("ignore");
    let (st, wf_ignore) = post(&mut e, "/api/workflows", json!({
        "name": "Ignore Flow", "source": "VTR 4", "trigger": "Manual", "actions": ["Tape"],
        "outputs": [{"name": "Primary", "kind": "File", "template": "{base}.ts", "location": dir4.to_string_lossy()}],
        "tape_action": {"create_new_file_on_discontinuity": true, "ignore_discontinuity": true, "discontinuity_threshold": 2}
    }));
    assert_eq!(st, 201, "{wf_ignore}");
    let (st, cap4) = post(&mut e, "/api/tape/capture/whole", json!({
        "tape_id": tid2, "workflow_id": wf_ignore["id"], "clip_name": "IgnoredRun"
    }));
    assert_eq!(st, 200, "{cap4}");
    let cid4 = cap4["channel_id"].as_u64().unwrap();
    let (st, evi) = post(&mut e, &format!("/api/channels/{cid4}/discontinuity"), json!({"kind": "explicit", "at_epoch": 4000}));
    assert_eq!(st, 200, "{evi}");
    assert_eq!(evi["action"], "ignore");
    assert_eq!(evi["reason"], "ignore_discontinuity");
    assert_eq!(evi["counters"]["ignored"], 1);
    assert_eq!(evi["counters"]["splits"], 0);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn burn_in_renders_via_drawtext_tape_media_and_reports_availability_errors() {
    use std::process::Command;
    let tmp = std::env::temp_dir().join(format!("oc-burnin-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let ffmpeg = std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".to_string());
    let input = tmp.join("input.mp4");
    let st = Command::new(&ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=25:duration=1",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=1",
            "-t", "1", "-c:v", "mpeg4", "-q:v", "5", "-c:a", "aac"])
        .arg(&input)
        .status()
        .expect("ffmpeg available");
    assert!(st.success(), "generate burn-in input media");

    let mut e = CaptureEngine::new();
    let (st, wf) = post(&mut e, "/api/workflows", json!({
        "name": "Burn Flow", "source": "VTR 9", "trigger": "Manual", "actions": ["Tape"],
        "outputs": [{"name": "Primary", "kind": "File", "template": "{base}.ts", "location": tmp.to_string_lossy()}],
        "burn_in": {
            "enable": true, "x_position": 12, "y_position": 18, "font_size": 28,
            "text_color": "Yellow", "background_color": "Black", "transparency": 0.75
        }
    }));
    assert_eq!(st, 201, "{wf}");
    let wid = wf["id"].as_u64().unwrap();
    let font_ok = opencapture_core::burn_in::find_burn_in_font().is_some()
        && opencapture_core::burn_in::ffmpeg_has_drawtext().unwrap_or(false);
    let output = tmp.join("burn.mp4");
    let (st, res) = post(&mut e, "/api/burn-in/render", json!({
        "input": input.to_string_lossy(), "output": output.to_string_lossy(),
        "workflow_id": wid, "text": "01:23:45:12", "duration_secs": 0.6
    }));
    if font_ok {
        assert_eq!(st, 200, "{res}");
        assert_eq!(res["ok"], true);
        assert_eq!(res["applied"], true);
        assert!(output.is_file() && res["size_bytes"].as_u64().unwrap() > 0);
        let filter = res["filter"].as_str().unwrap();
        assert!(filter.contains("drawtext"), "{filter}");
        assert!(filter.contains("fontsize=28"), "{filter}");
        assert!(filter.contains("x=12:y=18"), "{filter}");
        assert!(filter.contains("fontcolor=yellow@0.750"), "{filter}");
        assert!(filter.contains("boxcolor=black@0.750"), "{filter}");
        assert!(filter.contains("text='01\\:23\\:45\\:12'"), "{filter}");
        // Rendered frame pixels differ from the source frame (burn-in is actually painted).
        let frame_md5 = |path: &std::path::Path| -> String {
            let out = Command::new(&ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-i"]).arg(path)
                .args(["-frames:v", "1", "-f", "framemd5", "-"])
                .output().expect("ffmpeg framemd5");
            String::from_utf8_lossy(&out.stdout).to_string()
        };
        let in_md5 = frame_md5(&input);
        let out_md5 = frame_md5(&output);
        assert!(!in_md5.trim().is_empty() && !out_md5.trim().is_empty());
        assert_ne!(in_md5, out_md5, "burned-in frame must differ from the unmodified frame");

        // Tape capture applies burn-in when media_input exists and keeps the metadata plan.
        let (st, tape) = post(&mut e, "/api/tape/tapes", json!({"name": "Burn Reel"}));
        assert_eq!(st, 201, "{tape}");
        let tid = tape["id"].as_u64().unwrap();
        let (st, clip) = post(&mut e, "/api/tape/clips", json!({
            "tape_id": tid, "name": "Burn Clip", "mark_in": "00:00:00:00", "mark_out": "00:00:05:00"
        }));
        assert_eq!(st, 201, "{clip}");
        let burn_ts = tmp.join("tape_burn.ts");
        let (st, cap) = post(&mut e, "/api/tape/capture/whole", json!({
            "tape_id": tid, "workflow_id": wid, "clip_name": "BurnTake",
            "media_input": input.to_string_lossy(), "burn_in_output": burn_ts.to_string_lossy(),
            "burn_in_text": "00:00:10:00", "burn_in_duration_secs": 0.5
        }));
        assert_eq!(st, 200, "{cap}");
        assert_eq!(cap["burn_in_plan"]["applied"], true, "{cap}");
        assert_eq!(cap["burn_in_render"]["applied"], true, "{cap}");
        assert_eq!(cap["burn_in_render"]["output"].as_str().unwrap(), burn_ts.to_string_lossy());
        assert!(burn_ts.is_file() && burn_ts.metadata().unwrap().len() > 0);
        assert_eq!(cap["clip"]["metadata"]["burn_in_enable"], "true");
        assert_eq!(cap["clip"]["metadata"]["burn_in_font_size"], "28");
        // Finish the first take so the workflow channel can start a second whole tape capture.
        let cid1 = cap["channel_id"].as_u64().unwrap();
        assert_eq!(post(&mut e, &format!("/api/channels/{cid1}/stop"), json!({})).0, 200);
        assert_eq!(post(&mut e, &format!("/api/channels/{cid1}/complete"), json!({})).0, 200);
        assert_eq!(post(&mut e, &format!("/api/channels/{cid1}/reset"), json!({})).0, 200);
        // A run without media input keeps a metadata-only burn-in plan.
        let (st, cap_plain) = post(&mut e, "/api/tape/capture/whole", json!({
            "tape_id": tid, "workflow_id": wid, "clip_name": "NoMediaTake"
        }));
        assert_eq!(st, 200, "{cap_plain}");
        assert_eq!(cap_plain["burn_in_plan"]["applied"], false);
        assert_eq!(cap_plain["burn_in_plan"]["reason"], "no media input supplied");
        assert!(cap_plain.get("burn_in_render").is_none());
        assert_eq!(cap_plain["clip"]["metadata"]["burn_in_enable"], "true");
        // Preview carries the metadata plan even with no media input.
        let pcid = cap_plain["channel_id"].as_u64().unwrap();
        let (_, prev) = get(&mut e, &format!("/api/channels/{pcid}/preview?now=100"));
        assert_eq!(prev["burn_in"]["enable"], true);
        assert_eq!(prev["burn_in_plan"]["applied"], false);
    } else {
        assert_eq!(st, 400, "{res}");
        assert_eq!(res["ok"], false);
        assert_eq!(res["skipped"], true);
        assert!(res["error"].as_str().unwrap().contains("burn-in unavailable"), "{res}");
    }

    // Explicit errors independent of font availability.
    let (st, r404) = post(&mut e, "/api/burn-in/render", json!({
        "input": input.to_string_lossy(), "workflow_id": 999
    }));
    assert_eq!(st, 404, "{r404}");
    let (st, rdis) = post(&mut e, "/api/burn-in/render", json!({
        "input": input.to_string_lossy(), "burn_in": {"enable": false}
    }));
    assert_eq!(st, 400, "{rdis}");
    assert_eq!(rdis["skipped"], true);
    assert!(rdis["error"].as_str().unwrap().contains("disabled"));
    let (st, _) = post(&mut e, "/api/burn-in/render", json!({"workflow_id": wid}));
    assert_eq!(st, 400);
    let (st, _) = post(&mut e, "/api/burn-in/render", json!({"input": tmp.join("missing.mp4").to_string_lossy(), "workflow_id": wid}));
    assert_eq!(st, 400);
    assert_eq!(post(&mut e, "/api/burn-in/render", json!({"input": input.to_string_lossy()})).0, 400);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn group_probe_scheduler_runs_concurrently_and_bounds_parallelism() {
    use opencapture_core::http::GroupProbeScheduler;
    use std::time::{Duration, Instant};

    // 4 delayed HTTP peers: serial probing would take ~4*250 ms; concurrent probing ~250 ms.
    let (port, handle) = spawn_delayed_http_mock(250, 4);
    let mut e = CaptureEngine::new();
    for i in 0..4 {
        let (st, g) = post(&mut e, "/api/groups", json!({
            "name": format!("BG {i}"), "address": "127.0.0.1", "port": port,
            "probe_mode": "http", "probe_interval_secs": 5
        }));
        assert_eq!(st, 201, "{g}");
    }
    let mut sched = GroupProbeScheduler::new(4);
    let started = Instant::now();
    let dispatched = sched.dispatch_due(&e, 1_000, 1_500);
    assert_eq!(dispatched.len(), 4, "all due groups dispatched together");
    assert!(started.elapsed() < Duration::from_millis(150), "dispatch must not block on network I/O");
    assert_eq!(sched.in_flight(), 4);
    // In-flight groups are not dispatched twice while probes are running.
    assert!(sched.dispatch_due(&e, 1_000, 1_500).is_empty());
    assert!(e.console.group_probes.is_empty(), "results arrive asynchronously");
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut updated: Vec<u32> = Vec::new();
    while updated.len() < 4 && Instant::now() < deadline {
        updated.extend(sched.drain_results(&mut e));
        if updated.len() < 4 {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let elapsed = started.elapsed();
    assert_eq!(updated.len(), 4, "all four background probes completed");
    assert_eq!(sched.in_flight(), 0);
    assert!(elapsed < Duration::from_millis(750), "probes must overlap: elapsed {elapsed:?}");
    for g in &e.groups {
        let p = e.console.group_probes.get(&g.id).expect("probe cached");
        assert!(p.reachable);
        assert_eq!(p.method, "http");
        assert_eq!(p.mode, "http");
    }
    let last = e.console.group_probes.values().next().unwrap().probed_at_epoch;
    assert!(sched.dispatch_due(&e, last + 4, 1_500).is_empty(), "poll interval not yet elapsed");
    handle.join().unwrap();

    // max_parallel bounds how many workers run at once; remaining due groups follow after drain.
    let (port2, handle2) = spawn_delayed_http_mock(80, 5);
    let mut e2 = CaptureEngine::new();
    for i in 0..5 {
        let (st, g) = post(&mut e2, "/api/groups", json!({
            "name": format!("Bounded {i}"), "address": "127.0.0.1", "port": port2,
            "probe_mode": "http", "probe_interval_secs": 5
        }));
        assert_eq!(st, 201, "{g}");
    }
    let mut s2 = GroupProbeScheduler::new(2);
    let first = s2.dispatch_due(&e2, 1_000, 1_000);
    assert_eq!(first.len(), 2, "bounded to max_parallel");
    assert_eq!(s2.in_flight(), 2);
    assert!(s2.dispatch_due(&e2, 1_000, 1_000).is_empty(), "still at max_parallel");
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut seen = 0usize;
    while seen < 5 && Instant::now() < deadline {
        let u = s2.drain_results(&mut e2);
        if !u.is_empty() {
            seen += u.len();
            if seen < 5 {
                let more = s2.dispatch_due(&e2, 1_000, 1_000);
                assert!(more.len() <= 2);
                assert!(s2.in_flight() <= 2);
            }
        } else {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    assert_eq!(seen, 5, "all bounded batches completed");
    assert_eq!(s2.in_flight(), 0);
    handle2.join().unwrap();
}

#[test]
fn legacy_output_configurations_convert_sync_with_templates() {
    let mut e = CaptureEngine::new();
    let doc = json!({
        "name": "Legacy Flow", "source": "SDI 7", "trigger": "Manual", "actions": ["Capture"],
        "outputs": [
            {"name": "Primary", "kind": "File", "template": "{base}.mp4", "location": "/media/out", "config_name": "Legacy MP4"},
            {"name": "Secondary", "kind": "File", "template": "{base}_proxy.ts", "location": "/media/out", "config_name": "Legacy TS"}
        ],
        "output_configurations": [
            {"name": "Legacy MP4", "container": "mp4", "video_codec": "h264", "audio_codec": "aac"},
            {"name": "Legacy TS", "container": "ts", "video_codec": "mpeg2video", "audio_codec": "mp2"}
        ]
    });
    let (st, created) = post(&mut e, "/api/workflows", doc.clone());
    assert_eq!(st, 201, "{created}");
    let wid = created["id"].as_u64().unwrap();
    assert_eq!(created["workflow"]["output_configurations"].as_array().unwrap().len(), 2);

    // Convert legacy configs to templates, link matching outputs, clear the inline list.
    let (st, conv) = post(&mut e, &format!("/api/output-templates/from-workflow/{wid}"), json!({"clear_legacy": true}));
    assert_eq!(st, 200, "{conv}");
    assert_eq!(conv["ok"], true);
    assert_eq!(conv["created"].as_array().unwrap().len(), 2);
    assert_eq!(conv["existing"].as_array().unwrap().len(), 0);
    assert_eq!(conv["linked_outputs"], json!(["Primary", "Secondary"]));
    assert_eq!(conv["output_configurations_cleared"], true);
    let templates = conv["templates"].as_array().unwrap();
    assert_eq!(templates.len(), 2);
    let mp4 = templates.iter().find(|t| t["name"] == "Legacy MP4").unwrap();
    let ts = templates.iter().find(|t| t["name"] == "Legacy TS").unwrap();
    let mp4_id = mp4["id"].as_u64().unwrap();
    let ts_id = ts["id"].as_u64().unwrap();
    assert_eq!(mp4["container"], "mp4");
    assert_eq!(mp4["video_codec"], "h264");
    assert_eq!(mp4["audio_codec"], "aac");
    assert_eq!(ts["container"], "ts");
    assert_eq!(conv["workflow"]["outputs"][0]["template_id"], mp4_id);
    assert_eq!(conv["workflow"]["outputs"][1]["template_id"], ts_id);
    assert_eq!(conv["workflow"]["output_configurations"], json!([]));
    let (_, wf_after) = get(&mut e, &format!("/api/workflows/{wid}"));
    assert_eq!(wf_after["outputs"][0]["template_id"], mp4_id);
    assert_eq!(wf_after["output_configurations"], json!([]));

    // Editing the template updates what a run preview reports for the linked output (sync).
    let (st, upd) = put(&mut e, &format!("/api/output-templates/{mp4_id}"), json!({
        "video_bitrate": "14M", "resolution": "1280x720", "audio_channels": 4
    }));
    assert_eq!(st, 200, "{upd}");
    let (st, run) = post(&mut e, &format!("/api/workflows/{wid}/run"), json!({"base_name": "LegacyRun"}));
    assert_eq!(st, 200, "{run}");
    let cid = run["channel_id"].as_u64().unwrap();
    let (_, prev) = get(&mut e, &format!("/api/channels/{cid}/preview?now=100"));
    assert_eq!(prev["outputs"]["primary"]["template_id"], mp4_id);
    assert_eq!(prev["outputs"]["primary"]["output_template"]["video_bitrate"], "14M");
    assert_eq!(prev["outputs"]["primary"]["output_template"]["resolution"], "1280x720");
    assert_eq!(prev["outputs"]["primary"]["output_template"]["audio_channels"], 4);
    assert_eq!(prev["outputs"]["secondary"]["template_id"], ts_id);
    assert_eq!(prev["outputs"]["secondary"]["output_template"]["container"], "ts");

    // Converting again with no legacy list is a no-op; existing templates are reused.
    let (st, again) = post(&mut e, &format!("/api/output-templates/from-workflow/{wid}"), json!({}));
    assert_eq!(st, 200, "{again}");
    assert_eq!(again["created"].as_array().unwrap().len(), 0);
    assert_eq!(again["existing"].as_array().unwrap().len(), 0);
    assert_eq!(again["had_legacy_configurations"], false);
    assert_eq!(again["output_configurations_cleared"], false);

    // A second workflow with mixed existing/new legacy configs and clear_legacy=false.
    let doc2 = json!({
        "name": "Legacy Flow Two", "source": "SDI 8", "trigger": "Manual", "actions": ["Capture"],
        "outputs": [{"name": "Primary", "kind": "File", "template": "{base}.mp4", "location": "/media/out2", "config_name": "legacy mp4"}],
        "output_configurations": [
            {"name": "Legacy MP4", "container": "mp4", "video_codec": "h264", "audio_codec": "aac"},
            {"name": "Legacy MOV", "container": "mov", "video_codec": "mpeg2video", "audio_codec": "pcm_s16le"}
        ]
    });
    let (st, wf2) = post(&mut e, "/api/workflows", doc2);
    assert_eq!(st, 201, "{wf2}");
    let wid2 = wf2["id"].as_u64().unwrap();
    let (st, conv2) = post(&mut e, &format!("/api/output-templates/from-workflow/{wid2}"), json!({"clear_legacy": false}));
    assert_eq!(st, 200, "{conv2}");
    assert_eq!(conv2["created"].as_array().unwrap().len(), 1);
    assert_eq!(conv2["created"][0]["name"], "Legacy MOV");
    assert_eq!(conv2["existing"].as_array().unwrap().len(), 1);
    assert_eq!(conv2["existing"][0]["name"], "Legacy MP4");
    assert_eq!(conv2["linked_outputs"], json!(["Primary"]));
    // Matching is case-insensitive, and the legacy list is retained when clear_legacy is false.
    assert_eq!(conv2["workflow"]["outputs"][0]["template_id"], mp4_id);
    assert_eq!(conv2["workflow"]["output_configurations"].as_array().unwrap().len(), 2);
    assert_eq!(conv2["output_configurations_cleared"], false);
    let (st, listed) = get(&mut e, "/api/output-templates");
    assert_eq!(st, 200);
    assert_eq!(listed["count"], 3);

    // Validation and error cases.
    assert_eq!(post(&mut e, "/api/output-templates/from-workflow/999", json!({})).0, 404);
    assert_eq!(post(&mut e, "/api/output-templates/from-workflow/abc", json!({})).0, 400);
    assert_eq!(post(&mut e, &format!("/api/output-templates/from-workflow/{wid2}"), json!({"clear_legacy": "yes"})).0, 400);
    assert_eq!(post(&mut e, &format!("/api/output-templates/from-workflow/{wid2}"), json!([])).0, 400);
}
