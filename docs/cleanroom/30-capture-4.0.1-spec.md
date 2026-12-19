# 30 — Lightspeed Live Capture 4.0.1 clean-room reimplementation specification

Status: draft 1. Derived from the delivered package `Capture_v4.01\`: its five PDFs, two SNMP
MIBs, README, installer payload names and release metadata; plus MSI/PE inspection of the
package would require mounting the 846 MB setup (not done here — see LC-Q-02).
Confidence tags: **[O]** observed artifact, **[D]** documented by the shipped PDFs/MIB/README,
**[I]** inferred, **[U]** unknown. Requirement IDs `LC-*` map to `90-conformance-test-plan.md`.
Page citations are the printed page numbers of the shipped PDFs (PDF page markers matched them).

---

## 1. Product identity and release contents

- Product: **Telestream Lightspeed Live Capture** v4.0.1, release date **2026-05-31** **[D]**
  (Release Notes, Release Matrix). Part of the Vantage ecosystem: Vantage 8.2 + Update Pack 3
  + Live Capture ComponentPac 2026.2, Windows Server 2019/2022 (C-series and VC-series hardware,
  or software-only on VM/cloud — User Guide p.13).
- Component versions (Release Notes + Release Matrix, **[D]**):

| Component | Version |
|---|---|
| Live Capture release | 4.0.1 |
| Vantage Core | 8.2.77 (v8.2 with Update Pack 3) |
| Vantage UP3 core setup | `Vantage_8_2_UP3_Setup_8.2.296.0.exe` |
| Live Source Manager (Live Source Service) | `LiveSource_4.0.1.1436` (4.0.1.1436) |
| Capture ComponentPac | `Capture.2026.2.0.533.nupkg` (2026.2.0.533) |
| Web Applications | 8.2.817 |
| AJA driver / firmware | 17.5 (firmware files `corvid44`, `corvid88`, `c44_12g_8k_mk_tprom.bit`) |
| NVIDIA GPU driver | 573.73 (Windows Server 2019/2022, DCH) |
| Mellanox WinOF2 | 25.4.50020 (`MLNX_WinOF2-25_4_50020_All_x64.exe`) |
| Rivermax | 1.70.32 (`Rivermax-1.70.32-win64.msi`) |
| VROC | 9.0.0.2063 (release notes critical-system note) |
| Capture setup | `Telestream_Live_Capture_4.0.1.533_Setup.exe` |

- Updated ComponentPacs listed: `Analysis.2025.2.590.nupkg`, `Avid.2025.2.420.nupkg`,
  `Flip64.2025.2.5376.nupkg`; Avid support patches `Vantage_8_2_UP3_Avid_Domain_Patch_Setup(8.2.307.39).exe`,
  `…Avid_Service_Patch_Setup(8.2.366.62).exe`, `…InterplayNotifier_OpenMode_Patch_Setup(8.2.358.58).exe` **[D]**.

## 2. Package layout (`LC-PKG`)

`Capture_v4.01\` (all **[O]**):

| Path | Contents |
|---|---|
| `Documentation\` | `LiveCapture_V4.0.1_User_Guide.pdf` (188 pp), `LiveCapture_V4.0.1_Admin_Install_Guide.pdf` (212 pp), `Lightspeed-Live-Capture-Release-4.0.1.pdf` (4 pp), `CaptureReleaseMatrix.pdf` (1 p; v1.0.0→v4.0.1 history), `Updating a Lightspeed Live Capture v3.2 to v4.0.1.pdf` (3 pp) |
| `Installers\Live Capture Installer\` | `Telestream_Live_Capture_4.0.1.533_Setup.exe` (846,168,672 B; SHA-256 `61ab759c…` from scan log; ClamAV 1.4.3 clean), `Vantage_8.2.817_Web_Applications_Setup.exe` (207,473,200 B; SHA-256 `dcc86df1…`), each with a `*_scan_summary.log` |
| `Installers\Vantage_8.2.77\` | `Vantage_8.2.77_Setup.exe` (1,168,701,800 B), `Vantage_8.2.77_Client_Applications.msi` (79,220,736 B), `Vantage_8.2.77_Web_Applications_Setup.exe`, `8.2_UP3\Vantage_8_2_UP3_Setup_8.2.296.0.exe`, `ComponentPacs\*.nupkg` (Analysis 2023.1.1.87, Avid 2023.2.1.14, Flip64 2024.1.5200, IPTV 2023.1.0.329, Multiscreen 2023.2.0.299, PostProducer 2023.1.0.166, Tempo 8.0.1.285140, TimedText 2023.2.0.199), `ComponentPacs_Updates\*.nupkg` + 3 Avid patch setups, `tools\Vantage_8.2.77_Database_Deployment_Utility.exe`, `Vantage-8.2_ReleaseNotes.pdf` |
| `Installers\AJA drivers and firmware\` | `driver\AJA_Drivers.msi`; `diags\` AJA desktop diagnostics (~40 exes, Qt6 DLLs: `ntv2*.exe` capture/player/burn/firmware installers, `AJA System Test.exe`, `ajalogger.exe`, `ntv2enumerateboards.exe`, `ntv2firmwareinstaller.exe`, `pciwhacker.exe`, etc.), `ntv2-firmware-17.5\` (corvid44, corvid88, corvid44-12g images) |
| `Installers\Mellanox\` | `MLNX_WinOF2-25_4_50020_All_x64.exe`, `Rivermax_Windows_1.70.32\` (Rivermax MSI + licenses + sha256), installation PDFs |
| `Installers\NVIDIA\` | `573.73-nvidia-rtx-winserv-2022-2025-64bit-international-dch-whql.exe`; `GPU Stats.bat`; `SetNvidiaDriverModelToWDDM.bat`; note about TCC on Blackwell |
| `Installers\ipmitool\` | ipmiutil build (exes, DLLs, `.cmd` wrappers, `UserGuide.txt`, `ChangeLog.txt`, `Set-IPMIUser.bat`) |
| `Installers\LSA-Raid\` | `LSAv007.019.006.000.zip`, `LSA User Guide.pdf` |
| `Installers\USB-422-set-pin-high\` | `AX104_IU120_setting guide.pdf`, `AX104_set-enable-pin-high.zip` |
| `Installers\USB-Serial-v2.12.24-Drivers\` | `CDM21224_Setup.exe` (FTDI CDM driver) |
| `SNMP\` | `README.txt`, `Telestream-Mib.mib` (root MIB), `Telestream-Live-Mib.mib` (objects) |
| `Wallpaper\` | two desktop wallpapers (JPG) |

- LC-PKG-01: Reproduce this delivery layout and version matrix as the release manifest (one setup
  that installs Vantage UP3 core, Live Source Manager, Capture ComponentPac and Web Apps; separate
  driver/firmware payloads; docs; MIBs).
- LC-PKG-02: Setup executables are themselves invocable artifacts: the Capture setup deploys
  `LiveSource_4.0.1.1436`, `Capture.2026.2.0.533.nupkg`, `Vantage_8.2.817` Web Applications
  (Update Guide p.2, **[D]**).

## 3. Architecture: services, web apps, processes (`LC-ARCH`)

Documented (Admin Guide p.21–22):

- **Web apps** and their host service:
  - **Live Capture** — live SDI/IP capture to files; implemented by the **Telestream Live Service**.
  - **Tape Capture** — VTR/tape-based capture; implemented by **Telestream Live Service**.
  - **Source Manager** — create/configure/manage video source inputs per server; implemented in
    the **Telestream Live Source Service**; operates only on its own host's inputs (no array-wide).
  - **Group Portal** — user/group/role administration over an array; uses Telestream Live Source Service.
- Optional/licensed: **Live Schedule Pro** (Telestream Schedule Service; calendar-driven capture
  events, RouteMaster for SDI router control; separate installer), **Live Play**.
- Vantage domain programs installed on a Live Capture server: Vantage Management Console, Vantage
  Workflow Designer. Vantage services in the domain: Vantage Analysis, Avid, Communicate, Live,
  Metadata, Metric, Monitor, Signiant, SDK, Transcode, Transport (several licence-gated).
- Processes evidenced by docs (Admin Guide p.93–94, **[D]**):
  `Capture-Record.exe` (live capture encode), `TapeRecord.exe`, `TapeStitch.exe` (stitching clips
  across tapes), `Capture-Push.exe` (S3 push), `LiveSource.exe` and `LivePreview.exe` in
  `C:\Program Files\Telestream\Live Source Server\`. Capture ComponentPac is installed under
  `C:\Program Files (x86)\Telestream\Vantage\Components\Capture.<Version>\`.
- LC-ARCH-01: Implement as a set of Windows services + web apps with the same process/role
  split so operators can firewall, log and restart per role: Live Source Service (sources +
  LivePreview + Source Manager + Group Portal), Vantage Live Service (Capture/Tape APIs and web
  apps), workers Capture-Record / TapeRecord / TapeStitch / Capture-Push.
- LC-ARCH-02: Capture workflow definition lives in the Vantage domain (Workflow Designer);
  Live Capture channels are pairs (active Capture workflow ↔ source); sources alone do not
  appear in Live Capture until a channel exists (User Guide p.136).
- LC-ARCH-03: Multi-server arrays: multiple Capture servers in one Vantage domain; source names
  must be unique across the array; Web Apps target one server or the domain via configuration
  (Admin Guide "Scaling Live Capture with Multiple Servers", p.154–161).

## 4. Network ports and endpoints (`LC-NET`)

Documented (Admin Guide p.23–24, p.78–79, p.112–113; User Guide p.136, p.185) **[D]**:

| Service | Port / URL | Notes |
|---|---|---|
| Live Capture web app | TCP **8083**, **8084**, **8086** | live preview display chooses an available port **1024–65534** dynamically by default (can change) |
| Tape Capture web app | TCP **8086** | |
| Source Manager | TCP **8090**; `http://localhost:8090/` or `http://<host>:8090/` | default login `admin` / `live!` (documented default — product MUST force/encourage change) |
| Live Schedule Pro | TCP **443**, **6500** | optional product |
| RouteMaster | TCP **7777** | optional product |
| NDI Access Discovery | **5960** | mDNS-ish NDI discovery port |
| Live Source REST API | `http://<server>\|localhost:15000/help/index.html` | help UI for the API; implemented in Telestream Live Source Service |
| Live Capture REST API | `http://<server>:17000\|19000\|<Capture Action Port>/help/index.html` | port 17000 = default **Web Service trigger**; 19000 = default **Recurring Segment trigger**; otherwise the port configured on the workflow's Capture action (assign distinct ports per Capture workflow). Implemented in Vantage Live Service |
| NMOS (ST 2110) | registry address/port configurable; **Node Port 4212**, **Connection Port 3215** (AMWA IS-05), Query API version default **1.3** (AMWA IS-04), manual registration optional | Source Manager → System Settings |
| Windows/vantage web portals | IIS `http://<IISServerName>/Vantage` / `http://localhost/Vantage`; an example URL on `http://<HOSTNAME>:8089` also appears in the Admin Guide | Vantage web portal; exact role of 8089 **[U]** |

