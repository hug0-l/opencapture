//! Live Store lifecycle (policy, expiry, bounded cleanup, persistence) and persisted trigger
//! CRUD/validation/deterministic evaluation/audit API coverage through `http::route_with_body`.
use opencapture_core::http::{route, route_with_body};
use opencapture_core::workflow::{CaptureEngine, ChannelState, TriggerKind};
use serde_json::{json, Value};

fn post(e: &mut CaptureEngine, path: &str, body: Value) -> (u16, Value) {
    route_with_body(e, "POST", path, &body.to_string())
}

fn put(e: &mut CaptureEngine, path: &str, body: Value) -> (u16, Value) {
    route_with_body(e, "PUT", path, &body.to_string())
}

fn add_channel(e: &mut CaptureEngine, name: &str) -> u32 {
    e.add_channel(name, "SDI 1", TriggerKind::Manual, 0).unwrap()
}

fn reset_waiting(e: &mut CaptureEngine, cid: u32) {
    match e.channel(cid).map(|c| c.state) {
        Some(ChannelState::Pending) => { e.complete_channel(cid).unwrap(); e.reset_channel(cid).unwrap(); }
        Some(ChannelState::Recording) => { e.stop_channel(cid).unwrap(); e.complete_channel(cid).unwrap(); e.reset_channel(cid).unwrap(); }
        Some(ChannelState::Complete) | Some(ChannelState::Failed) | Some(ChannelState::WaitingForTape) => { e.reset_channel(cid).unwrap(); }
        _ => {}
    }
}

/// Create a terminal (Complete) job with a controlled `created_secs`.
fn add_terminal_job(e: &mut CaptureEngine, cid: u32, base: &str, created_secs: u64) -> u64 {
    let jid = e.start_channel_now_named(cid, base).unwrap();
    e.stop_channel(cid).unwrap();
    e.complete_channel(cid).unwrap();
    e.reset_channel(cid).unwrap();
    let job = e.jobs.iter_mut().find(|j| j.id == jid).unwrap();
    assert_eq!(job.state, ChannelState::Complete);
    job.created_secs = created_secs;
    jid
}

fn add_failed_job(e: &mut CaptureEngine, cid: u32, base: &str, created_secs: u64) -> u64 {
    let jid = e.start_channel_now_named(cid, base).unwrap();
    e.fail_channel(cid).unwrap();
    e.reset_channel(cid).unwrap();
    let job = e.jobs.iter_mut().find(|j| j.id == jid).unwrap();
    assert_eq!(job.state, ChannelState::Failed);
    job.created_secs = created_secs;
    jid
}

#[test]
fn store_policy_crud_and_validation() {
    let mut e = CaptureEngine::new();
    let (st, out) = post(&mut e, "/api/stores", json!({
        "name": "Archive", "location": "D:\\Archive", "used_pct": 10,
        "policy": {"job_expiry_hours": 12, "auto_cleanup": false, "cleanup_batch_limit": 5, "purge_policy": "OldestFirst"}
    }));
    assert_eq!(st, 201, "{out}");
    assert_eq!(out["store"]["policy"]["job_expiry_hours"], 12);
    assert_eq!(out["store"]["policy"]["cleanup_batch_limit"], 5);
    assert_eq!(out["store"]["policy"]["purge_policy"], "OldestFirst");
    assert_eq!(out["store"]["effective_expiry_hours"], 12);
    assert_eq!(out["store"]["cleanup"]["total_runs"], 0);
    assert_eq!(out["store"]["terminal_jobs"], 0);

    // invalid policies reject creation atomically
    for bad in [
        json!({"name":"Bad1","location":"D:\\x","policy":{"cleanup_batch_limit":0}}),
        json!({"name":"Bad2","location":"D:\\x","policy":{"cleanup_batch_limit":1001}}),
        json!({"name":"Bad3","location":"D:\\x","policy":{"job_expiry_hours":8761}}),
        json!({"name":"Bad4","location":"D:\\x","policy":{"purge_policy":"Newest"}}),
        json!({"name":"Bad5","location":"D:\\x","policy":{"auto_cleanup":"yes"}}),
        json!({"name":"Bad6","location":"D:\\x","policy":{"bogus":1}}),
    ] {
        let (st, out) = post(&mut e, "/api/stores", bad.clone());
        assert_eq!(st, 400, "{bad} -> {out}");
        assert!(e.store(bad["name"].as_str().unwrap()).is_none());
    }

    // PUT partial update: policy + enabled + location (name immutable)
    let (st, out) = put(&mut e, "/api/stores/Archive", json!({
        "enabled": false, "policy": {"auto_cleanup": true}
    }));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["store"]["enabled"], false);
    assert_eq!(out["store"]["policy"]["auto_cleanup"], true);
    assert_eq!(out["store"]["policy"]["job_expiry_hours"], 12, "untouched policy fields kept");
    assert_eq!(out["store"]["policy"]["cleanup_batch_limit"], 5);
    // invalid update leaves the store unchanged
    for bad in [
        json!({"name": "Renamed"}),
        json!({}),
        json!({"bogus": 1}),
        json!({"policy": {"purge_policy": "Bogus"}}),
        json!({"policy": {"cleanup_batch_limit": 0}}),
        json!({"alias": "\\\\srv\\alias"}),
        json!({"location": "D:\\Other", "policy": {"cleanup_batch_limit": 0}}),
    ] {
        let (st, out) = put(&mut e, "/api/stores/Archive", bad.clone());
        assert_eq!(st, 400, "{bad} -> {out}");
    }
    let (_, detail) = route(&mut e, "GET", "/api/stores/Archive");
    assert_eq!(detail["store"]["location"], "D:\\Archive");
    assert_eq!(detail["store"]["enabled"], false);
    assert_eq!(detail["expiry"]["effective_expiry_hours"], 12);
    assert_eq!(detail["limits"]["max_cleanup_batch_limit"], 1000);
    // global job expiry is inherited when policy override is null
    let (st, _) = put(&mut e, "/api/stores/Archive", json!({"policy": {"job_expiry_hours": null}}));
    assert_eq!(st, 200);
    let (st, _) = post(&mut e, "/api/settings", json!({"job_expiry_hours": 6}));
    assert_eq!(st, 200);
    let (_, detail) = route(&mut e, "GET", "/api/stores/Archive");
    assert_eq!(detail["expiry"]["effective_expiry_hours"], 6);
    assert_eq!(detail["expiry"]["global_job_expiry_hours"], 6);
    assert_eq!(detail["expiry"]["policy_job_expiry_hours"], Value::Null);

    let (st, list) = route(&mut e, "GET", "/api/stores");
    assert_eq!(st, 200);
    assert_eq!(list["stores"][0]["name"], "Archive");
    assert_eq!(list["stores"][0]["policy"]["job_expiry_hours"], Value::Null);
    assert_eq!(list["stores"][0]["effective_expiry_hours"], 6);
    assert_eq!(list["limits"]["max_store_expiry_hours"], 8760);
    assert_eq!(list["defaults"]["cleanup"]["cleanup_batch_limit"], 100);

    assert_eq!(route(&mut e, "GET", "/api/stores/Missing").0, 404);
    assert_eq!(put(&mut e, "/api/stores/Missing", json!({"enabled": false})).0, 404);
    assert_eq!(route(&mut e, "GET", "/api/stores/Archive/status").0, 200);
    assert_eq!(route(&mut e, "GET", "/api/stores/Archive/cleanup").0, 200);
    assert_eq!(route(&mut e, "GET", "/api/stores/Missing/status").0, 404);
    assert_eq!(route(&mut e, "GET", "/api/stores/Missing/cleanup").0, 404);
}

