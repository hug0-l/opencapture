# OpenCapture

Rust clean-room reimplementation of a reference-class live/tape capture suite.
**Bundled suite**: one repository / one bundle installs three products that share the persistence
service and codec/media policy:

| Bundle id | Own product | Spec | Original specimen | Requirement prefix |
|---|---|---|---|---|
| `capture` | OpenCapture Capture | `cleanroom-spec/local design notes`, `31-*` | the original capture platform 4.0.1 | `LC-*` |
| `source` | OpenCapture Source | `cleanroom-spec/local design notes` | the source service | `LS-*` |
| `stream` | OpenCapture Stream | `cleanroom-spec/local design notes` | the streaming service | `LV-*` |

Decisions: `cleanroom-spec/96-unknowns-register.md`. The bundle manifest is machine-readable in
`src/suite.rs`; `opencapture suite` prints it as JSON (bundle name, shared persistence service,
services, install dirs, binaries).

## Services (planned)
- `oc-source` (ports 8083/8084/8086 web, 8090 Source Manager, 15000 REST): sources SDI/TS/RTMP/SRT/NDI/ST2110+NMOS
- `oc-live` (17000/19000/<action port> REST): capture workflows, triggers (Manual, DAI/SCTE-104,
  Recurring Segment, CalDAV, Web Service), outputs (Mimir naming, HLS/DASH proxies, S3 Push/Deploy)
- `oc-snmp` (enterprise OID 47445 branch; 26 MIB symbols, 7 readable status scalars,
  3 notifications; built-in minimal SNMPv2c UDP agent — see below)
- Shared persistence role: `OpenCapture Persistence Service` (etcd-compatible KV, own schema)
- Storage rules (Live Store), support bundle + NLog-style per-process logging layout

## HTTP API (all persisted in engine state)

Dependencies: `serde_json` plus the verified-TLS outbound client crates `ureq`, `rustls`,
`rustls-pemfile` and `webpki-roots` (dev-dependency `rcgen` for loopback TLS test certificates; see
`THIRD_PARTY_NOTICES.md`). The HTTP API server itself remains std-only in `src/http.rs`. The OpenAPI 3.1
contract at `GET /api/openapi.json` documents every route below (`src/openapi.rs`).

