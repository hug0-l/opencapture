# 50 — Telestream Live Stream 3.1.7.17 clean-room reimplementation specification (draft 1)

Status: initial specimen recon (MSI table evidence). Confidence tags: **[O]** observed artifact,
**[D]** documented by shipped docs (none unpacked yet), **[I]** inferred, **[U]** unknown.
Requirement IDs `LV-*` map to tests added to `90-conformance-test-plan.md`.
Bundled suite: Live Stream is shipped and reimplemented inside **OpenCapture** together with
Lightspeed Live Capture (`30-*`) and Live Source (`40-*`).

## 1. Identity and inputs

- Product: **Telestream Live Stream v3.1.7.17** [O]
- Package: `LiveStream_3.1.7.17.msi`, 414,806,016 bytes,
  SHA-256 `82feb61fa63d183f889595df3246e40c6482a0f2c836a439095f275ebff99a6d` [O]
  MSI OLE compound with embedded cabinets `cab1.cab` … `cab6.cab` (70/51/69/76/53/95 MB) [O]
- MSI properties [O]: ProductName **Telestream Live Stream v3.1.7.17**; ProductVersion
  **3.1.7.17**; ProductCode `{7B2C99EE-21E4-4FF4-A8F1-C21140634CC6}`; UpgradeCode
  `{BAF1F7C6-1D6F-4934-A592-A59569ECE612}`; Manufacturer Telestream, LLC; ProductLanguage 1033;
  ALLUSERS=1; ARPNOMODIFY=1; WixUI_Mode=Minimal; WixUIRMOption=UseRM; ARPPRODUCTICON=ProductIcon.ico
- 634 File rows, 636 components, 42 directories [O]; tables in `evidence/livestream-msi/`
- Feature: single feature `ProductFeature` "Telestream Live Stream", level 1 [O]
- Upgrade rows: UpgradeCode `{BAF1F7C6-1D6F-4934-A592-A59569ECE612}` — versions below 3.1.7.17
  set `WIX_UPGRADE_DETECTED`; versions above set `WIX_DOWNGRADE_DETECTED` [O]
- Install root: `[ProgramFiles64Folder]\Telestream\Live Stream Server` [O]

## 2. Services and runtime layout

| Component | Artifact (size) | Notes |
|---|---|---|
| Stream service | `LiveService.exe` (8,704 B, v3.1.7.17) + `LiveService.exe.config` (14,054 B) | ServiceInstall `LiveServiceInstall`, name `[LiveServiceName]` = **Telestream Live Stream Service**, description "Hosts Telestream Live Stream Services.", start type 2 (auto), service type 16 (own process), logon `[SERVICE_ACCOUNT]` [O] |
| Stream core | `Live.dll` (452,608 B, v3.1.7.17), `MediaFramework.dll` (1,292,800 B), `VantageCorePortable.dll` (780,800 B, 1.0.7.0), `Telestream.Licensing.dll` (592,896 B) | .NET assemblies; own licence format replaces the vendor licensing assembly [O] |
| Workers | `ChannelProgram.exe.config` (2,231 B), `ChannelEncode.exe.config` (2,214 B), `LivePreview.dll` (27,648 B) + `LivePreview.exe.config` (2,304 B) | per-channel program / encode workers, preview [O/I] |
| Persistence | `Persistence.dll` (83,456 B), `PersistenceEtcd.dll` (339,968 B), etcd-backed | Property `PersistenceServiceName` = **Telestream Live Persistence Service** (shared with Live Source) [O] |
| Transport / cloud SDKs | `Grpc.Core.dll` 2.23.0, `Grpc.Core.Api.dll` 2.23.0, `grpc_csharp_ext.x64.dll` (4,297,200 B), `Google.Protobuf.dll` 3.9.1, `AWSSDK.Core.dll` 3.7.7.0, `AWSSDK.S3.dll` 3.7.7.21 | gRPC + Protobuf control plane; S3 client for push/deploy outputs [O] |
| SNMP | `Telestream-Live-Mib.mib` (14,541 B) | MIB shipped in payload; OID objects to be parsed in next pass [O] |
| Live assets | `Live\documents\`, `Live\images\{icons,socialmedia}\`, `Live\scripts\` | shipped default documents/scripts — recreate or ship none [O] |
| Vantage | `Vantage\` | interop folder [O] |
| Codec / AMA plug-ins | `avx2_plug-ins\` (Avid AMA shims: AS02, AS11, ImageSequencer, MediaCollector, MXF, Q7, QuickTime, REDR3D, WaveAiff, AMAAutodetect, AMASDK-support; `CodecManager`, `CodecToolkit`, `CTExtra`, `QT-Parser`, `QuickTime_OPClient`), `QuickTimeServer\QUICKTIME_OPServer.exe` (1,833,472 B, 1.0.0.1725) | vendor/third-party binaries: replace, never ship [O] |

## 3. Requirements (v1)

- **LV-ID-01**: our product name is OpenCapture Stream; version output reports own version only. [clean-room]
- **LV-PKG-01**: WiX-MSI installer (6 embedded cabinets in the original; ours may differ) with
  per-machine install, single "Stream" feature, no modify UI, silent install/uninstall. [O]
- **LV-PKG-02**: major upgrade / downgrade detection via one UpgradeCode; downgrade refused. [O]
- **LV-SVC-01**: auto-start own-process Windows service ("stream service") plus a shared
  persistence service ("Telestream Live Persistence Service" role) installed by the suite. [O]
- **LV-SVC-02**: per-channel worker processes for program and encode, plus preview worker;
  workers are launched by the service and report state over the control plane. [O/I]
- **LV-IPC-01** (corrected 2026-12-18): the original control plane uses a WebSocket JSON command
  API (8083), REST (18000) and WCF named pipes (`net.pipe://localhost/<guid>`) between service and
  workers; gRPC + Protobuf is used **only** by the embedded etcd client (`127.0.0.1:2379`). [O]
  OpenCapture publishes its own documented control-plane contract (no vendor descriptors).
