# 31 — Lightspeed Live Capture 4.0.1: workflow and option deep-dive (companion to `30-capture-4.0.1-spec.md`)

Status: evidence-driven addendum. Sources: shipped PDFs (`Documentation\*`), extracted field
tables (`evidence/capture-doc-fields.tsv`, 300 "Field—Description" records with page numbers),
MIBs, and the software-only catalogue (`evidence/capture-catalog.tsv`: 35 Telestream/doc files,
6.80 GB; vendor driver bundles were excluded at the user's request). Page numbers are printed
pages of the shipped guides. Tags: **[D]** documented, **[O]** observed, **[U]** unknown.

Software catalogue highlights (`capture-catalog.tsv`) **[O]**: `Telestream_Live_Capture_4.0.1.533_Setup.exe`
PE version 4.0.1.533 "Telestream Live Capture 4.0.1.533"; `Vantage_8.2.77_Setup.exe` 8.2.77.0;
`Vantage_8.2.77_Web_Applications_Setup.exe` 8.2.77.0; `Vantage_8.2.817_Web_Applications_Setup.exe`
8.2.817.0 "Vantage 8.2.817 Web Applications"; `Vantage_8_2_UP3_Setup_8.2.296.0.exe` 8.2.296.0
"Vantage 8.2 Update Pack 3"; Avid patch setups 8.2.307.39 / 8.2.366.62 / 8.2.358.58;
`Vantage_8.2.77_Database_Deployment_Utility.exe` 8.2.77.0 "DatabaseDeploymentUtility";
`Vantage_8.2.77_Client_Applications.msi`; 11 `.nupkg` ComponentPacs (8 base + 3 updates);
7 PDFs; 2 MIBs; README; 2 scan logs; 2 wallpapers.

Full field reference in the user guide: `evidence/capture-doc-fields.tsv` columns
`doc, page, field, description`. Use it as the authoritative option dictionary for the
reimplementation; the sections below summarize by subsystem.

---

## 1. Source Manager — source configuration options **[D]**

Common rules: source names must be unique per host (and unique across an array for clarity);
**prohibited characters in source names: `` ` * | \ : ; " ' < > ? / ``**; name cannot be
changed while the source is being captured (only name & description editable during capture);
renaming requires reconfiguring Capture actions that reference the source; Source Manager
manages only its own host's inputs. Accepted naming rule: after rename/add, refresh workflows.

### 1.1 SDI sources (p.152–158) — permanent per SDI port, cannot create/delete
- Default names: single-card `SDI 1..n` (n = 4 or 8); dual 8-port card `SDI [0|1]:[1..n]`.
- Fields: **Name**; **Description** (can carry a RouteMaster router port as `destination:<port>`,
  e.g. `destination:152`); **Force 8-Bit Video** (down-sample 10-bit SDI; use only with 8-bit
  codecs such as XDCAM; off for ProRes/10-bit codecs); **Ignore VPID** (ignore VPID mismatch
  after upstream switch instead of declaring LOS); **Freeze on LOS** (hold last good frame vs
  LOS test pattern); **Preferred Processor** (CPU-socket affinity; auto on newer models; IP
  sources on C4+ can pin affinity; disabled ⇒ affinity 0); **LOS Video Test Pattern**;
  **LOS Audio Test Signal**; **Max Time-Shift** (seconds, max 10, frame-buffer delay for
  time-shifted workflows; limits at high bitrate/frame rate).
- Video mode options: single-link / QuadLink Video / Loop Thru (+ loop-through port-pair
  assignment and Quad Link Image Division = 2SI); Loop Thru exposes extra port-pair controls.
- Additional SDI-related options (p.156–157): **Free Run Timecode**, **Raw Ancillary Dump**
  (only with TIFO primary output; support-directed), **Use Inverse Telecine** (do not enable in
  Capture — no frame-rate conversion), **Line Offset**, **Cisco ID3**, **Extended RS422 Status**,
  **Initial Video Format**, **PsF Hint (for UHD only)**.

### 1.2 MPEG-2 Transport Stream source (UDP) (p.160–163)
**Name**, **Description**, **Multicast Group IP Address** (destination address of the TS over
UDP), **Network Interface** (local NIC/IP to receive; toggle disabled→enabled), **Enable SSM**
(source-specific multicast; then **Source Filter** = accepted source IP list, one per line),
**Port Number**, **Program Number** (1–65535 in PAT; blank ⇒ assumed unicast; disabled ⇒ first
available program), **Max Time-Shift** (≤10 s), **Force 8-Bit Video**; timecode: **Timecode
Source** (Source = H.264/HEVC SEI or MPEG-2 GOP header TC; Computer Clock; …), **Free Run
Timecode** (no effect while Compensate for Computer Clock Drift enabled; free-runs from last
good), **Compensate for Computer Clock Drift** (only with Computer Clock; dropped frames are
filled using last good TC); **Freeze on LOS**, **LOS Video Test Pattern**, **LOS Audio Test
Signal**, **TS over RTP**, **Cisco ID3** (convert SCTE-104 to ID3 for Capture), Use Inverse
Telecine (n/a).

### 1.3 RTMP source (p.164–167)
**Name**, **Description**, **Stream Name** (default `myStream`; must match incoming stream
name), **Max Time-Shift**, **Timecode Source**, **Free Run Timecode**, **Compensate for
Computer Clock Drift**, **Freeze on LOS**, **LOS Video Test Pattern**, **LOS Audio Test
Signal**. Listener port is global: System Settings → **RTMP Listener Port, default 1935**
(change ⇒ restart Telestream Live Source Service; RTMP sender must target same port).
Tagging AC3-in-PCM: if source audio is AC3 embedded in PCM you must flag it so the Capture
workflow processes it (only audio track type supported in that case — see guide p.167).

### 1.4 SRT source (p.168–172)
Listener by default; **SRT Caller Mode** checkbox (this device becomes caller); then **SRT
Stream Address** (IP of listener device; stream must be started & address valid to save).
Fields: **Name**, **Description**, **AES Encryption** (checkbox) → **AES Encryption
Passphrase** (10–79 characters) + **AES Encryption Key Length** (menu), **Network Interface**
(server NIC IP + subnet), **Port Number** (both modes), **Force 8-Bit Video**, Preferred
Processor, **Max Time-Shift** (≤10 s), **Timecode Source**, **Free Run Timecode**,
**Compensate for Computer Clock Drift**, **Freeze on LOS**, LOS pattern/audio.
SRT receiver tuning parameters (guide p.170): **SRT Buffer Size (bytes)**, **SRT Latency
(ms)**, **SRT Flow Control (packets)** — configurable; Telestream recommends defaults.
Tested profiles: High 4:2:2 8/10-bit 4:2:0/4:2:2, High 10 4:2:0 8/10-bit, High 4:2:0 8-bit,
Main 4:2:0 8-bit, Baseline 4:2:0 8-bit; standard frame sizes/rates only for IP sources;
recommend ≤ 8 IP sources per server.

### 1.5 NDI source (p.173–176)
**Name**, **Description**, **Stream** (NDI stream identity; **NDI Access Discovery method
(active polling)**, works within and across subnets), **Max Time-Shift**, **Timecode
Source** (Source = embedded timecode in ancillary stream), **Free Run Timecode** (starts at 0
if no embedded TC), **Freeze on LOS**, **LOS Video Test Pattern**, **LOS Audio Test Signal**.

### 1.6 ST 2110 + NMOS source (p.177–185) — only on ST 2110/NMOS-configured servers
- **Name**, **Description**, **Network Interface**: primary & secondary Mellanox Ethernet NIC
  (names auto-populated from Windows NIC names).
- **NMOS** checkbox: enabling hides the SDP fields and makes the Live Source NMOS node/device/
  receivers (video/audio/data) discoverable in an NMOS registry; disabling removes settings.
- **Max Audio Streams**: up to 4 discrete NMOS audio receivers; each supports Level A
  (≤ 8 ch @ 48 kHz, 1 ms packet) or Level C (≤ 64 ch @ 48 kHz, 0.125 ms packet) ST 2110-30;
  all audio streams share same timing constraints.
- Non-NMOS mode: **Video SDP File** URL (text/HTML), **Audio SDP File(s)** (up to 4 URLs, one
  per line), **Ancillary SDP File** (optional URL; a valid ANC stream is required for closed
  captions + VITC timecode), **Force 8-Bit Video** (ST 2110 may be any bit depth), Preferred
  Processor, **Freeze on LOS**, **Sync Timeout** (align timestamps of video/audio/ancillary
  streams; if cannot sync within timeout → error/LOS behavior), LOS pattern, **LOS Audio Test
  Signal**, **Max Time-Shift** (≤10 s), **Timecode Source** (ST2110-40 ancillary stream, …),
  **Free Run Timecode**, **Raw Ancillary Dump** (TIFO output only; insert SDI ancillary data
  directly into Primary Output; support-directed).
- Exposed NMOS registration settings in System Settings (p.184–185) — see §2.

## 2. System Settings dialog (Source Manager) **[D]**

- **External Reference Input**: for SDI-based servers, synchronize looped-through outputs to an
  external reference (REF); not available on software-only/ST 2110-only systems.
- **RTMP Listener Port**: default **1935**; changing requires restart of Live Source Service and
  matching sender configuration.
- **Restrict Preview Ports Range**: when enabled restricts auto-selected preview ports to
  **Port Range Start … End** (default lower 1024, upper 65534; Start must be < End); restart
  Telestream Live Source Service after change.
- **Manual NMOS Registration** (ST 2110 + Mellanox systems only): enable to configure, disable to
  remove; fields **Registry Address** (IP), **Registry Port**, **Registry API Version** (AMWA
  IS-04 Query API, default **1.3**), **Node Port** (default **4212**), **Connection Port**
  (AMWA IS-05 Device Connection Management, default **3215**); Save writes NMOS registration
  configuration file and restarts Telestream Source Service.
- Also in System Settings area: NMOS logging levels, log download/zip, version info/help/
  documents/contact, troubleshooting (p.185–186).

## 3. Live Capture web app — pages and controls (`user guide p.28–49`) **[D]**

- **Title bar** (p.29): Channel Groups selector, Status button, Home (Vantage web app menu),
  User Name (with Log Out), Vantage Domain (with Change Domain), More Menu, Notifications,
  Preferences, About.
- **Channel Previews toolbar** (p.31–32): Record All / Stop All; Gang Record menu; **Sort**
  (by Name | Source | Trigger; drag & drop allowed); **Filter** (type part of workflow name,
  `*` wildcard); More menu: **Set Variables** (common variables for all channels; explicit
  workflow Variable dialog values win), **Set Custom Defaults** (default base name, default
  global primary/secondary output locations). Values persist in browser memory for the session;
  unset values fall back to Vantage Management Console defaults. Variable/label edits while
  channel is waiting apply to job when queued; during recording/pending apply to the next job.
- **Record dialog** (p.33–36): Channel Name(s) list; **Primary Output Location** (Vantage folder
  address-book entry or workflow default); **Secondary Output Location** (same; active only if
  secondary output enabled per channel); **Base Name**; **Timed Recording** (start/stop timecode,
  duration, Record Duration, Ignore Discontinuity; not active for Recurring Segment channels;
  start TC within 60 s past ⇒ immediate, >60 s past ⇒ next-day scheduling; Mark-OUT exclusive);
  gang-record variant includes channel checkboxes and custom options (Record Ganged - Custom,
  Custom Record per channel).
- **Channel card** (p.37–45): trigger type; workflow/channel Name; source Thumbnail; Timecode;
  ST 2110 primary/secondary status; **Gang Recording** toggle; **Current State** (green Ready
  / Listening… / Awaiting…; yellow transitions / SRT Connecting|Connected; red Recording with
  elapsed + progress bar); **Channel Options** menu (Labels, Variables, Recordings,
  Custom Record Options, etc.); **Queued Job Information**, **Failed Job Information**,
  **Record/Stop**, **Record Options**, **SDI Format Mismatches**; channel display panel
  (Workflow Name, Primary and Secondary Filename Pattern and Output Location, Preview Banner).
- **Preview panel** (p.46): Preview Display (video); Source File Selections; Audio Meters and
  Controls; Timecode; Video/Audio Details; status line ("Ready for recording to be initiated").
- **Status panel** (p.48–50): tabs Channels | Jobs | Labels | Variables | Captured Files;
  filtering channels/jobs; recording confirmation preferences (start/stop confirmation toggles);
  immediate ganged start/stop; triggers control panel.
- **Captured Files** (p.58, 80): list of recorded files with location, delete/trash;
  deletion may also be governed by job deletion/expiry in Vantage (Live store rules).

## 4. Workflow construction and Capture action options (`p.93–115`) **[D]**

Steps: Vantage Workflow Designer → File > Create New Workflow (optional Category); default
naming `[Workflow Name]_[Source Name]`; **forbidden characters in workflow names**:
`` ` * | \ : ; " ' < > ? / ``; add **Capture** action from the *Live* action category (only one
Capture action per workflow; second attempt error "A workflow may contain only one Capture
action"); configure in Inspector; activate workflow. [(new) default workflow name also
"Workflow Name - Source Name" for the file pattern.]