| Route | Purpose |
|---|---|
| `GET /health`, `GET /api/version` | health + product version |
| `GET /api/sources`, `GET/POST /api/channels`, `GET/PUT /api/channels/{id}` | channel-bound sources and capture channels; channels carry optional `capture_input` (ffmpeg input: path, URL, or `lavfi:<graph>`), `capture_out` and `capture_seconds` (0.1–86400), creatable via `POST /api/channels` and updatable via `PUT /api/channels/{id}` (`null`/blank clears) |
| `POST /api/channels/{id}/{record,stop,complete,reset,queue}` | channel control; `record`/`queue` accept an optional JSON body; next-day timed recordings are queued (`scheduled_start_secs`) until the scheduler tick starts them; whenever a channel with `capture_input` enters `Recording` (manual record, scheduled tick, workflow run, job start, DAI/CalDAV start) the bound ffmpeg ingest worker spawns automatically, and `stop`/`complete`/`reset` kill and remove it (`stopped_ingest`) |
| `POST /api/channels/{id}/dai` | feed one SCTE-104 marker to the channel's stateful `DaiTrigger` (`rules_xml`/`xml`/`rules` + `segmentation_type_id`/`event_id`); Start on a Waiting channel starts recording, Stop on a Recording channel stops it; returns `matched`/`action`/`state` (+ rule, extracted, recording, armed_event_id, job, reason) |
| `POST /api/channels/{id}/caldav/event` | CalDAV event intake `{event_start_secs, duration_minutes, now_secs?}`: validates duration 15–540 min and the 1 h queue window via `schedule` helpers; an event due now starts the channel (`action: started`), a future event inside the window is queued until `tick_time` (`action: queued`); otherwise 409 with `reason` |
| `GET /api/channels/{id}/slate.svg` | generated SVG preview slate for the channel (name, source, trigger, state) |
| `GET /api/jobs[?action=…]`, `POST /api/jobs/{id}/start` | jobs with base name, timing options (`start_offset_secs`, `next_day`, `scheduled_start_secs`), state; optional workflow-action filter |
| `GET /api/channel-groups` | derived groups: All Channels, per trigger kind, per source name (counts + channel ids) |
| `GET/POST /api/workflows[?action=…]`, `GET/PUT/DELETE /api/workflows/{id}`, `POST /api/workflows/{id}/run` | workflow documents (LC-08 schema; actions `Capture`, `Tape`, `Push`, `Deploy`); create, replace (PUT), delete, run with optional `base_name` |
| `GET /api/source-types` | six source kinds (SDI/TS/RTMP/SRT/NDI/ST2110) with per-kind defaults and SRT defaults |
| `GET/POST /api/source-defs`, `GET/PUT/DELETE /api/source-defs/{id}` | source definitions (`sources::Source`): name rules, unique names, config overlaid on per-kind defaults and validated |
| `GET/POST/DELETE /api/stores` (`DELETE` takes body `{name}`), `GET/PUT/DELETE /api/stores/{name}` | Live Stores (`storage::LiveStore`): `validate_live_store` (name/location required, alias requires both UNC paths), duplicate names 409, reported `used_pct` → `disk_state` from active thresholds. Creation accepts a `policy` (`job_expiry_hours` null/0..=8760, `auto_cleanup`, `cleanup_batch_limit` 1..=1000, `purge_policy` `ExpiredOnly`/`OldestFirst`); `PUT` applies an atomic partial update (`location`, `alias`, `enabled`, `policy`; name immutable); list/detail include `policy`, `effective_expiry_hours`, cleanup stats and terminal/expired job counts |
| `GET /api/stores/{name}/status`, `GET /api/stores/{name}/cleanup`, `POST /api/stores/{name}/cleanup`, `POST /api/stores/cleanup` | Live Store lifecycle depth: status/detail includes an expiry summary and bounded cleanup preview; `POST /api/stores/{name}/cleanup` runs a bounded manual job-record purge (`batch_limit`, optional `purge_policy`/`job_expiry_hours`/`dry_run`/`now_secs`; expired terminal jobs oldest-first, then under `OldestFirst` + Critical reported usage the oldest remaining terminal jobs with known `created_secs`, never exceeding the batch limit; dry runs do not mutate; real runs append a cleanup history entry, max 20). `POST /api/stores/cleanup` and `POST /api/schedule/tick` run automatic cleanup for enabled `auto_cleanup` stores (empty auto runs are not recorded). Cleanup purges terminal (Complete/Failed) job records only; files on disk are not deleted |
| `GET/POST /api/triggers`, `GET /api/triggers/metrics`, `GET/PUT/DELETE /api/triggers/{id}`, `POST /api/triggers/{id}/{enable,disable,test}` | Persisted triggers (`triggers::CaptureTrigger`) bound to a real channel: kinds `Manual`, `DAI` (rules XML validated with `dai::parse_dai_rules`), `RecurringSegment` (5–480 min, `next_due_secs`), `CalDav` (http/https calendar URL, 15–540 min), `WebService` (port not in reserved set, unique across triggers). Unique names/ports (409), existing channel required (400), limit 256 triggers. `POST /api/triggers/{id}/test` deterministically evaluates the real engine state machine: dry run by default; `apply: true` performs the real start/stop/queue transition (Manual start/stop, stateful DAI marker start/stop armed by event id, RecurringSegment due boundary start, CalDAV due-now start or 1 h queue-window queue, WebService queue with the 16-job limit). Every evaluation updates persisted per-trigger metrics and the newest 20 audit entries. `/api/schedule/tick` also fires due enabled `RecurringSegment` triggers |
| `GET/POST/PUT/DELETE /api/groups`, `PUT/DELETE /api/groups/{id-or-name}` (`DELETE` also accepts body `{id}` or `{name}`) | Group Portal groups `{name, address, port, users[]}`; users as `{name, role}` or plain name (role Operator); roles `Administrator`, `Operator`, `Scheduler`, `Monitor`; default port 8084 |
| `GET/POST /api/settings` | `live_stream_url` (default `http://localhost:8089/`, HTTP/HTTPS only) + storage thresholds (`warn_pct` 90, `critical_pct` 98, `job_expiry_hours` 24); partial, atomic updates |
| `GET /api/snmp`, `GET /api/snmp/traps`, `POST /api/snmp/traps/preview` | SNMP OID view, the three MIB notifications with trap OID + varbind OID order + examples, and `TrapEvent` varbind preview (`kind` `los`/`encoder`/`disk`) |
| `GET/POST /api/snmp/agent`, `POST /api/snmp/traps/send` | own minimal SNMPv2c UDP agent config/status (defaults bind `127.0.0.1`, port 163, community `public`, stopped until `enabled: true`) and Trapv2 send `{kind, target?, community?, server_name?, ...}` (default target `127.0.0.1:162`) |
| `POST /api/dai/rules/parse`, `POST /api/dai/match` | DAI rules XML → `DaiRule` JSON (raw XML, `{xml}` or `{rules_xml}`/`{rules}`); feed one SCTE-104 marker to `DaiTrigger::on_marker` and return the matched rule/action (`Start`/`Stop`) |
| `GET /api/mimir`, `POST /api/mimir/{start,emit,stop}` | `MimirWriter` state in engine state; `start` `{base_name, source_file?, out_dir?}` (with `source_file` runs real ffmpeg slicing and returns `real: {segments, webproxy_segments, thumbnails}`), `emit` segment JSON (`highres.NNNNNN.ts` / `webproxy.NNNNNN.ts` / `live.NNNNN.jpg`, 409 when stopped; real sessions add `file`, `webproxy_file`, `thumbnail_file`), `stop` |
| `POST /api/mimir/record`, `POST /api/mimir/gop-plan` | ffmpeg segment muxer writing real `highres.%06d.ts`, scaled 640x360 H.264/AAC `webproxy.%06d.ts` proxy segments and 1 fps 320x180 `live.%05d.jpg` thumbnails; GOP sizing helper |
| `POST /api/ingest/capture`, `POST /api/ingest/worker` | bounded ffmpeg capture to MPEG-TS; per-channel background ingest worker registry (`start`/`stop`/`status`) |
| `POST /api/tape/stitch`, `POST /api/assemble/render` | ffmpeg concat stitcher; SubClipAssemble renderer `{clips:[{path,start,end}|{canvas:seconds}], out}` that trims by head/tail seconds, inserts optional black/silent canvas fillers and concatenates in order into an H.264/AAC file |
| `GET /api/dib/catalog`, `POST /api/dib/probe`, `POST /api/dib/encode` | DIB catalog; FFmpeg-backed capability/mapping probe (`ffmpeg -encoders`/`-muxers`, optional mapping resolution and ffprobe input probe); real encode of validated package/container + codec mappings into a new or empty `out_dir` (HLS/HLS live/CMAF/CMAF live, DASH/DASH live, MPEG2_TS, MPEG4, FragmentedMPEG4, MXF/MXF_OP1A, ProRes, MOV, AVI, MKV, WEBM, FLV, ASF, GIF, PNG/DPX/TIFF/BMP sequences, Y4M, WAV/WAV64/AIFF/CAF, MPEG_AUDIO, AAC, FLAC, AC3, PCM, AMR, HssPackage) with 400 invalid catalog names, 422 unsupported combinations, bounded timeouts/cleanup, HLS/CMAF `variants` + `segment_duration`, and a JSON report (files, magic bytes, ffprobe summaries, native manifest inspection) |
| `POST /api/pipeline/plan`, `POST /api/hardware/{record}`, `POST /api/push/{plan,run}`, `POST /api/webhooks/test` | pipeline stage graph, avio hardware bridge, CapturePush planning and threaded HTTP/HTTPS PUT uploads (verified TLS with public roots plus optional custom CA PEM via `OC_CAPTURE_TLS_CA_FILE`), webhook test/delivery endpoint using the same client |
| `POST /api/stores/{name}/usage` | Record operator-reported `used_pct` for a Live Store; returns `{name, used_pct, state, thresholds}` using active settings thresholds (defaults 90/98); `GET /api/stores` exposes `used_pct`/`disk_state`/`state` |
| `GET /api/schedule-info`, `POST /api/schedule/plan`, `POST /api/schedule/tick` | Trigger/schedule limits and planning helper (`plan_window` + optional `recurring_segment_count`, `caldav_queue_allows`, `valid_caldav_duration`); `tick` runs `CaptureEngine::tick_time(now_secs?)`, fires due `RecurringSegment` triggers and runs automatic Live Store cleanup, returning `{started: [job ids], now_secs, ingest?: [worker snapshots], triggers?: [...], store_cleanup?: [...]}` |
| `PUT /api/channels/{id}/options` | Per-channel console options: `gang`, `timecode_source` (`Source`, `Computer Clock`, `None`, `Analog LTC`, `RS422`), `labels`, `variables`, `primary_output`, `secondary_output`, `audio_muted`, `audio_pair` (1–8), `disable_cue`; partial and atomic |
| `GET /api/channels/{id}/preview` | Channel preview payload from live engine state: state word, timecode, 8-pair audio level payload, video/audio details, outputs, labels/variables, source-file selections, ingest worker snapshot, burn-in settings/metadata plan (`burn_in`, `burn_in_plan`) and generated preview frame URL (`?now=` optional for deterministic tests) |
| `POST /api/channels/gang` | Gang actions `gang_all`, `ungang_all`, `record_ganged`, `stop_ganged`, `record_all`, `stop_all`; record/stop actions accept Record dialog options and are gated by `preferences.immediate_ganged_start` / `immediate_ganged_stop` (409 when gated); `POST /api/channels/{id}/fail` marks a channel and its active jobs Failed |
| `POST /api/channels/{id}/record` (extended) | Record dialog options additionally accept `primary_output`, `secondary_output`, `disable_cue` and persist them on jobs; Timed Recording is rejected for Recurring Segment channels; ≤60 s past start is immediate, >60 s past schedules +24 h, Stop Mark-OUT is exclusive, and `duration_secs` overrides Stop |
| `GET /api/notifications/status`, `POST /api/resources/report` | Notification Settings evaluation against host metrics (OS APIs for disk/CPU/memory) + operator/host-agent reported GPU/NIC/other percentages; returns `{enabled, thresholds, metrics, warnings, detected}`; warnings are non-blocking. `POST /api/settings` additionally accepts `preferences`, `notifications` (disk 90/98, CPU 80/90 max 112, GPU util 90/100, GPU memory 90/95, memory 90/95, NIC 90/95) and `network` (RTMP 1935, preview ports 1024–65534) |
| `GET/POST /api/tape/tapes`, `PUT/DELETE /api/tape/tapes/{id}`, `GET/POST /api/tape/clips`, `PUT/DELETE /api/tape/clips/{id}` | Tape Capture tape/clip store: Clip Name, Mark In/Out, Duration/Duration Lock (Mark-In edit shifts Mark Out when locked; Duration edit updates Mark Out; Mark-OUT excluded), metadata/log maps, trash/restore; deleting a tape deletes its clips |
| `POST /api/tape/order`, `GET /api/tape/edl`, `GET /api/tape/edl.csv`, `POST /api/tape/edl/import` | Clip stitch order + Timecode Override (default `01:00:00;00`); EDL CSV export `[workflowname].csv` with columns `Tape Name, Clip Name, Mark In, Mark Out`; import from `{csv}` or raw CSV creates missing tapes and quotes/commas safely |
| `POST /api/tape/capture/whole`, `POST /api/tape/capture/clips` | Whole Tape Capture and Capture Clips run a real Tape workflow through the workflow/channel/job model, mark clips captured, and log capture metadata/output locations/configuration names |
| `GET /api/groups/{id}`, `POST /api/groups/{id}/users`, `PUT/DELETE /api/groups/{id}/users/{name}`, `GET /api/groups/export`, `POST /api/groups/import` | Group Portal detail (connection/authentication/redundancy chiclets, systems derived from channels, extra servers, inactive specifications, peer address, open-source licensing note), user role CRUD, and groups.json export/import (`merge`/`replace`, validated atomically) |
| `GET /api/filename/tokens`, `POST /api/filename/preview` | Filename Pattern Editor token catalog (`{base}`, `{workflow}`, `{source}`, `{var:name}`, `{date}`, `{time}`, `{mmm}`, `{index}`, `{variable}`; prohibited characters rejected) and deterministic UTC rendering with `epoch_ms`, names and variables validation |
| `POST /api/tape/capture/clips` (`multi_tape`), `GET /api/tape/capture/runs`, `POST /api/tape/capture/run/{id}/advance`, `POST /api/tape/capture/run/{id}/resume` | Multi-tape capture runs: clips spanning tapes enter a run whose trailing tapes wait in channel/job state `WaitingForTape`; `advance` ends the current tape and returns a Resume prompt for the next tape (or completes the final tape), `resume` (or channel action `resume`) returns channel/job to `Recording`; runs list exposes `waiting` and `active` runs |
| `POST /api/groups/{id}/probe` | Bounded active TCP peer probe (`timeout_ms` 50–2000, default 600) with cached result; `GET /api/groups/{id}` connection chiclet becomes `Online`/`Offline` with latency/error, and changing address/port or deleting the group invalidates the cache |
| `GET/POST/DELETE /api/output-templates`, `GET/PUT/DELETE /api/output-templates/{id}`, `POST /api/output-templates/from-workflow/{id}` | Persisted Output Configuration templates (config name, container, video codec/bitrate/resolution, audio codec/bitrate/channels); unique names, atomic partial updates, delete blocked with 409 while referenced by a workflow `output_template_id` or output `template_id`. `from-workflow` converts a workflow's legacy inline `output_configurations` into templates, links matching outputs by `template_id` (so later template edits propagate to previews), and optionally clears the legacy list (`clear_legacy`, default true) |
| `GET /api/channels/{id}/preview` (audio) | Near-live audio levels: growing WAV/PCM is tail-sampled directly (last 1 s in Rust), MPEG-TS outputs use a bounded aligned tail window (last 512 KiB, 188-byte aligned, incomplete trailing packets dropped) streamed directly into ffmpeg stdin (`-i pipe:0`) without temporary files; other media use `-sseof -1` when large. Results are cached per path/size/mtime with a 250 ms TTL and exposed as `audio.source: "media"` + `audio.media_path`. Deterministic state-derived levels (`audio.source: "generated"`) are used only when no readable media/audio exists |
| `GET /api/notifications/status` (host readers) | Host metrics include GPU utilization (Windows PDH `GPU Engine(*)\Utilization Percentage`; Linux `/sys/class/drm`), GPU memory (Windows PDH `GPU Adapter Memory(*)\Dedicated Usage` + `Shared Usage`, with `GPU Process Memory` fallback: dedicated VRAM against display-class registry capacity and shared GPU memory against the Windows shared budget of half physical RAM, combined by taking the busier pool for threshold evaluation; Linux DRM `mem_info_vram_used`/`mem_info_vram_total`), and NIC utilization (Windows PDH `Network Interface(*)\Bytes Total/sec` vs `Current Bandwidth` with trimmed/case-insensitive matching and positional fallback; Linux `/proc/net/dev` vs sysfs speed with an initial 100 ms sample). Readings are bounded/cached; unavailable OS counters (including macOS) stay `null` and `POST /api/resources/report` overrides any metric |
| Workflow documents (extended) | Outputs carry `location`, `config_name`, `container`, `video_codec`, `audio_codec`, `template_id` (or `config_template_id`), optional full `mimir` configuration (segment duration 1–10 s, GOPs 1–30, highres 2–10 Mbit/s, webproxy 1–2 Mbit/s + frame size, audio bitrate/channels/mapping, JPEG quality 1–100), and optional `srt` configuration (server, mode Caller/Listener/Rendezvous, password 10–79 chars when set, timeout 1–60 s; file location required). Kind `SRT` and tertiary outputs are supported. Workflows also store `channel_group`, `labels`, `program` (Capture Program panel), `generate_variables`, `tape_action` (23 Tape Action Settings), `burn_in` (Time Code Burn-in Filter), `output_configurations`, and `output_template_id`. Template references are validated against `/api/output-templates`; previews resolve `output_template` details |
| Tape action execution | Tape captures apply `tape_action` to a `capture_plan`, policy metadata, and real simulated output handling: pre/post-roll durations and total roll window, RS422 frame delay shifting effective Mark In/Out, `Use Duration Over Markout`, discontinuity threshold/cooldown, `Abort on Discontinuity` precedence over Create New File (abort ignored for Whole Tape Capture), servo/rewind/stitch flags, stitch names/timecode override (`tape_action.timecode_override` when enabled, else clip stitch override/default `01:00:00;00`), and `generate_variables` resolved into `variables` plus output filename tokens (`Is Output Stitched`, `Primary Configuration`, `Secondary Configuration`, `Master Mob ID`, `Source Mob ID`, `Workflow Name`). Discontinuity events split real output files into `<stem>_partNNN<ext>` parts (see channels discontinuity row) and tape captures with `media_input` render Time Code Burn-in via ffmpeg `drawtext` when enabled (metadata-only plan otherwise). Physical VTR transport/servo, physical RS-422 device timing and broadcast-hardware file finalization remain hardware-side operations |
| Engine state snapshot / restart persistence | `CaptureEngine::snapshot_state` / `restore_state` and `save_state_file` / `load_state_file` persist channels, jobs (including `created_secs` for expiry; 0 = unknown and never expires), workflows, Live Stores with usage and cleanup policies/stats/history, persisted triggers with metrics/audit, and console state (tapes, clips, multi-tape runs, output templates, channel options, cached group probes, discontinuity split sessions, id counters). Malformed snapshots (bad store policy, duplicate trigger name/port, unknown trigger channel) are rejected atomically. `opencapture serve` loads and saves the snapshot when `OC_CAPTURE_STATE_FILE` is set (after requests, when scheduled jobs start, when triggers fire/cleanup runs and when background probe results arrive), so waiting/running multi-tape runs, split counters, stores and triggers survive restart |
| `POST /api/tape/capture/run/{id}/cancel` | Cancels a recording or waiting-for-tape multi-tape run: stops ingest, returns the channel to Waiting, marks the job Complete, marks the run and unfinished stages `cancelled`; later advance/resume/cancel return 409 |
| `POST /api/groups/{id}/probe` (modes + polling) | Probe `mode`: `tcp` (connect), `http` (`GET /health`, 2xx online), `websocket` (`GET /live/Test` upgrade, 101 online) or `auto` (HTTP → WebSocket → TCP fallback, reported via `probe.fallback`); bounded `timeout_ms` 50–2000. Optional `mode` and `poll_interval_secs` persist on the group; due periodic probes run on a bounded background worker pool (`GroupProbeScheduler`, up to 8 concurrent probes, results drained into cached state on serve idle iterations) so network latency never blocks request handling. Cached result updates the connection chiclet/method/http_status/latency/error |
| `POST /api/channels/{id}/discontinuity`, `GET /api/channels/{id}/discontinuity` | Explicit/source/timecode discontinuity events for a `Recording` channel: accepts `force`, `kind`/`source_status`/`timecode_status`, `frames_skipped`/`lost_frames`, `previous_timecode`+`timecode` (repeats/backward jumps always qualify; forward jumps count skipped frames), and deterministic `at_epoch`. Applies the bound workflow's Tape Action Settings: Ignore Discontinuity / Ignore Lost Frames / threshold / cooldown, then `Abort on Discontinuity` before `Create New File on Discontinuity` (abort is ignored for Whole Tape Capture). Create New File rotates the actual output into `<stem>_part001<ext>`, `<stem>_part002<ext>`, ... preserving closed-part bytes and restarting a bound ingest worker on the new part; Abort marks the channel/jobs `Failed` and running tape runs `aborted`. Responses expose action/reason, event, session parts/current path, and counters (`events`, `splits`, `aborted`, `ignored`, `cooldown_ignored`) |
| `POST /api/burn-in/render` | Renders a Time Code Burn-in over local media with ffmpeg `drawtext` using configured enable, X/Y position, font size, text/background colors and transparency (applied as text and box alpha). Uses explicit `burn_in` or a workflow's settings, detects a TrueType/OpenType font (env `OC_CAPTURE_BURN_IN_FONT`, preferred system fonts, then scanned fallback), and returns `filter`, `font`, `font_fallback`, output size and applied `burn_in`. Font/filter availability errors return 400 with `skipped: true` and a clear `burn-in unavailable` message; tape capture with `media_input` applies burn-in automatically and falls back to a metadata plan when skipped |

