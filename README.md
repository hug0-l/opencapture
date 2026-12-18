# OpenCapture

Rust clean-room reimplementation of a Telestream Lightspeed-class live/tape capture suite.
**Bundled suite**: one repository / one bundle installs three products that share the persistence
service and codec/media policy:

| Bundle id | Own product | Spec | Original specimen | Requirement prefix |
|---|---|---|---|---|
| `capture` | OpenCapture Capture | `cleanroom-spec/30-capture-4.0.1-spec.md`, `31-*` | Lightspeed Live Capture 4.0.1 | `LC-*` |
| `source` | OpenCapture Source | `cleanroom-spec/40-livesource-3.3.0-spec.md` | Live Source 3.3.0.813 | `LS-*` |
| `stream` | OpenCapture Stream | `cleanroom-spec/50-livestream-3.1.7-spec.md` | Live Stream 3.1.7.17 | `LV-*` |

Decisions: `cleanroom-spec/96-unknowns-register.md`. The bundle manifest is machine-readable in
`src/suite.rs`; `opencapture suite` prints it as JSON (bundle name, shared persistence service,
services, install dirs, binaries).

## Services (planned)
- `oc-source` (ports 8083/8084/8086 web, 8090 Source Manager, 15000 REST): sources SDI/TS/RTMP/SRT/NDI/ST2110+NMOS
- `oc-live` (17000/19000/<action port> REST): capture workflows, triggers (Manual, DAI/SCTE-104,
  Recurring Segment, CalDAV, Web Service), outputs (Mimir naming, HLS/DASH proxies, S3 Push/Deploy)
- `oc-snmp` (enterprise OID 47445 branch; 5 status objects, 3 notifications)
- Shared persistence role: `OpenCapture Persistence Service` (etcd-compatible KV, own schema)
- Storage rules (Live Store), support bundle + NLog-style per-process logging layout

## Status
- [x] bundle manifest (`suite.rs`) for Capture + Source + Stream
- [x] workflow JSON document schema (LC-08) + `/api/workflows` REST (GET/POST/GET id/DELETE/run)
- [x] OpenAPI 3.1 document (`/api/openapi.json`, `openapi.rs`) and source-type model
  (`/api/source-types`, `sources.rs`: SDI/TS/RTMP/SRT/NDI/ST2110 + SRT defaults per LC-04)
- [x] capture engine, triggers, Mimir naming, DAI rules, SNMP OID view, HTTP API, rules
- [ ] source/stream service models, channel workers, source adapters, web apps, bundle installer