- **LV-OUT-01**: S3-compatible push/deploy outputs (AWS SDK usage observed) with configurable
  endpoint/credentials; own implementation (no vendor SDK required). [O/I]
- **LV-SNMP-01**: SNMP agent notifies per shipped MIB object semantics; OIDs re-derived from
  `Telestream-Live-Mib.mib` in the next RE pass. [O]
- **LV-LIC-01**: licence states are OpenCapture-owned (demo/expired/licensed); vendor activation
  and licensing assemblies are not used. [clean-room]
- **LV-CODEC-01**: vendor codec/AMA/QuickTime binaries are not reused; codec policy per `95-*`. [clean-room]
- **LV-UNINST-01**: uninstall removes service, program files and owned data (persistence removed
  only by explicit choice). [I]

## 4. Open questions (`LV-Q-*`)

- LV-Q-01 REST/HTTP/gRPC endpoints, ports, protobuf service and message definitions [U]
- LV-Q-02 `LiveService.exe.config` full schema (service endpoints, etcd endpoints, accounts, logging) [U]
- LV-Q-03 etcd keyspace and persistence schema shared with Live Source [U]
- LV-Q-04 channel/program/encode worker job model and CLI arguments [U]
- LV-Q-05 output/destination model (S3 push/deploy, streaming protocols, MIME types) [U]
- LV-Q-06 `Telestream-Live-Mib.mib` object inventory and trap definitions [U]
- LV-Q-07 web UI (if any) and `Live\documents` / `Live\scripts` roles [U]
- LV-Q-08 relationship to Live Source source discovery (same persistence service) and to
  Lightspeed Live Capture (`30-*`) — bundle wiring, shared prereqs [U]

## 5. Evidence map

| Evidence | Contents |
|---|---|
| `evidence/input-hashes.txt` | hash of the MSI |
| `evidence/livestream-msi/livestream-files.tsv` | 634 MSI File rows (name, size, version, language, component) |
| `evidence/livestream-msi/livestream-components.tsv` | 636 components |
| `evidence/livestream-msi/livestream-directories.tsv` | 42 directory rows (install tree) |
| `evidence/livestream-msi/livestream-properties.tsv`, `-features.tsv`, `-services.tsv`, `-service-control.tsv`, `-upgrade.tsv` | product/service/upgrade metadata |