### Console UI depth

The embedded console (`GET /`) now exposes the Capture operator surfaces with real backend wiring:

- **Channel Previews**: dynamic thumbnail frames from `/api/channels/{id}/slate.svg` with timecode and
  state overlay, per-card Gang toggle, Timecode Source selector, queued/failed job counters, Channel
  Options menu (Labels / Variables / Recordings with recording table), Record Options, and a right-hand
  Channel Display with preview banner, generated live preview frame, 8-pair visual audio meters with
  active-pair selector and audio mute toggle, source-file selections, video/audio details and labels.
- **Gang actions**: toolbar Gang menu (Gang All, Ungang All, Record Ganged, Stop Ganged, Record Ganged
  Custom). Record/Stop actions honor Preferences gates and confirmation prompts.
- **Record dialog**: ganged channel checkboxes, Primary/Secondary Output Location, Base Name, Timed
  Recording Start/Stop/Duration, Record Duration, Ignore Discontinuity and Disable Cue.
- **Preferences / Notification Settings**: confirmation prompts before start/stop, immediate ganged
  start/stop gates, enable switch, File Drive and disk/CPU/GPU utilization/GPU memory/memory/NIC high
  and critical thresholds persisted in `/api/settings`; resource warnings appear as non-blocking
  banners. GPU threshold rows appear only when a GPU reading is detected/reported.