- LC-NET-01: All ports MUST be configurable where the original makes them configurable
  (web-app ports, Capture action ports). Defaults above are normative for replacements.
- LC-NET-02: Loopback-only binding for admin surfaces when configured locally; authentication
  required for all web apps/APIs (see §12); default credentials are documented but the product
  MUST force a change or clearly warn.

## 5. Source model (`LC-SRC`)

Sources are created in Source Manager (per host) and then bound to Capture channels. Source
types, their documented parameters and constraints:

### 5.1 SDI sources (User Guide p.18–19, 147–158)
- Video formats: SD NTSC 525i (29.97), SD PAL 625i (25); HD 720p (23.98/24/25/29.97/30/50/59.94/60
  as marked), HD 1080p (23.98–60), 1080PsF (23.98–30), 1080i (25/29.97/30), UHD 3840×2160p
  (23.98–60), 4K 4096×2160 QuadLink (23.98–60). 3G level detected automatically from VPID;
  image division set manually (QuadLink Image Division = 2SI) **[D]**.
- Audio: 16-channel 24-bit little-endian SDI embedded, 48 kHz synchronous; UHD audio channels
  provided on SDI 1 and SDI 5 (model-dependent) **[D]**.
- Reference: SD/HD input ref derived from internal free-run clock per input; QuadLink UHD ref
  from SDI 1. Output reference: internal free-run or external Bi-Level/Tri-Level (TLS) source;
  external REF connector supported for monitoring (with LTC connector on newer cards) **[D]**.
- UHD/quad-link configuration pages (p.147–151): single-link vs quad-link, quad-link loop-through
  enable, port-paired loop-through assignments, 2SI division; 2× Corvid systems update initial
  video format (release note CAP-9381).
- SDI source config options (p.152–158): name, video mode (and QuadLink mode), SDI input port,
  audio channels mapping, video/audio preview, statistics panel (format, loss-of-signal, etc.).

### 5.2 Transport Stream (TS) IP source (p.159–163)
- Configure a UDP/RTP transport-stream input (address/port, program/elementary stream selection);
  select video/audio/text tracks from the stream; preview panel shows audio levels and text tracks.
- LC-SRC-01: Map selected PIDs to the source's canonical video/audio track numbering; stream
  changes (PMT updates) MUST be detectable; Loss of Signal reported per source.

