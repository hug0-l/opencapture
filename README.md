# OpenCapture

Rust clean-room reimplementation of a Telestream Lightspeed Live Capture-class live/tape capture
suite.

- Specs: `../cleanroom-spec/30-capture-4.0.1-spec.md`, `31-capture-options-workflows-deepdive.md`
- Decisions: `../cleanroom-spec/96-unknowns-register.md`

## Services (planned)
- `oc-source` (ports 8083/8084/8086 web, 8090 Source Manager, 15000 REST): sources SDI/TS/RTMP/SRT/NDI/ST2110+NMOS
- `oc-live` (17000/19000/<action port> REST): capture workflows, triggers (Manual, DAI/SCTE-104,
  Recurring Segment, CalDAV, Web Service), outputs (Mimir naming, HLS/DASH proxies, S3 Push/Deploy)
- `oc-snmp` (enterprise OID 47445 branch; 5 status objects, 3 notifications)
- Storage rules (Live Store), support bundle + NLog-style per-process logging layout

## Status
- [x] workspace member, crate scaffold (trigger state machine skeleton)
- [ ] workflow JSON schema, job engine, channels, source adapters, web apps, REST, SNMP