- **Tape Capture**: Clip panel (Clip Name, Mark In/Out, Duration, Duration Lock, Metadata, Log), Tapes
  panel (new/rename/trash/delete), Clips On Tape list, Clip Log toolbar (Set Clip Order, Capture Clips,
  Whole Tape Capture, Import/Export EDL), Clip Stitch Order + Timecode Override dialog, EDL import
  dialog, and a Preview Player with Cue timecode, Source Lock/Tape/Remote/RS422/Alarm indicators, 8-pair
  audio meters, VTR transport controls and keyboard shortcuts (`i o p j [ k ] Space l`, `?`).
- **Action Editor**: tabbed editor wired to workflow documents — Capture tabs `Program`, `Trigger`,
  `Primary Output`, `Secondary Output`, `Tertiary Output`; Tape tabs `Sources`, `Labels`, `Outputs`,
  `Settings` with all 23 Tape Action Settings, Generate Variables, and the Time Code Burn-in Filter
  (enable, X/Y, font size, text/background colors, transparency). Output editors support Output
  Location, Configuration Name, Container/Video/Audio codecs, Mimir configuration fields (segment
  duration, GOPs, highres/webproxy bitrate, frame size, audio bitrate/channels/mapping, JPEG quality),
  SRT Server/Mode/Password/Timeout, and a Filename Pattern token editor (Base Name, Workflow Name,
  Source Name, Variable, Date, Time, mmm, Index) with live preview through `/api/filename/preview`.
- **Multi-tape capture**: Capture Clips can run across clips on multiple tapes (`multi_tape` /
  Capture dialog checkbox). The clip log shows a waiting-for-tape prompt with `Resume` and
  `End Tape / Next Tape` actions; channel/job state is `WaitingForTape` between tapes.
- **Output Configuration templates**: the Templates panel includes full CRUD
  (`/api/output-templates`) of config name, container, video codec/bitrate/resolution, audio
  codec/bitrate/channels plus a Legacy Inline Configurations selector showing each workflow's
  `output_configurations` and a **Convert to Templates** action
  (`/api/output-templates/from-workflow/{id}`) with a clear-legacy option; each output editor
  has a Configuration Template selector that references a template id and fills the output
  defaults, staying in sync with later template edits.
- **Tape Action execution**: Tape Action Settings and Generate Variables are persisted, validated
  and applied to capture plans/variables/output filenames on tape captures. Discontinuity events
  run real simulated output splitting/abort policies over local capture files (see the channels
  discontinuity row), and burn-in renders real `drawtext` frames when a local `media_input` exists.
  Physical VTR transport/servo, physical RS-422 device timing and broadcast-hardware output
  finalization remain metadata/plans rather than driven against real hardware.
- **Multi-tape runs**: persist across engine restart via snapshots/`OC_CAPTURE_STATE_FILE`; the clip
  log prompt includes `Resume`, `End Tape / Next Tape` and `Cancel Run` actions.
- **Group Portal probing**: Probe Mode (tcp/http/websocket/auto) and Probe Poll Interval (0 disables
  background polling; 5–3600 s) are saved with the group; `Probe Connection` runs the configured
  probe and updates the Connection chiclet (Online/Offline/Configured) with method, HTTP status,
  fallback, mode and latency. Periodic probes run concurrently on the bounded background probe
  scheduler so slow peers do not stall the serve loop or each other.
- **Audio meter source**: the Channel Display audio panel shows whether levels came from real media
  analysis (`Audio source: media`) or the deterministic fallback (`generated`).
- **Source Manager / System Settings**: typed configuration sections, Advanced Mode toggle hiding
  developer fields, network settings (RTMP port, preview port range), Preferences and Notification
  Settings forms, inline validation.
- **Group Portal**: group table plus Group Details panel with connection/authentication/redundancy
  status chiclets, Systems table, Extra Servers, Inactive Specifications, peer address update, user
  add/role-save/remove management, groups.json export/import, and an open-source licensing note (no
  license-key UI).

### Real media workers

- **Channel capture binding**: `capture_input` accepts any ffmpeg input (local path, HTTP/RTMP/SRT/UDP
  URL, or `lavfi:<filtergraph>`). Channel-bound workers transcode to MPEG-TS (`mpeg2video` + `mp2`,
  or `-t capture_seconds` for a bounded run) and write `capture_out` (default
  `data/captures/channel-<id>.ts`). On manual `record`, body fields `input`/`out`/`seconds`/`copy`
  override the channel binding; an explicit `copy` defaults to stream copy except for `lavfi:` specs.
