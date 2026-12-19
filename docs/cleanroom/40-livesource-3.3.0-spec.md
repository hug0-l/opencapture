# 40 — Telestream Live Source 3.3.0.813 clean-room reimplementation specification (draft 1)

Status: initial specimen recon (bundle + MSI table evidence). Confidence tags: **[O]** observed
artifact, **[D]** documented by shipped docs (none unpacked yet), **[I]** inferred, **[U]** unknown.
Requirement IDs `LS-*` map to tests added to `90-conformance-test-plan.md`.
Bundled suite: Live Source is shipped and reimplemented inside **OpenCapture** together with
Lightspeed Live Capture (`30-*`) and Live Stream (`50-*`).

## 1. Identity and inputs

- Product: **Telestream Live Source** / "Telestream Live Source Bundle" **3.3.0.813** [O]
- Bundle exe: `LiveSource_3.3.0.813.exe`, 609,763,264 bytes,
  SHA-256 `264f3c34f6108db0fa9f5fcc6f31410fb584632758c5322e6e4931c465a48848` [O]
  PE32 stub, original filename `LiveSource_3.3.0.813.exe`, Company Telestream, LLC.
- Bundle format: **WiX Burn** bundle (BootstrapperApplicationData manifest, `WixStdba`) [O]
  - Bundle Id `{89be4a8d-37ad-40fe-a2c9-b1f5e24ae13e}`; UpgradeCode
    `{034C8338-B672-4720-84CB-05A8FB95546F}`; `Compressed=no`; `PerMachine=yes` [O]
  - Launch conditions: privileged (admin); `VersionNT >= v6.2` or `v6.1 + SP1`; KB2919355 on
    Windows 8.1/Server 2012 R2 [O]
  - UX container CAB at file offset `0x6fc00` (101,043 bytes): `theme.xml` (WiX thmutil),
    `license.rtf`, localization strings, logo PNG, bootstrapper config [O]
  - Attached container CAB at file offset `0x8a560` (609,188,787 bytes, MSZip, 14 payloads) [O]
  - Attached payloads: .NET Framework 4.8 full (`ndp48-x86-x64-allos-enu.exe`, 117,380,440 B),
    VC++ 2008/2010/2012/2013/2015-2019 x86+x64 redistributables, `SourcePathCleaner.exe` (4,608 B),
    `SystemRestarter.exe` (5,120 B), and the inner MSI `LiveSource_3.3.0.813.msi`
    (400,891,904 B; attached-cab member `a1`) [O]
  - Full payload/package tables: `evidence/livesource-bundle-payloads.tsv`,
    `evidence/livesource-bundle-packages.tsv` ([O], derived names/sizes only)

## 2. Inner MSI (product package)

- `LiveSource_3.3.0.813.msi`: OLE compound, 400,891,904 bytes, 634 File rows, 636 components,
  42 directories [O]; tables in `evidence/livesource-msi/`
- MSI properties [O]: ProductName **Telestream Live Source v3.3.0.813**; ProductVersion
  **3.3.0.813**; ProductCode `{720C4257-DEEC-47BF-86E4-5501E7DD8EF5}`; UpgradeCode
  `{61A936DD-5448-4FCF-B0D4-C921647BCD9D}`; Manufacturer Telestream, LLC; ProductLanguage 1033;
  ALLUSERS=1; ARPNOMODIFY=1; WixUI_Mode=Minimal; ARPPRODUCTICON=ProductIcon.ico
- Feature: single feature `ProductFeature` "Telestream Live Source", level 1 [O]
- Upgrade rows: UpgradeCode `{61A936DD-5448-4FCF-B0D4-C921647BCD9D}` — versions below 3.3.0.813
  set `WIX_UPGRADE_DETECTED`; versions above set `WIX_DOWNGRADE_DETECTED` [O]
- Install root: `[ProgramFiles64Folder]\Telestream\Live Source Server` [O]

## 3. Services and runtime layout

