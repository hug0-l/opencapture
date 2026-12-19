//! Embedded Web GUI assets (own "OpenCapture" branding, self-contained, no external requests).
//!
//! Served by the HTTP server in `http.rs`:
//! - `GET /`             -> `ui/index.html` (`text/html; charset=utf-8`)
//! - `GET /ui/i18n.js`   -> `ui/i18n.js`    (`text/javascript; charset=utf-8`)
//! - `GET /ui/app.js`    -> `ui/app.js`     (`text/javascript; charset=utf-8`)
//! - `GET /ui/style.css` -> `ui/style.css`  (`text/css; charset=utf-8`)
//!
//! Each file lives under `ui/` and is compiled into the binary with `include_str!`.

pub const INDEX_HTML: &str = include_str!("../ui/index.html");
pub const I18N_JS: &str = include_str!("../ui/i18n.js");
pub const APP_JS: &str = include_str!("../ui/app.js");
pub const STYLE_CSS: &str = include_str!("../ui/style.css");

pub const HTML: &str = "text/html; charset=utf-8";
pub const JAVASCRIPT: &str = "text/javascript; charset=utf-8";
pub const CSS: &str = "text/css; charset=utf-8";
pub const JSON: &str = "application/json";

/// Response for a GUI route: `(status, content_type, body)`.
pub type AssetResponse = (u16, &'static str, &'static str);