#[test]
fn store_expiry_cleanup_is_bounded_ordered_and_persisted() {
    let mut e = CaptureEngine::new();
    let cid = add_channel(&mut e, "Cleanup Ch");
    let now = opencapture_core::workflow::job_created_secs();
    let hour = 3_600u64;
    // terminal jobs (ordered creation time is deliberate: ids are returned in purge order)
    let old_expired = add_terminal_job(&mut e, cid, "old_expired", now - 30 * hour); // 1
    let old_ok = add_terminal_job(&mut e, cid, "old_ok", now - 10 * hour);           // 2
    let recent = add_terminal_job(&mut e, cid, "recent", now - 1 * hour);            // 3
    let failed_expired = add_failed_job(&mut e, cid, "failed_expired", now - 26 * hour); // 4
    let unknown = add_terminal_job(&mut e, cid, "unknown_time", 0);                   // 5 ineligible
    // a non-terminal job must never be purged
    let active_cid = add_channel(&mut e, "Active Ch");
    let active = e.start_channel_now_named(active_cid, "active").unwrap();
    assert_eq!(e.job(active).unwrap().state, ChannelState::Recording);

    let (st, out) = post(&mut e, "/api/stores", json!({
        "name": "Tiered", "location": "D:\\Tiered", "used_pct": 99,
        "policy": {"job_expiry_hours": 24, "cleanup_batch_limit": 2, "purge_policy": "OldestFirst"}
    }));
    assert_eq!(st, 201, "{out}");
    assert_eq!(out["store"]["disk_state"], "Critical");
    let (_, detail) = route(&mut e, "GET", "/api/stores/Tiered");
    assert_eq!(detail["store"]["terminal_jobs"], 5);
    assert_eq!(detail["store"]["expired_terminal_jobs"], 2);
    // preview honours batch limit and ordering: expired oldest-first
    let ids: Vec<u64> = detail["cleanup_preview"]["eligible"].as_array().unwrap()
        .iter().map(|v| v["job_id"].as_u64().unwrap()).collect();
    assert_eq!(ids, vec![old_expired, failed_expired]);
    assert_eq!(detail["cleanup_preview"]["expired_count"], 2);
    assert_eq!(detail["cleanup_preview"]["pressure_count"], 0);

    // invalid cleanup requests rejected without mutation
    for bad in [
        json!({"batch_limit": 0}),
        json!({"batch_limit": 1001}),
        json!({"batch_limit": "5"}),
        json!({"purge_policy": "Newest"}),
        json!({"job_expiry_hours": 9000}),
        json!({"dry_run": "yes"}),
        json!({"unknown": 1}),
        json!([]),
    ] {
        let (st, out) = post(&mut e, "/api/stores/Tiered/cleanup", bad.clone());
        assert_eq!(st, 400, "{bad} -> {out}");
    }
    assert_eq!(e.jobs.len(), 6);

    // dry run computes the bounded selection without removing jobs or recording history
    let (st, dry) = post(&mut e, "/api/stores/Tiered/cleanup", json!({"dry_run": true, "now_secs": now}));
    assert_eq!(st, 200, "{dry}");
    assert_eq!(dry["dry_run"], true);
    assert_eq!(dry["purged"], 0);
    assert_eq!(dry["job_ids"], json!([old_expired, failed_expired]));
    assert_eq!(dry["expired_candidates"], 2);
    assert_eq!(dry["pressure_candidates"], 0);
    assert_eq!(dry["recorded"], false);
    assert_eq!(dry["stats"]["total_runs"], 0);
    assert_eq!(e.jobs.len(), 6);

    // real cleanup: expired jobs first (oldest first), then oldest remaining terminal jobs
    // because disk_state is Critical and purge policy is OldestFirst, bounded to 2
    let (st, run1) = post(&mut e, "/api/stores/Tiered/cleanup", json!({"now_secs": now}));
    assert_eq!(st, 200, "{run1}");
    assert_eq!(run1["purged"], 2);
    assert_eq!(run1["expired_purged"], 2);
    assert_eq!(run1["pressure_purged"], 0);
    assert_eq!(run1["job_ids"], json!([old_expired, failed_expired]));
    assert_eq!(run1["recorded"], true);
    assert_eq!(run1["stats"]["total_runs"], 1);
    assert_eq!(run1["stats"]["total_purged"], 2);
    assert_eq!(run1["stats"]["last_cleanup_secs"], now);
    assert_eq!(run1["stats"]["history"][0]["mode"], "manual");
    assert_eq!(run1["remaining_terminal"], 3);
    assert!(e.job(old_expired).is_none() && e.job(failed_expired).is_none());
    assert!(e.job(unknown).is_some() && e.job(active).is_some());

    // second run now picks pressure candidates (oldest non-expired terminal jobs)
    let (st, run2) = post(&mut e, "/api/stores/Tiered/cleanup", json!({"now_secs": now}));
    assert_eq!(st, 200, "{run2}");
    assert_eq!(run2["purged"], 2);
    assert_eq!(run2["expired_purged"], 0);
    assert_eq!(run2["pressure_purged"], 2);
    assert_eq!(run2["job_ids"], json!([old_ok, recent]));
    assert_eq!(run2["stats"]["total_runs"], 2);
    assert_eq!(run2["stats"]["total_purged"], 4);
    assert_eq!(run2["stats"]["history"].as_array().unwrap().len(), 2);
    assert_eq!(run2["stats"]["history"][0]["pressure_purged"], 2);
    assert_eq!(run2["stats"]["history"][1]["expired_purged"], 2);
    assert_eq!(run2["remaining_terminal"], 1, "unknown creation time stays");
    assert!(e.job(old_ok).is_none() && e.job(recent).is_none());

    // third run: only unknown-created terminal remains -> nothing selected
    let (st, run3) = post(&mut e, "/api/stores/Tiered/cleanup", json!({"now_secs": now}));
    assert_eq!(st, 200);
    assert_eq!(run3["purged"], 0);
    assert_eq!(run3["job_ids"], json!([]));
    assert_eq!(run3["stats"]["total_runs"], 3, "manual runs are recorded even when empty");
    assert!(e.job(unknown).is_some());

    // ExpiredOnly policy never pressure-purges even when Critical
    let (st, _) = put(&mut e, "/api/stores/Tiered", json!({"policy": {"purge_policy": "ExpiredOnly"}}));
    assert_eq!(st, 200);
    let jid_still = add_terminal_job(&mut e, cid, "still_here", now - 2 * hour);
    let (st, run4) = post(&mut e, "/api/stores/Tiered/cleanup", json!({"now_secs": now}));
    assert_eq!(st, 200);
    assert_eq!(run4["purged"], 0);
    assert!(e.job(jid_still).is_some());

    // per-request overrides: batch_limit / expiry / purge policy are honoured and bounded
    let jid_exp = add_terminal_job(&mut e, cid, "after_override", now - 50 * hour);
    let (st, ov) = post(&mut e, "/api/stores/Tiered/cleanup", json!({
        "dry_run": true, "now_secs": now, "purge_policy": "OldestFirst", "batch_limit": 1
    }));
    assert_eq!(st, 200, "{ov}");
    assert_eq!(ov["job_ids"], json!([jid_exp]));
    let (st, ov2) = post(&mut e, "/api/stores/Tiered/cleanup", json!({
        "dry_run": true, "now_secs": now, "job_expiry_hours": 0
    }));
    assert_eq!(st, 200);
    assert_eq!(ov2["job_ids"], json!([]));

    // explicit per-store expiry override 0 disables expiry; inherits global when null
    let (st, _) = put(&mut e, "/api/stores/Tiered", json!({"policy": {"job_expiry_hours": 0, "purge_policy": "OldestFirst"}}));
    assert_eq!(st, 200);
    let (st, off) = post(&mut e, "/api/stores/Tiered/cleanup", json!({"dry_run": true, "now_secs": now}));
    assert_eq!(st, 200);
    assert_eq!(off["effective_expiry_hours"], 0);
    assert_eq!(off["job_ids"], json!([jid_exp, jid_still]), "OldestFirst critical pressure only");
    assert_eq!(off["expired_candidates"], 0);

    // persistence: snapshot round-trip keeps stores, usage, policy and cleanup stats/history
    let snap = e.snapshot_state();
    let mut restored = CaptureEngine::new();
    restored.restore_state(&snap).expect("restore snapshot");
    let restored_snap = restored.snapshot_state();
    assert_eq!(restored_snap["stores"][0]["name"], "Tiered");
    assert_eq!(restored_snap["stores"][0]["used_pct"], 99.0);
    assert_eq!(restored_snap["stores"][0]["policy"]["cleanup_batch_limit"], 2);
    assert_eq!(restored_snap["store_cleanup"]["Tiered"]["total_runs"], 4);
    assert_eq!(restored_snap["store_cleanup"]["Tiered"]["history"].as_array().unwrap().len(), 4);
    let (st, list) = route(&mut restored, "GET", "/api/stores");
    assert_eq!(st, 200);
    assert_eq!(list["stores"][0]["name"], "Tiered");
    assert_eq!(list["stores"][0]["policy"]["job_expiry_hours"], 0);
    assert_eq!(list["stores"][0]["cleanup"]["total_runs"], 4);
    // restored engine continues the same bounded cleanup and history
    let (st, more) = post(&mut restored, "/api/stores/Tiered/cleanup", json!({"now_secs": now, "batch_limit": 1}));
    assert_eq!(st, 200, "{more}");
    assert_eq!(more["job_ids"], json!([jid_exp]));
    assert_eq!(more["stats"]["total_runs"], 5);
    assert_eq!(more["stats"]["history"][0]["purged"], 1);
    assert!(more["stats"]["history"][1]["purged"].as_u64() == Some(0));

    // malformed store snapshots fail atomically
    let mut bad_snap = restored.snapshot_state();
    bad_snap["stores"][0]["policy"]["cleanup_batch_limit"] = json!(0);
    let before = restored.snapshot_state();
    assert!(restored.restore_state(&bad_snap).is_err());
    assert_eq!(restored.snapshot_state(), before);

    // deleting the store removes usage/policy/cleanup state
    assert_eq!(route(&mut restored, "DELETE", "/api/stores/Tiered").0, 200);
    assert_eq!(route(&mut restored, "GET", "/api/stores/Tiered").0, 404);
    assert!(restored.store_cleanup.get("Tiered").is_none());
}