**Program panel** (p.99–103): **Source** selection; **Channel Group** (Nexus; managed in
Vantage Management Console → Workflow Design Items > Nexus Definitions; multiple workflows per
group); **Generate Variables**: Avid Master Mob ID 1/2, Avid Source Mob ID 1/2, Workflow Name,
Primary|Secondary File Path, Primary|Secondary Folder Path, Primary|Secondary Filename, Start
Timecode; **Cue Mode** (default Disabled); **Restrict Input** (frame type and frame rate
restriction; when enabled operator cannot choose incompatible output; automatic triggers record
only on match; **Expected Labels** for restrictions), output filename pattern; etc.

**Trigger settings** (p.105–110): trigger type-specific configuration per §7 of the main spec:
- **DAI**: rules XML (Select Rules File); rules have `<rule>` with `<description>`,
  `<captureaction>Start|Stop>`, `<ignoreeventids/>`, `<extracttovariable variablename>` +
  a field path (e.g. `segmentation_upid`), `<scte104><multiple_operation_message>
  <time_signal_request_data><pre-roll_time>0</pre-roll_time></time_signal_request_data>
  <insert_segmentation_descriptor_request_data><segmentation_type_id>16|17</segmentation_type_id>
  </insert_segmentation_descriptor_request_data></multiple_operation_message></scte104>`;
  option "Allow manual stop"; channel read-only otherwise.