## 6. Addendum — 2026-12-18 RE pass (LV1/LV2/LV3)

Status updates:
- LV-Q-01: ports/endpoints known — 8083 Live WebSocket API (157 commands, frames
  `{command,data,context,identifier}`), 18000 REST/Swagger (79 routes: 47 GET / 32 POST; Azure AD
  JWT + `token` Guid), 15000 Source REST, 8089 AppServer (`/live/`, `/export.xml`, `/support.zip`,
  `/webroot`, `/documents`, `/images/`, `/calendar/`), 8084 Source WS, 1935 RTMP, 2379/2380 etcd,
  163 SNMP (trap default 255.255.255.255:162), dynamic preview ports 1024-65534.
- LV-Q-02: `LiveService.exe.config` NLog targets console/file/SNMP; worker configs traceLog
  paths. Settings mechanism = XML `<Domain>/<Configuration>/<Parameter GUID>` over REST
  GetSystemSettings/ImportSystemSettings or WS GetConfiguration/PutConfiguration; 94 UI
  identifiers + 1,100 Configuration GUIDs captured. Default login admin/live!.
- LV-Q-03: etcd key = `<ContextTypeName><ContextId>...<CollectionTypeName>\0<ItemId>`; values XML;
  password fields encrypted; collections Configurations, Users, Presets, PhysicalMachines,
  Machines, Programs, Encoders, Packages, Channels, Playlists, Scripts, Watchers, Authentications,
  SystemModes; lease claims Machine<id>SourceMachine/LiveMachine ~3 s (TTL 5).
