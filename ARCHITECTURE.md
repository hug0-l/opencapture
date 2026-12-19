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
- Outbound HTTP(S): one shared `ureq` + `rustls` client in `src/push_exec.rs` performs verified TLS
  (public webpki roots plus an optional custom CA PEM from `OC_CAPTURE_TLS_CA_FILE`) for CapturePush
  PUT uploads (`/api/push/run`, background push daemon) and the webhook test/delivery endpoint
  (`POST /api/webhooks/test`). Retry semantics for pushes are unchanged (retry transport/TLS errors,
  408/429 and 5xx; stop on other 4xx); TLS failures are surfaced as `TLS error: ...`.
- Native DIB FFmpeg backend (R-047): `src/dib_exec.rs` maps validated DIB catalog identifiers
  (`src/dib.rs`: package types, container/video/audio formats) through explicit mapping tables to
  FFmpeg muxers/encoders, checks `ffmpeg -encoders`/`-muxers` at request time, and exposes
  `POST /api/dib/probe` (capability/mapping report + optional ffprobe input probe) and
  `POST /api/dib/encode` (file/URL/`lavfi:` input, new/empty output directory, bounded per-pass
  timeouts, cleanup on failure, HLS/CMAF variants + segment duration, args-array execution without a
  shell, report with magic bytes, ffprobe summaries and native manifest inspection). Unsupported but
  valid catalog combinations return 422; invalid catalog identifiers return 400.
- Third-party notices: `THIRD_PARTY_NOTICES.md` and `third_party/licenses/<crate>-<version>/` record
  every Cargo.lock crate (exact version, SPDX expression, usage, copied license texts); all resolved
  licenses are permissive.