- **Manual**: operator Record/Stop in web app or via API/gang; timed recording available.
- **Recurring Segment**: duration control in Capture action (5 min–8 h); start by manual, API,
  or Live Schedule Pro event; "Begin Recording on Workflow Activation"; preferred
  Live Schedule Pro scheme = Timecode; waiting→recording (no Queued); segment failures not
  propagated to Live Schedule Pro; boundaries approximate (add a minute); genlock note.
- **CalDAV Calendar**: calendar events start/stop capture; trigger setup page p.109–110;
  deleted-event outcomes (queued-not-started → 0K file remains, job Complete; recording →
  playable partial file remains).
- **Web Service**: REST commands; queue limit 16 per host; "Allow Manual Control" checkbox
  shows manual controls + web-service data on card; **Trigger Port** default 17000 (Recurring
  Segment trigger default 19000); choose a distinct port per Capture workflow.

**Primary and Secondary Outputs** (p.111–115):
- **Output Location**: Vantage Store (a Live Store) or Path (UNC share, drive letter not
  recommended on arrays, or a variable supplying the fully-qualified path).
- **Edit Filename**: Filename Pattern Editor, default "Workflow Name - Source Name"; tokens:
  **Base Name**, **Workflow Name**, **Source Name**, **Variable**, **Date**, refine **Time**
  (with sub-second `mmm` millisecond token to avoid collisions; Time = file creation time).