/// Resolve one of the GUI routes.  Returns `None` when `path` is not a GUI route so the
/// caller can fall through to the JSON API router.
///
/// Only `GET` is supported; any other method on a GUI path answers `405 Method Not Allowed`
/// with a small JSON body.  A query string is ignored.
pub fn asset(method: &str, path: &str) -> Option<AssetResponse> {
    let path = path.split('?').next().unwrap_or(path);
    let (content_type, body) = match path {
        "/" => (HTML, INDEX_HTML),
        "/ui/i18n.js" => (JAVASCRIPT, I18N_JS),
        "/ui/app.js" => (JAVASCRIPT, APP_JS),
        "/ui/style.css" => (CSS, STYLE_CSS),
        _ => return None,
    };
    if method == "GET" {
        Some((200, content_type, body))
    } else {
        Some((405, JSON, r#"{"error":"method not allowed"}"#))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gui_routes_serve_embedded_assets() {
        let (status, content_type, html) = asset("GET", "/").expect("index route");
        assert_eq!(status, 200);
        assert_eq!(content_type, HTML);
        assert!(html.contains("<title>OpenCapture Console</title>"));
        assert!(html.contains("OpenCapture"));
        assert!(html.contains("/ui/app.js") && html.contains("/ui/style.css"));
        assert!(html.contains("/api/openapi.json"));

        let (status, content_type, i18n) = asset("GET", "/ui/i18n.js").expect("i18n.js route");
        assert_eq!(status, 200);
        assert_eq!(content_type, JAVASCRIPT);
        assert!(i18n.contains("opencapture.language"), "i18n runtime stores the selected language locally");
        assert!(i18n.contains("zh-Hant"), "i18n runtime supports Traditional Chinese");
        assert!(html.contains("/ui/i18n.js"), "index.html loads the i18n runtime before app.js");

        let (status, content_type, js) = asset("GET", "/ui/app.js").expect("app.js route");
        assert_eq!(status, 200);
        assert_eq!(content_type, JAVASCRIPT);
        for endpoint in [
            "/health", "/api/version", "/api/channels", "/api/workflows",
            "/api/source-types", "/api/jobs", "/api/snmp", "/api/channel-groups",
            "/api/source-defs", "/api/stores", "/api/groups", "/api/settings",
            "slate.svg", "/api/channels/",
        ] {
            assert!(js.contains(endpoint), "app.js must reference {endpoint}");
        }
        assert!(js.contains("/run"), "app.js must call the workflow run route");
        assert!(js.contains("'DELETE'"), "app.js must delete resources with DELETE");
        assert!(js.contains("'PUT'"), "app.js must update workflows, source defs and groups with PUT");
        assert!(js.contains("/record"), "app.js must post record options");

        let (status, content_type, css) = asset("GET", "/ui/style.css").expect("style.css route");
        assert_eq!(status, 200);
        assert_eq!(content_type, CSS);
        assert!(css.contains("--accent"));
        assert!(css.contains("@media"), "stylesheet must be responsive");

        // Query strings do not change asset resolution.
        assert_eq!(asset("GET", "/?tab=jobs").unwrap().0, 200);
        assert_eq!(asset("GET", "/ui/app.js?v=1").unwrap().0, 200);
        assert_eq!(asset("GET", "/ui/style.css?v=1").unwrap().1, CSS);
    }

    #[test]
    fn gui_routes_reject_non_get_and_unknown_paths() {
        for method in ["POST", "PUT", "DELETE", "PATCH"] {
            let (status, content_type, body) = asset(method, "/").expect("route exists");
            assert_eq!(status, 405, "{method} /");
            assert_eq!(content_type, JSON);
            assert!(body.contains("method not allowed"));
            assert_eq!(asset(method, "/ui/app.js").unwrap().0, 405);
            assert_eq!(asset(method, "/ui/style.css").unwrap().0, 405);
        }
        // Paths outside the closed asset set fall through to the JSON API router.
        for path in ["/ui/", "/ui/other.js", "/ui/index.html", "/ui/app.js/extra", "/index.html", "/api/channels"] {
            assert!(asset("GET", path).is_none(), "{path} must not be a GUI route");
        }
    }

    #[test]
    fn gui_assets_are_self_contained_and_branded_opencapture() {
        for (name, body) in [("index.html", INDEX_HTML), ("i18n.js", I18N_JS), ("app.js", APP_JS), ("style.css", STYLE_CSS)] {
            // The W3C SVG namespace in the inline favicon data URI is an identifier, not a request.
            let normalized = body.replace("http://www.w3.org/2000/svg", "");
            for forbidden in [
                "http://", "https://", "@import", "@font-face",
                "url(http", "url(//", "src=\"//", "href=\"//", "src='//", "href='//",
            ] {
                assert!(
                    !normalized.contains(forbidden),
                    "{name} must not reference external resources ({forbidden})"
                );
            }
            let lower = body.to_lowercase();
            for brand in ["telestream", "lightspeed", "vantage", "nexus"] {
                assert!(!lower.contains(brand), "{name} must use OpenCapture branding only (found {brand})");
            }
            assert!(!lower.contains("innerhtml"), "{name} must not inject markup as HTML");
        }
        assert!(INDEX_HTML.contains("OpenCapture"));
        assert!(APP_JS.contains("OpenCapture"));
    }

    #[test]
    fn gui_navigation_and_live_capture_structure() {
        // 1) Top-level app bar: documented Capture app names plus SNMP and the OpenAPI link.
        for (slug, label) in [
            ("live-capture", "Live Capture"),
            ("tape-capture", "Tape Capture"),
            ("source-manager", "Source Manager"),
            ("group-portal", "Group Portal"),
            ("live-stream", "Live Stream"),
            ("system-settings", "System Settings"),
            ("live-stores", "Live Stores"),
            ("triggers", "Triggers"),
            ("snmp", "SNMP"),
        ] {
            assert!(INDEX_HTML.contains(&format!("data-app=\"{slug}\"")), "missing app nav {label}");
            assert!(INDEX_HTML.contains(&format!(">{label}</button>")), "missing app nav label {label}");
        }
        // Live Capture is the default app.
        assert!(INDEX_HTML.contains(
            "data-app=\"live-capture\" aria-controls=\"panel-live-capture\" aria-selected=\"true\""
        ));
        assert!(INDEX_HTML.contains("href=\"/api/openapi.json\""));
        for slug in [
            "live-capture", "tape-capture", "source-manager", "group-portal", "live-stream", "snmp",
        ] {
            assert!(APP_JS.contains(&format!("'{slug}'")), "app.js must know app {slug}");
        }

        // 2) Live Capture workbench: three panes with the documented panel names.
        for label in [
            "Selection Panel", "Channel Groups", "Status", "Channels",
            "Channel Previews", "Channel Display and Information", "Channel Status",
            "Workflows &amp; Jobs",
        ] {
            assert!(INDEX_HTML.contains(label), "Live Capture missing panel/label {label}");
        }
        assert!(INDEX_HTML.contains("aria-label=\"Selection Panel\""));
        assert!(INDEX_HTML.contains("aria-label=\"Channel Previews\""));
        assert!(INDEX_HTML.contains("aria-label=\"Channel Display and Information\""));
        assert!(INDEX_HTML.contains("aria-label=\"Status\""));
        assert!(INDEX_HTML.contains("id=\"channel-status-body\""));

        // Channel cards carry Program / Encode / Preview chips and the four channel actions.
        for token in ["Program", "Encode", "Preview", "pipe-chip", "pipeline-chips"] {
            assert!(APP_JS.contains(token), "channel cards missing {token}");
        }
        for action in ["record", "stop", "complete", "reset"] {
            assert!(APP_JS.contains(&format!("'{action}'")), "channel actions missing {action}");
        }
        for toolbar in ["Record All", "Stop All", "Name Filter", "Sort"] {
            assert!(INDEX_HTML.contains(toolbar), "Channel Previews toolbar missing {toolbar}");
        }

        // Record dialog: real Base Name + Timed Recording options mapped to POST /api/channels/{id}/record.
        assert!(INDEX_HTML.contains("id=\"record-dialog\""));
        for field in [
            "Channel Name(s)", "Base Name", "Timed Recording", "Start (Timecode)",
            "Stop (Timecode)", "Duration", "Record Duration", "Ignore Discontinuity",
        ] {
            assert!(INDEX_HTML.contains(field), "Record dialog missing field {field}");
        }
        for id in [
            "record-base-name", "record-timed", "record-start", "record-stop",
            "record-duration", "record-record-duration", "record-ignore-disc",
        ] {
            assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "Record dialog missing control {id}");
        }
        assert!(INDEX_HTML.contains("≤60 s"));
        assert!(INDEX_HTML.contains("next day / +24 h"));
        assert!(INDEX_HTML.contains("/api/channels/{id}/record"));
        assert!(INDEX_HTML.contains("Timed Recording is not active for Recurring Segment channels."));
        assert!(APP_JS.contains("openRecordDialog([id], 'single')"));
        assert!(APP_JS.contains("showModal()"));
        for token in ["base_name", "timed", "start_timecode", "stop_timecode", "duration_secs", "ignore_discontinuity"] {
            assert!(APP_JS.contains(token), "Record dialog JS must send {token}");
        }
        // Record dialog carries real Primary/Secondary Output Location fields, Disable Cue and
        // base name; no disabled placeholder fields remain in the dialog markup.
        let dialog_html = &INDEX_HTML[INDEX_HTML.find("id=\"record-dialog\"").unwrap()..];
        for id in ["record-primary-output", "record-secondary-output", "record-disable-cue"] {
            assert!(dialog_html.contains(&format!("id=\"{id}\"")), "Record dialog missing control {id}");
        }
        for label in ["Primary Output Location", "Secondary Output Location", "Disable Cue"] {
            assert!(dialog_html.contains(label), "Record dialog missing label {label}");
        }
        for token in ["primary_output", "secondary_output", "disable_cue"] {
            assert!(APP_JS.contains(token), "Record dialog JS must send {token}");
        }
        assert!(!dialog_html.contains("documented placeholders"));

        // Live Capture depth: previews, gang menu, audio meters, timecode source, job counts.
        for label in [
            "Gang", "Gang All", "Ungang All", "Record Ganged", "Stop Ganged", "Record Ganged Custom",
            "Preferences",
        ] {
            assert!(INDEX_HTML.contains(label), "Live Capture missing feature label {label}");
        }
        for id in ["gang-menu", "btn-preferences", "channel-options-dialog", "confirm-dialog", "resource-alert"] {
            assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "Live Capture missing dialog/control {id}");
        }
        for token in [
            "Timecode Source", "Analog LTC", "RS422", "Computer Clock", "Gang Recording",
            "Audio Meters and Controls", "Source File Selections", "Video Details", "Audio Details",
            "Record Options", "Channel Options",
        ] {
            assert!(APP_JS.contains(token), "Live Capture JS missing {token}");
        }
        for token in [
            "'/preview'", "'/options'", "'/api/channels/gang'", "queued_jobs", "failed_jobs",
            "audio_pair", "audio_muted", "renderAudioMeters", "slate.svg?v=", "record-options",
        ] {
            assert!(APP_JS.contains(token) || INDEX_HTML.contains(&token.trim_matches('\'')), "Live Capture wiring missing {token}");
        }

        // Preferences / Notification Settings / typed System Settings.
        for id in [
            "settings-rtmp-port", "settings-preview-min", "settings-preview-max", "settings-advanced-mode",
            "advanced-mode-toggle", "preferences-form", "pref-confirm-start", "pref-confirm-stop",
            "pref-immediate-start", "pref-immediate-stop", "notifications-form", "notif-enabled",
            "notif-drive", "notif-disk-high", "notif-disk-crit", "notif-cpu-high", "notif-cpu-crit",
            "notif-gpu-util-high", "notif-gpu-util-crit", "notif-gpu-mem-high", "notif-gpu-mem-crit",
            "notif-mem-high", "notif-mem-crit", "notif-nic-high", "notif-nic-crit", "notif-status",
        ] {
            assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "Settings missing control {id}");
        }
        for label in [
            "Prompt for Confirmation Before Starting Recordings", "Prompt for Confirmation Before Stopping Recordings",
            "Enable Immediate Ganged Start", "Enable Immediate Ganged Stop",
            "Enable System Resource Notifications", "File Drive", "High Disk Usage Threshold",
            "Critical Disk Usage Threshold", "High CPU Usage Threshold", "Critical CPU Usage Threshold",
            "High GPU Utilization Threshold", "High GPU Memory Threshold", "High Memory Usage Threshold",
            "High NIC Utilization Threshold", "Advanced Mode", "RTMP listener port",
        ] {
            assert!(INDEX_HTML.contains(label), "Settings missing feature label {label}");
        }
        for token in ["'/api/notifications/status'", "confirm_before_start", "immediate_ganged_start", "applyAdvancedMode"] {
            assert!(APP_JS.contains(token), "Settings JS missing {token}");
        }

        // Tape Capture depth: Clip panel, Tapes/Clips lists, Clip Log toolbar, Preview Player.
        for id in [
            "clip-log", "clip-form", "clip-name", "clip-mark-in", "clip-mark-out", "clip-duration",
            "clip-duration-lock", "clip-metadata", "clip-log-text", "tapes-body", "clips-body",
            "tape-new-form", "btn-clip-order", "btn-capture-clips", "btn-whole-tape",
            "btn-edl-export", "btn-edl-import", "tape-capture-dialog", "order-dialog", "edl-dialog",
            "tape-preview", "tape-timecode", "tape-audio-meters", "vtr-shortcuts",
        ] {
            assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "Tape Capture missing control {id}");
        }
        for label in [
            "Clip panel", "Clip Name", "Mark In", "Mark Out", "Duration", "Duration Lock",
            "Tapes", "Clips On Tape", "Set Clip Order", "Whole Tape Capture", "Capture Clips",
            "Import EDL", "Export EDL", "Preview Player", "Timecode Override", "VTR controls",
        ] {
            assert!(INDEX_HTML.contains(label), "Tape Capture missing label {label}");
        }
        for token in [
            "'/api/tape/tapes'", "'/api/tape/clips'", "'/api/tape/order'", "'/api/tape/edl'",
            "'/api/tape/edl/import'", "'/api/tape/capture/whole'", "'/api/tape/capture/clips'",
            "duration_locked", "Whole Tape Capture", "Capture Clips", "fmtTc",
        ] {
            assert!(APP_JS.contains(token), "Tape Capture JS missing {token}");
        }

        // Follow-up depth: real audio source chip, action editor tabs/outputs/tape settings,
        // multi-tape resume prompt and active group connection probing.
        for id in [
            "action-editor", "action-editor-workflow", "action-editor-name", "action-editor-action",
            "action-editor-tabs", "action-editor-save", "ae-program-source", "ae-cue-mode",
            "ae-trigger-kind", "ae-stitch-base", "ae-burn-enable", "ae-burn-transparency",
            "ae-labels", "ae-program-vars", "ae-tape-vars", "tape-resume-prompt",
            "tape-resume-text", "btn-tape-resume", "btn-tape-advance-run", "tape-multi-tape",
            "tape-multi-tape-note",
        ] {
            assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "follow-up UI missing control {id}");
        }
        for label in [
            "Action Editor", "Tertiary Output", "Primary Output", "Secondary Output",
            "Tape Action Settings (23)", "Pre-Roll Duration", "Post-Roll Duration",
            "Discontinuity Threshold", "RS422 Time Code Delay", "Stitch Clip Base Name",
            "Stitch Behavior", "Time Code Burn-in Filter", "Timecode Transparency",
            "Multi-tape capture", "WaitingForTape", "Discontinuity Cooldown", "Rewind Tape",
            "Stitch Clips", "Disable Tape Reel Name",
        ] {
            assert!(INDEX_HTML.contains(label), "follow-up Action Editor/Tape UI missing label {label}");
        }
        for token in [
            "Filename Pattern", "Base Name", "Workflow Name", "Source Name", "Variable",
            "Date", "Time", "mmm", "Segment Duration", "Gops Per Segment", "Highres Bitrate",
            "Webproxy Bitrate", "Audio Bitrate", "Audio Channels", "Audio Mapping",
            "JPEG Quality", "SRT Output Mode", "Server", "Password", "Caller", "Listener",
            "Rendezvous", "'/api/filename/tokens'", "'/api/filename/preview'",
            "'/api/tape/capture/runs'", "waiting_for_tape", "multi_tape", "'/probe'",
            "Probe Connection", "group-probe-btn", "Audio source", "audio.media_path",
            "renderTapeResumePrompt", "runTapeAction", "loadWorkflowIntoActionEditor",
            "refreshOutputPatternPreview", "buildOutputEditor",
            "'/api/output-templates'", "loadOutputTemplates", "refreshOutputTemplateSelects",
            "'/api/output-templates/from-workflow/'", "refreshLegacyConfigSelect", "ot-legacy-import",
            "'/api/burn-in/render'", "ae-burn-render", "msg-burn-in",
            "template_id", "'cancel'", "probe_mode", "probe_interval_secs", "fallback",
        ] {
            assert!(APP_JS.contains(token), "follow-up console JS missing {token}");
        }
        for id in [
            "output-templates-panel", "ot-form", "ot-name", "ot-container", "ot-video-codec",
            "ot-video-bitrate", "ot-resolution", "ot-audio-codec", "ot-audio-bitrate",
            "ot-audio-channels", "ot-save", "ot-body", "ot-count", "btn-tape-cancel-run",
            "group-probe-mode", "group-probe-interval",
            "ot-legacy-workflow", "ot-legacy-clear", "ot-legacy-import", "ot-legacy-preview",
            "ae-burn-media", "ae-burn-output", "ae-burn-text", "ae-burn-render", "msg-burn-in",
        ] {
            assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "final follow-up UI missing control {id}");
        }
        for label in [
            "Output Configurations", "Config Name", "Video Codec", "Video Bitrate",
            "Resolution (WIDTHxHEIGHT)", "Audio Codec", "Audio Bitrate", "Audio Channels",
            "Probe Mode", "Probe Poll Interval", "Cancel Run", "GET /live/Test",
            "Legacy Inline Configurations", "Convert to Templates", "Render Burn-in",
        ] {
            assert!(INDEX_HTML.contains(label), "final follow-up UI missing label {label}");
        }

        // Group Portal details, users CRUD, export/import.
        for id in [
            "group-detail", "groups-export-btn", "groups-import-btn", "group-import-dialog",
            "group-import-text",
        ] {
            assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "Group Portal missing control {id}");
        }
        for token in [
            "'/api/groups/export'", "'/api/groups/import'", "/users/", "Group Details",
            "Extra Servers", "Inactive Specifications", "Manage Users", "Open Source", "guserAction",
            "group-user-name", "group-user-role", "group-users-body",
        ] {
            assert!(APP_JS.contains(token) || INDEX_HTML.contains(&token.trim_matches('\'')), "Group Portal JS missing {token}");
        }

        // Channel Groups are derived from channels and filter Channel Previews; previews use the SVG slate.
        assert!(INDEX_HTML.contains("id=\"selection-groups\""));
        assert!(INDEX_HTML.contains("id=\"group-filter-clear\""));
        assert!(!INDEX_HTML.contains("New Channel Group"));
        assert!(APP_JS.contains("'/api/channel-groups'"));
        assert!(APP_JS.contains("state.activeGroupKey"));
        assert!(APP_JS.contains("'/slate.svg?v='"));
        assert!(INDEX_HTML.contains("Channel Display and Information"));

        // 3) Source Manager workspace: Sources, System Settings, Live Stores, Triggers.
        for view in ["sources", "settings", "stores", "triggers"] {
            assert!(INDEX_HTML.contains(&format!("data-source-view=\"{view}\"")), "missing source view {view}");
            assert!(INDEX_HTML.contains(&format!("data-source-view-panel=\"{view}\"")), "missing source view panel {view}");
        }
        assert!(INDEX_HTML.contains("Configure Source"));
        assert!(INDEX_HTML.contains("id=\"srt-defaults\""));
        assert!(INDEX_HTML.contains("id=\"sources-grid\""));
        assert!(INDEX_HTML.contains("id=\"source-defs-body\""));
        assert!(INDEX_HTML.contains("System Settings"));
        assert!(INDEX_HTML.contains("Live Stores"));
        assert!(INDEX_HTML.contains("Triggers"));

        // Configure Source forms per source type are generated from GET /api/source-types defaults.
        for spec in [
            "Configure Source - SDI",
            "Configure Source - Transport Stream",
            "Configure Source - RTMP",
            "Configure Source - SRT",
            "Configure Source - NDI",
            "Configure Source - ST 2110",
        ] {
            assert!(APP_JS.contains(spec), "app.js missing config source {spec}");
        }
        for field in [
            "SRT Buffer Size", "SRT Latency", "SRT Flow Control", "Multicast Group IP Address",
            "Max Audio Streams", "Node Port", "Connection Port", "Registry API Version",
            "RTMP Listener Port", "Input Port", "NDI Discovery Port", "Stream Name",
            "Enable SSM", "TS over RTP", "Force 8-Bit Video", "Max Time-Shift (seconds)",
        ] {
            assert!(APP_JS.contains(field), "missing Configure Source field label {field}");
        }
        for token in ["POST /api/source-defs", "PUT /api/source-defs/", "data-cfg-key"] {
            assert!(APP_JS.contains(token) || INDEX_HTML.contains(token), "Source definitions wiring missing {token}");
        }
        // System Settings persists live_stream_url + storage thresholds.
        for id in ["settings-form", "settings-live-url", "settings-warn", "settings-critical", "settings-expiry", "msg-settings"] {
            assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "System Settings missing {id}");
        }
        assert!(INDEX_HTML.contains("POST /api/settings"));
        assert!(!INDEX_HTML.contains("settings are not persisted"));
        // Live Stores CRUD form + list.
        for id in ["store-form", "store-name", "store-location", "store-alias", "store-used", "stores-body", "msg-store"] {
            assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "Live Stores missing {id}");
        }
        assert!(APP_JS.contains("'/api/stores'"));
        assert!(APP_JS.contains("disk_state"));
        assert!(APP_JS.contains("used_pct"));

        // Documented service ports / preview range in System Settings.
        for value in ["15000", "8090", "8084", "1024", "65534", "1935", "4212", "3215", "8089", "17000", "19000"] {
            assert!(INDEX_HTML.contains(value), "System Settings missing reference value {value}");
        }

        // 4) Tape Capture, Group Portal and streaming service are functional panels — no placeholder banners/buttons.
        assert_eq!(INDEX_HTML.matches("Not available in this build").count(), 0);
        assert!(!INDEX_HTML.contains("Planned ·"));
        assert!(!INDEX_HTML.contains("not available in this build"));
        assert!(!INDEX_HTML.contains("type=\"button\" disabled"));
        assert!(!INDEX_HTML.contains("type=\"submit\" disabled"));

        // Tape Capture: Tape workflows (create/edit/run/delete) + tape jobs.
        for id in [
            "tape-form", "tape-name", "tape-source", "tape-trigger", "tape-segment", "tape-outputs",
            "tape-submit", "tape-workflows-body", "tape-jobs-body", "tape-cancel-edit",
        ] {
            assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "Tape Capture missing {id}");
        }
        for token in ["'/api/workflows?action=Tape'", "'/api/jobs?action=Tape'", "actions: ['Tape']", "workflowRow(w, true)"] {
            assert!(APP_JS.contains(token), "Tape Capture JS missing {token}");
        }
        // Group Portal: real CRUD with users/roles.
        for id in ["group-form", "group-name", "group-address", "group-port", "group-users", "group-submit", "groups-body"] {
            assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "Group Portal missing {id}");
        }
        for token in ["'/api/groups'", "/api/groups/", "PUT"] {
            assert!(APP_JS.contains(token), "Group Portal JS missing {token}");
        }
        // streaming service: settings entry + open link + managed-by note.
        for id in ["panel-live-stream", "live-stream-open", "live-stream-url", "stream-form", "live-stream-info"] {
            assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "Live Stream missing {id}");
        }
        assert!(INDEX_HTML.contains("OpenCapture Stream"));
        assert!(INDEX_HTML.contains("live_stream_url"));
        assert!(INDEX_HTML.contains("localhost:8089"));
        assert!(APP_JS.contains("live_stream_url"));
        assert!(APP_JS.contains("renderLiveStream"));
    }

    #[test]
    fn gui_reference_panels_mirror_core_defaults() {
        use crate::{mimir, rules, storage};

        // Live Stores view reflects src/storage.rs constants.
        assert!(INDEX_HTML.contains(storage::DEFAULT_LIVE_STORE_DRIVE), "default live store drive missing");
        assert!(INDEX_HTML.contains(&format!("{}% used", storage::DEFAULT_WARN_PCT)));
        assert!(INDEX_HTML.contains(&format!("{}% used", storage::DEFAULT_CRITICAL_PCT)));
        assert!(INDEX_HTML.contains(&format!("{} hours", storage::DEFAULT_JOB_EXPIRY_HOURS)));
        assert!(INDEX_HTML.contains("UNC"));
        assert!(INDEX_HTML.contains("1–100"));

        // Triggers view reflects engine/reference defaults (own values + documented ports).
        assert!(INDEX_HTML.contains(&format!("{} queued jobs per host", mimir::MAX_WEB_SERVICE_QUEUE)));
        assert!(INDEX_HTML.contains(&format!(
            "{}–{} min",
            rules::RECURRING_MIN_MINUTES, rules::RECURRING_MAX_MINUTES
        )));
        assert!(INDEX_HTML.contains("15 min–9 h"));
        assert!(INDEX_HTML.contains("17000"));
        assert!(INDEX_HTML.contains("19000"));
        for trigger in ["Manual", "DAI", "RecurringSegment", "CalDav", "WebService"] {
            assert!(INDEX_HTML.contains(trigger), "Triggers view missing {trigger}");
        }

        // Configure Source forms bind the defaults from GET /api/source-types.
        for key in [
            "latency_ms", "buffer_bytes", "flow_control_packets", "multicast_ip", "port",
            "enable_ssm", "ts_over_rtp", "stream_name", "force_8bit_video", "max_time_shift_secs",
            "nmos", "max_audio_streams", "stream", "input_port", "listener_port",
            "discovery_port", "registry_api_version", "node_port", "connection_port",
        ] {
            assert!(APP_JS.contains(key), "app.js must bind source default key {key}");
        }

        // New APIs are called by the console: source defs, stores, groups, settings, channel groups, slate.
        for token in [
            "'/api/source-defs'", "'/api/stores'", "'/api/groups'", "'/api/settings'",
            "'/api/channel-groups'", "/slate.svg", "'/api/workflows?action=Tape'",
            "'/api/jobs?action=Tape'", "record-base-name", "jobTimingText",
            "source-defs-body", "stores-body", "groups-body", "tape-workflows-body",
            "tape-jobs-body", "live-stream-open", "settings-form",
        ] {
            assert!(APP_JS.contains(token) || INDEX_HTML.contains(&token.trim_matches('\'')), "console missing wiring {token}");
        }

        // Default streaming service URL is served from settings, not hard-coded into the assets.
        assert!(INDEX_HTML.contains("localhost:8089"));
        assert!(!INDEX_HTML.contains(crate::settings::DEFAULT_LIVE_STREAM_URL));
        assert!(!APP_JS.contains(crate::settings::DEFAULT_LIVE_STREAM_URL));
    }
}
