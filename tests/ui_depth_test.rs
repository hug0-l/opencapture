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
    assert_eq!(st0["detected"]["gpu"], false);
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