- **Background push monitor**: when `OC_CAPTURE_PUSH_DIR` and `OC_CAPTURE_PUSH_URL` are set, the
  `serve` loop starts `push_daemon`: new `.m3u8`/`.mpd` manifests are `PUT` once to
  `<url>/<relative_path>`, and Mimir `.ts`/`.jpg` files use `push_exec::plan_mimir_pending`
  scheduling — the initial scan uploads every `.jpg`, older `.ts` and skips the newest `.ts` per
  prefix; a newly seen `prefix.N.ts` enqueues up to 5 missing prior segments (`N-1..N-5`) and skips
  the current file; `.jpg` files upload directly; `seen` de-duplicates uploads and failed Mimir files
  stay pending for retry. `OC_CAPTURE_PUSH_INTERVAL_MS` sets the poll interval (default 500 ms).
  `OC_CAPTURE_PUSH_URL` accepts `http://` or `https://`; invalid URLs are ignored with a log line.
- **Verified HTTPS outbound (push + webhooks)**: `push_exec::http_put` and the webhook test endpoint
  share one `ureq` + `rustls` client with certificate and hostname verification. Trust anchors are the
  public webpki roots plus every PEM certificate in the optional `OC_CAPTURE_TLS_CA_FILE` file.
  `/api/push/run` keeps its 3-try semantics (retries transport/TLS errors, 408/429 and 5xx; stops on
  other 4xx) and returns `(status, attempts)` per file; TLS failures are clear `TLS error: ...`
  messages. `POST /api/webhooks/test` validates `url` (`http://` or `https://`), optional `timeout_ms`
  (100..=30000, default 5000) and optional JSON `payload` (default
  `{event: "webhook.test", source: "opencapture", test: true, timestamp_secs}`), sends one POST with
  `Content-Type: application/json`, and returns `{ok, delivered, url, method, status, attempts,
  elapsed_ms, request_bytes, response_content_type, response_body, response_body_truncated, error}`.
  Non-2xx responses and transport/TLS errors are reported as `ok: false` with `error` and the body or
  `status: null`; malformed requests return 400.
- **DIB FFmpeg backend (`src/dib_exec.rs`, R-047)**: validated identifiers from the DIB catalog
  (`src/dib.rs`: package types, container formats, video formats, audio formats) are mapped through
  explicit tables to FFmpeg muxers/encoders and checked against `ffmpeg -muxers` / `ffmpeg -encoders`
  at request time. `POST /api/dib/probe` returns the capability and mapping report (supported and
  unsupported packages/containers, mapped video/audio formats, unmapped catalog identifiers) and
  optionally resolves a `package`/`container`/`video_codec`/`audio_codec` mapping (`mapping.supported`,
  `mapping.code`, `mapping.error`) and probes an `input` with ffprobe (`input.probe`).
  `POST /api/dib/encode` requires `input` (local file, URL or `lavfi:<graph>`) and `out_dir` (must not
  exist or be empty) plus `package` or `container`; optional fields are `video_codec`/`audio_codec`
  (catalog name or `none`), `duration_secs` (0.1..=600; defaults to 1.0 for lavfi inputs),
  `segment_duration` (0.25..=60, default 2), `timeout_ms` (1000..=120000, default 30000),
  `video_bitrate`/`audio_bitrate` (e.g. `800k`, `2M`) and HLS/CMAF `variants` (1..=4 entries of
  `{name?, width?, height?, video_bitrate?}`: each variant encodes `<name>/playlist.m3u8` with
  segments in its subdirectory and a `master.m3u8` with `BANDWIDTH`/`RESOLUTION`/`NAME` is written).
  `MP4` and `FMP4` are accepted as convenience aliases for the catalog names `MPEG4` and
  `FragmentedMPEG4`. FFmpeg/ffprobe are invoked with argument arrays only (no shell), per-pass
  timeouts and an output directory that is cleaned on failure. The report contains `files` (relative
  path, size, magic bytes + sniffed kind, ffprobe summary for probeable media, native manifest data),
  `manifests`, `passes` (actual FFmpeg args + elapsed ms), `mapping`, `master_playlist`, `variants`,
  `probe_summary` (`formats`, `video_codecs`, `audio_codecs`, probe counts), `verified` and
  `warnings`. Invalid catalog identifiers return 400; valid-but-unsupported packages/containers/codec
  combinations or encoders/muxers missing from the local FFmpeg build return 422; FFmpeg failures and
  timeouts return 500 with no partial outputs left behind. Live-style mappings (HLS live, CMAF live,
  DASH live) emit EVENT playlists or streaming fragments while running and are finalized at EOF (HLS
  EVENT playlists gain `#EXT-X-ENDLIST`, DASH MPD is `type="static"`). ProResRaw/ProResRaw_HQ, MXF
  profile variants other than OP1a (AS-02/03/10/11/12, DCP, IMF, OP-Atom, RD9/RD25, ...), P2/DV/GXF/LXF,
  AtsPackage/MssPackage and many legacy codecs/format identifiers without an FFmpeg mapping are
  reported as unsupported rather than emulated; `GET /api/dib/catalog` remains the full identifier
  catalog and `POST /api/dib/probe` lists `unmapped_containers` / `unmapped_video_formats` /
  `unmapped_audio_formats`.

### Validation rules implemented

- **Source definitions** (`sources::resolve_config` / `validate_config`): unknown config keys and
  wrong value types are rejected; per-kind integer ranges (`input_port` 1–64, `max_time_shift_secs`
  0–10, ports 1–65535, `max_audio_streams` 1–4, `latency_ms` 1–60000). SRT receiver tuning must
  satisfy `flow_control_packets * 1472 > buffer_bytes`; defaults are 120 ms latency, 120000000 B
  buffer, 81920 packets (81920 × 1472 = 120,586,240 > 120,000,000). Source names reuse
  `rules::validate_source_name` and are unique.
- **Live Stores**: `storage::validate_live_store`; when an alias is configured both `location` and
  `alias` must be UNC paths (`\\server\share…`). `used_pct` must be 0–100 and is classified with
  `storage::disk_state(used_pct, warn_pct, critical_pct)` → `Ok` / `Warning` / `Critical`.
- **Record options** (`RecordOptions` in `src/workflow.rs`): optional body
  `{"base_name": "...", "timed": bool, "start_timecode": "HH:MM:SS:FF", "stop_timecode": "HH:MM:SS:FF", "duration_secs": n, "ignore_discontinuity": bool}`.
  `base_name` is persisted on the created job (prohibited path characters rejected). `timed: true`
  requires `start_timecode`. `stop_timecode` is the exclusive Mark-OUT; `duration_secs`
  (Record Duration) overrides Stop. Timed jobs record `start_offset_secs` / `next_day` using the
  documented rule (start ≤60 s in the past or in the future = immediate; >60 s in the past = next
  day / +24 h window). Immediate plans start recording at once; next-day plans (`start_offset_secs
  > 0`) are scheduled: the channel stays `Waiting`, the job is `Queued` with
  `scheduled_start_secs = now + offset`. Record All posts the same options to every selected
  channel. `POST /api/workflows/{id}/run` accepts the same record options body (non-Web Service
  triggers); Web Service workflows still queue a job.
- **Timed scheduler**: `CaptureEngine::tick_time(now_secs)` starts every `Queued` job whose
  `scheduled_start_secs <= now_secs` on a `Waiting`/`Queued` channel (channel → `Recording`, job
  → `Recording`) and returns the started job ids once (no double start). The HTTP `serve` loop
  uses a nonblocking listener with a ~200 ms sleep and ticks with the current Unix epoch seconds
  on every idle iteration; `POST /api/schedule/tick` exposes the same tick deterministically.
