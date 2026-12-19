//! Route-level tests for modules wired into the HTTP API:
//! DAI rules parse/match, SNMP trap catalog/preview, MimirWriter state,
//! Live Store usage reporting and schedule planning helpers.
use opencapture_core::http::{route, route_with_body};
use opencapture_core::workflow::CaptureEngine;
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

#[test]
fn dai_rules_parse_and_match_routes() {
    let mut e = CaptureEngine::new();

    // Raw XML body and JSON {"xml": ...} body both parse to DaiRule JSON.
    for body in [RULES.to_string(), json!({"xml": RULES}).to_string()] {
        let (st, out) = route_with_body(&mut e, "POST", "/api/dai/rules/parse", &body);
        assert_eq!(st, 200, "{out}");
        assert_eq!(out["count"], 2);
        let rules = out["rules"].as_array().unwrap();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0]["description"], "Default Start - Program Start");
        assert_eq!(rules[0]["action"], "Start");
        assert_eq!(rules[0]["ignore_event_ids"], true);
        assert_eq!(rules[0]["segmentation_type_id"], 16);
        assert_eq!(rules[0]["extract_variable"]["variable_name"], "segmentation_upid_name");
        assert_eq!(rules[0]["extract_variable"]["value"], "segmentation_upid");
        assert_eq!(rules[1]["action"], "Stop");
        assert_eq!(rules[1]["segmentation_type_id"], 17);
        assert_eq!(rules[1]["extract_variable"], Value::Null);
    }
    // JSON-string body also accepted.
    let (st, out) = route_with_body(&mut e, "POST", "/api/dai/rules/parse", &json!(RULES).to_string());
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["count"], 2);
    // Round-trip the parsed rules array through {"rules": [...]}.
    let (st, out) = route_with_body(&mut e, "POST", "/api/dai/rules/parse", &json!({"rules": out["rules"]}).to_string());
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["rules"][0]["action"], "Start");

    // Invalid parse requests -> 400.
    for bad in [
        "",
        "   ",
        "<other/>",
        "{}",
        r#"{"xml": 5}"#,
        r#"{"xml": "<triggers></triggers>"}"#,
        r#"{"rules": [{"action": "Pause"}]}"#,
        "{",
    ] {
        let (st, out) = route_with_body(&mut e, "POST", "/api/dai/rules/parse", bad);
        assert_eq!(st, 400, "{bad:?} -> {out}");
        assert!(out["error"].is_string());
    }

    // Start marker matches the first rule and extracts its variable.
    let (st, out) = route_with_body(&mut e, "POST", "/api/dai/match", &json!({
        "xml": RULES, "segmentation_type_id": 16, "event_id": 42, "duration": 30, "extracted": "ignored"
    }).to_string());
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["matched"], true);
    assert_eq!(out["action"], "Start");
    assert_eq!(out["rule_index"], 0);
    assert_eq!(out["rule"]["description"], "Default Start - Program Start");
    assert_eq!(out["extracted"]["variable_name"], "segmentation_upid_name");
    assert_eq!(out["extracted"]["value"], "segmentation_upid");
    assert_eq!(out["recording"], true);
    assert_eq!(out["armed_event_id"], 42);

    // Stop rule alone is ignored (DaiTrigger requires an armed Start with matching event id).
    let (st, out) = route_with_body(&mut e, "POST", "/api/dai/match", &json!({
        "rules_xml": RULES, "segmentation_type_id": 17, "event_id": 42
    }).to_string());
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["matched"], false);
    assert_eq!(out["action"], Value::Null);
    assert_eq!(out["rule"], Value::Null);
    assert_eq!(out["recording"], false);

    // Unmatched marker type and rules-as-array input.
    let (st, out) = route_with_body(&mut e, "POST", "/api/dai/match", &json!({
        "xml": RULES, "segmentation_type_id": 18, "event_id": 7
    }).to_string());
    assert_eq!(st, 200);
    assert_eq!(out["matched"], false);

    let (_, parsed) = route_with_body(&mut e, "POST", "/api/dai/rules/parse", RULES);
    let (st, out) = route_with_body(&mut e, "POST", "/api/dai/match", &json!({
        "rules": parsed["rules"], "segmentation_type_id": 16, "event_id": 7
    }).to_string());
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["matched"], true);
    assert_eq!(out["action"], "Start");

    // Invalid match requests -> 400.
    for bad in [
        "",
        "[]",
        "{}",
        r#"{"xml": "<other/>", "segmentation_type_id": 16, "event_id": 1}"#,
        r#"{"rules_xml": "<triggers><rule><captureaction>Start</captureaction><segmentation_type_id>16</segmentation_type_id></rule></triggers>", "segmentation_type_id": -1}"#,
        r#"{"xml": "<triggers><rule/></triggers>", "segmentation_type_id": 70000}"#,
        r#"{"xml": "<triggers><rule/></triggers>", "segmentation_type_id": 16, "event_id": "x"}"#,
        r#"{"xml": "<triggers><rule/></triggers>", "segmentation_type_id": 16, "duration": -2}"#,
        "{",
    ] {
        let (st, out) = route_with_body(&mut e, "POST", "/api/dai/match", bad);
        assert_eq!(st, 400, "{bad:?} -> {out}");
        assert!(out["error"].is_string());
    }
}