- **Select Media Nickname**: nickname/package name passed to downstream actions.
- **Add** (container configuration template): choose container format from Add menu, enter
  Config Name, configure container details, then video and audio streams (configurable in the
  right panel); all configurations then offered to the operator at Capture time; **Delete** (X).
- **Output format details**: **SRT streaming output** option → specify server, mode, password.
  AVC/HEVC use NVIDIA GPU (not on CPU-only); GPU encoding doesn't accept interlaced input —
  insert deinterlace filter to output progressive GPU-encoded video from interlaced source.
- **Tertiary output**: Ctrl+Shift + click output type inside Secondary Output area.
- **Mimir container** parameters (p.113–114): Segment Duration (s, default 2), Gops Per
  Segment (default 1; pipeline adjusts ±1 to stay in 2–10 s effective), highres fragment
  bitrate (AVC or x264; guidance 2–10 Mbit/s), webproxy fragment bitrate (1–2 Mbit/s) + frame
  size, shared AAC audio (bit rate, channels, mapping), JPEG thumbnail quality 1–100
  (320×180, 1/s); file names `highres.<6-digit>.ts`, `webproxy.<6-digit>.ts` (same numbering),
  `live.<5-digit>.jpg`; one folder, no manifests.
- **Deliver to S3**: Push action after Capture (Open mode): AWS region/bucket/target
  path/credentials, Mimir Output checkbox (directory-based TS/JPG enumeration, p.114–115);
  Deploy action (Closed mode) copies secondary proxy output to S3 after completion.