- **DAI intake**: per-channel `DaiTrigger` state is kept in `CaptureEngine::dai_triggers`.
  Rules may be resent with every marker or omitted to reuse the stored rules; the trigger arms on
  a Start marker (segmentation_type_id 16 in the shipped example) and only stops on a Stop marker
  with the matching event id. Start applies `start_channel_now` on `Waiting`; Stop applies
  `stop_channel` on `Recording`; unmatched or non-applicable markers leave the channel unchanged
  (`applied: false`, `reason`).
- **CalDAV intake**: duration must be 15–540 minutes (`schedule::valid_caldav_duration`) and the
  event start must lie in `[now, now + 3600]` (`schedule::caldav_queue_allows`), otherwise 409
  with `reason`. Allowed events with `event_start_secs <= now` start the channel immediately;
  future events inside the window are queued with `scheduled_start_secs = event_start_secs` and
  `duration_secs = duration_minutes * 60`.
- **Workflow PUT**: full replacement validated by `spec::parse_workflow`; duplicate names → 409.

## Built-in SNMPv2c agent

`src/snmp_agent.rs` implements a std-only BER encoder/decoder and UDP agent for SNMPv2c:
GetRequest (`0xA0`), GetNextRequest (`0xA1`), Response (`0xA2`), InformRequest (`0xA6`,
acknowledged with a Response echoing the varbinds) and Trapv2 (`0xA7`). No vendor transport
facts exist in the evidence (G-S09), so the transport defaults are OpenCapture-defined:
agent `127.0.0.1:163`, community `public`, trap target `127.0.0.1:162`.

- **Object tree**: all 26 symbols of `capture-snmp-mib-objects.tsv` (`MIB_OBJECTS`: name, kind,
  syntax, exact OID). The seven `OBJECT-TYPE` scalars are readable; GET accepts the assigned OID
  and its `.0` instance suffix; GETNEXT walks the seven scalars in OID order and ends with
  `endOfMibView`. Unknown OIDs return `noSuchObject`; known non-readable MIB nodes return
  `noSuchInstance`.
- **Live scalar values**: `liveStCfgManufacturer` = `OpenCapture`, `liveStCfgServerName` = agent
  `server_name` (default `opencapture`), `liveSourceName` / `liveEncoderName` = first channel's
  source / channel name, `liveLossOfSignalState` = `false`, `liveEncoderFailedState` = `true`
  when any channel is `Failed`, `liveDiskSpaceState` = `Low` / `Critical` / `Exhausted` from the
  Live Store usage reports and the critical threshold (100 % = `Exhausted`).
- **CLI**: `opencapture snmp-agent <bind_port> [community]` serves the agent on
  `127.0.0.1:<bind_port>` with the default SDI/SRT channels.
- **HTTP**: `GET /api/snmp/agent` returns config, run state, bound address, counters, MIB catalog
  and current scalar values; `POST /api/snmp/agent` updates `bind`, `port`, `community`,
  `server_name`, `enabled` (starts/restarts or stops the UDP listener; bind failure → 409).
  `POST /api/snmp/traps/send` encodes a `TrapEvent` as Trapv2 (`sysUpTime.0` TimeTicks,
  `snmpTrapOID.0`, then the MIB varbinds as DisplayString OCTET STRINGs) and sends it over UDP
  to `target` (default `127.0.0.1:162`); the response includes `sent`, `target`, `trapOid`,
  `varbinds` and the `trap` JSON.

## Web GUI
`opencapture serve <port>` serves a self-contained dark operations console compiled into the binary
(`ui/index.html`, `ui/i18n.js`, `ui/app.js`, `ui/style.css` via `include_str!` in `src/ui.rs`). Assets use own
OpenCapture branding, handwritten CSS/JS, and make no external network requests:

| Route | Response |
|---|---|
| `GET /` | Console page (`text/html; charset=utf-8`) |
| `GET /ui/i18n.js` | Localization runtime + English / Traditional Chinese (`zh-Hant`) dictionary (`text/javascript; charset=utf-8`) |
| `GET /ui/app.js` | Console logic (`text/javascript; charset=utf-8`) |
| `GET /ui/style.css` | Console theme (`text/css; charset=utf-8`) |
| `GET /api/channels/{id}/slate.svg` | Generated preview slate artwork (`image/svg+xml; charset=utf-8`) |

Top app bar: **Live Capture** (default), **Tape Capture**, **Source Manager**, **Group Portal**,
**streaming service**, **System Settings**, **Live Stores**, **Triggers**, **SNMP**; plus API health dot,
version, a **Language / 介面語言** selector and an **OpenAPI** link to `/api/openapi.json`. Every panel is
functional — there are no "not available in this build" banners or disabled placeholder buttons.

**Localization (R-102)** — English is the default. The language selector switches the complete UI
(static labels/buttons/panels/dialogs/empty states, attributes such as `title`/`aria-label`/`placeholder`,
and dynamic messages/toasts/validation/status) to Traditional Chinese (`zh-Hant`). The chosen language is
persisted in `localStorage` under `opencapture.language` and mirrored on `<html lang="en|zh-Hant">`;
`OcI18n.t(source, vars)` provides keyed/template lookup for dynamic strings, and the DOM translator
(including a `MutationObserver` for 2 s refresh updates) translates exact entries and `{0}`/`{1}`
patterns such as `Delete tape "{0}"? Deleting a tape deletes its clips.`. Unknown/server-origin strings
fall back to English. The dictionary lives in `ui/i18n.js` (both directions share one key set) and is
checked by `node tests/ui_i18n_test.js` (key/placeholder parity, static HTML text + attribute coverage,
and every explicit `t('...')` key used by `ui/app.js`).

- **Live Capture** — three-pane workbench: left **Selection Panel** (`Channel Groups`, `Status`,
  `Channels`), centre **Channel Previews** toolbar (`Record All`, `Stop All`, `Sort` by
  Name/Source/Trigger, `Name Filter` with `*` wildcard, active group chip) and channel cards (state
  badge, Program/Encode/Preview pipeline chips, Record/Stop/Complete/Reset), right **Channel Display
  and Information** plus **Status** (`Channel Status`). **Channel Groups** lists derived groups from
  `GET /api/channel-groups` (All Channels, per trigger kind, per source) with counts; clicking a
  group filters the channel cards and the chip clears the filter. **Preview** is the generated SVG
  slate from `/api/channels/{id}/slate.svg` (channel name, source, trigger, state). **Record**
  opens a dialog with `Channel Name(s)`, `Base Name`, `Timed Recording`, `Start (Timecode)`,
  `Stop (Timecode)`, `Duration (seconds)`, `Record Duration`, `Ignore Discontinuity` and the
  timecode rule; the dialog posts real options to `POST /api/channels/{id}/record`. Record All is
  the gang dialog and sends the same base name/timing to every selected channel. The **Jobs** table
  shows Base name and a Recording column (Timed, start/stop, duration, next-day/immediate, ignore
  discontinuity). **Workflows & Jobs** keeps the new-channel form, workflow create form (form or
  raw JSON), workflow run/delete and jobs table.
- **Tape Capture** — lists workflows with the `Tape` action from `GET /api/workflows?action=Tape`
  and their jobs from `GET /api/jobs?action=Tape`. Create and edit forms save `actions: ["Tape"]`
  through `POST /api/workflows` / `PUT /api/workflows/{id}`; Run and Delete call the workflow
  routes and the jobs table refreshes with the tape channel/job rows.
