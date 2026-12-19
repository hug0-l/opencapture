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
- Live Store lifecycle (R-046): `src/storage.rs` owns `StorePolicy` (per-store `job_expiry_hours`
  override — `null` inherits the global `settings.job_expiry_hours`, `0` disables — `auto_cleanup`,
  bounded `cleanup_batch_limit` 1..=1000, `purge_policy` `ExpiredOnly`/`OldestFirst`),
  `CleanupRun`/`StoreCleanupStats` (newest-first, max 20 runs), `expiry_age_secs`,
  `job_expired_at` and deterministic `select_cleanup_jobs` (expired terminal jobs oldest-first;
  `OldestFirst` adds the oldest remaining terminal jobs only under Critical reported usage;
  jobs with unknown `created_secs == 0` are ineligible). `CaptureEngine::run_store_cleanup`
  implements bounded job-record purge (Complete/Failed jobs only; no filesystem deletion),
  `run_auto_store_cleanups` drives scheduler ticks, and stores/usage/cleanup stats are persisted in
  the engine snapshot. `GET/PUT/DELETE /api/stores/{name}`, `GET /api/stores/{name}/{status,cleanup}`,
  `POST /api/stores/{name}/cleanup` and `POST /api/stores/cleanup` expose the lifecycle; the Web GUI
  Live Stores view edits policies and runs status/preview/cleanup.
- Triggers (R-046): `src/triggers.rs` defines persisted `CaptureTrigger` records
  (`Manual`, `DAI`, `RecurringSegment`, `CalDav`, `WebService`) with kind-specific validated config,
  unique names/ports, per-trigger metrics and a newest-20 evaluation audit. `triggers::evaluate`
  is deterministic against real engine state: dry-run predicts the channel/job transition without
  mutating (DAI uses a cloned state machine), `apply: true` performs the real
  start/stop/queue transition. RecurringSegment triggers use a persisted `next_due_secs` boundary
  advanced in O(1) and are fired by `POST /api/schedule/tick` / the serve idle loop. CRUD and
  evaluation are exposed at `/api/triggers`, `/api/triggers/metrics`, `/api/triggers/{id}`,
  `/api/triggers/{id}/{enable,disable,test}`; triggers/metrics/audit persist in the engine snapshot
  (runtime DAI arming state is process-local and reset on edits/toggle).
- UI localization (R-102): `ui/i18n.js` is an embedded, self-contained runtime exposing
  `window.OcI18n` (and a CommonJS export for `tests/ui_i18n_test.js`). English is the default source
  language; `zh-Hant` (Traditional Chinese) is stored in one dictionary with an identical
  English key set. The runtime translates DOM text nodes and `title`/`aria-label`/`placeholder`/`alt`
  attributes via exact entries and `{0}`/`{1}` template patterns, tracks originals so live
  2 s-refresh updates and language switches stay reversible, persists `opencapture.language` in
  `localStorage`, sets `<html lang>` / `data-language`, and exposes `t(source, vars)` for dynamic
  messages. Numeric-prefixed count patterns only match digits so unknown sentences are never mangled;
  unknown/server-origin strings fall back to English. `ui/app.js` binds `#language-select` to
  `OcI18n.setLanguage`.