- **Restrict Input** behaviour: expected labels; automatic triggers only record when match.

## 5. Tape Capture options (`p.65–92`, `116–134`) **[D]**

- **Tape Capture web app** panels: Title Bar, Selection Panel (Channel Groups, Status,
  Workflows), Workflow/Status Panel, Clip Log Panel, Preview Player Panel.
- **VTR connection** configuration fields (p.70): **Bits per Second**, **Data Bits**, **Parity**,
  **Stop Bits**, **Flow Control** (serial/RS-422 VTR control).
- **Clip logging** fields (p.74–75): Vantage Workflow, **Clip Name**, **Use Current Preview
  Frame**, **Remove Thumbnail**, **Mark In**, **Mark Out**, **Duration**, **Duration Lock**;
  clip **Metadata**, **Log**, **Import**, **Export** (EDL import/export).
- **Tape capture UI**: **Capture a Whole Tape**; **Tape Name**; **Clip Name**; **Primary /
  Secondary Output Configuration**, **Output Location**, Source Display; panel tabs Channels |
  Jobs | Channels | Recordings | Job Status | Labels | Variables | Captured Files; Captured
  Files tab with Trash/Modify/Captured Files Folder; preview panel actions **Set Clip Order**,
  **Customize Parameters**, **Capture**.
- **Timecode-break capture** configuration (p.77–78): **Discontinuity Threshold**, **Create New
  File on Discontinuity**, **Abort on Discontinuity**, **Ignore Frames When Servo is Not
  Locked**, **Create New File When Servo Relocks**.
- **VTR controls & status** (p.84): Source Display, Source Lock, Tape In Indicator, Remote
  Indicator, RS422 Indicator, Alarm, Audio Level Buttons and Displays, Video/Audio Details,
  Cue; transport keyboard shortcuts (guide p.84–85).
- **Tape action** config (p.116–134): Source Inputs, Labels, Primary/Secondary Output
  Configuration, Settings panel (Generate Variables, Tape Action settings), **Timecode Burn-in
  Filter** (p.125), paths for Vantage storage, variables binding to configuration controls,
  prototype workflow (labels & variables), media creation integration; **only one Tape action
  per Tape Capture workflow**.
- **Clip stitching**: TapeStitch enables combining clips across multiple tapes into a single
  job clip; configuration in Tape Action settings ("Stitch Clips" control, p.86); doc
  `TapeStitch.exe` logging config.

## 6. Capture action: labels/variables, live stores, storage paths **[D]**

- Labels & variables (Admin p.145–146): create labels/variables for workflows in Vantage;
  update Vantage/external systems with variables and metadata; values can fill filename tokens.
- **Live Stores** (Admin p.138–143): create Live Store in Vantage; **Live Store Folder**;
  **File Store Folder**; UNC path stores (create a UNC path for resource locations);
  "Executing Transport Actions Using Local & UNC Paths" rules; **rule-based space management**,
  workflow/job-based, manual; Live Store must exist per Capture server together with a File
  Store; collisions when two capture processes write to the same path (use unique folder and/or
  millisecond `mmm` token).
- Scaling/arrays (Admin p.154–162): connect multiple Capture servers to a Vantage domain;
  joining Capture-only systems; add Live Capture servers to an existing array; unique source
  names; array design best practices; web app behavior in an array; Vantage client configuration
  for multiple servers; "Capture-only" Vantage Workflow Portal installation.

## 7. Installation / update / logging checklists (Admin p.129–153; Update Guide) **[D]**

- Up-and-running checklist: install server → Vantage Management Console steps → Source
  Manager → Vantage Workflow Designer → Live Capture; preview sources; find workflows.
