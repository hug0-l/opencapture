//! OpenAPI 3.1 contract for the OpenCapture HTTP JSON API.
//!
//! Decision LC-01 (cleanroom-spec/96-unknowns-register.md): OpenCapture publishes
//! its own OpenAPI 3.1 contract describing the REST endpoints implemented in
//! `src/http.rs` (documented port defaults 15000/17000/19000/action port).
use serde_json::{json, Value};

pub const OPENAPI_VERSION: &str = "3.1.0";
pub const INFO_TITLE: &str = "OpenCapture API";

fn json_response(description: &str) -> Value {
    json!({
        "description": description,
        "content": {
            "application/json": {
                "schema": { "type": "object" }
            }
        }
    })
}

fn svg_response(description: &str) -> Value {
    json!({
        "description": description,
        "content": {
            "image/svg+xml": {
                "schema": { "type": "string" }
            }
        }
    })
}

fn json_body_schema(required: bool, schema: Value) -> Value {
    json!({
        "required": required,
        "content": {
            "application/json": { "schema": schema }
        }
    })
}

fn id_param(name: &str, description: &str) -> Value {
    json!({
        "name": name,
        "in": "path",
        "required": true,
        "description": description,
        "schema": { "type": "integer", "format": "int64", "minimum": 1 }
    })
}

fn string_path_param(name: &str, description: &str) -> Value {
    json!({
        "name": name,
        "in": "path",
        "required": true,
        "description": description,
        "schema": { "type": "string" }
    })
}

fn action_query_param() -> Value {
    json!({
        "name": "action",
        "in": "query",
        "required": false,
        "description": "Optional workflow action filter (Capture, Tape, Push, Deploy)",
        "schema": { "type": "string", "enum": ["Capture", "Tape", "Push", "Deploy"] }
    })
}