| Component | Artifact (size) | Notes |
|---|---|---|
| Source service | `SourceService.exe` (6,656 B, v3.3.0.813) + `SourceService.exe.config` (13,982 B) | ServiceInstall `SourceServiceInstall`, name `[SourceServiceName]` = **Telestream Live Source Service**, description "Provides media sources for Telestream Live Services.", start type 2 (auto), service type 16 (own process), logon `[SERVICE_ACCOUNT]` [O] |
| Source core | `LiveSource.exe.config` (2,503 B), `LivePreview.exe.config` (2,268 B) | .NET logging preferences [O] |
| Persistence | `Persistence.dll` (82,944 B, 3.3.0.813), `PersistenceEtcd.dll` (338,432 B, 3.3.0.813), `etcd.exe` (19,096,064 B), `etcdctl.exe` (15,904,768 B), `etcd.conf.yml` (3,896 B) | Property `PersistenceServiceName` = "Telestream Live Persistence Service" ("Persists data for Telestream Live Services.") — shared with Live Stream [O] |
| Web app root | `wwwroot\` with `documents\`, `images\icons\`, `Systems\html\`, `Systems\images\` | ASP.NET Core 2.2 app assets (Microsoft.AspNetCore.* 2.2, Microsoft.Extensions.* 2.2.0.18315, Newtonsoft.Json 11.0.2, Microsoft.IdentityModel.JsonWebTokens 5.3) [O] |
| QuickTime server | `QuickTimeServer\QuickTime_OPServer.exe` (1,833,472 B, v1.0.0.1725), `AVX2_Plug-ins\`, `doc\` | [O] |
| Codec / AMA plug-ins | `avx2_plug-ins\` (Avid AMA shims: AS02, AS11, ImageSequencer, MediaCollector, MXF, Q7, QuickTime, REDR3D, WaveAiff, AMAAutodetect, AMASDK-support; `CodecManager`, `CodecToolkit`, `CTExtra`, `QT-Parser`, `QuickTime_OPClient`) | third-party/vendor binaries: replace, never ship [O] |

## 4. Requirements (v1)

- **LS-ID-01**: product name for our build is OpenCapture Source; version output reports own
  version only (no Telestream marks). [clean-room]
- **LS-PKG-01**: installer is a WiX Burn-style bundle that carries optional .NET/VC prerequisites
  and one MSI; silent install/uninstall/repair/layout switches behave like the observed bundle
  (`/install`, `/uninstall`, `/repair`, `/layout`, `/quiet`, `/log`). [D on CLI from `WixStdba`]
- **LS-PKG-02**: MSI supports major upgrade via one UpgradeCode; downgrade is refused and
  reported. Per-machine install, no modify UI, single "Source" feature. [O]
- **LS-SVC-01**: Windows service (auto start, own process) exposing the source-manager role;
  service name/account configurable at install time. [O]
- **LS-PERSIST-01**: persistence is a separate service/process backed by an embedded etcd-compatible
  KV store (our own schema; no vendor keys). Config file `etcd.conf.yml` equivalent. [O/I]
- **LS-WEB-01**: web UI served from an own `wwwroot` (documents, images/icons, Systems pages);
  API contract OpenCapture-owned (published OpenAPI), default port documented by us. [I]
- **LS-QT-01**: QuickTime server role replaced by our own media backend; no Apple/QuickTime SDK
  shipped; unsupported legacy formats return a clear error. [clean-room]
- **LS-CODEC-01**: vendor codec/DLL set is not reused; codec policy follows `95-*` (native open
  formats; optional runtime FFmpeg bridge). [clean-room]
- **LS-UNINST-01**: uninstall removes service, program files, and owned data; persistence data
  removed only on explicit choice. [I]

## 5. Open questions (`LS-Q-*`)

- LS-Q-01 REST/HTTP endpoints, ports, and auth of `SourceService` / `LiveSource` web app [U]
- LS-Q-02 etcd keyspace, prefixes, and object schema [U]
- LS-Q-03 `SourceService.exe.config` full schema (logging, ports, etcd endpoints, accounts) [U]
- LS-Q-04 media source model (SDI / TS / RTMP / SRT / NDI / ST 2110) and field lists — only
  "Provides media sources for Telestream Live Services" is known so far [U]
- LS-Q-05 SNMP objects for Live Source (Live Stream carries `Telestream-Live-Mib.mib`; check
  whether Source uses the same MIB) [U]
- LS-Q-06 role of `SourcePathCleaner.exe` and `SystemRestarter.exe` in the bundle [U]
- LS-Q-07 exact `wwwroot` page inventory and localization [U]
- LS-Q-08 shared persistence contract between Live Source and Live Stream (same service name) [U]

## 6. Evidence map

| Evidence | Contents |
|---|---|
| `evidence/input-hashes.txt` | hashes of bundle + extracted inner MSI |
| `evidence/livesource-bundle-payloads.tsv`, `livesource-bundle-packages.tsv` | Burn manifest payloads/packages (names, sizes, IDs) |
| `evidence/livesource-msi/livesource-files.tsv` | 634 MSI File rows (name, size, version, language, component) |
| `evidence/livesource-msi/livesource-components.tsv` | 636 components |
| `evidence/livesource-msi/livesource-directories.tsv` | 42 directory rows (install tree) |
| `evidence/livesource-msi/livesource-properties.tsv`, `-features.tsv`, `-services.tsv`, `-service-control.tsv`, `-upgrade.tsv` | product/service/upgrade metadata |

## 7. Addendum — 2026-12-18 RE pass (LS1/LS2/LS3)

Status updates for section 5 questions:
- LS-Q-01 (REST/WS/ports): Source Manager + Group Portal are WebSocket apps on 8084 (`/api` and
  `/live/Test`, 37/36 wire commands); `Source.dll` hosts a Kestrel REST API on `http://*:15000`
  and fixed `:8090` (23 controller actions, Swagger `/swagger/v1/swagger.json`); preview = fMP4
  over dynamic WS port; HTTP `/sources/download/support.zip` on 8090. Auth in-band via
  `Authenticate` WS command (token stored as `source_manager_authentication_token`).