- **Source Manager** — one workspace with sub-views (`Sources`, `System Settings`, `Live Stores`,
  `Triggers`), each also reachable directly from the top app bar. **Sources** shows the normative
  SRT defaults, the saved source definitions table (`GET /api/source-defs` with Edit/Delete), the
  six source-kind cards (`GET /api/source-types`), and an editable **Configure Source** form per
  kind generated from the kind's defaults: Name plus typed fields, Save creates
  (`POST /api/source-defs`) or updates the definition loaded with Edit (`PUT /api/source-defs/{id}`),
  and validation errors from the server are shown inline. **System Settings** saves
  `live_stream_url`, warning/critical thresholds and job expiry via `POST /api/settings`, and lists
  documented reference ports (REST 15000, Source Manager 8090, Group Portal 8084, preview
  1024–65534, RTMP 1935, NMOS 1.3 / 4212 / 3215, streaming service 8089, Web Service trigger 17000,
  Recurring Segment 19000). **Live Stores** shows the storage rules (default `D:\`, 90%/98%
  thresholds, 24 h job expiry, UNC alias rule), an Add/Edit Live Store form (Name, Location, Alias,
  reported Disk used %, Enabled, expiry override Inherit/Disable/Custom hours, auto cleanup,
  cleanup batch limit 1–1000, purge policy ExpiredOnly/OldestFirst) with inline validation errors,
  and the stores table with Enabled, Used %, classified `disk_state` badge (Ok/Warning/Critical),
  policy/effective expiry, terminal/expired job counts, cleanup run counters and row actions
  Edit / Status / Preview (dry-run cleanup) / Cleanup (real bounded cleanup with confirmation) /
  Delete. The **Store status &amp; cleanup** card loads `GET /api/stores/{name}` (policy, effective
  expiry, usage/disk state, stats, preview) and shows the bounded cleanup history table plus the JSON
  result of the last preview/cleanup run. **Triggers** lists the five trigger kinds with documented
  settings (Manual, DAI/SCTE-104, Recurring Segment 5–480 min, CalDAV 15 min–9 h, Web Service port
  17000 / 16-job queue) and adds a **Trigger Manager**: create/edit/enable/disable/delete persisted
  triggers with kind-specific config (DAI rules XML, RecurringSegment minutes/auto start, CalDAV URL
  and duration, WebService port), channel binding, summary chips, metrics per row, a Test panel with
  deterministic kind-specific inputs plus **Apply to engine** (off = dry run, on = real
  start/stop/queue transition) and a metrics/audit table (newest 20 evaluations with outcome,
  action, matched/applied, channel state, job, reason and input). **DAI rules &amp; match** parses
  rules XML via `POST /api/dai/rules/parse` and feeds a segmentation type/event id marker to
  `POST /api/dai/match`.
- **Group Portal** — functional CRUD over `/api/groups`: create/edit/delete groups with name,
  address, port (default 8084) and users (`name: role` per line; roles Administrator, Operator,
  Scheduler, Monitor) and a groups table with per-user tags.
- **streaming service** — shows the stored `live_stream_url` (default `http://localhost:8089/`), a
  managed-by **OpenCapture Stream** note, an **Open streaming service** link that opens the configured URL
  in a new tab, and a form that saves the URL through `POST /api/settings`.
- **SNMP** — scalars, live source OID table, notifications and status group, plus a **Trap preview**
  form that posts to `POST /api/snmp/traps/preview` and shows the varbind JSON in MIB order.

The active workspace auto-refreshes every 2 s and API errors are shown inline. Status/selection
tables and the active tab keep their state across refreshes; settings inputs are not overwritten
while focused or dirty.

```powershell
cargo run -- serve 8080                    # then open http://127.0.0.1:8080/
cargo run -- snmp-agent 1630 public        # own SNMPv2c agent on udp://127.0.0.1:1630
```

## Tests

```powershell
cargo test -q                 # unit + HTTP integration + UI asset tests
node --check ui/i18n.js       # localization runtime syntax check
node --check ui/app.js        # console script syntax check
node tests/ui_i18n_test.js    # English/zh-Hant parity + static/dynamic coverage checks
```

Covered: source-definition CRUD and SRT/flow-control validation; Live Store CRUD, UNC alias rule,
disk states, policy patch validation, expiry/cleanup selection ordering and batch bounds, dry-run vs
real cleanup, auto cleanup via endpoint and scheduler tick, snapshot persistence
(`tests/live_stores_triggers_test.rs`); persisted trigger CRUD/conflicts and kind-specific
validation, Manual/DAI/RecurringSegment/CalDAV/WebService deterministic dry-run and apply
evaluation, queue/state rejections, scheduler-fired recurring triggers, metrics/audit bounds and
snapshot persistence; UI localization dictionary parity and coverage (`tests/ui_i18n_test.js`);
Group Portal CRUD and roles; settings/streaming service URL validation; derived channel
groups; Tape workflows, workflow PUT, `?action=` filters; record options (base name, timed,
timecodes, duration, ignore discontinuity) persisted on jobs; SVG slate route and content type;
OpenAPI paths and methods; embedded-GUI labels and absence of placeholder banners; DAI rules
parse/match; SNMP trap catalog/preview (varbind OID order); MimirWriter start/emit/stop; Live Store
usage reporting; schedule plan helpers; minimal SNMPv2c agent BER roundtrips, 26-object MIB
catalog, crafted GetRequest/GetNext/Inform handling, UDP loopback agent, Trapv2 send to a local
UDP receiver (`tests/snmp_agent_test.rs`); timed scheduler `tick_time` due/future/no-double-start
and `POST /api/schedule/tick`, workflow timed options, DAI channel start/stop and CalDAV
duration/queue-window intake (`tests/scheduler_intake_test.rs`); channel capture binding CRUD,
scheduler-tick / manual-record / job-start / workflow-run / serve-loop auto-spawned ffmpeg ingest
workers with stop-kills verification, Mimir highres + webproxy + thumbnail API mapping, and the
SubClipAssemble ffmpeg render endpoint (`tests/specimen_gap_test.rs`); real webproxy segment files
(`mimir_exec`), Mimir manifest + proxy + thumbnail push-daemon scheduling against a loopback PUT
mock (`push_daemon`), and filter-graph clip trim/concat/canvas renders (`assemble`);
`tests/ui_depth_test.rs` additionally covers near-live WAV/TS audio tails (stdin-piped TS tail,
incomplete packet trimming, no temp files), output-template CRUD + legacy `output_configurations`
conversion/sync, discontinuity output splitting with Abort/Create precedence, thresholds, cooldown,
whole-tape exception and counters, burn-in drawtext rendering/frame difference/availability errors
and tape-capture metadata plans, concurrent bounded background group probes, and split-session
snapshot persistence. M2 P0 adds loopback TLS tests (`rcgen`-generated CA/leaf certificates,
`TestServer` in `push_exec::test_support`): trusted custom CA via `OC_CAPTURE_TLS_CA_FILE` succeeds
for push PUT (`/api/push/run`) and webhook (`/api/webhooks/test`), untrusted certificates and
hostname mismatches are rejected with clear `TLS error:` messages, plain `http://` still works, and
5xx/4xx retry semantics are preserved. The DIB FFmpeg backend (`dib_exec`) tests probe capabilities,
encode real HLS/HLS live/CMAF/CMAF live/DASH/DASH live/MPEG-TS/MP4/fragmented MP4/MXF/ProRes/AVI/GIF/
PNG/DPX/Y4M/WAV/MP3/AAC/FLAC outputs from short generated or `lavfi:` sources, verify magic bytes and
ffprobe codecs/formats, exercise HLS variants + `master.m3u8`, and assert 400 invalid DIB enums, 422
unsupported combinations, 500 FFmpeg failure cleanup with no partial outputs and untouched non-empty
`out_dir`.

## Status
- [x] bundle manifest (`suite.rs`) for Capture + Source + Stream
- [x] workflow JSON document schema (LC-08) + `/api/workflows` REST (GET/POST/GET id/PUT/DELETE/run)
- [x] OpenAPI 3.1 document (`/api/openapi.json`, `openapi.rs`) and source-type model
  (`/api/source-types`, `sources.rs`: SDI/TS/RTMP/SRT/NDI/ST2110 + SRT defaults per LC-04)
- [x] capture engine, triggers, Mimir naming, DAI rules (HTTP parse/match), SNMP OID view + trap
  catalog/preview, MimirWriter state routes, store usage reporting, schedule plan helper, HTTP API, rules
- [x] persisted console stores in engine state: source definitions, Live Stores (+ reported disk
  state), Group Portal groups, console settings (`live_stream_url`, thresholds)
- [x] embedded Web GUI with all panels functional (Live Capture workbench + Record dialog options +
  Jobs timing, Tape Capture, Source Manager with editable Configure Source forms, System Settings,
  Live Stores, Triggers, Group Portal, streaming service link, SNMP), derived Channel Groups, generated
  SVG preview slate, OpenAPI link; 2 s auto-refresh; inline API errors; unit + HTTP + UI tests
- [x] M2 P1 / M3 depth: Live Store lifecycle policies, bounded expiry/cleanup, auto cleanup on
  scheduler ticks and persisted store/cleanup state; persisted triggers with CRUD, validation,
  deterministic evaluation/apply, metrics/audit and scheduler-fired RecurringSegment triggers;
  complete English / Traditional Chinese (`zh-Hant`) UI localization with persisted language
  selector, `<html lang>`, dictionary parity/coverage test and browser-verified UI flows
- [x] minimal SNMPv2c UDP agent (BER Get/GetNext/Response/Inform/Trapv2, 26-object MIB catalog,
  engine-mapped scalars, HTTP config/status + trap send, `snmp-agent` CLI)
- [x] clock-driven timed-recording scheduler (`tick_time`, nonblocking `serve` loop with ~200 ms
  tick, `POST /api/schedule/tick`), DAI per-channel start/stop intake, CalDAV event intake
  (duration 15–540 min, 1 h queue window, start now or queue for tick)
- [x] outbound HTTPS for push/webhooks: verified `ureq` + `rustls` client with public roots and
  optional custom CA PEM (`OC_CAPTURE_TLS_CA_FILE`), `POST /api/webhooks/test` delivery endpoint,
  clear TLS errors, preserved push retry semantics, loopback HTTPS tests (trusted/untrusted/hostname
  mismatch/plain HTTP)
- [x] FFmpeg-backed native DIB package/container/codec backend (R-047): `POST /api/dib/probe` and
  `POST /api/dib/encode` with explicit mapping tables, `ffmpeg -encoders`/`-muxers` capability
  checks, real HLS/HLS live/CMAF/CMAF live/DASH/DASH live/TS/MP4/fMP4/MXF/ProRes/MOV/AVI/MKV/WEBM/
  GIF/image-sequence/Y4M/WAV/AIFF/CAF/MP3/AAC/FLAC/AC3/PCM/AMR outputs, HLS/CMAF variants +
  segment duration, bounded per-pass timeouts and failure cleanup, magic/ffprobe/native manifest
  verification, and honest 422 reporting for unmapped DIB identifiers
- [x] third-party notices: `THIRD_PARTY_NOTICES.md` + `third_party/licenses/<crate>-<version>/` for
  every resolved Cargo.lock crate (exact version, SPDX expression, usage, copied license texts;
  permissive licenses only)
- [ ] live services (`oc-source`, `oc-live`, persistence service) and external `oc-snmp` daemon
  packaging, channel workers, real source adapters/encoders, bundle installer
- [ ] Group Portal sign-in/authentication (groups and roles are stored, not enforced)
- [ ] automatic stop/finalize at job `duration_secs`/stop timecode (the tick only starts due jobs;
  stop stays manual via `/stop` + `/complete`)
- [ ] SNMP agent writes/SNMPv3/informs sending (agent answers GET/GETNEXT and acknowledges
  InformRequest; Trapv2 send is one-shot) and per-source indexed tables (MIB defines scalars only)
- [ ] OS disk-usage probing (Live Store `used_pct` is operator-reported input) and live video
  preview (the preview pane shows generated slate artwork, not decoded media)

## Hardware acceleration

- `GET /api/hwaccel` and `GET /api/hwaccel/probe` report the selected encoder per codec
  (`h264`/`hevc`/`av1`), listed hardware encoders (Intel QSV, AMD AMF, NVIDIA NVENC, Microsoft MF,
  VAAPI) with active-probe usability, per-codec `choices` (CPU + usable hardware encoders), and a
  live `capacity` snapshot (limits, active jobs/threads, CPU load, memory headroom, optional NVIDIA
  GPU utilization).
- Capture encode paths accept optional policy fields (top-level or inside an `encode` object):
  `codec` (`h264`/`hevc`/`av1`; omit or `mpeg2`/`copy` for the legacy path), `prefer` (vendor or
  comma-separated/array order), explicit `encoder`, `device`/`gpu` (NVENC GPU index), `force_gpu`,
  `threads`, `filter_threads`, `bitrate`, `low_priority`.
  - `POST /api/ingest/capture` and `POST /api/ingest/worker` (`action: "start"`) use them for the
    ffmpeg capture encode.
  - `POST /api/mimir/start` and `/api/mimir/record` use them for the 640x360 webproxy rendition
    (the pipeline snapshot returns `encoder`, `hardware`, `vendor`).
  - `POST /api/assemble/render` uses them for the sub-clip concat render.
- `force_gpu: true` fails when no usable hardware encoder matches, rather than silently using the
  CPU. Without it, hardware init/runtime failures fall back to the CPU encoder. One-shot
  capture/assemble/webproxy jobs and channel ingest workers hold a capacity permit: requests are
  admitted only when CPU load is within 70%, free memory is above the 512 MB reserve, optional GPU
  utilization is within 85%, total jobs are below `clamp(cpus/4, 1, 4)`, hardware sessions per
  encoder are below 2, and requested threads fit the CPU thread budget. Waiting is bounded by
  `OC_HWACCEL_QUEUE_WAIT_MS` (30000 ms default); over-capacity requests return HTTP 429 with a
  `capacity:` error, and excessive thread requests are rejected immediately. Overrides:
  `OC_HWACCEL_MAX_JOBS`, `OC_HWACCEL_MAX_ENCODER_JOBS`, `OC_HWACCEL_MAX_CPU_PERCENT`,
  `OC_HWACCEL_MAX_GPU_PERCENT`, `OC_HWACCEL_MIN_FREE_MEMORY_MB`, `OC_HWACCEL_QUEUE_WAIT_MS`,
  `OC_ENCODE_THREADS`, `OC_FILTER_THREADS`. ffmpeg runs at Windows below-normal priority unless
  `OC_ENCODE_LOW_PRIORITY=0`. On Windows active jobs/threads are shared across all product
  processes (`capacity.scope = "system-shared"`, dead PIDs cleaned); explicit `encoder` is strict
  and `device` is an NVENC index or `any`; `filter_threads` also caps `-filter_complex_threads`.

## Third-party notices

All third-party crates resolved in `Cargo.lock` for the build and test graph are listed in
`THIRD_PARTY_NOTICES.md` with exact versions, SPDX license expressions, roles/usage and paths to the
copied license texts under `third_party/licenses/<crate>-<version>/`. Direct runtime additions for the
HTTPS outbound client are `ureq`, `rustls`, `rustls-pemfile` and `webpki-roots`; `rcgen` is a
test-only dev-dependency for loopback TLS certificates. Only permissive licenses are used (MIT,
Apache-2.0, ISC, BSD-3-Clause, Unlicense, Unicode-3.0, CDLA-Permissive-2.0 and Apache-2.0 WITH
LLVM-exception); no copyleft dependencies are present.