- Update flow (detailed in main spec §13): uninstall old Live Capture + Vantage (version-specific
  names listed), reboot, uninstall leftover patches; unzip bundle; install Vantage 8.2 then UP3;
  run `Telestream_Live_Capture_4.0.1.533_Setup` (deploys LiveSource_4.0.1.1436,
  Capture.2026.2.0.533, WebApps 8.2.817); then hardware/driver steps (AJA 17.5 firmware files and
  `ntv2firmwareinstaller -p …` targets corvid44 / corvid88 / c44_12g_8k_mk_tprom.bit; power
  cycle ≥2 min; verify VMC Capture Inventory; Mellanox WinOF2 + Rivermax + `rivermax.lic` in
  `C:\Program Files\Mellanox\Rivermax\lib\`; NVIDIA 573.73; no new licences).
- Restarting the Telestream Live Source Service is required after system-setting changes
  (RTMP port, preview port range, NMOS registration); firewall & blocked-port checklist p.152.
- Logging (Admin p.91–94, 125–128): NLog 4.7; configs for Capture-Record / TapeRecord /
  TapeStitch / Capture-Push (`Capture.<Version>` folder) and LivePreview / LiveSource
  (`Live Source Server` folder); support bundle file list and SNMPLogs/traceLog names.

## 7b. Installer payload and ComponentPac internals (artifact-level observations)

- **`Telestream_Live_Capture_4.0.1.533_Setup.exe`** (846,168,672 B) is a 32-bit PE self-extracting
  installer (stub linker 12.0; version resources 4.0.1.533; FileDescription "Telestream Live
  Capture 4.0.1.533"). 7-Zip identifies an embedded MSZip **CAB** (131,533 B, 7 entries dated
  2026-05-26, mostly unnamed resource files `u0…u5` + one 27 KB file) at file offset 458,240,
  followed by ~845.5 MB of **trailing payload data not enumerated by 7-Zip** ("data after the
  end of archive"). This is the InstallShield-style bootstrap shape: stub + small setup CAB +
  appended compressed payload. The payload itself was not unpacked (needs an InstallShield
  extractor; recorded as LC-Q-09). The Update Guide's deployment facts (LiveSource_4.0.1.1436,
  Capture ComponentPac 2026.2.0.533, Web Apps 8.2.817) remain the contract for what this setup
  installs.
- **ComponentPac `.nupkg`** format (verified on `Analysis.2025.2.590.nupkg`, 146 zip entries):
  it is a NuGet package — `_rels/.rels`, `<Name>.nuspec`, and payload assemblies/executables at
  the archive root plus an `x64\` subfolder (Analysis example: `AnalysisRender.dll`,
  `AnalysisSoa.dll`, `ommedia.dll`, `NLog.dll`, codec/utility DLLs, `.exe.config` files).
  `.nuspec` metadata observed: `<id>Analysis</id>`, `<version>2025.2.590</version>`,
  `<authors>Telestream, LLC</authors>`, `<owners>Telestream, LLC</owners>`,
  `<requireLicenseAcceptance>false</requireLicenseAcceptance>`,
  `<description>The Mainbranch ComponentPac for Analysis</description>`, a copyright date,
  and `<tags>` holding two GUIDs (ComponentPac identity tags; per-package).
  All 11 `.nupkg`s in the delivery follow the same naming `Name.Version.nupkg`
  (Analysis, Avid, Flip64, IPTV, Multiscreen, PostProducer, Tempo, TimedText; base + updates).
  Component installs therefore = NuGet-style extract under the Vantage Components tree
  (`…\Vantage\Components\Capture.<Version>\` for Capture), with config files per worker exe
  (Capture-Record/TapeRecord/TapeStitch/Capture-Push) as documented in Admin Guide p.93.

## 7c. Installer-builder uniformity & ComponentPac survey (all Telestream setups in this release)

- Signature scan of the five Telestream setups (`evidence/capture-installer-payload-scan.txt`, head+tail
  6 MB windows): **all share one bootstrap layout** — a PE stub embedding a single CAB (`MSCF` appears twice
  in the window: stub CAB header + copy) at near-identical offsets (Live Capture setup: first `MSCF` @
  458,240 = 0x6FE00; Vantage 8.2.77 Setup, Vantage 8.2.77 Web Apps, Vantage 8.2.817 Web Apps and UP3 setup:
  first `MSCF` @ 462,848 = 0x71000), with the bulk of each file as trailing payload. No `ZIP`, `7z`, `OLE`,
  `RAR`, `Nullsoft`, `Inno Setup`, `Flexera` or literal `InstallShield` markers occur in the scanned regions
  → same proprietary suite-builder stub, payload not trivially enumerable (LC-Q-09).
- `evidence/capture-nupkg-survey.tsv` covers all 11 `.nupkg` ComponentPacs: id, version, zip entry count,
  authors, description, tags, copyright. Entry counts drop between base and update packages (e.g. Analysis
  240 → 146, Avid 403 → 360, Flip64 197 → 160); each package's tag GUID set is stable across versions
  (Analysis `31F6B090-70D7-4C64-BFA1-534A321558A0 CDB45525-…`, Avid `20CFC412-03F5-452B-9D8B-C79A35C0F1F3 …`,
  Flip64 `ba0d23d1-…`, IPTV `7C16E94C-…`, Multiscreen `EC424947-…`, PostProducer `96E7F396-… …`,
  Tempo `5A9D3384-…`, TimedText `0bd60909-… …`), descriptions are release-engineering style
  ("Mainbranch ComponentPac for …"). Authors/owners are Telestream, LLC; copyright field carries a build date.

## 7d. Correction — the five setups are **WiX Burn bundles** (supersedes the "InstallShield-style" guess in §7b)

Extracting the small embedded CAB from each setup (7z) shows the WiX Burn **UX container**: files
`0` = **BurnManifest XML** (`xmlns="http://schemas.microsoft.com/wix/2008/Burn"`), `u0` =
`wixstdba.dll` (WixStandardBootstrapperApplication, **RtfLicense** variant, 154,624 B), `u1` =
`thm.xml` (`http://wixtoolset.org/schemas/thmutil/2010` Theme), `u2` = `thm.wxl` (WixLocalization
en-us 1033), `u3` = `logo.png` (3,162 B), `u4` = `license.rtf` (480,137 B), `u5` =
`BootstrapperApplicationData.xml` (35,744 B). The large trailing region (~845.5 MB for Live
Capture) is Burn's **`WixAttachedContainer`** (attached payload container). The manifests are
copied verbatim into `evidence/capture-burn-manifest-*.xml`.