- LS-Q-02 (etcd keyspace): gRPC etcd v3 on 127.0.0.1:2379; key = `<Type>\0<Guid>` (XML value;
  credential fields AES-encrypted); collections Configuration, User, Preset, PhysicalMachine,
  Machine, Program, Encoder, Package, Channel, Playlist, Script, Watcher, Authentication,
  SystemMode; lease keys `Machine<guid>SourceMachine`, TTL 5 s. See livesource-etcd-keys.tsv.
- LS-Q-03 (configs): all three `.exe.config` are NLog logging only (SNMP target port 162);
  `etcd.conf.yml` = localhost single node, 2379/2380, enable-v2, pprof, no TLS. Service start:
  `etcd.exe --config-file ...` -> `Etcd.Persistence(1,true,"net.telestream.livesource")` ->
  WCF `net.pipe://localhost/livesource` -> Kestrel.
- LS-Q-04 (source model): backend `SourceType` = Unknown, FileLoop, Slate, SDI, TransportStream,
  RTMP, ATSSD, ST2022, ST2110, Memmapped, RTP (UI enum covers 1-5). URI schemes `sdi://corvid44|
  corvid44_12g|corvidhevc|corvid88`, `st2022://connectx-5|konaip`, `st2110://connectx-5|konaip`,
  `srt://`, `ts://`, `rtmp://?streamname=`, `slate://...`; common params id, rs422, isQuadLink,
  isLoopThru, overrideFormatCheck, channels, progressive, freezeOnLOS, is8bit, mode, nic, filter,
  program, resolution, framerate, audio, randommetadata. NDI: absent everywhere. SRT is not a
  SourceType enum member; selected via SRT selection GUIDs. 1,051 Configuration GUIDs captured.
- LS-Q-07 (web localization): no i18n catalog; all UI text hard-coded English; 61 wwwroot files
  (two Angular apps).
- Corrections: no `LiveSource.exe`/`LivePreview.exe` exist (DLLs + orphan .exe.config only);
  installed root has no standalone persistence service in ServiceInstall (registry value
  HKLM\Software\Telestream\Live\Persistence=etcd); NDI removed from any required v1 source list.
- Files: livesource-catalog.tsv, livesource-config-etcd.md, livesource-rest-routes.tsv,
  livesource-etcd-keys.tsv, livesource-web-api.md.

## 8. Addendum 2 — 2026-12-19 REST/WS/DTO schema pass (G3)

Evidence: `livesource-rest-schemas.tsv` (23 methods), `livesource-ws-command-fields.tsv`
(73 wire commands), `livesource-dto-fields.tsv` (1,017 properties / 218 types), summary
`livesource-schemas.md`.

