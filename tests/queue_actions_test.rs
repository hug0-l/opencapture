use opencapture_core::http::{route, route_with_body};
use opencapture_core::workflow::CaptureEngine;

#[test]
fn queue_and_start_job_actions() {
    let mut e = CaptureEngine::new();
    let (st, body) = route_with_body(
        &mut e,
        "POST",
        "/api/channels",
        r#"{"name":"ch-q","source":"SDI 1","trigger":"Manual"}"#,
    );
    assert_eq!(st, 201, "{body}");

    // queue a job with a base name
    let (st, body) = route_with_body(&mut e, "POST", "/api/channels/1/queue", r#"{"base_name":"jobA"}"#);
    assert_eq!(st, 200, "{body}");
    assert_eq!(body["state"], "Queued");
    let jid = body["job"].as_u64().unwrap();

    let (_, list) = route(&mut e, "GET", "/api/jobs");
    assert_eq!(list["jobs"][0]["base_name"], "jobA");
    assert_eq!(list["jobs"][0]["state"], "Queued");

    // start it
    let (st, body) = route(&mut e, "POST", &format!("/api/jobs/{jid}/start"));
    assert_eq!(st, 200, "{body}");
    assert_eq!(body["state"], "Recording");
    assert_eq!(body["channel_state"], "Recording");

    // starting again fails 409
    assert_eq!(route(&mut e, "POST", &format!("/api/jobs/{jid}/start")).0, 409);
    // queue on a recording channel fails 409
    assert_eq!(route_with_body(&mut e, "POST", "/api/channels/1/queue", "{}").0, 409);
    // unknown job -> 409, bad id -> 400
    assert_eq!(route(&mut e, "POST", "/api/jobs/999/start").0, 409);
    assert_eq!(route(&mut e, "POST", "/api/jobs/abc/start").0, 400);
}
