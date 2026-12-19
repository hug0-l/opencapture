use opencapture_core::http::route;
use opencapture_core::workflow::CaptureEngine;

#[test]
fn schedule_info_route_exposes_limits_and_ports() {
    let mut e = CaptureEngine::new();
    let (st, body) = route(&mut e, "GET", "/api/schedule-info");
    assert_eq!(st, 200);
    assert_eq!(body["recurring_default_port"], 19000);
    assert_eq!(body["web_service_default_port"], 17000);
    let reserved: Vec<u64> = body["reserved_web_service_ports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    assert_eq!(reserved, vec![8083, 8084, 8089, 8090, 15000, 18000]);
    assert_eq!(body["caldav_min_minutes"], 15);
    assert_eq!(body["caldav_max_minutes"], 540);
    assert_eq!(body["caldav_queue_window_hours"], 1);
    assert_eq!(body["segment_minutes_min"], 5);
    assert_eq!(body["segment_minutes_max"], 480);
    assert_eq!(body["web_service_queue_limit"], 16);
    assert_eq!(route(&mut e, "POST", "/api/schedule-info").0, 404);
}