**Live Capture 4.0.1.533 bundle** (`evidence/capture-burn-manifest-live-capture-4.0.1.533.xml`):
- Registration: ExecutableName `Telestream_Live_Capture_4.0.1.533_Setup.exe`, Version `4.0.1.533`,
  PerMachine yes, Tag `LiveSetup`, Id `{a609bdfc-518e-4a22-9689-3a8e32520b38}`.
- RelatedBundle: `{F943A51D-0176-4DC7-B7CA-D62E859C27F2}` action Detect;
  `{91DE4694-2D21-47E6-B64E-2A6EF54504B7}` action Upgrade.
- Variables: `InstallRoot = [ProgramFilesFolder]Telestream`, `ServiceAccount` (persisted),
  `ServicePassword` (Hidden, persisted), `WixBundleName`, `WixBundleOriginalSource(Folder)`,
  `WixBundleLastUsedSource`; 13 RegistrySearch (KB_2919355, NETFRAMEWORK45, VC100_Version_x64, …),
  4 MsiProductSearch, 11 RelatedPackage, 5 Provides.
- Counts: 33 `Payload`, 27 `PayloadRef`, 20 `ExePackage`, 5 `MsiPackage`, 14 `MsiProperty`,
  1 `RollbackBoundary` Id `WixDefaultBoundary` (Vital).
- **MsiPackage roles (Id → FilePath, size)**: `TelestreamVersionProp` →
  `TelestreamVersion_2026.2.0.533.msi` (94,208 B, InstallSize 20,480; CacheId
  `{96FFC301-9986-426D-A90D-989E2E6A57C4}v4.0.1.533`); `WebApps_UrlRewrite` → `rewrite_amd64.msi`
  (6,275,072 B; CacheId `{08F0318A-D113-4CF0-993E-50F191D397AD}v7.2.1952`, install 2,705,672);
  `WebApplications` → `Vantage_8.2.817_Web_Applications.msi` (81,203,200 B; CacheId
  `{5C7E160B-0695-43D0-B06D-882416674224}v8.2.817.0`, install 165,722,992); `LiveSource` →
  `LiveSource_4.0.1.1436.msi` (314,338,431 B; CacheId `{720C4257-DEEC-47BF-86E4-5501E7DD8EF5}v4.0.1.1436`,
  install 982,046,973); `VantageLiveService` → `VantageLiveService.msi` (13,667,956 B; CacheId
  `{0267143D-8EB9-40AF-84A7-B2E4111CD1CF}v4.0.1.533`, install 39,297,013).
