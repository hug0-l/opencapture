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

## Web GUI
`opencapture serve <port>` serves a self-contained dark operations console compiled into the binary
(`ui/index.html`, `ui/app.js`, `ui/style.css` via `include_str!` in `src/ui.rs`). Assets use own
OpenCapture branding, handwritten CSS/JS, and make no external network requests:

| Route | Response |
|---|---|
| `GET /` | Console page (`text/html; charset=utf-8`) |
| `GET /ui/app.js` | Console logic (`text/javascript; charset=utf-8`) |
| `GET /ui/style.css` | Console theme (`text/css; charset=utf-8`) |

Top app bar: **Live Capture** (default), **Tape Capture**, **Source Manager**, **Group Portal**,
**Live Stream**, **System Settings**, **Live Stores**, **Triggers**, **SNMP**; plus API health dot,
version and an **OpenAPI** link to `/api/openapi.json`.

- **Live Capture** — three-pane workbench aligned with the documented Capture web-app layout
  (character names only): left **Selection Panel** (`Channel Groups`, `Status`, `Channels`), centre
  **Channel Previews** toolbar (`Record All`, `Stop All`, `Sort` by Name/Source/Trigger, `Name Filter`
  with `*` wildcard) and channel cards (state badge, Program/Encode/Preview pipeline chips, and
  Record/Stop/Complete/Reset actions), right **Channel Display and Information** plus the **Status**
  (`Channel Status`) panel. **Record** opens a Record dialog with the documented fields (`Channel
  Name(s)`, `Primary Output Location`, `Secondary Output Location`, `Base Name`, `Timed Recording`,
  `Start (Timecode)`, `Stop (Timecode)`, `Duration`, `Record Duration`, `Ignore Discontinuity`) and the
  timecode rule (start <=60 s in the past = immediate; >60 s = next day / +24 h), mapped to
  `POST /api/channels/{id}/record`. Fields not accepted by the API stay disabled. **Workflows & Jobs**
  keeps the new-channel form, workflow create form (form or raw JSON), workflow run/delete and jobs
  table.
- **Source Manager** — one workspace with sub-views (`Sources`, `System Settings`, `Live Stores`,
  `Triggers`), each also reachable directly from the top app bar. Sources shows `/api/source-types`
  kind cards, the normative SRT defaults and generated read-only `Configure Source` fieldsets per
  type (SDI, TS, RTMP, SRT, NDI, ST 2110). System Settings lists the documented reference ports
  (REST 15000, Source Manager 8090, Group Portal 8084, preview 1024–65534, RTMP 1935, NMOS 1.3 /
  4212 / 3215). Live Stores reflects `src/storage.rs` (default `D:\`, 90% warning / 98% critical disk
  thresholds, UNC alias rule, 24 h job expiry). Triggers lists the five trigger kinds (Manual, DAI,
  Recurring Segment 5–480 min, CalDAV 15 min–9 h, Web Service port 17000 / 16-job queue).
- **Tape Capture**, **Group Portal**, **Live Stream** — planned workspaces; documented panel names are
  rendered disabled with a "not available in this build" banner.
- **SNMP** — scalars, live source OID table, notifications and status group.

The active workspace auto-refreshes every 2 s and API errors are shown inline. All existing `/api/*`
routes are unchanged.

```powershell
cargo run -- serve 8080   # then open http://127.0.0.1:8080/
```

## Status
- [x] bundle manifest (`suite.rs`) for Capture + Source + Stream
- [x] workflow JSON document schema (LC-08) + `/api/workflows` REST (GET/POST/GET id/DELETE/run)
- [x] OpenAPI 3.1 document (`/api/openapi.json`, `openapi.rs`) and source-type model
  (`/api/source-types`, `sources.rs`: SDI/TS/RTMP/SRT/NDI/ST2110 + SRT defaults per LC-04)
- [x] capture engine, triggers, Mimir naming, DAI rules, SNMP OID view, HTTP API, rules
- [x] embedded Web GUI aligned with the documented Capture app structure (`ui/` assets + `src/ui.rs`,
  served by `opencapture serve <port>`): Live Capture 3-pane workbench + Record dialog + Workflows &
  Jobs, Source Manager workspace (Configure Source fieldsets, System Settings, Live Stores,
  Triggers), planned Tape Capture / Group Portal / Live Stream panels, SNMP; health/version top bar;
  OpenAPI link; 2 s auto-refresh; inline API errors; unit + HTTP integration tests
- [ ] source/stream service models, channel workers, source adapters, bundle installer