- LV-Q-04: no worker exe ships; `ChannelProgram`/`ChannelEncode`/`LivePreview` are .NET DLLs.
  `TypedProcessIsolationManager` generates `ChannelProgram.exe` etc. at runtime and launches
  with args `<GUID>` or `<GUID> <uniqueAddress>`; parent waits 15 s for WCF NetNamedPipeBinding at
  `net.pipe://localhost/<guid>` (contracts IChannelProgram/IChannelTransmit/IPreview; Live Source
  bridge ILiveSource at net.pipe://localhost/livesource). LiveService.exe supports `-console`.
- LV-Q-05: PackageType = Hls, Dash, Rtmp, Mp4, YouTubeLive, FacebookLive, TransportStream, Cmaf,
  Periscope, RtmpAzure, Mp3; S3 push uses PutObject(BucketName, s3Path+fileName, InputStream) with
  .m3u8/MPD state checks and retries.
- LV-Q-06: closed — livestream-mib-objects.tsv (36 defs: 12 OBJECT-TYPE, 8 traps telp.1.10.0.1-8,
  OID root 47445; MIB embedded in NLog.Targets.Snmp.dll; agent UDP 163).
- LV-Q-07: `Live\` is an Angular SPA (index.html, main.js, runtime, polyfills, styles, fonts,
  hls-preview.html, mpd-preview.html, images/); documents = eula.html, attribution.html, 3 API
  guide PDFs, 2 user guide PDFs; scripts = hls.min.js, dash.all.min.js.
- LV-Q-08: shared persistence with Live Source confirmed (same etcd endpoint, collection names,
  lease key pattern, service name); bundle wiring per 40/50.

## 7. Addendum 2 — 2026-12-19 REST/WS/DTO schema pass (G2)

Evidence: `evidence/livestream-rest-schemas.tsv` (79), `livestream-rest-action-attributes.tsv` (79),
`livestream-dto-fields.tsv` (696 over 195 types), `livestream-dto-members-full.tsv` (704),
`livestream-dto-enums.tsv` (148 enums / 1,017 members), `livestream-ws-command-fields.tsv` (157),
`livestream-config-identifiers.tsv` (1,105), summary `livestream-schemas.md`.

- REST: all 79 routes live in `Telestream.Soa.Live.LiveController` (`Live.dll`); 47 GET / 32 POST;
  69 bindings = 40 `[FromQuery]` + 29 `[FromBody]`; 13 no-param, 3 two-param; all GETs query-only,
  all POSTs body-only; 14 actions `ApiExplorerSettings(IgnoreApi=true)`; only
  `/GetSystemSettings` declares `[Produces("application/xml")]` (returns `Domain`); OperationId =
  action name; `Sources/GetSources` route lacks a leading slash in IL (normalized).
- JSON naming rule: ASP.NET Core MVC 2.2 + Newtonsoft.Json 11 with DefaultContractResolver and
  CamelCaseNamingStrategy (`OverrideSpecifiedNames=false`): explicit `[DataMember(Name="X")]`
  names are preserved verbatim (e.g. `Brief.Identifier`, `ChannelBrief.Machine`,
  `Package.PackageType`), unannotated members are camel-cased. WS uses
  DataContractJsonSerializer (DataMember/CLR names verbatim; 70 public members without
  [DataMember] are omitted on WS but emitted by REST).
- DTOs: 696 rows / 195 types (189 Live.Vocabulary + 6 VantageCorePortable base types Collection,
  Component, Document, Property, Unique, Value); 148 public enum types (115 nested in Configuration),
  1,017 members. PackageType confirmed Hls=1 ... Mp3=11 with lowercase XmlEnum strings.
  Condition/trigger identifiers None/SOM/EOM/LOS/GOS/TimeOfDay/RecurringTimeOfDay/Duration/Scte104
  + GUIDs in the summary. Configuration contributes 1,096 primitive/GUID identifier fields.
- WebSocket: 164 send-sites cover exactly 157 command names; envelope keys `command`, `data`,
  `identifier` (UUID v4), optional `context` (52/164). Data arg distribution: 32 omitted, 4 explicit
  void 0, 65 `CE.Value` (`{"__type":"value:#Telestream.Soa.Live.Vocabulary","value":x}`),
  17 `CE.Brief` (`__type`, `Identifier`, `Name`, `Description`), 46 variable/model objects
  (JS vocabulary constructors cross-checked with server handler casts). 133/157 commands map to
  registered C# handlers in Live.dll/MediaFramework.dll; 24 are source-service commands without a
  handler in this tree.
- Still open: runtime swagger/XML `Domain` schema for GetSystemSettings/ImportSystemSettings,
  token validation details, runtime status/error bodies, JS payloads for the 24 source-service
  forwarding commands.

## 8. Addendum 3 — 2026-12-19 IL config defaults (R-Live)

Evidence: `evidence/livestream-config-defaults.tsv` (512 rows: 370 parameter, 37 selection,
81 template, 10 constant, 14 fallback) + `livestream-config-defaults.md` (from Live.dll /
MediaFramework.dll / VantageCorePortable.dll IL).

- Shared `Configuration.Global` as in the Source addendum: ports 1935/18000/15000/8089/8084/8083,
  RequireApiToken=true (default), disk 90/98 thresholds, paths D:\Stream\Materials\ /
  D:\Stream\Thumbnails\, thumbnail defaults, ShowPresets/AdvancedMode false.
- Registry gates: `EnableSrt=false`, `EnableNdi=false`, `GpuEncode=false` unless `multi_gpu`,
  `EnableVDCP=false`; fallbacks: WS 8083, AppServer 8089, REST 18000, Source WS 8084 (GetMachinePort),
  WS keep-alive 120 s / buffer 4096, named-pipe 10240000, WCF timeout 30 min.
- Constants: DefaultUsername=admin / DefaultPassword=live! (factory default login), MaxThumbnailWidth=250.
- Templates: 11 package templates (RTMP, RTMP Azure, YouTube Live, Facebook Live, Periscope, ATS,
  MP3, MP4, Apple HLS, DASH, CMAF) + program template (1920x1080, deinterlacer Motion Adaptive),
  source menus, encoders, streams, conditions, materials, permissions.
- Live Stream differences vs Source: `Encoder.LegacyAc3` + `Source.NdiSettingsMenu` present;
  `InitialVideoFormat.Init1080P5994` XmlEnum `1080p 59.94`; NvencPreset default `P3 (veryfast)`;
  `Use2022_7HwMode` true; `TimeCodeFreeRun` false; `BufferDuration` max 10 s;
  `CaptureChannelIndex` min 0; IpStreamVideo/AudioSdpFileName required false.
- Opaque: theme/color defaults not in IL; 102 blank params; 24 dynamic runtime param objects skipped;
  3 selections have no default collection; 8 templates set no Name.