/// Build the OpenAPI 3.1 JSON document for the OpenCapture HTTP routes.
pub fn document() -> Value {
    json!({
        "openapi": OPENAPI_VERSION,
        "info": {
            "title": INFO_TITLE,
            "version": env!("CARGO_PKG_VERSION"),
            "description": "OpenCapture clean-room REST contract: channels, jobs, sources, source definitions, Live Stores (usage, policies, status, bounded cleanup), persisted triggers (CRUD, deterministic evaluation, metrics/audit), Group Portal groups, settings, channel groups, slates, SNMP view, workflows and source types.",
            "license": { "name": "Apache-2.0" }
        },
        "servers": [
            {
                "url": "http://127.0.0.1:17000",
                "description": "Live Capture default Web Service trigger port (LC-NET); other documented defaults: 15000 Source REST, 19000 Recurring Segment, or the Capture action port."
            }
        ],
        "paths": {
            "/health": {
                "get": {
                    "summary": "Liveness probe",
                    "responses": { "200": json_response("Service is healthy") }
                }
            },
            "/api/version": {
                "get": {
                    "summary": "Product name and version",
                    "responses": { "200": json_response("Version info") }
                }
            },
            "/api/sources": {
                "get": {
                    "summary": "List channel-bound sources with workflow, trigger and state",
                    "responses": { "200": json_response("Source/channel bindings") }
                }
            },
            "/api/channels": {
                "get": {
                    "summary": "List capture channels",
                    "responses": { "200": json_response("Channels") }
                },
                "post": {
                    "summary": "Create a capture channel",
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": {
                                "schema": {
                                    "type": "object",
                                    "required": ["name", "source", "trigger"],
                                    "properties": {
                                        "name": { "type": "string", "description": "Channel/workflow name (no prohibited characters)" },
                                        "source": { "type": "string", "description": "Source name (no prohibited characters)" },
                                        "trigger": {
                                            "type": "string",
                                            "enum": ["Manual", "DAI", "RecurringSegment", "CalDav", "WebService"]
                                        },
                                        "segment_minutes": {
                                            "type": "integer",
                                            "minimum": 0,
                                            "description": "Required for RecurringSegment (5..=480 minutes); 0 for other triggers"
                                        },
                                        "capture_input": {
                                            "type": ["string", "null"],
                                            "description": "Optional capture binding: ffmpeg input (local file, URL, or lavfi:<filtergraph>) started automatically when the channel records"
                                        },
                                        "capture_out": {
                                            "type": ["string", "null"],
                                            "description": "Optional output file for the bound ingest worker (default data/captures/channel-<id>.ts)"
                                        },
                                        "capture_seconds": {
                                            "type": ["number", "null"],
                                            "minimum": 0.1,
                                            "maximum": 86400,
                                            "description": "Optional bounded capture duration in seconds"
                                        }
                                    }
                                }
                            }
                        }
                    },
                    "responses": {
                        "201": json_response("Channel created ({ok, id, channel})"),
                        "400": json_response("Invalid JSON, invalid field, bad trigger or invalid recurring segment minutes"),
                        "409": json_response("Duplicate channel name")
                    }
                }
            },
            "/api/channels/{id}": {
                "get": {
                    "summary": "Fetch one capture channel",
                    "parameters": [id_param("id", "Channel id")],
                    "responses": {
                        "200": json_response("Channel"),
                        "400": json_response("Bad channel id"),
                        "404": json_response("Channel not found")
                    }
                },
                "put": {
                    "summary": "Update a channel's optional capture binding (capture_input, capture_out, capture_seconds); null or blank clears a field",
                    "parameters": [id_param("id", "Channel id")],
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "description": "Partial update; at least one capture field must be present",
                        "properties": {
                            "capture_input": { "type": ["string", "null"], "description": "ffmpeg input (file, URL, or lavfi:<spec>); null/blank clears" },
                            "capture_out": { "type": ["string", "null"], "description": "Output file path; null/blank clears" },
                            "capture_seconds": { "type": ["number", "null"], "minimum": 0.1, "maximum": 86400, "description": "Bounded capture duration; null clears" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Updated channel ({ok, id, channel})"),
                        "400": json_response("Bad channel id, invalid body, or no capture field supplied"),
                        "404": json_response("Channel not found")
                    }
                }
            },
            "/api/channels/{id}/{action}": {
                "post": {
                    "summary": "Operate a channel (record, stop, complete, reset, queue, fail, resume)",
                    "parameters": [
                        id_param("id", "Channel id"),
                        {
                            "name": "action",
                            "in": "path",
                            "required": true,
                            "description": "Channel control verb",
                            "schema": {
                                "type": "string",
                                "enum": ["record", "stop", "complete", "reset", "queue", "fail", "resume"]
                            }
                        }
                    ],
                    "requestBody": json_body_schema(false, json!({
                        "type": "object",
                        "description": "Optional body for record/queue",
                        "properties": {
                            "base_name": { "type": "string", "description": "Job base name persisted on the created job (prohibited path characters rejected)" },
                            "timed": { "type": "boolean", "description": "Timed recording toggle; requires start_timecode; not active for RecurringSegment channels" },
                            "start_timecode": { "type": "string", "description": "HH:MM:SS:FF start timecode (timed recording)" },
                            "stop_timecode": { "type": "string", "description": "HH:MM:SS:FF exclusive Mark-OUT timecode (timed recording)" },
                            "duration_secs": { "type": "integer", "minimum": 1, "description": "Record Duration in seconds; overrides stop_timecode" },
                            "ignore_discontinuity": { "type": "boolean" },
                            "primary_output": { "type": "string", "description": "Primary Output Location override persisted on the job" },
                            "secondary_output": { "type": "string", "description": "Secondary Output Location override persisted on the job" },
                            "disable_cue": { "type": "boolean", "description": "Per-channel Cue bypass persisted on the job" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Updated channel state and created job ({ok, job, state, base_name, timed, ...})"),
                        "400": json_response("Bad channel id or invalid record body"),
                        "404": json_response("Channel or action not found"),
                        "409": json_response("Illegal state transition")
                    }
                }
            },
            "/api/channels/{id}/dai": {
                "post": {
                    "summary": "Feed one SCTE-104 marker (segmentation_type_id, event_id) to the channel's stateful DaiTrigger; Start on a Waiting channel starts recording, Stop on a Recording channel stops it",
                    "parameters": [id_param("id", "Channel id")],
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "description": "DAI rules (rules_xml, xml, rules or a rules array; may be omitted after the first call to reuse stored rules) plus the SCTE-104 marker",
                        "properties": {
                            "xml": { "type": "string", "description": "DAI rules XML" },
                            "rules_xml": { "type": "string", "description": "DAI rules XML" },
                            "rules": { "description": "Rules XML text or array of rule objects" },
                            "segmentation_type_id": { "type": "integer", "minimum": 0, "maximum": 65535, "default": 0 },
                            "event_id": { "type": "integer", "minimum": 0, "default": 0 },
                            "extracted": { "description": "Optional extracted variable hint (accepted for compatibility)" },
                            "duration": { "type": "number", "minimum": 0 }
                        }
                    })),
                    "responses": {
                        "200": json_response("Match result with channel action ({matched, action, rule_index, extracted, rule, recording, armed_event_id, applied, job, job_state, state})"),
                        "400": json_response("Bad channel id, body, rules or marker numbers"),
                        "404": json_response("Channel not found")
                    }
                }
            },
            "/api/channels/{id}/caldav/event": {
                "post": {
                    "summary": "CalDAV calendar event intake: validate duration 15..=540 min and the 1 h queue window; start the channel now (event_start_secs <= now) or queue a scheduled job until tick_time starts it",
                    "parameters": [id_param("id", "Channel id")],
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["event_start_secs", "duration_minutes"],
                        "properties": {
                            "event_start_secs": { "type": "integer", "minimum": 0, "description": "Unix epoch seconds of the calendar event start" },
                            "duration_minutes": { "type": "integer", "minimum": 0, "description": "Event duration; valid 15..=540 minutes" },
                            "now_secs": { "type": "number", "minimum": 0, "description": "Optional current Unix epoch seconds (defaults to the system clock)" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Allowed ({ok, allowed, action: started|queued, state, job, job_state, ...})"),
                        "400": json_response("Bad channel id or invalid body/number field"),
                        "404": json_response("Channel not found"),
                        "409": json_response("Event rejected (duration out of range, outside the 1 h queue window) or channel cannot start ({error, reason, allowed, duration_valid, queue_window_allows})")
                    }
                }
            },
            "/api/channels/{id}/slate.svg": {
                "get": {
                    "summary": "Generated preview slate for a channel (own SVG artwork: name, source, trigger, state)",
                    "parameters": [id_param("id", "Channel id")],
                    "responses": {
                        "200": svg_response("SVG channel slate"),
                        "400": json_response("Bad channel id"),
                        "404": json_response("Channel not found"),
                        "405": json_response("Method not allowed")
                    }
                }
            },
            "/api/channel-groups": {
                "get": {
                    "summary": "Derived channel groups: All Channels, per trigger kind, per source name",
                    "responses": { "200": json_response("Groups with channel_ids and count") }
                }
            },
            "/api/jobs": {
                "get": {
                    "summary": "List capture jobs (base name, state, timing options); optionally filter by workflow action",
                    "parameters": [action_query_param()],
                    "responses": { "200": json_response("Jobs"), "400": json_response("Unknown action filter") }
                }
            },
            "/api/snmp": {
                "get": {
                    "summary": "SNMP MIB object/notification view (exact OIDs)",
                    "responses": { "200": json_response("SNMP view") }
                }
            },
            "/api/snmp/traps": {
                "get": {
                    "summary": "SNMP trap catalog: the 3 MIB notifications with trap OID, varbind OID order and example event JSON",
                    "responses": { "200": json_response("Trap catalog ({traps, count})") }
                }
            },
            "/api/snmp/traps/preview": {
                "post": {
                    "summary": "Build a TrapEvent from a kind (los/encoder/disk) and return its varbind JSON (TrapEvent::to_json)",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["kind", "server_name"],
                        "properties": {
                            "kind": { "type": "string", "enum": ["los", "encoder", "disk"] },
                            "server_name": { "type": "string" },
                            "subject": { "type": "string", "description": "Source name (los) or encoder name (encoder)" },
                            "state": { "oneOf": [{ "type": "boolean" }, { "type": "string" }], "description": "Boolean true/false for los/encoder; Low/Critical/Exhausted for disk" },
                            "lost": { "type": "boolean", "description": "Loss-of-signal flag (los)" },
                            "failed": { "type": "boolean", "description": "Encoder-failed flag (encoder)" },
                            "disk_state": { "type": "string", "enum": ["Low", "Critical", "Exhausted"] },
                            "timestamp_ms": { "type": "integer", "minimum": 0, "default": 0 }
                        }
                    })),
                    "responses": {
                        "200": json_response("TrapEvent JSON ({kind, trapOid, timestampMs, varbinds})"),
                        "400": json_response("Invalid kind or field")
                    }
                }
            },
            "/api/snmp/traps/send": {
                "post": {
                    "summary": "Encode a TrapEvent as an SNMPv2c Trapv2 PDU (sysUpTime.0, snmpTrapOID.0 + MIB varbinds) and send it over UDP to target (default 127.0.0.1:162)",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["kind"],
                        "properties": {
                            "kind": { "type": "string", "enum": ["los", "encoder", "disk"] },
                            "target": { "type": "string", "default": "127.0.0.1:162", "description": "UDP host:port of the trap receiver" },
                            "community": { "type": "string", "description": "SNMPv2c community (defaults to the agent community)" },
                            "server_name": { "type": "string", "description": "Defaults to the agent server_name" },
                            "subject": { "type": "string", "description": "Source name (los) or encoder name (encoder)" },
                            "state": { "oneOf": [{ "type": "boolean" }, { "type": "string" }] },
                            "lost": { "type": "boolean" },
                            "failed": { "type": "boolean" },
                            "disk_state": { "type": "string", "enum": ["Low", "Critical", "Exhausted"] },
                            "timestamp_ms": { "type": "integer", "minimum": 0, "default": 0, "description": "Encoded as sysUpTime.0 TimeTicks" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Trap sent ({ok, sent, bytes_sent, target, community, trapOid, kind, varbinds, trap})"),
                        "400": json_response("Invalid kind, field or target"),
                        "502": json_response("UDP send failed")
                    }
                }
            },
            "/api/snmp/agent": {
                "get": {
                    "summary": "Own SNMPv2c agent config/status: bind, port, community, enabled, server_name, running, bound, counters, 26-object MIB catalog and current scalar values",
                    "responses": { "200": json_response("Agent status") }
                },
                "post": {
                    "summary": "Configure/start/stop the own SNMPv2c UDP agent (defaults bind 127.0.0.1, port 163, community public); starts or restarts the loopback UDP listener when enabled",
                    "requestBody": json_body_schema(false, json!({
                        "type": "object",
                        "properties": {
                            "bind": { "type": "string", "default": "127.0.0.1", "description": "IP address to bind" },
                            "port": { "type": "integer", "minimum": 1, "maximum": 65535, "default": 163 },
                            "community": { "type": "string", "default": "public" },
                            "enabled": { "type": "boolean", "default": false },
                            "server_name": { "type": "string", "default": "opencapture", "description": "liveStCfgServerName scalar" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Agent status after applying the config"),
                        "400": json_response("Invalid body or field"),
                        "409": json_response("Cannot bind the configured UDP address (agent left stopped)")
                    }
                }
            },
            "/api/dai/rules/parse": {
                "post": {
                    "summary": "Parse DAI rules XML (raw text or {xml}) into DaiRule JSON",
                    "requestBody": json_body_schema(true, json!({
                        "oneOf": [
                            { "type": "string", "description": "Rules XML text" },
                            {
                                "type": "object",
                                "properties": {
                                    "xml": { "type": "string" },
                                    "rules_xml": { "type": "string" },
                                    "rules": { "description": "Rules XML text or array of rule objects" }
                                }
                            }
                        ]
                    })),
                    "responses": {
                        "200": json_response("Parsed rules ({ok, count, rules})"),
                        "400": json_response("Invalid rules XML or body")
                    }
                }
            },
            "/api/dai/match": {
                "post": {
                    "summary": "Feed one SCTE-104 marker to DaiTrigger::on_marker and return the matched rule/action",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "properties": {
                            "xml": { "type": "string", "description": "DAI rules XML" },
                            "rules_xml": { "type": "string", "description": "Alias for xml" },
                            "rules": { "description": "Rules XML text or array of rule objects" },
                            "segmentation_type_id": { "type": "integer", "minimum": 0, "maximum": 65535 },
                            "event_id": { "type": "integer", "minimum": 0 },
                            "duration": { "type": "number", "minimum": 0 },
                            "extracted": { "description": "Optional extracted variable hint (accepted for compatibility)" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Match result ({matched, action, rule_index, extracted, rule, recording, armed_event_id})"),
                        "400": json_response("Invalid body, rules or marker numbers")
                    }
                }
            },
            "/api/workflows": {
                "get": {
                    "summary": "List workflow JSON documents; optionally filter by action (e.g. ?action=Tape)",
                    "parameters": [action_query_param()],
                    "responses": { "200": json_response("Workflows"), "400": json_response("Unknown action filter") }
                },
                "post": {
                    "summary": "Create a workflow from a JSON document (LC-08 schema)",
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": {
                                "schema": { "type": "object" }
                            }
                        }
                    },
                    "responses": {
                        "201": json_response("Workflow created"),
                        "400": json_response("Invalid JSON, schema error or duplicate name")
                    }
                }
            },
            "/api/workflows/{id}": {
                "get": {
                    "summary": "Fetch one workflow document",
                    "parameters": [id_param("id", "Workflow id")],
                    "responses": {
                        "200": json_response("Workflow document"),
                        "400": json_response("Bad workflow id"),
                        "404": json_response("Workflow not found")
                    }
                },
                "put": {
                    "summary": "Replace a workflow document in place (same id; validated like creation)",
                    "parameters": [id_param("id", "Workflow id")],
                    "requestBody": json_body_schema(true, json!({ "type": "object" })),
                    "responses": {
                        "200": json_response("Workflow updated ({ok, id, workflow})"),
                        "400": json_response("Invalid JSON or schema error"),
                        "404": json_response("Workflow not found"),
                        "409": json_response("Workflow name already used by another workflow")
                    }
                },
                "delete": {
                    "summary": "Delete a workflow document",
                    "parameters": [id_param("id", "Workflow id")],
                    "responses": {
                        "200": json_response("Workflow deleted"),
                        "400": json_response("Bad workflow id"),
                        "404": json_response("Workflow not found")
                    }
                }
            },
            "/api/workflows/{id}/run": {
                "post": {
                    "summary": "Run a workflow, optionally with a base_name",
                    "parameters": [id_param("id", "Workflow id")],
                    "requestBody": {
                        "required": false,
                        "content": {
                            "application/json": {
                                "schema": {
                                    "type": "object",
                                    "properties": { "base_name": { "type": "string" } }
                                }
                            }
                        }
                    },
                    "responses": {
                        "200": json_response("Workflow running (channel id, job id, state)"),
                        "400": json_response("Bad workflow id"),
                        "404": json_response("Workflow not found"),
                        "409": json_response("Channel already recording")
                    }
                }
            },
            "/api/source-types": {
                "get": {
                    "summary": "List supported source kinds (SDI/TS/RTMP/SRT/NDI/ST2110) and SRT defaults",
                    "responses": { "200": json_response("Source kinds with per-kind defaults and SRT defaults") }
                }
            },
            "/api/source-defs": {
                "get": {
                    "summary": "List saved source definitions",
                    "responses": { "200": json_response("Source definitions") }
                },
                "post": {
                    "summary": "Create a source definition (config overlaid on per-kind defaults and validated)",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["name", "kind"],
                        "properties": {
                            "name": { "type": "string", "description": "Unique source name (prohibited characters rejected)" },
                            "kind": { "type": "string", "enum": ["SDI", "TS", "RTMP", "SRT", "NDI", "ST2110"] },
                            "config": { "type": "object", "description": "Overlay on the kind's defaults; SRT tuning must satisfy flow_control_packets * 1472 > buffer_bytes" }
                        }
                    })),
                    "responses": {
                        "201": json_response("Source definition created ({ok, id, source_def})"),
                        "400": json_response("Invalid name, kind, config key/type or SRT tuning"),
                        "409": json_response("Duplicate source definition name")
                    }
                }
            },
            "/api/source-defs/{id}": {
                "get": {
                    "summary": "Fetch one source definition",
                    "parameters": [id_param("id", "Source definition id")],
                    "responses": {
                        "200": json_response("Source definition"),
                        "400": json_response("Bad id"),
                        "404": json_response("Source definition not found")
                    }
                },
                "put": {
                    "summary": "Update a source definition (partial fields; config is overlaid on defaults for the kind)",
                    "parameters": [id_param("id", "Source definition id")],
                    "requestBody": json_body_schema(true, json!({ "type": "object" })),
                    "responses": {
                        "200": json_response("Source definition updated"),
                        "400": json_response("Invalid name, kind or config"),
                        "404": json_response("Source definition not found"),
                        "409": json_response("Duplicate source definition name")
                    }
                },
                "delete": {
                    "summary": "Delete a source definition",
                    "parameters": [id_param("id", "Source definition id")],
                    "responses": {
                        "200": json_response("Source definition deleted"),
                        "400": json_response("Bad id"),
                        "404": json_response("Source definition not found")
                    }
                }
            },
            "/api/stores": {
                "get": {
                    "summary": "List Live Stores with reported usage, disk_state and active thresholds",
                    "responses": { "200": json_response("Live Stores") }
                },
                "post": {
                    "summary": "Create a Live Store (validate_live_store: name/location required; alias requires UNC location and alias)",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["name", "location"],
                        "properties": {
                            "name": { "type": "string" },
                            "location": { "type": "string" },
                            "alias": { "type": "string", "description": "Optional UNC alias; both location and alias must be UNC when set" },
                            "enabled": { "type": "boolean", "default": true },
                            "used_pct": { "type": "number", "minimum": 0, "maximum": 100, "description": "Operator-reported used percent used to classify disk_state" },
                            "policy": {
                                "type": "object",
                                "description": "Cleanup policy (StorePolicy): job_expiry_hours null inherits global settings, 0 disables expiry, 1..=8760 overrides; auto_cleanup runs on scheduler ticks; cleanup_batch_limit 1..=1000 bounds one cleanup run; purge_policy ExpiredOnly or OldestFirst (critical-pressure purge)",
                                "properties": {
                                    "job_expiry_hours": { "type": ["integer", "null"], "minimum": 0, "maximum": 8760, "default": null },
                                    "auto_cleanup": { "type": "boolean", "default": false },
                                    "cleanup_batch_limit": { "type": "integer", "minimum": 1, "maximum": 1000, "default": 100 },
                                    "purge_policy": { "type": "string", "enum": ["ExpiredOnly", "OldestFirst"], "default": "ExpiredOnly" }
                                }
                            }
                        }
                    })),
                    "responses": {
                        "201": json_response("Live Store created ({ok, store}) with policy, effective_expiry_hours, cleanup stats and job counts"),
                        "400": json_response("Invalid field, policy or store validation error"),
                        "409": json_response("Duplicate store name")
                    }
                },
                "delete": {
                    "summary": "Delete a Live Store by body {name} (same as DELETE /api/stores/{name})",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["name"],
                        "properties": { "name": { "type": "string" } }
                    })),
                    "responses": {
                        "200": json_response("Live Store deleted"),
                        "400": json_response("Invalid JSON or missing name"),
                        "404": json_response("Live Store not found")
                    }
                }
            },
            "/api/stores/{name}": {
                "get": {
                    "summary": "Live Store status/detail: model + policy + reported usage/disk_state + effective expiry + cleanup stats + bounded cleanup preview",
                    "parameters": [string_path_param("name", "Live Store name (percent-encoded)")],
                    "responses": {
                        "200": json_response("Store detail ({ok, name, store, now_secs, expiry, cleanup_preview, cleanup, limits, thresholds})"),
                        "404": json_response("Live Store not found")
                    }
                },
                "put": {
                    "summary": "Update a Live Store via LiveStore::apply_patch (location, alias, enabled, policy); name is immutable; validation is atomic",
                    "parameters": [string_path_param("name", "Live Store name (percent-encoded)")],
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "properties": {
                            "location": { "type": "string" },
                            "alias": { "type": ["string", "null"] },
                            "enabled": { "type": "boolean" },
                            "policy": { "type": "object" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Live Store updated ({ok, store})"),
                        "400": json_response("Invalid JSON, unknown field, immutable name or validation error"),
                        "404": json_response("Live Store not found")
                    }
                },
                "delete": {
                    "summary": "Delete a Live Store by name (also removes its reported usage and cleanup history)",
                    "parameters": [string_path_param("name", "Live Store name (percent-encoded)")],
                    "responses": {
                        "200": json_response("Live Store deleted"),
                        "404": json_response("Live Store not found")
                    }
                }
            },
            "/api/stores/cleanup": {
                "post": {
                    "summary": "Run automatic cleanup (mode auto) for every enabled store with policy.auto_cleanup; purges terminal (Complete/Failed) job records with known creation time using per-store expiry, purge policy and bounded batch limit; empty runs are not recorded",
                    "requestBody": json_body_schema(false, json!({
                        "type": "object",
                        "properties": { "now_secs": { "type": "integer", "minimum": 0 } }
                    })),
                    "responses": {
                        "200": json_response("Automatic cleanup summary ({ok, now_secs, runs, stores_cleaned, purged})"),
                        "400": json_response("Invalid body or now_secs")
                    }
                }
            },
            "/api/stores/{name}/status": {
                "get": {
                    "summary": "Live Store status: policy, effective expiry, disk state, terminal/expired job counts and cleanup stats/history",
                    "parameters": [string_path_param("name", "Live Store name (percent-encoded)")],
                    "responses": {
                        "200": json_response("Store status ({ok, name, store, now_secs, stats, limits})"),
                        "404": json_response("Live Store not found")
                    }
                }
            },
            "/api/stores/{name}/cleanup": {
                "get": {
                    "summary": "Read persisted Live Store cleanup counters and bounded run history (newest first, max 20)",
                    "parameters": [string_path_param("name", "Live Store name (percent-encoded)")],
                    "responses": {
                        "200": json_response("Cleanup stats ({ok, name, stats, defaults, limits})"),
                        "404": json_response("Live Store not found")
                    }
                },
                "post": {
                    "summary": "Run one bounded manual Live Store cleanup over terminal job records: expired jobs oldest-first per effective expiry, then (OldestFirst + Critical reported usage) oldest remaining terminal jobs, never exceeding batch_limit; dry_run previews without mutation; real runs append cleanup history; files on disk are not deleted",
                    "parameters": [string_path_param("name", "Live Store name (percent-encoded)")],
                    "requestBody": json_body_schema(false, json!({
                        "type": "object",
                        "properties": {
                            "batch_limit": { "type": "integer", "minimum": 1, "maximum": 1000 },
                            "purge_policy": { "type": "string", "enum": ["ExpiredOnly", "OldestFirst"] },
                            "job_expiry_hours": { "type": "integer", "minimum": 0, "maximum": 8760 },
                            "dry_run": { "type": "boolean", "default": false },
                            "now_secs": { "type": "integer", "minimum": 0 }
                        }
                    })),
                    "responses": {
                        "200": json_response("Cleanup result ({ok, name, mode, dry_run, candidates, job_ids, purged, expired_purged, pressure_purged, remaining_terminal, run, stats, store})"),
                        "400": json_response("Invalid cleanup options"),
                        "404": json_response("Live Store not found")
                    }
                }
            },
            "/api/stores/{name}/usage": {
                "post": {
                    "summary": "Record reported disk usage for a Live Store and classify disk_state under active settings thresholds",
                    "parameters": [string_path_param("name", "Live Store name (percent-encoded)")],
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["used_pct"],
                        "properties": {
                            "used_pct": { "type": "number", "minimum": 0, "maximum": 100 }
                        }
                    })),
                    "responses": {
                        "200": json_response("Usage recorded ({ok, name, used_pct, state, thresholds})"),
                        "400": json_response("Invalid used_pct or body"),
                        "404": json_response("Live Store not found")
                    }
                }
            },
            "/api/triggers": {
                "get": {
                    "summary": "List persisted triggers with bound channel state, runtime DAI arming state, metrics/audit summary, defaults/bounds and channels",
                    "responses": { "200": json_response("Triggers ({triggers, count, summary, defaults, limits, channels})") }
                },
                "post": {
                    "summary": "Create a persisted trigger (kinds Manual, DAI, RecurringSegment, CalDav, WebService): unique name/port, existing channel_id, kind-specific config validation (DAI rules XML parses, RecurringSegment 5..=480 min, CalDav http(s) URL + 15..=540 min, WebService port not reserved); limit 256 triggers",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["name", "kind", "channel_id"],
                        "properties": {
                            "name": { "type": "string", "maxLength": 120 },
                            "kind": { "type": "string", "enum": ["Manual", "DAI", "RecurringSegment", "CalDav", "WebService"] },
                            "channel_id": { "type": "integer", "minimum": 1 },
                            "enabled": { "type": "boolean", "default": true },
                            "config": { "type": "object", "description": "Kind-specific: DAI {rules_xml}; RecurringSegment {segment_minutes, auto_start, next_due_secs}; CalDav {calendar_url, duration_minutes, allow_manual_control}; WebService {port, allow_manual_control}; Manual {}" }
                        }
                    })),
                    "responses": {
                        "201": json_response("Trigger created ({ok, id, trigger})"),
                        "400": json_response("Invalid field/config, unknown kind or channel"),
                        "409": json_response("Duplicate name/port or trigger limit reached")
                    }
                }
            },
            "/api/triggers/metrics": {
                "get": {
                    "summary": "Aggregate trigger evaluation metrics plus per-trigger metrics",
                    "responses": { "200": json_response("Trigger metrics ({ok, summary, triggers})") }
                }
            },
            "/api/triggers/{id}": {
                "get": {
                    "summary": "Get one persisted trigger with config, runtime state, metrics and bounded audit trail",
                    "parameters": [id_param("id", "Trigger id")],
                    "responses": {
                        "200": json_response("Trigger ({ok, trigger})"),
                        "400": json_response("Bad trigger id"),
                        "404": json_response("Trigger not found")
                    }
                },
                "put": {
                    "summary": "Atomically patch a persisted trigger (name, kind, channel_id, enabled, kind-specific config); validation and conflicts re-checked; runtime DAI state reset",
                    "parameters": [id_param("id", "Trigger id")],
                    "requestBody": json_body_schema(true, json!({ "type": "object" })),
                    "responses": {
                        "200": json_response("Trigger updated ({ok, trigger})"),
                        "400": json_response("Invalid JSON or fields/config"),
                        "404": json_response("Trigger not found"),
                        "409": json_response("Duplicate name/port")
                    }
                },
                "delete": {
                    "summary": "Delete a persisted trigger and its runtime state/metrics/audit",
                    "parameters": [id_param("id", "Trigger id")],
                    "responses": {
                        "200": json_response("Trigger deleted ({ok, deleted, name})"),
                        "400": json_response("Bad trigger id"),
                        "404": json_response("Trigger not found")
                    }
                }
            },
            "/api/triggers/{id}/enable": {
                "post": {
                    "summary": "Enable a trigger (confirm bound channel still exists) and reset runtime DAI state",
                    "parameters": [id_param("id", "Trigger id")],
                    "responses": {
                        "200": json_response("Trigger enabled ({ok, trigger})"),
                        "400": json_response("Bad trigger id"),
                        "404": json_response("Trigger not found"),
                        "409": json_response("Bound channel no longer exists")
                    }
                }
            },
            "/api/triggers/{id}/disable": {
                "post": {
                    "summary": "Disable a trigger and reset runtime DAI state",
                    "parameters": [id_param("id", "Trigger id")],
                    "responses": {
                        "200": json_response("Trigger disabled ({ok, trigger})"),
                        "400": json_response("Bad trigger id"),
                        "404": json_response("Trigger not found")
                    }
                }
            },
            "/api/triggers/{id}/test": {
                "post": {
                    "summary": "Deterministically evaluate a trigger against the real capture engine (dry_run by default; apply: true performs the real start/stop/queue transition): Manual {action, base_name}; DAI {segmentation_type_id, event_id}; RecurringSegment {now_secs}; CalDav {event_start_secs, duration_minutes?, now_secs?}; WebService {base_name?}. Every evaluation updates persisted metrics and the bounded audit trail",
                    "parameters": [id_param("id", "Trigger id")],
                    "requestBody": json_body_schema(false, json!({
                        "type": "object",
                        "properties": {
                            "apply": { "type": "boolean", "default": false },
                            "now_secs": { "type": "integer", "minimum": 0 },
                            "action": { "type": "string", "enum": ["start", "record", "stop"] },
                            "base_name": { "type": "string" },
                            "segmentation_type_id": { "type": "integer", "minimum": 0, "maximum": 65535 },
                            "event_id": { "type": "integer", "minimum": 0 },
                            "event_start_secs": { "type": "integer", "minimum": 0 },
                            "duration_minutes": { "type": "integer", "minimum": 15, "maximum": 540 }
                        }
                    })),
                    "responses": {
                        "200": json_response("Evaluation result ({ok, trigger_id, matched, action, applied, outcome, reason, job, detail, metrics, audit_entry})"),
                        "400": json_response("Invalid test input for the trigger kind"),
                        "404": json_response("Trigger not found")
                    }
                }
            },
            "/api/groups": {
                "get": {
                    "summary": "List Group Portal groups and documented roles",
                    "responses": { "200": json_response("Groups") }
                },
                "post": {
                    "summary": "Create a Group Portal group",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["name", "address"],
                        "properties": {
                            "name": { "type": "string" },
                            "address": { "type": "string" },
                            "port": { "type": "integer", "minimum": 1, "maximum": 65535, "default": 8084 },
                            "users": {
                                "type": "array",
                                "items": {
                                    "oneOf": [
                                        { "type": "string" },
                                        {
                                            "type": "object",
                                            "required": ["name"],
                                            "properties": {
                                                "name": { "type": "string" },
                                                "role": { "type": "string", "enum": ["Administrator", "Operator", "Scheduler", "Monitor"], "default": "Operator" }
                                            }
                                        }
                                    ]
                                }
                            }
                        }
                    })),
                    "responses": {
                        "201": json_response("Group created ({ok, id, group})"),
                        "400": json_response("Invalid group field or role"),
                        "409": json_response("Duplicate group name")
                    }
                },
                "delete": {
                    "summary": "Delete a Group Portal group by body {id} or {name} (same as DELETE /api/groups/{id})",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "properties": {
                            "id": { "type": "integer", "minimum": 1 },
                            "name": { "type": "string" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Group deleted"),
                        "400": json_response("Invalid JSON or missing id/name"),
                        "404": json_response("Group not found")
                    }
                }
            },
            "/api/groups/{id}": {
                "get": {
                    "summary": "Group Portal group detail: connection/auth/redundancy/licensing chiclets, systems, extra servers, inactive specifications, peer address",
                    "parameters": [string_path_param("id", "Group id (or group name)")],
                    "responses": {
                        "200": json_response("Group detail ({group, details})"),
                        "404": json_response("Group not found")
                    }
                },
                "put": {
                    "summary": "Update a group by id (or by name); provided fields are replaced",
                    "parameters": [string_path_param("id", "Group id (or group name)")],
                    "requestBody": json_body_schema(true, json!({ "type": "object" })),
                    "responses": {
                        "200": json_response("Group updated ({ok, id, group})"),
                        "400": json_response("Invalid group field or role"),
                        "404": json_response("Group not found"),
                        "409": json_response("Duplicate group name")
                    }
                },
                "delete": {
                    "summary": "Delete a group by id (or by name)",
                    "parameters": [string_path_param("id", "Group id (or group name)")],
                    "responses": {
                        "200": json_response("Group deleted"),
                        "404": json_response("Group not found")
                    }
                }
            },
            "/api/settings": {
                "get": {
                    "summary": "Current console settings (live_stream_url, storage thresholds, defaults)",
                    "responses": { "200": json_response("Settings") }
                },
                "post": {
                    "summary": "Update console settings (partial; flat or nested thresholds; validated atomically)",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "properties": {
                            "live_stream_url": { "type": "string", "description": "HTTP(S) URL of the managed OpenCapture Stream web app (default http://localhost:8089/)" },
                            "warn_pct": { "type": "integer", "minimum": 1, "maximum": 100 },
                            "critical_pct": { "type": "integer", "minimum": 1, "maximum": 100 },
                            "job_expiry_hours": { "type": "integer", "minimum": 0 },
                            "preferences": {
                                "type": "object",
                                "description": "Confirmation prompts and immediate ganged start/stop gates",
                                "properties": {
                                    "confirm_before_start": { "type": "boolean" },
                                    "confirm_before_stop": { "type": "boolean" },
                                    "immediate_ganged_start": { "type": "boolean", "default": true },
                                    "immediate_ganged_stop": { "type": "boolean", "default": true }
                                }
                            },
                            "notifications": {
                                "type": "object",
                                "description": "Notification Settings resource warning thresholds (disk 90/98, CPU 80/90 max 112, GPU utilization 90/100, GPU memory 90/95, memory 90/95, NIC 90/95)",
                                "properties": {
                                    "enabled": { "type": "boolean" },
                                    "file_drive": { "type": "string" },
                                    "disk": { "type": "object" },
                                    "cpu": { "type": "object" },
                                    "gpu_util": { "type": "object" },
                                    "gpu_memory": { "type": "object" },
                                    "memory": { "type": "object" },
                                    "nic": { "type": "object" }
                                }
                            },
                            "network": {
                                "type": "object",
                                "description": "Typed network settings (RTMP listener port, preview port range)",
                                "properties": {
                                    "rtmp_port": { "type": "integer", "minimum": 1, "maximum": 65535 },
                                    "preview_port_min": { "type": "integer", "minimum": 1, "maximum": 65535 },
                                    "preview_port_max": { "type": "integer", "minimum": 1, "maximum": 65535 }
                                }
                            },
                            "thresholds": {
                                "type": "object",
                                "properties": {
                                    "warn_pct": { "type": "integer" },
                                    "critical_pct": { "type": "integer" },
                                    "job_expiry_hours": { "type": "integer" }
                                }
                            }
                        }
                    })),
                    "responses": {
                        "200": json_response("Settings updated ({ok, live_stream_url, thresholds})"),
                        "400": json_response("Invalid URL or thresholds (warn must be lower than critical)")
                    }
                }
            },
            "/api/jobs/{id}/start": {
                "post": {
                    "summary": "Start a queued job (moves its channel Queued -> Recording)",
                    "parameters": [id_param("id", "Job id")],
                    "responses": {
                        "200": json_response("Job started"),
                        "400": json_response("Bad job id"),
                        "409": json_response("Job cannot start or not found")
                    }
                }
            },
            "/api/schedule-info": {
                "get": {
                    "summary": "Trigger ports, reserved Web Service ports, CalDAV limits/window and recurring segment bounds",
                    "responses": { "200": json_response("Schedule and trigger limits") }
                }
            },
            "/api/schedule/plan": {
                "post": {
                    "summary": "Plan a recording window with schedule::plan_window plus optional recurring segment count, CalDAV queue window and CalDAV duration checks",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["now_secs", "start_secs", "duration_secs"],
                        "properties": {
                            "now_secs": { "type": "number", "minimum": 0 },
                            "start_secs": { "type": "number", "minimum": 0 },
                            "duration_secs": { "type": "integer", "minimum": 0 },
                            "segment_minutes": { "type": "integer", "minimum": 0 },
                            "event_start_secs": { "type": "integer", "minimum": 0 },
                            "caldav_minutes": { "type": "integer", "minimum": 0 }
                        }
                    })),
                    "responses": {
                        "200": json_response("Plan ({window, startOffsetSecs, durationSecs, nextDay, recurring_segment_count, caldav_queue_allows, valid_caldav_duration})"),
                        "400": json_response("Missing or invalid numeric field")
                    }
                }
            },
            "/api/schedule/tick": {
                "post": {
                    "summary": "Run CaptureEngine::tick_time(now_secs): start due scheduled (queued timed) jobs on Waiting/Queued channels and spawn the bound ffmpeg ingest worker for channels with capture_input; returns started job ids, the tick time and started ingest worker snapshots",
                    "requestBody": json_body_schema(false, json!({
                        "type": "object",
                        "properties": {
                            "now_secs": { "type": "number", "minimum": 0, "description": "Unix epoch seconds (defaults to the system clock)" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Tick result ({started: [job ids], now_secs, ingest?: [worker snapshots]})"),
                        "400": json_response("Invalid body or now_secs")
                    }
                }
            },
            "/api/mimir": {
                "get": {
                    "summary": "MimirWriter state (baseName, recording, nextIndex, segmentSecs, segments)",
                    "responses": { "200": json_response("Mimir writer state") }
                }
            },
            "/api/mimir/start": {
                "post": {
                    "summary": "Start a Mimir recording session (monotonic segment index); with source_file runs real ffmpeg slicing and reports highres segments, webproxy_segments and thumbnails",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["base_name"],
                        "properties": {
                            "base_name": { "type": "string" },
                            "source_file": { "type": "string", "description": "Optional source media file; when set, real highres.%06d.ts, webproxy.%06d.ts (640x360 H.264/AAC) and live.%05d.jpg files are written" },
                            "out_dir": { "type": "string", "description": "Output directory for source_file slicing (default data/mimir/<base_name>)" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Mimir writer state (+ real: {segments, webproxy_segments, thumbnails})"),
                        "400": json_response("Invalid or missing base_name, or ffmpeg failure")
                    }
                }
            },
            "/api/mimir/emit": {
                "post": {
                    "summary": "Finalize one Mimir segment (highres/webproxy/live thumbnail names); with a real source session also maps file, webproxy_file and thumbnail_file",
                    "responses": {
                        "200": json_response("Segment JSON ({index, highres, webproxy, thumbnail, durationSecs, file?, webproxy_file?, thumbnail_file?})"),
                        "409": json_response("Writer is not recording")
                    }
                }
            },
            "/api/mimir/stop": {
                "post": {
                    "summary": "Stop the Mimir recording session (next start continues the segment index)",
                    "responses": { "200": json_response("Mimir writer state") }
                }
            },
            "/api/hardware": {
                "get": {
                    "summary": "Capture hardware capability report from avio (DeckLink, AJA, DirectShow, virtual fallback) plus device list",
                    "responses": { "200": json_response("Hardware capability report") }
                }
            },
            "/api/hardware/devices": {
                "get": {
                    "summary": "Enumerated capture devices (avio devices --json) and the resolved auto device",
                    "responses": { "200": json_response("Device list") }
                }
            },
            "/api/hardware/record": {
                "post": {
                    "summary": "Record a clip through avio from a capture device (auto resolves hardware, falling back to the virtual lavfi source)",
                    "requestBody": json_body_schema(false, json!({
                        "type": "object",
                        "properties": {
                            "device": { "type": "string", "description": "auto (default), virtual, decklink:<name>, aja:<name>, dshow:video=<name>" },
                            "seconds": { "type": "number", "minimum": 0.5, "maximum": 60 },
                            "out": { "type": "string", "description": "plain file name under data/hardware/" },
                            "width": { "type": "integer", "minimum": 16, "maximum": 7680 },
                            "height": { "type": "integer", "minimum": 16, "maximum": 4320 },
                            "fps": { "type": "integer", "minimum": 1, "maximum": 240 }
                        }
                    })),
                    "responses": {
                        "200": json_response("Recorded clip report (device, requested_device, used_fallback, record)"),
                        "400": json_response("Invalid request"),
                        "502": json_response("avio capture failed")
                    }
                }
            },
            "/api/dib/catalog": {
                "get": {
                    "summary": "Native DIB metadata catalog ported from the managed SWIG wrapper (package/container/video/audio/subtitle formats, property names, enum values)",
                    "responses": { "200": json_response("DIB catalog") }
                }
            },
            "/api/ingest/capture": {
                "post": {
                    "summary": "Record a URL/file/lavfi source with ffmpeg into a local MPEG-TS file for a bounded duration",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["input", "out"],
                        "properties": {
                            "input": { "type": "string" },
                            "out": { "type": "string" },
                            "seconds": { "type": "number", "minimum": 0.1 },
                            "copy": { "type": "boolean" }
                        }
                    })),
                    "responses": { "200": json_response("Capture report"), "400": json_response("Invalid request or ffmpeg failure") }
                }
            },
            "/api/tape/stitch": {
                "post": {
                    "summary": "Stitch clips in slice order with ffmpeg concat (stream copy) into one output file",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["clips", "out"],
                        "properties": {
                            "clips": { "type": "array", "items": { "type": "string" } },
                            "out": { "type": "string" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Stitched file report ({ok, out, size_bytes, clip_count})"),
                        "400": json_response("Invalid request or missing clip"),
                        "502": json_response("ffmpeg failed")
                    }
                }
            },
            "/api/assemble/render": {
                "post": {
                    "summary": "SubClipAssemble renderer: trim clips by head/tail seconds, insert optional black/silent canvas fillers and concat in order with ffmpeg (H.264/AAC mp4)",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["clips", "out"],
                        "properties": {
                            "out": { "type": "string", "description": "Output media path (e.g. out.mp4)" },
                            "clips": {
                                "type": "array",
                                "minItems": 1,
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "path": { "type": "string", "description": "Source clip path" },
                                        "start": { "type": "number", "minimum": 0, "description": "Head trim in seconds" },
                                        "end": { "type": "number", "description": "Tail trim in seconds (source time, > start); omit for clip end" },
                                        "canvas": { "type": "number", "minimum": 0.1, "description": "Canvas filler duration in seconds (black video + silence)" }
                                    }
                                }
                            }
                        }
                    })),
                    "responses": {
                        "200": json_response("Render report ({ok, out, size_bytes, segments, clip_count, canvas_count, canvas, expected_duration_secs, duration_secs})"),
                        "400": json_response("Invalid request or missing clip"),
                        "502": json_response("ffmpeg assemble failed")
                    }
                }
            },
            "/api/pipeline/plan": {
                "post": {
                    "summary": "Ordered pipeline stage graph with converter de-duplication",
                    "requestBody": json_body_schema(false, json!({
                        "type": "object",
                        "properties": {
                            "source": { "type": "string" },
                            "outputs": { "type": "array", "items": { "type": "object" } }
                        }
                    })),
                    "responses": { "200": json_response("Stage graph") }
                }
            },
            "/api/mimir/record": {
                "post": {
                    "summary": "Run ffmpeg segment muxing to write real Mimir highres.%06d.ts segments, scaled 640x360 H.264/AAC webproxy.%06d.ts proxy segments and 1 fps live.%05d.jpg thumbnails",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["source_file"],
                        "properties": {
                            "source_file": { "type": "string" },
                            "base_name": { "type": "string" },
                            "out_dir": { "type": "string" }
                        }
                    })),
                    "responses": { "200": json_response("Segments and thumbnails written"), "400": json_response("Invalid request or ffmpeg error") }
                }
            },
            "/api/mimir/gop-plan": {
                "post": {
                    "summary": "Mimir GOP sizing (round + single +/-1 nudge)",
                    "requestBody": json_body_schema(false, json!({ "type": "object" })),
                    "responses": { "200": json_response("GOP plan ({gops_adjusted, gop_len, segment_duration_secs})") }
                }
            },
            "/api/push/plan": {
                "post": {
                    "summary": "CapturePush plan helpers: key composition, master/media playlist parse, prefix byte offset, MPD numbers",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["target_path", "rel_path"],
                        "properties": {
                            "target_path": { "type": "string" },
                            "rel_path": { "type": "string" },
                            "mimir_asset_name": { "type": "string" },
                            "playlist": { "type": "string" },
                            "segment_line": { "type": "string" },
                            "mpd": { "type": "string" },
                            "present_numbers": { "type": "array", "items": { "type": "integer" } }
                        }
                    })),
                    "responses": { "200": json_response("Push plan") }
                }
            },
            "/api/push/run": {
                "post": {
                    "summary": "Upload files from disk with a bounded HTTP/HTTPS PUT worker pool (default 32 workers, 3 tries). TLS uses rustls with public roots plus optional custom CA PEM via OC_CAPTURE_TLS_CA_FILE; retries transport/TLS errors, 408/429 and 5xx, stops on other 4xx",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["base_url", "files"],
                        "properties": {
                            "base_url": { "type": "string", "description": "http:// or https:// base URL; uploaded keys are appended as path segments" },
                            "workers": { "type": "integer", "minimum": 1, "maximum": 64 },
                            "files": { "type": "array", "items": { "type": "object", "required": ["path", "key"], "properties": { "path": { "type": "string" }, "key": { "type": "string" } } } }
                        }
                    })),
                    "responses": { "200": json_response("Upload report ({ok, workers, total, succeeded, failed, items})"), "400": json_response("Invalid request or non-http(s) base_url") }
                }
            },
            "/api/webhooks/test": {
                "post": {
                    "summary": "Deliver a test JSON webhook POST through the shared verified-TLS HTTP(S) client (single attempt) and report response status/body. Validation: http/https URL, timeout_ms 100..=30000 (default 5000), optional JSON payload; unknown fields rejected",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["url"],
                        "properties": {
                            "url": { "type": "string", "description": "http:// or https:// destination URL" },
                            "timeout_ms": { "type": "integer", "minimum": 100, "maximum": 30000, "default": 5000 },
                            "payload": { "description": "JSON payload to send (default {event: webhook.test, source: opencapture, test: true, timestamp_secs})" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Webhook delivery report ({ok, delivered, url, method, status, attempts, elapsed_ms, request_bytes, response_content_type, response_body, response_body_truncated, error}); transport/TLS failures are reported with ok:false, status:null and a clear error"),
                        "400": json_response("Invalid request, URL or timeout")
                    }
                }
            },
            "/api/dib/probe": {
                "post": {
                    "summary": "FFmpeg-backed DIB capability/mapping report: probes `ffmpeg -encoders`/`-muxers`, lists mapped/unsupported packages, containers, video and audio formats, optionally resolves a mapping (package/container/video_codec/audio_codec) and optionally probes an input (file path, URL or lavfi:<graph>) with ffprobe",
                    "requestBody": json_body_schema(false, json!({
                        "type": "object",
                        "properties": {
                            "input": { "type": "string", "description": "Local file path, URL or lavfi:<filtergraph> to probe with ffprobe" },
                            "package": { "type": "string", "description": "DIB catalog package type to resolve (e.g. HlsPackage, CmafPackage, DashPackage)" },
                            "container": { "type": "string", "description": "DIB catalog container format to resolve (e.g. MPEG2_TS, MXF, MPEG4, FragmentedMPEG4, WAV)" },
                            "video_codec": { "type": "string", "description": "DIB catalog video format, or 'none' to disable video" },
                            "audio_codec": { "type": "string", "description": "DIB catalog audio format, or 'none' to disable audio" },
                            "timeout_ms": { "type": "integer", "minimum": 1000, "maximum": 120000 }
                        }
                    })),
                    "responses": {
                        "200": json_response("Capability report with optional `mapping` ({supported, code, error} on failure) and `input.probe` ffprobe summary"),
                        "400": json_response("Invalid body, unknown field, invalid DIB catalog name or bad input path"),
                        "500": json_response("ffprobe failed")
                    }
                }
            },
            "/api/dib/encode": {
                "post": {
                    "summary": "Encode a validated DIB package/container + codec combination into real outputs with FFmpeg (args-array only, no shell), collect files, verify magic bytes and probe outputs with ffprobe plus native OpenCapture manifest helpers. Supports HLS/HLS live/CMAF/CMAF live, DASH/DASH live, MPEG2_TS, MPEG4, FragmentedMPEG4, MXF/MXF_OP1A, ProRes, MOV, AVI, MKV, WEBM, FLV, ASF, GIF, PNG/DPX/TIFF/BMP image sequences, Y4M, WAV/WAV64/AIFF/CAF, MPEG_AUDIO, AAC, FLAC, AC3, PCM, AMR, HssPackage and more; out_dir must be new or empty and is cleaned on failure",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["input", "out_dir"],
                        "properties": {
                            "input": { "type": "string", "description": "Local file path, URL (http/https/rtmp/rtmps/srt/udp/rtp/tcp/file) or lavfi:<filtergraph>" },
                            "out_dir": { "type": "string", "description": "Output directory: must not exist or be empty; cleaned on failure" },
                            "package": { "type": "string", "description": "DIB catalog package type (e.g. HlsPackage, HlsLivePackage, CmafPackage, CmafLivePackage, DashPackage, DashLivePackage, HssPackage)" },
                            "container": { "type": "string", "description": "DIB catalog container format; required when package is omitted (MP4/FMP4 accepted as aliases for MPEG4/FragmentedMPEG4)" },
                            "video_codec": { "type": "string", "description": "DIB catalog video format, or 'none' to disable video" },
                            "audio_codec": { "type": "string", "description": "DIB catalog audio format, or 'none' to disable audio" },
                            "duration_secs": { "type": "number", "minimum": 0.1, "maximum": 600, "description": "Output duration limit; defaults to 1.0 for lavfi inputs" },
                            "timeout_ms": { "type": "integer", "minimum": 1000, "maximum": 120000, "description": "Per-FFmpeg-pass timeout (default 30000)" },
                            "segment_duration": { "type": "number", "minimum": 0.25, "maximum": 60, "description": "HLS/DASH segment duration in seconds (default 2)" },
                            "video_bitrate": { "type": "string", "description": "Optional video bitrate such as 800k or 2M" },
                            "audio_bitrate": { "type": "string", "description": "Optional audio bitrate such as 128k" },
                            "variants": { "type": "array", "minimum": 1, "maximum": 4, "description": "HLS/CMAF multi-variant renditions; each variant encodes a subdirectory playlist and a master.m3u8 is written", "items": { "type": "object", "properties": { "name": { "type": "string", "pattern": "^[A-Za-z0-9_-]{1,24}$" }, "width": { "type": "integer", "minimum": 16, "maximum": 7680 }, "height": { "type": "integer", "minimum": 16, "maximum": 7680 }, "video_bitrate": { "type": "string" } } } }
                        }
                    })),
                    "responses": {
                        "200": json_response("Encode report ({ok, verified, out_dir, package, container, profile, muxer, mapping, input, duration_secs, segment_duration, master_playlist, variants, passes, files:[{path,size_bytes,magic,probed,ffprobe?,native?}], manifests, probe_summary, warnings})"),
                        "400": json_response("Invalid request, invalid DIB catalog name, missing input/out_dir, or non-empty out_dir"),
                        "422": json_response("Valid catalog identifiers but unsupported package/container/codec combination or missing FFmpeg encoder/muxer"),
                        "500": json_response("FFmpeg/ffprobe execution failure or timeout; output directory cleaned up")
                    }
                }
            },
            "/api/channels/{id}/options": {
                "put": {
                    "summary": "Update per-channel options (gang, timecode_source, labels, variables, output defaults, audio pair/mute, disable_cue); partial and atomic",
                    "parameters": [id_param("id", "Channel id")],
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "properties": {
                            "gang": { "type": "boolean" },
                            "timecode_source": { "type": "string", "enum": ["Source", "Computer Clock", "None", "Analog LTC", "RS422"] },
                            "labels": { "type": "object", "additionalProperties": { "type": "string" } },
                            "variables": { "type": "object", "additionalProperties": { "type": "string" } },
                            "primary_output": { "type": "string" },
                            "secondary_output": { "type": "string" },
                            "audio_muted": { "type": "boolean" },
                            "audio_pair": { "type": "integer", "minimum": 1, "maximum": 8 },
                            "disable_cue": { "type": "boolean" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Options saved ({ok, id, options, channel})"),
                        "400": json_response("Invalid option field"),
                        "404": json_response("Channel not found")
                    }
                }
            },
            "/api/channels/{id}/preview": {
                "get": {
                    "summary": "Channel preview payload: state word, timecode, 8 audio pairs, video/audio details, outputs, labels/variables, live worker and generated preview frame URL",
                    "parameters": [
                        id_param("id", "Channel id"),
                        { "name": "now", "in": "query", "required": false, "description": "Optional epoch seconds for deterministic timecode/levels", "schema": { "type": "number", "minimum": 0 } }
                    ],
                    "responses": {
                        "200": json_response("Preview data"),
                        "400": json_response("Bad channel id or now"),
                        "404": json_response("Channel not found")
                    }
                }
            },
            "/api/channels/gang": {
                "post": {
                    "summary": "Gang actions: gang_all, ungang_all, record_ganged, stop_ganged, record_all, stop_all (record/stop actions accept Record dialog options and are gated by the immediate ganged preferences)",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["action"],
                        "properties": {
                            "action": { "type": "string", "enum": ["gang_all", "ungang_all", "record_ganged", "stop_ganged", "record_all", "stop_all"] },
                            "base_name": { "type": "string" },
                            "timed": { "type": "boolean" },
                            "start_timecode": { "type": "string" },
                            "stop_timecode": { "type": "string" },
                            "duration_secs": { "type": "integer", "minimum": 1 },
                            "ignore_discontinuity": { "type": "boolean" },
                            "primary_output": { "type": "string" },
                            "secondary_output": { "type": "string" },
                            "disable_cue": { "type": "boolean" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Gang action result ({ok, action, started|stopped, skipped, count})"),
                        "400": json_response("Invalid action or options"),
                        "409": json_response("Gated by Preferences or no channel eligible")
                    }
                }
            },
            "/api/notifications/status": {
                "get": {
                    "summary": "Notification Settings status: host/reported resource metrics, detected flags and non-blocking warnings evaluated against thresholds",
                    "responses": { "200": json_response("Resource warning status") }
                }
            },
            "/api/resources/report": {
                "post": {
                    "summary": "Record an operator/host-agent resource report (percent values 0..=100: disk_pct, cpu_pct, gpu_util_pct, gpu_mem_pct, memory_pct, nic_pct; null clears)",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "properties": {
                            "disk_pct": { "type": ["number", "null"], "minimum": 0, "maximum": 100 },
                            "cpu_pct": { "type": ["number", "null"], "minimum": 0, "maximum": 100 },
                            "gpu_util_pct": { "type": ["number", "null"], "minimum": 0, "maximum": 100 },
                            "gpu_mem_pct": { "type": ["number", "null"], "minimum": 0, "maximum": 100 },
                            "memory_pct": { "type": ["number", "null"], "minimum": 0, "maximum": 100 },
                            "nic_pct": { "type": ["number", "null"], "minimum": 0, "maximum": 100 }
                        }
                    })),
                    "responses": {
                        "200": json_response("Report stored ({ok, status})"),
                        "400": json_response("Invalid report")
                    }
                }
            },
            "/api/tape/tapes": {
                "get": {
                    "summary": "List Tape Capture tapes with clip counts",
                    "responses": { "200": json_response("Tapes") }
                },
                "post": {
                    "summary": "Create a tape ({name}); names are unique",
                    "requestBody": json_body_schema(true, json!({ "type": "object", "required": ["name"], "properties": { "name": { "type": "string" } } })),
                    "responses": {
                        "201": json_response("Tape created ({ok, id, tape})"),
                        "400": json_response("Invalid tape name"),
                        "409": json_response("Duplicate tape name")
                    }
                }
            },
            "/api/tape/tapes/{id}": {
                "put": {
                    "summary": "Rename, trash or restore a tape ({name, trashed}); trashing keeps clips, deleting removes them",
                    "parameters": [id_param("id", "Tape id")],
                    "requestBody": json_body_schema(true, json!({ "type": "object", "properties": { "name": { "type": "string" }, "trashed": { "type": "boolean" } } })),
                    "responses": {
                        "200": json_response("Tape updated"),
                        "400": json_response("Invalid field"),
                        "404": json_response("Tape not found"),
                        "409": json_response("Duplicate tape name")
                    }
                },
                "delete": {
                    "summary": "Delete a tape and all of its clips",
                    "parameters": [id_param("id", "Tape id")],
                    "responses": { "200": json_response("Tape deleted"), "404": json_response("Tape not found") }
                }
            },
            "/api/tape/clips": {
                "get": {
                    "summary": "List clips (optional ?tape_id= filter) in stitch order with the active timecode override",
                    "responses": { "200": json_response("Clips") }
                },
                "post": {
                    "summary": "Create a clip (name, tape_id, mark_in, mark_out, duration_secs, duration_locked, metadata, log); duration overrides/computes Mark Out, Mark Out is exclusive",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["name"],
                        "properties": {
                            "name": { "type": "string" },
                            "tape_id": { "type": ["integer", "null"] },
                            "mark_in": { "type": ["string", "null"] },
                            "mark_out": { "type": ["string", "null"] },
                            "duration_secs": { "type": ["integer", "null"], "minimum": 1 },
                            "duration_locked": { "type": "boolean" },
                            "metadata": { "type": "object" },
                            "log": { "type": "object" }
                        }
                    })),
                    "responses": {
                        "201": json_response("Clip created"),
                        "400": json_response("Invalid clip"),
                        "404": json_response("Tape not found")
                    }
                }
            },
            "/api/tape/clips/{id}": {
                "put": {
                    "summary": "Update a clip (partial): name, tape_id, mark_in, mark_out, duration_secs, duration_locked, metadata, log, trashed, thumbnail, output_location. Duration Lock shifts Mark Out when Mark In moves",
                    "parameters": [id_param("id", "Clip id")],
                    "requestBody": json_body_schema(true, json!({ "type": "object" })),
                    "responses": {
                        "200": json_response("Clip updated"),
                        "400": json_response("Invalid clip field"),
                        "404": json_response("Clip or tape not found")
                    }
                },
                "delete": {
                    "summary": "Delete a clip permanently",
                    "parameters": [id_param("id", "Clip id")],
                    "responses": { "200": json_response("Clip deleted"), "404": json_response("Clip not found") }
                }
            },
            "/api/tape/order": {
                "post": {
                    "summary": "Set Clip Order / Clip Stitch Order ({tape_id?, clip_ids, timecode_override?}); default override 01:00:00;00",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["clip_ids"],
                        "properties": {
                            "tape_id": { "type": ["integer", "null"] },
                            "clip_ids": { "type": "array", "items": { "type": "integer" } },
                            "timecode_override": { "type": ["string", "null"] }
                        }
                    })),
                    "responses": {
                        "200": json_response("Order and override saved"),
                        "400": json_response("Invalid order"),
                        "404": json_response("Clip or tape not found")
                    }
                }
            },
            "/api/tape/edl": {
                "get": {
                    "summary": "Export clips as EDL CSV text in JSON ({filename, rows, csv}); columns Tape Name, Clip Name, Mark In, Mark Out; filename [workflowname].csv",
                    "responses": { "200": json_response("EDL export") }
                }
            },
            "/api/tape/edl.csv": {
                "get": {
                    "summary": "Download the EDL CSV dial list (?tape_id=&workflow=) with content-type text/csv",
                    "responses": {
                        "200": {
                            "description": "EDL CSV",
                            "content": { "text/csv": { "schema": { "type": "string" } } }
                        },
                        "400": json_response("Bad tape_id"),
                        "404": json_response("Tape not found")
                    }
                }
            },
            "/api/tape/edl/import": {
                "post": {
                    "summary": "Import an EDL CSV (JSON {csv} or raw CSV body): creates missing tapes and adds clips in row order",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["csv"],
                        "properties": { "csv": { "type": "string" } }
                    })),
                    "responses": {
                        "200": json_response("EDL imported ({imported, tapes_created, clips_added})"),
                        "400": json_response("Invalid CSV or timecode")
                    }
                }
            },
            "/api/tape/capture/whole": {
                "post": {
                    "summary": "Whole Tape Capture: runs a Tape workflow (default or workflow_id), marks base_name (default Whole Tape Capture) and logs a whole-tape clip",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["tape_id"],
                        "properties": {
                            "tape_id": { "type": "integer" },
                            "clip_name": { "type": "string" },
                            "workflow_id": { "type": "integer" },
                            "output_location": { "type": "string" },
                            "secondary_output": { "type": "string" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Whole tape capture started ({clip, workflow_id, channel_id, job_id, state})"),
                        "400": json_response("Invalid request or no Tape workflow"),
                        "404": json_response("Tape or workflow not found"),
                        "409": json_response("Channel busy or tape trashed")
                    }
                }
            },
            "/api/tape/capture/clips": {
                "post": {
                    "summary": "Capture Clips: runs a Tape workflow for the selected clips on a tape (stitch order), marks them captured and logs capture metadata",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["tape_id"],
                        "properties": {
                            "tape_id": { "type": "integer" },
                            "clip_ids": { "type": "array", "items": { "type": "integer" } },
                            "workflow_id": { "type": "integer" },
                            "base_name": { "type": "string" },
                            "output_location": { "type": "string" },
                            "secondary_output": { "type": "string" },
                            "primary_configuration": { "type": "string" },
                            "secondary_configuration": { "type": "string" },
                            "disable_secondary": { "type": "boolean" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Clip capture started ({clips, clip_ids, workflow_id, channel_id, job_id, state})"),
                        "400": json_response("Invalid request or no clips"),
                        "404": json_response("Tape, clip or workflow not found"),
                        "409": json_response("Channel busy or tape trashed")
                    }
                }
            },
            "/api/groups/export": {
                "get": {
                    "summary": "Export all Group Portal groups as a groups.json document ({version, count, groups})",
                    "responses": { "200": json_response("Groups export") }
                }
            },
            "/api/groups/import": {
                "post": {
                    "summary": "Import groups ({groups, mode: merge|replace}); validates every group atomically",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["groups"],
                        "properties": {
                            "groups": { "type": "array", "items": { "type": "object" } },
                            "mode": { "type": "string", "enum": ["merge", "replace"], "default": "merge" }
                        }
                    })),
                    "responses": {
                        "200": json_response("Groups imported ({imported, added, updated, groups})"),
                        "400": json_response("Invalid group or mode")
                    }
                }
            },
            "/api/groups/{id}/probe": {
                "post": {
                    "summary": "Actively probe group peer: mode auto (HTTP GET /health -> WebSocket GET /live/Test upgrade -> TCP fallback), http, websocket or tcp; bounded timeout_ms 50..=2000 (default 600); optional poll_interval_secs (0 or 5..=3600) persists background polling. Cached result drives connection chiclets",
                    "parameters": [string_path_param("id", "Group id (or group name)")],
                    "requestBody": json_body_schema(false, json!({
                        "type": "object",
                        "properties": {
                            "timeout_ms": { "type": "integer", "minimum": 50, "maximum": 2000 },
                            "mode": { "type": "string", "enum": ["auto", "tcp", "http", "websocket"] },
                            "poll_interval_secs": { "type": "integer", "minimum": 0, "maximum": 3600 }
                        }
                    })),
                    "responses": {
                        "200": json_response("Probe result ({ok, group_id, probe, group, details})"),
                        "400": json_response("Invalid timeout, mode or poll interval"),
                        "404": json_response("Group not found")
                    }
                }
            },
            "/api/groups/{id}/users": {
                "post": {
                    "summary": "Add a user to a group ({name, role}); roles Administrator, Operator, Scheduler, Monitor",
                    "parameters": [string_path_param("id", "Group id (or group name)")],
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["name"],
                        "properties": { "name": { "type": "string" }, "role": { "type": "string" } }
                    })),
                    "responses": {
                        "201": json_response("User added ({ok, user, group})"),
                        "400": json_response("Invalid user or role"),
                        "404": json_response("Group not found"),
                        "409": json_response("Duplicate user")
                    }
                }
            },
            "/api/groups/{id}/users/{name}": {
                "put": {
                    "summary": "Update a group user's name and/or role",
                    "parameters": [
                        string_path_param("id", "Group id (or group name)"),
                        string_path_param("name", "Current user name")
                    ],
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "properties": { "name": { "type": "string" }, "role": { "type": "string" } }
                    })),
                    "responses": {
                        "200": json_response("User updated"),
                        "400": json_response("Invalid update"),
                        "404": json_response("Group or user not found"),
                        "409": json_response("Duplicate user name")
                    }
                },
                "delete": {
                    "summary": "Remove a user from a group",
                    "parameters": [
                        string_path_param("id", "Group id (or group name)"),
                        string_path_param("name", "User name")
                    ],
                    "responses": {
                        "200": json_response("User removed"),
                        "404": json_response("Group or user not found")
                    }
                }
            },
            "/api/filename/tokens": {
                "get": {
                    "summary": "Filename Pattern Editor token catalog (Base Name, Workflow Name, Source Name, Variable, Date, Time, mmm, index)",
                    "responses": { "200": json_response("Token definitions and prohibited characters") }
                }
            },
            "/api/filename/preview": {
                "post": {
                    "summary": "Validate a filename pattern and render it with deterministic UTC date/time/millisecond tokens",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["pattern"],
                        "properties": {
                            "pattern": { "type": "string" },
                            "base_name": { "type": "string" },
                            "workflow_name": { "type": "string" },
                            "source_name": { "type": "string" },
                            "variables": { "type": "object", "additionalProperties": { "type": "string" } },
                            "epoch_ms": { "type": "integer", "minimum": 0 }
                        }
                    })),
                    "responses": {
                        "200": json_response("Preview ({ok, pattern, filename, ...})"),
                        "400": json_response("Invalid pattern or field")
                    }
                }
            },
            "/api/tape/capture/runs": {
                "get": {
                    "summary": "List multi-tape capture runs with the waiting run (waiting-for-tape prompt) and active recording run",
                    "responses": { "200": json_response("Runs ({runs, count, waiting, active})") }
                }
            },
            "/api/tape/capture/run/{id}/advance": {
                "post": {
                    "summary": "End the current tape stage: transition the channel/job to WaitingForTape when more tapes remain, or complete the final stage",
                    "parameters": [id_param("id", "Capture run id")],
                    "responses": {
                        "200": json_response("Advanced ({status, run, prompt?, next_tape, channel_state, job_state})"),
                        "400": json_response("Bad capture run id"),
                        "404": json_response("Capture run not found"),
                        "409": json_response("Capture run is not recording")
                    }
                }
            },
            "/api/tape/capture/run/{id}/resume": {
                "post": {
                    "summary": "Resume a WaitingForTape capture run on the next tape: channel/job return to Recording",
                    "parameters": [id_param("id", "Capture run id")],
                    "responses": {
                        "200": json_response("Resumed ({status, resumed, stage_index, tape_name, clips, channel_state, job_state})"),
                        "400": json_response("Bad capture run id"),
                        "404": json_response("Capture run not found"),
                        "409": json_response("Capture run is not waiting for a tape")
                    }
                }
            },
            "/api/tape/capture/run/{id}/cancel": {
                "post": {
                    "summary": "Cancel a recording or waiting-for-tape capture run: stops ingest, returns the channel to Waiting, marks the job Complete and the run/stages cancelled",
                    "parameters": [id_param("id", "Capture run id")],
                    "responses": {
                        "200": json_response("Cancelled ({status, run, channel_state, job_state, stopped_ingest})"),
                        "400": json_response("Bad capture run id"),
                        "404": json_response("Capture run not found"),
                        "409": json_response("Capture run is already complete or cancelled")
                    }
                }
            },
            "/api/output-templates": {
                "get": {
                    "summary": "List persisted Output Configuration templates (container, codecs/bitrates, resolution, audio channels)",
                    "responses": { "200": json_response("Templates ({templates, count})") }
                },
                "post": {
                    "summary": "Create an Output Configuration template; names are unique",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["name"],
                        "properties": {
                            "name": { "type": "string" },
                            "container": { "type": "string", "enum": ["mxf", "mov", "mp4", "ts", "m2ts", "mpegts", "avi", "mimir"] },
                            "video_codec": { "type": "string" },
                            "video_bitrate": { "type": "string", "description": "Bitrate string such as 10M or 8000k" },
                            "resolution": { "type": "string", "description": "WIDTHxHEIGHT (e.g. 1920x1080)" },
                            "width": { "type": "integer", "minimum": 16, "maximum": 7680 },
                            "height": { "type": "integer", "minimum": 16, "maximum": 4320 },
                            "audio_codec": { "type": "string" },
                            "audio_bitrate": { "type": "string" },
                            "audio_channels": { "type": "integer", "minimum": 1, "maximum": 16 }
                        }
                    })),
                    "responses": {
                        "201": json_response("Template created ({ok, id, template})"),
                        "400": json_response("Invalid template field"),
                        "409": json_response("Duplicate template name")
                    }
                }
            },
            "/api/output-templates/{id}": {
                "get": {
                    "summary": "Fetch one Output Configuration template",
                    "parameters": [id_param("id", "Template id")],
                    "responses": { "200": json_response("Template"), "400": json_response("Bad id"), "404": json_response("Template not found") }
                },
                "put": {
                    "summary": "Update an Output Configuration template (partial fields, validated atomically)",
                    "parameters": [id_param("id", "Template id")],
                    "requestBody": json_body_schema(true, json!({ "type": "object" })),
                    "responses": {
                        "200": json_response("Template updated"),
                        "400": json_response("Invalid field"),
                        "404": json_response("Template not found"),
                        "409": json_response("Duplicate template name")
                    }
                },
                "delete": {
                    "summary": "Delete an Output Configuration template (409 when referenced by a workflow or output template_id)",
                    "parameters": [id_param("id", "Template id")],
                    "responses": {
                        "200": json_response("Template deleted"),
                        "400": json_response("Bad id"),
                        "404": json_response("Template not found"),
                        "409": json_response("Template is referenced by a workflow")
                    }
                }
            },
            "/api/output-templates/from-workflow/{id}": {
                "post": {
                    "summary": "Convert a workflow's legacy inline output_configurations into persisted templates, link matching outputs by template_id, and optionally clear the legacy list",
                    "parameters": [id_param("id", "Workflow id")],
                    "requestBody": json_body_schema(false, json!({
                        "type": "object",
                        "properties": { "clear_legacy": { "type": "boolean", "default": true } }
                    })),
                    "responses": {
                        "200": json_response("Conversion report ({ok, workflow_id, created, existing, template_ids, linked_outputs, output_configurations_cleared, workflow, templates, template_count})"),
                        "400": json_response("Bad workflow id or invalid body"),
                        "404": json_response("Workflow not found")
                    }
                }
            },
            "/api/channels/{id}/discontinuity": {
                "get": {
                    "summary": "Inspect the channel's discontinuity output split session (parts, current path, counters)",
                    "parameters": [id_param("id", "Channel id")],
                    "responses": {
                        "200": json_response("Session and counters"),
                        "400": json_response("Bad channel id"),
                        "404": json_response("Channel not found")
                    }
                },
                "post": {
                    "summary": "Send a discontinuity event for a recording channel: honors workflow Create New File on Discontinuity / Abort on Discontinuity precedence, threshold, cooldown, whole-tape abort exception, and splits the real output file into part files",
                    "parameters": [id_param("id", "Channel id")],
                    "requestBody": json_body_schema(false, json!({
                        "type": "object",
                        "properties": {
                            "kind": { "type": "string", "description": "explicit, lost_frames, backward, repeat or source/timecode status label" },
                            "source_status": { "type": "string" },
                            "timecode_status": { "type": "string" },
                            "force": { "type": "boolean" },
                            "frames_skipped": { "type": "integer", "minimum": 0 },
                            "lost_frames": { "type": "integer", "minimum": 0 },
                            "previous_timecode": { "type": "string" },
                            "timecode": { "type": "string" },
                            "at_epoch": { "type": "number", "minimum": 0 }
                        }
                    })),
                    "responses": {
                        "200": json_response("Event result ({action: split|abort|ignore|cooldown_ignore, reason, event, session, counters, output_path/parts for split})"),
                        "400": json_response("Invalid JSON/event field or timecode"),
                        "404": json_response("Channel not found"),
                        "409": json_response("Channel is not Recording"),
                        "500": json_response("Output split filesystem failure")
                    }
                }
            },
            "/api/burn-in/render": {
                "post": {
                    "summary": "Render a timecode burn-in over local media using ffmpeg drawtext with configured position, font size, colors and transparency",
                    "requestBody": json_body_schema(true, json!({
                        "type": "object",
                        "required": ["input"],
                        "properties": {
                            "input": { "type": "string", "description": "Local media input path" },
                            "output": { "type": "string", "description": "Output media path (default: <stem>_burnin.<ext> beside input)" },
                            "workflow_id": { "type": "integer", "minimum": 1, "description": "Use this workflow's burn_in settings" },
                            "burn_in": { "type": "object", "description": "Explicit Burn-in settings object" },
                            "text": { "type": "string", "description": "Timecode text to draw (default 00:00:00:00)" },
                            "duration_secs": { "type": "number", "minimum": 0.1, "maximum": 86400 }
                        }
                    })),
                    "responses": {
                        "200": json_response("Rendered report ({ok, applied, output, filter, font, font_fallback, size_bytes, burn_in})"),
                        "400": json_response("Invalid settings/input or burn-in unavailable (skipped=true with clear error)"),
                        "404": json_response("Workflow not found")
                    }
                }
            },
            "/api/openapi.json": {
                "get": {
                    "summary": "This OpenAPI 3.1 document",
                    "responses": { "200": json_response("OpenAPI 3.1 JSON document") }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED: &[(&str, &[&str])] = &[
        ("/health", &["get"]),
        ("/api/version", &["get"]),
        ("/api/sources", &["get"]),
        ("/api/channels", &["get", "post"]),
        ("/api/channels/{id}", &["get", "put"]),
        ("/api/channels/{id}/{action}", &["post"]),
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
        ("/api/channels/{id}/dai", &["post"]),
        ("/api/channels/{id}/caldav/event", &["post"]),
        ("/api/channels/{id}/slate.svg", &["get"]),
        ("/api/channel-groups", &["get"]),
        ("/api/jobs", &["get"]),
        ("/api/jobs/{id}/start", &["post"]),
        ("/api/snmp", &["get"]),
        ("/api/snmp/traps", &["get"]),
        ("/api/snmp/traps/preview", &["post"]),
        ("/api/snmp/traps/send", &["post"]),
        ("/api/snmp/agent", &["get", "post"]),
        ("/api/dai/rules/parse", &["post"]),
        ("/api/dai/match", &["post"]),
        ("/api/mimir", &["get"]),
        ("/api/mimir/start", &["post"]),
        ("/api/mimir/emit", &["post"]),
        ("/api/mimir/stop", &["post"]),
        ("/api/workflows", &["get", "post"]),
        ("/api/workflows/{id}", &["get", "put", "delete"]),
        ("/api/workflows/{id}/run", &["post"]),
        ("/api/source-types", &["get"]),
        ("/api/source-defs", &["get", "post"]),
        ("/api/source-defs/{id}", &["get", "put", "delete"]),
        ("/api/stores", &["get", "post", "delete"]),
        ("/api/stores/cleanup", &["post"]),
        ("/api/stores/{name}", &["get", "put", "delete"]),
        ("/api/stores/{name}/status", &["get"]),
        ("/api/stores/{name}/cleanup", &["get", "post"]),
        ("/api/stores/{name}/usage", &["post"]),
        ("/api/triggers", &["get", "post"]),
        ("/api/triggers/metrics", &["get"]),
        ("/api/triggers/{id}", &["get", "put", "delete"]),
        ("/api/triggers/{id}/enable", &["post"]),
        ("/api/triggers/{id}/disable", &["post"]),
        ("/api/triggers/{id}/test", &["post"]),
        ("/api/groups", &["get", "post", "delete"]),
        ("/api/groups/{id}", &["get", "put", "delete"]),
        ("/api/groups/{id}/users", &["post"]),
        ("/api/groups/{id}/users/{name}", &["put", "delete"]),
        ("/api/groups/export", &["get"]),
        ("/api/groups/import", &["post"]),
        ("/api/settings", &["get", "post"]),
        ("/api/notifications/status", &["get"]),
        ("/api/resources/report", &["post"]),
        ("/api/schedule-info", &["get"]),
        ("/api/schedule/plan", &["post"]),
        ("/api/schedule/tick", &["post"]),
        ("/api/hardware", &["get"]),
        ("/api/hardware/devices", &["get"]),
        ("/api/hardware/record", &["post"]),
        ("/api/dib/catalog", &["get"]),
        ("/api/ingest/capture", &["post"]),
        ("/api/tape/stitch", &["post"]),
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
        ("/api/assemble/render", &["post"]),
        ("/api/pipeline/plan", &["post"]),
        ("/api/mimir/record", &["post"]),
        ("/api/mimir/gop-plan", &["post"]),
        ("/api/push/plan", &["post"]),
        ("/api/push/run", &["post"]),
        ("/api/webhooks/test", &["post"]),
        ("/api/dib/probe", &["post"]),
        ("/api/dib/encode", &["post"]),
        ("/api/openapi.json", &["get"]),
    ];

    #[test]
    fn document_has_openapi31_info_and_version() {
        let doc = document();
        assert_eq!(doc["openapi"], "3.1.0");
        assert_eq!(doc["info"]["title"], "OpenCapture API");
        assert_eq!(doc["info"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(doc["paths"].as_object().unwrap().len(), EXPECTED.len());
        assert_eq!(EXPECTED.len(), 94);
    }

    #[test]
    fn document_describes_all_routes_and_methods() {
        let doc = document();
        let paths = doc["paths"].as_object().unwrap();
        for (path, methods) in EXPECTED {
            let item = paths.get(*path).unwrap_or_else(|| panic!("missing path {path}"));
            for m in *methods {
                assert!(item.get(*m).is_some(), "missing {m} on {path}");
            }
            // no undocumented methods on the declared paths
            for key in item.as_object().unwrap().keys() {
                assert!(methods.contains(&key.as_str()), "unexpected method {key} on {path}");
            }
        }
        let create = &doc["paths"]["/api/channels"]["post"];
        for code in ["201", "400", "409"] {
            assert!(create["responses"].get(code).is_some(), "POST /api/channels missing {code}");
        }
        let trigger_enum = create["requestBody"]["content"]["application/json"]["schema"]["properties"]["trigger"]["enum"]
            .as_array().unwrap();
        for kind in ["Manual", "DAI", "RecurringSegment", "CalDav", "WebService"] {
            assert!(trigger_enum.iter().any(|v| v == kind));
        }
        let get_ch = &doc["paths"]["/api/channels/{id}"]["get"];
        assert_eq!(get_ch["parameters"].as_array().unwrap().len(), 1);
        for code in ["200", "400", "404"] {
            assert!(get_ch["responses"].get(code).is_some(), "GET /api/channels/{{id}} missing {code}");
        }
        let action_params = doc["paths"]["/api/channels/{id}/{action}"]["post"]["parameters"]
            .as_array()
            .unwrap();
        assert_eq!(action_params.len(), 2);
        let enum_vals = action_params[1]["schema"]["enum"].as_array().unwrap();
        for verb in ["record", "stop", "complete", "reset", "queue"] {
            assert!(enum_vals.iter().any(|v| v == verb), "missing action {verb}");
        }
        // record body documents base_name and timed recording fields
        let record_props = &doc["paths"]["/api/channels/{id}/{action}"]["post"]["requestBody"]["content"]["application/json"]["schema"]["properties"];
        for key in ["base_name", "timed", "start_timecode", "stop_timecode", "duration_secs", "ignore_discontinuity"] {
            assert!(record_props.get(key).is_some(), "record request missing {key}");
        }
        // slate returns an SVG image
        assert!(doc["paths"]["/api/channels/{id}/slate.svg"]["get"]["responses"]["200"]["content"].get("image/svg+xml").is_some());
        // store creation documents alias + used_pct; group creation documents users + port
        let store_props = &doc["paths"]["/api/stores"]["post"]["requestBody"]["content"]["application/json"]["schema"]["properties"];
        for key in ["name", "location", "alias", "enabled", "used_pct", "policy"] {
            assert!(store_props.get(key).is_some(), "store request missing {key}");
        }
        let policy_props = store_props["policy"]["properties"].as_object().unwrap();
        for key in ["job_expiry_hours", "auto_cleanup", "cleanup_batch_limit", "purge_policy"] {
            assert!(policy_props.contains_key(key), "store policy schema missing {key}");
        }
        // trigger creation documents kind/config and test documents evaluation fields
        let trigger_props = &doc["paths"]["/api/triggers"]["post"]["requestBody"]["content"]["application/json"]["schema"]["properties"];
        for key in ["name", "kind", "channel_id", "enabled", "config"] {
            assert!(trigger_props.get(key).is_some(), "trigger request missing {key}");
        }
        let test_props = &doc["paths"]["/api/triggers/{id}/test"]["post"]["requestBody"]["content"]["application/json"]["schema"]["properties"];
        for key in ["apply", "now_secs", "action", "base_name", "segmentation_type_id", "event_id", "event_start_secs", "duration_minutes"] {
            assert!(test_props.get(key).is_some(), "trigger test request missing {key}");
        }
        for path in ["/api/stores/cleanup", "/api/stores/{name}/status", "/api/stores/{name}/cleanup", "/api/stores/{name}"] {
            assert!(doc["paths"].get(path).is_some(), "missing store lifecycle path {path}");
        }
        let put_store = &doc["paths"]["/api/stores/{name}"]["put"];
        for code in ["200", "400", "404"] {
            assert!(put_store["responses"].get(code).is_some(), "PUT store missing {code}");
        }
        let group_props = &doc["paths"]["/api/groups"]["post"]["requestBody"]["content"]["application/json"]["schema"]["properties"];
        for key in ["name", "address", "port", "users"] {
            assert!(group_props.get(key).is_some(), "group request missing {key}");
        }
        // settings document live_stream_url + thresholds
        let settings_props = &doc["paths"]["/api/settings"]["post"]["requestBody"]["content"]["application/json"]["schema"]["properties"];
        for key in ["live_stream_url", "warn_pct", "critical_pct", "job_expiry_hours", "thresholds"] {
            assert!(settings_props.get(key).is_some(), "settings request missing {key}");
        }
        // workflows GET and jobs GET expose the optional action filter
        for path in ["/api/workflows", "/api/jobs"] {
            let params = doc["paths"][path]["get"]["parameters"].as_array().unwrap();
            assert_eq!(params[0]["name"], "action", "{path} missing action query parameter");
        }
        // workflows PUT is documented with 200/400/404/409
        let put_wf = &doc["paths"]["/api/workflows/{id}"]["put"];
        for code in ["200", "400", "404", "409"] {
            assert!(put_wf["responses"].get(code).is_some(), "PUT workflow missing {code}");
        }
    }
}