### 5.3 RTMP source (p.164–167)
- Pull/accept an RTMP stream into a source, with name and connection settings (URL/stream key);
  selectable tracks. AC3-in-PCM audio tagging option exists in source config ("Tagging AC3 Audio
  Embedded in PCM", p.167).

### 5.4 SRT source (p.168–172)
- SRT (Secure Reliable Transport) over lossy networks; tested H.264 profiles: High 422 8/10-bit
  420/422; High 10 420 8/10-bit; High 420 8-bit; Main 420 8-bit; Baseline 420 8-bit **[D]**.
- Only standard frame sizes/rates for IP sources; sources limited to ≤ 8 IP-based sources per
  server recommended unless testing shows more; configuration editable only while not recording
  (name only while recording). Configure Source panel includes name, mode (listener/caller per
  product UI), network/port/stream-id/passphrase and preview; source statistics panel shows SRT
  connection state. SRT timecode source "Computer Clock" must be Non-Drop-Frame-agnostic
  (release note CAP-9827); degraded sources must start CaptureRecord promptly (CAP-9656);
  multisecond sync fixed (CAP-9815).
- LC-SRC-02: SRT ingest MUST surface connection state in source statistics and channel card
  (Connecting/Connected per User Guide p.38); audio programs must not proliferate on LOS.

### 5.5 NDI source (p.173–176)
- Discover NDI streams on the network (NDI Access Discovery port 5960) and select a source by
  name; select audio/video tracks; preview.

### 5.6 ST 2110 + NMOS sources (p.177–185)
- Available only on C2+/C4/VC-100/VC-300-class servers equipped with ST 2110 + NMOS (dual-port
  25/100Gb NIC, SMPTE 2022-7 redundant backup). Configure via NMOS or manual registration.
- Manual NMOS Registration settings: Registry Address (IP), Registry Port, Registry API Version
  (AMWA IS-04 Query API, default 1.3), Node Port (default 4212), Connection Port (AMWA IS-05,
  default 3215); Save updates NMOS registration config file and restarts Telestream Source
  Service. Primary/secondary channel status shown on channel card (green up = connected, red
  down = disconnected) **[D]**.
- LC-SRC-03: NMOS node/connection/registration endpoints follow AMWA IS-04/IS-05 with the
  default ports above; 2022-7 status is exposed in source statistics and channel card.

### 5.7 Common source behaviours
- Video/audio/text track model; audio level meters with mute; Source Information & Statistics
  panel (User Guide p.141); source icons; rename rules (unique per host; no rename while
  capturing); "Source Managers operates on host-local inputs only" **[D]**.
- Loss of Signal (LOS) behavior and Limited Bandwidth behavior are defined in UI (p.46–47);
  SRT source events create SourceService/LiveService/trace log entries (Admin Guide p.93).
- External reference setting for SDI monitoring; NMOS log level; system log download
  (p.185–186).

## 6. Live Capture workflow, Capture action and recording semantics (`LC-WF`)

Documented in User Guide p.27–58 and 93–115 **[D]**.

- **Workflow**: Vantage workflow containing **exactly one Capture action** (Origin action; adding
  a second shows "A workflow may contain only one Capture action") and any downstream actions.
  Default workflow naming `[Workflow Name]_[Source Name]`. Channel = active Capture workflow ↔
  source pair; channel groups (Nexus definitions) filter channels in the Live Capture web app.
- **Capture action panels**: Program (Source, Channel Group, Generate Variables, Filename,
  Output location, etc.), Trigger settings, Primary/Secondary outputs, Output configurations.
  - Generate Variables options: Avid Master Mob ID 1/2, Avid Source Mob ID 1/2, Workflow Name,
    Primary|Secondary File Path, Primary|Secondary Folder Path, Primary|Secondary Filename,
    Start Timecode, … (p.100).
  - Filename Pattern Editor tokens: Base Name, Workflow Name, Source Name, Variable, Date, Time
    (default pattern "Workflow Name - Source Name"; Time token = file creation time; millisecond
    `mmm` can disambiguate collisions). Base Name is entered in the web app (Record dialog,
    per-job) or supplied via API/CalDAV; variables bound in Vantage are substituted.
  - Output Location: **Vantage Store** (a Live Store) or **Path** (UNC share / drive letter;
    or a variable supplying a fully-qualified path). At least one Live Store and one File Store
    per Capture server are required in Vantage.
  - Container output configuration templates ("Add" → choose container, name, configure
    container + video + audio streams; multiple configurations available for operator selection
    at Record time); each has nickname (media nickname) for downstream actions; a hidden
    **tertiary output** exists (Ctrl+Shift click output type).
  - GPU note: AVC/HEVC encoding uses the NVIDIA GPU (not available CPU-only); GPU encoding does
    not accept interlaced input — apply deinterlace filter to feed progressive GPU encode.
- **Channel card / operator UI**: Selection panel (channel groups, Status, Home, user,
  Vantage Domain switch), Channel Previews panel, status colors (green ready with Ready for
  Manual/Recurring Segment/DAI, Listening… for Web Service, Awaiting… for CalDAV; yellow
  transition/Connecting; red recording with elapsed + progress), gang recording (all/custom;
  frame-accurate only with ≥ ~10 s time-shift), filter/sort channels, Set Variables (common
  values for all channels), Set Custom Defaults (base name + default output locations),
  Record dialog: channel name(s), primary/secondary output location (Vantage folder address
  book entry), Base Name, Timed Recording (Start/Stop timecode, Duration, Record Duration,
  Ignore Discontinuity), confirmation preferences, immediate gang start/stop, triggers.
- **Timecode semantics** (p.34): Start timecode less than 60 s in the past → recording starts
  immediately; more than 60 s in the past → schedules the job for the next day (≈24 h later);
  Stop timecode: Mark-OUT frame not included; Record Duration ignores Stop and stops at
  Duration; variable/label values apply when job queued (pending edits apply to next job).
- **Recorded file formats & locations** (p.58): encoded output written to the Live store or the
  path specified under Output Location of Primary/Secondary output; multiple output
  configurations per action; recording deletion hygiene depends on the Live store config.
- **Deleting captured files**: via Channel Status Panel captured-files controls / Vantage job
  deletion/expiry; orphaned files can fill Live stores if store rules are wrong.
- **Channel Status / Job Status Views**: Vantage Job Status Views web app monitors domain jobs
  (status, sort, filter, highlighting, errors); Job Status Views configuration and System Health
  settings (p.59–64).
- LC-WF-01: Implement the Capture action's data model: program settings, variables generation,
  output configurations (list, each with container/video/audio configs + location + filename
  pattern + nickname), trigger settings, Live-store/path targets, base-name token.
- LC-WF-02: Implement operator control verbs: record (single/ganged/custom/timed), stop, cue
  mode, trigger modes, confirmations, variable/label set, channel filtering/sorting/status.
- LC-WF-03: Reproduce the timed-recording/start-timecode rollover semantics literally (≤60 s
  past → immediate; >60 s past → +24 h schedule; out point exclusive).
- LC-WF-04: Enforce one Capture action per workflow and enforce store bindings (Live + File
  store present).

## 7. Triggers (`LC-TRG`)

User Guide p.53–58, 105–110 **[D]**:

| Trigger | Behaviour |
|---|---|
| **Manual** | Operator presses Record/Stop in Live Capture web app (Record panel: select settings, or Record All, gang). Channel state `Ready`. |
| **DAI (Dynamic Ad Insertion)** | Start/stop automatically from **SCTE-104** markers carried in VANC of the SDI input. Recording starts on a Start Program marker and stops on the matching Stop Program marker with the same **Event ID**. DAI rules XML file is loaded into the Capture action; rules contain program start/end triggers and the UPID of the inserted ad. Read-only status unless "Allow manual stop" is checked (exposes manual stop). Supports extracting SCTE data to Vantage variables (e.g. `segmentation_upid_name` from `segmentation_upid`) and using variables in filenames. Rules XML is complex; example in docs. |
| **Manual (trigger type in UI)** | Operator-controlled start/stop; supports timed recording; states: Ready. |
| **Recurring Segment** | Captures segments of duration configured in the Capture action's **Recurring Segment** control, allowed **5 minutes to 8 hours**. Start recording manually in web app, via API, or Live Schedule Pro event, unless "Begin Recording on Workflow Activation" is enabled (then starts right after workflow activation). For Live Schedule Pro events do not enable Start on Activation; preferred scheme **Timecode**. Events do not show Queued — go Waiting → Recording; segment failures are not indicated by Live Schedule Pro; boundaries are second-level approximate (add a minute); sync video & timecode to same genlock to avoid timecode artifacts. |
| **CalDAV Calendar** | Recording driven by events in a CalDAV calendar (channel state `Awaiting…`; when a queued event is deleted: not-yet-started → 0K file remains for job; in-progress → playable file remains; job reported Complete). |
| **Web Service** | Recording starts/stops via the **Live Capture REST API** commands. At most **16 queued Web Service Trigger jobs per Live Capture host server** at a time. Channel status read-only unless "Allow Manual Control" enabled (then manual controls + web-service data on card). Default trigger port **17000** (Recurring Segment default 19000). |

DAI rules XML example (p.54, verbatim structure):
```xml
<triggers>
  <rule>
    <description>Default Start - Program Start</description>
    <captureaction>Start</captureaction>
    <ignoreeventids/>
    <extracttovariable variablename="segmentation_upid_name">segmentation_upid</extracttovariable>
    <scte104>
      <multiple_operation_message>
        <time_signal_request_data><pre-roll_time>0</pre-roll_time></time_signal_request_data>
        <insert_segmentation_descriptor_request_data>
          <segmentation_type_id>16</segmentation_type_id>
        </insert_segmentation_descriptor_request_data>
      </multiple_operation_message>
    </scte104>
  </rule>
  <rule>
    <description>Default Stop - Program End</description>
    <captureaction>Stop</captureaction>
    <ignoreeventids/>
    <scte104>
      <multiple_operation_message>
        <time_signal_request_data><pre-roll_time>0</pre-roll_time></time_signal_request_data>
        <insert_segmentation_descriptor_request_data>
          <segmentation_type_id>17</segmentation_type_id>
        </insert_segmentation_descriptor_request_data>
      </multiple_operation_message>
    </scte104>
  </rule>
</triggers>
```
- LC-TRG-01: DAI engine MUST parse SCTE-104 `multiple_operation_message` → `time_signal` +
  `insert_segmentation_descriptor` (segmentation_type_id 0x10 Start, 0x11 End) from VANC, pair
  Start/End by Event ID, support `<captureaction>Start|Stop`, `<ignoreeventids>`, and
  `<extracttovariable variablename="…">xpath-like field</extracttovariable>`, and produce jobs at
  the expected frame with UPID named files when configured.
- LC-TRG-02: Implement the Recurring Segment time window validation 5 min–8 h and 16-deep
  Web Service job queue per host.
- LC-TRG-03: Manual/DAI/WebService/CalDAV/Recurring trigger states per table above; gang
  recording restricted to Manual | Recurring Segment | Web Service (Manual Override enabled).

## 8. Outputs, encoders, proxy containers, delivery (`LC-OUT`)

- LC-OUT-01: **Primary / Secondary outputs** each choose a format configuration template
  (container + video + audio + optional text), output location (Live store or path), filename
  pattern, media nickname; multiple templates per action offered to the operator; optionally a
  **tertiary output** inside the Secondary Output area (revealed Ctrl+Shift). An **SRT streaming
  output** option exists (server, mode, password in the details panel).
- LC-OUT-02: Output format families evidenced in shipped docs/release notes (full matrix is the
  external product sheet; implement the listed set): **MXF** (incl. XDCAM HD 35, ProRes XQ with
  alpha caveat CAP-9867, growing-file type), **QuickTime/MOV** (ProRes family incl. ProRes XQ
  added in 4.0.1 CAP-8419), **MP4** (AVC, **HEVC/x265 main/main10** added 4.0.1 CAP-9611;
  MainConcept **v16.1** libraries CAP-9755), **Matroska/FFV1** (tape crash records; SD 720×512
  29.97 aspect ratio flagged 4:3 CAP-9444), **MPEG-2 TS / SRT**, **HLS proxy packages**,
  **DASH proxy** packages, **Mimir container** (§8.1). Audio: PCM, AAC, AC-3 tagging; captions/
  subtitles, timecode, AFD in outputs.
- LC-OUT-03: Video encoder implementations are substitutable (GPU AVC/HEVC via NVIDIA NVENC;
  x264/x265 CPU; ProRes; JPEG2000/XDCAM via MainConcept/Comprimato class libraries — note
  Comprimato JPEG2000 requires GPU + extra licence and SDK updated to 2.8.7 for Blackwell
  CAP-9888). Encoder capabilities observable to the user (codec names, profiles, bitrates,
  segment durations, container structure) are normative; interlaced GPU encode unsupported.
- LC-OUT-04: Proxy output is written alongside primary/secondary when enabled: **HLS** and
  **DASH** with configurable video tracks (multiple video renditions), audio tracks (4.0.1:
  all input audio can be captured into HLS proxy, CAP-9695), segment/manifest management.
  ABR output segments are no longer registered in Vantage binder/database (CAP-9858).

### 8.1 Mimir container (User Guide p.113–114) **[D]**
- Mimir = cloud MAM delivery; can be primary or secondary output. Files written to one folder,
  **no manifest files**:
  - `highres.<num>.ts` — transport-stream fragments at source resolution (bitrate configurable;
    encoder AVC or x264; guidance 2–10 Mbit/s); `<num>` six-digit integer starting `000000`;
  - `webproxy.<num>.ts` — resized TS fragments (configurable bitrate & frame size; AVC/x264;
    guidance 1–2 Mbit/s) sharing the same numbering as the corresponding highres file;
  - `live.<num>.jpg` — one JPEG thumbnail per second, hardcoded **320×180**, quality 1–100
    configurable; `<num>` five-digit starting `00000`;
  - shared AAC audio config (bit rate, channels, mapping) for both highres and webproxy.
  - Parameters: **Segment Duration** (seconds, default **2**; actual may vary slightly due to GOP
    boundary alignment; lower = lower latency, higher = fewer files); **Gops Per Segment**
    (default **1**; pipeline may adjust ±1 to keep effective duration in 2–10 s).
- LC-OUT-05: Implement Mimir file naming/thumbnail cadence/segment parameter clamping exactly.

### 8.2 S3 delivery — Push and Deploy actions (User Guide p.114–115) **[D]**
- **Push action** placed immediately after the Capture action: writes **HLS | DASH | Mimir**
  media from an **open** Capture workflow's output to **AWS S3** in real time — segments and
  manifest/playlist files pushed as soon as written/updated during job execution. Config:
  AWS region, bucket, target path, credentials; `Mimir Output` checkbox enables directory-based
  TS/JPG enumeration. Intended for Open mode. 4.0.1: manifest compression support (CAP-9891),
  backoff on S3 throttling (CAP-9943), process properly drains backlog on shutdown (CAP-9926),
  no double processing in flight on drain (CAP-9931), recover from transient network errors
  (CAP-9970).
- **Deploy action** (Closed mode): copies secondary-output proxy media to S3 after Capture
  completes.
- LC-OUT-06: Push emits segments/manifests in write order with idempotent keys
  (`<target path>/<relative path>`), retries with exponential backoff (S3 SlowDown/5xx), drains
  queue on shutdown, and resumes after disconnect without duplicating in-flight objects.
- LC-OUT-07: **Open vs Closed mode** on Capture action: Open = workflow continues downstream
  while capture is running (required for Push); Closed = normal end-to-end job lifecycle.
- LC-OUT-08: Mimir **primary/secondary outputs** (4.0.1 feature CAP-9581) and Mimir delivery
  duration accuracy (known issue CAP-9994, UI responsiveness CAP-9995) tracked as regressions,
  not required defects.

## 9. Tape Capture (`LC-TAPE`)

User Guide p.65–92, 116–134 **[D]**:
- **Tape action** (exactly one per Tape Capture workflow) exposes one VTR/tape video source to
  Tape Capture web app/API. Workflows use Vantage Tape action + Capture/Tape action; downstream
  actions for clips.
- Source inputs: VTR over **RS-422** serial (USB-422 utility in Installers); transport controls
  & keyboard shortcuts; preview player panel; status panel; VTR connection config/check/troubleshoot.
- Operator features: create/name tapes, clip logging, create clips, **EDL import/export**,
  **clip stitching** (TapeStitch.exe; stitch multiple tapes into one clip; clip stitching config),
  capture whole tape, **timecode break recording**, recording entire tape despite errors,
  error resolution messages, clip panel/tapes panel/log panels, filtering job status, tape
  parameters bound to variables, drop/non-drop frame characteristics, clip capture.
- Tape action panels: Sources (Source Inputs, Labels), Primary/Secondary outputs, Settings panel
  (Generate Variables, Tape Action settings), **Timecode Burn-in Filter** (p.125), path rules
  for Vantage storage, variables binding to config controls, prototype workflow (labels &
  variables), media creation workflow integration.
- LC-TAPE-01: Provide one Tape action per workflow, VTR control (RS-422), clip/tape logging,
  EDL import/export, tape/clip capture with timecode breaks, stitch (TapeStitch role), burn-in
  filter, and the same Tape Capture web app control surface (ports per §4; API per §11).

## 10. Storage model (`LC-STORE`)

Admin Guide "Using Live Stores for Capturing Files" p.138–143; User Guide p.58, 111–112 **[D]**:
- **Live Store** (Vantage storage definition used by Capture as live output target; must be at
  least one Live Store + one File Store per Capture server) and Vantage **Folder** address-book
  entries (used by Record dialog for per-job output location). Store creation & folder creation.
- **UNC path stores**: create Live Store folder / File Store folder; `Using a UNC Path` and
  `Executing Transport Actions Using Local & UNC Paths` rules. Path output accepts UNC or drive
  letter; variable can supply a fully qualified path.
- **Rule-based space management** (p.142): rule-based live store disk-space management plus
  workflow/job-based and manual management; delete-on-job-delete or expiry; DASH/HLS write
  failures to UNC admin share of a local live store fixed in 4.0.1 (CAP-9813, CAP-9935).
- Collision caution: two capture processes to the same folder can overwrite; use unique folder
  per workflow and/or millisecond Time token (`mmm`).
- LC-STORE-01: Live store object model with capacity/watermark rules, job-bound files removed on
  job deletion/expiry, and atomic file finalisation (no partial files visible as complete).
- LC-STORE-02: Reject writes outside configured stores/paths; handle UNC outage without losing
  already-captured segments (proxy write retry).

## 11. Programmatic interfaces (`LC-API`, `LC-NMOS`, `LC-SNMP`)

### 11.1 REST APIs (documented in Admin Guide p.23–24) **[D]**
- **Vantage API** (Vantage SDK Service): language-independent, supports **REST, SOAP or WCF**;
  submit jobs to workflows, monitor/manage jobs, access job metadata and files. Required for any
  workflow integration. Reference published to registered Vantage users.
- **Live Source API**: REST; manages creation/config of SDI and IP sources; implemented in
  **Telestream Live Source Service**; interactive reference at
  `http://<server>:15000/help/index.html` (localhost or server hostname).
- **Live Capture API**: REST; automates/controls Live Capture servers; implemented in **Vantage
  Live Service**; reference at `http://<server>:17000|19000|<Capture Action Port>/help/index.html`;
  the help pages become available after creating a Live Capture workflow with a Web Service
  trigger wired to the chosen server/port and activating it. 17000 = default Web Service
  trigger port; 19000 = default Recurring Segment trigger port; port depends on target workflow's
  Capture action port (distinct ports for multiple Capture workflows).
- Workflow: Web Service trigger jobs max 16 queued per host.
- LC-API-01: Reimplement REST interfaces with a self-describing `/help/index.html`-style endpoint
  at the same port defaults: source CRUD (Live Source API, 15000) and capture control (Live
  Capture API, 17000/19000/<action port>): queue/start/stop/cancel jobs, set base name, labels,
  variables, timestamps, query channel/job state, fetch recordings list. Exact request/response
  schemas are vendor-published only in the live help pages → **[U]** (LC-Q-01); build against a
  spec-team contract once responses are captured.
- LC-API-02: Vantage job model semantics: workflow health, job states (see Live Capture:
  Waiting / Queued / Recording / Pending / Complete / Failed; delete/expire triggers file
  cleanup), job metadata propagation.

### 11.2 NMOS (see §5.6) — IS-04 Node/Registration API with Query API v1.3 default; IS-05
Connection API on 3215; node port 4212; manual registry config saved to file + restart Source Service.**

### 11.3 SNMP monitoring (`LC-SNMP`) — observed MIBs, normative
Files: `SNMP\Telestream-Mib.mib`, `SNMP\Telestream-Live-Mib.mib`; derived table with computed
OIDs: `evidence/capture-snmp-mib-objects.tsv`. **All facts here are [O] from the MIB text.**

- Root: `telestream MODULE-IDENTITY ::= { enterprises 47445 }` (IANA private enterprise
  **47445**). `telestreamEnterpriseProducts ::= { telestream 1 }`;
  `telestreamEnterpriseLiveProduct ::= { telestreamEnterpriseProducts 1 }` (base `telp` =
  `1.3.6.1.4.1.47445.1.1`; note the MIB header comment's `.Telestream(10910)` is stale — the
  ASN.1 assignment wins).
- Module `TELESTREAM-ENTERPRISE-LIVE-MIB` (`telestreamEnterpriseLiveProductMIB ::= { telp 1 }`
  → `1.3.6.1.4.1.47445.1.1.1`, "telp.1"):
  - Config (`telp.1.1` → …1.1.1): `liveStCfgManufacturer` OBJECT-TYPE, SYNTAX OBJECT IDENTIFIER,
    read-only — "IANA issued Enterprise OID for this Product's Manufacturer";
    `liveStCfgServerName` DisplayString read-only — "Server Name".
  - Status (`telp.1.3` → …1.1.3): `liveSourceName` DisplayString read-only; `liveLossOfSignalState`
    DisplayString read-only; `liveEncoderName` DisplayString read-only; `liveEncoderFailedState`
    DisplayString read-only; `liveDiskSpaceState` DisplayString read-only ("State of the Disk
    Space (Low/Critical/Exhausted)").
  - Events: `liveProdEvents telp.1.10`; `liveEventList telp.1.10.0`;
    - `liveLossOfSignalEv` NOTIFICATION-TYPE OBJECTS {`liveStCfgManufacturer`, `liveStCfgServerName`,
      `liveSourceName`, `liveLossOfSignalState`} — sent when a source changes valid signal → LOS
      and LOS → valid signal (`telp.1.10.0.1`);
    - `liveEncoderFailedEv` OBJECTS {`liveStCfgManufacturer`, `liveStCfgServerName`,
      `liveEncoderName`, `liveEncoderFailedState`} — sent when an encoder fails (`telp.1.10.0.2`);
    - `liveDiskSpaceEv` OBJECTS {`liveStCfgManufacturer`, `liveStCfgServerName`,
      `liveDiskSpaceState`} — sent when disk space gets low (`telp.1.10.0.3`).
  - Conformance: `liveProdStatusGroup` (OBJECT-GROUP OBJECTS {`liveStCfgManufacturer`,
    `liveStCfgServerName`, `liveSourceName`, `liveLossOfSignalState`, `liveDiskSpaceState`});
    `liveProdNotificationGroup` NOTIFICATIONS {`liveLossOfSignalEv`, `liveEncoderFailedEv`,
    `liveDiskSpaceEv`}; `liveCompliance` MODULE-COMPLIANCE MANDATORY-GROUPS both (`telp.1.20.2`).
- Value conventions (README, **[O]**): alert values plain text; Loss of signal state `"true"` =
  signal was lost, `"false"` = signal was gained. Disk space state ∈ "Low"/"Critical"/"Exhausted".
  README names only Loss of Signal as the alert, but the MIB defines all three — implement all
  three notifications.
- LC-SNMP-01: The monitoring agent (in the Live Source/Live services) MUST expose the status
  objects (per-source indexed rows for source name/LOS state/encoder name/encoder failed state/
  disk state) with the OIDs above, answer SNMPv2c GET/GETNEXT/GETBULK (and ideally v3 USM),
  and send the three notifications on state transitions with the listed OBJECTS varbinds.
- LC-SNMP-02: Transition events: LOS both directions; encoder failed on failure; disk space on
  entering Low/Critical/Exhausted thresholds. Transport/community configuration is **[U]**
  (LC-Q-03).

## 12. Administration, users, security (`LC-ADMIN`)

- **Group Portal** web app: create groups, sign in, create/update Live Capture users; role-based
  privileges for array servers (User Guide p.142–146). **Source Manager** login default
  `admin`/`live!`; **Windows** factory account in admin guide `Administrator`/`telestream!1`
  (documented defaults — MUST be changed; product should force change/flag). **[D]**
- System Settings (Source Manager): manual NMOS registration (registry addr/port/API version,
  node port 4212, connection port 3215), external REF for SDI monitoring, system log download,
  version info/help/documents/contact, troubleshooting (p.183–186).
- **Logs & diagnostics** (Admin Guide p.90–94, 124–128): NLog **4.7**; per-process config files
  `Capture-Record.exe.config`, `TapeRecord.exe.config`, `TapeStitch.exe.config`,
  `Capture-Push.exe.config` under `C:\Program Files (x86)\Telestream\Vantage\Components\Capture.<Version>\`;
  `LivePreview.exe.config`, `LiveSource.exe.config` under `C:\Program Files\Telestream\Live Source Server\`;
  Vantage Live Service does not use NLog. Support bundle zip contains `Devices.csv`,
  `EventLog-Application.evtx`, `EventLog-System.evtx`, `export.xml`, `Processes.csv`,
  `LiveRegistry.csv`, `Services.csv`, `SNMPLogs/`, `Stats.txt`, `versions.csv`; `SNMPLogs/` holds
  `SourceService-<date>.log.txt`, `LiveService-<date>.log.txt`, `packagingLog`, `traceLog/`
  (`[<pid>]-LiveSource-<YYYY-MM-DD>-log.txt`, `<SourceName>-LiveSource-<Date>-log.txt`,
  `<Name>-TS-[pid]-ChannelEncode-<Date>-log.txt`, `Slate-LiveSource-…`, `SRT Source-LiveSource-…`).
- Documentation-updates: "Live Capture Web Apps on Windows Workstations" separate web-app update
  procedure; server update per Update Guide.
- LC-ADMIN-01: Implement user/group/role management, authentication on web apps/REST (session or
  token), per-host Source Manager scope, support-bundle generation with the listed filenames
  and NLog-style per-component config files, and NMOS logging level control.
- LC-ADMIN-02: No unauthenticated control endpoints; restrict file-path inputs (output paths)
  to configured stores/UNC roots; validate filename tokens against traversal.

## 13. Installation / update workflow and drivers (`LC-INST`)

From Update Guide `Updating a Lightspeed Live Capture v3.2 to v4.0.1` (3 pp) and Release Notes **[D]**:

- Pre-update: full backup/image; deactivate workflows.
- Phase 1 — uninstall previous: for v3.2/v3.3 uninstall old `Telestream_Live_Capture_*` setup
  (`3.2.0.6205` / `3.3.0.6424`), restart server; uninstall Vantage 8.0 UP3 + `Vantage_8.0.155.276337`,
  reboot, remove remaining patches. For v3.4–v3.7.2 uninstall the matching
  `Telestream_Live_Capture_<ver>` package, restart, uninstall Vantage 8.1 Update Pack 5 and
  `Vantage_8.1`, reboot, remove patches. (v3.2 or earlier → contact Telestream.) Windows Server
  2016 not supported by 4.0.
- Phase 2 — install: unzip delivery bundle; 1) install Vantage 8.2 then
  `Vantage_8_2_UP3_Setup_8.2.296.0.exe`; 2) run `Telestream_Live_Capture_4.0.1.533_Setup`
  (deploys `LiveSource_4.0.1.1436`, `Capture.2026.2.0.533.nupkg`, `Vantage_8.2.817` Web Apps).
- Phase 3 — drivers/firmware: 1) AJA v17.5 driver (`AJA_Drivers.msi`); firmware via
  `ntv2firmwareinstaller -p corvid44.bit | corvid88.bit | c44_12g_8k_mk_tprom.bit`
  (CORVID-44 / -88 / -44-12G), power down ≥ 2 min, verify in VMC Capture Inventory that sources
  populate (firmware step critical; can brick card — user-warning required). 2) Mellanox (if
  applicable): uninstall old Rivermax/NIC/WinMFT; install `MLNX_WinOF2-25_4_50020_All_x64.exe`;
  install `Rivermax_1.70.32-win64.msi`; place `rivermax.lic` in
  `C:\Program Files\Mellanox\Rivermax\lib\`; re-enter adapter network settings; reboot.
  (VC-series require IPMI/KVM; ConnectX-6 LX loses network during update; run as built-in
  Administrator.) 3) NVIDIA driver **573.73** (tested on Server 2019 despite not being listed).
  4) Licensing verification: no additional licence needed for this update.
- LC-INST-01: Installer/uninstaller steps, component set, service registration order (stop
  workflows/services, install, restart) and driver/firmware helpers with the same file-level
  names and command syntax; NEVER auto-run firmware updates without explicit confirmation and
  power-cycle instructions; verify sources populate post-install.
- LC-INST-02: Major upgrade replaces/removes previous Live Capture + Vantage packages; refuse
  to proceed on unsupported OS (Server 2016 documented unsupported).

## 14. Licensing model (`LC-LIC`)

Behavioural description only (Admin Guide p.25–27) **[D]**:
- Every Live Capture system requires a licence: **Live Capture Software license** (software-only
  deployments): enables one capture/recording at a time per licence instance; any number of
  workflows can be active, but recording fails when no seat is available with error text
  `The following license has no seats available,  Feature: Vantage Capture`; GPU-based encoding
  requires NVIDIA GPU; Comprimato JPEG2000 encoding needs an additional licence and GPU system;
  multiple simultaneous captures allowed when licence enables multiple seats; pass-through GPUs
  supported but not required except for Comprimato JPEG2000.
- **Single-server licensing**, **array licensing** (every Vantage server + Capture server in an
  array needs an array licence; examples in guide), optional licences; licence files contain
  policies; multiple licence files per domain fine; policies extracted to Vantage DB via Vantage
  Management Console.
- LC-LIC-01: Implement a licence-policy store (files → DB) with seat counting per capability
  (`Vantage Capture`, optional GPU/JPEG2000/AVC/HEVC etc.), clear "no seats" error, and the same
  product-visible behaviour. Do not copy Telestream licence format/crypto.

## 15. Release-notes delta and known issues (`LC-DELTA`)

4.0.1 changes (Release Notes, May 31 2026) **[D]** — implement as features; known issues listed
as accepted defects to be *avoided* in the reimplementation:
- Features: ProRes XQ for Primary/Tape outputs (CAP-8419); Primary/Secondary **Mimir** outputs in
  Capture action (CAP-9581); HEVC/x265 codecs for MP4 (CAP-9611); MainConcept v16.1 (CAP-9755);
  all input audio for HLS proxy (CAP-9695); VC-105/VC-305 with NVIDIA Blackwell; NVMe RAID on
  new VC systems (CAP-9667); Comprimato SDK 2.8.7 (CAP-9888); Push action manifest compression
  (CAP-9891) + performance/ops improvements (CAP-9853); ABR segments no longer registered in
  Vantage binder/DB (CAP-9858).
- Fixed (summary): DASH/HLS proxy write failures to UNC/local disks (CAP-9813/9935, CAP-9862
  duplicate audio); GPU Blackwell capacity (CAP-9933); Matroska FFV1 SD AR flag (CAP-9444);
  Push action stuck / enum-exception halt / backlog drain / S3 backoff (CAP-9756/9721/9926/9943);
  live capture frame artifacts (CAP-9918); SDI UpdateSDISource 2×Corvid initial format
  (CAP-9381) and extra tracks after reboot (CAP-9782); SRT AFD LOS (CAP-9864), fast start on
  degraded (CAP-9656), audio program flood on LOS (CAP-9680), sync (CAP-9815), Computer Clock
  NDF (CAP-9827); UI ganged recording unready channels (CAP-9609) and custom panel freeze
  (CAP-9612).
- Known issues at release: x265 MP4 captions jumbled (CAP-9821); HLS with ≥2 audio tracks of
  differing config (CAP-9850); DASH variant initial video segment 0 KB (CAP-9964); MXF XDCAM 35
  not identified in MediaInfo (CAP-9963); MXF ProRes XQ+Alpha analysis (CAP-9867); Blackwell TCC
  reduced capacity — use WDDM (CAP-9945); VC-300 loop-through unloops at reboot (CAP-9927);
  Live Source restart after second GOS post-LOS (CAP-9859); Mimir duration/UI throttling
  (CAP-9994/9995); Push issues (CAP-9835/9968/9931/9970); ganged UI refresh after browser
  refresh (CAP-9820); IP source audio preview wrong stream (CAP-9971); SDI single→quad link extra
  audio preview (CAP-9860); read-only action settings drift (CAP-9834); SRT audio track preview
  order (CAP-9709).
- Dynamic-conformance rule: these defects are NOT required behaviour; tests assert the fixed/
  correct behaviour.

## 16. Compatibility deliverables checklist

1. Delivery layout & version matrix (§2) and installer/update workflow (§13).
2. Services/processes/roles (§3), default ports/endpoints (§4), loopback & auth constraints.
3. Source types SDI/TS/RTMP/SRT/NDI/ST2110+NMOS with documented formats/limits/params (§5).
4. Capture action data model, operator workflow, timed recording semantics, gang, triggers
   incl. SCTE-104 DAI rules XML + variable extraction, 16-deep WS queue (§6–7).
5. Outputs: container/codec families, configuration templates, primary/secondary/tertiary,
   proxy HLS/DASH, Mimir naming/params, SRT streaming, S3 Push/Deploy semantics, Open/Closed
   modes (§8).
6. Tape Capture: Tape action, VTR RS-422, clips/EDL/stitch/timecode breaks/burn-in (§9).
7. Live Store/path storage with space rules & atomic finalisation (§10).
8. REST APIs for sources & capture with help endpoints at default ports; Vantage job model;
   NMOS IS-04/IS-05; SNMP MIB objects + 3 notifications with exact OIDs (§11).
9. Admin: users/groups/roles, system settings, NLog config files & support bundle layout (§12).
10. Licence-policy/seat model, release-delta features, and absence of listed regressions (§14–15).

## 17. Substitutable components and external services

Vantage core (Workflow Designer, Management Console, Vantage DB, job/transcode services) is a
separate product family. A reimplementation may provide an equivalent minimal workflow/job
engine or interoperate with a Vantage installation, but the Capture-specific behavior in this
spec is the scope. MainConcept/x264/x265/ProRes/Comprimato/NVIDIA NVENC/FFmpeg class libraries,
AJA/Rivermax/Mellanox/NVIDIA drivers, NDI, NMOS registries, S3 are interchangeable components.
Telestream hostnames in logs/docs are not service dependencies.

## 18. Open questions specific to Capture
LC-Q-01 REST schemas (capture after running original with a Web Service-trigger workflow);
LC-Q-02 ComponentPac/installer internal structure; LC-Q-03 SNMP transport config; plus exact
per-container encoder option sets from the live UI (not in shipped PDFs).

## 19. Addendum — 2026-12-18 RE pass (C10/C11/C12/C13)

- Doc fields regenerated: 333 clean Field-Description rows (295 User + 38 Admin; 75 printed pages) —
  supersedes the earlier 300-row count. capture-catalog 35 rows (6.80 GB).
- Ports: 8089 = Live Stream web app (Admin p172); 8083/8084/8086/8090/15000/18000 reserved — a Web
  Service trigger on those ports fails silently. 8084 = Source Manager WS (Group Portal default WS
  port), 8090 = Source Manager HTTP, 15000 = Live Source REST/help, 17000/19000 = Live Capture REST
  help ports. Default logins: admin/live!, Windows Administrator/telestream!1, Vantage Administrator.
- SNMP: 26 symbols (2 MODULE-IDENTITY, 11 OBJECT-IDENTITY, 7 OBJECT-TYPE, 3 NOTIFICATION-TYPE,
  1 OBJECT-GROUP, 1 NOTIFICATION-GROUP, 1 MODULE-COMPLIANCE); root enterprises 47445 (README header
  10910 is stale); liveDiskSpaceEv telp.1.10.0.3 restored; six MIB symbols in header not defined;
  no transport configuration (community/v3/trap target) exists in package.
- SRT: docs print buffer default 120 MB, 1472-byte packet rule, flow-control example 81920 packets;
  latency/AES key length/flow-control defaults not printed (earlier 120 ms/131072 B/8192 values in
  96 register were guesses and are corrected there).
- Installers carved: Live Capture attached CAB @600,224 (845,557,998 B, 27 payloads); Vantage Web
  Apps @597,184 (206,865,575 B, 4 payloads); 6 inner MSIs admin-extracted (LiveSource 4.0.1.1436,
  VantageLiveService, Vantage Web Apps 8.2.817, GAC deps, TSVersion, IIS URL Rewrite); services
  Telestream Live Source Service + delayed-start Vantage Live Service (8720/8721); IIS web app
  vdir /Vantage; ComponentPac deploy via ComponentPacUtil.exe.
- ComponentPacs: 11 nupkg (first-party, no NuGet dependencies, 2,632 entries, 4,167,519,643 B);
  baseline 8 + updates 3; shared DLLs ReferenceLocator 11/11, NLog 8/11, VantageCorePortable 8/11.

## 20. Addendum 2 — 2026-12-19 Capture API / model schema pass (G1b)

Evidence: `evidence/capture-api-routes.tsv` (323 rows), `capture-dto-fields.tsv` (9,028 rows),
`capture-model-types.tsv` (1,439 rows: 983 classes, 324 enums, 104 interfaces, 28 structs),
summary `capture-api-schemas.md`. Source: the ComponentPac nupkg assemblies (CaptureRecord,
CapturePush, CaptureMediaFramework, MediaFramework, LiveComponentVocabulary, TapeRecord,
VantageCorePortable; ilspycmd + python).

- **No ASP.NET/MVC/Web API/Kestrel/Swagger/HttpListener in any of these assemblies.** The capture
  API surface is three protocols:
  1) **WebSocket JSON command protocol — 68 commands**: `AppWebSocketServer` (Live WS, default
     port 8083) + one per-preview server in `PreviewWriterComponent` (`WS-media`, 10 commands).
     Managers: ConfigurationsManager 12, MachinesManager 20, UsersManager 11, LicensesManager 9,
     PreviewsManager 4, NotificationsManager 2. Envelope `Message` via DataContractJsonSerializer:
     `{command, data, identifier, context}`; `data` is polymorphic `Vocabulary` /
     `ValueWrapper{value}` (38 KnownTypes). `Subscribe*` registers the caller and pushes `Add*`
     notifications; unhandled commands return `Error{Description}`. `Buffer` payloads are sent as
     3 binary frames: Identifier(16 B) + Context(16 B) + data. Auth = only an `Authenticate`
     command (user name/password -> user Guid or Error); no session/token enforcement in managers;
     permissions/roles: view, start, editlive, editusers, apiaccess, adminedit; roles
     administrator..apiuser.
  2) **WCF duplex contracts (246 rows, including net.tcp persistence endpoint)**: capture workers
     ICaptureRecord (31 ops), ITapeRecord (28), ICaptureProgram (15), IPush (9), ITapeStitch (6)
     with callbacks; managers ILiveSource (32), IPersist (30, `net.tcp://<host>/persistence`),
     ISource (29), IChannelProgram (9), IChannelTransmit (7), IPreview (5). Worker impls are
     `Record : IProcessIsolation, ICaptureRecord` etc.
  3) **Outbound HTTP only (9 rows)**: peer Source REST calls on `:15000` (`GET /GetMachines`,
     `/GetPhysicalMachines`; `POST /Clusters/ResetEtcdConfigFile|StopLiveServices|StopEtcdProcess|
     EditConfigFileForExistingCluster`), CAB keyfile, backup playlist, SDP fetch.
- Ports configured in Configuration defaults: Live REST API **18000**, Source REST API **15000**,
  App Server **8089**, Source WebSocket **8084**, Live WebSocket **8083**, RTMP **1935**, etcd
  2379/2380, preview range 1024-65534 (matches C10/C12).
- Wire conventions: dual `[DataContract]/[XmlElement]` vocabulary; camelCase XML attributes
  (`urn:telestream.net:soa:core`); `[XmlEnum]` lower-case/hyphenated enum values; status documents
  namespace `http://Telestream.Vantage.Sdk/2010/07`; state enums
  created/inprocess/failed/succeeded; push states idle/pushing/pushed/failed.
- Open (LC-01): REST servers/route tables for 18000/15000 are not in these assemblies; the
  `WebSocketServer` base (upgrade/TLS/HTTP paths on 8083/8084/8089) is not attached; Source-side
  8084 handlers and the `*-context` Playlists command family are outside this DLL set; WCF hosting
  endpoints are runtime-configured (`.exe.config` only has netNamedPipeBinding tuning).
