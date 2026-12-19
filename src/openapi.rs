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

fn id_param(name: &str, description: &str) -> Value {
    json!({
        "name": name,
        "in": "path",
        "required": true,
        "description": description,
        "schema": { "type": "integer", "format": "int64", "minimum": 1 }
    })
}

/// Build the OpenAPI 3.1 JSON document for the existing OpenCapture HTTP routes.
pub fn document() -> Value {
    json!({
        "openapi": OPENAPI_VERSION,
        "info": {
            "title": INFO_TITLE,
            "version": env!("CARGO_PKG_VERSION"),
            "description": "OpenCapture clean-room REST contract: channels, jobs, sources, SNMP view, workflows and source types.",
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
                }
            },
            "/api/channels/{id}/{action}": {
                "post": {
                    "summary": "Operate a channel (record, stop, complete, reset)",
                    "parameters": [
                        id_param("id", "Channel id"),
                        {
                            "name": "action",
                            "in": "path",
                            "required": true,
                            "description": "Channel control verb",
                            "schema": {
                                "type": "string",
                                "enum": ["record", "stop", "complete", "reset"]
                            }
                        }
                    ],
                    "responses": {
                        "200": json_response("Updated channel state"),
                        "400": json_response("Bad channel id"),
                        "404": json_response("Channel or action not found"),
                        "409": json_response("Illegal state transition")
                    }
                }
            },
            "/api/jobs": {
                "get": {
                    "summary": "List capture jobs",
                    "responses": { "200": json_response("Jobs") }
                }
            },
            "/api/snmp": {
                "get": {
                    "summary": "SNMP MIB object/notification view (exact OIDs)",
                    "responses": { "200": json_response("SNMP view") }
                }
            },
            "/api/workflows": {
                "get": {
                    "summary": "List workflow JSON documents",
                    "responses": { "200": json_response("Workflows") }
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
            "/api/jobs/{id}/start": {
                "post": {
                    "summary": "Start a queued job (moves its channel Queued -> Recording)",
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

    #[test]
    fn document_has_openapi31_info_and_version() {
        let doc = document();
        assert_eq!(doc["openapi"], "3.1.0");
        assert_eq!(doc["info"]["title"], "OpenCapture API");
        assert_eq!(doc["info"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(doc["paths"].as_object().unwrap().len(), 15);
    }

    #[test]
    fn document_describes_all_routes_and_methods() {
        let doc = document();
        let paths = doc["paths"].as_object().unwrap();
        let expected: &[(&str, &[&str])] = &[
            ("/health", &["get"]),
            ("/api/version", &["get"]),
            ("/api/sources", &["get"]),
            ("/api/channels", &["get", "post"]),
            ("/api/channels/{id}", &["get"]),
            ("/api/channels/{id}/{action}", &["post"]),
            ("/api/jobs", &["get"]),
            ("/api/snmp", &["get"]),
            ("/api/workflows", &["get", "post"]),
            ("/api/workflows/{id}", &["get", "delete"]),
            ("/api/workflows/{id}/run", &["post"]),
            ("/api/source-types", &["get"]),
            ("/api/schedule-info", &["get"]),
            ("/api/jobs/{id}/start", &["post"]),
            ("/api/openapi.json", &["get"]),
        ];
        for (path, methods) in expected {
            let item = paths.get(*path).unwrap_or_else(|| panic!("missing path {path}"));
            for m in *methods {
                assert!(item.get(*m).is_some(), "missing {m} on {path}");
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
        for verb in ["record", "stop", "complete", "reset"] {
            assert!(enum_vals.iter().any(|v| v == verb));
        }
    }
}