- **ExePackage roles**: `NetFx48Full` → `ndp48-x86-x64-allos-enu.exe` (121,307,088);
  `vc90_x86/x64`, `vc100_x86/x64`, `vc110_x86/x64`, `vc120_x86/x64`, `vc140_x86/x64` → VC
  redistributables (sizes 4.48–25.17 MB; vc140_x64 = `vc_redist.x64.exe` 25,169,400 B);
  `SourcePathCleaner`, `ConfigFileCleaner`, `EtcdPathCleaner`, `RegistryEditor`, `CpuOnlyEditor`
  (4,608–8,192 B helper exes); `PreInstallServiceControl` / `PostInstallServiceControl` →
  `LiveServiceControl.bat` (1,304 B, embedded twice: SourcePath a7 and a14);
  `ComponentPacUtil` → `ComponentPacUtil.exe` (16,896 B) + payload
  `Capture.2026.2.0.533.nupkg` (225,564,413 B; CacheId 54E12228…; install 225,762,045) and
  `CommandLine.dll` (180,736 B); `SystemRestarter` → `SystemRestarter.exe` (5,120 B).
- Rollback boundary encloses NetFx48Full (vital, Cache yes); other packages: PerMachine yes,
  Permanent no (except NetFx/VC redistributables Permanent yes), Vital yes.
- LC-Q-09 is resolved at manifest level: payload names/sizes/hashes/roles and chain order come
  from the manifest; only the attached container's compressed stream itself was not unpacked.

**Other four bundles** (same WiX Burn builder; manifests in `evidence/`):
- `capture-burn-manifest-vantage-8.2.77-setup.xml` — registration `Vantage_8.2.77_Setup.exe`
  8.2.77.0; attached payloads include `Vantage_8.2.77.0.msi`, `Vantage_8.2.77.0_Legacy.msi`,
  `Vantage_8.2.77_Web_Applications.msi`, `rewrite_amd64.msi`, `TelestreamVersion_8.2.77.0.msi`,
  `OpenXMLSDKV25.msi`, `opencl_runtime_16.1.2_x64_setup.msi`, `ndp48…exe`, VC redists; 34 UX
  files (u0…u33, incl. 154,624/86,016/184,320/238,592 B resource DLLs and ~30 localisation files).
- `capture-burn-manifest-vantage-8.2.817-web-apps-setup.xml` — registration
  `Vantage_8.2.817_Web_Applications_Setup.exe` 8.2.817.0; payloads `rewrite_amd64.msi`,
  `WebApp_8.2.131_VantageDependencies.msi`, `Vantage_8.2.817_Web_Applications.msi`, `ndp48…exe`.
- `capture-burn-manifest-vantage-8.2.77-web-apps-setup.xml` — registration
  `Vantage_8.2.77_Web_Applications_Setup.exe` 8.2.77.0; payloads `rewrite_amd64.msi`,
  `Vantage_8.2.77_Web_Applications.msi`, `ndp48…exe`, …
- `capture-burn-manifest-vantage-8.2-up3-setup.xml` — registration
  `Vantage_8_2_UP3_Setup_8.2.296.0.exe` 8.2.296.0; attached payload `CoreCountCheck.exe`.

## 8. Evidence-driven gaps / new questions

- **LC-Q-04**: enumerated values for every source "Timecode Source" menu and the SRT tuning
  parameter defaults/ranges (guide lists labels only partially: Source/Computer Clock/Free Run
  semantics described; full enum list and defaults need lab capture).
- **LC-Q-05**: per-container encoder option matrices (video codecs, profiles, bit depths,
  chroma, audio codecs, container-specific options) — only the configuration workflow and
  named codec families are documented; exact option lists live in the UI/spec sheets.
- **LC-Q-06**: Capture action "Program panel" remaining controls beyond those extracted
  (Cue Mode defaults, output template editor controls) need UI walkthrough capture.
- **LC-Q-07**: CalDAV trigger credential/calendar selection fields (only behaviour described).
- **LC-Q-08**: full "Restrict Input" options and "Expected Labels" list (described only
  behaviourally in guide p.103–105).

## 9. Addendum — 2026-12-18 RE pass

- capture-doc-fields.tsv: 333 clean rows (was 300 with noise); see capture-docs-refresh.md.
- REST/API: no endpoint paths/methods/schemas exist in the shipped PDFs (help pages only); Vantage
  API reference external. SNMP transport config absent. Live Store rules: UNC alias mandatory,
  thresholds 90%/98%, D:\ default, 24 h job expiry default; NLog 4.7 six exe.config paths.
- Cue Mode default Disabled, Auto Re-Cue Enabled; Restrict Input only for Manual or Allow Manual
  Control triggers; Timecode source enums per source; SRT buffer 120 MB documented.
- Installer/components & ComponentPac: see capture-installers-components.md and
  capture-componentpacs-summary.md for the exact MSI payload/table inventory.