#[test]
fn snmp_trap_catalog_and_preview_routes() {
    use opencapture_core::snmp::*;
    let mut e = CaptureEngine::new();

    let (st, out) = route(&mut e, "GET", "/api/snmp/traps");
    assert_eq!(st, 200);
    assert_eq!(out["count"], 3);
    let traps = out["traps"].as_array().unwrap();
    assert_eq!(traps.len(), 3);
    assert_eq!(traps[0]["kind"], "los");
    assert_eq!(traps[0]["name"], "liveLossOfSignalEv");
    assert_eq!(traps[0]["oid"], NOTIF_LOSS_OF_SIGNAL);
    assert_eq!(traps[0]["trapOid"], NOTIF_LOSS_OF_SIGNAL);
    assert_eq!(traps[0]["varbindOids"], json!([
        LIVE_ST_CFG_MANUFACTURER, LIVE_ST_CFG_SERVER_NAME, LIVE_SOURCE_NAME, LIVE_LOSS_OF_SIGNAL_STATE
    ]));
    assert_eq!(traps[0]["example"]["trapOid"], NOTIF_LOSS_OF_SIGNAL);
    assert_eq!(traps[0]["example"]["varbinds"].as_array().unwrap().len(), 4);
    assert_eq!(traps[1]["kind"], "encoder");
    assert_eq!(traps[1]["name"], "liveEncoderFailedEv");
    assert_eq!(traps[1]["oid"], NOTIF_ENCODER_FAILED);
    assert_eq!(traps[1]["varbindOids"], json!([
        LIVE_ST_CFG_MANUFACTURER, LIVE_ST_CFG_SERVER_NAME, LIVE_ENCODER_NAME, LIVE_ENCODER_FAILED_STATE
    ]));
    assert_eq!(traps[2]["kind"], "disk");
    assert_eq!(traps[2]["name"], "liveDiskSpaceEv");
    assert_eq!(traps[2]["oid"], NOTIF_DISK_SPACE);
    assert_eq!(traps[2]["varbindOids"], json!([
        LIVE_ST_CFG_MANUFACTURER, LIVE_ST_CFG_SERVER_NAME, LIVE_DISK_SPACE_STATE
    ]));
    assert_eq!(route(&mut e, "POST", "/api/snmp/traps").0, 404);

    // Loss of signal preview.
    let (st, ev) = route_with_body(&mut e, "POST", "/api/snmp/traps/preview",
        r#"{"kind":"los","server_name":"cap1","subject":"SDI 1","lost":true,"timestamp_ms":1234}"#);
    assert_eq!(st, 200, "{ev}");
    assert_eq!(ev["kind"], "liveLossOfSignalEv");
    assert_eq!(ev["trapOid"], NOTIF_LOSS_OF_SIGNAL);
    assert_eq!(ev["timestampMs"], 1234);
    let vb = ev["varbinds"].as_array().unwrap();
    let oids: Vec<&str> = vb.iter().map(|b| b["oid"].as_str().unwrap()).collect();
    assert_eq!(oids, vec![
        LIVE_ST_CFG_MANUFACTURER, LIVE_ST_CFG_SERVER_NAME, LIVE_SOURCE_NAME, LIVE_LOSS_OF_SIGNAL_STATE
    ]);
    assert_eq!(vb[1]["value"], "cap1");
    assert_eq!(vb[2]["value"], "SDI 1");
    assert_eq!(vb[3]["value"], "true");
    assert_eq!(vb[0]["value"], "OpenCapture");
    // state alias works for boolean traps too (false -> "false")
    let (st, ev) = route_with_body(&mut e, "POST", "/api/snmp/traps/preview",
        r#"{"kind":"los","server_name":"cap2","subject":"SRT 1","state":false}"#);
    assert_eq!(st, 200, "{ev}");
    assert_eq!(ev["varbinds"][3]["value"], "false");
    assert_eq!(ev["timestampMs"], 0);

    // Encoder failed preview.
    let (st, ev) = route_with_body(&mut e, "POST", "/api/snmp/traps/preview",
        r#"{"kind":"encoder","server_name":"cap1","subject":"enc-A","state":"true","timestamp_ms":5}"#);
    assert_eq!(st, 200, "{ev}");
    assert_eq!(ev["trapOid"], NOTIF_ENCODER_FAILED);
    let vb = ev["varbinds"].as_array().unwrap();
    let oids: Vec<&str> = vb.iter().map(|b| b["oid"].as_str().unwrap()).collect();
    assert_eq!(oids, vec![
        LIVE_ST_CFG_MANUFACTURER, LIVE_ST_CFG_SERVER_NAME, LIVE_ENCODER_NAME, LIVE_ENCODER_FAILED_STATE
    ]);
    assert_eq!(vb[2]["value"], "enc-A");
    assert_eq!(vb[3]["value"], "true");
    let (st, ev) = route_with_body(&mut e, "POST", "/api/snmp/traps/preview",
        r#"{"kind":"encoder","server_name":"cap1","subject":"enc-B","failed":false}"#);
    assert_eq!(st, 200, "{ev}");
    assert_eq!(ev["varbinds"][3]["value"], "false");

    // Disk space preview.
    let (st, ev) = route_with_body(&mut e, "POST", "/api/snmp/traps/preview",
        r#"{"kind":"disk","server_name":"cap1","disk_state":"Exhausted","timestamp_ms":9}"#);
    assert_eq!(st, 200, "{ev}");
    assert_eq!(ev["trapOid"], NOTIF_DISK_SPACE);
    let vb = ev["varbinds"].as_array().unwrap();
    let oids: Vec<&str> = vb.iter().map(|b| b["oid"].as_str().unwrap()).collect();
    assert_eq!(oids, vec![LIVE_ST_CFG_MANUFACTURER, LIVE_ST_CFG_SERVER_NAME, LIVE_DISK_SPACE_STATE]);
    assert_eq!(vb[2]["value"], "Exhausted");
    let (st, ev) = route_with_body(&mut e, "POST", "/api/snmp/traps/preview",
        r#"{"kind":"disk","server_name":"cap1","state":"Critical"}"#);
    assert_eq!(st, 200, "{ev}");
    assert_eq!(ev["varbinds"][2]["value"], "Critical");

    // Errors -> 400.
    for bad in [
        "",
        "[]",
        "{}",
        r#"{"kind":"power","server_name":"cap1"}"#,
        r#"{"kind":5,"server_name":"cap1"}"#,
        r#"{"kind":"los","subject":"SDI 1","lost":true}"#,
        r#"{"kind":"los","server_name":"","lost":true}"#,
        r#"{"kind":"los","server_name":"cap1","lost":"maybe"}"#,
        r#"{"kind":"encoder","server_name":"cap1","failed":3}"#,
        r#"{"kind":"disk","server_name":"cap1","disk_state":"Full"}"#,
        r#"{"kind":"disk","server_name":"cap1","disk_state":1}"#,
        r#"{"kind":"los","server_name":"cap1","timestamp_ms":-5}"#,
        r#"{"kind":"los","server_name":"cap1","timestamp_ms":"now"}"#,
        "{",
    ] {
        let (st, out) = route_with_body(&mut e, "POST", "/api/snmp/traps/preview", bad);
        assert_eq!(st, 400, "{bad:?} -> {out}");
        assert!(out["error"].is_string());
    }
}

#[test]
fn mimir_writer_routes_start_emit_stop() {
    let mut e = CaptureEngine::new();

    let (st, state) = route(&mut e, "GET", "/api/mimir");
    assert_eq!(st, 200);
    assert_eq!(state["recording"], false);
    assert_eq!(state["nextIndex"], 0);
    assert_eq!(state["segmentSecs"], 2);
    assert_eq!(state["segments"], json!([]));

    // Emit while stopped -> 409.
    let (st, out) = route_with_body(&mut e, "POST", "/api/mimir/emit", "");
    assert_eq!(st, 409, "{out}");
    assert!(out["error"].as_str().unwrap().contains("not recording"));

    // Invalid start bodies -> 400.
    for bad in ["", "[]", "{}", r#"{"base_name":5}"#, r#"{"base_name":"  "}"#, "{"] {
        let (st, out) = route_with_body(&mut e, "POST", "/api/mimir/start", bad);
        assert_eq!(st, 400, "{bad:?} -> {out}");
    }
    assert_eq!(route(&mut e, "GET", "/api/mimir").1["recording"], false);

    let (st, state) = route_with_body(&mut e, "POST", "/api/mimir/start", r#"{"base_name":"cam1"}"#);
    assert_eq!(st, 200, "{state}");
    assert_eq!(state["baseName"], "cam1");
    assert_eq!(state["recording"], true);
    assert_eq!(state["nextIndex"], 0);

    let (st, seg0) = route_with_body(&mut e, "POST", "/api/mimir/emit", "");
    assert_eq!(st, 200, "{seg0}");
    assert_eq!(seg0["index"], 0);
    assert_eq!(seg0["highres"], "highres.000000.ts");
    assert_eq!(seg0["webproxy"], "webproxy.000000.ts");
    assert_eq!(seg0["thumbnail"], "live.00000.jpg");
    assert_eq!(seg0["durationSecs"], 2);

    let (st, seg1) = route_with_body(&mut e, "POST", "/api/mimir/emit", "{}");
    assert_eq!(st, 200, "{seg1}");
    assert_eq!(seg1["index"], 1);
    assert_eq!(seg1["highres"], "highres.000001.ts");
    assert_eq!(seg1["webproxy"], "webproxy.000001.ts");
    assert_eq!(seg1["thumbnail"], "live.00001.jpg");

    let (st, state) = route(&mut e, "GET", "/api/mimir");
    assert_eq!(st, 200);
    assert_eq!(state["recording"], true);
    assert_eq!(state["nextIndex"], 2);
    assert_eq!(state["segments"].as_array().unwrap().len(), 2);
    assert_eq!(state["segments"][1]["index"], 1);

    let (st, state) = route_with_body(&mut e, "POST", "/api/mimir/stop", "");
    assert_eq!(st, 200, "{state}");
    assert_eq!(state["recording"], false);
    assert_eq!(state["nextIndex"], 2);
    assert_eq!(route_with_body(&mut e, "POST", "/api/mimir/emit", "").0, 409);

    // Index is monotonic across stop/start within the engine writer.
    let (st, _) = route_with_body(&mut e, "POST", "/api/mimir/start", r#"{"base_name":"cam2"}"#);
    assert_eq!(st, 200);
    let (st, seg2) = route_with_body(&mut e, "POST", "/api/mimir/emit", "");
    assert_eq!(st, 200, "{seg2}");
    assert_eq!(seg2["index"], 2);
    assert_eq!(seg2["highres"], "highres.000002.ts");
    assert_eq!(route(&mut e, "GET", "/api/mimir").1["segments"].as_array().unwrap().len(), 3);
}

#[test]
fn store_usage_route_records_usage_and_reports_state() {
    let mut e = CaptureEngine::new();
    assert_eq!(
        route_with_body(&mut e, "POST", "/api/stores", r#"{"name":"Local","location":"D:\\media"}"#).0,
        201
    );
    assert_eq!(
        route_with_body(&mut e, "POST", "/api/stores", r#"{"name":"Array A","location":"\\\\srv\\share"}"#).0,
        201
    );

    let (st, out) = route_with_body(&mut e, "POST", "/api/stores/Local/usage", r#"{"used_pct":91.5}"#);
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["name"], "Local");
    assert_eq!(out["used_pct"], 91.5);
    assert_eq!(out["state"], "Warning");
    assert_eq!(out["thresholds"]["warn_pct"], 90);
    assert_eq!(out["thresholds"]["critical_pct"], 98);
    assert_eq!(out["thresholds"]["job_expiry_hours"], 24);

    // GET /api/stores reflects recorded usage and state without dropping existing fields.
    let (st, list) = route(&mut e, "GET", "/api/stores");
    assert_eq!(st, 200);
    assert_eq!(list["count"], 2);
    let local = &list["stores"][0];
    assert_eq!(local["name"], "Local");
    assert_eq!(local["used_pct"], 91.5);
    assert_eq!(local["disk_state"], "Warning");
    assert_eq!(local["state"], "Warning");
    assert_eq!(local["location"], "D:\\media");
    assert_eq!(list["stores"][1]["used_pct"], 0.0);
    assert_eq!(list["stores"][1]["disk_state"], "Ok");

    let (st, out) = route_with_body(&mut e, "POST", "/api/stores/Local/usage", r#"{"used_pct":98}"#);
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["state"], "Critical");
    let (st, out) = route_with_body(&mut e, "POST", "/api/stores/Array%20A/usage", r#"{"used_pct":10}"#);
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["name"], "Array A");
    assert_eq!(out["state"], "Ok");

    // Thresholds come from engine settings.
    let (st, _) = route_with_body(&mut e, "POST", "/api/settings", r#"{"warn_pct":95,"critical_pct":99}"#);
    assert_eq!(st, 200);
    let (st, out) = route_with_body(&mut e, "POST", "/api/stores/Local/usage", r#"{"used_pct":91.5}"#);
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["state"], "Ok");
    assert_eq!(out["thresholds"]["warn_pct"], 95);
    assert_eq!(out["thresholds"]["critical_pct"], 99);
    assert_eq!(route(&mut e, "GET", "/api/stores").1["stores"][0]["disk_state"], "Ok");

    // Errors: unknown store 404; bad/missing numbers 400.
    assert_eq!(route_with_body(&mut e, "POST", "/api/stores/Missing/usage", r#"{"used_pct":50}"#).0, 404);
    for bad in [
        "",
        "[]",
        "{}",
        r#"{"used_pct":-1}"#,
        r#"{"used_pct":100.1}"#,
        r#"{"used_pct":"50"}"#,
        r#"{"used_pct":null}"#,
        "{",
    ] {
        let (st, out) = route_with_body(&mut e, "POST", "/api/stores/Local/usage", bad);
        assert_eq!(st, 400, "{bad:?} -> {out}");
        assert!(out["error"].is_string());
    }
    // Failed updates did not clobber recorded usage.
    assert_eq!(route(&mut e, "GET", "/api/stores").1["stores"][0]["used_pct"], 91.5);
}

#[test]
fn schedule_plan_route_exposes_helpers() {
    let mut e = CaptureEngine::new();

    // 120 s in the past -> next-day rollover; 60-minute segment -> 1 segment; event exactly 1 h ahead allowed.
    let (st, out) = route_with_body(&mut e, "POST", "/api/schedule/plan", &json!({
        "now_secs": 1000, "start_secs": 880, "duration_secs": 600,
        "segment_minutes": 60, "event_start_secs": 4600, "caldav_minutes": 15
    }).to_string());
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["window"]["nextDay"], true);
    assert_eq!(out["window"]["startOffsetSecs"], 86_400 - 120);
    assert_eq!(out["window"]["durationSecs"], 600);
    assert_eq!(out["nextDay"], true);
    assert_eq!(out["startOffsetSecs"], 86_280);
    assert_eq!(out["durationSecs"], 600);
    assert_eq!(out["recurring_segment_count"], 1);
    assert_eq!(out["caldav_queue_allows"], true);
    assert_eq!(out["valid_caldav_duration"], true);
    assert_eq!(out["caldav_duration_valid"], true);

    // 30 s in the past -> immediate; duration 3601 with 60-min segments -> 2; event 4601 -> false; 541 min invalid.
    let (st, out) = route_with_body(&mut e, "POST", "/api/schedule/plan", &json!({
        "now_secs": 1000.0, "start_secs": 970, "duration_secs": 3601,
        "segment_minutes": 60, "event_start_secs": 4601, "caldav_minutes": 541
    }).to_string());
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["window"]["nextDay"], false);
    assert_eq!(out["window"]["startOffsetSecs"], 0);
    assert_eq!(out["window"]["durationSecs"], 3601);
    assert_eq!(out["recurring_segment_count"], 2);
    assert_eq!(out["caldav_queue_allows"], false);
    assert_eq!(out["valid_caldav_duration"], false);

    // Boundary checks: event in the past rejected by queue window; 14 and 540 minutes.
    let (_, out) = route_with_body(&mut e, "POST", "/api/schedule/plan", &json!({
        "now_secs": 1000, "start_secs": 1000, "duration_secs": 0,
        "segment_minutes": 0, "event_start_secs": 999, "caldav_minutes": 14
    }).to_string());
    assert_eq!(out["caldav_queue_allows"], false);
    assert_eq!(out["valid_caldav_duration"], false);
    assert_eq!(out["recurring_segment_count"], 0);
    let (_, out) = route_with_body(&mut e, "POST", "/api/schedule/plan", &json!({
        "now_secs": 1000, "start_secs": 1000, "duration_secs": 60, "caldav_minutes": 540
    }).to_string());
    assert_eq!(out["valid_caldav_duration"], true);

    // Optional helpers are null when inputs are omitted.
    let (st, out) = route_with_body(&mut e, "POST", "/api/schedule/plan",
        r#"{"now_secs":1000,"start_secs":5000,"duration_secs":60}"#);
    assert_eq!(st, 200, "{out}");
    assert_eq!(out["window"]["nextDay"], false);
    assert_eq!(out["recurring_segment_count"], Value::Null);
    assert_eq!(out["caldav_queue_allows"], Value::Null);
    assert_eq!(out["valid_caldav_duration"], Value::Null);

    // Bad numbers/bodies -> 400.
    for bad in [
        "",
        "[]",
        "{}",
        r#"{"start_secs":0,"duration_secs":0}"#,
        r#"{"now_secs":0,"duration_secs":0}"#,
        r#"{"now_secs":0,"start_secs":0}"#,
        r#"{"now_secs":-1,"start_secs":0,"duration_secs":0}"#,
        r#"{"now_secs":0,"start_secs":"0","duration_secs":0}"#,
        r#"{"now_secs":0,"start_secs":0,"duration_secs":-5}"#,
        r#"{"now_secs":0,"start_secs":0,"duration_secs":1.5}"#,
        r#"{"now_secs":0,"start_secs":0,"duration_secs":0,"segment_minutes":-1}"#,
        r#"{"now_secs":0,"start_secs":0,"duration_secs":0,"event_start_secs":-1}"#,
        r#"{"now_secs":0,"start_secs":0,"duration_secs":0,"caldav_minutes":"15"}"#,
        "{",
    ] {
        let (st, out) = route_with_body(&mut e, "POST", "/api/schedule/plan", bad);
        assert_eq!(st, 400, "{bad:?} -> {out}");
        assert!(out["error"].is_string());
    }
}

#[test]
fn openapi_advertises_all_runtime_wired_routes() {
    let mut e = CaptureEngine::new();
    let (st, doc) = route(&mut e, "GET", "/api/openapi.json");
    assert_eq!(st, 200);
    assert_eq!(doc["paths"].as_object().unwrap().len(), 94);
    let expected: &[(&str, &[&str])] = &[
        ("/api/channels/{id}/options", &["put"]),
        ("/api/channels/{id}/preview", &["get"]),
        ("/api/channels/{id}/discontinuity", &["get", "post"]),
        ("/api/channels/gang", &["post"]),
        ("/api/burn-in/render", &["post"]),
        ("/api/filename/tokens", &["get"]),
        ("/api/filename/preview", &["post"]),
        ("/api/tape/capture/runs", &["get"]),
        ("/api/tape/capture/run/{id}/advance", &["post"]),
        ("/api/tape/capture/run/{id}/resume", &["post"]),
        ("/api/tape/capture/run/{id}/cancel", &["post"]),
        ("/api/output-templates", &["get", "post"]),
        ("/api/output-templates/{id}", &["get", "put", "delete"]),
        ("/api/output-templates/from-workflow/{id}", &["post"]),
        ("/api/groups/{id}/probe", &["post"]),
        ("/api/groups/{id}", &["get", "put", "delete"]),
        ("/api/groups/export", &["get"]),
        ("/api/groups/import", &["post"]),
        ("/api/groups/{id}/users", &["post"]),
        ("/api/groups/{id}/users/{name}", &["put", "delete"]),
        ("/api/notifications/status", &["get"]),
        ("/api/resources/report", &["post"]),
        ("/api/tape/tapes", &["get", "post"]),
        ("/api/tape/tapes/{id}", &["put", "delete"]),
        ("/api/tape/clips", &["get", "post"]),
        ("/api/tape/clips/{id}", &["put", "delete"]),
        ("/api/tape/order", &["post"]),
        ("/api/tape/edl", &["get"]),
        ("/api/tape/edl.csv", &["get"]),
        ("/api/tape/edl/import", &["post"]),
        ("/api/tape/capture/whole", &["post"]),
        ("/api/tape/capture/clips", &["post"]),
        ("/api/dib/catalog", &["get"]),
        ("/api/assemble/render", &["post"]),
        ("/api/channels/{id}", &["get", "put"]),
        ("/api/openapi.json", &["get"]),
        ("/api/hardware", &["get"]),
        ("/api/hardware/devices", &["get"]),
        ("/api/hardware/record", &["post"]),
        ("/api/ingest/capture", &["post"]),
        ("/api/tape/stitch", &["post"]),
        ("/api/pipeline/plan", &["post"]),
        ("/api/mimir/record", &["post"]),
        ("/api/mimir/gop-plan", &["post"]),
        ("/api/push/plan", &["post"]),
        ("/api/push/run", &["post"]),
        ("/api/dai/rules/parse", &["post"]),
        ("/api/dai/match", &["post"]),
        ("/api/snmp/traps", &["get"]),
        ("/api/snmp/traps/preview", &["post"]),
        ("/api/snmp/traps/send", &["post"]),
        ("/api/snmp/agent", &["get", "post"]),
        ("/api/schedule/tick", &["post"]),
        ("/api/channels/{id}/dai", &["post"]),
        ("/api/channels/{id}/caldav/event", &["post"]),
        ("/api/mimir", &["get"]),
        ("/api/mimir/start", &["post"]),
        ("/api/mimir/emit", &["post"]),
        ("/api/mimir/stop", &["post"]),
        ("/api/stores/{name}/usage", &["post"]),
        ("/api/stores", &["get", "post", "delete"]),
        ("/api/stores/cleanup", &["post"]),
        ("/api/stores/{name}", &["get", "put", "delete"]),
        ("/api/stores/{name}/status", &["get"]),
        ("/api/stores/{name}/cleanup", &["get", "post"]),
        ("/api/triggers", &["get", "post"]),
        ("/api/triggers/metrics", &["get"]),
        ("/api/triggers/{id}", &["get", "put", "delete"]),
        ("/api/triggers/{id}/enable", &["post"]),
        ("/api/triggers/{id}/disable", &["post"]),
        ("/api/triggers/{id}/test", &["post"]),
        ("/api/schedule/plan", &["post"]),
    ];
    for (path, methods) in expected {
        let item = doc["paths"].get(*path).unwrap_or_else(|| panic!("openapi missing {path}"));
        for m in *methods {
            assert!(item.get(*m).is_some(), "openapi missing {m} on {path}");
        }
    }
    let props = &doc["paths"]["/api/snmp/traps/preview"]["post"]["requestBody"]["content"]["application/json"]["schema"]["properties"];
    let kind_enum = props["kind"]["enum"].as_array().unwrap();
    assert_eq!(kind_enum, &vec![json!("los"), json!("encoder"), json!("disk")]);
    let props = &doc["paths"]["/api/mimir/start"]["post"]["requestBody"]["content"]["application/json"]["schema"]["properties"];
    assert!(props.get("base_name").is_some());
    let props = &doc["paths"]["/api/schedule/plan"]["post"]["requestBody"]["content"]["application/json"]["schema"]["properties"];
    for key in ["now_secs", "start_secs", "duration_secs", "segment_minutes", "event_start_secs", "caldav_minutes"] {
        assert!(props.get(key).is_some(), "schedule plan schema missing {key}");
    }
}