#[test]
fn store_auto_cleanup_via_endpoint_and_schedule_tick() {
    let mut e = CaptureEngine::new();
    let cid = add_channel(&mut e, "Auto Ch");
    let now = opencapture_core::workflow::job_created_secs();
    let hour = 3_600u64;
    let expired_a = add_terminal_job(&mut e, cid, "expired_a", now - 30 * hour);
    let expired_b = add_terminal_job(&mut e, cid, "expired_b", now - 25 * hour);
    let not_expired = add_terminal_job(&mut e, cid, "not_expired", now - 2 * hour);
    // store 1: auto_cleanup disabled
    assert_eq!(post(&mut e, "/api/stores", json!({
        "name": "ManualOnly", "location": "D:\\M1", "policy": {"job_expiry_hours": 24, "cleanup_batch_limit": 1}
    })).0, 201);
    // store 2: auto_cleanup enabled, expiry disabled; under Warning no pressure purge
    assert_eq!(post(&mut e, "/api/stores", json!({
        "name": "AutoWarn", "location": "D:\\M2", "used_pct": 92,
        "policy": {"job_expiry_hours": 0, "auto_cleanup": true, "cleanup_batch_limit": 10, "purge_policy": "OldestFirst"}
    })).0, 201);
    // store 3: auto_cleanup enabled, expiry 24h, batch limit 1 -> purges one expired job per tick
    assert_eq!(post(&mut e, "/api/stores", json!({
        "name": "AutoExpire", "location": "D:\\M3", "used_pct": 10,
        "policy": {"job_expiry_hours": 24, "auto_cleanup": true, "cleanup_batch_limit": 1, "purge_policy": "ExpiredOnly"}
    })).0, 201);

    // endpoint auto pass: only AutoExpire purges (one bounded expired job)
    let (st, out) = post(&mut e, "/api/stores/cleanup", json!({"now_secs": now}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["stores_cleaned"], 1);
    assert_eq!(out["purged"], 1);
    assert_eq!(out["runs"][0]["name"], "AutoExpire");
    assert_eq!(out["runs"][0]["mode"], "auto");
    assert_eq!(out["runs"][0]["job_ids"], json!([expired_a]));
    assert!(e.job(expired_a).is_none() && e.job(expired_b).is_some());
    let (_, auto_stats) = route(&mut e, "GET", "/api/stores/AutoExpire/cleanup");
    assert_eq!(auto_stats["stats"]["total_runs"], 1);
    assert_eq!(auto_stats["stats"]["total_purged"], 1);

    // second pass purges the second expired job (batch limit 1)
    let (st, out2) = post(&mut e, "/api/stores/cleanup", json!({"now_secs": now}));
    assert_eq!(st, 200, "{out2}");
    assert_eq!(out2["purged"], 1);
    assert_eq!(out2["runs"][0]["job_ids"], json!([expired_b]));
    assert!(e.job(expired_b).is_none());
    // third pass purges nothing: Warning store does not pressure-purge; manual store ignored;
    // empty auto runs are not recorded in cleanup history
    let (st, out3) = post(&mut e, "/api/stores/cleanup", json!({"now_secs": now}));
    assert_eq!(st, 200, "{out3}");
    assert_eq!(out3["purged"], 0);
    assert_eq!(out3["stores_cleaned"], 0);
    assert!(e.job(not_expired).is_some(), "AutoWarn at 92% is Warning, not Critical");
    let (_, auto_stats) = route(&mut e, "GET", "/api/stores/AutoExpire/cleanup");
    assert_eq!(auto_stats["stats"]["total_runs"], 2, "empty auto runs are not recorded");

    // scheduler tick triggers the auto cleanup pass for a due expired job
    let expired_c = add_terminal_job(&mut e, cid, "expired_c", now - 40 * hour);
    let (st, tick) = post(&mut e, "/api/schedule/tick", json!({"now_secs": now}));
    assert_eq!(st, 200, "{tick}");
    assert_eq!(tick["store_cleanup"][0]["name"], "AutoExpire");
    assert_eq!(tick["store_cleanup"][0]["job_ids"], json!([expired_c]));
    assert_eq!(tick["store_cleanup"][0]["mode"], "auto");
    assert!(e.job(expired_c).is_none(), "expired job purged by the scheduler tick");
    let (_, auto_stats) = route(&mut e, "GET", "/api/stores/AutoExpire/cleanup");
    assert_eq!(auto_stats["stats"]["total_runs"], 3);
}

#[test]
fn triggers_crud_validation_and_persistence() {
    let mut e = CaptureEngine::new();
    let cid = add_channel(&mut e, "Trig Ch");
    let (st, list) = route(&mut e, "GET", "/api/triggers");
    assert_eq!(st, 200);
    assert_eq!(list["count"], 0);
    assert_eq!(list["defaults"]["limits"]["max_triggers"], 256);
    assert_eq!(list["defaults"]["WebService"]["reserved_ports"], json!([8083, 8084, 8089, 8090, 15000, 18000]));
    assert_eq!(list["defaults"]["RecurringSegment"]["segment_minutes_min"], 5);
    assert_eq!(list["defaults"]["CalDav"]["queue_window_hours"], 1);

    // creation defaults per kind
    let (st, out) = post(&mut e, "/api/triggers", json!({"name": "Manual 1", "kind": "Manual", "channel_id": cid}));
    assert_eq!(st, 201, "{out}");
    assert_eq!(out["id"], 1);
    assert_eq!(out["trigger"]["kind"], "Manual");
    assert_eq!(out["trigger"]["config"], json!({}));
    assert_eq!(out["trigger"]["enabled"], true);
    assert_eq!(out["trigger"]["channel_name"], "Trig Ch");
    let (st, out) = post(&mut e, "/api/triggers", json!({"name": "DAI 1", "kind": "DAI", "channel_id": cid}));
    assert_eq!(st, 201, "{out}");
    assert_eq!(out["trigger"]["rules_count"], 2);
    assert_eq!(out["trigger"]["runtime"], json!({"recording": false, "armed_event_id": null}));
    let (st, rec) = post(&mut e, "/api/triggers", json!({
        "name": "Rec 1", "kind": "RecurringSegment", "channel_id": cid,
        "config": {"segment_minutes": 30, "next_due_secs": 5000}
    }));
    assert_eq!(st, 201, "{rec}");
    assert_eq!(rec["trigger"]["config"]["segment_minutes"], 30);
    assert_eq!(rec["trigger"]["runtime"]["segment_seconds"], 1800);
    assert_eq!(rec["trigger"]["runtime"]["next_due_secs"], 5000);
    let (st, cal) = post(&mut e, "/api/triggers", json!({
        "name": "Cal 1", "kind": "CalDav", "channel_id": cid,
        "config": {"calendar_url": "https://calendar.example/dav", "duration_minutes": 45}
    }));
    assert_eq!(st, 201, "{cal}");
    let (st, ws) = post(&mut e, "/api/triggers", json!({
        "name": "WS 1", "kind": "WebService", "channel_id": cid, "config": {"port": 17001}
    }));
    assert_eq!(st, 201, "{ws}");
    assert_eq!(ws["trigger"]["config"]["port"], 17001);

    // validation errors: bad fields, bad kinds, nonexistent channel, bounds, reserved ports
    for bad in [
        json!({"name": "X", "kind": "Cron", "channel_id": cid}),
        json!({"kind": "Manual", "channel_id": cid}),
        json!({"name": "bad/name", "kind": "Manual", "channel_id": cid}),
        json!({"name": "", "kind": "Manual", "channel_id": cid}),
        json!({"name": "X", "kind": "Manual"}),
        json!({"name": "X", "kind": "Manual", "channel_id": 999}),
        json!({"name": "X", "kind": "Manual", "channel_id": 0}),
        json!({"name": "X", "kind": "Manual", "channel_id": cid, "enabled": "yes"}),
        json!({"name": "X", "kind": "Manual", "channel_id": cid, "extra": 1}),
        json!({"name": "X", "kind": "Manual", "channel_id": cid, "config": {"x": 1}}),
        json!({"name": "X", "kind": "RecurringSegment", "channel_id": cid, "config": {"segment_minutes": 4}}),
        json!({"name": "X", "kind": "RecurringSegment", "channel_id": cid, "config": {"segment_minutes": 481}}),
        json!({"name": "X", "kind": "RecurringSegment", "channel_id": cid, "config": {"segment_minutes": "30"}}),
        json!({"name": "X", "kind": "RecurringSegment", "channel_id": cid, "config": {"next_due_secs": -1}}),
        json!({"name": "X", "kind": "DAI", "channel_id": cid, "config": {"rules_xml": "<other/>"}}),
        json!({"name": "X", "kind": "CalDav", "channel_id": cid}),
        json!({"name": "X", "kind": "CalDav", "channel_id": cid, "config": {"calendar_url": "ftp://cal"}}),
        json!({"name": "X", "kind": "CalDav", "channel_id": cid, "config": {"calendar_url": "https://cal", "duration_minutes": 14}}),
        json!({"name": "X", "kind": "CalDav", "channel_id": cid, "config": {"calendar_url": "https://cal", "duration_minutes": 541}}),
        json!({"name": "X", "kind": "WebService", "channel_id": cid, "config": {"port": 8090}}),
        json!({"name": "X", "kind": "WebService", "channel_id": cid, "config": {"port": 0}}),
        json!({"name": "X", "kind": "WebService", "channel_id": cid, "config": {"port": 70000}}),
        json!([]),
        json!("text"),
    ] {
        let (st, out) = post(&mut e, "/api/triggers", bad.clone());
        assert_eq!(st, 400, "{bad} -> {out}");
        assert!(out["error"].is_string());
    }
    assert_eq!(route_with_body(&mut e, "POST", "/api/triggers", "").0, 400);
    // conflicts -> 409
    assert_eq!(post(&mut e, "/api/triggers", json!({"name": "Manual 1", "kind": "Manual", "channel_id": cid})).0, 409);
    let (st, out) = post(&mut e, "/api/triggers", json!({"name": "WS Dup", "kind": "WebService", "channel_id": cid, "config": {"port": 17001}}));
    assert_eq!(st, 409, "{out}");
    assert!(out["error"].as_str().unwrap().contains("17001"));
    assert_eq!(route(&mut e, "GET", "/api/triggers").1["count"], 5);

    // GET one / bad id / unknown id
    let (st, one) = route(&mut e, "GET", "/api/triggers/2");
    assert_eq!(st, 200);
    assert_eq!(one["trigger"]["name"], "DAI 1");
    assert_eq!(route(&mut e, "GET", "/api/triggers/abc").0, 400);
    assert_eq!(route(&mut e, "GET", "/api/triggers/999").0, 404);

    // PUT partial edit preserves other fields; invalid edit is atomic
    let (st, edited) = put(&mut e, "/api/triggers/3", json!({"config": {"segment_minutes": 45}, "enabled": false}));
    assert_eq!(st, 200, "{edited}");
    assert_eq!(edited["trigger"]["enabled"], false);
    assert_eq!(edited["trigger"]["config"]["segment_minutes"], 45);
    assert_eq!(edited["trigger"]["name"], "Rec 1");
    let before = route(&mut e, "GET", "/api/triggers/3").1;
    for bad in [
        json!({}),
        json!({"bogus": 1}),
        json!({"config": {"segment_minutes": 1}}),
        json!({"name": "bad:name"}),
        json!({"channel_id": 999}),
        json!({"channel_id": 0}),
        json!({"name": "Manual 1"}),
        json!({"kind": "CalDav"}),
        json!({"kind": "WebService", "config": {"port": 17001}}),
        json!({"kind": "WebService", "config": {"port": 8083}}),
    ] {
        let (st, out) = put(&mut e, "/api/triggers/3", bad.clone());
        assert!(st == 400 || st == 409, "{bad} -> {st} {out}");
    }
    assert_eq!(route(&mut e, "GET", "/api/triggers/3").1, before, "failed edits leave trigger untouched");
    assert_eq!(put(&mut e, "/api/triggers/999", json!({"enabled": false})).0, 404);
    assert_eq!(put(&mut e, "/api/triggers/abc", json!({"enabled": false})).0, 400);
    // kind change with complete config works
    let (st, changed) = put(&mut e, "/api/triggers/1", json!({"kind": "CalDav", "config": {"calendar_url": "http://cal.local/dav"}}));
    assert_eq!(st, 200, "{changed}");
    assert_eq!(changed["trigger"]["kind"], "CalDav");
    assert_eq!(changed["trigger"]["config"]["duration_minutes"], 30);

    // enable / disable endpoints
    let (st, en) = post(&mut e, "/api/triggers/3/enable", json!({}));
    assert_eq!(st, 200, "{en}");
    assert_eq!(en["trigger"]["enabled"], true);
    let (st, dis) = post(&mut e, "/api/triggers/3/disable", json!({}));
    assert_eq!(st, 200, "{dis}");
    assert_eq!(dis["trigger"]["enabled"], false);
    assert_eq!(post(&mut e, "/api/triggers/999/disable", json!({})).0, 404);
    assert_eq!(post(&mut e, "/api/triggers/abc/enable", json!({})).0, 400);
    let (st, _) = post(&mut e, "/api/triggers/3/enable", json!({}));
    assert_eq!(st, 200);

    // evaluation updates metrics + audit; persistence keeps triggers, metrics, audit and ids
    let (st, eval) = post(&mut e, "/api/triggers/2/test", json!({"segmentation_type_id": 16, "event_id": 42, "now_secs": 100}));
    assert_eq!(st, 200, "{eval}");
    assert_eq!(eval["matched"], true);
    let (st, dis_eval) = post(&mut e, "/api/triggers/3/test", json!({"now_secs": 100}));
    assert_eq!(st, 200, "{dis_eval}");
    assert_eq!(dis_eval["outcome"], "not_due");
    let (st, metrics) = route(&mut e, "GET", "/api/triggers/metrics");
    assert_eq!(st, 200);
    assert_eq!(metrics["summary"]["total"], 5);
    assert_eq!(metrics["summary"]["enabled"], 5);
    assert_eq!(metrics["summary"]["evaluations"], 2);
    assert_eq!(metrics["summary"]["matches"], 1);

    let snap = e.snapshot_state();
    assert_eq!(snap["triggers"].as_array().unwrap().len(), 5);
    let mut restored = CaptureEngine::new();
    restored.restore_state(&snap).expect("restore triggers snapshot");
    assert_eq!(restored.snapshot_state(), snap, "trigger snapshot round-trip is stable");
    let (_, list2) = route(&mut restored, "GET", "/api/triggers");
    assert_eq!(list2["count"], 5);
    assert_eq!(list2["summary"]["evaluations"], 2);
    let (_, one2) = route(&mut restored, "GET", "/api/triggers/2");
    assert_eq!(one2["trigger"]["metrics"]["evaluations"], 1);
    assert_eq!(one2["trigger"]["audit"][0]["outcome"], "matched");
    // next allocated id continues after restored ids
    let (st, out) = post(&mut restored, "/api/triggers", json!({"name": "Manual 2", "kind": "Manual", "channel_id": cid}));
    assert_eq!(st, 201, "{out}");
    assert_eq!(out["id"], 6);
    // malformed trigger snapshot rejected atomically (duplicate name / invalid config / unknown channel)
    for mutate in [
        Box::new(|s: &mut Value| { s["triggers"][1]["name"] = json!("Manual 1"); }) as Box<dyn Fn(&mut Value)>,
        Box::new(|s: &mut Value| { s["triggers"][0]["config"]["port"] = json!(8089); }),
        Box::new(|s: &mut Value| { s["triggers"][0]["channel_id"] = json!(999); }),
        Box::new(|s: &mut Value| { s["triggers"][2]["config"]["segment_minutes"] = json!(1); }),
        Box::new(|s: &mut Value| { s["stores"] = json!("bad"); }),
    ] {
        let mut bad_snap = restored.snapshot_state();
        mutate(&mut bad_snap);
        let before = restored.snapshot_state();
        assert!(restored.restore_state(&bad_snap).is_err());
        assert_eq!(restored.snapshot_state(), before);
    }

    // DELETE
    let (st, del) = route(&mut restored, "DELETE", "/api/triggers/5");
    assert_eq!(st, 200);
    assert_eq!(del["deleted"], 5);
    assert_eq!(route(&mut restored, "DELETE", "/api/triggers/5").0, 404);
    assert_eq!(route(&mut restored, "GET", "/api/triggers/5").0, 404);
    // name and port freed after deletion
    let (st, out) = post(&mut restored, "/api/triggers", json!({"name": "WS 1", "kind": "WebService", "channel_id": cid, "config": {"port": 17001}}));
    assert_eq!(st, 201, "{out}");
}

#[test]
fn trigger_evaluation_is_real_and_deterministic() {
    let mut e = CaptureEngine::new();
    let cid = add_channel(&mut e, "Eval Ch");

    // ---- Manual ----
    let (_, m) = post(&mut e, "/api/triggers", json!({"name": "M", "kind": "Manual", "channel_id": cid}));
    let mid = m["id"].as_u64().unwrap();
    let (st, out) = post(&mut e, &format!("/api/triggers/{mid}/test"), json!({"action": "start", "base_name": "dry_job"}));
    assert_eq!(st, 200, "{out}");
    assert_eq!((out["matched"].as_bool(), out["applied"].as_bool()), (Some(true), Some(false)));
    assert_eq!(out["outcome"], "matched");
    assert_eq!(out["dry_run"], true);
    assert_eq!(e.channel(cid as u32).unwrap().state, ChannelState::Waiting);
    assert!(e.jobs.is_empty());
    // apply really starts the channel/job
    let (st, out) = post(&mut e, &format!("/api/triggers/{mid}/test"), json!({"action": "start", "base_name": "real_job", "apply": true}));
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["applied"], true);
    assert_eq!(out["outcome"], "applied");
    assert_eq!(out["action"], "Start");
    assert_eq!(out["channel_state"], "Recording");
    let jid = out["job"].as_u64().unwrap();
    assert_eq!(e.job(jid).unwrap().base_name, "real_job");
    assert_eq!(e.job(jid).unwrap().state, ChannelState::Recording);
    // dry-run stop while recording
    let (_, out) = post(&mut e, &format!("/api/triggers/{mid}/test"), json!({"action": "stop"}));
    assert_eq!(out["matched"], true);
    assert_eq!(out["applied"], false);
    assert_eq!(e.channel(cid as u32).unwrap().state, ChannelState::Recording);
    // apply stop
    let (_, out) = post(&mut e, &format!("/api/triggers/{mid}/test"), json!({"action": "stop", "apply": true}));
    assert_eq!(out["applied"], true);
    assert_eq!(e.channel(cid as u32).unwrap().state, ChannelState::Pending);
    // bad input -> 400, not recorded as evaluation
    for bad in [json!({"action": "pause"}), json!({}), json!({"action": "start", "base_name": "bad/name"}), json!([])] {
        let (st, out) = post(&mut e, &format!("/api/triggers/{mid}/test"), bad.clone());
        assert_eq!(st, 400, "{bad} -> {out}");
    }
    let (_, one) = route(&mut e, "GET", &format!("/api/triggers/{mid}"));
    assert_eq!(one["trigger"]["metrics"]["evaluations"], 4);
    assert_eq!(one["trigger"]["metrics"]["applied"], 2);
    // reset channel to Waiting
    reset_waiting(&mut e, cid);

    // ---- DAI default rules (Start 16 @ event 42, Stop 17 @ same event) ----
    let (_, d) = post(&mut e, "/api/triggers", json!({"name": "D", "kind": "DAI", "channel_id": cid}));
    let did = d["id"].as_u64().unwrap();
    // Stop without Start -> no_match
    let (_, out) = post(&mut e, &format!("/api/triggers/{did}/test"), json!({"segmentation_type_id": 17, "event_id": 42}));
    assert_eq!(out["matched"], false);
    assert_eq!(out["outcome"], "no_match");
    // unknown marker -> no_match
    let (_, out) = post(&mut e, &format!("/api/triggers/{did}/test"), json!({"segmentation_type_id": 99, "event_id": 42}));
    assert_eq!(out["outcome"], "no_match");
    // dry-run Start matches without arming runtime or starting channel
    let (_, out) = post(&mut e, &format!("/api/triggers/{did}/test"), json!({"segmentation_type_id": 16, "event_id": 42}));
    assert_eq!(out["matched"], true);
    assert_eq!(out["action"], "Start");
    assert_eq!(out["applied"], false);
    assert_eq!(out["detail"]["recording"], true);
    assert_eq!(out["detail"]["armed_event_id"], 42);
    assert_eq!(e.channel(cid as u32).unwrap().state, ChannelState::Waiting);
    // apply Start -> Recording
    let (_, out) = post(&mut e, &format!("/api/triggers/{did}/test"), json!({"segmentation_type_id": 16, "event_id": 42, "apply": true}));
    assert_eq!(out["applied"], true);
    assert_eq!(out["action"], "Start");
    assert_eq!(e.channel(cid as u32).unwrap().state, ChannelState::Recording);
    let (_, one) = route(&mut e, "GET", &format!("/api/triggers/{did}"));
    assert_eq!(one["trigger"]["runtime"]["recording"], true);
    assert_eq!(one["trigger"]["runtime"]["armed_event_id"], 42);
    // duplicate Start while recording -> no_match
    let (_, out) = post(&mut e, &format!("/api/triggers/{did}/test"), json!({"segmentation_type_id": 16, "event_id": 43, "apply": true}));
    assert_eq!(out["matched"], false);
    // Stop with the wrong event id -> no_match
    let (_, out) = post(&mut e, &format!("/api/triggers/{did}/test"), json!({"segmentation_type_id": 17, "event_id": 43, "apply": true}));
    assert_eq!(out["matched"], false);
    assert_eq!(e.channel(cid as u32).unwrap().state, ChannelState::Recording);
    // Stop with the armed event id applies and returns the channel to Pending
    let (_, out) = post(&mut e, &format!("/api/triggers/{did}/test"), json!({"segmentation_type_id": 17, "event_id": 42, "apply": true}));
    assert_eq!(out["matched"], true);
    assert_eq!(out["action"], "Stop");
    assert_eq!(out["applied"], true);
    assert_eq!(e.channel(cid as u32).unwrap().state, ChannelState::Pending);
    let (_, one) = route(&mut e, "GET", &format!("/api/triggers/{did}"));
    assert_eq!(one["trigger"]["runtime"], json!({"recording": false, "armed_event_id": null}));
    // custom rules XML replaces default; invalid markers -> 400
    let custom = "<triggers><rule><description>S</description><captureaction>Start</captureaction><segmentation_type_id>30</segmentation_type_id></rule></triggers>";
    let (st, _) = put(&mut e, &format!("/api/triggers/{did}"), json!({"config": {"rules_xml": custom}}));
    assert_eq!(st, 200);
    let (_, out) = post(&mut e, &format!("/api/triggers/{did}/test"), json!({"segmentation_type_id": 30, "event_id": 1}));
    assert_eq!(out["matched"], true);
    assert_eq!(out["action"], "Start");
    for bad in [json!({"event_id": 1}), json!({"segmentation_type_id": 70000, "event_id": 1}), json!({"segmentation_type_id": 16}), json!({"segmentation_type_id": 16, "event_id": "x"})] {
        assert_eq!(post(&mut e, &format!("/api/triggers/{did}/test"), bad.clone()).0, 400, "{bad}");
    }
    reset_waiting(&mut e, cid);

    // ---- RecurringSegment ----
    let (_, r) = post(&mut e, "/api/triggers", json!({
        "name": "R", "kind": "RecurringSegment", "channel_id": cid,
        "config": {"segment_minutes": 5, "next_due_secs": 6000}
    }));
    let rid = r["id"].as_u64().unwrap();
    let (_, out) = post(&mut e, &format!("/api/triggers/{rid}/test"), json!({"now_secs": 5999}));
    assert_eq!(out["matched"], false);
    assert_eq!(out["outcome"], "not_due");
    assert_eq!(out["detail"]["seconds_until_due"], 1);
    // dry-run at the boundary predicts Start, leaves schedule untouched
    let (_, out) = post(&mut e, &format!("/api/triggers/{rid}/test"), json!({"now_secs": 6000}));
    assert_eq!(out["matched"], true);
    assert_eq!(out["action"], "Start");
    assert_eq!(out["applied"], false);
    assert_eq!(out["detail"]["next_due_after_secs"], 6300);
    assert_eq!(e.channel(cid as u32).unwrap().state, ChannelState::Waiting);
    // apply at the boundary starts and advances next_due to 6300
    let (_, out) = post(&mut e, &format!("/api/triggers/{rid}/test"), json!({"now_secs": 6000, "apply": true}));
    assert_eq!(out["applied"], true);
    assert_eq!(e.channel(cid as u32).unwrap().state, ChannelState::Recording);
    let (_, one) = route(&mut e, "GET", &format!("/api/triggers/{rid}"));
    assert_eq!(one["trigger"]["config"]["next_due_secs"], 6300);
    // schedule tick automatically fires the due recurring trigger (apply) once channel resets
    reset_waiting(&mut e, cid);
    let (st, tick) = post(&mut e, "/api/schedule/tick", json!({"now_secs": 6300}));
    assert_eq!(st, 200, "{tick}");
    assert_eq!(tick["triggers"][0]["trigger_id"], rid);
    assert_eq!(tick["triggers"][0]["applied"], true);
    assert_eq!(e.channel(cid as u32).unwrap().state, ChannelState::Recording);
    let (_, one) = route(&mut e, "GET", &format!("/api/triggers/{rid}"));
    assert_eq!(one["trigger"]["config"]["next_due_secs"], 6600);
    reset_waiting(&mut e, cid);

    // ---- CalDav ----
    let (_, c) = post(&mut e, "/api/triggers", json!({
        "name": "C", "kind": "CalDav", "channel_id": cid,
        "config": {"calendar_url": "https://cal.example/dav", "duration_minutes": 20}
    }));
    let cid_trig = c["id"].as_u64().unwrap();
    // outside the 1 hour window -> rejected
    let (_, out) = post(&mut e, &format!("/api/triggers/{cid_trig}/test"), json!({"event_start_secs": 10000, "now_secs": 5000}));
    assert_eq!(out["matched"], false);
    assert_eq!(out["outcome"], "rejected");
    assert!(out["reason"].as_str().unwrap().contains("CalDAV queue window"));
    // in the past -> rejected
    let (_, out) = post(&mut e, &format!("/api/triggers/{cid_trig}/test"), json!({"event_start_secs": 4000, "now_secs": 5000}));
    assert_eq!(out["matched"], false);
    assert!(out["reason"].as_str().unwrap().contains("in the past"));
    // duration override outside 15..=540 -> rejected
    let (_, out) = post(&mut e, &format!("/api/triggers/{cid_trig}/test"), json!({"event_start_secs": 5000, "now_secs": 5000, "duration_minutes": 14}));
    assert_eq!(out["matched"], false);
    assert_eq!(out["detail"]["duration_valid"], false);
    // due now: dry-run matched, apply starts with configured duration
    let (_, out) = post(&mut e, &format!("/api/triggers/{cid_trig}/test"), json!({"event_start_secs": 5000, "now_secs": 5000, "base_name": "cal_now"}));
    assert_eq!(out["matched"], true);
    assert_eq!(out["action"], "Start");
    assert_eq!(out["applied"], false);
    assert_eq!(e.channel(cid as u32).unwrap().state, ChannelState::Waiting);
    let (_, out) = post(&mut e, &format!("/api/triggers/{cid_trig}/test"), json!({"event_start_secs": 5000, "now_secs": 5000, "base_name": "cal_now", "apply": true}));
    assert_eq!(out["applied"], true);
    let jid = out["job"].as_u64().unwrap();
    assert_eq!(e.job(jid).unwrap().base_name, "cal_now");
    assert_eq!(e.job(jid).unwrap().duration_secs, Some(1200));
    reset_waiting(&mut e, cid);
    // future inside window -> queues a scheduled job with duration
    let (_, out) = post(&mut e, &format!("/api/triggers/{cid_trig}/test"), json!({"event_start_secs": 6000, "now_secs": 5000, "apply": true}));
    assert_eq!(out["matched"], true);
    assert_eq!(out["action"], "Queue");
    assert_eq!(out["applied"], true);
    let jid = out["job"].as_u64().unwrap();
    assert_eq!(e.job(jid).unwrap().scheduled_start_secs, Some(6000));
    assert_eq!(e.job(jid).unwrap().duration_secs, Some(1200));
    assert_eq!(e.job(jid).unwrap().state, ChannelState::Queued);
    for bad in [json!({"now_secs": 5000}), json!({"event_start_secs": "x", "now_secs": 5000}), json!({"event_start_secs": 6000, "now_secs": 5000, "duration_minutes": -1})] {
        assert_eq!(post(&mut e, &format!("/api/triggers/{cid_trig}/test"), bad.clone()).0, 400, "{bad}");
    }
    // clear queued job/channel for WebService test
    e.jobs.clear();
    if let Some(ch) = e.channels.iter_mut().find(|c| c.id == cid as u32) { ch.state = ChannelState::Waiting; }

    // ---- WebService ----
    let (_, w) = post(&mut e, "/api/triggers", json!({"name": "W", "kind": "WebService", "channel_id": cid, "config": {"port": 17010}}));
    let wid = w["id"].as_u64().unwrap();
    let (_, out) = post(&mut e, &format!("/api/triggers/{wid}/test"), json!({"base_name": "ws_job"}));
    assert_eq!(out["matched"], true);
    assert_eq!(out["action"], "Queue");
    assert_eq!(out["applied"], false);
    assert_eq!(e.jobs.len(), 0, "dry run must not queue");
    assert_eq!(out["detail"]["queue_limit"], 16);
    let (_, out) = post(&mut e, &format!("/api/triggers/{wid}/test"), json!({"base_name": "ws_job", "apply": true}));
    assert_eq!(out["applied"], true);
    let jid = out["job"].as_u64().unwrap();
    assert_eq!(e.job(jid).unwrap().base_name, "ws_job");
    assert_eq!(e.job(jid).unwrap().state, ChannelState::Queued);
    // queue limit (16 per host) enforced through real engine state
    for i in 0..15 { e.queue_job(cid as u32, &format!("filler{i}")).unwrap(); }
    assert_eq!(e.jobs.iter().filter(|j| j.state == ChannelState::Queued).count(), 16);
    let (_, out) = post(&mut e, &format!("/api/triggers/{wid}/test"), json!({"base_name": "overflow", "apply": true}));
    assert_eq!(out["matched"], false);
    assert_eq!(out["outcome"], "rejected");
    assert!(out["reason"].as_str().unwrap().contains("queue limit reached (16)"));
    assert_eq!(e.jobs.len(), 16);
    assert_eq!(post(&mut e, &format!("/api/triggers/{wid}/test"), json!({"base_name": "bad/name"})).0, 400);
    // disabled trigger: evaluation recorded as disabled, nothing applied
    let (st, _) = post(&mut e, &format!("/api/triggers/{wid}/disable"), json!({}));
    assert_eq!(st, 200);
    let (_, out) = post(&mut e, &format!("/api/triggers/{wid}/test"), json!({"apply": true}));
    assert_eq!(out["outcome"], "disabled");
    assert_eq!(out["matched"], false);
    assert_eq!(out["applied"], false);

    // audit is bounded to MAX_TRIGGER_AUDIT entries (newest first) and metrics accumulate
    let (_, r2) = post(&mut e, "/api/triggers", json!({"name": "R2", "kind": "RecurringSegment", "channel_id": cid, "config": {"next_due_secs": 9_999_999}}));
    let r2id = r2["id"].as_u64().unwrap();
    for i in 0..25u64 {
        let (st, _) = post(&mut e, &format!("/api/triggers/{r2id}/test"), json!({"now_secs": 100 + i}));
        assert_eq!(st, 200);
    }
    let (_, one) = route(&mut e, "GET", &format!("/api/triggers/{r2id}"));
    assert_eq!(one["trigger"]["audit"].as_array().unwrap().len(), 20);
    assert_eq!(one["trigger"]["audit"][0]["at_secs"], 124);
    assert_eq!(one["trigger"]["metrics"]["evaluations"], 25);
    assert_eq!(one["trigger"]["metrics"]["rejected"], 25);
    // invalid test bodies for options
    for bad in [json!({"apply": "yes"}), json!({"now_secs": -1}), json!({"now_secs": "x"})] {
        assert_eq!(post(&mut e, &format!("/api/triggers/{r2id}/test"), bad.clone()).0, 400, "{bad}");
    }
    assert_eq!(post(&mut e, "/api/triggers/999/test", json!({})).0, 404);
    assert_eq!(post(&mut e, "/api/triggers/abc/test", json!({})).0, 400);
}
