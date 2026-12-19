/* OpenCapture console — self-contained dashboard logic (no external dependencies). */
(() => {
  'use strict';

  /* Translation helper backed by ui/i18n.js (window.OcI18n).  English source strings are
   * dictionary keys; unknown strings fall back to the English source. */
  function ocI18n() {
    return typeof window !== 'undefined' && window.OcI18n ? window.OcI18n : null;
  }
  function t(source, vars) {
    const I = ocI18n();
    return I ? I.t(source, vars) : String(source == null ? '' : source);
  }

  const REFRESH_MS = 2000;
  const STATE_ORDER = ['Waiting', 'Queued', 'Recording', 'Pending', 'Complete', 'Failed', 'WaitingForTape'];
  const ELIGIBLE_RECORD = ['Waiting', 'Queued'];
  const APPS = [
    'live-capture', 'tape-capture', 'source-manager', 'group-portal', 'live-stream',
    'system-settings', 'live-stores', 'triggers', 'snmp',
  ];
  const SOURCE_APP_TO_VIEW = {
    'source-manager': 'sources',
    'system-settings': 'settings',
    'live-stores': 'stores',
    'triggers': 'triggers',
  };
  const SOURCE_VIEW_TO_APP = {
    sources: 'source-manager',
    settings: 'system-settings',
    stores: 'live-stores',
    triggers: 'triggers',
  };
  const SOURCE_VIEW_TITLES = {
    sources: 'Source Manager',
    settings: 'System Settings',
    stores: 'Live Stores',
    triggers: 'Triggers',
  };
  const APP_PANELS = {
    'live-capture': 'panel-live-capture',
    'tape-capture': 'panel-tape-capture',
    'group-portal': 'panel-group-portal',
    'live-stream': 'panel-live-stream',
    snmp: 'panel-snmp',
  };

  const state = {
    app: 'live-capture',
    sourceView: 'sources',
    selectionTab: 'channels',
    selectedChannelId: null,
    refreshing: false,
    pendingRefresh: false,
    versionLoaded: false,
    busyAll: false,
    sourcesSignature: null,
    recordDialog: { mode: 'single', busy: false },
    activeGroupKey: 'all',
    channels: [],
    channelGroups: [],
    workflows: [],
    jobs: [],
    tapeWorkflows: [],
    tapeJobs: [],
    tapes: [],
    clips: [],
    tapeRuns: [],
    selectedTapeId: null,
    tapeClipEditingId: null,
    tapeOrderIds: [],
    tapeTimecodeOverride: null,
    tapeCapture: { mode: 'clips', clipIds: [] },
    tapePreview: { frames: 3600 * 30, playing: false, fast: false },
    tapeEditingId: null,
    actionEditor: { id: null, action: 'Capture', tab: 'program' },
    groups: [],
    groupEditingId: null,
    outputTemplates: [],
    outputTemplatesLoading: false,
    otEditingId: null,
    selectedGroupId: null,
    groupDetail: null,
    sourceDefs: [],
    stores: [],
    storeThresholds: null,
    storesEditingName: null,
    storeDetailName: null,
    storeDetail: null,
    storeCleanupResult: null,
    triggers: [],
    triggerDefaults: null,
    triggerLimits: null,
    triggerChannels: [],
    triggerEditingId: null,
    triggerTestId: null,
    triggerTestTrigger: null,
    triggerAuditId: null,
    language: 'en',
    settings: null,
    resourceStatus: null,
    preview: null,
    advancedMode: false,
    confirm: { onConfirm: null },
    channelOptionsDialog: { channelId: null, mode: 'labels' },
    sourceTypes: [],
    srtDefaults: {},
    snmp: null,
  };

  const $ = (id) => document.getElementById(id);

  const els = {
    health: $('health'),
    healthText: $('health-text'),
    version: $('version'),
    appNav: $('app-nav'),

    // Live Capture
    channelsCount: $('channels-count'),
    selectionSummary: $('selection-summary'),
    selectionGroups: $('selection-groups'),
    selectionStatus: $('selection-status'),
    selectionChannels: $('selection-channels'),
    recordAllBtn: $('btn-record-all'),
    stopAllBtn: $('btn-stop-all'),
    channelSort: $('channel-sort'),
    channelFilter: $('channel-filter'),
    channelCardCount: $('channel-card-count'),
    channelCards: $('channel-cards'),
    displayStateChip: $('display-state-chip'),
    channelDisplay: $('channel-display'),
    channelStatusCount: $('channel-status-count'),
    channelStatusBody: $('channel-status-body'),

    channelForm: $('channel-form'),
    chName: $('ch-name'),
    chSource: $('ch-source'),
    chTrigger: $('ch-trigger'),
    chSegment: $('ch-segment'),

    workflowsForm: $('workflow-form'),
    wfFormFields: $('wf-form-fields'),
    wfRawFields: $('wf-raw-fields'),
    wfName: $('wf-name'),
    wfSource: $('wf-source'),
    wfTrigger: $('wf-trigger'),
    wfSegment: $('wf-segment'),
    wfOutputs: $('wf-outputs'),
    wfJson: $('wf-json'),
    workflowsBody: $('workflows-body'),
    workflowsCount: $('workflows-count'),
    jobsBody: $('jobs-body'),
    jobsCount: $('jobs-count'),

    // Record dialog
    recordDialog: $('record-dialog'),
    recordForm: $('record-form'),
    recordDialogSub: $('record-dialog-sub'),
    recordChannels: $('record-channels'),
    recordTimedNote: $('record-timed-note'),
    recordDialogMsg: $('record-dialog-msg'),
    recordCancelX: $('record-cancel-x'),
    recordCancelBtn: $('record-cancel-btn'),
    recordConfirmBtn: $('record-confirm-btn'),
    recordBaseName: $('record-base-name'),
    recordTimed: $('record-timed'),
    recordStart: $('record-start'),
    recordStop: $('record-stop'),
    recordDuration: $('record-duration'),
    recordRecordDuration: $('record-record-duration'),
    recordIgnoreDisc: $('record-ignore-disc'),
    recordPrimaryOutput: $('record-primary-output'),
    recordSecondaryOutput: $('record-secondary-output'),
    recordDisableCue: $('record-disable-cue'),
    recordOutputLocations: $('record-output-locations'),
    groupFilterClear: $('group-filter-clear'),

    // Channel options / confirmation dialogs
    channelOptionsDialog: $('channel-options-dialog'),
    channelOptionsForm: $('channel-options-form'),
    channelOptionsTitle: $('channel-options-title'),
    channelOptionsSub: $('channel-options-sub'),
    channelOptionsBody: $('channel-options-body'),
    channelOptionsMsg: $('channel-options-msg'),
    channelOptionsSave: $('channel-options-save'),
    channelOptionsClose: $('channel-options-close'),
    channelOptionsX: $('channel-options-x'),
    gangMenu: $('gang-menu'),
    btnPreferences: $('btn-preferences'),
    resourceAlert: $('resource-alert'),
    confirmDialog: $('confirm-dialog'),
    confirmForm: $('confirm-form'),
    confirmTitle: $('confirm-dialog-title'),
    confirmText: $('confirm-dialog-text'),
    confirmOkBtn: $('confirm-ok-btn'),
    confirmCancelBtn: $('confirm-cancel-btn'),
    confirmX: $('confirm-x'),

    // Tape Capture
    tapeCount: $('tape-count'),
    tapeForm: $('tape-form'),
    tapeFormTitle: $('tape-form-title'),
    tapeFormMode: $('tape-form-mode'),
    tapeName: $('tape-name'),
    tapeSource: $('tape-source'),
    tapeTrigger: $('tape-trigger'),
    tapeSegment: $('tape-segment'),
    tapeOutputs: $('tape-outputs'),
    tapeSubmit: $('tape-submit'),
    tapeCancelEdit: $('tape-cancel-edit'),
    tapeFormNote: $('tape-form-note'),
    tapeWorkflowsBody: $('tape-workflows-body'),
    tapeWorkflowsCount: $('tape-workflows-count'),
    tapeJobsBody: $('tape-jobs-body'),
    tapeJobsCount: $('tape-jobs-count'),
    // Tape Capture clip log / VTR preview
    tapeNewForm: $('tape-new-form'),
    tapeNewName: $('tape-new-name'),
    tapesBody: $('tapes-body'),
    tapesCount: $('tapes-count'),
    clipLogTape: $('clip-log-tape'),
    clipForm: $('clip-form'),
    clipPanelMode: $('clip-panel-mode'),
    clipName: $('clip-name'),
    clipMarkIn: $('clip-mark-in'),
    clipMarkOut: $('clip-mark-out'),
    clipDuration: $('clip-duration'),
    clipDurationLock: $('clip-duration-lock'),
    clipMetadata: $('clip-metadata'),
    clipLog: $('clip-log-text'),
    clipSaveBtn: $('clip-save-btn'),
    clipResetBtn: $('clip-reset-btn'),
    clipFormNote: $('clip-form-note'),
    clipsBody: $('clips-body'),
    clipsCount: $('clips-count'),
    clipsTapeTitle: $('clips-tape-title'),
    btnClipOrder: $('btn-clip-order'),
    btnCaptureClips: $('btn-capture-clips'),
    btnWholeTape: $('btn-whole-tape'),
    btnEdlExport: $('btn-edl-export'),
    btnEdlImport: $('btn-edl-import'),
    tapeCaptureDialog: $('tape-capture-dialog'),
    tapeCaptureForm: $('tape-capture-form'),
    tapeCaptureTitle: $('tape-capture-title'),
    tapeCaptureSub: $('tape-capture-sub'),
    tapeCaptureNote: $('tape-capture-note'),
    tapeCaptureMsg: $('tape-capture-msg'),
    tapeCaptureX: $('tape-capture-x'),
    tapeCaptureCancel: $('tape-capture-cancel'),
    tapeCaptureSubmit: $('tape-capture-submit'),
    tapeBaseName: $('tape-base-name'),
    tapeClipName: $('tape-clip-name'),
    tapeClipNameField: $('tape-clip-name-field'),
    tapeCaptureWorkflow: $('tape-capture-workflow'),
    tapeOutputLocation: $('tape-output-location'),
    tapePrimaryConfig: $('tape-primary-config'),
    tapeSecondaryConfig: $('tape-secondary-config'),
    tapeDisableSecondary: $('tape-disable-secondary'),
    orderDialog: $('order-dialog'),
    orderForm: $('order-form'),
    orderX: $('order-x'),
    orderCancel: $('order-cancel'),
    orderSave: $('order-save'),
    orderMsg: $('order-msg'),
    orderClipList: $('order-clip-list'),
    orderTcOverride: $('order-tc-override'),
    edlDialog: $('edl-dialog'),
    edlImportForm: $('edl-import-form'),
    edlX: $('edl-x'),
    edlCancel: $('edl-cancel'),
    edlImportSubmit: $('edl-import-submit'),
    edlMsg: $('edl-msg'),
    edlImportText: $('edl-import-text'),
    tapePreviewImg: $('tape-preview-img'),
    tapePreviewDisplay: $('tape-preview-display'),
    tapePreviewSource: $('tape-preview-source'),
    tapeCue: $('tape-cue'),
    tapeTimecode: $('tape-timecode'),
    tapePreviewState: $('tape-preview-state'),
    tapeAudioMeters: $('tape-audio-meters'),
    tapeMediaDetails: $('tape-media-details'),
    vtrShortcuts: $('vtr-shortcuts'),
    indSourceLock: $('ind-source-lock'),
    indTapeIn: $('ind-tape-in'),
    indRemote: $('ind-remote'),
    indRs422: $('ind-rs422'),
    indAlarm: $('ind-alarm'),
    tapeResumePrompt: $('tape-resume-prompt'),
    tapeResumeText: $('tape-resume-text'),
    btnTapeResume: $('btn-tape-resume'),
    btnTapeAdvanceRun: $('btn-tape-advance-run'),
    btnTapeCancelRun: $('btn-tape-cancel-run'),
    tapeMultiTape: $('tape-multi-tape'),
    tapeMultiTapeField: $('tape-multi-tape-field'),
    tapeMultiTapeNote: $('tape-multi-tape-note'),

    // Action editor
    actionEditor: $('action-editor'),
    actionEditorMode: $('action-editor-mode'),
    actionEditorWorkflow: $('action-editor-workflow'),
    actionEditorName: $('action-editor-name'),
    actionEditorAction: $('action-editor-action'),
    actionEditorLoad: $('action-editor-load'),
    actionEditorNew: $('action-editor-new'),
    actionEditorTabs: $('action-editor-tabs'),
    actionEditorSave: $('action-editor-save'),
    actionEditorNote: $('action-editor-note'),
    msgActionEditor: $('msg-action-editor'),
    aeProgramVars: $('ae-program-vars'),
    aeTapeVars: $('ae-tape-vars'),
    aeBurnMedia: $('ae-burn-media'),
    aeBurnOutput: $('ae-burn-output'),
    aeBurnText: $('ae-burn-text'),
    aeBurnRender: $('ae-burn-render'),

    // Output configuration templates
    outputTemplatesPanel: $('output-templates-panel'),
    otForm: $('ot-form'),
    otMode: $('ot-mode'),
    otName: $('ot-name'),
    otContainer: $('ot-container'),
    otVideoCodec: $('ot-video-codec'),
    otVideoBitrate: $('ot-video-bitrate'),
    otResolution: $('ot-resolution'),
    otAudioCodec: $('ot-audio-codec'),
    otAudioBitrate: $('ot-audio-bitrate'),
    otAudioChannels: $('ot-audio-channels'),
    otSave: $('ot-save'),
    otCancel: $('ot-cancel'),
    otNote: $('ot-note'),
    otBody: $('ot-body'),
    otCount: $('ot-count'),
    otLegacyWorkflow: $('ot-legacy-workflow'),
    otLegacyClear: $('ot-legacy-clear'),
    otLegacyImport: $('ot-legacy-import'),
    otLegacyPreview: $('ot-legacy-preview'),
    msgOutputTemplates: $('msg-output-templates'),

    // Group Portal
    groupsCount: $('groups-count'),
    groupListCount: $('group-list-count'),
    groupForm: $('group-form'),
    groupFormTitle: $('group-form-title'),
    groupFormMode: $('group-form-mode'),
    groupName: $('group-name'),
    groupAddress: $('group-address'),
    groupPort: $('group-port'),
    groupProbeMode: $('group-probe-mode'),
    groupProbeInterval: $('group-probe-interval'),
    groupUsers: $('group-users'),
    groupSubmit: $('group-submit'),
    groupCancelEdit: $('group-cancel-edit'),
    groupsBody: $('groups-body'),
    groupsExportBtn: $('groups-export-btn'),
    groupsImportBtn: $('groups-import-btn'),
    msgGroupsIo: $('msg-groups-io'),
    groupDetail: $('group-detail'),
    groupDetailCount: $('group-detail-count'),
    groupImportDialog: $('group-import-dialog'),
    groupImportForm: $('group-import-form'),
    groupImportX: $('group-import-x'),
    groupImportCancel: $('group-import-cancel'),
    groupImportSubmit: $('group-import-submit'),
    groupImportText: $('group-import-text'),
    groupImportReplace: $('group-import-replace'),
    groupImportMsg: $('group-import-msg'),

    // Live Stream / settings
    liveStreamState: $('live-stream-state'),
    liveStreamInfo: $('live-stream-info'),
    liveStreamOpen: $('live-stream-open'),
    streamForm: $('stream-form'),
    liveStreamUrl: $('live-stream-url'),
    settingsForm: $('settings-form'),
    settingsLiveUrl: $('settings-live-url'),
    settingsWarn: $('settings-warn'),
    settingsCritical: $('settings-critical'),
    settingsExpiry: $('settings-expiry'),
    settingsRtmpPort: $('settings-rtmp-port'),
    settingsPreviewMin: $('settings-preview-min'),
    settingsPreviewMax: $('settings-preview-max'),
    settingsAdvancedMode: $('settings-advanced-mode'),
    advancedModeToggle: $('advanced-mode-toggle'),
    portsReference: $('ports-reference'),
    preferencesForm: $('preferences-form'),
    prefConfirmStart: $('pref-confirm-start'),
    prefConfirmStop: $('pref-confirm-stop'),
    prefImmediateStart: $('pref-immediate-start'),
    prefImmediateStop: $('pref-immediate-stop'),
    notificationsForm: $('notifications-form'),
    notifEnabled: $('notif-enabled'),
    notifDrive: $('notif-drive'),
    notifDiskHigh: $('notif-disk-high'),
    notifDiskCrit: $('notif-disk-crit'),
    notifCpuHigh: $('notif-cpu-high'),
    notifCpuCrit: $('notif-cpu-crit'),
    notifGpuGroup: $('notif-gpu-group'),
    notifGpuUtilHigh: $('notif-gpu-util-high'),
    notifGpuUtilCrit: $('notif-gpu-util-crit'),
    notifGpuMemHigh: $('notif-gpu-mem-high'),
    notifGpuMemCrit: $('notif-gpu-mem-crit'),
    notifMemHigh: $('notif-mem-high'),
    notifMemCrit: $('notif-mem-crit'),
    notifNicHigh: $('notif-nic-high'),
    notifNicCrit: $('notif-nic-crit'),
    notifStatus: $('notif-status'),
    notifWarnings: $('notif-warnings'),
    notifDetected: $('notif-detected'),

    // Source definitions / Source Manager
    sourceWorkspaceTitle: $('source-workspace-title'),
    sourcesCount: $('sources-count'),
    srtDefaults: $('srt-defaults'),
    sourcesGrid: $('sources-grid'),
    configureSources: $('configure-sources'),
    sourceDefsCount: $('source-defs-count'),
    sourceDefsBody: $('source-defs-body'),

    // Live Stores
    storeForm: $('store-form'),
    storeFormTitle: $('store-form-title'),
    storeFormMode: $('store-form-mode'),
    storeName: $('store-name'),
    storeLocation: $('store-location'),
    storeAlias: $('store-alias'),
    storeUsed: $('store-used'),
    storeEnabled: $('store-enabled'),
    storeExpiryMode: $('store-expiry-mode'),
    storeExpiryHours: $('store-expiry-hours'),
    storeBatchLimit: $('store-batch-limit'),
    storePurgePolicy: $('store-purge-policy'),
    storeAutoCleanup: $('store-auto-cleanup'),
    storeSubmit: $('store-submit'),
    storeCancelEdit: $('store-cancel-edit'),
    storesBody: $('stores-body'),
    storesCount: $('stores-count'),
    storeDetailTitle: $('store-detail-title'),
    storeDetailChip: $('store-detail-chip'),
    storeDetailBody: $('store-detail-body'),
    storeCleanupWrap: $('store-cleanup-wrap'),
    storeCleanupHistory: $('store-cleanup-history'),
    storeCleanupResult: $('store-cleanup-result'),

    // Triggers
    triggerForm: $('trigger-form'),
    triggerName: $('trigger-name'),
    triggerKind: $('trigger-kind'),
    triggerChannel: $('trigger-channel'),
    triggerEnabled: $('trigger-enabled'),
    triggerConfigDai: $('trigger-config-dai'),
    triggerDaiRules: $('trigger-dai-rules'),
    triggerConfigRecurring: $('trigger-config-recurring'),
    triggerSegmentMinutes: $('trigger-segment-minutes'),
    triggerAutoStart: $('trigger-auto-start'),
    triggerConfigCaldav: $('trigger-config-caldav'),
    triggerCalendarUrl: $('trigger-calendar-url'),
    triggerCaldavDuration: $('trigger-calldav-duration'),
    triggerAllowManualCal: $('trigger-allow-manual-cal'),
    triggerConfigWebservice: $('trigger-config-webservice'),
    triggerPort: $('trigger-port'),
    triggerAllowManualWs: $('trigger-allow-manual-ws'),
    triggerSubmit: $('trigger-submit'),
    triggerCancelEdit: $('trigger-cancel-edit'),
    triggerSummary: $('trigger-summary'),
    triggersBody: $('triggers-body'),
    triggersCount: $('triggers-count'),
    triggerTestPanel: $('trigger-test-panel'),
    triggerTestTitle: $('trigger-test-title'),
    triggerTestChip: $('trigger-test-chip'),
    triggerTestForm: $('trigger-test-form'),
    triggerTestFields: $('trigger-test-fields'),
    triggerTestRun: $('trigger-test-run'),
    triggerTestCancel: $('trigger-test-cancel'),
    triggerTestOutput: $('trigger-test-output'),
    triggerAuditPanel: $('trigger-audit-panel'),
    triggerAuditTitle: $('trigger-audit-title'),
    triggerAuditChip: $('trigger-audit-chip'),
    triggerAuditMetrics: $('trigger-audit-metrics'),
    triggerAuditBody: $('trigger-audit-body'),
    languageSelect: $('language-select'),

    // DAI tools (Triggers view)
    daiForm: $('dai-form'),
    daiRules: $('dai-rules'),
    daiSeg: $('dai-seg'),
    daiEvent: $('dai-event'),
    daiParseBtn: $('dai-parse-btn'),
    daiOutput: $('dai-output'),

    // SNMP
    snmpMeta: $('snmp-meta'),
    snmpScalars: $('snmp-scalars'),
    snmpScalarsCount: $('snmp-scalars-count'),
    snmpNotifications: $('snmp-notifications'),
    snmpNotificationsCount: $('snmp-notifications-count'),
    snmpSourcesHead: $('snmp-sources-head'),
    snmpSourcesBody: $('snmp-sources-body'),
    snmpSourcesCount: $('snmp-sources-count'),
    snmpStatusBody: $('snmp-status-body'),
    snmpStatusCount: $('snmp-status-count'),
    snmpTrapForm: $('snmp-trap-form'),
    snmpTrapKind: $('snmp-trap-kind'),
    snmpTrapServer: $('snmp-trap-server'),
    snmpTrapSubject: $('snmp-trap-subject'),
    snmpTrapState: $('snmp-trap-state'),
    snmpTrapTs: $('snmp-trap-ts'),
    snmpTrapOutput: $('snmp-trap-output'),
  };

  /* ------------------------------------------------------------------ *
   * DOM helpers — data is always written with textContent / text nodes. *
   * ------------------------------------------------------------------ */

  function append(node, children) {
    for (const child of children) {
      if (child === null || child === undefined || child === false) continue;
      if (Array.isArray(child)) append(node, child);
      else if (child instanceof Node) node.appendChild(child);
      else node.appendChild(document.createTextNode(String(child)));
    }
  }

  function h(tag, attrs, ...children) {
    const node = document.createElement(tag);
    if (attrs) {
      for (const [key, value] of Object.entries(attrs)) {
        if (value === null || value === undefined || value === false) continue;
        if (key === 'class') node.className = value;
        else if (key === 'text') node.textContent = String(value);
        else if (key === 'dataset') Object.assign(node.dataset, value);
        else if (key === 'on') {
          for (const [eventName, handler] of Object.entries(value)) node.addEventListener(eventName, handler);
        } else if (value === true) node.setAttribute(key, '');
        else node.setAttribute(key, String(value));
      }
    }
    append(node, children);
    return node;
  }

  function emptyRow(colspan, text) {
    return h('tr', { class: 'empty' }, h('td', { colspan: String(colspan), text }));
  }

  function badge(stateName) {
    const name = stateName ? String(stateName) : 'Unknown';
    return h('span', { class: 'badge state-' + name.toLowerCase(), text: name });
  }

  function plural(count, word) {
    return count + ' ' + word + (count === 1 ? '' : 's');
  }

  function fmtValue(value) {
    if (value === null || value === undefined) return '—';
    if (typeof value === 'string') return value === '' ? '""' : value;
    if (typeof value === 'number') return Number.isInteger(value) ? value.toLocaleString('en-US') : String(value);
    if (typeof value === 'object') return JSON.stringify(value);
    return String(value);
  }

  function fillKv(container, obj, emptyText) {
    container.replaceChildren();
    const entries = obj && typeof obj === 'object' ? Object.entries(obj) : [];
    if (entries.length === 0) {
      container.appendChild(h('dt', { text: '—' }));
      container.appendChild(h('dd', { class: 'muted', text: emptyText || 'No data' }));
      return;
    }
    for (const [key, value] of entries) {
      container.appendChild(h('dt', { text: key }));
      container.appendChild(h('dd', { text: fmtValue(value) }));
    }
  }

  function closestFromEvent(ev, selector) {
    const target = ev.target instanceof Element ? ev.target : ev.target && ev.target.parentElement;
    return target ? target.closest(selector) : null;
  }

  /* ------------------------- alerts & health ------------------------- */

  function setAlert(id, text, kind) {
    const el = $(id);
    if (!el) return;
    el.classList.remove('ok', 'error');
    el.classList.add(kind === 'ok' ? 'ok' : 'error');
    el.replaceChildren(document.createTextNode(text));
    el.appendChild(h('button', {
      class: 'dismiss',
      type: 'button',
      'aria-label': 'Dismiss message',
      title: 'Dismiss',
      on: { click: () => hideAlert(id) },
    }, '×'));
    el.hidden = false;
  }

  function hideAlert(id) {
    const el = $(id);
    if (!el) return;
    el.hidden = true;
    el.replaceChildren();
  }

  function setHealth(ok, text) {
    els.health.classList.toggle('ok', ok);
    els.health.classList.toggle('bad', !ok);
    els.health.setAttribute('aria-label', 'API health: ' + text);
    els.healthText.textContent = text;
  }

  /* ------------------------------ API ------------------------------- */

  async function api(method, path, body) {
    const opts = { method, headers: {} };
    if (body !== undefined) {
      opts.headers['Content-Type'] = 'application/json';
      opts.body = typeof body === 'string' ? body : JSON.stringify(body);
    }
    let res;
    try {
      res = await fetch(path, opts);
    } catch (err) {
      throw new Error('network error: ' + err.message);
    }
    let data = null;
    const text = await res.text();
    if (text) {
      try { data = JSON.parse(text); } catch (_) { data = null; }
    }
    if (!res.ok) {
      const msg = data && typeof data.error === 'string' ? data.error : 'HTTP ' + res.status;
      const err = new Error(msg);
      err.status = res.status;
      throw err;
    }
    return data;
  }

  async function refreshHealth() {
    try {
      const health = await api('GET', '/health');
      const ok = !!health && health.status === 'ok';
      setHealth(ok, ok ? 'API healthy' : 'API degraded');
    } catch (_) {
      setHealth(false, 'API unreachable');
    }
    if (!state.versionLoaded) {
      try {
        const info = await api('GET', '/api/version');
        els.version.textContent = 'v' + (info.version || '?');
        els.version.title = (info.name || 'opencapture') + ' ' + (info.version || '');
        state.versionLoaded = true;
      } catch (_) { /* health indicator already reports reachability */ }
    }
  }

  /* ---------------------- Live Capture: channels -------------------- */

  function findChannel(id) {
    return state.channels.find((c) => c.id === id) || null;
  }

  /** Documented Current State wording derived from the API channel state + trigger. */
  function stateWord(c) {
    if (c.state === 'WaitingForTape') return 'Waiting for Tape';
    if (c.state === 'Waiting') {
      if (c.trigger === 'WebService') return 'Listening...';
      if (c.trigger === 'CalDav') return 'Awaiting...';
      return 'Ready';
    }
    return c.state;
  }

  /**
   * Program / Encode / Preview pipeline chips:
   *  - Program: the channel has an input source attached.
   *  - Encode:  the pipeline is engaged (Recording, Pending or Complete).
   *  - Preview: this channel is the one shown in Channel Display and Information.
   */
  function channelChips(c, selected) {
    const programOn = Boolean(c.source);
    const encodeOn = ['Recording', 'Pending', 'Complete'].includes(c.state);
    const rows = [
      ['program', 'Program', programOn, 'Program: ' + (programOn ? 'source ' + c.source : 'no source attached')],
      ['encode', 'Encode', encodeOn, 'Encode: ' + (encodeOn ? 'engaged (' + c.state + ')' : 'idle (' + c.state + ')')],
      ['preview', 'Preview', selected, 'Preview: ' + (selected ? 'shown in Channel Display and Information' : 'select this card to show it in Channel Display and Information')],
    ];
    return rows.map(([cls, label, on, title]) => h('span', {
      class: 'pipe-chip ' + cls,
      dataset: { on: on ? 'true' : 'false' },
      title,
    }, label));
  }

  function matchesFilter(name, pattern) {
    const q = String(pattern || '').trim().toLowerCase();
    if (!q) return true;
    const haystack = String(name || '').toLowerCase();
    if (!q.includes('*')) return haystack.includes(q);
    const escaped = q.split('*').map((part) => part.replace(/[.+?^${}()|[\]\\]/g, '\\$&')).join('.*');
    return new RegExp('^' + escaped + '$').test(haystack);
  }

  function activeGroup() {
    return state.channelGroups.find((g) => g.key === state.activeGroupKey) || null;
  }

  function visibleChannels() {
    const pattern = els.channelFilter.value;
    const sort = els.channelSort.value;
    const group = activeGroup();
    const inGroup = group && group.kind !== 'all' ? new Set(group.channel_ids || []) : null;
    const comparators = {
      name: (a, b) => a.name.localeCompare(b.name),
      source: (a, b) => a.source.localeCompare(b.source) || a.name.localeCompare(b.name),
      trigger: (a, b) => String(a.trigger).localeCompare(String(b.trigger)) || a.name.localeCompare(b.name),
    };
    return state.channels
      .filter((c) => (inGroup ? inGroup.has(c.id) : true))
      .filter((c) => matchesFilter(c.name, pattern))
      .sort(comparators[sort] || comparators.name);
  }

  const TIMECODE_SOURCE_OPTIONS = ['Source', 'Computer Clock', 'None', 'Analog LTC', 'RS422'];
  const ROLE_OPTIONS = ['Administrator', 'Operator', 'Scheduler', 'Monitor'];

  function pref() {
    const p = state.settings && state.settings.preferences ? state.settings.preferences : {};
    return {
      confirm_before_start: p.confirm_before_start === true,
      confirm_before_stop: p.confirm_before_stop === true,
      immediate_ganged_start: p.immediate_ganged_start !== false,
      immediate_ganged_stop: p.immediate_ganged_stop !== false,
    };
  }

  function fmtPercent(value) {
    if (value === null || value === undefined || Number.isNaN(Number(value))) return 'not available';
    return (Math.round(Number(value) * 10) / 10) + '%';
  }

  /** Visual audio meters (up to 8 stereo pairs) built from preview payload levels. */
  function renderAudioMeters(container, levels, activePair, muted) {
    if (!container) return;
    const list = Array.isArray(levels) && levels.length ? levels : [];
    const rows = [];
    for (let pair = 1; pair <= 8; pair += 1) {
      const lv = list.find((l) => Number(l.pair) === pair) || { left: 0, right: 0, peak: 0 };
      const active = activePair === pair;
      const fill = (val) => h('div', { class: 'meter-track' },
        h('div', { class: 'meter-fill' + (muted ? ' muted' : ''), style: 'width:' + Math.max(0, Math.min(100, Number(val) || 0)) + '%' }));
      rows.push(h('div', { class: 'meter-pair' + (active ? ' active' : ''), dataset: { pair: String(pair) } },
        h('span', { class: 'meter-label', text: active ? '▶ P' + pair : 'P' + pair }),
        fill(lv.left),
        fill(lv.right)));
    }
    container.replaceChildren(...rows);
  }

  function slateUrl(c) {
    return '/api/channels/' + encodeURIComponent(c.id) + '/slate.svg?v=' + encodeURIComponent(c.state) + '-' + encodeURIComponent(c.source);
  }

  function channelIsGangEligible(c) {
    if (typeof c.gang_eligible === 'boolean') return c.gang_eligible;
    return c.trigger !== 'DAI' && c.trigger !== 'CalDav';
  }

  function renderChannelCard(c) {
    const selected = c.id === state.selectedChannelId;
    const actions = [['record', 'Record'], ['stop', 'Stop'], ['complete', 'Complete'], ['reset', 'Reset']];
    const eligible = channelIsGangEligible(c);
    const tcSource = TIMECODE_SOURCE_OPTIONS.includes(c.timecode_source) ? c.timecode_source : 'Source';
    const is2110 = /2110/i.test(String(c.source || ''));
    const queued = Number(c.queued_jobs || 0);
    const failed = Number(c.failed_jobs || 0);
    const thumb = h('div', { class: 'channel-thumb' },
      h('img', {
        src: slateUrl(c),
        width: '640',
        height: '360',
        alt: 'Preview thumbnail for ' + c.name + ' — state ' + c.state + ', source ' + c.source,
        loading: 'lazy',
        decoding: 'async',
      }),
      h('span', { class: 'thumb-tc', title: 'Timecode · ' + tcSource, text: c.timecode || '--:--:--:--' }),
      h('span', { class: 'thumb-state', text: stateWord(c) }));

    const tcSelect = h('select', {
      class: 'tc-source',
      dataset: { tcSource: String(c.id) },
      'aria-label': 'Timecode Source for ' + c.name,
      title: 'Timecode Source: ' + tcSource,
    }, TIMECODE_SOURCE_OPTIONS.map((src) => h('option', { value: src, selected: src === tcSource }, src)));

    const gangToggle = eligible
      ? h('label', { class: 'gang-toggle', title: 'Gang Recording (yellow = on)' },
        h('input', { type: 'checkbox', dataset: { gang: String(c.id) }, checked: Boolean(c.gang) }),
        h('span', { text: 'Gang Recording' }))
      : h('span', { class: 'muted gang-unavailable', title: 'Gang Recording is available for Manual, Recurring Segment and Web Service channels', text: 'Gang unavailable' });

    const st2110 = is2110
      ? h('span', { class: 'st2110-badges', title: 'ST 2110 primary/secondary status' },
        h('span', null, h('span', { class: 'st-dot ' + (c.state === 'Failed' ? 'failure' : 'live') }), 'ST 2110 Primary'),
        h('span', null, h('span', { class: 'st-dot ' + (c.state === 'Failed' ? 'failure' : 'live') }), 'Secondary'))
      : null;

    const optionMenu = h('details', { class: 'menu card-menu' },
      h('summary', { class: 'btn sm ghost', role: 'button', 'aria-haspopup': 'true' }, 'Channel Options'),
      h('div', { class: 'menu-pop', role: 'menu', 'aria-label': 'Channel Options for ' + c.name },
        h('button', { class: 'menu-item', type: 'button', role: 'menuitem', dataset: { openOption: 'labels', id: String(c.id) } }, 'Labels'),
        h('button', { class: 'menu-item', type: 'button', role: 'menuitem', dataset: { openOption: 'variables', id: String(c.id) } }, 'Variables'),
        h('button', { class: 'menu-item', type: 'button', role: 'menuitem', dataset: { openOption: 'recordings', id: String(c.id) } }, 'Recordings')));

    return h('article', {
      class: 'channel-card' + (selected ? ' selected' : ''),
      dataset: { id: String(c.id) },
      'aria-label': c.name + ' — ' + c.state,
    },
      h('header', { class: 'channel-card-head' },
        h('button', {
          class: 'card-title',
          type: 'button',
          dataset: { select: String(c.id) },
          title: 'Show ' + c.name + ' in Channel Display and Information',
        }, c.name),
        badge(c.state)),
      thumb,
      h('div', { class: 'channel-card-meta' },
        h('span', { class: 'mono', text: '#' + c.id }),
        h('span', { class: 'tag', text: c.trigger }),
        h('span', { class: 'card-source', text: c.source }),
        c.trigger === 'RecurringSegment' ? h('span', { class: 'card-seg mono', text: c.segment_minutes + ' min' }) : null),
      h('div', { class: 'card-state-line' },
        h('span', { class: 'strong', text: 'Current State: ' }), badge(c.state),
        stateWord(c) !== c.state ? h('span', { class: 'state-word', text: stateWord(c) }) : null,
        st2110),
      h('div', { class: 'pipeline-chips', role: 'group', 'aria-label': 'Pipeline stages' }, channelChips(c, selected)),
      h('div', { class: 'card-controls' },
        gangToggle,
        h('label', { class: 'inline-field' }, 'Timecode Source', tcSelect)),
      h('div', { class: 'card-job-counts' },
        h('button', {
          class: 'job-count queued', type: 'button', dataset: { openRecordings: String(c.id) },
          disabled: queued === 0, title: 'Queued jobs for ' + c.name + ' — open Recordings',
        }, queued + ' queued'),
        h('button', {
          class: 'job-count failed', type: 'button', dataset: { openRecordings: String(c.id) },
          disabled: failed === 0, title: 'Failed jobs for ' + c.name + ' — open Recordings',
        }, failed + ' failed')),
      h('div', { class: 'card-actions row-actions' },
        actions.map(([action, label]) => h('button', {
          class: 'btn sm action-' + action,
          type: 'button',
          dataset: { action, id: String(c.id) },
          title: label + ' channel #' + c.id,
        }, label)),
        h('button', {
          class: 'btn sm ghost', type: 'button', dataset: { action: 'record-options', id: String(c.id) },
          title: 'Record Options for channel #' + c.id,
        }, 'Record Options'),
        optionMenu));
  }

  function renderSelection() {
    const channels = state.channels;

    // Channel Groups: derived server-side from the live channels (All Channels,
    // per trigger kind and per source name). Clicking a group filters Channel Previews.
    const groups = state.channelGroups.length
      ? state.channelGroups
      : [{ key: 'all', name: 'All Channels', kind: 'all', count: channels.length, channel_ids: channels.map((c) => c.id) }];
    els.selectionGroups.replaceChildren(...groups.map((g) => {
      const on = g.key === state.activeGroupKey;
      const kindLabel = g.kind === 'all' ? 'all' : g.kind;
      return h('button', {
        class: 'sel-item' + (on ? ' active' : ''),
        type: 'button',
        dataset: { group: g.key },
        'aria-pressed': on ? 'true' : 'false',
        title: g.kind === 'all'
          ? 'All channels on this host'
          : (g.kind === 'trigger' ? 'Channels with trigger ' + g.name : 'Channels bound to source ' + g.name),
      },
        h('span', { class: 'name' },
          h('span', { text: g.name }),
          h('span', { class: 'group-kind', text: ' · ' + kindLabel })),
        h('span', { class: 'sel-count', text: String(g.count) }));
    }));

    // Status counts
    const counts = new Map(STATE_ORDER.map((name) => [name, 0]));
    for (const c of channels) counts.set(c.state, (counts.get(c.state) || 0) + 1);
    els.selectionStatus.replaceChildren(...STATE_ORDER.map((name) => h('div', { class: 'sel-item static' },
      badge(name),
      h('span', { class: 'sel-count', text: String(counts.get(name) || 0) }))));

    // Channels list
    if (channels.length === 0) {
      els.selectionChannels.replaceChildren(h('p', { class: 'sel-empty', text: 'No channels yet.' }));
      return;
    }
    els.selectionChannels.replaceChildren(...channels.map((c) => h('button', {
      class: 'sel-item' + (c.id === state.selectedChannelId ? ' active' : ''),
      type: 'button',
      dataset: { select: String(c.id) },
      'aria-pressed': c.id === state.selectedChannelId ? 'true' : 'false',
      title: 'Select ' + c.name,
    }, h('span', { class: 'name', text: c.name }), badge(c.state))));
  }

  function outputFor(channel, index) {
    const wf = state.workflows.find((w) => w.name === channel.name);
    if (!wf || !Array.isArray(wf.outputs) || !wf.outputs[index]) return null;
    return wf.outputs[index];
  }

  function outputBlock(label, output) {
    return h('div', { class: 'output-block' },
      h('span', { class: 'ob-label', text: label }),
      output
        ? h('span', { class: 'ob-value' }, h('span', { class: 'tag kind', text: output.kind }), ' ', output.name + ' ' + (output.template || ''))
        : h('span', { class: 'ob-value ob-empty', text: 'Not configured' }));
  }

  function renderChannelDisplay() {
    const c = findChannel(state.selectedChannelId);
    els.channelDisplay.replaceChildren();
    if (!c) {
      els.displayStateChip.textContent = '—';
      els.channelDisplay.appendChild(h('p', { class: 'muted', text: 'No channel selected. Create a channel under Workflows & Jobs to see it here.' }));
      return;
    }
    const p = state.preview && state.preview.channel_id === c.id ? state.preview : null;
    const word = p ? p.state_word : stateWord(c);
    els.displayStateChip.textContent = c.state;
    const primary = outputFor(c, 0);
    const secondary = outputFor(c, 1);

    // Preview Display: generated SVG slate from GET /api/channels/{id}/slate.svg
    // (versioned by state so a state change swaps the artwork on refresh).
    const slateSrc = '/api/channels/' + encodeURIComponent(c.id) + '/slate.svg?v=' + encodeURIComponent(c.state) + '-' + encodeURIComponent(c.source);
    const display = h('div', { class: 'preview-display has-slate' },
      h('img', {
        class: 'slate-img',
        src: slateSrc,
        width: '640',
        height: '360',
        alt: 'Preview slate for ' + c.name + ' — state ' + c.state + ', source ' + c.source + ', trigger ' + c.trigger,
        loading: 'eager',
        decoding: 'async',
      }),
      h('span', { class: 'pd-state', text: 'Preview · ' + word + (p && p.preview && p.preview.live ? ' · Live worker' : '') }),
      h('span', { class: 'pd-note', text: p ? ('Timecode ' + p.timecode + ' · ' + p.timecode_source) : '/api/channels/' + c.id + '/slate.svg' }));

    const banner = h('div', { class: 'preview-banner', role: 'group', 'aria-label': 'Preview Banner' },
      h('strong', { text: c.name }),
      badge(c.state),
      h('span', { class: 'state-word', text: word }),
      h('span', { class: 'muted', text: 'OpenCapture domain · Source ' + c.source }),
      h('span', { class: 'muted', text: 'Timecode ' + (p ? p.timecode : '—') + ' (' + (p ? p.timecode_source : (c.timecode_source || 'Source')) + ')' }));

    let outputBlocks;
    if (p && p.outputs) {
      const outItems = [];
      const addOut = (label, o) => {
        outItems.push(h('div', { class: 'output-block' },
          h('span', { class: 'ob-label', text: label }),
          o && o.configured
            ? h('span', { class: 'ob-value' }, h('span', { class: 'tag kind', text: o.kind || 'Output' }), ' ', o.text,
              o.config_name ? ' · ' + o.config_name : '')
            : h('span', { class: 'ob-value ob-empty', text: 'Not configured' })));
      };
      addOut('Primary Output', p.outputs.primary);
      addOut('Secondary Output', p.outputs.secondary);
      addOut('Tertiary Output', p.outputs.tertiary);
      outputBlocks = h('div', { class: 'output-blocks' }, outItems);
    } else {
      outputBlocks = h('div', { class: 'output-blocks' }, outputBlock('Primary Output', primary), outputBlock('Secondary Output', secondary));
    }

    const audio = p && p.audio ? p.audio : { pairs: 8, active_pair: 1, muted: false, levels: [], sample_rate: 48000, channels: 16, codec: 'mp2' };
    const activePair = Number(audio.active_pair) || 1;
    const muted = Boolean(audio.muted);
    const meters = h('div', { class: 'audio-meters' });
    renderAudioMeters(meters, audio.levels, activePair, muted);
    const pairSelect = h('select', { 'aria-label': 'Active audio pair', title: 'One pair is audible at a time', on: { change: (ev) => patchChannelOptions(c.id, { audio_pair: Number(ev.target.value) }, 'Audio pair ' + ev.target.value + ' selected.') } },
      Array.from({ length: 8 }, (_, i) => h('option', { value: String(i + 1), selected: i + 1 === activePair }, 'Pair ' + (i + 1))));
    const muteBtn = h('button', {
      class: 'btn sm', type: 'button', 'aria-pressed': muted ? 'true' : 'false',
      title: 'Toggle audio output for this channel',
      on: { click: () => patchChannelOptions(c.id, { audio_muted: !muted }, muted ? 'Audio unmuted.' : 'Audio muted.') },
    }, muted ? 'Unmute Audio' : 'Mute Audio');
    const audioPanel = h('div', { class: 'audio-panel', role: 'group', 'aria-label': 'Audio Meters and Controls' },
      h('div', { class: 'audio-panel-head' },
        h('strong', { text: 'Audio Meters and Controls (up to 8 pairs, one pair audible at a time)' }),
        h('span', { class: 'row-actions' },
          h('span', { class: 'chip audio-source-chip', title: audio.media_path || 'State-derived levels (no readable media file)', text: 'Audio source: ' + (audio.source || 'generated') }),
          pairSelect, muteBtn)),
      meters);

    const v = p && p.video ? p.video : null;
    const a = p && p.audio ? p.audio : null;
    const videoAudioDetails = h('dl', { class: 'kv detail-list' },
      h('dt', { text: 'Video Details' }), h('dd', { text: v ? (v.resolution + ' · ' + v.frame_rate + ' fps · ' + v.bit_depth + '-bit · ' + v.codec + ' · captions ' + v.captions) : '—' }),
      h('dt', { text: 'Audio Details' }), h('dd', { text: a ? (a.channels + ' channels · ' + a.sample_rate + ' Hz · ' + a.codec + ' · ' + a.pairs + ' pairs') : '—' }),
      h('dt', { text: 'Timecode' }), h('dd', { class: 'mono', text: p ? p.timecode : '—' }),
      h('dt', { text: 'Source File Selections' }), h('dd', null,
        p && Array.isArray(p.source_files) && p.source_files.length
          ? h('div', { class: 'tag-list' }, p.source_files.map((sf) => h('span', { class: 'tag', title: sf.value, text: sf.name + ' = ' + sf.value })))
          : h('span', { class: 'muted', text: 'None' })),
      h('dt', { text: 'Labels' }), h('dd', null,
        p && p.labels && Object.keys(p.labels).length
          ? h('div', { class: 'tag-list' }, Object.entries(p.labels).map(([k, val]) => h('span', { class: 'tag', title: k + ' = ' + val, text: k + ': ' + val })))
          : h('span', { class: 'muted', text: 'None' })));

    const details = h('dl', { class: 'kv detail-list' },
      h('dt', { text: 'Workflow Name' }), h('dd', { text: c.name }),
      h('dt', { text: 'Channel' }), h('dd', { text: '#' + c.id }),
      h('dt', { text: 'Source' }), h('dd', { text: c.source }),
      h('dt', { text: 'Trigger Type' }), h('dd', { text: c.trigger }),
      h('dt', { text: 'Current State' }), h('dd', null, badge(c.state), word !== c.state ? h('span', { class: 'state-word', text: ' ' + word }) : null),
      h('dt', { text: 'Segment Duration' }), h('dd', { text: c.trigger === 'RecurringSegment' ? c.segment_minutes + ' min' : '—' }),
      h('dt', { text: 'Queued / Failed Jobs' }), h('dd', { text: (Number(c.queued_jobs || 0)) + ' queued · ' + (Number(c.failed_jobs || 0)) + ' failed' }));

    append(els.channelDisplay, [banner, display, outputBlocks, audioPanel, details, videoAudioDetails]);
  }

  /** GET /api/channels/{id}/preview for the selected channel. */
  async function loadPreview() {
    const c = findChannel(state.selectedChannelId);
    if (!c) {
      state.preview = null;
      return;
    }
    try {
      const data = await api('GET', '/api/channels/' + encodeURIComponent(c.id) + '/preview');
      if (state.selectedChannelId === c.id) state.preview = data;
    } catch (_) {
      if (state.selectedChannelId === c.id) state.preview = null;
    }
  }

  /** PUT /api/channels/{id}/options with a partial patch, then refresh channel + preview. */
  async function patchChannelOptions(id, patch, okText) {
    try {
      const res = await api('PUT', '/api/channels/' + encodeURIComponent(id) + '/options', patch);
      if (res && res.channel) {
        const idx = state.channels.findIndex((c) => c.id === id);
        if (idx >= 0) state.channels[idx] = res.channel;
      }
      if (okText) setAlert('msg-channels', okText, 'ok');
    } catch (err) {
      setAlert('msg-channels', 'Channel #' + id + ' options failed — ' + err.message, 'error');
    }
    await loadPreview();
    renderChannels();
  }

  function renderStatusPanel() {
    els.channelStatusCount.textContent = plural(state.channels.length, 'row');
    if (state.channels.length === 0) {
      els.channelStatusBody.replaceChildren(emptyRow(3, 'No channels yet.'));
      return;
    }
    els.channelStatusBody.replaceChildren(...state.channels.map((c) => h('tr', { class: c.id === state.selectedChannelId ? 'selected-row' : null },
      h('td', null, h('button', {
        class: 'link-btn',
        type: 'button',
        dataset: { select: String(c.id) },
        title: 'Select ' + c.name,
      }, h('span', { class: 'strong', text: c.name }), h('span', { class: 'status-sub mono', text: ' #' + c.id + ' · ' + c.source }))),
      h('td', null, h('span', { class: 'tag', text: c.trigger })),
      h('td', null, badge(c.state)))));
  }

  function renderChannels() {
    const channels = state.channels;
    if (!channels.some((c) => c.id === state.selectedChannelId)) {
      state.selectedChannelId = channels.length ? channels[0].id : null;
      state.preview = null;
    }
    if (state.preview && state.preview.channel_id !== state.selectedChannelId) state.preview = null;

    els.channelsCount.textContent = plural(channels.length, 'channel');
    els.selectionSummary.textContent = plural(channels.length, 'channel');

    const group = activeGroup();
    const groupOn = Boolean(group && group.kind !== 'all');
    els.groupFilterClear.hidden = !groupOn;
    if (groupOn) {
      els.groupFilterClear.textContent = 'Group: ' + group.name + ' ×';
      els.groupFilterClear.title = 'Clear the channel group filter (' + group.name + ')';
    }

    // Channel Previews cards
    const list = visibleChannels();
    els.channelCardCount.textContent = list.length === channels.length
      ? channels.length + ' shown'
      : list.length + ' of ' + channels.length + ' shown';
    els.channelCards.replaceChildren();
    if (channels.length === 0) {
      els.channelCards.appendChild(h('div', { class: 'cards-empty card' },
        h('strong', { text: 'No channels yet.' }), ' Create one under ', h('strong', { text: 'Workflows & Jobs' }), ' below.'));
    } else if (list.length === 0) {
      els.channelCards.appendChild(h('div', { class: 'cards-empty card',
        text: groupOn && !els.channelFilter.value.trim()
          ? 'No channels in group ' + group.name + '.'
          : 'No channels match the active Channel Group / Name Filter.' }));
    } else {
      for (const c of list) els.channelCards.appendChild(renderChannelCard(c));
    }

    renderSelection();
    renderChannelDisplay();
    renderStatusPanel();
  }

  async function loadChannels() {
    try {
      const data = await api('GET', '/api/channels');
      state.channels = data && Array.isArray(data.channels) ? data.channels : [];
      if (!state.channels.some((c) => c.id === state.selectedChannelId)) {
        state.selectedChannelId = state.channels.length ? state.channels[0].id : null;
        state.preview = null;
      }
      hideAlert('load-channels');
      await loadPreview();
      renderChannels();
    } catch (err) {
      setAlert('load-channels', 'Could not load channels — ' + err.message, 'error');
    }
  }

  async function loadChannelGroups() {
    try {
      const data = await api('GET', '/api/channel-groups');
      state.channelGroups = data && Array.isArray(data.groups) ? data.groups : [];
    } catch (_) {
      // Keep the previous groups (or the synthetic All Channels fallback).
    }
    if (!state.channelGroups.some((g) => g.key === state.activeGroupKey)) {
      state.activeGroupKey = 'all';
    }
  }

  function selectChannel(id) {
    if (!findChannel(id)) return;
    if (state.selectedChannelId !== id) state.preview = null;
    state.selectedChannelId = id;
    renderChannels();
    loadPreview().then(() => renderChannelDisplay());
  }

  /* ------------------ Confirm dialog / resource warnings ------------- */

  function showConfirm(title, text, okLabel, onConfirm) {
    state.confirm.onConfirm = onConfirm;
    els.confirmTitle.textContent = title;
    els.confirmText.textContent = text;
    els.confirmOkBtn.textContent = okLabel || 'Confirm';
    if (!els.confirmDialog.open) els.confirmDialog.showModal();
    els.confirmOkBtn.focus();
  }

  function closeConfirm() {
    state.confirm.onConfirm = null;
    if (els.confirmDialog.open) els.confirmDialog.close();
  }

  function maybeConfirm(needConfirm, title, text, okLabel, onConfirm) {
    if (!needConfirm) { onConfirm(); return; }
    showConfirm(title, text, okLabel, onConfirm);
  }

  function applySettingsToControls() {
    const p = pref();
    const gateStart = !p.immediate_ganged_start;
    const gateStop = !p.immediate_ganged_stop;
    if (els.recordAllBtn) {
      els.recordAllBtn.disabled = gateStart;
      els.recordAllBtn.title = gateStart
        ? 'Disabled: Enable Immediate Ganged Start is off in Preferences'
        : 'Open the Record dialog for channels that are ready';
    }
    if (els.stopAllBtn) {
      els.stopAllBtn.disabled = gateStop;
      els.stopAllBtn.title = gateStop
        ? 'Disabled: Enable Immediate Ganged Stop is off in Preferences'
        : 'Stop every channel that is currently recording';
    }
    for (const btn of document.querySelectorAll('#gang-menu [data-gang-action]')) {
      const action = btn.dataset.gangAction;
      if (action === 'record_ganged') {
        btn.disabled = gateStart;
        btn.title = gateStart ? 'Disabled: Enable Immediate Ganged Start is off in Preferences' : 'Record every ganged channel';
      } else if (action === 'stop_ganged') {
        btn.disabled = gateStop;
        btn.title = gateStop ? 'Disabled: Enable Immediate Ganged Stop is off in Preferences' : 'Stop every ganged channel';
      }
    }
  }

  function renderResourceAlert(status) {
    if (!els.resourceAlert) return;
    const warnings = status && Array.isArray(status.warnings) ? status.warnings : [];
    if (!warnings.length) {
      els.resourceAlert.hidden = true;
      els.resourceAlert.replaceChildren();
      return;
    }
    const signature = warnings.map((w) => w.resource + ':' + w.level).join('|');
    if (state.resourceAlertDismissed === signature) {
      els.resourceAlert.hidden = true;
      return;
    }
    els.resourceAlert.hidden = false;
    els.resourceAlert.replaceChildren();
    append(els.resourceAlert, [
      h('strong', { text: 'Resource warning: ' }),
      warnings.map((w) => w.message).join(' ') + ' Recording is not blocked.',
      h('button', {
        class: 'dismiss', type: 'button', 'aria-label': 'Dismiss resource warning', title: 'Dismiss', 'aria-pressed': 'true',
        on: { click: () => { state.resourceAlertDismissed = signature; els.resourceAlert.hidden = true; } },
      }, '×'),
    ]);
  }

  function renderResourceStatus() {
    const s = state.resourceStatus;
    if (!els.notifStatus) return;
    const m = s && s.metrics ? s.metrics : {};
    fillKv(els.notifStatus, {
      'Disk used': fmtPercent(m.disk_pct),
      'CPU': fmtPercent(m.cpu_pct),
      'GPU utilization': fmtPercent(m.gpu_util_pct),
      'GPU memory': fmtPercent(m.gpu_mem_pct),
      'Memory': fmtPercent(m.memory_pct),
      'NIC': fmtPercent(m.nic_pct),
    }, 'No resource metrics');
    const warnings = s && Array.isArray(s.warnings) ? s.warnings : [];
    if (els.notifWarnings) {
      els.notifWarnings.replaceChildren(...(warnings.length
        ? warnings.map((w) => h('li', null, h('strong', { text: '[' + w.level + '] ' }), w.message))
        : [h('li', { class: 'muted', text: s && s.enabled === false ? 'System resource notifications are disabled.' : 'No active resource warnings.' })]));
    }
    const detected = s && s.detected ? s.detected : {};
    if (els.notifGpuGroup) els.notifGpuGroup.hidden = !detected.gpu;
    if (els.notifDetected) els.notifDetected.textContent = detected.gpu ? 'GPU detected' : 'host metrics';
  }

  async function loadResourceStatus() {
    try {
      const data = await api('GET', '/api/notifications/status');
      state.resourceStatus = data;
      renderResourceAlert(data);
      renderResourceStatus();
    } catch (_) { /* resource status is informational */ }
  }

  /* ------------------------- Gang actions --------------------------- */

  async function postGang(action, extra) {
    try {
      const res = await api('POST', '/api/channels/gang', Object.assign({ action }, extra || {}));
      if (action === 'gang_all') {
        setAlert('msg-channels', 'Gang All: ' + ((res.ganged || []).length) + ' channel(s) ganged' +
          ((res.skipped || []).length ? ' · ' + (res.skipped || []).length + ' skipped (trigger not gang-eligible).' : '.'), 'ok');
      } else if (action === 'ungang_all') {
        setAlert('msg-channels', 'Ungang All: ' + ((res.unganged || []).length) + ' channel(s) unganged.', 'ok');
      } else if (action.startsWith('record')) {
        const started = (res.started || []).map((s) => '#' + s.channel_id + ' → ' + s.state + (s.job_id ? ' (job #' + s.job_id + ')' : ''));
        const skipped = (res.skipped || []).map((s) => '#' + s.channel_id + ': ' + s.reason);
        setAlert('msg-channels', (action === 'record_all' ? 'Record All' : 'Record Ganged') + ': ' + started.join(', ') +
          (skipped.length ? ' · Skipped: ' + skipped.join('; ') : ''), 'ok');
      } else if (action.startsWith('stop')) {
        const stopped = (res.stopped || []).map((s) => '#' + s.channel_id + ' → ' + s.state);
        const skipped = (res.skipped || []).map((s) => '#' + s.channel_id + ': ' + s.reason);
        setAlert('msg-channels', (action === 'stop_all' ? 'Stop All' : 'Stop Ganged') + ': ' + stopped.join(', ') +
          (skipped.length ? ' · Skipped: ' + skipped.join('; ') : ''), 'ok');
      }
    } catch (err) {
      setAlert('msg-channels', 'Gang action ' + action + ' failed — ' + err.message, 'error');
    }
    await loadChannels();
    await loadChannelGroups();
    await loadSettings();
    applySettingsToControls();
    renderChannels();
    await loadJobs();
  }

  function handleGangAction(action) {
    if (els.gangMenu) els.gangMenu.open = false;
    const p = pref();
    if (action === 'gang_all' || action === 'ungang_all') {
      postGang(action);
      return;
    }
    if (action === 'record_ganged_custom') {
      const readyAll = state.channels.filter((c) => ELIGIBLE_RECORD.includes(c.state));
      if (!readyAll.length) {
        setAlert('msg-channels', 'Record Ganged Custom: no channels are ready to record.', 'error');
        return;
      }
      openRecordDialog(state.channels.map((c) => c.id), 'gang');
      return;
    }
    if (action === 'record_ganged') {
      if (!p.immediate_ganged_start) {
        setAlert('msg-channels', 'Record Ganged is disabled: Enable Immediate Ganged Start is off in Preferences.', 'error');
        return;
      }
      maybeConfirm(p.confirm_before_start, 'Start ganged recording?', 'Start recording on every ganged channel that is ready?', 'Record Ganged', () => postGang('record_ganged'));
      return;
    }
    if (action === 'stop_ganged') {
      if (!p.immediate_ganged_stop) {
        setAlert('msg-channels', 'Stop Ganged is disabled: Enable Immediate Ganged Stop is off in Preferences.', 'error');
        return;
      }
      maybeConfirm(p.confirm_before_stop, 'Stop ganged recording?', 'Stop every ganged channel that is currently recording?', 'Stop Ganged', () => postGang('stop_ganged'));
    }
  }

  /* -------------------- Channel Options dialog ---------------------- */

  function optionFieldRow(key, value) {
    return h('div', { class: 'field-row' },
      h('input', { type: 'text', value: key || '', placeholder: 'Name', dataset: { optKey: '1' }, 'aria-label': 'Option name', autocomplete: 'off' }),
      h('input', { type: 'text', value: value || '', placeholder: 'Value', dataset: { optValue: '1' }, 'aria-label': 'Option value', autocomplete: 'off' }),
      h('button', { class: 'btn sm ghost', type: 'button', dataset: { removeField: '1' }, title: 'Remove field', 'aria-label': 'Remove field' }, '×'));
  }

  function renderRecordingsTable(jobs) {
    const rows = jobs.map((job) => h('tr', null,
      h('td', null, badge(job.state)),
      h('td', { class: 'strong', text: job.state }),
      h('td', { class: 'mono', text: job.base_name || '—' }),
      h('td', { class: 'mono', text: job.duration_secs !== null && job.duration_secs !== undefined ? job.duration_secs + ' s' : '—' }),
      h('td', { class: 'mono', text: job.primary_output || '—' }),
      h('td', { class: 'mono', text: job.secondary_output || '—' }),
      h('td', { class: 'job-timing', text: (jobTimingText(job) || 'Immediate') + (job.disable_cue ? ' · cue disabled' : '') })));
    return h('div', { class: 'table-wrap flush' },
      h('table', { class: 'compact recordings-table' },
        h('thead', null, h('tr', null, ['Capture State', 'Job State', 'Name', 'Duration', 'Primary Output', 'Secondary Output', 'Customization']
          .map((label) => h('th', { scope: 'col', text: label })))),
        h('tbody', null, rows.length ? rows : emptyRow(7, 'No recordings for this channel yet.'))));
  }

  function openChannelOptions(id, mode) {
    const c = findChannel(id);
    if (!c) return;
    state.channelOptionsDialog = { channelId: id, mode };
    els.channelOptionsTitle.textContent = 'Channel Options — ' + c.name;
    els.channelOptionsSub.textContent = mode === 'recordings'
      ? 'Recordings for channel #' + id
      : 'Channel #' + id + ' · ' + (mode === 'labels' ? 'Configure Labels' : 'Customize Parameters (Variables)');
    hideAlert('channel-options-msg');
    els.channelOptionsBody.replaceChildren();
    els.channelOptionsSave.hidden = mode === 'recordings';
    if (mode === 'recordings') {
      els.channelOptionsBody.appendChild(renderRecordingsTable(state.jobs.filter((j) => j.channel_id === id)));
    } else {
      const map = mode === 'labels' ? (c.labels || {}) : (c.variables || {});
      const entries = Object.entries(map);
      if (!entries.length) entries.push(['', '']);
      const wrap = h('div', { class: 'option-fields' },
        entries.map(([k, val]) => optionFieldRow(k, val)),
        h('button', { class: 'btn sm', type: 'button', dataset: { addField: '1' } }, 'Add field'));
      els.channelOptionsBody.appendChild(wrap);
      els.channelOptionsBody.appendChild(h('p', {
        class: 'hint',
        text: mode === 'labels'
          ? 'Label edits made while waiting apply at queue time; edits while recording/pending apply to the next job.'
          : 'Variable values are stored with the channel options (for example source_file selections).',
      }));
    }
    if (!els.channelOptionsDialog.open) els.channelOptionsDialog.showModal();
  }

  function closeChannelOptions() {
    if (els.channelOptionsDialog.open) els.channelOptionsDialog.close();
  }

  async function submitChannelOptions() {
    const d = state.channelOptionsDialog;
    if (!d.channelId || d.mode === 'recordings') {
      closeChannelOptions();
      return;
    }
    const map = {};
    for (const row of els.channelOptionsBody.querySelectorAll('.field-row')) {
      const key = row.querySelector('[data-opt-key]');
      const val = row.querySelector('[data-opt-value]');
      if (!key || !val) continue;
      const name = key.value.trim();
      if (!name) continue;
      map[name] = val.value;
    }
    const patch = d.mode === 'labels' ? { labels: map } : { variables: map };
    try {
      await api('PUT', '/api/channels/' + encodeURIComponent(d.channelId) + '/options', patch);
      closeChannelOptions();
      setAlert('msg-channels', 'Channel #' + d.channelId + ' ' + d.mode + ' saved.', 'ok');
      await loadChannels();
      await loadPreview();
      renderChannels();
    } catch (err) {
      setAlert('channel-options-msg', 'Save ' + d.mode + ' failed — ' + err.message, 'error');
    }
  }

  async function runChannelAction(id, action, btn) {
    if (btn) btn.disabled = true;
    try {
      const res = await api('POST', '/api/channels/' + encodeURIComponent(id) + '/' + encodeURIComponent(action), {});
      setAlert('msg-channels', 'Channel #' + id + ': ' + action + ' → ' + (res && res.state ? res.state : 'ok'), 'ok');
    } catch (err) {
      setAlert('msg-channels', 'Channel #' + id + ': ' + action + ' failed — ' + err.message, 'error');
    } finally {
      if (btn) btn.disabled = false;
    }
    await loadChannels();
    await loadJobs();
  }

  /* ----------------------- Record dialog / all ---------------------- */

  function resetRecordButton() {
    els.recordConfirmBtn.disabled = false;
    els.recordConfirmBtn.textContent = 'Record';
  }

  function openRecordDialog(ids, mode) {
    const channels = ids.map((id) => findChannel(id)).filter(Boolean);
    if (channels.length === 0) {
      setAlert('msg-channels', 'No channels available to record.', 'error');
      return;
    }
    state.recordDialog.mode = mode;
    state.recordDialog.busy = false;
    hideAlert('record-dialog-msg');
    resetRecordButton();

    els.recordChannels.replaceChildren(...channels.map((c) => {
      const eligible = ELIGIBLE_RECORD.includes(c.state);
      const toggle = mode === 'gang';
      const input = h('input', {
        type: 'checkbox',
        value: String(c.id),
        checked: toggle ? eligible : true,
        disabled: toggle ? !eligible : true,
        'aria-label': 'Record ' + c.name,
      });
      return h('label', {
        class: 'record-channel' + (eligible ? '' : ' ineligible'),
        title: eligible ? 'Ready to record' : 'Not ready: channel is ' + c.state,
      },
        input,
        h('span', { class: 'record-channel-name' },
          h('strong', { text: c.name }),
          h('span', { class: 'muted', text: ' · ' + c.source })),
        badge(c.state));
    }));

    const anyRecurring = channels.some((c) => c.trigger === 'RecurringSegment');
    const allRecurring = channels.every((c) => c.trigger === 'RecurringSegment');
    els.recordTimedNote.hidden = !anyRecurring;
    els.recordDialogSub.textContent = mode === 'gang'
      ? 'Choose channels with the ganged checkboxes. Only channels in Waiting or Queued can start recording; the same base name, output locations and timing options are sent to every selected channel.'
      : 'Start recording on this channel. Ganged channel checkboxes list the selected channel(s).';

    // Populate output location suggestions from Live Stores and workflow output templates.
    const locs = new Set();
    for (const s of state.stores || []) if (s.location) locs.add(s.location);
    for (const w of state.workflows || []) for (const o of (w.outputs || [])) if (o.kind === 'File' && o.template) locs.add(o.template);
    if (els.recordOutputLocations) els.recordOutputLocations.replaceChildren(...Array.from(locs).map((value) => h('option', { value })));

    // Reset the real Record options for this dialog session.
    els.recordBaseName.value = '';
    if (els.recordPrimaryOutput) els.recordPrimaryOutput.value = '';
    if (els.recordSecondaryOutput) els.recordSecondaryOutput.value = '';
    if (els.recordDisableCue) els.recordDisableCue.checked = false;
    els.recordTimed.checked = false;
    els.recordTimed.disabled = allRecurring;
    els.recordStart.value = '';
    els.recordStop.value = '';
    els.recordDuration.value = '';
    els.recordRecordDuration.checked = false;
    els.recordIgnoreDisc.checked = false;
    els.recordTimed.title = allRecurring ? 'Timed Recording is not active for Recurring Segment channels.' : 'Enable timed recording with a start timecode';
    syncRecordTimed();

    if (!els.recordDialog.open) els.recordDialog.showModal();
    const first = els.recordChannels.querySelector('input:not(:disabled)');
    if (first) first.focus();
    else els.recordConfirmBtn.focus();
  }

  /** Reflect the Timed Recording / Record Duration toggles on the timing inputs. */
  function syncRecordTimed() {
    const timed = els.recordTimed.checked && !els.recordTimed.disabled;
    const useDuration = timed && els.recordRecordDuration.checked;
    els.recordStart.disabled = !timed;
    els.recordStop.disabled = !timed || useDuration;
    els.recordDuration.disabled = !timed;
    els.recordDuration.readOnly = !useDuration;
    els.recordRecordDuration.disabled = !timed;
    els.recordIgnoreDisc.disabled = !timed;
    els.recordDuration.placeholder = useDuration ? 'Required duration in seconds' : 'Derived from Start / Stop';
    if (!useDuration) els.recordDuration.value = '';
  }

  function closeRecordDialog() {
    if (els.recordDialog.open) els.recordDialog.close();
  }

  const TIMECODE_RE = /^\d{2}:\d{2}:\d{2}:\d{2}$/;

  /** Build the Record request body from the dialog fields; returns { error } on invalid input. */
  function recordPayloadFromDialog() {
    const opts = {};
    const base = els.recordBaseName.value.trim();
    if (base) opts.base_name = base;
    const primary = els.recordPrimaryOutput ? els.recordPrimaryOutput.value.trim() : '';
    const secondary = els.recordSecondaryOutput ? els.recordSecondaryOutput.value.trim() : '';
    if (primary) opts.primary_output = primary;
    if (secondary) opts.secondary_output = secondary;
    if (els.recordDisableCue && els.recordDisableCue.checked) opts.disable_cue = true;
    const timed = els.recordTimed.checked && !els.recordTimed.disabled;
    if (!timed) return { opts };
    const start = els.recordStart.value.trim();
    if (!start) return { error: 'Start (Timecode) is required for Timed Recording (HH:MM:SS:FF).' };
    if (!TIMECODE_RE.test(start)) return { error: 'Start (Timecode) must use HH:MM:SS:FF.' };
    opts.timed = true;
    opts.start_timecode = start;
    if (els.recordRecordDuration.checked) {
      const raw = els.recordDuration.value.trim();
      const duration = Number(raw);
      if (raw === '' || !Number.isInteger(duration) || duration <= 0) {
        return { error: 'Duration must be a positive whole number of seconds when Record Duration is checked.' };
      }
      opts.duration_secs = duration;
    } else {
      const stop = els.recordStop.value.trim();
      if (stop) {
        if (!TIMECODE_RE.test(stop)) return { error: 'Stop (Timecode) must use HH:MM:SS:FF.' };
        opts.stop_timecode = stop;
      }
    }
    if (els.recordIgnoreDisc.checked) opts.ignore_discontinuity = true;
    return { opts };
  }

  function submitRecordDialog() {
    if (state.recordDialog.busy) return;
    const selected = Array.from(els.recordChannels.querySelectorAll('input[type="checkbox"]'))
      .filter((input) => input.checked)
      .map((input) => Number(input.value));
    if (selected.length === 0) {
      setAlert('record-dialog-msg', 'Select at least one channel to record.', 'error');
      return;
    }
    const built = recordPayloadFromDialog();
    if (built.error) {
      setAlert('record-dialog-msg', built.error, 'error');
      return;
    }
    const payload = built.opts;
    hideAlert('record-dialog-msg');
    const p = pref();
    maybeConfirm(p.confirm_before_start, 'Confirm start recording',
      'Start recording on ' + plural(selected.length, 'channel') + '? Cancel creates no job.', 'Confirm',
      () => performRecordSubmit(selected, payload));
  }

  async function performRecordSubmit(selected, payload) {
    if (state.recordDialog.busy) return;
    state.recordDialog.busy = true;
    els.recordConfirmBtn.disabled = true;
    els.recordConfirmBtn.textContent = 'Recording…';

    const started = [];
    const failed = [];
    for (const id of selected) {
      try {
        const res = await api('POST', '/api/channels/' + encodeURIComponent(id) + '/record', payload);
        started.push('#' + id + ' → ' + (res && res.state ? res.state : 'ok'));
      } catch (err) {
        failed.push('#' + id + ': ' + err.message);
      }
    }

    state.recordDialog.busy = false;
    resetRecordButton();
    closeRecordDialog();
    const note = payload.base_name ? ' · base name "' + payload.base_name + '"' : '';
    const timing = payload.timed ? ' · timed from ' + payload.start_timecode : '';
    if (started.length && failed.length === 0) {
      setAlert('msg-channels', 'Record started: ' + started.join(', ') + note + timing + '.', 'ok');
    } else if (started.length) {
      setAlert('msg-channels', 'Record started: ' + started.join(', ') + note + timing + ' · Failed: ' + failed.join('; '), 'error');
    } else {
      setAlert('msg-channels', 'Record failed: ' + failed.join('; '), 'error');
    }
    await loadChannels();
    await loadChannelGroups();
    await loadSettings();
    applySettingsToControls();
    renderChannels();
    await loadJobs();
  }

  function recordAll() {
    const p = pref();
    if (!p.immediate_ganged_start) {
      setAlert('msg-channels', 'Record All is disabled: Enable Immediate Ganged Start is off in Preferences.', 'error');
      return;
    }
    const ready = state.channels.filter((c) => ELIGIBLE_RECORD.includes(c.state));
    if (ready.length === 0) {
      setAlert('msg-channels', 'Record All: no channels are ready to record (Waiting or Queued).', 'error');
      return;
    }
    openRecordDialog(state.channels.map((c) => c.id), 'gang');
  }

  function stopAll() {
    const p = pref();
    if (!p.immediate_ganged_stop) {
      setAlert('msg-channels', 'Stop All is disabled: Enable Immediate Ganged Stop is off in Preferences.', 'error');
      return;
    }
    const recording = state.channels.filter((c) => c.state === 'Recording');
    if (recording.length === 0) {
      setAlert('msg-channels', 'Stop All: no channels are currently recording.', 'error');
      return;
    }
    maybeConfirm(p.confirm_before_stop, 'Confirm stop recording',
      'Stop all ' + plural(recording.length, 'recording channel') + '? Cancel keeps recording.', 'Stop All',
      () => postGang('stop_all'));
  }

  function bindChannels() {
    els.channelCards.addEventListener('click', (ev) => {
      const optBtn = closestFromEvent(ev, '[data-open-option]');
      if (optBtn) {
        const card = optBtn.closest('.channel-card');
        if (card) card.querySelectorAll('details[open]').forEach((d) => { d.open = false; });
        openChannelOptions(Number(optBtn.dataset.id), optBtn.dataset.openOption);
        return;
      }
      const recBtn = closestFromEvent(ev, '[data-open-recordings]');
      if (recBtn) {
        if (recBtn.disabled) return;
        openChannelOptions(Number(recBtn.dataset.openRecordings), 'recordings');
        return;
      }
      const actionBtn = closestFromEvent(ev, 'button[data-action]');
      if (actionBtn) {
        if (actionBtn.disabled) return;
        const id = Number(actionBtn.dataset.id);
        const action = actionBtn.dataset.action;
        if (action === 'record' || action === 'record-options') openRecordDialog([id], 'single');
        else if (action === 'stop') {
          const p = pref();
          maybeConfirm(p.confirm_before_stop, 'Confirm stop recording', 'Stop recording on channel #' + id + '? Cancel keeps recording.', 'Stop',
            () => runChannelAction(id, action, actionBtn));
        } else runChannelAction(id, action, actionBtn);
        return;
      }
      const selectEl = closestFromEvent(ev, '[data-select]');
      const card = closestFromEvent(ev, '.channel-card');
      const id = Number(selectEl ? selectEl.dataset.select : card ? card.dataset.id : NaN);
      if (id && id !== state.selectedChannelId) selectChannel(id);
    });

    els.channelCards.addEventListener('change', (ev) => {
      const target = ev.target;
      if (!(target instanceof Element)) return;
      if (target.matches('[data-gang]')) {
        const id = Number(target.dataset.gang);
        patchChannelOptions(id, { gang: target.checked }, 'Channel #' + id + ' Gang Recording ' + (target.checked ? 'on' : 'off') + '.');
      } else if (target.matches('[data-tc-source]')) {
        const id = Number(target.dataset.tcSource);
        patchChannelOptions(id, { timecode_source: target.value }, 'Channel #' + id + ' Timecode Source: ' + target.value + '.');
      }
    });

    for (const container of [els.selectionChannels, els.channelStatusBody]) {
      container.addEventListener('click', (ev) => {
        const btn = closestFromEvent(ev, '[data-select]');
        if (!btn) return;
        const id = Number(btn.dataset.select);
        if (id) selectChannel(id);
      });
    }

    // Channel Groups: clicking a derived group filters Channel Previews.
    els.selectionGroups.addEventListener('click', (ev) => {
      const btn = closestFromEvent(ev, '[data-group]');
      if (!btn) return;
      state.activeGroupKey = btn.dataset.group || 'all';
      renderChannels();
    });
    els.groupFilterClear.addEventListener('click', () => {
      state.activeGroupKey = 'all';
      renderChannels();
    });

    els.recordAllBtn.addEventListener('click', recordAll);
    els.stopAllBtn.addEventListener('click', stopAll);
    if (els.gangMenu) {
      els.gangMenu.addEventListener('click', (ev) => {
        const btn = closestFromEvent(ev, '[data-gang-action]');
        if (!btn || btn.disabled) return;
        handleGangAction(btn.dataset.gangAction);
      });
    }
    if (els.btnPreferences) {
      els.btnPreferences.addEventListener('click', () => {
        selectSourceView('settings');
        if (els.preferencesForm && typeof els.preferencesForm.scrollIntoView === 'function') {
          els.preferencesForm.scrollIntoView({ block: 'center' });
        }
      });
    }
    els.channelSort.addEventListener('change', renderChannels);
    els.channelFilter.addEventListener('input', renderChannels);
    els.channelFilter.title = 'Filter by workflow name; * is a wildcard';

    els.recordTimed.addEventListener('change', syncRecordTimed);
    els.recordRecordDuration.addEventListener('change', syncRecordTimed);
    els.recordForm.addEventListener('submit', (ev) => {
      ev.preventDefault();
      submitRecordDialog();
    });
    els.recordCancelX.addEventListener('click', closeRecordDialog);
    els.recordCancelBtn.addEventListener('click', closeRecordDialog);
    els.recordDialog.addEventListener('close', () => {
      state.recordDialog.busy = false;
      resetRecordButton();
    });
    els.recordDialog.addEventListener('click', (ev) => {
      if (ev.target === els.recordDialog) closeRecordDialog();
    });

    // Channel Options dialog (Labels / Variables / Recordings).
    els.channelOptionsForm.addEventListener('submit', (ev) => {
      ev.preventDefault();
      submitChannelOptions();
    });
    els.channelOptionsClose.addEventListener('click', closeChannelOptions);
    els.channelOptionsX.addEventListener('click', closeChannelOptions);
    els.channelOptionsDialog.addEventListener('click', (ev) => {
      if (ev.target === els.channelOptionsDialog) closeChannelOptions();
    });
    els.channelOptionsBody.addEventListener('click', (ev) => {
      if (closestFromEvent(ev, '[data-add-field]')) {
        const wrap = els.channelOptionsBody.querySelector('.option-fields');
        const addBtn = wrap ? wrap.querySelector('[data-add-field]') : null;
        if (wrap) wrap.insertBefore(optionFieldRow('', ''), addBtn);
      } else {
        const rm = closestFromEvent(ev, '[data-remove-field]');
        if (rm) {
          const row = rm.closest('.field-row');
          if (row) row.remove();
        }
      }
    });

    // Confirmation dialog.
    els.confirmForm.addEventListener('submit', (ev) => {
      ev.preventDefault();
      const cb = state.confirm.onConfirm;
      closeConfirm();
      if (cb) cb();
    });
    els.confirmCancelBtn.addEventListener('click', closeConfirm);
    els.confirmX.addEventListener('click', closeConfirm);
    els.confirmDialog.addEventListener('click', (ev) => {
      if (ev.target === els.confirmDialog) closeConfirm();
    });

    bindChannelForm();
  }

  function syncSegment(select, input) {
    const recurring = select.value === 'RecurringSegment';
    input.disabled = !recurring;
    if (recurring && !input.value) input.value = '60';
  }

  function readSegment(input) {
    const raw = input.value.trim();
    const minutes = Number(raw);
    if (raw === '' || !Number.isInteger(minutes)) return null;
    return minutes;
  }

  function bindChannelForm() {
    els.chTrigger.addEventListener('change', () => syncSegment(els.chTrigger, els.chSegment));

    els.channelForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      if (els.channelForm.dataset.busy === '1') return;
      const name = els.chName.value.trim();
      const source = els.chSource.value.trim();
      const trigger = els.chTrigger.value;
      if (!name || !source) {
        setAlert('msg-channels', 'Channel name and source are required.', 'error');
        return;
      }
      const payload = { name, source, trigger };
      if (trigger === 'RecurringSegment') {
        const minutes = readSegment(els.chSegment);
        if (minutes === null) {
          setAlert('msg-channels', 'Segment minutes must be a whole number between 5 and 480.', 'error');
          return;
        }
        payload.segment_minutes = minutes;
      }
      const submitBtn = els.channelForm.querySelector('button[type="submit"]');
      els.channelForm.dataset.busy = '1';
      if (submitBtn) submitBtn.disabled = true;
      try {
        const res = await api('POST', '/api/channels', payload);
        setAlert('msg-channels', 'Channel #' + res.id + ' "' + res.channel.name + '" created (' + res.channel.state + ').', 'ok');
        els.channelForm.reset();
        syncSegment(els.chTrigger, els.chSegment);
      } catch (err) {
        setAlert('msg-channels', 'Create channel failed — ' + err.message, 'error');
      } finally {
        delete els.channelForm.dataset.busy;
        if (submitBtn) submitBtn.disabled = false;
      }
      await loadChannels();
    });
  }

  /* --------------------- Live Capture: workflows/jobs --------------- */

  function fmtTrigger(trigger) {
    if (!trigger) return '—';
    if (typeof trigger === 'string') return trigger;
    const kind = trigger.kind || '—';
    if (kind === 'RecurringSegment' && trigger.segment_minutes) {
      return kind + ' · ' + trigger.segment_minutes + ' min';
    }
    return kind;
  }

  /** One workflow table row shared by Workflows & Jobs and Tape Capture (allowEdit adds Edit). */
  function workflowRow(w, allowEdit) {
    const id = String(w.id);
    const outputs = Array.isArray(w.outputs) ? w.outputs : [];
    const actions = Array.isArray(w.actions) ? w.actions : [];
    return h('tr', null,
      h('td', { class: 'mono', text: '#' + id }),
      h('td', { class: 'strong', text: w.name }),
      h('td', { text: w.source }),
      h('td', { text: fmtTrigger(w.trigger) }),
      h('td', null, h('div', { class: 'tag-list' }, actions.map((a) => h('span', { class: 'tag', text: a })))),
      h('td', null, outputs.length
        ? h('div', { class: 'output-list' }, outputs.map((o) => h('div', { class: 'output' },
          h('span', { class: 'tag kind', text: o.kind }),
          h('span', { class: 'mono', text: o.name + ' ' + (o.template || '') }))))
        : h('span', { class: 'muted', text: '—' })),
      h('td', null, h('div', { class: 'row-actions' },
        h('button', {
          class: 'btn sm action-run',
          type: 'button',
          dataset: { action: 'run', id },
          title: 'Run workflow #' + id,
        }, 'Run'),
        allowEdit ? h('button', {
          class: 'btn sm action-edit',
          type: 'button',
          dataset: { action: 'edit', id },
          title: 'Edit workflow #' + id,
        }, 'Edit') : null,
        h('button', {
          class: 'btn sm danger action-delete',
          type: 'button',
          dataset: { action: 'delete', id },
          title: 'Delete workflow #' + id,
        }, 'Delete'))));
  }

  function renderWorkflows() {
    els.workflowsCount.textContent = plural(state.workflows.length, 'workflow');
    els.workflowsBody.replaceChildren();
    if (state.workflows.length === 0) {
      els.workflowsBody.appendChild(emptyRow(7, 'No workflows yet. Create one above.'));
    } else {
      append(els.workflowsBody, state.workflows.map((w) => workflowRow(w, true)));
    }
  }

  async function loadWorkflows() {
    try {
      const data = await api('GET', '/api/workflows');
      state.workflows = data && Array.isArray(data.workflows) ? data.workflows : [];
      if (state.actionEditor && state.actionEditor.id !== null && !state.workflows.some((w) => w.id === state.actionEditor.id)) {
        state.actionEditor.id = null;
      }
      refreshActionEditorSelect();
      refreshLegacyConfigSelect();
      hideAlert('load-workflows');
      renderWorkflows();
      renderChannelDisplay();
    } catch (err) {
      setAlert('load-workflows', 'Could not load workflows — ' + err.message, 'error');
    }
  }

  async function runWorkflowAction(id, action, btn) {
    if (btn) btn.disabled = true;
    try {
      if (action === 'run') {
        const res = await api('POST', '/api/workflows/' + encodeURIComponent(id) + '/run', {});
        setAlert('msg-workflows', 'Workflow #' + id + ' started → channel #' + res.channel_id +
          ' (' + (res.state || 'ok') + '), job #' + res.job_id + '.', 'ok');
      } else {
        await api('DELETE', '/api/workflows/' + encodeURIComponent(id));
        setAlert('msg-workflows', 'Workflow #' + id + ' deleted.', 'ok');
      }
    } catch (err) {
      setAlert('msg-workflows', 'Workflow #' + id + ': ' + action + ' failed — ' + err.message, 'error');
    } finally {
      if (btn) btn.disabled = false;
    }
    await loadWorkflows();
    await loadChannels();
    await loadJobs();
  }

  /** Human-readable recording options persisted on a job (base name is its own column). */
  function jobTimingText(job) {
    const parts = [];
    if (job.timed) parts.push('Timed');
    if (job.start_timecode) parts.push('start ' + job.start_timecode);
    if (job.stop_timecode) parts.push('stop ' + job.stop_timecode);
    if (job.duration_secs !== null && job.duration_secs !== undefined) parts.push('duration ' + job.duration_secs + ' s');
    if (job.timed) {
      if (job.next_day) parts.push('next day / +24 h');
      else if (job.start_offset_secs > 0) parts.push('in ' + job.start_offset_secs + ' s');
      else parts.push('immediate');
    }
    if (job.ignore_discontinuity) parts.push('ignore discontinuity');
    return parts.length ? parts.join(' · ') : 'Immediate';
  }

  function renderJobs() {
    els.jobsCount.textContent = plural(state.jobs.length, 'job');
    const names = new Map(state.channels.map((c) => [c.id, c.name]));
    const rows = state.jobs.map((job) => h('tr', null,
      h('td', { class: 'mono', text: '#' + job.id }),
      h('td', null,
        h('span', { class: 'mono', text: '#' + job.channel_id }),
        names.has(job.channel_id) ? ' ' + names.get(job.channel_id) : ''),
      h('td', { class: 'mono', text: job.base_name ? job.base_name : '—' }),
      h('td', { class: 'job-timing', text: jobTimingText(job) }),
      h('td', null, badge(job.state))));
    els.jobsBody.replaceChildren();
    if (rows.length === 0) els.jobsBody.appendChild(emptyRow(5, 'No jobs yet. Record a channel or run a workflow.'));
    else append(els.jobsBody, rows);
  }

  async function loadJobs() {
    try {
      const data = await api('GET', '/api/jobs');
      state.jobs = data && Array.isArray(data.jobs) ? data.jobs : [];
      hideAlert('load-jobs');
      renderJobs();
    } catch (err) {
      setAlert('load-jobs', 'Could not load jobs — ' + err.message, 'error');
    }
  }

  function currentWfMode() {
    const checked = document.querySelector('input[name="wf-mode"]:checked');
    return checked ? checked.value : 'form';
  }

  function syncWfMode() {
    const raw = currentWfMode() === 'raw';
    els.wfFormFields.hidden = raw;
    els.wfRawFields.hidden = !raw;
  }

  /* -------------------- Output configuration templates ---------------- */

  function resetOutputTemplateForm() {
    state.otEditingId = null;
    if (els.otForm) els.otForm.reset();
    if (els.otMode) els.otMode.textContent = 'new template';
    if (els.otSave) els.otSave.textContent = 'Create Template';
    if (els.otCancel) els.otCancel.hidden = true;
    if (els.otNote) els.otNote.textContent = 'POST /api/output-templates';
  }

  function startOutputTemplateEdit(t) {
    state.otEditingId = t.id;
    els.otName.value = t.name || '';
    els.otContainer.value = t.container || 'mxf';
    els.otVideoCodec.value = t.video_codec || 'mpeg2video';
    els.otVideoBitrate.value = t.video_bitrate || '10M';
    els.otResolution.value = t.resolution || ((t.width || 1920) + 'x' + (t.height || 1080));
    els.otAudioCodec.value = t.audio_codec || 'mp2';
    els.otAudioBitrate.value = t.audio_bitrate || '192k';
    els.otAudioChannels.value = String(t.audio_channels || 2);
    els.otMode.textContent = 'editing #' + t.id;
    els.otSave.textContent = 'Save Template';
    els.otCancel.hidden = false;
    els.otNote.textContent = 'PUT /api/output-templates/' + t.id;
    els.otName.focus();
  }

  function renderOutputTemplates() {
    if (!els.otBody) return;
    const list = Array.isArray(state.outputTemplates) ? state.outputTemplates : [];
    if (els.otCount) els.otCount.textContent = plural(list.length, 'template');
    els.otBody.replaceChildren();
    if (!list.length) {
      els.otBody.appendChild(emptyRow(10, 'No output templates yet. Create one above.'));
      return;
    }
    for (const t of list) {
      els.otBody.appendChild(h('tr', null,
        h('td', { class: 'mono', text: '#' + t.id }),
        h('td', { class: 'strong', text: t.name }),
        h('td', { class: 'mono', text: t.container }),
        h('td', { class: 'mono', text: t.video_codec }),
        h('td', { class: 'mono', text: t.video_bitrate }),
        h('td', { class: 'mono', text: t.resolution || ((t.width || 0) + 'x' + (t.height || 0)) }),
        h('td', { class: 'mono', text: t.audio_codec }),
        h('td', { class: 'mono', text: t.audio_bitrate }),
        h('td', { class: 'mono', text: String(t.audio_channels) }),
        h('td', null, h('div', { class: 'row-actions' },
          h('button', { class: 'btn sm', type: 'button', dataset: { otAction: 'edit', id: String(t.id) }, title: 'Edit template ' + t.name }, 'Edit'),
          h('button', { class: 'btn sm danger', type: 'button', dataset: { otAction: 'delete', id: String(t.id) }, title: 'Delete template ' + t.name }, 'Delete')))));
    }
  }

  function refreshLegacyConfigSelect() {
    if (!els.otLegacyWorkflow) return;
    const current = els.otLegacyWorkflow.value;
    const workflows = Array.isArray(state.workflows) ? state.workflows : [];
    const legacy = workflows.filter((w) => Array.isArray(w.output_configurations) && w.output_configurations.length > 0);
    els.otLegacyWorkflow.replaceChildren();
    if (!legacy.length) {
      els.otLegacyWorkflow.appendChild(h('option', { value: '' }, 'No workflows with legacy configurations'));
      if (els.otLegacyPreview) {
        els.otLegacyPreview.textContent = 'No workflow currently has legacy inline output_configurations. Create templates above and choose them in the Action Editor Outputs tab.';
      }
      return;
    }
    for (const w of legacy) {
      els.otLegacyWorkflow.appendChild(h('option', { value: String(w.id) },
        '#' + w.id + ' ' + w.name + ' · ' + w.output_configurations.length + ' legacy'));
    }
    if (legacy.some((w) => String(w.id) === current)) els.otLegacyWorkflow.value = current;
    renderLegacyConfigPreview();
  }

  function renderLegacyConfigPreview() {
    if (!els.otLegacyWorkflow || !els.otLegacyPreview) return;
    const wid = Number(els.otLegacyWorkflow.value);
    const wf = (Array.isArray(state.workflows) ? state.workflows : []).find((w) => w.id === wid);
    if (!wf || !Array.isArray(wf.output_configurations) || !wf.output_configurations.length) {
      els.otLegacyPreview.textContent = 'Select a workflow to inspect its legacy inline output_configurations list.';
      return;
    }
    els.otLegacyPreview.textContent = 'Legacy configurations: ' + wf.output_configurations.map((c) =>
      c.name + ' (' + c.container + ', ' + c.video_codec + '/' + c.audio_codec + ')').join('; ');
  }

  function refreshOutputTemplateSelects() {
    if (!els.actionEditor) return;
    const list = Array.isArray(state.outputTemplates) ? state.outputTemplates : [];
    for (const container of els.actionEditor.querySelectorAll('[data-output-slot]')) {
      const select = container.querySelector('[data-out-field="template_id"]');
      if (!select) continue;
      const desired = String(container.dataset.templateId || select.value || '');
      const options = [h('option', { value: '' }, '(none)')].concat(
        list.map((t) => h('option', { value: String(t.id) }, '#' + t.id + ' ' + t.name + ' · ' + t.container + ' · ' + (t.resolution || (t.width + 'x' + t.height)))));
      select.replaceChildren(...options);
      select.value = options.some((o) => o.value === desired) ? desired : '';
      container.dataset.templateId = select.value;
    }
  }

  async function loadOutputTemplates() {
    if (!els.otBody) return;
    try {
      const data = await api('GET', '/api/output-templates');
      state.outputTemplates = data && Array.isArray(data.templates) ? data.templates : [];
      if (state.otEditingId !== null && !state.outputTemplates.some((t) => t.id === state.otEditingId)) {
        resetOutputTemplateForm();
      }
      hideAlert('msg-output-templates');
      renderOutputTemplates();
      refreshOutputTemplateSelects();
      refreshLegacyConfigSelect();
    } catch (err) {
      setAlert('msg-output-templates', 'Could not load output templates — ' + err.message, 'error');
    }
  }

  function bindOutputTemplates() {
    if (!els.otForm) return;
    els.otForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const name = els.otName.value.trim();
      if (!name) {
        setAlert('msg-output-templates', 'Config Name is required.', 'error');
        return;
      }
      const channels = Number(els.otAudioChannels.value);
      if (!Number.isInteger(channels) || channels < 1 || channels > 16) {
        setAlert('msg-output-templates', 'Audio Channels must be a whole number 1–16.', 'error');
        return;
      }
      const payload = {
        name,
        container: els.otContainer.value,
        video_codec: els.otVideoCodec.value.trim(),
        video_bitrate: els.otVideoBitrate.value.trim(),
        resolution: els.otResolution.value.trim(),
        audio_codec: els.otAudioCodec.value.trim(),
        audio_bitrate: els.otAudioBitrate.value.trim(),
        audio_channels: channels,
      };
      const editingId = state.otEditingId;
      els.otSave.disabled = true;
      try {
        const res = editingId
          ? await api('PUT', '/api/output-templates/' + encodeURIComponent(editingId), payload)
          : await api('POST', '/api/output-templates', payload);
        setAlert('msg-output-templates', 'Output template #' + res.id + ' "' + res.template.name + '" ' + (editingId ? 'updated' : 'created') + '.', 'ok');
        resetOutputTemplateForm();
        await loadOutputTemplates();
      } catch (err) {
        setAlert('msg-output-templates', (editingId ? 'Update' : 'Create') + ' output template failed — ' + err.message, 'error');
      } finally {
        els.otSave.disabled = false;
      }
    });
    els.otCancel.addEventListener('click', () => {
      resetOutputTemplateForm();
      setAlert('msg-output-templates', 'Template edit cancelled.', 'ok');
    });
    if (els.otLegacyWorkflow) {
      els.otLegacyWorkflow.addEventListener('change', renderLegacyConfigPreview);
    }
    if (els.otLegacyImport) {
      els.otLegacyImport.addEventListener('click', async () => {
        const wid = Number(els.otLegacyWorkflow ? els.otLegacyWorkflow.value : 0);
        if (!Number.isInteger(wid) || wid <= 0) {
          setAlert('msg-output-templates', 'Select a workflow with legacy output_configurations first.', 'error');
          return;
        }
        els.otLegacyImport.disabled = true;
        try {
          const clearLegacy = !!(els.otLegacyClear && els.otLegacyClear.checked);
          const res = await api('POST', '/api/output-templates/from-workflow/' + encodeURIComponent(wid), { clear_legacy: clearLegacy });
          setAlert('msg-output-templates', 'Converted workflow #' + wid + ': ' + res.created.length + ' template(s) created, ' +
            res.existing.length + ' already existed, ' + res.linked_outputs.length + ' output(s) linked' +
            (res.output_configurations_cleared ? '; legacy list cleared.' : '.'), 'ok');
          await Promise.all([loadOutputTemplates(), loadWorkflows()]);
        } catch (err) {
          setAlert('msg-output-templates', 'Legacy configuration conversion failed — ' + err.message, 'error');
        } finally {
          els.otLegacyImport.disabled = false;
        }
      });
    }
    els.otBody.addEventListener('click', async (ev) => {
      const btn = closestFromEvent(ev, '[data-ot-action]');
      if (!btn || btn.disabled) return;
      const id = Number(btn.dataset.id);
      const t = state.outputTemplates.find((x) => x.id === id);
      if (!t) return;
      if (btn.dataset.otAction === 'edit') {
        startOutputTemplateEdit(t);
        return;
      }
      showConfirm('Delete output template?', 'Delete output template "' + t.name + '"? Templates referenced by a workflow cannot be deleted.', 'Delete', async () => {
        try {
          await api('DELETE', '/api/output-templates/' + encodeURIComponent(id));
          if (state.otEditingId === id) resetOutputTemplateForm();
          setAlert('msg-output-templates', 'Output template #' + id + ' "' + t.name + '" deleted.', 'ok');
        } catch (err) {
          setAlert('msg-output-templates', 'Delete output template failed — ' + err.message, 'error');
        }
        await loadOutputTemplates();
      });
    });
  }

  /* ------------------------- Action Editor --------------------------- */

  const AE_PROGRAM_VARIABLES = [
    'Master Mob ID 1', 'Master Mob ID 2', 'Source Mob ID 1', 'Source Mob ID 2',
    'Workflow Name', 'Primary File Path', 'Secondary File Path', 'Primary Folder Path',
    'Secondary Folder Path', 'Primary Filename', 'Secondary Filename', 'Start Timecode',
  ];
  const AE_TAPE_VARIABLES = ['Is Output Stitched', 'Primary Configuration', 'Secondary Configuration', 'Master Mob ID', 'Source Mob ID', 'Workflow Name'];
  const AE_OUTPUT_KINDS = [['', '(none)'], ['File', 'File'], ['Mimir', 'Mimir'], ['SRT', 'SRT'], ['HLS', 'HLS'], ['DASH', 'DASH'], ['S3Push', 'S3Push'], ['S3Deploy', 'S3Deploy']];
  const AE_CONTAINERS = ['mxf', 'mov', 'mp4', 'ts', 'm2ts', 'mpegts', 'avi', 'mimir'];
  let AE_FILENAME_TOKENS = [
    ['{base}', 'Base Name'], ['{workflow}', 'Workflow Name'], ['{source}', 'Source Name'],
    ['{var:reel}', 'Variable'], ['{date}', 'Date'], ['{time}', 'Time'], ['{mmm}', 'mmm'], ['{index}', 'Index'],
  ];
  async function loadFilenameTokens() {
    try {
      const data = await api('GET', '/api/filename/tokens');
      if (data && Array.isArray(data.tokens) && data.tokens.length) {
        const parsed = data.tokens
          .filter((t) => t && typeof t.token === 'string' && typeof t.label === 'string')
          .map((t) => [t.token === '{var:name}' ? '{var:reel}' : t.token, t.label]);
        if (parsed.length) AE_FILENAME_TOKENS = parsed;
      }
    } catch (_) {
      // Keep the built-in token labels when the catalog endpoint is unavailable.
    }
  }
  const AE_OUTPUT_SLOTS = ['primary', 'secondary', 'tertiary', 'tape-primary', 'tape-secondary'];
  const AE_SLOT_LABELS = {
    primary: 'Primary Output', secondary: 'Secondary Output', tertiary: 'Tertiary Output',
    'tape-primary': 'Tape Primary Output', 'tape-secondary': 'Tape Secondary Output',
  };
  const AE_SLOT_NAMES = { primary: 'Primary', secondary: 'Secondary', tertiary: 'Tertiary', 'tape-primary': 'Primary', 'tape-secondary': 'Secondary' };
  const AE_TAPE_FIELDS = [
    ['ae-tape-ignore-lost', 'ignore_lost_frames', 'bool'],
    ['ae-pre-roll', 'pre_roll_secs', 'int'],
    ['ae-post-roll', 'post_roll_secs', 'int'],
    ['ae-tape-tc-override-enable', 'timecode_override_enable', 'bool'],
    ['ae-tape-tc-override', 'timecode_override', 'str'],
    ['ae-disc-threshold', 'discontinuity_threshold', 'int'],
    ['ae-cooldown-enable', 'discontinuity_cooldown_enabled', 'bool'],
    ['ae-cooldown-secs', 'discontinuity_cooldown_secs', 'int'],
    ['ae-new-file-disc', 'create_new_file_on_discontinuity', 'bool'],
    ['ae-abort-disc', 'abort_on_discontinuity', 'bool'],
    ['ae-ignore-servo', 'ignore_frames_when_servo_not_locked', 'bool'],
    ['ae-new-file-relock', 'create_new_file_when_servo_relocks', 'bool'],
    ['ae-duration-over-markout', 'use_duration_over_markout', 'bool'],
    ['ae-progressive', 'treat_input_as_progressive', 'bool'],
    ['ae-rs422-delay', 'rs422_timecode_delay', 'int'],
    ['ae-rewind-tape', 'rewind_tape', 'bool'],
    ['ae-stitch-clips', 'stitch_clips', 'bool'],
    ['ae-stitch-base', 'stitch_clip_base_name', 'str'],
    ['ae-stitch-behavior', 'stitch_behavior', 'str-select'],
    ['ae-allow-disable-secondary', 'allow_secondary_output_disabled', 'bool'],
    ['ae-disable-reel-name', 'disable_tape_reel_name', 'bool'],
    ['ae-ignore-discontinuity', 'ignore_discontinuity', 'bool'],
    ['ae-stop-at-eot', 'stop_at_end_of_tape', 'bool'],
  ];
  const AE_TAPE_DEFAULTS = {
    ignore_lost_frames: false, pre_roll_secs: 3, post_roll_secs: 0, timecode_override_enable: false,
    timecode_override: '', discontinuity_threshold: 2, discontinuity_cooldown_enabled: false,
    discontinuity_cooldown_secs: 0, create_new_file_on_discontinuity: false, abort_on_discontinuity: false,
    ignore_frames_when_servo_not_locked: false, create_new_file_when_servo_relocks: false,
    use_duration_over_markout: false, treat_input_as_progressive: false, rs422_timecode_delay: 0,
    rewind_tape: false, stitch_clips: false, stitch_clip_base_name: 'StitchedClip',
    stitch_behavior: 'Direct Convert', allow_secondary_output_disabled: false,
    disable_tape_reel_name: false, ignore_discontinuity: false, stop_at_end_of_tape: true,
  };
  const AE_PROGRAM_DEFAULTS = {
    cue_mode: 'Disabled', auto_recue: true, time_shift_secs: 0, timecode_override_enable: false,
    timecode_override: '', ignore_lost_frames: false, delete_files_on_failure: false,
    enforce_required_labels: false, create_708_caption_data: true, process_stagger_secs: 0,
    restrict_input: false, frame_type: '', frame_rate: '', warning_only: false, enable_labels: false,
  };
  const AE_BURN_DEFAULTS = {
    enable: false, x_position: 0, y_position: 0, font_size: 24, text_color: 'White',
    background_color: 'Black', transparency: 1,
  };

  function aeNum(v, fallback) {
    const n = Number(v);
    return Number.isFinite(n) ? n : (fallback || 0);
  }

  function renderAeVariableChecks(container, name, list, selected) {
    if (!container) return;
    const chosen = new Set(Array.isArray(selected) ? selected : []);
    container.replaceChildren(...list.map((item) => h('label', null,
      h('input', { type: 'checkbox', name, value: item, dataset: { aeVar: name }, checked: chosen.has(item) }),
      h('span', { text: item }))));
  }

  function aeCheckedValues(container) {
    if (!container) return [];
    return Array.from(container.querySelectorAll('input[type="checkbox"]:checked')).map((el) => el.value);
  }

  function aeField(label, input) {
    return h('label', { class: 'cfg-field' }, h('span', { class: 'cfg-label', text: label }), input);
  }

  function outputEditorDefaults(slot, data) {
    const isTapeSlot = slot.startsWith('tape-');
    const defaultKind = (slot === 'primary' || slot === 'tape-primary') ? 'File' : '';
    const kind = data && data.kind !== undefined ? data.kind : defaultKind;
    const isModern = ['Mimir', 'HLS', 'DASH'].includes(kind);
    const defaultTemplate = slot === 'primary' || slot === 'tape-primary'
      ? (isTapeSlot ? '{base}' : '{workflow} - {source}') : '';
    return {
      kind,
      template_id: data && data.template_id !== undefined && data.template_id !== null ? String(data.template_id) : '',
      name: (data && data.name) || AE_SLOT_NAMES[slot] || 'Output',
      template: data && data.template !== undefined ? data.template : (kind ? defaultTemplate : ''),
      location: (data && data.location) || '',
      config_name: (data && data.config_name) || '',
      container: (data && data.container) || (kind === 'Mimir' ? 'mimir' : 'mxf'),
      video_codec: (data && data.video_codec) || (isModern ? 'h264' : 'mpeg2video'),
      audio_codec: (data && data.audio_codec) || (isModern ? 'aac' : 'mp2'),
      mimir: Object.assign({
        segment_duration_secs: 2, gops_per_segment: 1, highres_bitrate: '8M', webproxy_bitrate: '1M',
        webproxy_width: 640, webproxy_height: 360, audio_bitrate: '128k', audio_channels: 2,
        audio_mapping: 'stereo', jpeg_quality: 85,
      }, (data && data.mimir) || {}),
      srt: Object.assign({ server: '', mode: 'Caller', password: '', timeout_secs: 15 }, (data && data.srt) || {}),
    };
  }

  function buildOutputEditor(slot, data) {
    const d = outputEditorDefaults(slot, data);
    const kindSelect = h('select', { dataset: { outField: 'kind' } }, AE_OUTPUT_KINDS.map(([value, label]) => h('option', { value, selected: value === d.kind }, label)));
    const templateOptions = [h('option', { value: '', selected: d.template_id === '' }, '(none)')].concat(
      (state.outputTemplates || []).map((t) => h('option', {
        value: String(t.id), selected: String(t.id) === d.template_id,
      }, '#' + t.id + ' ' + t.name + ' · ' + t.container)));
    if (d.template_id && !(state.outputTemplates || []).some((t) => String(t.id) === d.template_id)) {
      templateOptions.push(h('option', { value: d.template_id, selected: true }, '#' + d.template_id + ' (template not loaded)'));
    }
    const templateSelect = h('select', { dataset: { outField: 'template_id' } }, templateOptions);
    const containerValues = AE_CONTAINERS.includes(d.container) ? AE_CONTAINERS : AE_CONTAINERS.concat([d.container]);
    const containerSelect = h('select', { dataset: { outField: 'container' } }, containerValues.map((value) => h('option', { value, selected: value === d.container }, value)));
    const mimirCard = h('div', { class: 'output-subcard', dataset: { outCard: 'mimir' } },
      h('h5', { text: 'Mimir Configuration' }),
      h('div', { class: 'cfg-grid' },
        aeField('Segment Duration (seconds)', h('input', { type: 'number', min: '1', max: '10', step: '1', value: String(d.mimir.segment_duration_secs), dataset: { outField: 'mimir.segment_duration_secs' } })),
        aeField('Gops Per Segment', h('input', { type: 'number', min: '1', max: '30', step: '1', value: String(d.mimir.gops_per_segment), dataset: { outField: 'mimir.gops_per_segment' } })),
        aeField('Highres Bitrate', h('input', { type: 'text', value: String(d.mimir.highres_bitrate), placeholder: '8M', dataset: { outField: 'mimir.highres_bitrate' } })),
        aeField('Webproxy Bitrate', h('input', { type: 'text', value: String(d.mimir.webproxy_bitrate), placeholder: '1M', dataset: { outField: 'mimir.webproxy_bitrate' } })),
        aeField('Webproxy Width', h('input', { type: 'number', min: '160', max: '3840', step: '1', value: String(d.mimir.webproxy_width), dataset: { outField: 'mimir.webproxy_width' } })),
        aeField('Webproxy Height', h('input', { type: 'number', min: '90', max: '2160', step: '1', value: String(d.mimir.webproxy_height), dataset: { outField: 'mimir.webproxy_height' } })),
        aeField('Audio Bitrate', h('input', { type: 'text', value: String(d.mimir.audio_bitrate), placeholder: '128k', dataset: { outField: 'mimir.audio_bitrate' } })),
        aeField('Audio Channels (1–8)', h('input', { type: 'number', min: '1', max: '8', step: '1', value: String(d.mimir.audio_channels), dataset: { outField: 'mimir.audio_channels' } })),
        aeField('Audio Mapping', h('input', { type: 'text', value: String(d.mimir.audio_mapping), placeholder: 'stereo', dataset: { outField: 'mimir.audio_mapping' } })),
        aeField('JPEG Quality (1–100)', h('input', { type: 'number', min: '1', max: '100', step: '1', value: String(d.mimir.jpeg_quality), dataset: { outField: 'mimir.jpeg_quality' } }))));
    const srtCard = h('div', { class: 'output-subcard', dataset: { outCard: 'srt' } },
      h('h5', { text: 'SRT Output Mode (File-Based Location Required)' }),
      h('div', { class: 'cfg-grid' },
        aeField('Server', h('input', { type: 'text', value: d.srt.server, placeholder: 'host:port', dataset: { outField: 'srt.server' } })),
        aeField('Mode', h('select', { dataset: { outField: 'srt.mode' } }, ['Caller', 'Listener', 'Rendezvous'].map((mode) => h('option', { value: mode, selected: mode === d.srt.mode }, mode)))),
        aeField('Password (10–79 chars when set)', h('input', { type: 'password', value: d.srt.password, maxlength: '79', autocomplete: 'new-password', dataset: { outField: 'srt.password' } })),
        aeField('Receiver Timeout (seconds)', h('input', { type: 'number', min: '1', max: '60', step: '1', value: String(d.srt.timeout_secs), dataset: { outField: 'srt.timeout_secs' } }))));
    const patternInput = h('input', { type: 'text', value: d.template, placeholder: '{workflow} - {source}', autocomplete: 'off', spellcheck: 'false', dataset: { outField: 'template' } });
    const tokenRow = h('div', { class: 'token-row' },
      h('span', { class: 'muted', text: 'Insert token:' }),
      AE_FILENAME_TOKENS.map(([token, label]) => h('button', { class: 'token-btn', type: 'button', dataset: { insertToken: token }, title: 'Insert ' + label + ' token' }, label + ' ' + token)));
    const previewRow = h('div', { class: 'token-row' },
      h('button', { class: 'btn sm', type: 'button', dataset: { previewPattern: '1' } }, 'Preview filename'),
      h('span', { class: 'out-preview', dataset: { outPreview: '1' }, text: 'Filename preview uses /api/filename/preview' }));
    return h('div', { class: 'output-editor-inner' },
      h('h5', { text: AE_SLOT_LABELS[slot] + ' Editor' }),
      h('div', { class: 'cfg-grid' },
        aeField('Output Kind', kindSelect),
        aeField('Configuration Template', templateSelect),
        aeField('Output Location', h('input', { type: 'text', value: d.location, placeholder: 'Live Store location or Folder Address Book entry', autocomplete: 'off', dataset: { outField: 'location' } })),
        aeField('Configuration Name', h('input', { type: 'text', value: d.config_name, placeholder: 'Configuration template name', autocomplete: 'off', dataset: { outField: 'config_name' } })),
        aeField('Container', containerSelect),
        aeField('Video Codec', h('input', { type: 'text', value: d.video_codec, autocomplete: 'off', dataset: { outField: 'video_codec' } })),
        aeField('Audio Codec', h('input', { type: 'text', value: d.audio_codec, autocomplete: 'off', dataset: { outField: 'audio_codec' } }))),
      aeField('Filename Pattern', patternInput),
      tokenRow,
      previewRow,
      mimirCard,
      srtCard);
  }

  function mountOutputEditor(slot, data) {
    const container = els.actionEditor.querySelector('[data-output-slot="' + slot + '"]');
    if (!container) return;
    const d = outputEditorDefaults(slot, data);
    container.dataset.outputName = (data && data.name) || AE_SLOT_NAMES[slot] || 'Output';
    container.dataset.templateId = d.template_id || '';
    container.replaceChildren(buildOutputEditor(slot, data));
    updateOutputKindVisibility(slot);
  }

  function updateOutputKindVisibility(slot) {
    const container = els.actionEditor.querySelector('[data-output-slot="' + slot + '"]');
    if (!container) return;
    const kindEl = container.querySelector('[data-out-field="kind"]');
    const kind = kindEl ? kindEl.value : '';
    for (const card of container.querySelectorAll('[data-out-card]')) {
      card.hidden = card.dataset.outCard !== (kind === 'Mimir' ? 'mimir' : kind === 'SRT' ? 'srt' : '');
    }
  }

  function mountAllOutputEditors(outputs, existing) {
    const list = Array.isArray(outputs) ? outputs : [];
    const empty = existing ? { kind: '' } : undefined;
    mountOutputEditor('primary', list[0] || empty);
    mountOutputEditor('secondary', list[1] || empty);
    mountOutputEditor('tertiary', list[2] || empty);
    mountOutputEditor('tape-primary', list[0] || empty);
    mountOutputEditor('tape-secondary', list[1] || empty);
  }

  function readOutputSlot(slot) {
    const container = els.actionEditor.querySelector('[data-output-slot="' + slot + '"]');
    if (!container) return null;
    const field = (name) => {
      const el = container.querySelector('[data-out-field="' + name + '"]');
      return el ? el.value : '';
    };
    const kind = field('kind');
    if (!kind) return null;
    const templateId = Number(field('template_id'));
    const out = {
      name: container.dataset.outputName || AE_SLOT_NAMES[slot] || 'Output',
      kind,
      template_id: Number.isInteger(templateId) && templateId > 0 ? templateId : null,
      template: field('template').trim(),
      location: field('location').trim(),
      config_name: field('config_name').trim(),
      container: field('container'),
      video_codec: field('video_codec').trim(),
      audio_codec: field('audio_codec').trim(),
    };
    if (kind === 'Mimir') {
      out.mimir = {
        segment_duration_secs: aeNum(field('mimir.segment_duration_secs')),
        gops_per_segment: aeNum(field('mimir.gops_per_segment')),
        highres_bitrate: field('mimir.highres_bitrate').trim(),
        webproxy_bitrate: field('mimir.webproxy_bitrate').trim(),
        webproxy_width: aeNum(field('mimir.webproxy_width')),
        webproxy_height: aeNum(field('mimir.webproxy_height')),
        audio_bitrate: field('mimir.audio_bitrate').trim(),
        audio_channels: aeNum(field('mimir.audio_channels')),
        audio_mapping: field('mimir.audio_mapping').trim(),
        jpeg_quality: aeNum(field('mimir.jpeg_quality')),
      };
    }
    if (kind === 'SRT') {
      out.srt = {
        server: field('srt.server').trim(),
        mode: field('srt.mode'),
        password: field('srt.password'),
        timeout_secs: aeNum(field('srt.timeout_secs')),
      };
    }
    return out;
  }

  async function refreshOutputPatternPreview(editor) {
    const patternEl = editor.querySelector('[data-out-field="template"]');
    const preview = editor.querySelector('[data-out-preview]');
    if (!patternEl || !preview) return;
    const pattern = patternEl.value.trim();
    if (!pattern) {
      preview.textContent = 'Pattern is empty.';
      preview.classList.remove('preview-error');
      return;
    }
    const sourceName = els.actionEditorAction.value === 'Tape'
      ? ($('ae-tape-source') ? $('ae-tape-source').value.trim() : '')
      : ($('ae-program-source') ? $('ae-program-source').value.trim() : '');
    try {
      const res = await api('POST', '/api/filename/preview', {
        pattern,
        base_name: 'BaseName',
        workflow_name: els.actionEditorName.value.trim() || 'Workflow Name',
        source_name: sourceName || 'Source Name',
        variables: { reel: 'Reel1', source_file: 'source.mxf', index: '0' },
        epoch_ms: Date.now(),
      });
      preview.textContent = res.filename || '';
      preview.classList.remove('preview-error');
    } catch (err) {
      preview.textContent = 'Invalid pattern: ' + err.message;
      preview.classList.add('preview-error');
    }
  }

  function renderActionEditorVars() {
    renderAeVariableChecks(els.aeProgramVars, 'ae-gen-program', AE_PROGRAM_VARIABLES, []);
    renderAeVariableChecks(els.aeTapeVars, 'ae-gen-tape', AE_TAPE_VARIABLES, []);
  }

  function setAeCheckbox(id, value) { const el = $(id); if (el) el.checked = Boolean(value); }
  function setAeValue(id, value) { const el = $(id); if (el) el.value = value === null || value === undefined ? '' : String(value); }
  function getAeChecked(id) { const el = $(id); return el ? el.checked : false; }
  function getAeValue(id) { const el = $(id); return el ? el.value : ''; }

  function applyActionEditorAction() {
    const action = els.actionEditorAction.value === 'Tape' ? 'Tape' : 'Capture';
    state.actionEditor.action = action;
    const tabs = Array.from(els.actionEditorTabs.querySelectorAll('[data-action-tab]'));
    const allowedPanels = action === 'Capture' ? ['program', 'trigger', 'primary', 'secondary', 'tertiary'] : ['sources', 'labels', 'outputs', 'settings'];
    if (!tabs.some((b) => b.dataset.actionSet === action && b.dataset.actionTab === state.actionEditor.tab)) {
      state.actionEditor.tab = allowedPanels[0];
    }
    for (const b of tabs) {
      const inSet = b.dataset.actionSet === action;
      b.hidden = !inSet;
      const selected = inSet && b.dataset.actionTab === state.actionEditor.tab;
      b.setAttribute('aria-selected', selected ? 'true' : 'false');
      b.tabIndex = selected ? 0 : -1;
    }
    for (const panel of els.actionEditor.querySelectorAll('[data-action-panel]')) {
      panel.hidden = panel.dataset.actionPanel !== state.actionEditor.tab;
    }
    els.actionEditorMode.textContent = (state.actionEditor.id ? 'editing #' + state.actionEditor.id + ' ' : 'new ') + action + ' action';
  }

  function selectActionTab(tab) {
    state.actionEditor.tab = tab;
    applyActionEditorAction();
  }

  function refreshActionEditorSelect() {
    if (!els.actionEditorWorkflow) return;
    const current = state.actionEditor.id ? String(state.actionEditor.id) : '';
    const options = [h('option', { value: '' }, 'New workflow')].concat(
      (state.workflows || []).map((w) => h('option', { value: String(w.id) }, '#' + w.id + ' ' + w.name + ' · ' + (w.actions || []).join('/'))));
    els.actionEditorWorkflow.replaceChildren(...options);
    els.actionEditorWorkflow.value = (state.workflows || []).some((w) => String(w.id) === current) ? current : '';
  }

  function syncActionSourceFields() {
    const action = els.actionEditorAction.value;
    if (action === 'Tape') {
      if (!$('ae-tape-source').value && $('ae-program-source').value) $('ae-tape-source').value = $('ae-program-source').value;
      if (!$('ae-tape-channel-group').value && $('ae-program-channel-group').value) $('ae-tape-channel-group').value = $('ae-program-channel-group').value;
    } else {
      if (!$('ae-program-source').value && $('ae-tape-source').value) $('ae-program-source').value = $('ae-tape-source').value;
      if (!$('ae-program-channel-group').value && $('ae-tape-channel-group').value) $('ae-program-channel-group').value = $('ae-tape-channel-group').value;
    }
  }

  function fillActionEditorFromWorkflow(wf, keepName) {
    const action = (wf.actions || []).includes('Capture') ? 'Capture' : ((wf.actions || []).includes('Tape') ? 'Tape' : 'Capture');
    els.actionEditorAction.value = action;
    els.actionEditorName.value = wf.name || '';
    const trigger = wf.trigger && typeof wf.trigger === 'object' ? wf.trigger : { kind: wf.trigger || 'Manual' };
    setAeValue('ae-trigger-kind', trigger.kind || 'Manual');
    setAeValue('ae-segment-minutes', trigger.segment_minutes || 60);
    const source = wf.source || '';
    const group = wf.channel_group || '';
    setAeValue('ae-program-source', source);
    setAeValue('ae-program-channel-group', group);
    setAeValue('ae-tape-source', source);
    setAeValue('ae-tape-channel-group', group);
    setAeValue('ae-labels', (Array.isArray(wf.labels) ? wf.labels : []).join('\n'));
    const p = Object.assign({}, AE_PROGRAM_DEFAULTS, wf.program || {});
    setAeValue('ae-cue-mode', p.cue_mode || 'Disabled');
    setAeCheckbox('ae-auto-recue', p.auto_recue);
    setAeValue('ae-time-shift', p.time_shift_secs);
    setAeCheckbox('ae-tc-override-enable', p.timecode_override_enable);
    setAeValue('ae-tc-override', p.timecode_override);
    setAeCheckbox('ae-ignore-lost', p.ignore_lost_frames);
    setAeCheckbox('ae-delete-on-failure', p.delete_files_on_failure);
    setAeCheckbox('ae-enforce-labels', p.enforce_required_labels);
    setAeCheckbox('ae-create-708', p.create_708_caption_data);
    setAeValue('ae-stagger', p.process_stagger_secs);
    setAeCheckbox('ae-restrict-input', p.restrict_input);
    setAeValue('ae-frame-type', p.frame_type);
    setAeValue('ae-frame-rate', p.frame_rate);
    setAeCheckbox('ae-warning-only', p.warning_only);
    setAeCheckbox('ae-enable-labels', p.enable_labels);
    renderAeVariableChecks(els.aeProgramVars, 'ae-gen-program', AE_PROGRAM_VARIABLES, p.generate_variables || []);
    const t = Object.assign({}, AE_TAPE_DEFAULTS, wf.tape_action || {});
    for (const [id, key, type] of AE_TAPE_FIELDS) {
      if (type === 'bool') setAeCheckbox(id, t[key]);
      else if (type === 'int') setAeValue(id, t[key]);
      else setAeValue(id, t[key] === undefined ? '' : t[key]);
    }
    setAeValue('ae-stitch-behavior', t.stitch_behavior || 'Direct Convert');
    const b = Object.assign({}, AE_BURN_DEFAULTS, wf.burn_in || {});
    setAeCheckbox('ae-burn-enable', b.enable);
    setAeValue('ae-burn-x', b.x_position);
    setAeValue('ae-burn-y', b.y_position);
    setAeValue('ae-burn-font', b.font_size);
    setAeValue('ae-burn-text-color', b.text_color || 'White');
    setAeValue('ae-burn-bg-color', b.background_color || 'Black');
    setAeValue('ae-burn-transparency', b.transparency);
    renderAeVariableChecks(els.aeTapeVars, 'ae-gen-tape', AE_TAPE_VARIABLES, wf.generate_variables || []);
    mountAllOutputEditors(wf.outputs || [], true);
    applyActionEditorAction();
    els.actionEditorNote.textContent = 'PUT /api/workflows/' + wf.id;
    if (!keepName) state.actionEditor.id = wf.id;
  }

  function loadWorkflowIntoActionEditor(wf) {
    if (!wf) return;
    hideAlert('msg-action-editor');
    state.actionEditor.id = wf.id;
    refreshActionEditorSelect();
    if (els.actionEditorWorkflow) els.actionEditorWorkflow.value = String(wf.id);
    fillActionEditorFromWorkflow(wf);
    if (typeof els.actionEditor.scrollIntoView === 'function') els.actionEditor.scrollIntoView({ block: 'nearest' });
  }

  function resetActionEditorFields(action) {
    hideAlert('msg-action-editor');
    state.actionEditor.id = null;
    state.actionEditor.action = action;
    state.actionEditor.tab = action === 'Tape' ? 'sources' : 'program';
    els.actionEditorAction.value = action;
    els.actionEditorName.value = action === 'Tape' ? 'VTR 1 - Tape' : 'SDI 1 - Capture';
    const src = action === 'Tape' ? 'VTR 1' : 'SDI 1';
    setAeValue('ae-program-source', src);
    setAeValue('ae-tape-source', src);
    setAeValue('ae-program-channel-group', '');
    setAeValue('ae-tape-channel-group', '');
    setAeValue('ae-labels', '');
    setAeValue('ae-trigger-kind', 'Manual');
    setAeValue('ae-segment-minutes', 60);
    setAeValue('ae-cue-mode', AE_PROGRAM_DEFAULTS.cue_mode);
    setAeCheckbox('ae-auto-recue', AE_PROGRAM_DEFAULTS.auto_recue);
    setAeValue('ae-time-shift', AE_PROGRAM_DEFAULTS.time_shift_secs);
    setAeCheckbox('ae-tc-override-enable', false);
    setAeValue('ae-tc-override', '');
    setAeCheckbox('ae-ignore-lost', false);
    setAeCheckbox('ae-delete-on-failure', false);
    setAeCheckbox('ae-enforce-labels', false);
    setAeCheckbox('ae-create-708', true);
    setAeValue('ae-stagger', 0);
    setAeCheckbox('ae-restrict-input', false);
    setAeValue('ae-frame-type', '');
    setAeValue('ae-frame-rate', '');
    setAeCheckbox('ae-warning-only', false);
    setAeCheckbox('ae-enable-labels', false);
    renderAeVariableChecks(els.aeProgramVars, 'ae-gen-program', AE_PROGRAM_VARIABLES, []);
    for (const [id, key, type] of AE_TAPE_FIELDS) {
      if (type === 'bool') setAeCheckbox(id, AE_TAPE_DEFAULTS[key]);
      else setAeValue(id, AE_TAPE_DEFAULTS[key]);
    }
    setAeValue('ae-stitch-behavior', 'Direct Convert');
    setAeCheckbox('ae-burn-enable', false);
    setAeValue('ae-burn-x', 0);
    setAeValue('ae-burn-y', 0);
    setAeValue('ae-burn-font', 24);
    setAeValue('ae-burn-text-color', 'White');
    setAeValue('ae-burn-bg-color', 'Black');
    setAeValue('ae-burn-transparency', 1);
    renderAeVariableChecks(els.aeTapeVars, 'ae-gen-tape', AE_TAPE_VARIABLES, []);
    mountAllOutputEditors([]);
    applyActionEditorAction();
    els.actionEditorNote.textContent = 'POST /api/workflows';
  }

  function buildActionEditorDoc() {
    const action = els.actionEditorAction.value === 'Tape' ? 'Tape' : 'Capture';
    const name = els.actionEditorName.value.trim();
    const source = action === 'Tape' ? getAeValue('ae-tape-source').trim() : getAeValue('ae-program-source').trim();
    const channelGroup = action === 'Tape' ? getAeValue('ae-tape-channel-group').trim() : getAeValue('ae-program-channel-group').trim();
    if (!name) return { error: 'Workflow Name is required.' };
    if (!source) return { error: 'Source is required.' };
    const triggerKind = getAeValue('ae-trigger-kind');
    let trigger = triggerKind;
    if (triggerKind === 'RecurringSegment') {
      const minutes = Number(getAeValue('ae-segment-minutes'));
      if (!Number.isInteger(minutes) || minutes < 5 || minutes > 480) {
        return { error: 'Segment minutes must be a whole number between 5 and 480.' };
      }
      trigger = { kind: triggerKind, segment_minutes: minutes };
    }
    const outputs = action === 'Capture'
      ? ['primary', 'secondary', 'tertiary'].map(readOutputSlot).filter(Boolean)
      : ['tape-primary', 'tape-secondary'].map(readOutputSlot).filter(Boolean);
    if (action === 'Capture' && outputs.length === 0) {
      return { error: 'A Capture workflow needs at least one output (Primary Output).' };
    }
    const labels = getAeValue('ae-labels').split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
    const program = {
      cue_mode: getAeValue('ae-cue-mode'),
      auto_recue: getAeChecked('ae-auto-recue'),
      time_shift_secs: aeNum(getAeValue('ae-time-shift')),
      timecode_override_enable: getAeChecked('ae-tc-override-enable'),
      timecode_override: getAeValue('ae-tc-override').trim(),
      ignore_lost_frames: getAeChecked('ae-ignore-lost'),
      delete_files_on_failure: getAeChecked('ae-delete-on-failure'),
      enforce_required_labels: getAeChecked('ae-enforce-labels'),
      create_708_caption_data: getAeChecked('ae-create-708'),
      process_stagger_secs: aeNum(getAeValue('ae-stagger')),
      restrict_input: getAeChecked('ae-restrict-input'),
      frame_type: getAeValue('ae-frame-type'),
      frame_rate: getAeValue('ae-frame-rate'),
      warning_only: getAeChecked('ae-warning-only'),
      enable_labels: getAeChecked('ae-enable-labels'),
      generate_variables: aeCheckedValues(els.aeProgramVars),
    };
    const tapeAction = {};
    for (const [id, key, type] of AE_TAPE_FIELDS) {
      if (type === 'bool') tapeAction[key] = getAeChecked(id);
      else if (type === 'int') tapeAction[key] = aeNum(getAeValue(id));
      else tapeAction[key] = getAeValue(id).trim();
    }
    tapeAction.stitch_behavior = 'Direct Convert';
    const burnIn = {
      enable: getAeChecked('ae-burn-enable'),
      x_position: aeNum(getAeValue('ae-burn-x')),
      y_position: aeNum(getAeValue('ae-burn-y')),
      font_size: aeNum(getAeValue('ae-burn-font')),
      text_color: getAeValue('ae-burn-text-color').trim(),
      background_color: getAeValue('ae-burn-bg-color').trim(),
      transparency: aeNum(getAeValue('ae-burn-transparency'), 1),
    };
    const existing = state.workflows.find((w) => w.id === state.actionEditor.id) || null;
    const actions = existing && Array.isArray(existing.actions) && existing.actions.includes(action) ? existing.actions.slice() : [action];
    return {
      doc: {
        name, source, trigger, actions, outputs,
        channel_group: channelGroup,
        labels,
        program,
        generate_variables: aeCheckedValues(els.aeTapeVars),
        tape_action: tapeAction,
        burn_in: burnIn,
        output_configurations: existing && Array.isArray(existing.output_configurations) ? existing.output_configurations : [],
        output_template_id: existing && existing.output_template_id ? existing.output_template_id : null,
      },
    };
  }

  async function saveActionEditor() {
    const built = buildActionEditorDoc();
    if (built.error) {
      setAlert('msg-action-editor', built.error, 'error');
      return;
    }
    hideAlert('msg-action-editor');
    const action = els.actionEditorAction.value === 'Tape' ? 'Tape' : 'Capture';
    const editingId = state.actionEditor.id;
    els.actionEditorSave.disabled = true;
    try {
      const res = editingId
        ? await api('PUT', '/api/workflows/' + encodeURIComponent(editingId), built.doc)
        : await api('POST', '/api/workflows', built.doc);
      state.actionEditor.id = res.id;
      setAlert('msg-workflows', 'Workflow #' + res.id + ' "' + res.workflow.name + '" saved (' + action + ' action · ' + (res.workflow.outputs || []).length + ' outputs).', 'ok');
      await loadWorkflows();
      loadWorkflowIntoActionEditor(res.workflow);
      await loadChannels();
    } catch (err) {
      setAlert('msg-action-editor', 'Save action failed — ' + err.message, 'error');
    } finally {
      els.actionEditorSave.disabled = false;
    }
  }

  function initActionEditor() {
    if (!els.actionEditor) return;
    renderActionEditorVars();
    loadFilenameTokens();
    mountAllOutputEditors([]);
    applyActionEditorAction();
    refreshActionEditorSelect();
  }

  function bindActionEditor() {
    if (!els.actionEditor) return;
    els.actionEditorTabs.addEventListener('click', (ev) => {
      const btn = closestFromEvent(ev, '[data-action-tab]');
      if (btn) selectActionTab(btn.dataset.actionTab);
    });
    els.actionEditorAction.addEventListener('change', () => {
      syncActionSourceFields();
      applyActionEditorAction();
    });
    els.actionEditorLoad.addEventListener('click', () => {
      const id = Number(els.actionEditorWorkflow.value);
      if (!id) {
        resetActionEditorFields(els.actionEditorAction.value === 'Tape' ? 'Tape' : 'Capture');
        return;
      }
      const wf = state.workflows.find((w) => w.id === id);
      if (wf) loadWorkflowIntoActionEditor(wf);
    });
    els.actionEditorNew.addEventListener('click', () => resetActionEditorFields(els.actionEditorAction.value === 'Tape' ? 'Tape' : 'Capture'));
    els.actionEditorSave.addEventListener('click', saveActionEditor);
    if (els.aeBurnRender) {
      els.aeBurnRender.addEventListener('click', async () => {
        const media = els.aeBurnMedia ? els.aeBurnMedia.value.trim() : '';
        if (!media) {
          setAlert('msg-burn-in', 'Enter a local Preview Media Input path first.', 'error');
          return;
        }
        const payload = {
          input: media,
          text: (els.aeBurnText && els.aeBurnText.value.trim()) || '00:00:00:00',
          burn_in: {
            enable: getAeChecked('ae-burn-enable'),
            x_position: aeNum(getAeValue('ae-burn-x'), 0),
            y_position: aeNum(getAeValue('ae-burn-y'), 0),
            font_size: aeNum(getAeValue('ae-burn-font'), 24),
            text_color: getAeValue('ae-burn-text-color').trim() || 'White',
            background_color: getAeValue('ae-burn-bg-color').trim() || 'Black',
            transparency: aeNum(getAeValue('ae-burn-transparency'), 1),
          },
        };
        const output = els.aeBurnOutput ? els.aeBurnOutput.value.trim() : '';
        if (output) payload.output = output;
        els.aeBurnRender.disabled = true;
        try {
          const res = await api('POST', '/api/burn-in/render', payload);
          setAlert('msg-burn-in', 'Burn-in rendered to ' + res.output + ' (' + res.size_bytes + ' bytes, font ' +
            res.font + (res.font_fallback ? ' fallback' : '') + ').', 'ok');
        } catch (err) {
          setAlert('msg-burn-in', 'Burn-in render failed — ' + err.message, 'error');
        } finally {
          els.aeBurnRender.disabled = false;
        }
      });
    }
    els.actionEditor.addEventListener('change', (ev) => {
      const target = ev.target;
      if (!(target instanceof Element)) return;
      if (target.matches('[data-out-field="kind"]')) {
        const container = target.closest('[data-output-slot]');
        if (container) updateOutputKindVisibility(container.dataset.outputSlot);
      } else if (target.matches('[data-out-field="template_id"]')) {
        const container = target.closest('[data-output-slot]');
        if (container) {
          container.dataset.templateId = target.value;
          const t = state.outputTemplates.find((x) => String(x.id) === target.value);
          if (t) {
            const setField = (name, value) => {
              if (value === undefined || value === null) return;
              const el = container.querySelector('[data-out-field="' + name + '"]');
              if (el) el.value = String(value);
            };
            setField('config_name', t.name);
            setField('container', t.container);
            setField('video_codec', t.video_codec);
            setField('audio_codec', t.audio_codec);
          }
        }
      }
    });
    els.actionEditor.addEventListener('click', (ev) => {
      const tokenBtn = closestFromEvent(ev, '[data-insert-token]');
      if (tokenBtn) {
        const editor = tokenBtn.closest('.output-editor');
        const input = editor ? editor.querySelector('[data-out-field="template"]') : null;
        if (input) {
          const token = tokenBtn.dataset.insertToken;
          const start = input.selectionStart === null ? input.value.length : input.selectionStart;
          const end = input.selectionEnd === null ? input.value.length : input.selectionEnd;
          input.value = input.value.slice(0, start) + token + input.value.slice(end);
          input.focus();
          input.selectionStart = input.selectionEnd = start + token.length;
          refreshOutputPatternPreview(editor);
        }
        return;
      }
      const previewBtn = closestFromEvent(ev, '[data-preview-pattern]');
      if (previewBtn) {
        const editor = previewBtn.closest('.output-editor');
        if (editor) refreshOutputPatternPreview(editor);
      }
    });
  }

  function bindWorkflows() {
    els.wfTrigger.addEventListener('change', () => syncSegment(els.wfTrigger, els.wfSegment));
    for (const radio of document.querySelectorAll('input[name="wf-mode"]')) {
      radio.addEventListener('change', syncWfMode);
    }

    els.workflowsBody.addEventListener('click', (ev) => {
      const btn = closestFromEvent(ev, 'button[data-action]');
      if (!btn || btn.disabled) return;
      const action = btn.dataset.action;
      if (action === 'edit') {
        const wf = state.workflows.find((w) => w.id === Number(btn.dataset.id));
        if (wf) loadWorkflowIntoActionEditor(wf);
        return;
      }
      if (action === 'run' || action === 'delete') runWorkflowAction(btn.dataset.id, action, btn);
    });

    els.workflowsForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      if (els.workflowsForm.dataset.busy === '1') return;
      let body;
      if (currentWfMode() === 'raw') {
        const text = els.wfJson.value;
        try {
          JSON.parse(text);
        } catch (err) {
          setAlert('msg-workflows', 'Workflow JSON is invalid — ' + err.message, 'error');
          return;
        }
        body = text;
      } else {
        const name = els.wfName.value.trim();
        const source = els.wfSource.value.trim();
        if (!name || !source) {
          setAlert('msg-workflows', 'Workflow name and source are required.', 'error');
          return;
        }
        const actions = Array.from(document.querySelectorAll('input[name="wf-actions"]:checked')).map((el) => el.value);
        if (actions.length === 0) {
          setAlert('msg-workflows', 'Select at least one action.', 'error');
          return;
        }
        const doc = { name, source, actions };
        const triggerKind = els.wfTrigger.value;
        if (triggerKind === 'RecurringSegment') {
          const minutes = readSegment(els.wfSegment);
          if (minutes === null) {
            setAlert('msg-workflows', 'Segment minutes must be a whole number between 5 and 480.', 'error');
            return;
          }
          doc.trigger = { kind: triggerKind, segment_minutes: minutes };
        } else {
          doc.trigger = triggerKind;
        }
        const outputsText = els.wfOutputs.value.trim();
        if (outputsText) {
          let outputs;
          try {
            outputs = JSON.parse(outputsText);
          } catch (err) {
            setAlert('msg-workflows', 'Outputs must be a valid JSON array — ' + err.message, 'error');
            return;
          }
          if (!Array.isArray(outputs)) {
            setAlert('msg-workflows', 'Outputs must be a JSON array.', 'error');
            return;
          }
          if (outputs.length > 0) doc.outputs = outputs;
        }
        body = JSON.stringify(doc);
      }

      const submitBtn = els.workflowsForm.querySelector('button[type="submit"]');
      els.workflowsForm.dataset.busy = '1';
      if (submitBtn) submitBtn.disabled = true;
      try {
        const res = await api('POST', '/api/workflows', body);
        setAlert('msg-workflows', 'Workflow #' + res.id + ' "' + res.workflow.name + '" created.', 'ok');
      } catch (err) {
        setAlert('msg-workflows', 'Create workflow failed — ' + err.message, 'error');
      } finally {
        delete els.workflowsForm.dataset.busy;
        if (submitBtn) submitBtn.disabled = false;
      }
      await loadWorkflows();
      await loadChannels();
    });
  }

  /* ------------------- Source Manager: Source types ----------------- */

  const CONFIGURE_TITLES = {
    SDI: 'Configure Source - SDI',
    TS: 'Configure Source - Transport Stream',
    RTMP: 'Configure Source - RTMP',
    SRT: 'Configure Source - SRT',
    NDI: 'Configure Source - NDI',
    ST2110: 'Configure Source - ST 2110',
  };
  const CONFIGURE_NOTES = {
    SDI: 'SDI input configuration from the Source model (input port, 8-bit conversion, time-shift).',
    TS: 'Transport Stream over UDP/RTP input: multicast group, port, SSM, RTP framing and time-shift.',
    RTMP: 'RTMP listener source: stream name and listener port (documented default 1935).',
    SRT: 'SRT receiver defaults are the normative OpenCapture values (buffer 120000000 B, latency 120 ms, flow control 81920 packets). Flow control × 1472 must exceed the buffer size.',
    NDI: 'NDI source: stream identity from NDI Access Discovery (port 5960) and discovery port.',
    ST2110: 'ST 2110 + NMOS source: NMOS registration flag, registry API version 1.3, node port 4212, connection port 3215 and up to 4 audio streams.',
  };
  const CONFIG_LABELS = {
    input_port: 'Input Port',
    force_8bit_video: 'Force 8-Bit Video',
    max_time_shift_secs: 'Max Time-Shift (seconds)',
    multicast_ip: 'Multicast Group IP Address',
    port: 'Port Number',
    enable_ssm: 'Enable SSM',
    ts_over_rtp: 'TS over RTP',
    stream_name: 'Stream Name',
    listener_port: 'RTMP Listener Port',
    latency_ms: 'SRT Latency (ms)',
    buffer_bytes: 'SRT Buffer Size (bytes)',
    flow_control_packets: 'SRT Flow Control (packets)',
    stream: 'Stream',
    discovery_port: 'NDI Discovery Port',
    nmos: 'NMOS',
    registry_api_version: 'Registry API Version',
    node_port: 'Node Port',
    connection_port: 'Connection Port',
    max_audio_streams: 'Max Audio Streams',
  };
  const CONFIG_HINTS = {
    input_port: 'SDI input port (1–64)',
    force_8bit_video: 'Convert incoming video to 8-bit',
    max_time_shift_secs: 'seconds; 0–10',
    multicast_ip: 'UDP multicast group address',
    port: 'UDP port 1–65535',
    enable_ssm: 'Source Specific Multicast (IGMPv3)',
    ts_over_rtp: 'Expect RTP framing on the UDP stream',
    stream_name: 'RTMP stream name (default myStream)',
    listener_port: 'RTMP listener port 1–65535',
    latency_ms: 'milliseconds (1–60000)',
    buffer_bytes: 'bytes; default 120000000 (120 MB)',
    flow_control_packets: 'packets; flow control × 1472 must exceed buffer size',
    stream: 'Stream identity from Access Discovery',
    discovery_port: 'NDI Access Discovery port 1–65535',
    nmos: 'Register through NMOS IS-04/IS-05',
    registry_api_version: 'AMWA IS-04 Query API version',
    node_port: 'NMOS node port 1–65535',
    connection_port: 'AMWA IS-05 connection port 1–65535',
    max_audio_streams: '1–4 discrete NMOS audio streams',
  };
  const CONFIG_BOUNDS = {
    input_port: [1, 64],
    max_time_shift_secs: [0, 10],
    port: [1, 65535],
    listener_port: [1, 65535],
    discovery_port: [1, 65535],
    node_port: [1, 65535],
    connection_port: [1, 65535],
    max_audio_streams: [1, 4],
    latency_ms: [1, 60000],
    buffer_bytes: [1, null],
    flow_control_packets: [1, null],
  };

  // Advanced Mode hides developer/tuning fields (Configure Source + System Settings reference).
  const ADVANCED_CONFIG_KEYS = new Set([
    'force_8bit_video', 'ts_over_rtp', 'max_time_shift_secs', 'enable_ssm',
    'flow_control_packets', 'buffer_bytes', 'registry_api_version', 'node_port',
    'connection_port', 'discovery_port', 'max_audio_streams',
  ]);
  const CONFIG_PLACEHOLDERS = {
    multicast_ip: '239.0.0.1',
    stream_name: 'myStream',
    stream: 'NDI stream name',
  };

  function applyAdvancedMode() {
    const on = Boolean(state.advancedMode);
    if (els.advancedModeToggle) els.advancedModeToggle.checked = on;
    if (els.settingsAdvancedMode) els.settingsAdvancedMode.checked = on;
    for (const el of document.querySelectorAll('#configure-sources [data-advanced], #source-view-settings [data-advanced]')) {
      el.hidden = !on;
    }
    if (els.portsReference) els.portsReference.hidden = !on;
  }

  function setControlValue(form, key, value) {
    const input = form.querySelector('[data-cfg-key="' + key + '"]');
    if (!input) return;
    if (input.dataset.cfgType === 'bool') input.checked = value === true;
    else input.value = value === null || value === undefined ? '' : String(value);
  }

  function configInputField(key, value) {
    const label = CONFIG_LABELS[key] || key;
    const hint = CONFIG_HINTS[key] || null;
    const advanced = ADVANCED_CONFIG_KEYS.has(key);
    const placeholder = CONFIG_PLACEHOLDERS[key] || null;
    if (typeof value === 'boolean') {
      const attrs = { class: 'check cfg-check' };
      if (advanced) attrs.dataset = { advanced: '1' };
      return h('label', attrs,
        h('input', { type: 'checkbox', dataset: { cfgKey: key, cfgType: 'bool' }, checked: value }),
        h('span', { text: label }),
        hint ? h('span', { class: 'hint', text: hint }) : null);
    }
    const isNumber = typeof value === 'number';
    const attrs = {
      type: isNumber ? 'number' : 'text',
      dataset: { cfgKey: key, cfgType: isNumber ? 'number' : 'string' },
      value: value === null || value === undefined ? '' : String(value),
      autocomplete: 'off',
      spellcheck: 'false',
    };
    if (advanced) attrs.dataset.advanced = '1';
    if (isNumber) { attrs.step = '1'; attrs.inputmode = 'numeric'; }
    if (placeholder) attrs.placeholder = placeholder;
    const bounds = CONFIG_BOUNDS[key];
    if (bounds) {
      attrs.min = String(bounds[0]);
      if (bounds[1] !== null) attrs.max = String(bounds[1]);
    }
    const labelAttrs = { class: 'cfg-field' };
    if (advanced) labelAttrs.dataset = { advanced: '1' };
    return h('label', labelAttrs,
      h('span', { class: 'cfg-label', text: label }),
      h('input', attrs),
      hint ? h('span', { class: 'hint', text: hint }) : null);
  }

  function renderConfigureForm(entry) {
    const kind = String(entry.kind || '');
    const defaults = entry.defaults && typeof entry.defaults === 'object' ? entry.defaults : {};
    const keys = Object.keys(defaults);
    return h('form', { class: 'card cfg-card', dataset: { kind }, autocomplete: 'off', novalidate: true },
      h('div', { class: 'cfg-summary' },
        h('span', { class: 'cfg-title', text: CONFIGURE_TITLES[kind] || ('Configure Source - ' + kind) }),
        h('span', { class: 'tag', text: kind }),
        h('span', { class: 'chip', dataset: { cfgRole: 'mode' }, text: 'new' })),
      h('p', { class: 'muted cfg-note', text: CONFIGURE_NOTES[kind] || '' }),
      h('div', { class: 'cfg-groups' },
        h('fieldset', { class: 'cfg-group' },
          h('legend', { text: 'Identity' }),
          h('div', { class: 'cfg-grid' },
            h('label', { class: 'cfg-field' },
              h('span', { class: 'cfg-label', text: 'Name' }),
              h('input', { type: 'text', dataset: { cfgName: '1' }, placeholder: kind + ' 1', maxlength: '120', autocomplete: 'off' }),
              h('span', { class: 'hint', text: 'Unique source name; prohibited characters are rejected.' })))),
        h('fieldset', { class: 'cfg-group' },
          h('legend', { text: 'Configuration' }),
          h('div', { class: 'cfg-grid' }, keys.map((key) => configInputField(key, defaults[key]))))),
      h('div', { class: 'form-actions' },
        h('button', { class: 'btn primary', type: 'submit', dataset: { cfgSubmit: '1' } }, 'Create ' + kind + ' source'),
        h('button', { class: 'btn ghost', type: 'button', dataset: { cfgCancel: '1' }, hidden: true }, 'Cancel edit'),
        h('span', { class: 'form-note', dataset: { cfgNote: '1' }, text: 'POST /api/source-defs' })));
  }

  function renderConfigureSources() {
    els.configureSources.replaceChildren();
    if (state.sourceTypes.length === 0) {
      els.configureSources.appendChild(h('p', { class: 'muted', text: 'No source types reported by the API.' }));
      applyAdvancedMode();
      return;
    }
    append(els.configureSources, state.sourceTypes.map((entry) => renderConfigureForm(entry)));
    applyAdvancedMode();
  }

  function renderSources() {
    els.sourcesCount.textContent = plural(state.sourceTypes.length, 'kind');
    fillKv(els.srtDefaults, state.srtDefaults, 'No SRT defaults reported');
    els.sourcesGrid.replaceChildren(...state.sourceTypes.map((entry) => {
      const kind = entry.kind || '?';
      const defaults = entry.defaults && typeof entry.defaults === 'object' ? entry.defaults : {};
      const dl = h('dl', { class: 'kv' });
      fillKv(dl, defaults, 'No defaults');
      return h('article', { class: 'card' + (kind === 'SRT' ? ' kind-srt' : '') },
        h('div', { class: 'card-head' },
          h('h3', { text: kind }),
          h('span', { class: 'chip', text: plural(Object.keys(defaults).length, 'default') })),
        dl);
    }));
  }

  async function loadSources() {
    try {
      const data = await api('GET', '/api/source-types');
      state.sourceTypes = data && Array.isArray(data.source_types) ? data.source_types : [];
      state.srtDefaults = data && data.srt_defaults ? data.srt_defaults : {};
      hideAlert('load-sources');
      renderSources();
      // Rebuild the Configure Source forms only when the API payload changes, so
      // in-progress edits are not wiped out by the 2 s refresh.
      const signature = JSON.stringify(state.sourceTypes);
      if (signature !== state.sourcesSignature) {
        state.sourcesSignature = signature;
        renderConfigureSources();
      }
    } catch (err) {
      setAlert('load-sources', 'Could not load source types — ' + err.message, 'error');
    }
  }

  /* ----------------------- Source definitions ----------------------- */

  function resetSourceDefForm(form) {
    if (!form) return;
    const kind = form.dataset.kind;
    delete form.dataset.editingId;
    const nameInput = form.querySelector('[data-cfg-name]');
    if (nameInput) nameInput.value = '';
    const entry = state.sourceTypes.find((e) => String(e.kind) === kind);
    const defaults = entry && entry.defaults && typeof entry.defaults === 'object' ? entry.defaults : {};
    for (const key of Object.keys(defaults)) setControlValue(form, key, defaults[key]);
    const mode = form.querySelector('[data-cfg-role="mode"]');
    if (mode) mode.textContent = 'new';
    const submit = form.querySelector('[data-cfg-submit]');
    if (submit) submit.textContent = 'Create ' + kind + ' source';
    const cancel = form.querySelector('[data-cfg-cancel]');
    if (cancel) cancel.hidden = true;
    const note = form.querySelector('[data-cfg-note]');
    if (note) note.textContent = 'POST /api/source-defs';
  }

  function applySourceDefToForm(def) {
    const form = Array.from(els.configureSources.querySelectorAll('form.cfg-card'))
      .find((f) => f.dataset.kind === def.kind);
    if (!form) {
      setAlert('msg-source-defs', 'No Configure Source form exists for kind ' + def.kind + '.', 'error');
      return;
    }
    resetSourceDefForm(form);
    form.dataset.editingId = String(def.id);
    const nameInput = form.querySelector('[data-cfg-name]');
    if (nameInput) nameInput.value = def.name;
    const cfg = def.config && typeof def.config === 'object' ? def.config : {};
    for (const key of Object.keys(cfg)) setControlValue(form, key, cfg[key]);
    const mode = form.querySelector('[data-cfg-role="mode"]');
    if (mode) mode.textContent = 'editing #' + def.id;
    const submit = form.querySelector('[data-cfg-submit]');
    if (submit) submit.textContent = 'Update source #' + def.id;
    const cancel = form.querySelector('[data-cfg-cancel]');
    if (cancel) cancel.hidden = false;
    const note = form.querySelector('[data-cfg-note]');
    if (note) note.textContent = 'PUT /api/source-defs/' + def.id;
    setAlert('msg-source-defs', 'Editing "' + def.name + '" (#' + def.id + ', ' + def.kind + '). Change fields and press Update source #' + def.id + '.', 'ok');
    if (typeof form.scrollIntoView === 'function') form.scrollIntoView({ block: 'center' });
    if (nameInput) nameInput.focus();
  }

  async function submitSourceDefForm(form) {
    const kind = form.dataset.kind;
    const nameInput = form.querySelector('[data-cfg-name]');
    const name = nameInput ? nameInput.value.trim() : '';
    if (!name) {
      setAlert('msg-source-defs', 'Source name is required for ' + kind + '.', 'error');
      return;
    }
    const config = {};
    const bad = [];
    for (const input of form.querySelectorAll('[data-cfg-key]')) {
      const key = input.dataset.cfgKey;
      const type = input.dataset.cfgType;
      if (type === 'bool') config[key] = Boolean(input.checked);
      else if (type === 'number') {
        const raw = input.value.trim();
        if (raw === '' || !/^-?\d+$/.test(raw)) { bad.push(CONFIG_LABELS[key] || key); continue; }
        const n = Number(raw);
        const bounds = CONFIG_BOUNDS[key];
        if (bounds && (n < bounds[0] || (bounds[1] !== null && n > bounds[1]))) {
          setAlert('msg-source-defs', (CONFIG_LABELS[key] || key) + ' must be between ' + bounds[0] + ' and ' + (bounds[1] === null ? '…' : bounds[1]) + '.', 'error');
          return;
        }
        config[key] = n;
      } else config[key] = input.value;
    }
    if (bad.length) {
      setAlert('msg-source-defs', 'These fields must be whole numbers: ' + bad.join(', ') + '.', 'error');
      return;
    }
    if (kind === 'SRT' && typeof config.flow_control_packets === 'number' && typeof config.buffer_bytes === 'number' &&
        config.flow_control_packets * 1472 <= config.buffer_bytes) {
      setAlert('msg-source-defs', 'SRT flow control × 1472 must exceed the buffer size (flow control × 1472 = ' + (config.flow_control_packets * 1472) + ' ≤ ' + config.buffer_bytes + ').', 'error');
      return;
    }
    const editingId = form.dataset.editingId;
    const payload = { name, kind, config };
    const submit = form.querySelector('[data-cfg-submit]');
    if (submit) submit.disabled = true;
    try {
      const res = editingId
        ? await api('PUT', '/api/source-defs/' + encodeURIComponent(editingId), payload)
        : await api('POST', '/api/source-defs', payload);
      setAlert('msg-source-defs', 'Source definition #' + res.id + ' "' + res.source_def.name + '" (' + res.source_def.kind + ') ' + (editingId ? 'updated' : 'created') + '.', 'ok');
      resetSourceDefForm(form);
      await loadSourceDefs();
    } catch (err) {
      setAlert('msg-source-defs', (editingId ? 'Update' : 'Create') + ' source failed — ' + err.message, 'error');
    } finally {
      if (submit) submit.disabled = false;
    }
  }

  function renderSourceDefs() {
    els.sourceDefsCount.textContent = state.sourceDefs.length + ' saved';
    els.sourceDefsBody.replaceChildren();
    if (state.sourceDefs.length === 0) {
      els.sourceDefsBody.appendChild(emptyRow(5, 'No saved source definitions yet. Create one under Configure Source.'));
      return;
    }
    append(els.sourceDefsBody, state.sourceDefs.map((def) => {
      const cfg = def.config && typeof def.config === 'object' ? def.config : {};
      const summary = Object.entries(cfg).map(([k, v]) => k + '=' + fmtValue(v)).join(' · ');
      const id = String(def.id);
      return h('tr', null,
        h('td', { class: 'mono', text: '#' + id }),
        h('td', { class: 'strong', text: def.name }),
        h('td', null, h('span', { class: 'tag', text: def.kind })),
        h('td', { class: 'mono cfg-summary-text', text: summary || '—' }),
        h('td', null, h('div', { class: 'row-actions' },
          h('button', { class: 'btn sm action-edit', type: 'button', dataset: { action: 'edit', id }, title: 'Edit source definition #' + id }, 'Edit'),
          h('button', { class: 'btn sm danger action-delete', type: 'button', dataset: { action: 'delete', id }, title: 'Delete source definition #' + id }, 'Delete'))));
    }));
  }

  async function loadSourceDefs() {
    try {
      const data = await api('GET', '/api/source-defs');
      state.sourceDefs = data && Array.isArray(data.source_defs) ? data.source_defs : [];
      hideAlert('load-source-defs');
      renderSourceDefs();
    } catch (err) {
      setAlert('load-source-defs', 'Could not load source definitions — ' + err.message, 'error');
    }
  }

  function bindSourceDefs() {
    els.configureSources.addEventListener('submit', (ev) => {
      const form = ev.target instanceof Element ? ev.target.closest('form.cfg-card') : null;
      if (!form) return;
      ev.preventDefault();
      submitSourceDefForm(form);
    });
    els.configureSources.addEventListener('click', (ev) => {
      const cancel = closestFromEvent(ev, '[data-cfg-cancel]');
      if (!cancel) return;
      const form = cancel.closest('form.cfg-card');
      if (form) {
        resetSourceDefForm(form);
        setAlert('msg-source-defs', 'Edit cancelled.', 'ok');
      }
    });
    els.sourceDefsBody.addEventListener('click', async (ev) => {
      const btn = closestFromEvent(ev, 'button[data-action]');
      if (!btn || btn.disabled) return;
      const id = Number(btn.dataset.id);
      const def = state.sourceDefs.find((d) => d.id === id);
      if (!def) return;
      if (btn.dataset.action === 'edit') {
        applySourceDefToForm(def);
        return;
      }
      if (btn.dataset.action === 'delete') {
        btn.disabled = true;
        try {
          await api('DELETE', '/api/source-defs/' + encodeURIComponent(id));
          setAlert('msg-source-defs', 'Source definition #' + id + ' "' + def.name + '" deleted.', 'ok');
          const form = Array.from(els.configureSources.querySelectorAll('form.cfg-card'))
            .find((f) => f.dataset.editingId === String(id));
          if (form) resetSourceDefForm(form);
        } catch (err) {
          setAlert('msg-source-defs', 'Delete source definition failed — ' + err.message, 'error');
        }
        await loadSourceDefs();
      }
    });
  }

  /* --------------------------- Live Stores -------------------------- */

  function storeExpiryModeValue(policy) {
    if (!policy || policy.job_expiry_hours === null || policy.job_expiry_hours === undefined) return 'inherit';
    return Number(policy.job_expiry_hours) === 0 ? 'disabled' : 'custom';
  }

  function resetStoreForm() {
    state.storesEditingName = null;
    if (!els.storeForm) return;
    els.storeForm.reset();
    els.storeName.disabled = false;
    els.storeEnabled.checked = true;
    els.storeExpiryMode.value = 'inherit';
    els.storeExpiryHours.value = '24';
    els.storeBatchLimit.value = '100';
    els.storePurgePolicy.value = 'ExpiredOnly';
    els.storeAutoCleanup.checked = false;
    if (els.storeFormTitle) els.storeFormTitle.textContent = t('Add Live Store');
    if (els.storeFormMode) els.storeFormMode.textContent = 'POST /api/stores';
    if (els.storeSubmit) els.storeSubmit.textContent = t('Add Store');
    if (els.storeCancelEdit) els.storeCancelEdit.hidden = true;
  }

  function fillStoreForm(s) {
    state.storesEditingName = s.name;
    els.storeName.value = s.name;
    els.storeName.disabled = true;
    els.storeLocation.value = s.location || '';
    els.storeAlias.value = s.alias || '';
    els.storeUsed.value = typeof s.used_pct === 'number' ? String(s.used_pct) : '0';
    els.storeEnabled.checked = s.enabled !== false;
    const policy = s.policy || {};
    els.storeExpiryMode.value = storeExpiryModeValue(policy);
    els.storeExpiryHours.value = String(policy.job_expiry_hours === null || policy.job_expiry_hours === undefined ? (s.effective_expiry_hours === undefined ? 24 : s.effective_expiry_hours) : policy.job_expiry_hours);
    els.storeBatchLimit.value = String(policy.cleanup_batch_limit || 100);
    els.storePurgePolicy.value = policy.purge_policy || 'ExpiredOnly';
    els.storeAutoCleanup.checked = Boolean(policy.auto_cleanup);
    if (els.storeFormTitle) els.storeFormTitle.textContent = t('Edit Live Store');
    if (els.storeFormMode) els.storeFormMode.textContent = 'PUT /api/stores/' + s.name;
    if (els.storeSubmit) els.storeSubmit.textContent = t('Save Store');
    if (els.storeCancelEdit) els.storeCancelEdit.hidden = false;
    if (els.storeForm && typeof els.storeForm.scrollIntoView === 'function') els.storeForm.scrollIntoView({ block: 'nearest' });
  }

  function storePolicyPayload() {
    const mode = els.storeExpiryMode.value;
    let expiry = null;
    if (mode === 'disabled') expiry = 0;
    else if (mode === 'custom') {
      const h = Number(els.storeExpiryHours.value);
      if (!Number.isInteger(h) || h < 0 || h > 8760) return { error: t('Custom expiry hours must be an integer between 0 and 8760.') };
      expiry = h;
    }
    const batch = Number(els.storeBatchLimit.value);
    if (!Number.isInteger(batch) || batch < 1 || batch > 1000) return { error: t('Cleanup batch limit must be an integer between 1 and 1000.') };
    return { policy: { job_expiry_hours: expiry, auto_cleanup: els.storeAutoCleanup.checked, cleanup_batch_limit: batch, purge_policy: els.storePurgePolicy.value } };
  }

  function formatStorePolicy(s) {
    const p = s.policy || {};
    const expiry = p.job_expiry_hours === null || p.job_expiry_hours === undefined ? t('inherit') : (Number(p.job_expiry_hours) === 0 ? t('off') : p.job_expiry_hours + ' h');
    return t('expiry {0} · {1} · batch {2} · auto {3}', [expiry, p.purge_policy || 'ExpiredOnly', p.cleanup_batch_limit || 100, p.auto_cleanup ? t('on') : t('off')]);
  }

  function renderStores() {
    const list = state.stores;
    els.storesCount.textContent = plural(list.length, 'store');
    els.storesBody.replaceChildren();
    if (list.length === 0) {
      els.storesBody.appendChild(emptyRow(10, t('No Live Stores yet. Add one above.')));
      return;
    }
    append(els.storesBody, list.map((s) => {
      const used = typeof s.used_pct === 'number' ? s.used_pct : 0;
      const stateName = String(s.disk_state || 'Ok');
      const th = state.storeThresholds;
      const thText = th ? 'warn ' + th.warn_pct + '% / critical ' + th.critical_pct + '%' : 'default thresholds';
      const cleanup = s.cleanup || {};
      const terminal = s.terminal_jobs === undefined ? 0 : s.terminal_jobs;
      const expired = s.expired_terminal_jobs === undefined ? 0 : s.expired_terminal_jobs;
      return h('tr', null,
        h('td', { class: 'strong', text: s.name }),
        h('td', { class: 'mono', text: s.location }),
        h('td', { class: 'mono', text: s.alias ? s.alias : '—' }),
        h('td', null, h('span', { class: 'tag', text: s.enabled ? t('Enabled') : t('Disabled') })),
        h('td', { class: 'mono', text: String(used) + '%' }),
        h('td', null, h('span', { class: 'badge disk-' + stateName.toLowerCase(), title: 'disk_state ' + stateName + ' at ' + used + '% used (' + thText + ')', text: t(stateName) })),
        h('td', { class: 'mono', text: formatStorePolicy(s) + ' · ' + t('effective {0}', [s.effective_expiry_hours === undefined ? '—' : s.effective_expiry_hours + ' h']) }),
        h('td', { class: 'mono', text: t('{0} terminal · {1} expired', [terminal, expired]) }),
        h('td', { class: 'mono', text: t('{0} runs · {1} purged', [cleanup.total_runs || 0, cleanup.total_purged || 0]) }),
        h('td', null, h('div', { class: 'row-actions compact-actions' },
          h('button', { class: 'btn sm', type: 'button', dataset: { action: 'edit', name: s.name }, title: 'Edit Live Store ' + s.name }, t('Edit')),
          h('button', { class: 'btn sm', type: 'button', dataset: { action: 'status', name: s.name }, title: 'Show status and cleanup history for ' + s.name }, t('Status')),
          h('button', { class: 'btn sm', type: 'button', dataset: { action: 'preview', name: s.name }, title: 'Preview cleanup selection (dry run) for ' + s.name }, t('Preview')),
          h('button', { class: 'btn sm', type: 'button', dataset: { action: 'cleanup', name: s.name }, title: 'Run manual cleanup for ' + s.name }, t('Cleanup')),
          h('button', { class: 'btn sm danger action-delete', type: 'button', dataset: { action: 'delete', name: s.name }, title: 'Delete Live Store ' + s.name }, t('Delete')))));
    }));
    if (state.storeDetailName) renderStoreDetail();
  }

  function renderStoreDetail() {
    const detail = state.storeDetail;
    if (!state.storeDetailName) {
      if (els.storeDetailTitle) els.storeDetailTitle.textContent = t('Store status & cleanup');
      if (els.storeDetailChip) els.storeDetailChip.textContent = t('select a store');
      if (els.storeDetailBody) els.storeDetailBody.replaceChildren(h('dt', { text: '—' }), h('dd', { class: 'muted', text: t('No store selected.') }));
      if (els.storeCleanupWrap) els.storeCleanupWrap.hidden = true;
      if (els.storeCleanupResult) els.storeCleanupResult.hidden = true;
      return;
    }
    const store = detail && detail.store ? detail.store : null;
    const name = state.storeDetailName;
    if (els.storeDetailTitle) els.storeDetailTitle.textContent = t('Store status & cleanup — {0}', [name]);
    if (els.storeDetailChip) els.storeDetailChip.textContent = store ? (store.disk_state || 'Ok') + ' · ' + (store.used_pct === undefined ? 0 : store.used_pct) + '%' : name;
    if (!els.storeDetailBody) return;
    els.storeDetailBody.replaceChildren();
    if (!store) {
      els.storeDetailBody.appendChild(h('dt', { text: '—' }));
      els.storeDetailBody.appendChild(h('dd', { class: 'muted', text: t('No store selected.') }));
      if (els.storeCleanupWrap) els.storeCleanupWrap.hidden = true;
      return;
    }
    const policy = store.policy || {};
    const expiry = detail.expiry || {};
    const stats = detail.cleanup || store.cleanup || {};
    const preview = detail.cleanup_preview || {};
    const rows = [
      [t('Name'), store.name],
      [t('Location'), store.location],
      [t('Alias'), store.alias || '—'],
      [t('Enabled'), store.enabled ? t('Enabled') : t('Disabled')],
      [t('Reported usage'), String(store.used_pct === undefined ? 0 : store.used_pct) + '% · ' + t(store.disk_state || 'Ok')],
      [t('Purge policy'), String(policy.purge_policy || 'ExpiredOnly')],
      [t('Cleanup batch limit'), String(policy.cleanup_batch_limit || 100)],
      [t('Automatic cleanup'), policy.auto_cleanup ? t('on') : t('off')],
      [t('Job expiry override'), policy.job_expiry_hours === null || policy.job_expiry_hours === undefined ? t('inherit global') : t('{0} hours', [policy.job_expiry_hours])],
      [t('Effective expiry'), expiry.effective_expiry_hours === undefined ? t('—') : (Number(expiry.effective_expiry_hours) === 0 ? t('disabled (0 hours)') : t('{0} hours', [expiry.effective_expiry_hours]))],
      [t('Terminal jobs / expired'), String(store.terminal_jobs === undefined ? 0 : store.terminal_jobs) + ' / ' + String(store.expired_terminal_jobs === undefined ? 0 : store.expired_terminal_jobs)],
      [t('Cleanup runs / total purged'), String(stats.total_runs || 0) + ' / ' + String(stats.total_purged || 0)],
      [t('Last cleanup'), stats.last_cleanup_secs ? new Date(Number(stats.last_cleanup_secs) * 1000).toLocaleString() : '—'],
      [t('Eligible now (expired / pressure)'), String(preview.expired_count || 0) + ' / ' + String(preview.pressure_count || 0)],
    ];
    for (const [k, v] of rows) {
      els.storeDetailBody.appendChild(h('dt', { text: k }));
      els.storeDetailBody.appendChild(h('dd', { text: String(v) }));
    }
    const history = Array.isArray(stats.history) ? stats.history : [];
    if (els.storeCleanupHistory) {
      els.storeCleanupHistory.replaceChildren();
      if (history.length === 0) {
        els.storeCleanupHistory.appendChild(emptyRow(8, t('No cleanup runs recorded yet.')));
      } else {
        append(els.storeCleanupHistory, history.map((r) => h('tr', null,
          h('td', { class: 'mono', text: r.at_secs ? new Date(Number(r.at_secs) * 1000).toLocaleString() : '—' }),
          h('td', { text: r.mode || '—' }),
          h('td', { class: 'mono', text: String(r.purged || 0) }),
          h('td', { class: 'mono', text: String(r.expired_purged || 0) }),
          h('td', { class: 'mono', text: String(r.pressure_purged || 0) }),
          h('td', { class: 'mono', text: String(r.remaining_terminal || 0) }),
          h('td', { class: 'mono', text: String(r.batch_limit || 0) }),
          h('td', { text: r.disk_state || '—' }))));
      }
      if (els.storeCleanupWrap) els.storeCleanupWrap.hidden = false;
    }
    const result = state.storeCleanupResult;
    if (els.storeCleanupResult) {
      if (result) {
        els.storeCleanupResult.hidden = false;
        els.storeCleanupResult.textContent = JSON.stringify(result, null, 2);
      } else {
        els.storeCleanupResult.hidden = true;
        els.storeCleanupResult.textContent = '';
      }
    }
  }

  async function loadStoreDetail(name, keepResult) {
    if (!name) return;
    try {
      const detail = await api('GET', '/api/stores/' + encodeURIComponent(name));
      if (state.storeDetailName === name) {
        state.storeDetail = detail;
        if (!keepResult) state.storeCleanupResult = null;
        renderStoreDetail();
      }
    } catch (err) {
      if (state.storeDetailName === name) {
        state.storeDetail = null;
        renderStoreDetail();
      }
    }
  }

  async function loadStores() {
    try {
      const data = await api('GET', '/api/stores');
      state.stores = data && Array.isArray(data.stores) ? data.stores : [];
      state.storeThresholds = data && data.thresholds ? data.thresholds : null;
      hideAlert('load-stores');
      renderStores();
      if (state.storeDetailName && state.stores.some((s) => s.name === state.storeDetailName)) {
        await loadStoreDetail(state.storeDetailName, true);
      }
    } catch (err) {
      setAlert('load-stores', 'Could not load Live Stores — ' + err.message, 'error');
    }
  }

  function bindStores() {
    if (!els.storeForm) return;
    els.storeForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const editing = state.storesEditingName;
      const name = els.storeName.value.trim();
      const location = els.storeLocation.value.trim();
      const alias = els.storeAlias.value.trim();
      const usedRaw = els.storeUsed.value.trim();
      const used = usedRaw === '' ? 0 : Number(usedRaw);
      if (!name || !location) {
        setAlert('msg-store', t('Live Store name and location are required.'), 'error');
        return;
      }
      if (!Number.isFinite(used) || used < 0 || used > 100) {
        setAlert('msg-store', t('Disk used % must be a number between 0 and 100.'), 'error');
        return;
      }
      const pol = storePolicyPayload();
      if (pol.error) {
        setAlert('msg-store', pol.error, 'error');
        return;
      }
      const payload = editing
        ? { location, alias: alias || null, enabled: Boolean(els.storeEnabled.checked), policy: pol.policy }
        : { name, location, alias, enabled: Boolean(els.storeEnabled.checked), used_pct: used, policy: pol.policy };
      if (els.storeSubmit) els.storeSubmit.disabled = true;
      try {
        let res;
        if (editing) {
          res = await api('PUT', '/api/stores/' + encodeURIComponent(editing), payload);
          await api('POST', '/api/stores/' + encodeURIComponent(editing) + '/usage', { used_pct: used });
          const store = res && res.store ? res.store : { name: editing };
          setAlert('msg-store', t('Live Store "{0}" updated · disk state {1} ({2}% used).', [store.name || editing, store.disk_state || 'Ok', store.used_pct === undefined ? used : store.used_pct]), 'ok');
          if (state.storeDetailName === editing) await loadStoreDetail(editing, true);
        } else {
          res = await api('POST', '/api/stores', payload);
          const store = res && res.store ? res.store : {};
          setAlert('msg-store', t('Live Store "{0}" added · disk state {1} ({2}% used).', [store.name || name, store.disk_state || 'Ok', store.used_pct === undefined ? used : store.used_pct]), 'ok');
        }
        resetStoreForm();
      } catch (err) {
        setAlert('msg-store', editing ? t('Save Live Store failed — {0}', [err.message]) : t('Add Live Store failed — {0}', [err.message]), 'error');
      } finally {
        if (els.storeSubmit) els.storeSubmit.disabled = false;
      }
      await loadStores();
    });
    if (els.storeCancelEdit) {
      els.storeCancelEdit.addEventListener('click', () => {
        resetStoreForm();
        hideAlert('msg-store');
      });
    }
    els.storesBody.addEventListener('click', async (ev) => {
      const btn = closestFromEvent(ev, 'button[data-action]');
      if (!btn || btn.disabled) return;
      const name = btn.dataset.name || '';
      const action = btn.dataset.action;
      const store = state.stores.find((s) => s.name === name);
      if (action === 'edit') {
        if (store) fillStoreForm(store);
        hideAlert('msg-store');
        return;
      }
      if (action === 'status') {
        state.storeDetailName = name;
        state.storeDetail = null;
        state.storeCleanupResult = null;
        renderStoreDetail();
        await loadStoreDetail(name, false);
        hideAlert('msg-store-detail');
        return;
      }
      if (action === 'preview') {
        btn.disabled = true;
        try {
          const res = await api('POST', '/api/stores/' + encodeURIComponent(name) + '/cleanup', { dry_run: true });
          state.storeDetailName = name;
          state.storeCleanupResult = res;
          setAlert('msg-store-detail', t('Cleanup preview: {0} candidate(s) ({1} expired, {2} pressure), nothing removed.', [res.candidates ? res.candidates.length : 0, res.expired_candidates || 0, res.pressure_candidates || 0]), 'ok');
          await loadStoreDetail(name, true);
          await loadStores();
        } catch (err) {
          setAlert('msg-store-detail', t('Cleanup preview failed — {0}', [err.message]), 'error');
        } finally {
          btn.disabled = false;
        }
        return;
      }
      if (action === 'cleanup') {
        showConfirm(t('Clean up Live Store?'), t('Purge eligible terminal job records for "{0}" now? This records a cleanup run and cannot be undone.', [name]), t('Clean Up'), async () => {
          try {
            const res = await api('POST', '/api/stores/' + encodeURIComponent(name) + '/cleanup', {});
            state.storeDetailName = name;
            state.storeCleanupResult = res;
            setAlert('msg-store-detail', t('Cleanup finished: {0} job(s) purged ({1} expired, {2} pressure), {3} terminal remaining.', [res.purged || 0, res.expired_purged || 0, res.pressure_purged || 0, res.remaining_terminal || 0]), 'ok');
            await loadStoreDetail(name, true);
            await loadStores();
          } catch (err) {
            setAlert('msg-store-detail', t('Cleanup failed — {0}', [err.message]), 'error');
          }
        });
        return;
      }
      if (action === 'delete') {
        showConfirm(t('Delete Live Store?'), t('Delete Live Store "{0}"? Its reported usage, policy and cleanup history are removed.', [name]), t('Delete'), async () => {
          try {
            await api('DELETE', '/api/stores/' + encodeURIComponent(name));
            setAlert('msg-store', t('Live Store "{0}" deleted.', [name]), 'ok');
            if (state.storesEditingName === name) resetStoreForm();
            if (state.storeDetailName === name) {
              state.storeDetailName = null;
              state.storeDetail = null;
              state.storeCleanupResult = null;
              renderStoreDetail();
            }
          } catch (err) {
            setAlert('msg-store', t('Delete Live Store failed — {0}', [err.message]), 'error');
          }
          await loadStores();
        });
      }
    });
  }

  /* ---------------------- Settings + Live Stream -------------------- */

  function setIdleValue(el, value) {
    if (!el) return;
    if (document.activeElement === el || el.dataset.dirty === '1') return;
    if (el.value !== value) el.value = value;
  }

  function setCheckboxIdle(el, checked) {
    if (!el) return;
    if (document.activeElement === el || el.dataset.dirty === '1') return;
    el.checked = Boolean(checked);
  }

  function syncSettingsInputs() {
    const s = state.settings;
    if (!s) return;
    const t = s.thresholds && typeof s.thresholds === 'object' ? s.thresholds : {};
    setIdleValue(els.settingsLiveUrl, s.live_stream_url || '');
    setIdleValue(els.settingsWarn, t.warn_pct === undefined ? '' : String(t.warn_pct));
    setIdleValue(els.settingsCritical, t.critical_pct === undefined ? '' : String(t.critical_pct));
    setIdleValue(els.settingsExpiry, t.job_expiry_hours === undefined ? '' : String(t.job_expiry_hours));
    setIdleValue(els.liveStreamUrl, s.live_stream_url || '');
    const net = s.network && typeof s.network === 'object' ? s.network : {};
    setIdleValue(els.settingsRtmpPort, net.rtmp_port === undefined ? '' : String(net.rtmp_port));
    setIdleValue(els.settingsPreviewMin, net.preview_port_min === undefined ? '' : String(net.preview_port_min));
    setIdleValue(els.settingsPreviewMax, net.preview_port_max === undefined ? '' : String(net.preview_port_max));
    const p = s.preferences && typeof s.preferences === 'object' ? s.preferences : {};
    setCheckboxIdle(els.prefConfirmStart, p.confirm_before_start === true);
    setCheckboxIdle(els.prefConfirmStop, p.confirm_before_stop === true);
    setCheckboxIdle(els.prefImmediateStart, p.immediate_ganged_start !== false);
    setCheckboxIdle(els.prefImmediateStop, p.immediate_ganged_stop !== false);
    const n = s.notifications && typeof s.notifications === 'object' ? s.notifications : {};
    setCheckboxIdle(els.notifEnabled, n.enabled !== false);
    setIdleValue(els.notifDrive, n.file_drive || '');
    const setPair = (highEl, critEl, pair) => {
      const pairObj = pair && typeof pair === 'object' ? pair : {};
      setIdleValue(highEl, pairObj.high === undefined ? '' : String(pairObj.high));
      setIdleValue(critEl, pairObj.critical === undefined ? '' : String(pairObj.critical));
    };
    setPair(els.notifDiskHigh, els.notifDiskCrit, n.disk);
    setPair(els.notifCpuHigh, els.notifCpuCrit, n.cpu);
    setPair(els.notifGpuUtilHigh, els.notifGpuUtilCrit, n.gpu_util);
    setPair(els.notifGpuMemHigh, els.notifGpuMemCrit, n.gpu_memory);
    setPair(els.notifMemHigh, els.notifMemCrit, n.memory);
    setPair(els.notifNicHigh, els.notifNicCrit, n.nic);
  }

  function renderLiveStream() {
    const s = state.settings;
    if (!s) {
      els.liveStreamState.textContent = 'Unavailable';
      return;
    }
    const url = typeof s.live_stream_url === 'string' ? s.live_stream_url : '';
    const valid = /^https?:\/\//i.test(url);
    els.liveStreamState.textContent = valid ? 'Configured' : 'Not configured';
    els.liveStreamInfo.replaceChildren(
      h('dt', { text: 'Live Stream URL' }),
      h('dd', null, url ? h('code', { text: url }) : h('span', { class: 'muted', text: '—' })),
      h('dt', { text: 'Managed by' }), h('dd', { text: 'OpenCapture Stream' }),
      h('dt', { text: 'Default' }), h('dd', null, h('code', { text: 'localhost:8089' })));
    if (valid) {
      els.liveStreamOpen.href = url;
      els.liveStreamOpen.removeAttribute('aria-disabled');
    } else {
      els.liveStreamOpen.removeAttribute('href');
      els.liveStreamOpen.setAttribute('aria-disabled', 'true');
    }
  }

  async function loadSettings() {
    try {
      const data = await api('GET', '/api/settings');
      state.settings = data || null;
      hideAlert('load-stream');
      hideAlert('load-settings');
      syncSettingsInputs();
      renderLiveStream();
      applySettingsToControls();
      renderResourceStatus();
    } catch (err) {
      setAlert('load-stream', 'Could not load settings — ' + err.message, 'error');
      setAlert('load-settings', 'Could not load settings — ' + err.message, 'error');
    }
  }

  const DIRTY_SETTINGS_ELS = () => [
    els.settingsLiveUrl, els.settingsWarn, els.settingsCritical, els.settingsExpiry,
    els.liveStreamUrl, els.settingsRtmpPort, els.settingsPreviewMin, els.settingsPreviewMax,
    els.prefConfirmStart, els.prefConfirmStop, els.prefImmediateStart, els.prefImmediateStop,
    els.notifEnabled, els.notifDrive, els.notifDiskHigh, els.notifDiskCrit, els.notifCpuHigh,
    els.notifCpuCrit, els.notifGpuUtilHigh, els.notifGpuUtilCrit, els.notifGpuMemHigh,
    els.notifGpuMemCrit, els.notifMemHigh, els.notifMemCrit, els.notifNicHigh, els.notifNicCrit,
  ];

  async function saveSettings(payload, msgId, okText) {
    try {
      const data = await api('POST', '/api/settings', payload);
      state.settings = data || null;
      for (const el of DIRTY_SETTINGS_ELS()) {
        if (el) delete el.dataset.dirty;
      }
      syncSettingsInputs();
      renderLiveStream();
      applySettingsToControls();
      setAlert(msgId, okText, 'ok');
      await loadStores();
      await loadResourceStatus();
      return true;
    } catch (err) {
      setAlert(msgId, 'Save settings failed — ' + err.message, 'error');
      return false;
    }
  }

  function readThresholdInputs(highEl, critEl, label, max) {
    const highRaw = highEl ? highEl.value.trim() : '';
    const critRaw = critEl ? critEl.value.trim() : '';
    const high = Number(highRaw);
    const crit = Number(critRaw);
    if (highRaw === '' || critRaw === '' || !Number.isFinite(high) || !Number.isFinite(crit)) {
      return { error: label + ' thresholds must be numbers.' };
    }
    if (high < 1 || high > max || crit < 1 || crit > max) {
      return { error: label + ' thresholds must be between 1 and ' + max + '%.' };
    }
    if (high >= crit) {
      return { error: label + ' high threshold must be lower than the critical threshold.' };
    }
    return { pair: { high, critical: crit } };
  }

  function bindLiveStream() {
    for (const el of DIRTY_SETTINGS_ELS()) {
      if (el) el.addEventListener('input', () => { el.dataset.dirty = '1'; });
    }
    for (const el of [els.advancedModeToggle, els.settingsAdvancedMode]) {
      if (el) el.addEventListener('change', () => {
        state.advancedMode = el.checked;
        applyAdvancedMode();
      });
    }
    els.streamForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const url = els.liveStreamUrl.value.trim();
      if (!url) {
        setAlert('msg-stream', 'Live Stream URL is required.', 'error');
        return;
      }
      if (!/^https?:\/\//i.test(url)) {
        setAlert('msg-stream', 'Live Stream URL must be an HTTP or HTTPS address including the scheme.', 'error');
        return;
      }
      const submit = els.streamForm.querySelector('button[type="submit"]');
      if (submit) submit.disabled = true;
      await saveSettings({ live_stream_url: url }, 'msg-stream', 'Live Stream URL saved: ' + url + '.');
      if (submit) submit.disabled = false;
    });
    els.settingsForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const live = els.settingsLiveUrl.value.trim();
      const warnRaw = els.settingsWarn.value.trim();
      const critRaw = els.settingsCritical.value.trim();
      const expRaw = els.settingsExpiry.value.trim();
      const warn = Number(warnRaw);
      const crit = Number(critRaw);
      const exp = Number(expRaw);
      if (!live) {
        setAlert('msg-settings', 'Live Stream URL is required.', 'error');
        return;
      }
      if (warnRaw === '' || !Number.isInteger(warn) || warn < 1 || warn > 100 ||
          critRaw === '' || !Number.isInteger(crit) || crit < 1 || crit > 100) {
        setAlert('msg-settings', 'Warning and critical thresholds must be whole numbers between 1 and 100.', 'error');
        return;
      }
      if (warn >= crit) {
        setAlert('msg-settings', 'Warning threshold must be lower than the critical threshold.', 'error');
        return;
      }
      if (expRaw === '' || !Number.isInteger(exp) || exp < 0) {
        setAlert('msg-settings', 'Job expiry must be a whole number of hours (0 disables expiry).', 'error');
        return;
      }
      const rtmpRaw = els.settingsRtmpPort.value.trim();
      const pminRaw = els.settingsPreviewMin.value.trim();
      const pmaxRaw = els.settingsPreviewMax.value.trim();
      const rtmp = Number(rtmpRaw);
      const pmin = Number(pminRaw);
      const pmax = Number(pmaxRaw);
      for (const [label, val] of [['RTMP listener port', rtmp], ['Preview range start', pmin], ['Preview range end', pmax]]) {
        if (!Number.isInteger(val) || val < 1 || val > 65535) {
          setAlert('msg-settings', label + ' must be a whole number between 1 and 65535.', 'error');
          return;
        }
      }
      if (pmin > pmax) {
        setAlert('msg-settings', 'Preview port range start must not exceed the range end.', 'error');
        return;
      }
      const submit = els.settingsForm.querySelector('button[type="submit"]');
      if (submit) submit.disabled = true;
      await saveSettings(
        {
          live_stream_url: live, warn_pct: warn, critical_pct: crit, job_expiry_hours: exp,
          network: { rtmp_port: rtmp, preview_port_min: pmin, preview_port_max: pmax },
        },
        'msg-settings',
        'Settings saved: thresholds ' + warn + '% / ' + crit + '%, job expiry ' + (exp === 0 ? 'disabled' : exp + ' h') + ', RTMP ' + rtmp + '.'
      );
      if (submit) submit.disabled = false;
    });
    if (els.preferencesForm) {
      els.preferencesForm.addEventListener('submit', async (ev) => {
        ev.preventDefault();
        const submit = els.preferencesForm.querySelector('button[type="submit"]');
        if (submit) submit.disabled = true;
        const payload = {
          preferences: {
            confirm_before_start: els.prefConfirmStart.checked,
            confirm_before_stop: els.prefConfirmStop.checked,
            immediate_ganged_start: els.prefImmediateStart.checked,
            immediate_ganged_stop: els.prefImmediateStop.checked,
          },
        };
        await saveSettings(payload, 'msg-preferences', 'Preferences saved: start prompt ' + (payload.preferences.confirm_before_start ? 'on' : 'off') +
          ', stop prompt ' + (payload.preferences.confirm_before_stop ? 'on' : 'off') +
          ', immediate ganged start ' + (payload.preferences.immediate_ganged_start ? 'enabled' : 'disabled') +
          ', immediate ganged stop ' + (payload.preferences.immediate_ganged_stop ? 'enabled' : 'disabled') + '.');
        if (submit) submit.disabled = false;
      });
    }
    if (els.notificationsForm) {
      els.notificationsForm.addEventListener('submit', async (ev) => {
        ev.preventDefault();
        const drive = els.notifDrive.value.trim();
        if (!drive) {
          setAlert('msg-notifications', 'File Drive is required.', 'error');
          return;
        }
        const pairs = [
          ['Disk', readThresholdInputs(els.notifDiskHigh, els.notifDiskCrit, 'Disk', 100)],
          ['CPU', readThresholdInputs(els.notifCpuHigh, els.notifCpuCrit, 'CPU', 112)],
          ['GPU utilization', readThresholdInputs(els.notifGpuUtilHigh, els.notifGpuUtilCrit, 'GPU utilization', 100)],
          ['GPU memory', readThresholdInputs(els.notifGpuMemHigh, els.notifGpuMemCrit, 'GPU memory', 100)],
          ['Memory', readThresholdInputs(els.notifMemHigh, els.notifMemCrit, 'Memory', 100)],
          ['NIC', readThresholdInputs(els.notifNicHigh, els.notifNicCrit, 'NIC', 100)],
        ];
        const bad = pairs.find(([, res]) => res.error);
        if (bad) {
          setAlert('msg-notifications', bad[1].error, 'error');
          return;
        }
        const notifications = {
          enabled: els.notifEnabled.checked,
          file_drive: drive,
          disk: pairs[0][1].pair,
          cpu: pairs[1][1].pair,
          gpu_util: pairs[2][1].pair,
          gpu_memory: pairs[3][1].pair,
          memory: pairs[4][1].pair,
          nic: pairs[5][1].pair,
        };
        const submit = els.notificationsForm.querySelector('button[type="submit"]');
        if (submit) submit.disabled = true;
        await saveSettings(
          { notifications },
          'msg-notifications',
          'Notification settings saved: ' + (notifications.enabled ? 'enabled' : 'disabled') +
            ', disk ' + notifications.disk.high + '/' + notifications.disk.critical +
            '%, CPU ' + notifications.cpu.high + '/' + notifications.cpu.critical + '% on ' + drive + '.'
        );
        if (submit) submit.disabled = false;
      });
    }
  }

  /* --------------------------- Tape Capture ------------------------- */

  function resetTapeForm() {
    state.tapeEditingId = null;
    els.tapeForm.reset();
    els.tapeOutputs.value = '[]';
    syncSegment(els.tapeTrigger, els.tapeSegment);
    els.tapeFormTitle.textContent = 'New Tape workflow';
    els.tapeFormMode.textContent = 'create';
    els.tapeSubmit.textContent = 'Create Tape workflow';
    els.tapeCancelEdit.hidden = true;
    els.tapeFormNote.textContent = 'POST /api/workflows with actions ["Tape"].';
  }

  function startTapeEdit(wf) {
    state.tapeEditingId = wf.id;
    els.tapeName.value = wf.name || '';
    els.tapeSource.value = wf.source || '';
    const trigger = wf.trigger && typeof wf.trigger === 'object' ? wf.trigger : { kind: wf.trigger || 'Manual' };
    const kind = trigger.kind || 'Manual';
    els.tapeTrigger.value = kind;
    syncSegment(els.tapeTrigger, els.tapeSegment);
    if (kind === 'RecurringSegment') els.tapeSegment.value = String(trigger.segment_minutes || 60);
    els.tapeOutputs.value = JSON.stringify(Array.isArray(wf.outputs) ? wf.outputs : [], null, 2);
    els.tapeFormTitle.textContent = 'Edit Tape workflow #' + wf.id;
    els.tapeFormMode.textContent = 'editing #' + wf.id;
    els.tapeSubmit.textContent = 'Save changes';
    els.tapeCancelEdit.hidden = false;
    els.tapeFormNote.textContent = 'PUT /api/workflows/' + wf.id + ' (actions ["Tape"]).';
    setAlert('msg-tape', 'Editing Tape workflow #' + wf.id + ' "' + wf.name + '".', 'ok');
    if (typeof els.tapeForm.scrollIntoView === 'function') els.tapeForm.scrollIntoView({ block: 'nearest' });
    els.tapeName.focus();
  }

  function selectedTape() {
    return state.tapes.find((t) => t.id === state.selectedTapeId) || null;
  }

  function clipsForTape() {
    const tid = state.selectedTapeId;
    return state.clips.filter((c) => c.tape_id === tid).slice().sort((a, b) => (a.order - b.order) || (a.id - b.id));
  }

  function parseKeyValueLines(text) {
    const out = {};
    for (const raw of String(text || '').split(/\r?\n/)) {
      const line = raw.trim();
      if (!line) continue;
      let idx = line.indexOf(':');
      if (idx === -1) idx = line.indexOf('=');
      if (idx === -1) { out[line] = ''; continue; }
      const key = line.slice(0, idx).trim();
      if (!key) continue;
      out[key] = line.slice(idx + 1).trim();
    }
    return out;
  }

  function formatKeyValueLines(obj) {
    return Object.entries(obj || {}).map(([k, v]) => k + ': ' + v).join('\n');
  }

  function resetClipForm() {
    state.tapeClipEditingId = null;
    if (els.clipForm) els.clipForm.reset();
    if (els.clipPanelMode) els.clipPanelMode.textContent = 'new clip';
    if (els.clipFormNote) els.clipFormNote.textContent = 'POST /api/tape/clips';
    if (els.clipSaveBtn) els.clipSaveBtn.textContent = 'Save Clip';
  }

  function loadClipIntoForm(clip) {
    state.tapeClipEditingId = clip.id;
    els.clipName.value = clip.name || '';
    els.clipMarkIn.value = clip.mark_in || '';
    els.clipMarkOut.value = clip.mark_out || '';
    els.clipDuration.value = clip.duration_secs === null || clip.duration_secs === undefined ? '' : String(clip.duration_secs);
    els.clipDurationLock.checked = Boolean(clip.duration_locked);
    els.clipMetadata.value = formatKeyValueLines(clip.metadata);
    els.clipLog.value = formatKeyValueLines(clip.log);
    els.clipPanelMode.textContent = 'editing #' + clip.id;
    els.clipFormNote.textContent = 'PUT /api/tape/clips/' + clip.id;
    els.clipSaveBtn.textContent = 'Update Clip';
    els.clipName.focus();
  }

  function renderTapes() {
    const list = state.tapes;
    els.tapesCount.textContent = plural(list.length, 'tape');
    els.tapesBody.replaceChildren();
    if (!list.length) {
      els.tapesBody.appendChild(emptyRow(3, 'No tapes yet. Configure a tape above.'));
      return;
    }
    for (const t of list) {
      const selected = t.id === state.selectedTapeId;
      els.tapesBody.appendChild(h('tr', { class: selected ? 'selected-row' : null },
        h('td', null,
          h('span', { class: 'strong', text: t.name }),
          t.trashed ? h('span', { class: 'tag', title: 'Tape is in the trash', text: ' Trashed' }) : null),
        h('td', { class: 'mono', text: String(t.clip_count === undefined ? 0 : t.clip_count) }),
        h('td', null, h('div', { class: 'row-actions' },
          h('button', { class: 'btn sm', type: 'button', dataset: { tapeAction: 'select', id: String(t.id) }, title: 'Select tape ' + t.name }, selected ? 'Selected' : 'Select'),
          h('button', { class: 'btn sm', type: 'button', dataset: { tapeAction: 'rename', id: String(t.id) }, title: 'Rename tape ' + t.name }, 'Rename'),
          h('button', { class: 'btn sm', type: 'button', dataset: { tapeAction: 'trash', id: String(t.id) }, title: (t.trashed ? 'Restore' : 'Move to trash') + ' ' + t.name }, t.trashed ? 'Restore' : 'Trash'),
          h('button', { class: 'btn sm danger', type: 'button', dataset: { tapeAction: 'delete', id: String(t.id) }, title: 'Delete tape ' + t.name + ' and its clips' }, 'Delete')))));
    }
  }

  function renderClips() {
    const tape = selectedTape();
    const list = clipsForTape();
    els.clipsTapeTitle.textContent = tape ? 'Clips On ' + tape.name : 'Clips On Tape';
    els.clipLogTape.textContent = tape ? 'Tape: ' + tape.name + (tape.trashed ? ' (trashed)' : '') : 'No tape selected';
    els.clipsCount.textContent = plural(list.filter((c) => !c.trashed).length, 'clip');
    els.clipsBody.replaceChildren();
    if (!list.length) {
      els.clipsBody.appendChild(emptyRow(8, tape ? 'No clips yet for this tape. Add one in the Clip panel.' : 'Create or select a tape to manage clips.'));
      return;
    }
    list.forEach((c, index) => {
      const actions = h('div', { class: 'row-actions' },
        h('button', { class: 'btn sm', type: 'button', dataset: { clipAction: 'edit', id: String(c.id) }, title: 'Edit clip ' + c.name }, 'Edit'),
        h('button', { class: 'btn sm', type: 'button', dataset: { clipAction: 'up', id: String(c.id) }, title: 'Move clip up' }, '↑'),
        h('button', { class: 'btn sm', type: 'button', dataset: { clipAction: 'down', id: String(c.id) }, title: 'Move clip down' }, '↓'),
        h('button', { class: 'btn sm', type: 'button', dataset: { clipAction: 'trash', id: String(c.id) }, title: c.trashed ? 'Restore clip' : 'Move clip to trash' }, c.trashed ? 'Restore' : 'Trash'),
        h('button', { class: 'btn sm danger', type: 'button', dataset: { clipAction: 'delete', id: String(c.id) }, title: 'Delete clip ' + c.name }, 'Delete'));
      const row = h('tr', { class: c.id === state.tapeClipEditingId ? 'selected-row' : null, dataset: { clipId: String(c.id) } },
        h('td', { class: 'mono', text: String(index + 1) }),
        h('td', null, h('span', { class: 'strong', text: c.name }), c.trashed ? h('span', { class: 'tag', text: ' Trashed' }) : null),
        h('td', { class: 'mono', text: c.mark_in || '—' }),
        h('td', { class: 'mono', text: c.mark_out || '—' }),
        h('td', { class: 'mono', text: c.duration_secs === null || c.duration_secs === undefined ? '—' : c.duration_secs + ' s' }),
        h('td', null, c.duration_locked ? h('span', { class: 'tag', text: 'Locked' }) : h('span', { class: 'muted', text: '—' })),
        h('td', null, c.captured ? h('span', { class: 'tag', text: 'Captured' }) : h('span', { class: 'muted', text: '—' })),
        h('td', null, actions));
      els.clipsBody.appendChild(row);
    });
  }

  const DAY_FRAMES = 24 * 3600 * 30;

  function fmtTc(frames) {
    const f = ((Math.floor(Number(frames) || 0) % DAY_FRAMES) + DAY_FRAMES) % DAY_FRAMES;
    const ff = f % 30;
    const total = Math.floor(f / 30);
    const hh = String(Math.floor(total / 3600)).padStart(2, '0');
    const mm = String(Math.floor((total % 3600) / 60)).padStart(2, '0');
    const ss = String(total % 60).padStart(2, '0');
    return hh + ':' + mm + ':' + ss + ':' + String(ff).padStart(2, '0');
  }

  function setIndicator(el, text, cls) {
    if (!el) return;
    el.textContent = text;
    el.classList.remove('on', 'warn', 'bad');
    if (cls) el.classList.add(cls);
  }

  function renderTapePreview() {
    if (!els.tapePreviewImg) return;
    const c = findChannel(state.selectedChannelId) || state.channels[0] || null;
    const p = state.preview && c && state.preview.channel_id === c.id ? state.preview : null;
    if (c) {
      els.tapePreviewImg.hidden = false;
      els.tapePreviewImg.src = slateUrl(c);
      els.tapePreviewImg.alt = 'Tape preview source ' + c.source + ' — ' + stateWord(c);
      els.tapePreviewSource.textContent = 'Source Display · ' + c.source + ' · ' + c.name;
      const v = p && p.video ? p.video : null;
      const a = p && p.audio ? p.audio : null;
      els.tapeMediaDetails.replaceChildren(
        h('dt', { text: 'Video' }), h('dd', { text: v ? (v.resolution + ' · ' + v.frame_rate + ' fps · ' + v.bit_depth + '-bit · ' + v.codec) : 'No channel capture details' }),
        h('dt', { text: 'Audio' }), h('dd', { text: a ? (a.channels + ' channels · ' + a.sample_rate + ' Hz · ' + a.pairs + ' pairs') : '—' }),
        h('dt', { text: 'Source Lock' }), h('dd', { text: p && p.preview && p.preview.live ? 'Locked to live ingest worker' : 'Preview only (not locked)' }),
        h('dt', { text: 'Clip Stitch Override' }), h('dd', { class: 'mono', text: state.tapeTimecodeOverride || '01:00:00;00' }));
      renderAudioMeters(els.tapeAudioMeters, a ? a.levels : [], a ? Number(a.active_pair) : 1, Boolean(a && a.muted));
    } else {
      els.tapePreviewImg.hidden = true;
      els.tapePreviewImg.removeAttribute('src');
      els.tapePreviewSource.textContent = 'Source Display · no channel available';
      els.tapeMediaDetails.replaceChildren(
        h('dt', { text: 'Video / Audio details' }), h('dd', { text: 'Create a channel to bind a tape source preview.' }));
      renderAudioMeters(els.tapeAudioMeters, [], 1, false);
    }
    els.tapePreviewState.textContent = state.tapePreview.playing
      ? (state.tapePreview.fast ? 'VTR fast forward' : 'VTR playing')
      : 'VTR stopped';
    els.tapeCue.textContent = 'Cue ' + (state.tapeTimecodeOverride || '01:00:00;00');
    els.tapeTimecode.textContent = fmtTc(state.tapePreview.frames);
    const locked = Boolean(c && p && p.preview && p.preview.live);
    setIndicator(els.indSourceLock, locked ? 'Source Lock: locked' : 'Source Lock: unlocked', locked ? 'on' : '');
    setIndicator(els.indTapeIn, 'TAPE IN', 'on');
    setIndicator(els.indRemote, 'LOCAL', 'warn');
    setIndicator(els.indRs422, 'NO RS422', 'bad');
    setIndicator(els.indAlarm, 'Alarm: clear', 'on');
  }

  function renderOrderList() {
    els.orderClipList.replaceChildren();
    state.tapeOrderIds.forEach((id, idx) => {
      const clip = state.clips.find((c) => c.id === id);
      if (!clip) return;
      const range = (clip.mark_in || clip.mark_out) ? (' · ' + (clip.mark_in || '—') + ' → ' + (clip.mark_out || '—')) : '';
      els.orderClipList.appendChild(h('div', { class: 'order-row' },
        h('span', { class: 'order-index', text: String(idx + 1) }),
        h('span', { class: 'order-name', text: clip.name + range }),
        h('button', { class: 'btn sm', type: 'button', dataset: { orderMove: 'up', id: String(id) }, title: 'Move clip up', 'aria-label': 'Move ' + clip.name + ' up' }, '↑'),
        h('button', { class: 'btn sm', type: 'button', dataset: { orderMove: 'down', id: String(id) }, title: 'Move clip down', 'aria-label': 'Move ' + clip.name + ' down' }, '↓')));
    });
  }

  function openOrderDialog() {
    const tape = selectedTape();
    if (!tape) {
      setAlert('msg-tape-clips', 'Select a tape before setting the clip order.', 'error');
      return;
    }
    state.tapeOrderIds = clipsForTape().filter((c) => !c.trashed).map((c) => c.id);
    if (!state.tapeOrderIds.length) {
      setAlert('msg-tape-clips', 'No clips on this tape to order.', 'error');
      return;
    }
    hideAlert('order-msg');
    els.orderTcOverride.value = state.tapeTimecodeOverride || '01:00:00;00';
    renderOrderList();
    if (!els.orderDialog.open) els.orderDialog.showModal();
  }

  function closeOrderDialog() {
    if (els.orderDialog.open) els.orderDialog.close();
  }

  function openTapeCaptureDialog(mode) {
    const tape = selectedTape();
    if (!tape) {
      setAlert('msg-tape-clips', 'Select a tape first.', 'error');
      return;
    }
    if (tape.trashed) {
      setAlert('msg-tape-clips', 'Restore the tape from trash before capturing.', 'error');
      return;
    }
    if (!state.tapeWorkflows.length) {
      setAlert('msg-tape-clips', 'No Tape workflow yet. Create a Tape workflow above first.', 'error');
      return;
    }
    state.tapeCapture.mode = mode;
    hideAlert('tape-capture-msg');
    els.tapeCaptureWorkflow.replaceChildren(...state.tapeWorkflows.map((w) => h('option', { value: String(w.id) }, '#' + w.id + ' ' + w.name + ' · ' + w.source)));
    els.tapeBaseName.value = '';
    els.tapeOutputLocation.value = '';
    els.tapePrimaryConfig.value = '';
    els.tapeSecondaryConfig.value = '';
    els.tapeDisableSecondary.checked = false;
    if (els.tapeMultiTape) els.tapeMultiTape.checked = false;
    if (els.tapeMultiTapeField) els.tapeMultiTapeField.hidden = mode !== 'clips';
    if (els.tapeMultiTapeNote) els.tapeMultiTapeNote.hidden = true;
    if (mode === 'whole') {
      state.tapeCapture.clipIds = [];
      els.tapeCaptureTitle.textContent = 'Whole Tape Capture';
      els.tapeCaptureSub.textContent = 'Rewinds and records the whole tape through the selected Tape workflow.';
      els.tapeClipNameField.hidden = false;
      els.tapeClipName.value = 'Whole Tape Capture';
      els.tapeCaptureNote.textContent = 'Tape: ' + tape.name + ' · Tape Name and Clip Name default to Whole Tape Capture. Abort on Discontinuity is ignored for whole tape capture.';
      els.tapeCaptureSubmit.textContent = 'Capture Whole Tape';
    } else {
      const ids = clipsForTape().filter((c) => !c.trashed).map((c) => c.id);
      if (!ids.length) {
        setAlert('msg-tape-clips', 'No clips to capture on this tape.', 'error');
        return;
      }
      state.tapeCapture.clipIds = ids;
      els.tapeCaptureTitle.textContent = 'Capture Clips';
      els.tapeCaptureSub.textContent = 'Capture the clips on the selected tape in stitch order through a Tape workflow.';
      els.tapeClipNameField.hidden = true;
      els.tapeCaptureNote.textContent = 'Tape: ' + tape.name + ' · ' + plural(ids.length, 'clip') + ' in stitch order (output starts ' +
        (state.tapeTimecodeOverride || '01:00:00;00') + '). Output Location and configuration templates override the workflow defaults. Enable Multi-tape capture to capture clips across tapes with Resume prompts.';
      els.tapeCaptureSubmit.textContent = 'Capture Clips';
    }
    if (!els.tapeCaptureDialog.open) els.tapeCaptureDialog.showModal();
  }

  function closeTapeCaptureDialog() {
    if (els.tapeCaptureDialog.open) els.tapeCaptureDialog.close();
  }

  async function submitTapeCapture() {
    const mode = state.tapeCapture.mode;
    const tape = selectedTape();
    if (!tape) {
      setAlert('tape-capture-msg', 'No tape selected.', 'error');
      return;
    }
    const wfId = Number(els.tapeCaptureWorkflow.value);
    if (!wfId) {
      setAlert('tape-capture-msg', 'Select a Tape workflow.', 'error');
      return;
    }
    const body = { tape_id: tape.id, workflow_id: wfId };
    const base = els.tapeBaseName.value.trim();
    if (base) body.base_name = base;
    const loc = els.tapeOutputLocation.value.trim();
    if (loc) body.output_location = loc;
    const primaryCfg = els.tapePrimaryConfig.value.trim();
    if (primaryCfg) body.primary_configuration = primaryCfg;
    const secondaryCfg = els.tapeSecondaryConfig.value.trim();
    if (secondaryCfg) body.secondary_configuration = secondaryCfg;
    if (els.tapeDisableSecondary.checked) body.disable_secondary = true;
    if (mode === 'whole') {
      body.clip_name = els.tapeClipName.value.trim() || 'Whole Tape Capture';
    } else if (els.tapeMultiTape && els.tapeMultiTape.checked) {
      const allIds = [];
      for (const t of state.tapes) {
        if (t.trashed) continue;
        state.clips
          .filter((c) => c.tape_id === t.id && !c.trashed)
          .sort((a, b) => (a.order - b.order) || (a.id - b.id))
          .forEach((c) => allIds.push(c.id));
      }
      body.clip_ids = allIds;
      body.multi_tape = true;
    } else {
      body.clip_ids = state.tapeCapture.clipIds.slice();
    }
    const url = mode === 'whole' ? '/api/tape/capture/whole' : '/api/tape/capture/clips';
    const submit = els.tapeCaptureSubmit;
    submit.disabled = true;
    try {
      const res = await api('POST', url, body);
      closeTapeCaptureDialog();
      const multiNote = res.multi_tape ? ' · multi-tape run #' + res.run_id + ' (' + plural((res.stages || []).length, 'tape') + ')' : '';
      setAlert('msg-tape-clips', (mode === 'whole' ? 'Whole Tape Capture' : 'Capture Clips') + ': job #' + res.job_id +
        ' → channel #' + res.channel_id + ' (' + res.state + ', base "' + res.base_name + '")' + multiNote + '.', 'ok');
      await loadChannels();
      await loadTape();
      renderTape();
    } catch (err) {
      setAlert('tape-capture-msg', (mode === 'whole' ? 'Whole Tape Capture' : 'Capture Clips') + ' failed — ' + err.message, 'error');
    } finally {
      submit.disabled = false;
    }
  }

  async function exportEdl() {
    const tape = selectedTape();
    const wf = state.tapeWorkflows[0];
    const params = new URLSearchParams();
    if (tape) params.set('tape_id', String(tape.id));
    if (wf) params.set('workflow', wf.name || 'tape');
    try {
      const data = await api('GET', '/api/tape/edl' + (params.toString() ? '?' + params.toString() : ''));
      const blob = new Blob([data.csv || ''], { type: 'text/csv;charset=utf-8' });
      const url = URL.createObjectURL(blob);
      const a = h('a', { href: url, download: data.filename || 'tape.csv' });
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      setAlert('msg-tape-clips', 'EDL exported: ' + (data.filename || 'tape.csv') + ' (' + plural(Number(data.rows || 0), 'clip') + ').', 'ok');
    } catch (err) {
      setAlert('msg-tape-clips', 'EDL export failed — ' + err.message, 'error');
    }
  }

  function openEdlImport() {
    hideAlert('edl-msg');
    els.edlImportText.value = '';
    if (!els.edlDialog.open) els.edlDialog.showModal();
    els.edlImportText.focus();
  }

  function closeEdlImport() {
    if (els.edlDialog.open) els.edlDialog.close();
  }

  function renderTapeResumePrompt() {
    if (!els.tapeResumePrompt) return;
    const runs = Array.isArray(state.tapeRuns) ? state.tapeRuns : [];
    const waiting = runs.find((r) => r.status === 'waiting_for_tape');
    const active = runs.slice().reverse().find((r) => r.status === 'recording' && Array.isArray(r.stages) && r.stages.length > 1);
    if (waiting) {
      els.tapeResumePrompt.hidden = false;
      els.tapeResumePrompt.classList.add('waiting');
      els.tapeResumeText.textContent = 'Waiting for Tape: insert "' + (waiting.next_tape || 'next tape') + '" (' +
        plural(waiting.stage_count || (waiting.stages || []).length, 'tape') + ', stage ' + ((Number(waiting.current) || 0) + 1) + ') and press Resume.';
      els.btnTapeResume.hidden = false;
      els.btnTapeResume.dataset.runId = String(waiting.id);
      els.btnTapeAdvanceRun.hidden = true;
      if (els.btnTapeCancelRun) {
        els.btnTapeCancelRun.hidden = false;
        els.btnTapeCancelRun.dataset.runId = String(waiting.id);
      }
    } else if (active) {
      const stageIndex = Number(active.current) || 0;
      els.tapeResumePrompt.hidden = false;
      els.tapeResumePrompt.classList.remove('waiting');
      els.tapeResumeText.textContent = 'Multi-tape capture recording "' + (active.current_tape || 'tape') + '" (stage ' + (stageIndex + 1) + ' of ' + (active.stage_count || active.stages.length) + '). When this tape ends, press End Tape / Next Tape' +
        (active.next_tape ? ' to wait for "' + active.next_tape + '".' : ' to complete the run.');
      els.btnTapeResume.hidden = true;
      els.btnTapeAdvanceRun.hidden = false;
      els.btnTapeAdvanceRun.dataset.runId = String(active.id);
      if (els.btnTapeCancelRun) {
        els.btnTapeCancelRun.hidden = false;
        els.btnTapeCancelRun.dataset.runId = String(active.id);
      }
    } else {
      els.tapeResumePrompt.hidden = true;
      els.tapeResumePrompt.classList.remove('waiting');
      els.btnTapeResume.hidden = true;
      els.btnTapeAdvanceRun.hidden = true;
      if (els.btnTapeCancelRun) els.btnTapeCancelRun.hidden = true;
      els.tapeResumeText.textContent = '';
    }
  }

  function renderTape() {
    els.tapeCount.textContent = plural(state.tapeWorkflows.length, 'tape workflow');
    els.tapeWorkflowsCount.textContent = plural(state.tapeWorkflows.length, 'workflow');
    els.tapeWorkflowsBody.replaceChildren();
    if (state.tapeWorkflows.length === 0) {
      els.tapeWorkflowsBody.appendChild(emptyRow(7, 'No Tape workflows yet. Create one above.'));
    } else {
      append(els.tapeWorkflowsBody, state.tapeWorkflows.map((w) => workflowRow(w, true)));
    }
    const names = new Map(state.channels.map((c) => [c.id, c.name]));
    els.tapeJobsCount.textContent = plural(state.tapeJobs.length, 'job');
    els.tapeJobsBody.replaceChildren();
    if (state.tapeJobs.length === 0) {
      els.tapeJobsBody.appendChild(emptyRow(6, 'No Tape jobs yet. Run a Tape workflow or use Whole Tape Capture / Capture Clips below.'));
    } else {
      append(els.tapeJobsBody, state.tapeJobs.map((job) => {
        const channelName = names.has(job.channel_id) ? names.get(job.channel_id) : '';
        return h('tr', null,
          h('td', { class: 'mono', text: '#' + job.id }),
          h('td', null, h('span', { class: 'mono', text: '#' + job.channel_id }), channelName ? ' ' + channelName : ''),
          h('td', { class: 'strong', text: channelName || '—' }),
          h('td', { class: 'mono', text: job.base_name ? job.base_name : '—' }),
          h('td', { class: 'job-timing', text: jobTimingText(job) }),
          h('td', null, badge(job.state)));
      }));
    }
    renderTapes();
    renderClips();
    renderTapeResumePrompt();
    renderTapePreview();
  }

  async function loadTape() {
    try {
      const [wfData, jobData, tapesData, clipsData, runsData] = await Promise.all([
        api('GET', '/api/workflows?action=Tape'),
        api('GET', '/api/jobs?action=Tape'),
        api('GET', '/api/tape/tapes'),
        api('GET', '/api/tape/clips'),
        api('GET', '/api/tape/capture/runs'),
      ]);
      state.tapeWorkflows = wfData && Array.isArray(wfData.workflows) ? wfData.workflows : [];
      state.tapeJobs = jobData && Array.isArray(jobData.jobs) ? jobData.jobs : [];
      state.tapes = tapesData && Array.isArray(tapesData.tapes) ? tapesData.tapes : [];
      state.clips = clipsData && Array.isArray(clipsData.clips) ? clipsData.clips : [];
      state.tapeRuns = runsData && Array.isArray(runsData.runs) ? runsData.runs : [];
      state.tapeTimecodeOverride = clipsData && clipsData.timecode_override ? clipsData.timecode_override : '01:00:00;00';
      if (state.selectedTapeId === null || !state.tapes.some((t) => t.id === state.selectedTapeId)) {
        const first = state.tapes.find((t) => !t.trashed) || state.tapes[0];
        state.selectedTapeId = first ? first.id : null;
      }
      if (state.tapeClipEditingId !== null && !state.clips.some((c) => c.id === state.tapeClipEditingId)) {
        resetClipForm();
      }
      if (state.tapeEditingId !== null && !state.tapeWorkflows.some((w) => w.id === state.tapeEditingId)) {
        resetTapeForm();
      }
      hideAlert('load-tape');
      hideAlert('load-tape-clips');
    } catch (err) {
      setAlert('load-tape', 'Could not load Tape Capture data — ' + err.message, 'error');
    }
    renderTape();
  }

  function bindTape() {
    els.tapeTrigger.addEventListener('change', () => syncSegment(els.tapeTrigger, els.tapeSegment));
    els.tapeCancelEdit.addEventListener('click', () => {
      resetTapeForm();
      setAlert('msg-tape', 'Edit cancelled.', 'ok');
    });
    els.tapeForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      if (els.tapeForm.dataset.busy === '1') return;
      const name = els.tapeName.value.trim();
      const source = els.tapeSource.value.trim();
      if (!name || !source) {
        setAlert('msg-tape', 'Tape workflow name and source are required.', 'error');
        return;
      }
      const doc = { name, source, actions: ['Tape'] };
      const kind = els.tapeTrigger.value;
      if (kind === 'RecurringSegment') {
        const minutes = readSegment(els.tapeSegment);
        if (minutes === null) {
          setAlert('msg-tape', 'Segment minutes must be a whole number between 5 and 480.', 'error');
          return;
        }
        doc.trigger = { kind, segment_minutes: minutes };
      } else {
        doc.trigger = kind;
      }
      const outputsText = els.tapeOutputs.value.trim();
      if (outputsText) {
        let outputs;
        try {
          outputs = JSON.parse(outputsText);
        } catch (err) {
          setAlert('msg-tape', 'Outputs must be a valid JSON array — ' + err.message, 'error');
          return;
        }
        if (!Array.isArray(outputs)) {
          setAlert('msg-tape', 'Outputs must be a JSON array.', 'error');
          return;
        }
        if (outputs.length > 0) doc.outputs = outputs;
      }
      const editingId = state.tapeEditingId;
      els.tapeForm.dataset.busy = '1';
      els.tapeSubmit.disabled = true;
      try {
        const res = editingId
          ? await api('PUT', '/api/workflows/' + encodeURIComponent(editingId), doc)
          : await api('POST', '/api/workflows', doc);
        setAlert('msg-tape', 'Tape workflow #' + res.id + ' "' + res.workflow.name + '" ' + (editingId ? 'updated' : 'created') + ' with actions ["Tape"].', 'ok');
        resetTapeForm();
      } catch (err) {
        setAlert('msg-tape', (editingId ? 'Update' : 'Create') + ' Tape workflow failed — ' + err.message, 'error');
      } finally {
        delete els.tapeForm.dataset.busy;
        els.tapeSubmit.disabled = false;
      }
      await loadTape();
      await loadChannels();
      await loadWorkflows();
    });
    els.tapeWorkflowsBody.addEventListener('click', async (ev) => {
      const btn = closestFromEvent(ev, 'button[data-action]');
      if (!btn || btn.disabled) return;
      const id = Number(btn.dataset.id);
      const action = btn.dataset.action;
      if (action === 'edit') {
        const wf = state.tapeWorkflows.find((w) => w.id === id);
        if (wf) startTapeEdit(wf);
        return;
      }
      btn.disabled = true;
      try {
        if (action === 'run') {
          const res = await api('POST', '/api/workflows/' + encodeURIComponent(id) + '/run', {});
          setAlert('msg-tape', 'Tape workflow #' + id + ' started → channel #' + res.channel_id +
            ' (' + (res.state || 'ok') + '), job #' + res.job_id + '.', 'ok');
        } else if (action === 'delete') {
          await api('DELETE', '/api/workflows/' + encodeURIComponent(id));
          if (state.tapeEditingId === id) resetTapeForm();
          setAlert('msg-tape', 'Tape workflow #' + id + ' deleted.', 'ok');
        } else {
          return;
        }
      } catch (err) {
        setAlert('msg-tape', 'Tape workflow #' + id + ': ' + action + ' failed — ' + err.message, 'error');
      }
      await loadTape();
      await loadChannels();
      await loadJobs();
      await loadWorkflows();
    });
    bindTapeExtra();
  }

  function bindTapeExtra() {
    if (!els.tapeNewForm) return;

    els.tapeNewForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const name = els.tapeNewName.value.trim();
      if (!name) {
        setAlert('msg-tape-clips', 'Tape name is required.', 'error');
        return;
      }
      try {
        const res = await api('POST', '/api/tape/tapes', { name });
        els.tapeNewForm.reset();
        state.selectedTapeId = res.id;
        setAlert('msg-tape-clips', 'Tape #' + res.id + ' "' + res.tape.name + '" created.', 'ok');
        await loadTape();
      } catch (err) {
        setAlert('msg-tape-clips', 'Create tape failed — ' + err.message, 'error');
      }
    });

    els.tapesBody.addEventListener('click', async (ev) => {
      const btn = closestFromEvent(ev, '[data-tape-action]');
      if (!btn || btn.disabled) return;
      const id = Number(btn.dataset.id);
      const tape = state.tapes.find((t) => t.id === id);
      if (!tape) return;
      const action = btn.dataset.tapeAction;
      if (action === 'select') {
        state.selectedTapeId = id;
        renderTape();
        return;
      }
      if (action === 'rename') {
        const name = window.prompt('Tape Name', tape.name);
        if (name === null) return;
        if (!name.trim()) {
          setAlert('msg-tape-clips', 'Tape name is required.', 'error');
          return;
        }
        try {
          await api('PUT', '/api/tape/tapes/' + encodeURIComponent(id), { name: name.trim() });
          setAlert('msg-tape-clips', 'Tape #' + id + ' renamed to "' + name.trim() + '".', 'ok');
        } catch (err) {
          setAlert('msg-tape-clips', 'Rename tape failed — ' + err.message, 'error');
        }
        await loadTape();
        return;
      }
      if (action === 'trash') {
        try {
          const res = await api('PUT', '/api/tape/tapes/' + encodeURIComponent(id), { trashed: !tape.trashed });
          setAlert('msg-tape-clips', 'Tape "' + tape.name + '" ' + (res.tape.trashed ? 'moved to trash.' : 'restored.'), 'ok');
        } catch (err) {
          setAlert('msg-tape-clips', 'Tape trash update failed — ' + err.message, 'error');
        }
        await loadTape();
        return;
      }
      if (action === 'delete') {
        showConfirm('Delete tape?', 'Delete tape "' + tape.name + '"? Deleting a tape deletes its clips.', 'Delete', async () => {
          try {
            const res = await api('DELETE', '/api/tape/tapes/' + encodeURIComponent(id));
            setAlert('msg-tape-clips', 'Tape "' + tape.name + '" deleted (' + plural(Number(res.clips_deleted || 0), 'clip') + ' removed).', 'ok');
          } catch (err) {
            setAlert('msg-tape-clips', 'Delete tape failed — ' + err.message, 'error');
          }
          await loadTape();
        });
      }
    });

    els.clipForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      if (!state.selectedTapeId) {
        setAlert('msg-tape-clips', 'Create or select a tape first.', 'error');
        return;
      }
      const name = els.clipName.value.trim();
      if (!name) {
        setAlert('msg-tape-clips', 'Clip Name is required.', 'error');
        return;
      }
      const payload = {
        name,
        tape_id: state.selectedTapeId,
        mark_in: els.clipMarkIn.value.trim() || null,
        mark_out: els.clipMarkOut.value.trim() || null,
        duration_locked: els.clipDurationLock.checked,
        metadata: parseKeyValueLines(els.clipMetadata.value),
        log: parseKeyValueLines(els.clipLog.value),
      };
      const durRaw = els.clipDuration.value.trim();
      if (durRaw !== '') {
        const dur = Number(durRaw);
        if (!Number.isInteger(dur) || dur <= 0) {
          setAlert('msg-tape-clips', 'Duration must be a positive whole number of seconds.', 'error');
          return;
        }
        payload.duration_secs = dur;
      }
      const editingId = state.tapeClipEditingId;
      els.clipSaveBtn.disabled = true;
      try {
        if (editingId === null) {
          const res = await api('POST', '/api/tape/clips', payload);
          setAlert('msg-tape-clips', 'Clip #' + res.id + ' "' + res.clip.name + '" saved' +
            (res.clip.duration_secs !== null && res.clip.duration_secs !== undefined ? ' · ' + res.clip.duration_secs + ' s' : '') +
            (res.clip.mark_in ? ' · ' + res.clip.mark_in + ' → ' + (res.clip.mark_out || '—') : '') + '.', 'ok');
        } else {
          const res = await api('PUT', '/api/tape/clips/' + encodeURIComponent(editingId), payload);
          setAlert('msg-tape-clips', 'Clip #' + res.id + ' "' + res.clip.name + '" updated' +
            (res.clip.duration_secs !== null && res.clip.duration_secs !== undefined ? ' · ' + res.clip.duration_secs + ' s' : '') + '.', 'ok');
        }
        resetClipForm();
        await loadTape();
      } catch (err) {
        setAlert('msg-tape-clips', (editingId === null ? 'Save clip' : 'Update clip') + ' failed — ' + err.message, 'error');
      } finally {
        els.clipSaveBtn.disabled = false;
      }
    });
    els.clipResetBtn.addEventListener('click', () => {
      resetClipForm();
      setAlert('msg-tape-clips', 'Clip panel reset for a new clip.', 'ok');
    });

    const moveClipOrder = async (id, dir) => {
      const ids = clipsForTape().filter((c) => !c.trashed).map((c) => c.id);
      const idx = ids.indexOf(id);
      const swap = idx + dir;
      if (idx === -1 || swap < 0 || swap >= ids.length) return;
      const tmp = ids[idx];
      ids[idx] = ids[swap];
      ids[swap] = tmp;
      try {
        await api('POST', '/api/tape/order', { tape_id: state.selectedTapeId, clip_ids: ids });
        setAlert('msg-tape-clips', 'Clip order updated.', 'ok');
      } catch (err) {
        setAlert('msg-tape-clips', 'Set clip order failed — ' + err.message, 'error');
      }
      await loadTape();
    };

    els.clipsBody.addEventListener('click', async (ev) => {
      const btn = closestFromEvent(ev, '[data-clip-action]');
      if (!btn || btn.disabled) return;
      const id = Number(btn.dataset.id);
      const clip = state.clips.find((c) => c.id === id);
      if (!clip) return;
      const action = btn.dataset.clipAction;
      if (action === 'edit') {
        loadClipIntoForm(clip);
        return;
      }
      if (action === 'up' || action === 'down') {
        await moveClipOrder(id, action === 'up' ? -1 : 1);
        return;
      }
      if (action === 'trash') {
        try {
          const res = await api('PUT', '/api/tape/clips/' + encodeURIComponent(id), { trashed: !clip.trashed });
          setAlert('msg-tape-clips', 'Clip "' + clip.name + '" ' + (res.clip.trashed ? 'moved to trash.' : 'restored.'), 'ok');
        } catch (err) {
          setAlert('msg-tape-clips', 'Trash clip failed — ' + err.message, 'error');
        }
        await loadTape();
        return;
      }
      if (action === 'delete') {
        showConfirm('Delete clip?', 'Delete clip "' + clip.name + '" permanently?', 'Delete', async () => {
          try {
            await api('DELETE', '/api/tape/clips/' + encodeURIComponent(id));
            if (state.tapeClipEditingId === id) resetClipForm();
            setAlert('msg-tape-clips', 'Clip "' + clip.name + '" deleted.', 'ok');
          } catch (err) {
            setAlert('msg-tape-clips', 'Delete clip failed — ' + err.message, 'error');
          }
          await loadTape();
        });
      }
    });

    els.btnClipOrder.addEventListener('click', openOrderDialog);
    els.orderX.addEventListener('click', closeOrderDialog);
    els.orderCancel.addEventListener('click', closeOrderDialog);
    els.orderDialog.addEventListener('click', (ev) => {
      if (ev.target === els.orderDialog) closeOrderDialog();
    });
    els.orderClipList.addEventListener('click', (ev) => {
      const btn = closestFromEvent(ev, '[data-order-move]');
      if (!btn) return;
      const id = Number(btn.dataset.id);
      const idx = state.tapeOrderIds.indexOf(id);
      const swap = idx + (btn.dataset.orderMove === 'up' ? -1 : 1);
      if (idx === -1 || swap < 0 || swap >= state.tapeOrderIds.length) return;
      const tmp = state.tapeOrderIds[idx];
      state.tapeOrderIds[idx] = state.tapeOrderIds[swap];
      state.tapeOrderIds[swap] = tmp;
      renderOrderList();
    });
    els.orderForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const override = els.orderTcOverride.value.trim();
      try {
        const res = await api('POST', '/api/tape/order', {
          tape_id: state.selectedTapeId,
          clip_ids: state.tapeOrderIds,
          timecode_override: override || null,
        });
        closeOrderDialog();
        setAlert('msg-tape-clips', 'Clip stitch order saved · timecode override ' + res.timecode_override + '.', 'ok');
        await loadTape();
      } catch (err) {
        setAlert('order-msg', 'Save clip order failed — ' + err.message, 'error');
      }
    });

    els.btnCaptureClips.addEventListener('click', () => openTapeCaptureDialog('clips'));
    els.btnWholeTape.addEventListener('click', () => openTapeCaptureDialog('whole'));
    els.tapeCaptureX.addEventListener('click', closeTapeCaptureDialog);
    els.tapeCaptureCancel.addEventListener('click', closeTapeCaptureDialog);
    els.tapeCaptureDialog.addEventListener('click', (ev) => {
      if (ev.target === els.tapeCaptureDialog) closeTapeCaptureDialog();
    });
    els.tapeCaptureForm.addEventListener('submit', (ev) => {
      ev.preventDefault();
      submitTapeCapture();
    });

    els.btnEdlExport.addEventListener('click', exportEdl);
    els.btnEdlImport.addEventListener('click', openEdlImport);
    els.edlX.addEventListener('click', closeEdlImport);
    els.edlCancel.addEventListener('click', closeEdlImport);
    els.edlDialog.addEventListener('click', (ev) => {
      if (ev.target === els.edlDialog) closeEdlImport();
    });
    els.edlImportForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const csv = els.edlImportText.value;
      if (!csv.trim()) {
        setAlert('edl-msg', 'Paste EDL CSV rows first.', 'error');
        return;
      }
      els.edlImportSubmit.disabled = true;
      try {
        const res = await api('POST', '/api/tape/edl/import', { csv });
        closeEdlImport();
        setAlert('msg-tape-clips', 'EDL imported: ' + plural(Number(res.imported || 0), 'clip') + ' · ' +
          plural(Number(res.tapes_created || 0), 'new tape') + '.', 'ok');
        await loadTape();
      } catch (err) {
        setAlert('edl-msg', 'EDL import failed — ' + err.message, 'error');
      } finally {
        els.edlImportSubmit.disabled = false;
      }
    });

    if (els.tapeMultiTape) {
      els.tapeMultiTape.addEventListener('change', () => {
        if (els.tapeMultiTapeNote) els.tapeMultiTapeNote.hidden = !els.tapeMultiTape.checked;
      });
    }
    const runTapeAction = async (runId, action) => {
      if (!runId) return;
      try {
        const res = await api('POST', '/api/tape/capture/run/' + encodeURIComponent(runId) + '/' + action, {});
        if (action === 'resume') {
          setAlert('msg-tape-clips', 'Resumed capture run #' + res.run_id + ' on tape "' + res.tape_name + '" (resume #' + res.resumed + ').', 'ok');
        } else if (action === 'cancel') {
          setAlert('msg-tape-clips', 'Capture run #' + res.run_id + ' cancelled.', 'ok');
        } else if (res.status === 'waiting_for_tape') {
          setAlert('msg-tape-clips', 'Capture run #' + res.run_id + ' waiting for tape: ' + res.prompt + '.', 'ok');
        } else {
          setAlert('msg-tape-clips', 'Capture run #' + res.run_id + ' completed.', 'ok');
        }
      } catch (err) {
        setAlert('msg-tape-clips', 'Capture run ' + action + ' failed — ' + err.message, 'error');
      }
      await loadChannels();
      await loadTape();
    };
    if (els.btnTapeResume) {
      els.btnTapeResume.addEventListener('click', () => runTapeAction(els.btnTapeResume.dataset.runId, 'resume'));
    }
    if (els.btnTapeAdvanceRun) {
      els.btnTapeAdvanceRun.addEventListener('click', () => runTapeAction(els.btnTapeAdvanceRun.dataset.runId, 'advance'));
    }
    if (els.btnTapeCancelRun) {
      els.btnTapeCancelRun.addEventListener('click', () => runTapeAction(els.btnTapeCancelRun.dataset.runId, 'cancel'));
    }

    for (const el of [els.clipMarkIn, els.clipMarkOut]) {
      if (!el) continue;
      el.addEventListener('keydown', (ev) => {
        if (ev.key === 'Enter') {
          ev.preventDefault();
          if (typeof els.clipForm.requestSubmit === 'function') els.clipForm.requestSubmit();
        } else if (ev.key === 'Escape') {
          ev.preventDefault();
          el.blur();
        }
      });
    }

    // Preview Player VTR controls.
    const vtr = (action) => {
      const p = state.tapePreview;
      if (action === 'play') { p.playing = !p.playing; p.fast = false; }
      else if (action === 'stop') { p.playing = false; p.fast = false; }
      else if (action === 'rew') { p.frames = (p.frames - 30 * 30 + DAY_FRAMES) % DAY_FRAMES; }
      else if (action === 'ff') { p.frames = (p.frames + 30 * 30) % DAY_FRAMES; }
      else if (action === 'step-back') { p.frames = (p.frames - 1 + DAY_FRAMES) % DAY_FRAMES; }
      else if (action === 'step-fwd') { p.frames = (p.frames + 1) % DAY_FRAMES; }
      else if (action === 'mark-in') { els.clipMarkIn.value = fmtTc(p.frames); els.clipMarkIn.focus(); }
      else if (action === 'mark-out') { els.clipMarkOut.value = fmtTc(p.frames); els.clipMarkOut.focus(); }
      else if (action === 'log-clip') {
        if (!els.clipName.value.trim()) els.clipName.value = 'Clip ' + (state.clips.length + 1);
        if (!els.clipMarkIn.value.trim()) els.clipMarkIn.value = fmtTc(p.frames);
        if (!els.clipMarkOut.value.trim()) els.clipMarkOut.value = fmtTc(p.frames + 30 * 5);
        if (typeof els.clipForm.requestSubmit === 'function') els.clipForm.requestSubmit();
      } else if (action === 'shortcuts') {
        els.vtrShortcuts.hidden = !els.vtrShortcuts.hidden;
      }
      if (els.tapePreviewState) {
        els.tapePreviewState.textContent = p.playing ? (p.fast ? 'VTR fast forward' : 'VTR playing') : 'VTR stopped';
      }
      if (els.tapeTimecode) els.tapeTimecode.textContent = fmtTc(p.frames);
    };
    for (const btn of document.querySelectorAll('#tape-preview [data-vtr]')) {
      btn.addEventListener('click', () => vtr(btn.dataset.vtr));
    }
    document.addEventListener('keydown', (ev) => {
      if (state.app !== 'tape-capture') return;
      const target = ev.target instanceof Element ? ev.target : null;
      if (target && (target.matches('input, textarea, select') || target.closest('dialog[open]'))) return;
      if (document.querySelector('dialog[open]')) return;
      const key = ev.key;
      const map = { i: 'mark-in', o: 'mark-out', p: 'log-clip', j: 'rew', '[': 'step-back', k: 'stop', ']': 'step-fwd', ' ': 'play', l: 'ff' };
      if (Object.prototype.hasOwnProperty.call(map, key)) {
        ev.preventDefault();
        vtr(map[key]);
      } else if (key === '?') {
        ev.preventDefault();
        vtr('shortcuts');
      }
    });
    window.setInterval(() => {
      if (state.app !== 'tape-capture' || !state.tapePreview.playing) return;
      const p = state.tapePreview;
      p.frames = (p.frames + (p.fast ? 24 : 8)) % DAY_FRAMES;
      if (els.tapeTimecode) els.tapeTimecode.textContent = fmtTc(p.frames);
    }, 250);
  }

  /* ---------------------------- Group Portal ------------------------ */

  function parseGroupUsersInput(text) {
    const users = [];
    for (const rawLine of String(text || '').split(/\r?\n/)) {
      const line = rawLine.trim();
      if (!line) continue;
      const idx = line.indexOf(':');
      const name = idx === -1 ? line : line.slice(0, idx).trim();
      const role = idx === -1 ? 'Operator' : (line.slice(idx + 1).trim() || 'Operator');
      if (!name) return { error: 'A user name is required in line "' + line + '".' };
      users.push({ name, role });
    }
    return { users };
  }

  function resetGroupForm() {
    state.groupEditingId = null;
    els.groupForm.reset();
    els.groupFormTitle.textContent = 'New Group';
    els.groupFormMode.textContent = 'create';
    els.groupSubmit.textContent = 'Create group';
    els.groupCancelEdit.hidden = true;
  }

  function startGroupEdit(group) {
    state.groupEditingId = group.id;
    els.groupName.value = group.name || '';
    els.groupAddress.value = group.address || '';
    els.groupPort.value = String(group.port === undefined ? 8084 : group.port);
    if (els.groupProbeMode) els.groupProbeMode.value = group.probe_mode || 'auto';
    if (els.groupProbeInterval) els.groupProbeInterval.value = String(group.probe_interval_secs === undefined ? 0 : group.probe_interval_secs);
    els.groupUsers.value = (Array.isArray(group.users) ? group.users : []).map((u) => u.name + ': ' + u.role).join('\n');
    els.groupFormTitle.textContent = 'Edit Group #' + group.id;
    els.groupFormMode.textContent = 'editing #' + group.id;
    els.groupSubmit.textContent = 'Save group';
    els.groupCancelEdit.hidden = false;
    setAlert('msg-groups', 'Editing group #' + group.id + ' "' + group.name + '".', 'ok');
    if (typeof els.groupForm.scrollIntoView === 'function') els.groupForm.scrollIntoView({ block: 'nearest' });
    els.groupName.focus();
  }

  function renderGroups() {
    const groups = state.groups;
    els.groupsCount.textContent = plural(groups.length, 'group');
    els.groupListCount.textContent = plural(groups.length, 'group');
    els.groupsBody.replaceChildren();
    if (groups.length === 0) {
      els.groupsBody.appendChild(emptyRow(6, 'No groups yet. Create one above.'));
      return;
    }
    append(els.groupsBody, groups.map((g) => {
      const users = Array.isArray(g.users) ? g.users : [];
      const id = String(g.id);
      return h('tr', { class: g.id === state.selectedGroupId ? 'selected-row' : null },
        h('td', { class: 'mono', text: '#' + id }),
        h('td', { class: 'strong', text: g.name }),
        h('td', { class: 'mono', text: g.address }),
        h('td', { class: 'mono', text: String(g.port) }),
        h('td', null, users.length
          ? h('div', { class: 'tag-list' }, users.map((u) => h('span', { class: 'tag', title: u.role, text: u.name + ' · ' + u.role })))
          : h('span', { class: 'muted', text: '—' })),
        h('td', null, h('div', { class: 'row-actions' },
          h('button', { class: 'btn sm', type: 'button', dataset: { action: 'details', id }, title: 'Show Group Details for #' + id }, 'Details'),
          h('button', { class: 'btn sm action-edit', type: 'button', dataset: { action: 'edit', id }, title: 'Edit group #' + id }, 'Edit'),
          h('button', { class: 'btn sm danger action-delete', type: 'button', dataset: { action: 'delete', id }, title: 'Delete group #' + id }, 'Delete'))));
    }));
  }

  function renderGroupDetail() {
    if (!els.groupDetail) return;
    if (els.groupDetail.contains(document.activeElement)) return;
    const data = state.groupDetail;
    if (!data || !data.group) {
      els.groupDetailCount.textContent = 'no group selected';
      els.groupDetail.replaceChildren(h('p', { class: 'muted', text: 'No group selected.' }));
      return;
    }
    const g = data.group;
    const d = data.details || {};
    els.groupDetailCount.textContent = g.name + ' (#' + g.id + ')';
    const chiclet = (label, value, extra, cls) => h('span', { class: 'chiclet ' + (cls || '') },
      h('span', { class: 'muted', text: label }),
      h('strong', { text: value }),
      extra ? h('span', { class: 'muted', text: extra }) : null);
    const conn = d.connection || {};
    const auth = d.auth || {};
    const red = d.redundancy || {};
    const users = Array.isArray(g.users) ? g.users : [];
    const extraServers = Array.isArray(g.extra_servers) ? g.extra_servers : [];
    const inactive = Array.isArray(g.inactive_specifications) ? g.inactive_specifications : [];
    const probe = conn.probe || null;
    const connValue = conn.chiclet || 'Configured';
    const probeMode = conn.probe_mode || g.probe_mode || 'auto';
    const pollInterval = conn.probe_interval_secs === undefined ? (g.probe_interval_secs || 0) : conn.probe_interval_secs;
    const connExtra = (conn.address || g.address) + ':' + (conn.port || g.port) +
      ' · mode ' + probeMode + (pollInterval ? ' · poll ' + pollInterval + 's' : '') +
      (probe
        ? ' · ' + (probe.method || 'tcp') + ' ' + (probe.status || conn.status || 'probed') +
          (probe.http_status ? ' ' + probe.http_status : '') +
          (probe.latency_ms !== null && probe.latency_ms !== undefined ? ' · ' + probe.latency_ms + ' ms' : '') +
          (probe.fallback ? ' (fallback)' : '')
        : ' · not probed');
    const connClass = connValue === 'Offline' ? 'bad' : (probe && probe.reachable ? 'ok' : '');
    const chipRow = h('div', { class: 'chiclet-row' },
      chiclet('Connection', connValue, connExtra, connClass),
      chiclet('Authentication', auth.chiclet || 'Local Users', (auth.mode || 'Local Users') + ' · ' + plural(users.length, 'user'), users.length ? 'ok' : 'warn'),
      chiclet('Redundancy', red.chiclet || 'Standalone', red.mode || 'Standalone', extraServers.length ? 'ok' : ''),
      chiclet('Licensing', 'Open Source', (d.licensing && d.licensing.note) || 'Not applicable in this build', 'ok'));

    const systems = Array.isArray(d.systems) ? d.systems : [];
    const systemRows = systems.map((s) => h('tr', null,
      h('td', { class: 'strong', text: s.name }),
      h('td', { text: s.source }),
      h('td', { class: 'mono', text: s.role }),
      h('td', null, h('span', { class: 'tag', text: s.status + ' · ' + s.state }))));
    const systemsPane = h('div', { class: 'tape-pane' },
      h('div', { class: 'pane-head' }, h('h4', { text: 'Systems' }), h('span', { class: 'chip', text: plural(systems.length, 'system') })),
      h('div', { class: 'table-wrap flush' }, h('table', { class: 'compact' },
        h('thead', null, h('tr', null, ['Name', 'Source', 'Role', 'Status'].map((label) => h('th', { scope: 'col', text: label })))),
        h('tbody', null, systemRows.length ? systemRows : emptyRow(4, 'No systems yet. Create channels to register capture systems in this group.')))),
      h('p', { class: 'hint', text: 'Connect System peer: ' + (d.peer_address || g.address) + ' · ' + ((d.connect_system && d.connect_system.connected) ? 'connected' : 'no systems connected') + '.' }));

    const splitList = (value) => String(value || '').split(',').map((s) => s.trim()).filter(Boolean);
    const serversPane = h('div', { class: 'tape-pane' },
      h('div', { class: 'pane-head' }, h('h4', { text: 'Extra Servers' }), h('span', { class: 'chip', text: plural(extraServers.length, 'server') })),
      h('p', { class: 'hint', text: 'Comma-separated server addresses added to this group for redundancy.' }),
      h('div', { class: 'inline-form' },
        h('input', { type: 'text', id: 'group-extra-input', value: extraServers.join(', '), placeholder: '10.0.0.21, 10.0.0.22', 'aria-label': 'Extra servers' }),
        h('button', { class: 'btn sm primary', type: 'button', id: 'group-extra-save' }, 'Save Extra Servers')),
      h('h4', { text: 'Inactive Specifications' }),
      h('p', { class: 'hint', text: 'Comma-separated inactive specifications recorded for this group.' }),
      h('div', { class: 'inline-form' },
        h('input', { type: 'text', id: 'group-inactive-input', value: inactive.join(', '), placeholder: 'legacy-encoder', 'aria-label': 'Inactive specifications' }),
        h('button', { class: 'btn sm primary', type: 'button', id: 'group-inactive-save' }, 'Save Inactive Specifications')),
      h('h4', { text: 'Group Settings · Peer Address' }),
      h('div', { class: 'inline-form' },
        h('input', { type: 'text', id: 'group-peer-input', value: g.address || '', placeholder: '10.0.0.20', 'aria-label': 'Peer address' }),
        h('button', { class: 'btn sm primary', type: 'button', id: 'group-peer-save' }, 'Update Peer Address')));

    const userRows = users.map((u) => h('tr', null,
      h('td', { class: 'strong', text: u.name }),
      h('td', null, h('select', { dataset: { guserRole: u.name }, 'aria-label': 'Role for ' + u.name },
        ROLE_OPTIONS.map((r) => h('option', { value: r, selected: r === u.role }, r)))),
      h('td', null, h('div', { class: 'row-actions' },
        h('button', { class: 'btn sm primary', type: 'button', dataset: { guserAction: 'save', name: u.name }, title: 'Save role for ' + u.name }, 'Save role'),
        h('button', { class: 'btn sm danger', type: 'button', dataset: { guserAction: 'remove', name: u.name }, title: 'Remove user ' + u.name }, 'Remove')))));
    const usersPane = h('div', { class: 'tape-pane' },
      h('div', { class: 'pane-head' }, h('h4', { text: 'Manage Users' }), h('span', { class: 'chip', text: plural(users.length, 'user') })),
      h('div', { class: 'table-wrap flush' }, h('table', { class: 'compact' },
        h('thead', null, h('tr', null, ['User', 'Role', 'Manage'].map((label) => h('th', { scope: 'col', text: label })))),
        h('tbody', { id: 'group-users-body' }, userRows.length ? userRows : emptyRow(3, 'No users in this group.')))),
      h('form', { class: 'inline-form', id: 'group-user-form', autocomplete: 'off', novalidate: true },
        h('label', { class: 'cfg-field' }, h('span', { class: 'cfg-label', text: 'User Name' }),
          h('input', { type: 'text', id: 'group-user-name', maxlength: '120', placeholder: 'alice', autocomplete: 'off' })),
        h('label', { class: 'cfg-field' }, h('span', { class: 'cfg-label', text: 'Role' }),
          h('select', { id: 'group-user-role' }, ROLE_OPTIONS.map((r) => h('option', { value: r, selected: r === 'Operator' }, r)))),
        h('button', { class: 'btn sm primary', type: 'submit', id: 'group-user-add' }, 'Add User')));

    els.groupDetail.replaceChildren(
      h('div', { class: 'pane-head' },
        h('h3', { text: g.name + ' · Group Details' }),
        h('div', { class: 'row-actions' },
          h('span', { class: 'chip', text: '#' + g.id + ' · ' + g.address + ':' + g.port }),
          h('button', { class: 'btn sm', type: 'button', id: 'group-probe-btn', title: 'Probe group peer reachability with a bounded TCP connect' }, 'Probe Connection'))),
      chipRow,
      h('div', { class: 'detail-columns' }, systemsPane, h('div', null, serversPane, usersPane)));
  }

  async function loadGroupDetail(id, forceRender) {
    if (forceRender && document.activeElement && els.groupDetail.contains(document.activeElement) &&
        typeof document.activeElement.blur === 'function') {
      document.activeElement.blur();
    }
    try {
      const data = await api('GET', '/api/groups/' + encodeURIComponent(id));
      if (state.selectedGroupId === id) {
        state.groupDetail = data;
        renderGroupDetail();
      }
    } catch (_) {
      if (state.selectedGroupId === id) {
        state.groupDetail = null;
        renderGroupDetail();
      }
    }
  }

  async function loadGroups() {
    try {
      const data = await api('GET', '/api/groups');
      state.groups = data && Array.isArray(data.groups) ? data.groups : [];
      if (state.groupEditingId !== null && !state.groups.some((g) => g.id === state.groupEditingId)) {
        resetGroupForm();
      }
      if (state.selectedGroupId !== null && !state.groups.some((g) => g.id === state.selectedGroupId)) {
        state.selectedGroupId = null;
        state.groupDetail = null;
      }
      if (state.selectedGroupId === null && state.groups.length) {
        state.selectedGroupId = state.groups[0].id;
      }
      hideAlert('load-groups');
      renderGroups();
      if (state.selectedGroupId !== null) {
        await loadGroupDetail(state.selectedGroupId);
      } else {
        renderGroupDetail();
      }
    } catch (err) {
      setAlert('load-groups', 'Could not load groups — ' + err.message, 'error');
    }
  }

  function closeGroupImport() {
    if (els.groupImportDialog.open) els.groupImportDialog.close();
  }

  async function refreshGroupsAfterChange() {
    await loadGroups();
  }

  function bindGroups() {
    els.groupCancelEdit.addEventListener('click', () => {
      resetGroupForm();
      setAlert('msg-groups', 'Edit cancelled.', 'ok');
    });
    els.groupForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      if (els.groupForm.dataset.busy === '1') return;
      const name = els.groupName.value.trim();
      const address = els.groupAddress.value.trim();
      const portRaw = els.groupPort.value.trim();
      const port = Number(portRaw);
      if (!name || !address) {
        setAlert('msg-groups', 'Group name and address are required.', 'error');
        return;
      }
      if (portRaw === '' || !Number.isInteger(port) || port < 1 || port > 65535) {
        setAlert('msg-groups', 'Port must be a whole number between 1 and 65535.', 'error');
        return;
      }
      const parsed = parseGroupUsersInput(els.groupUsers.value);
      if (parsed.error) {
        setAlert('msg-groups', parsed.error, 'error');
        return;
      }
      const probeMode = els.groupProbeMode ? els.groupProbeMode.value : 'auto';
      const intervalRaw = els.groupProbeInterval ? els.groupProbeInterval.value.trim() : '0';
      const probeInterval = Number(intervalRaw === '' ? 0 : intervalRaw);
      if (intervalRaw !== '' && (!Number.isInteger(probeInterval) || (probeInterval !== 0 && (probeInterval < 5 || probeInterval > 3600)))) {
        setAlert('msg-groups', 'Probe poll interval must be 0 (disabled) or a whole number 5–3600 seconds.', 'error');
        return;
      }
      const payload = {
        name, address, port, users: parsed.users,
        probe_mode: probeMode,
        probe_interval_secs: probeInterval,
      };
      const editingId = state.groupEditingId;
      els.groupForm.dataset.busy = '1';
      els.groupSubmit.disabled = true;
      try {
        const res = editingId
          ? await api('PUT', '/api/groups/' + encodeURIComponent(editingId), payload)
          : await api('POST', '/api/groups', payload);
        state.selectedGroupId = res.id;
        setAlert('msg-groups', 'Group #' + res.id + ' "' + res.group.name + '" (' + res.group.address + ':' + res.group.port + ', ' + plural((res.group.users || []).length, 'user') + ') ' + (editingId ? 'updated' : 'created') + '.', 'ok');
        resetGroupForm();
      } catch (err) {
        setAlert('msg-groups', (editingId ? 'Update' : 'Create') + ' group failed — ' + err.message, 'error');
      } finally {
        delete els.groupForm.dataset.busy;
        els.groupSubmit.disabled = false;
      }
      await loadGroups();
    });
    els.groupsBody.addEventListener('click', async (ev) => {
      const btn = closestFromEvent(ev, 'button[data-action]');
      if (!btn || btn.disabled) return;
      const id = Number(btn.dataset.id);
      const group = state.groups.find((g) => g.id === id);
      if (!group) return;
      if (btn.dataset.action === 'details') {
        state.selectedGroupId = id;
        state.groupDetail = null;
        renderGroups();
        await loadGroupDetail(id, true);
        if (typeof els.groupDetail.scrollIntoView === 'function') els.groupDetail.scrollIntoView({ block: 'nearest' });
        return;
      }
      if (btn.dataset.action === 'edit') {
        startGroupEdit(group);
        return;
      }
      if (btn.dataset.action === 'delete') {
        btn.disabled = true;
        try {
          await api('DELETE', '/api/groups/' + encodeURIComponent(id));
          if (state.groupEditingId === id) resetGroupForm();
          if (state.selectedGroupId === id) {
            state.selectedGroupId = null;
            state.groupDetail = null;
          }
          setAlert('msg-groups', 'Group #' + id + ' "' + group.name + '" deleted.', 'ok');
        } catch (err) {
          setAlert('msg-groups', 'Delete group failed — ' + err.message, 'error');
        }
        await loadGroups();
      }
    });

    // Group Details: users CRUD, extra servers, inactive specifications, peer address.
    els.groupDetail.addEventListener('click', async (ev) => {
      const data = state.groupDetail;
      const g = data && data.group;
      if (!g) return;
      if (closestFromEvent(ev, '#group-probe-btn')) {
        const probeBtn = closestFromEvent(ev, '#group-probe-btn');
        if (probeBtn) probeBtn.disabled = true;
        try {
          const res = await api('POST', '/api/groups/' + encodeURIComponent(g.id) + '/probe', {});
          const probe = res.probe || {};
          const how = (probe.method || 'tcp') + (probe.http_status ? ' ' + probe.http_status : '') + (probe.fallback ? ' fallback' : '');
          setAlert('msg-groups', probe.reachable
            ? 'Group "' + g.name + '" peer ' + (probe.target || g.address) + ' is online via ' + how + (probe.latency_ms !== null && probe.latency_ms !== undefined ? ' (' + probe.latency_ms + ' ms)' : '') + '.'
            : 'Group "' + g.name + '" peer ' + (probe.target || g.address) + ' is offline via ' + how + (probe.error ? ' — ' + probe.error : '') + '.', probe.reachable ? 'ok' : 'error');
        } catch (err) {
          setAlert('msg-groups', 'Probe connection failed — ' + err.message, 'error');
        }
        await loadGroupDetail(g.id, true);
        return;
      }
      const userBtn = closestFromEvent(ev, '[data-guser-action]');
      if (userBtn) {
        const name = userBtn.dataset.name || '';
        if (userBtn.dataset.guserAction === 'save') {
          const row = userBtn.closest('tr');
          const select = row ? row.querySelector('select') : null;
          if (!select) return;
          try {
            await api('PUT', '/api/groups/' + encodeURIComponent(g.id) + '/users/' + encodeURIComponent(name), { role: select.value });
            setAlert('msg-groups', 'User "' + name + '" role set to ' + select.value + '.', 'ok');
          } catch (err) {
            setAlert('msg-groups', 'Update user failed — ' + err.message, 'error');
          }
          await loadGroupDetail(g.id, true);
        } else if (userBtn.dataset.guserAction === 'remove') {
          showConfirm('Remove user?', 'Remove user "' + name + '" from group "' + g.name + '"?', 'Remove', async () => {
            try {
              await api('DELETE', '/api/groups/' + encodeURIComponent(g.id) + '/users/' + encodeURIComponent(name));
              setAlert('msg-groups', 'User "' + name + '" removed from "' + g.name + '".', 'ok');
            } catch (err) {
              setAlert('msg-groups', 'Remove user failed — ' + err.message, 'error');
            }
            await loadGroupDetail(g.id, true);
          });
        }
        return;
      }
      const target = ev.target instanceof Element ? ev.target : null;
      if (!target) return;
      const listFrom = (id) => {
        const input = $(id);
        return String(input ? input.value : '').split(',').map((s) => s.trim()).filter(Boolean);
      };
      if (target.closest('#group-extra-save')) {
        try {
          await api('PUT', '/api/groups/' + encodeURIComponent(g.id), { extra_servers: listFrom('group-extra-input') });
          setAlert('msg-groups', 'Extra servers saved for "' + g.name + '".', 'ok');
        } catch (err) {
          setAlert('msg-groups', 'Save extra servers failed — ' + err.message, 'error');
        }
        await loadGroupDetail(g.id, true);
      } else if (target.closest('#group-inactive-save')) {
        try {
          await api('PUT', '/api/groups/' + encodeURIComponent(g.id), { inactive_specifications: listFrom('group-inactive-input') });
          setAlert('msg-groups', 'Inactive specifications saved for "' + g.name + '".', 'ok');
        } catch (err) {
          setAlert('msg-groups', 'Save inactive specifications failed — ' + err.message, 'error');
        }
        await loadGroupDetail(g.id, true);
      } else if (target.closest('#group-peer-save')) {
        const input = $('group-peer-input');
        const address = input ? input.value.trim() : '';
        if (!address) {
          setAlert('msg-groups', 'Peer address is required.', 'error');
          return;
        }
        try {
          await api('PUT', '/api/groups/' + encodeURIComponent(g.id), { address });
          setAlert('msg-groups', 'Peer address updated to "' + address + '".', 'ok');
        } catch (err) {
          setAlert('msg-groups', 'Update peer address failed — ' + err.message, 'error');
        }
        await refreshGroupsAfterChange();
        await loadGroupDetail(g.id, true);
      }
    });
    els.groupDetail.addEventListener('submit', async (ev) => {
      const form = ev.target instanceof Element ? ev.target.closest('#group-user-form') : null;
      if (!form) return;
      ev.preventDefault();
      const data = state.groupDetail;
      const g = data && data.group;
      if (!g) return;
      const nameInput = $('group-user-name');
      const roleSelect = $('group-user-role');
      const name = nameInput ? nameInput.value.trim() : '';
      const role = roleSelect ? roleSelect.value : 'Operator';
      if (!name) {
        setAlert('msg-groups', 'User name is required.', 'error');
        return;
      }
      try {
        await api('POST', '/api/groups/' + encodeURIComponent(g.id) + '/users', { name, role });
        if (nameInput) nameInput.value = '';
        setAlert('msg-groups', 'User "' + name + '" (' + role + ') added to "' + g.name + '".', 'ok');
      } catch (err) {
        setAlert('msg-groups', 'Add user failed — ' + err.message, 'error');
      }
      await loadGroupDetail(g.id, true);
    });

    // Group export / import.
    els.groupsExportBtn.addEventListener('click', async () => {
      try {
        const data = await api('GET', '/api/groups/export');
        const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
        const url = URL.createObjectURL(blob);
        const a = h('a', { href: url, download: 'groups.json' });
        document.body.appendChild(a);
        a.click();
        a.remove();
        setTimeout(() => URL.revokeObjectURL(url), 1000);
        setAlert('msg-groups-io', 'Exported ' + plural(Number(data.count || 0), 'group') + ' to groups.json.', 'ok');
      } catch (err) {
        setAlert('msg-groups-io', 'Export groups failed — ' + err.message, 'error');
      }
    });
    els.groupsImportBtn.addEventListener('click', () => {
      hideAlert('group-import-msg');
      els.groupImportText.value = '';
      els.groupImportReplace.checked = false;
      if (!els.groupImportDialog.open) els.groupImportDialog.showModal();
      els.groupImportText.focus();
    });
    els.groupImportX.addEventListener('click', closeGroupImport);
    els.groupImportCancel.addEventListener('click', closeGroupImport);
    els.groupImportDialog.addEventListener('click', (ev) => {
      if (ev.target === els.groupImportDialog) closeGroupImport();
    });
    els.groupImportForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const text = els.groupImportText.value.trim();
      if (!text) {
        setAlert('group-import-msg', 'Paste a groups.json export first.', 'error');
        return;
      }
      let parsed;
      try { parsed = JSON.parse(text); } catch (err) {
        setAlert('group-import-msg', 'groups.json is invalid — ' + err.message, 'error');
        return;
      }
      const groups = Array.isArray(parsed) ? parsed : parsed && Array.isArray(parsed.groups) ? parsed.groups : null;
      if (!groups) {
        setAlert('group-import-msg', 'Import must be a groups array or an object with a groups array.', 'error');
        return;
      }
      els.groupImportSubmit.disabled = true;
      try {
        const res = await api('POST', '/api/groups/import', {
          groups,
          mode: els.groupImportReplace.checked ? 'replace' : 'merge',
        });
        closeGroupImport();
        setAlert('msg-groups-io', 'Groups imported: ' + plural(Number(res.imported || 0), 'group') + ' (' + Number(res.added || 0) + ' added, ' + Number(res.updated || 0) + ' updated).', 'ok');
        await loadGroups();
      } catch (err) {
        setAlert('group-import-msg', 'Import groups failed — ' + err.message, 'error');
      } finally {
        els.groupImportSubmit.disabled = false;
      }
    });
  }

  /* ------------------------------- SNMP ----------------------------- */

  const OID_NAMES = {
    '1.3.6.1.4.1.47445.1.1.1.1.3.1.1': 'liveSourceName',
    '1.3.6.1.4.1.47445.1.1.1.1.3.1.2': 'lossOfSignalState',
    '1.3.6.1.4.1.47445.1.1.1.1.3.1.3': 'liveEncoderName',
    '1.3.6.1.4.1.47445.1.1.1.1.3.1.4': 'liveEncoderFailedState',
    '1.3.6.1.4.1.47445.1.1.1.1.3.1.5': 'liveDiskSpaceState',
  };

  function oidHeader(key) {
    if (!key.includes('.')) return h('th', { scope: 'col', title: key, text: key });
    const name = OID_NAMES[key];
    return h('th', { scope: 'col', title: key, class: 'oid-th' },
      name
        ? [h('span', { class: 'th-name', text: name }), h('span', { class: 'th-oid', text: key })]
        : h('span', { class: 'th-name mono', text: key }));
  }

  function renderSnmp() {
    const data = state.snmp || {};

    const meta = [['kind', data.kind], ['enterprise', data.enterprise], ['mib_root', data.mib_root]]
      .filter(([, value]) => value !== undefined && value !== null && value !== '');
    els.snmpMeta.replaceChildren(...meta.map(([label, value]) =>
      h('span', { class: 'chip meta-chip' },
        h('span', { class: 'muted', text: label }),
        h('span', { class: 'mono', text: String(value) }))));

    const scalars = data.scalars && typeof data.scalars === 'object' ? data.scalars : {};
    fillKv(els.snmpScalars, scalars, 'No scalars reported');
    els.snmpScalarsCount.textContent = String(Object.keys(scalars).length);

    const notifications = Array.isArray(data.notifications) ? data.notifications : [];
    els.snmpNotifications.replaceChildren(...notifications.map((oid) =>
      h('li', { class: 'mono oid', text: String(oid) })));
    if (notifications.length === 0) {
      els.snmpNotifications.appendChild(h('li', { class: 'muted', text: 'No notifications reported' }));
    }
    els.snmpNotificationsCount.textContent = String(notifications.length);

    const sources = Array.isArray(data.sources) ? data.sources : [];
    els.snmpSourcesCount.textContent = plural(sources.length, 'row');
    const keys = [];
    const seen = new Set();
    for (const key of ['channel_state', 'index']) {
      if (sources.some((row) => row && Object.prototype.hasOwnProperty.call(row, key))) {
        seen.add(key);
        keys.push(key);
      }
    }
    for (const row of sources) {
      for (const key of Object.keys(row || {})) {
        if (!seen.has(key)) {
          seen.add(key);
          keys.push(key);
        }
      }
    }
    if (sources.length === 0) {
      els.snmpSourcesHead.replaceChildren(h('tr', null, h('th', { scope: 'col', text: 'Sources' })));
      els.snmpSourcesBody.replaceChildren(emptyRow(1, 'No live sources reported'));
    } else {
      els.snmpSourcesHead.replaceChildren(h('tr', null, keys.map(oidHeader)));
      els.snmpSourcesBody.replaceChildren(...sources.map((row) => h('tr', null, keys.map((key) => {
        const value = row && Object.prototype.hasOwnProperty.call(row, key) ? row[key] : '—';
        const classes = key.includes('.') ? 'mono oid' : 'mono';
        return h('td', { class: classes, text: fmtValue(value) });
      }))));
    }

    const statusGroup = Array.isArray(data.status_group) ? data.status_group : [];
    els.snmpStatusCount.textContent = plural(statusGroup.length, 'OID');
    if (statusGroup.length === 0) {
      els.snmpStatusBody.replaceChildren(emptyRow(2, 'No status group entries'));
    } else {
      els.snmpStatusBody.replaceChildren(...statusGroup.map((entry) => h('tr', null,
        h('td', { text: entry && entry.name !== undefined ? String(entry.name) : '—' }),
        h('td', { class: 'mono oid', text: entry && entry.oid !== undefined ? String(entry.oid) : '—' }))));
    }
  }

  async function loadSnmp() {
    try {
      const data = await api('GET', '/api/snmp');
      state.snmp = data || {};
      hideAlert('load-snmp');
      renderSnmp();
    } catch (err) {
      setAlert('load-snmp', 'Could not load SNMP view — ' + err.message, 'error');
    }
  }

  /* ------------------------ Trigger Manager ------------------------- */

  function syncTriggerKindFields() {
    const kind = els.triggerKind ? els.triggerKind.value : 'Manual';
    const panels = [
      ['DAI', els.triggerConfigDai],
      ['RecurringSegment', els.triggerConfigRecurring],
      ['CalDav', els.triggerConfigCaldav],
      ['WebService', els.triggerConfigWebservice],
    ];
    for (const [k, el] of panels) {
      if (el) el.hidden = k !== kind;
    }
  }

  function defaultTriggerConfig(kind) {
    const d = state.triggerDefaults && state.triggerDefaults[kind] ? state.triggerDefaults[kind].config : null;
    return d && typeof d === 'object' ? d : {};
  }

  function populateTriggerChannels(selectedId) {
    if (!els.triggerChannel) return;
    const channels = state.triggerChannels || [];
    const current = selectedId !== undefined && selectedId !== null ? String(selectedId) : els.triggerChannel.value;
    els.triggerChannel.replaceChildren(...channels.map((c) => h('option', {
      value: String(c.id),
      text: '#' + c.id + ' ' + c.name + ' · ' + c.state,
    })));
    if (current && channels.some((c) => String(c.id) === String(current))) els.triggerChannel.value = String(current);
    else if (channels.length) els.triggerChannel.value = String(channels[0].id);
    else els.triggerChannel.appendChild(h('option', { value: '', text: t('No channels available — create a channel first') }));
  }

  function resetTriggerForm() {
    state.triggerEditingId = null;
    if (!els.triggerForm) return;
    els.triggerForm.reset();
    els.triggerKind.value = 'Manual';
    els.triggerEnabled.checked = true;
    els.triggerSegmentMinutes.value = '60';
    els.triggerAutoStart.checked = false;
    els.triggerCalendarUrl.value = '';
    els.triggerCaldavDuration.value = '30';
    els.triggerAllowManualCal.checked = true;
    els.triggerPort.value = '17000';
    els.triggerAllowManualWs.checked = true;
    els.triggerDaiRules.value = defaultTriggerConfig('DAI').rules_xml || '';
    populateTriggerChannels();
    if (els.triggerSubmit) els.triggerSubmit.textContent = t('Create trigger');
    if (els.triggerCancelEdit) els.triggerCancelEdit.hidden = true;
    syncTriggerKindFields();
  }

  function fillTriggerForm(tr) {
    state.triggerEditingId = tr.id;
    els.triggerName.value = tr.name || '';
    els.triggerKind.value = tr.kind || 'Manual';
    populateTriggerChannels(tr.channel_id);
    els.triggerEnabled.checked = tr.enabled !== false;
    const c = tr.config || {};
    if (tr.kind === 'DAI') els.triggerDaiRules.value = c.rules_xml || '';
    if (tr.kind === 'RecurringSegment') {
      els.triggerSegmentMinutes.value = String(c.segment_minutes || 60);
      els.triggerAutoStart.checked = Boolean(c.auto_start);
    }
    if (tr.kind === 'CalDav') {
      els.triggerCalendarUrl.value = c.calendar_url || '';
      els.triggerCaldavDuration.value = String(c.duration_minutes || 30);
      els.triggerAllowManualCal.checked = c.allow_manual_control !== false;
    }
    if (tr.kind === 'WebService') {
      els.triggerPort.value = String(c.port || 17000);
      els.triggerAllowManualWs.checked = c.allow_manual_control !== false;
    }
    if (els.triggerSubmit) els.triggerSubmit.textContent = t('Save trigger');
    if (els.triggerCancelEdit) els.triggerCancelEdit.hidden = false;
    syncTriggerKindFields();
    if (els.triggerForm && typeof els.triggerForm.scrollIntoView === 'function') els.triggerForm.scrollIntoView({ block: 'nearest' });
  }

  function buildTriggerConfig(kind) {
    if (kind === 'DAI') return { rules_xml: els.triggerDaiRules.value };
    if (kind === 'RecurringSegment') return { segment_minutes: Number(els.triggerSegmentMinutes.value), auto_start: Boolean(els.triggerAutoStart.checked) };
    if (kind === 'CalDav') return { calendar_url: els.triggerCalendarUrl.value.trim(), duration_minutes: Number(els.triggerCaldavDuration.value), allow_manual_control: Boolean(els.triggerAllowManualCal.checked) };
    if (kind === 'WebService') return { port: Number(els.triggerPort.value), allow_manual_control: Boolean(els.triggerAllowManualWs.checked) };
    return {};
  }

  function triggerConfigSummary(tr) {
    const c = tr && tr.config ? tr.config : {};
    if (!tr) return '—';
    switch (tr.kind) {
      case 'Manual': return t('No extra settings');
      case 'DAI': return t('{0} rule(s)', [tr.rules_count === undefined ? 0 : tr.rules_count]);
      case 'RecurringSegment': return t('{0} min · auto start {1} · next due {2}', [c.segment_minutes, c.auto_start ? t('on') : t('off'), c.next_due_secs]);
      case 'CalDav': return (c.calendar_url || '—') + ' · ' + t('{0} min', [c.duration_minutes]);
      case 'WebService': return t('port {0} · manual {1}', [c.port, c.allow_manual_control === false ? t('off') : t('on')]);
      default: return '—';
    }
  }

  function renderTriggerSummary(data) {
    if (!els.triggerSummary) return;
    const s = (data && data.summary) || {};
    const chips = [
      t('{0} triggers', [s.total || 0]),
      t('{0} enabled', [s.enabled || 0]),
      t('{0} evaluations', [s.evaluations || 0]),
      t('{0} matches', [s.matches || 0]),
      t('{0} applied', [s.applied || 0]),
      t('{0} rejected', [s.rejected || 0]),
    ];
    els.triggerSummary.replaceChildren(...chips.map((c) => h('span', { class: 'chip', text: c })));
  }

  function renderTriggerAudit(tr) {
    if (!tr || !els.triggerAuditPanel) return;
    state.triggerAuditId = tr.id;
    els.triggerAuditPanel.hidden = false;
    if (els.triggerAuditTitle) els.triggerAuditTitle.textContent = t('Trigger metrics & audit — {0}', [tr.name]);
    if (els.triggerAuditChip) els.triggerAuditChip.textContent = '#' + tr.id + ' · ' + tr.kind;
    const m = tr.metrics || {};
    if (els.triggerAuditMetrics) {
      els.triggerAuditMetrics.replaceChildren();
      const rows = [
        [t('Evaluations'), String(m.evaluations || 0)],
        [t('Matches'), String(m.matches || 0)],
        [t('Applied'), String(m.applied || 0)],
        [t('Rejected'), String(m.rejected || 0)],
        [t('Last evaluation'), m.last_eval_secs ? new Date(Number(m.last_eval_secs) * 1000).toLocaleString() : '—'],
        [t('Channel'), '#' + tr.channel_id + ' ' + (tr.channel_name || '') + ' · ' + (tr.channel_state || '—')],
      ];
      for (const [k, v] of rows) {
        els.triggerAuditMetrics.appendChild(h('dt', { text: k }));
        els.triggerAuditMetrics.appendChild(h('dd', { text: String(v) }));
      }
    }
    if (els.triggerAuditBody) {
      const audit = Array.isArray(tr.audit) ? tr.audit : [];
      els.triggerAuditBody.replaceChildren();
      if (audit.length === 0) {
        els.triggerAuditBody.appendChild(emptyRow(9, t('No evaluations recorded yet.')));
      } else {
        append(els.triggerAuditBody, audit.map((a) => h('tr', null,
          h('td', { class: 'mono', text: a.at_secs ? new Date(Number(a.at_secs) * 1000).toLocaleString() : '—' }),
          h('td', { text: a.outcome || '—' }),
          h('td', { text: a.action || '—' }),
          h('td', { text: a.matched ? t('yes') : t('no') }),
          h('td', { text: a.applied ? t('yes') : t('no') }),
          h('td', { text: a.channel_state || '—' }),
          h('td', { class: 'mono', text: a.job_id === null || a.job_id === undefined ? '—' : String(a.job_id) }),
          h('td', { text: a.reason || '—' }),
          h('td', { class: 'mono', text: JSON.stringify(a.input === undefined ? null : a.input) }))));
      }
    }
  }

  function renderTriggers() {
    if (!els.triggersBody) return;
    const list = state.triggers;
    if (els.triggersCount) els.triggersCount.textContent = plural(list.length, 'trigger');
    els.triggersBody.replaceChildren();
    if (list.length === 0) {
      els.triggersBody.appendChild(emptyRow(8, t('No persisted triggers yet. Create one above.')));
      return;
    }
    append(els.triggersBody, list.map((tr) => {
      const m = tr.metrics || {};
      return h('tr', null,
        h('td', { class: 'mono', text: '#' + tr.id }),
        h('td', { class: 'strong', text: tr.name }),
        h('td', null, h('span', { class: 'tag', text: tr.kind })),
        h('td', { text: '#' + tr.channel_id + ' ' + (tr.channel_name || '') + ' · ' + (tr.channel_state || '—') }),
        h('td', null, h('span', { class: 'tag', text: tr.enabled ? t('Enabled') : t('Disabled') })),
        h('td', { class: 'mono', text: triggerConfigSummary(tr) }),
        h('td', { class: 'mono', text: t('{0} eval · {1} match · {2} applied · {3} rejected', [m.evaluations || 0, m.matches || 0, m.applied || 0, m.rejected || 0]) }),
        h('td', null, h('div', { class: 'row-actions compact-actions' },
          h('button', { class: 'btn sm', type: 'button', dataset: { triggerAction: 'edit', id: tr.id } }, t('Edit')),
          h('button', { class: 'btn sm', type: 'button', dataset: { triggerAction: tr.enabled ? 'disable' : 'enable', id: tr.id } }, tr.enabled ? t('Disable') : t('Enable')),
          h('button', { class: 'btn sm', type: 'button', dataset: { triggerAction: 'test', id: tr.id } }, t('Test')),
          h('button', { class: 'btn sm', type: 'button', dataset: { triggerAction: 'audit', id: tr.id } }, t('Audit')),
          h('button', { class: 'btn sm danger', type: 'button', dataset: { triggerAction: 'delete', id: tr.id } }, t('Delete')))));
    }));
  }

  async function loadTriggers() {
    if (!els.triggersBody) return;
    try {
      const data = await api('GET', '/api/triggers');
      state.triggers = data && Array.isArray(data.triggers) ? data.triggers : [];
      state.triggerDefaults = data && data.defaults ? data.defaults : state.triggerDefaults;
      state.triggerLimits = data && data.limits ? data.limits : null;
      state.triggerChannels = data && Array.isArray(data.channels) ? data.channels : [];
      populateTriggerChannels();
      renderTriggerSummary(data);
      renderTriggers();
      hideAlert('load-triggers');
      if (state.triggerAuditId) {
        const tr = state.triggers.find((x) => x.id === state.triggerAuditId);
        if (tr) renderTriggerAudit(tr);
      }
    } catch (err) {
      setAlert('load-triggers', t('Could not load triggers — {0}', [err.message]), 'error');
    }
  }

  function triggerTestFieldSpecs(kind) {
    if (kind === 'DAI') {
      return [
        { id: 'trigger-test-seg', label: t('Segmentation type id'), type: 'number', value: '16', min: 0, max: 65535 },
        { id: 'trigger-test-event', label: t('Event id'), type: 'number', value: '42', min: 0 },
      ];
    }
    if (kind === 'RecurringSegment') {
      return [{ id: 'trigger-test-hint-recurring', label: t('Recurring test input'), type: 'static', text: t('Evaluation matches when now_secs reaches next_due_secs (shown in the config column / audit).') }];
    }
    if (kind === 'CalDav') {
      return [
        { id: 'trigger-test-event-start', label: t('Event start (Unix epoch seconds)'), type: 'number', value: String(Math.floor(Date.now() / 1000) + 300), min: 0 },
        { id: 'trigger-test-duration', label: t('Duration minutes (15–540, optional)'), type: 'number', min: 15, max: 540, placeholder: t('Uses trigger config when empty') },
        { id: 'trigger-test-base-name', label: t('Base Name'), placeholder: t('Optional job base name') },
      ];
    }
    if (kind === 'WebService') {
      return [{ id: 'trigger-test-base-name', label: t('Base Name'), placeholder: t('Optional job base name') }];
    }
    return [
      { id: 'trigger-test-action', label: t('Manual action'), type: 'select', options: [['start', t('start (record)')], ['stop', t('stop')]] },
      { id: 'trigger-test-base-name', label: t('Base Name'), placeholder: t('Optional job base name') },
    ];
  }

  function renderTriggerTestFields(kind) {
    if (!els.triggerTestFields) return;
    els.triggerTestFields.replaceChildren();
    for (const f of triggerTestFieldSpecs(kind)) {
      if (f.type === 'static') {
        els.triggerTestFields.appendChild(h('p', { class: 'muted', text: f.text }));
        continue;
      }
      let control;
      if (f.type === 'select') {
        control = h('select', { id: f.id }, ...f.options.map(([v, label]) => h('option', { value: v, text: label })));
      } else {
        control = h('input', {
          id: f.id, type: f.type || 'text', autocomplete: 'off',
          value: f.value === undefined ? null : f.value,
          placeholder: f.placeholder || null,
          min: f.min === undefined ? null : String(f.min),
          max: f.max === undefined ? null : String(f.max),
          step: f.type === 'number' ? '1' : null,
        });
      }
      els.triggerTestFields.appendChild(h('label', { class: 'cfg-field' }, h('span', { class: 'cfg-label', text: f.label }), control));
    }
    els.triggerTestFields.appendChild(h('label', { class: 'cfg-field' },
      h('span', { class: 'cfg-label', text: t('Now (Unix epoch seconds, optional)') }),
      h('input', { id: 'trigger-test-now', type: 'number', min: '0', step: '1', placeholder: t('Leave empty for current time'), autocomplete: 'off' })));
    els.triggerTestFields.appendChild(h('label', { class: 'check cfg-check' },
      h('input', { id: 'trigger-test-apply', type: 'checkbox' }),
      h('span', { text: t('Apply to engine (real transition; off = dry run)') })));
  }

  function openTriggerTest(tr) {
    if (!els.triggerTestPanel) return;
    state.triggerTestId = tr.id;
    state.triggerTestTrigger = tr;
    els.triggerTestPanel.hidden = false;
    if (els.triggerTestTitle) els.triggerTestTitle.textContent = t('Test trigger — {0}', [tr.name]);
    if (els.triggerTestChip) els.triggerTestChip.textContent = '#' + tr.id + ' · ' + tr.kind;
    renderTriggerTestFields(tr.kind);
    if (els.triggerTestOutput) els.triggerTestOutput.textContent = t('No test result yet.');
    hideAlert('msg-trigger-test');
    if (typeof els.triggerTestPanel.scrollIntoView === 'function') els.triggerTestPanel.scrollIntoView({ block: 'nearest' });
  }

  function closeTriggerTest() {
    state.triggerTestId = null;
    state.triggerTestTrigger = null;
    if (els.triggerTestPanel) els.triggerTestPanel.hidden = true;
    hideAlert('msg-trigger-test');
  }

  async function submitTriggerTest() {
    const tr = state.triggerTestTrigger;
    if (!tr) return;
    const val = (id) => { const el = $(id); return el ? String(el.value).trim() : ''; };
    const checked = (id) => { const el = $(id); return Boolean(el && el.checked); };
    const payload = {};
    if (tr.kind === 'Manual') {
      payload.action = val('trigger-test-action') || 'start';
      if (val('trigger-test-base-name')) payload.base_name = val('trigger-test-base-name');
    } else if (tr.kind === 'DAI') {
      const seg = Number(val('trigger-test-seg'));
      const ev = Number(val('trigger-test-event'));
      if (!Number.isInteger(seg) || seg < 0 || seg > 65535) { setAlert('msg-trigger-test', t('Segmentation type id must be an integer 0–65535.'), 'error'); return; }
      if (!Number.isInteger(ev) || ev < 0) { setAlert('msg-trigger-test', t('Event id must be a non-negative integer.'), 'error'); return; }
      payload.segmentation_type_id = seg;
      payload.event_id = ev;
    } else if (tr.kind === 'CalDav') {
      const raw = val('trigger-test-event-start');
      const start = Number(raw);
      if (raw === '' || !Number.isInteger(start) || start < 0) { setAlert('msg-trigger-test', t('Event start must be a non-negative integer (Unix epoch seconds).'), 'error'); return; }
      payload.event_start_secs = start;
      if (val('trigger-test-duration') !== '') payload.duration_minutes = Number(val('trigger-test-duration'));
      if (val('trigger-test-base-name')) payload.base_name = val('trigger-test-base-name');
    } else if (tr.kind === 'WebService') {
      if (val('trigger-test-base-name')) payload.base_name = val('trigger-test-base-name');
    }
    if (val('trigger-test-now') !== '') {
      const n = Number(val('trigger-test-now'));
      if (!Number.isInteger(n) || n < 0) { setAlert('msg-trigger-test', t('Now must be a non-negative integer (Unix epoch seconds).'), 'error'); return; }
      payload.now_secs = n;
    }
    payload.apply = checked('trigger-test-apply');
    if (els.triggerTestRun) els.triggerTestRun.disabled = true;
    try {
      const res = await api('POST', '/api/triggers/' + encodeURIComponent(tr.id) + '/test', payload);
      if (els.triggerTestOutput) els.triggerTestOutput.textContent = JSON.stringify(res, null, 2);
      const reason = res && res.reason ? ' · ' + res.reason : '';
      const ok = Boolean(res && res.matched);
      setAlert('msg-trigger-test', t('Evaluation: {0} · action {1} · applied {2}{3}', [res.outcome || '—', res.action || '—', res.applied ? t('yes') : t('no'), reason]), ok ? 'ok' : 'error');
      const detail = await api('GET', '/api/triggers/' + encodeURIComponent(tr.id));
      if (detail && detail.trigger) renderTriggerAudit(detail.trigger);
      await loadTriggers();
    } catch (err) {
      setAlert('msg-trigger-test', t('Trigger test failed — {0}', [err.message]), 'error');
    } finally {
      if (els.triggerTestRun) els.triggerTestRun.disabled = false;
    }
  }

  function bindTriggers() {
    if (!els.triggerForm || !els.triggersBody) return;
    els.triggerKind.addEventListener('change', () => {
      if (els.triggerKind.value === 'DAI' && !els.triggerDaiRules.value.trim()) {
        els.triggerDaiRules.value = defaultTriggerConfig('DAI').rules_xml || '';
      }
      syncTriggerKindFields();
    });
    els.triggerForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const editing = state.triggerEditingId;
      const kind = els.triggerKind.value;
      const name = els.triggerName.value.trim();
      const channelId = Number(els.triggerChannel.value);
      if (!name) { setAlert('msg-trigger', t('Trigger name is required.'), 'error'); return; }
      if (!Number.isInteger(channelId) || channelId < 1) { setAlert('msg-trigger', t('Select a channel for the trigger.'), 'error'); return; }
      const payload = { name, kind, channel_id: channelId, enabled: Boolean(els.triggerEnabled.checked), config: buildTriggerConfig(kind) };
      if (els.triggerSubmit) els.triggerSubmit.disabled = true;
      try {
        let res;
        if (editing) res = await api('PUT', '/api/triggers/' + encodeURIComponent(editing), payload);
        else res = await api('POST', '/api/triggers', payload);
        const tr = res && res.trigger ? res.trigger : {};
        setAlert('msg-trigger', editing
          ? t('Trigger "{0}" updated ({1} · {2}).', [tr.name || name, tr.kind || kind, tr.enabled ? t('Enabled') : t('Disabled')])
          : t('Trigger "{0}" created ({1} · #{2}).', [tr.name || name, tr.kind || kind, tr.id === undefined ? '?' : tr.id]), 'ok');
        resetTriggerForm();
        await loadTriggers();
      } catch (err) {
        setAlert('msg-trigger', editing ? t('Save trigger failed — {0}', [err.message]) : t('Create trigger failed — {0}', [err.message]), 'error');
      } finally {
        if (els.triggerSubmit) els.triggerSubmit.disabled = false;
      }
    });
    if (els.triggerCancelEdit) {
      els.triggerCancelEdit.addEventListener('click', () => {
        resetTriggerForm();
        hideAlert('msg-trigger');
      });
    }
    els.triggersBody.addEventListener('click', async (ev) => {
      const btn = closestFromEvent(ev, 'button[data-trigger-action]');
      if (!btn || btn.disabled) return;
      const id = Number(btn.dataset.id);
      const action = btn.dataset.triggerAction;
      const tr = state.triggers.find((x) => x.id === id);
      if (!tr) return;
      if (action === 'edit') {
        fillTriggerForm(tr);
        hideAlert('msg-trigger');
        return;
      }
      if (action === 'enable' || action === 'disable') {
        btn.disabled = true;
        try {
          const res = await api('POST', '/api/triggers/' + encodeURIComponent(id) + '/' + action, {});
          const updated = res && res.trigger ? res.trigger : tr;
          setAlert('msg-trigger', action === 'enable'
            ? t('Trigger "{0}" enabled.', [updated.name])
            : t('Trigger "{0}" disabled.', [updated.name]), 'ok');
          await loadTriggers();
        } catch (err) {
          setAlert('msg-trigger', t('Trigger update failed — {0}', [err.message]), 'error');
        } finally {
          btn.disabled = false;
        }
        return;
      }
      if (action === 'audit') {
        try {
          const res = await api('GET', '/api/triggers/' + encodeURIComponent(id));
          if (res && res.trigger) renderTriggerAudit(res.trigger);
        } catch (err) {
          setAlert('msg-trigger', t('Could not load trigger audit — {0}', [err.message]), 'error');
        }
        return;
      }
      if (action === 'test') {
        openTriggerTest(tr);
        return;
      }
      if (action === 'delete') {
        showConfirm(t('Delete trigger?'), t('Delete trigger "{0}" (#{1})? Its metrics and audit history are removed.', [tr.name, tr.id]), t('Delete'), async () => {
          try {
            await api('DELETE', '/api/triggers/' + encodeURIComponent(id));
            setAlert('msg-trigger', t('Trigger "{0}" deleted.', [tr.name]), 'ok');
            if (state.triggerEditingId === id) resetTriggerForm();
            if (state.triggerAuditId === id) {
              state.triggerAuditId = null;
              if (els.triggerAuditPanel) els.triggerAuditPanel.hidden = true;
            }
            if (state.triggerTestId === id) closeTriggerTest();
          } catch (err) {
            setAlert('msg-trigger', t('Delete trigger failed — {0}', [err.message]), 'error');
          }
          await loadTriggers();
        });
      }
    });
    if (els.triggerTestForm) {
      els.triggerTestForm.addEventListener('submit', (ev) => {
        ev.preventDefault();
        submitTriggerTest();
      });
    }
    if (els.triggerTestCancel) {
      els.triggerTestCancel.addEventListener('click', () => closeTriggerTest());
    }
  }

  function bindLanguage() {
    const I = ocI18n();
    if (!I || !els.languageSelect) return;
    const initial = I.currentLanguage ? I.currentLanguage() : (I.normalizeLanguage ? I.normalizeLanguage('en') : 'en');
    state.language = initial;
    els.languageSelect.value = initial;
    els.languageSelect.addEventListener('change', () => {
      const lang = I.setLanguage(els.languageSelect.value);
      state.language = lang;
      els.languageSelect.value = lang;
    });
  }

  /* ------------------- DAI tools + SNMP trap preview ---------------- */

  function bindDaiTools() {
    if (!els.daiForm || !els.daiOutput) return;
    els.daiParseBtn.addEventListener('click', async () => {
      try {
        const data = await api('POST', '/api/dai/rules/parse', { xml: els.daiRules.value });
        els.daiOutput.textContent = JSON.stringify(data, null, 2);
        setAlert('msg-dai', 'Parsed ' + (data && data.count !== undefined ? data.count : 0) + ' DAI rule(s).', 'ok');
      } catch (err) {
        setAlert('msg-dai', 'Parse rules failed — ' + err.message, 'error');
      }
    });
    els.daiForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const payload = {
        xml: els.daiRules.value,
        segmentation_type_id: Number(els.daiSeg.value || 0),
        event_id: Number(els.daiEvent.value || 0),
      };
      try {
        const data = await api('POST', '/api/dai/match', payload);
        els.daiOutput.textContent = JSON.stringify(data, null, 2);
        const msg = data && data.matched
          ? 'Matched ' + data.action + ' (rule ' + data.rule_index + ').'
          : 'No rule matched this marker.';
        setAlert('msg-dai', msg, data && data.matched ? 'ok' : 'error');
      } catch (err) {
        setAlert('msg-dai', 'Match marker failed — ' + err.message, 'error');
      }
    });
  }

  function bindSnmpTraps() {
    if (!els.snmpTrapForm || !els.snmpTrapOutput) return;
    els.snmpTrapForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const kind = els.snmpTrapKind.value;
      const payload = {
        kind,
        server_name: els.snmpTrapServer.value.trim(),
      };
      const subject = els.snmpTrapSubject.value.trim();
      if (subject) payload.subject = subject;
      const state = els.snmpTrapState.value.trim();
      if (state) {
        if (kind === 'disk') payload.disk_state = state;
        else payload.state = state;
      }
      const ts = els.snmpTrapTs.value.trim();
      if (ts !== '') {
        const n = Number(ts);
        if (!Number.isInteger(n) || n < 0) {
          setAlert('msg-snmp-trap', 'Timestamp must be a non-negative integer.', 'error');
          return;
        }
        payload.timestamp_ms = n;
      }
      try {
        const data = await api('POST', '/api/snmp/traps/preview', payload);
        els.snmpTrapOutput.textContent = JSON.stringify(data, null, 2);
        setAlert('msg-snmp-trap', 'Trap preview ready: ' + (data && data.trapOid ? data.trapOid : 'ok') + '.', 'ok');
      } catch (err) {
        setAlert('msg-snmp-trap', 'Trap preview failed — ' + err.message, 'error');
      }
    });
  }

  /* --------------------------- Navigation --------------------------- */

  function syncAppNav(app) {
    for (const btn of document.querySelectorAll('.app-tab[data-app]')) {
      const on = btn.dataset.app === app;
      btn.setAttribute('aria-selected', on ? 'true' : 'false');
      btn.tabIndex = on ? 0 : -1;
    }
  }

  function syncSourceViewDom() {
    const view = state.sourceView;
    for (const btn of document.querySelectorAll('[data-source-view]')) {
      const on = btn.dataset.sourceView === view;
      btn.setAttribute('aria-selected', on ? 'true' : 'false');
      btn.tabIndex = on ? 0 : -1;
    }
    for (const panel of document.querySelectorAll('[data-source-view-panel]')) {
      panel.hidden = panel.dataset.sourceViewPanel !== view;
    }
    els.sourceWorkspaceTitle.textContent = SOURCE_VIEW_TITLES[view] || 'Source Manager';
    els.sourcesCount.hidden = view !== 'sources';
  }

  function selectApp(app) {
    if (!APPS.includes(app)) return;
    state.app = app;
    syncAppNav(app);
    let panelId;
    if (Object.prototype.hasOwnProperty.call(SOURCE_APP_TO_VIEW, app)) {
      state.sourceView = SOURCE_APP_TO_VIEW[app];
      syncSourceViewDom();
      panelId = 'panel-source-manager';
    } else {
      panelId = APP_PANELS[app];
    }
    for (const panel of document.querySelectorAll('.app-panel[data-panel]')) {
      panel.hidden = panel.id !== panelId;
    }
    refresh();
  }

  function selectSourceView(view) {
    if (!Object.prototype.hasOwnProperty.call(SOURCE_VIEW_TO_APP, view)) return;
    state.sourceView = view;
    state.app = SOURCE_VIEW_TO_APP[view];
    syncAppNav(state.app);
    syncSourceViewDom();
    refresh();
  }

  function selectSelectionTab(tab) {
    if (!['groups', 'status', 'channels'].includes(tab)) return;
    state.selectionTab = tab;
    for (const btn of document.querySelectorAll('[data-sel-tab]')) {
      const on = btn.dataset.selTab === tab;
      btn.setAttribute('aria-selected', on ? 'true' : 'false');
      btn.tabIndex = on ? 0 : -1;
    }
    for (const view of document.querySelectorAll('[data-sel-view]')) {
      view.hidden = view.dataset.selView !== tab;
    }
  }

  function bindRovingTablist(container, itemSelector, onActivate, orientation) {
    container.addEventListener('keydown', (ev) => {
      const items = Array.from(container.querySelectorAll(itemSelector));
      const idx = items.indexOf(document.activeElement);
      if (idx === -1) return;
      const prevKeys = orientation === 'vertical' ? ['ArrowUp', 'ArrowLeft'] : ['ArrowLeft', 'ArrowUp'];
      const nextKeys = orientation === 'vertical' ? ['ArrowDown', 'ArrowRight'] : ['ArrowRight', 'ArrowDown'];
      let next = -1;
      if (nextKeys.includes(ev.key)) next = (idx + 1) % items.length;
      else if (prevKeys.includes(ev.key)) next = (idx - 1 + items.length) % items.length;
      else if (ev.key === 'Home') next = 0;
      else if (ev.key === 'End') next = items.length - 1;
      if (next === -1) return;
      ev.preventDefault();
      items[next].focus();
      onActivate(items[next]);
    });
  }

  function bindNavigation() {
    els.appNav.addEventListener('click', (ev) => {
      const btn = closestFromEvent(ev, '.app-tab[data-app]');
      if (btn) selectApp(btn.dataset.app);
    });
    bindRovingTablist(els.appNav, '.app-tab[data-app]', (btn) => selectApp(btn.dataset.app), 'horizontal');

    const subnav = document.querySelector('.subnav');
    subnav.addEventListener('click', (ev) => {
      const btn = closestFromEvent(ev, '[data-source-view]');
      if (btn) selectSourceView(btn.dataset.sourceView);
    });
    bindRovingTablist(subnav, '[data-source-view]', (btn) => selectSourceView(btn.dataset.sourceView), 'horizontal');

    const segTabs = document.querySelector('.seg-tabs');
    segTabs.addEventListener('click', (ev) => {
      const btn = closestFromEvent(ev, '[data-sel-tab]');
      if (btn) selectSelectionTab(btn.dataset.selTab);
    });
    bindRovingTablist(segTabs, '[data-sel-tab]', (btn) => selectSelectionTab(btn.dataset.selTab), 'vertical');

    for (const btn of document.querySelectorAll('[data-goto-app]')) {
      btn.addEventListener('click', () => selectApp(btn.dataset.gotoApp));
    }
  }

  /* ---------------------------- Refresh loop ------------------------ */

  async function refresh() {
    if (state.refreshing) {
      state.pendingRefresh = true;
      return;
    }
    state.refreshing = true;
    try {
      await refreshHealth();
      await loadResourceStatus();
      const app = state.app;
      if (app === 'live-capture') {
        await loadChannels();
        await loadChannelGroups();
        await loadSettings();
        await loadPreview();
        renderChannels();
        applySettingsToControls();
        await Promise.all([loadWorkflows(), loadJobs(), loadStores(), loadOutputTemplates()]);
      } else if (app === 'tape-capture') {
        await loadChannels();
        await loadSettings();
        await loadPreview();
        await loadTape();
        await Promise.all([loadWorkflows(), loadJobs(), loadStores(), loadOutputTemplates()]);
      } else if (app === 'group-portal') {
        await loadGroups();
      } else if (app === 'live-stream') {
        await loadSettings();
      } else if (Object.prototype.hasOwnProperty.call(SOURCE_APP_TO_VIEW, app)) {
        await loadSources();
        if (state.sourceView === 'sources') {
          await loadSourceDefs();
        } else if (state.sourceView === 'stores') {
          await loadSettings();
          await loadStores();
        } else if (state.sourceView === 'settings') {
          await loadSettings();
        } else if (state.sourceView === 'triggers') {
          await loadTriggers();
        }
      } else if (app === 'snmp') {
        await loadSnmp();
      }
    } finally {
      state.refreshing = false;
      if (state.pendingRefresh) {
        state.pendingRefresh = false;
        refresh();
      }
    }
  }

  bindNavigation();
  bindChannels();
  bindWorkflows();
  bindTape();
  bindGroups();
  bindLiveStream();
  bindSourceDefs();
  bindStores();
  bindTriggers();
  bindLanguage();
  bindDaiTools();
  bindSnmpTraps();
  resetStoreForm();
  resetTriggerForm();
  syncSegment(els.chTrigger, els.chSegment);
  syncSegment(els.wfTrigger, els.wfSegment);
  syncSegment(els.tapeTrigger, els.tapeSegment);
  syncWfMode();
  resetTapeForm();
  resetGroupForm();
  resetClipForm();
  initActionEditor();
  bindActionEditor();
  bindOutputTemplates();
  loadOutputTemplates();
  applyAdvancedMode();
  applySettingsToControls();
  syncRecordTimed();
  selectSelectionTab('channels');

  refresh();
  setInterval(refresh, REFRESH_MS);
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) refresh();
  });
})();