- REST (`Source.dll`): 23 public methods across `SourceController` (20), `DownloadController` (2),
  `SupportController` (1); 21 routable (15 GET / 6 POST); 12 Swagger-visible, 9 IgnoreApi, 2
  [NonAction]; exact CLR signatures/params/bindings/returns/attributes and IL validation/status
  behaviour recovered (NotFound, BadRequest, StatusCode(500...), "Success"/"success"); the 23rd
  method `SetUrlConfigurationValue(YamlMappingNode, string, string)` [NonAction] was previously
  omitted. SourceController returns `ActionResult<T>` directly; only Download returns
  `Task<IActionResult>`.
- WebSocket: all 73 send-sites mapped (Source Manager 37/37, Group Portal 36/36) with payload
  fields, context fields, identifier overrides and response commands/shapes. SM sessions: root
  `/api` (9 commands), per-machine `/api` (2), per-machine source session (26); GP: one
  `ws://<Address>:<Port>/live/Test` per group. Auth/subscription sequences captured (zero-GUID auth
  user, `source_manager_authentication_token`, admin role `c5459bac-e007-4292-8049-0fc0b89ca8cb`,
  5 s GP reconnect loop, entitlement checks). GP variable commands resolved: ActivateLicense /
  ActivateLicenseOffline, EnableRedundancyMode / DisableRedundancyMode.
- DTO/schema: 186 MediaFramework + 30 VantageCorePortable core + 2 persistence aggregates; JSON/wire
  overrides e.g. `Briefs.Items -> "Briefs"`, `ValueWrapper.Value -> "value"`, etcd
  `PhysicalMachines -> "PysicalMachine"` typo; JS casing anomalies (lowercase Selection/Category);
  64/82 JS VocabularyType wire types mapped to property-bearing .NET types. Source config model,
  SourceType 0-10, CardType (14 values), parameter/selection payload assembly rules, key GUIDs from
  the 92-entry Ev.Identifiers catalog documented.
- Gaps: runtime validation of payload schemas; 18 no-member/other-assembly JS types; XML etcd
  item schemas; runtime auth/error envelopes.

## 9. Addendum 3 — 2026-12-19 IL config defaults (R-Live)

Evidence: `evidence/livesource-config-defaults.tsv` (479 rows: 341 parameter, 36 selection, 81
template, 10 constant, 11 fallback) + `livesource-config-defaults.md` (from Source.dll /
MediaFramework.dll / LiveComponentVocabulary.dll IL).

- Shared `Configuration.Global` (identical in Live Source and Live Stream): ports
  `RtmpPortIdentifier`=1935, `RestApiServerPortIdentifier`=18000, `SourceRestApiServerPortIdentifier`=15000,
  `AppServerPortIdentifier`=8089, `SourceWebSocketServerPortIdentifier`=8084,
  `LiveWebSocketServerPortIdentifier`=8083 (1024-65534, required); preview range 1024-65534,
  unrestricted default False; thumbnails generation default False, custom size 128x96 disabled;
  ShowPresets=false, AdvancedMode=false, RequireApiToken=true, EnableChannelRestart=false (10 min),
  Loss-of-Signal notification=false, LogicalMachine=false; thresholds disk 90/98, CPU 95/105,
  GPU 90/98, memory 90/98, source CPU 20/50; paths D:\Stream\Materials\, D:\Stream\Thumbnails\;
  frame interval 100 (1-10000), thumbnail limit 25 (5-250).
- Constants: `DefaultUsername=admin`, `DefaultPassword=live!`, `MaxThumbnailWidth=250`,
  `HeaderIndex=2`, extension arrays. Registry gates: `EnableVDCP=false`,
  `UseExternalReferenceInput=false`.
- Fallbacks in code: Source REST 15000, Source WS 8084, WS keep-alive 120 s / buffer 4096,
  named-pipe 10240000 limits, `ReceiveTimeout=TimeSpan.MaxValue`.
- Source-specific differences vs Live Stream: `KonaIp2022SettingsMenu`/`KonaIp2110SettingsMenu` present;
  no Ac3/DolbyAudioCodec override path (Stream.Ac3 defaults 64 kbps / 48 kHz / stereo);
  `InitialVideoFormat.Init1080P5994` XmlEnum is `1080p 59.54`; NvencPreset default `default`;
  `Use2022_7HwMode` false; `TimeCodeFreeRun` true; `BufferDuration` max 60 s;
  `CaptureChannelIndex` min 1; SDP file name params required true.
- Opaque: Theme/Color defaults are not in IL (come from web assets); 97 blank params; 23 dynamic
  runtime param objects skipped; 3 selections have no default collection.
