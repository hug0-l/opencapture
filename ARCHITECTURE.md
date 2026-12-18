# OpenCapture architecture (draft)

Bundled suite: one installer/bundle produces three products from one workspace —
**Capture** (`capture`, LC-*), **Source** (`source`, LS-*), **Stream** (`stream`, LV-*) — plus the
shared `OpenCapture Persistence Service`. The machine-readable manifest is `src/suite.rs`.

- Services per role: source manager, live job engine, SNMP agent. Workflow document = own JSON
  (`src/spec.rs`, LC-08 decision): name, source, trigger, actions (Capture/Tape/Push/Deploy),
  outputs (Mimir/HLS/DASH/S3Push/S3Deploy/File).
- Trigger engine states: Waiting / Queued / Recording / Pending / Complete / Failed.
- Outputs: primary/secondary/tertiary templates; Mimir = highres.NNNNNN.ts + webproxy.NNNNNN.ts
  (same index) + live.NNNNN.jpg 320x180 @1/s; Push = Open mode S3 realtime; Deploy = Closed mode.
- SNMP OIDs exactly per evidence/capture-snmp-mib-objects.tsv (hotfix: header comment stale; ASN.1 wins).
- Persistence: one etcd-compatible KV service shared by Source and Stream (own keyspace/schema);
  no vendor keys or endpoints.
- Codec/media policy: native open formats; patent-encumbered codecs only through an optional
  runtime FFmpeg bridge. Vendor codec/AMA/QuickTime binaries are never reused.
