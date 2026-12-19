/* OpenCapture console — self-contained dashboard logic (no external dependencies). */
(() => {
  'use strict';

  const REFRESH_MS = 2000;
  const STATE_ORDER = ['Waiting', 'Queued', 'Recording', 'Pending', 'Complete', 'Failed'];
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
    tapeEditingId: null,
    groups: [],
    groupEditingId: null,
    sourceDefs: [],
    stores: [],
    storeThresholds: null,
    settings: null,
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
    groupFilterClear: $('group-filter-clear'),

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

    // Group Portal
    groupsCount: $('groups-count'),
    groupListCount: $('group-list-count'),
    groupForm: $('group-form'),
    groupFormTitle: $('group-form-title'),
    groupFormMode: $('group-form-mode'),
    groupName: $('group-name'),
    groupAddress: $('group-address'),
    groupPort: $('group-port'),
    groupUsers: $('group-users'),
    groupSubmit: $('group-submit'),
    groupCancelEdit: $('group-cancel-edit'),
    groupsBody: $('groups-body'),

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
    storeName: $('store-name'),
    storeLocation: $('store-location'),
    storeAlias: $('store-alias'),
    storeUsed: $('store-used'),
    storesBody: $('stores-body'),
    storesCount: $('stores-count'),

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

  function renderChannelCard(c) {
    const selected = c.id === state.selectedChannelId;
    const actions = [['record', 'Record'], ['stop', 'Stop'], ['complete', 'Complete'], ['reset', 'Reset']];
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
      h('div', { class: 'channel-card-meta' },
        h('span', { class: 'mono', text: '#' + c.id }),
        h('span', { class: 'tag', text: c.trigger }),
        h('span', { class: 'card-source', text: c.source }),
        c.trigger === 'RecurringSegment' ? h('span', { class: 'card-seg mono', text: c.segment_minutes + ' min' }) : null),
      h('div', { class: 'pipeline-chips', role: 'group', 'aria-label': 'Pipeline stages' }, channelChips(c, selected)),
      h('div', { class: 'card-actions row-actions' },
        actions.map(([action, label]) => h('button', {
          class: 'btn sm action-' + action,
          type: 'button',
          dataset: { action, id: String(c.id) },
          title: label + ' channel #' + c.id,
        }, label))));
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
    const word = stateWord(c);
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
      h('span', { class: 'pd-state', text: 'Preview Slate · ' + word }),
      h('span', { class: 'pd-note', text: '/api/channels/' + c.id + '/slate.svg' }));

    const details = h('dl', { class: 'kv detail-list' },
      h('dt', { text: 'Workflow Name' }), h('dd', { text: c.name }),
      h('dt', { text: 'Channel' }), h('dd', { text: '#' + c.id }),
      h('dt', { text: 'Source' }), h('dd', { text: c.source }),
      h('dt', { text: 'Trigger Type' }), h('dd', { text: c.trigger }),
      h('dt', { text: 'Current State' }), h('dd', null, badge(c.state), word !== c.state ? h('span', { class: 'state-word', text: ' ' + word }) : null),
      h('dt', { text: 'Segment Duration' }), h('dd', { text: c.trigger === 'RecurringSegment' ? c.segment_minutes + ' min' : '—' }));

    append(els.channelDisplay, [
      display,
      h('div', { class: 'output-blocks' }, outputBlock('Primary Output', primary), outputBlock('Secondary Output', secondary)),
      details,
    ]);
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
    }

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
      hideAlert('load-channels');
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
    state.selectedChannelId = id;
    renderChannels();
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
      ? 'Choose channels to start. Only channels in Waiting or Queued can start recording; the same base name and timing options are sent to every selected channel.'
      : 'Start recording on this channel.';

    // Reset the real Record options for this dialog session.
    els.recordBaseName.value = '';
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

  /** Build the Record request body from the dialog fields; returns { error } on invalid input. */
  function recordPayloadFromDialog() {
    const opts = {};
    const base = els.recordBaseName.value.trim();
    if (base) opts.base_name = base;
    const timed = els.recordTimed.checked && !els.recordTimed.disabled;
    if (!timed) return { opts };
    const start = els.recordStart.value.trim();
    if (!start) return { error: 'Start (Timecode) is required for Timed Recording (HH:MM:SS:FF).' };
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
      if (stop) opts.stop_timecode = stop;
    }
    if (els.recordIgnoreDisc.checked) opts.ignore_discontinuity = true;
    return { opts };
  }

  async function submitRecordDialog() {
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
    renderChannels();
    await loadJobs();
  }

  function recordAll() {
    const ready = state.channels.filter((c) => ELIGIBLE_RECORD.includes(c.state));
    if (ready.length === 0) {
      setAlert('msg-channels', 'Record All: no channels are ready to record (Waiting or Queued).', 'error');
      return;
    }
    openRecordDialog(state.channels.map((c) => c.id), 'gang');
  }

  async function stopAll() {
    if (state.busyAll) return;
    const recording = state.channels.filter((c) => c.state === 'Recording');
    if (recording.length === 0) {
      setAlert('msg-channels', 'Stop All: no channels are currently recording.', 'error');
      return;
    }
    state.busyAll = true;
    els.stopAllBtn.disabled = true;
    const stopped = [];
    const failed = [];
    for (const c of recording) {
      try {
        const res = await api('POST', '/api/channels/' + encodeURIComponent(c.id) + '/stop', {});
        stopped.push('#' + c.id + ' → ' + (res && res.state ? res.state : 'ok'));
      } catch (err) {
        failed.push('#' + c.id + ': ' + err.message);
      }
    }
    state.busyAll = false;
    els.stopAllBtn.disabled = false;
    if (stopped.length && failed.length === 0) {
      setAlert('msg-channels', 'Stop: ' + stopped.join(', '), 'ok');
    } else if (stopped.length) {
      setAlert('msg-channels', 'Stop: ' + stopped.join(', ') + ' · Failed: ' + failed.join('; '), 'error');
    } else {
      setAlert('msg-channels', 'Stop All failed: ' + failed.join('; '), 'error');
    }
    await loadChannels();
    await loadJobs();
  }

  function bindChannels() {
    els.channelCards.addEventListener('click', (ev) => {
      const actionBtn = closestFromEvent(ev, 'button[data-action]');
      if (actionBtn) {
        if (actionBtn.disabled) return;
        const id = Number(actionBtn.dataset.id);
        const action = actionBtn.dataset.action;
        if (action === 'record') openRecordDialog([id], 'single');
        else runChannelAction(id, action, actionBtn);
        return;
      }
      const selectEl = closestFromEvent(ev, '[data-select]');
      const card = closestFromEvent(ev, '.channel-card');
      const id = Number(selectEl ? selectEl.dataset.select : card ? card.dataset.id : NaN);
      if (id && id !== state.selectedChannelId) selectChannel(id);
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
      append(els.workflowsBody, state.workflows.map((w) => workflowRow(w, false)));
    }
  }

  async function loadWorkflows() {
    try {
      const data = await api('GET', '/api/workflows');
      state.workflows = data && Array.isArray(data.workflows) ? data.workflows : [];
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

  function bindWorkflows() {
    els.wfTrigger.addEventListener('change', () => syncSegment(els.wfTrigger, els.wfSegment));
    for (const radio of document.querySelectorAll('input[name="wf-mode"]')) {
      radio.addEventListener('change', syncWfMode);
    }

    els.workflowsBody.addEventListener('click', (ev) => {
      const btn = closestFromEvent(ev, 'button[data-action]');
      if (!btn || btn.disabled) return;
      const action = btn.dataset.action;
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

  function setControlValue(form, key, value) {
    const input = form.querySelector('[data-cfg-key="' + key + '"]');
    if (!input) return;
    if (input.dataset.cfgType === 'bool') input.checked = value === true;
    else input.value = value === null || value === undefined ? '' : String(value);
  }

  function configInputField(key, value) {
    const label = CONFIG_LABELS[key] || key;
    const hint = CONFIG_HINTS[key] || null;
    if (typeof value === 'boolean') {
      return h('label', { class: 'check cfg-check' },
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
    if (isNumber) attrs.step = '1';
    const bounds = CONFIG_BOUNDS[key];
    if (bounds) {
      attrs.min = String(bounds[0]);
      if (bounds[1] !== null) attrs.max = String(bounds[1]);
    }
    return h('label', { class: 'cfg-field' },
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
      return;
    }
    append(els.configureSources, state.sourceTypes.map((entry) => renderConfigureForm(entry)));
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
        config[key] = Number(raw);
      } else config[key] = input.value;
    }
    if (bad.length) {
      setAlert('msg-source-defs', 'These fields must be whole numbers: ' + bad.join(', ') + '.', 'error');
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

  function renderStores() {
    const list = state.stores;
    els.storesCount.textContent = plural(list.length, 'store');
    els.storesBody.replaceChildren();
    if (list.length === 0) {
      els.storesBody.appendChild(emptyRow(7, 'No Live Stores yet. Add one above.'));
      return;
    }
    append(els.storesBody, list.map((s) => {
      const used = typeof s.used_pct === 'number' ? s.used_pct : 0;
      const stateName = String(s.disk_state || 'Ok');
      const th = state.storeThresholds;
      const thText = th ? 'warn ' + th.warn_pct + '% / critical ' + th.critical_pct + '%' : 'default thresholds';
      return h('tr', null,
        h('td', { class: 'strong', text: s.name }),
        h('td', { class: 'mono', text: s.location }),
        h('td', { class: 'mono', text: s.alias ? s.alias : '—' }),
        h('td', null, h('span', { class: 'tag', text: s.enabled ? 'Enabled' : 'Disabled' })),
        h('td', { class: 'mono', text: String(used) + '%' }),
        h('td', null, h('span', { class: 'badge disk-' + stateName.toLowerCase(), title: 'disk_state ' + stateName + ' at ' + used + '% used (' + thText + ')', text: stateName })),
        h('td', null, h('div', { class: 'row-actions' },
          h('button', { class: 'btn sm danger action-delete', type: 'button', dataset: { action: 'delete', name: s.name }, title: 'Delete Live Store ' + s.name }, 'Delete'))));
    }));
  }

  async function loadStores() {
    try {
      const data = await api('GET', '/api/stores');
      state.stores = data && Array.isArray(data.stores) ? data.stores : [];
      state.storeThresholds = data && data.thresholds ? data.thresholds : null;
      hideAlert('load-stores');
      renderStores();
    } catch (err) {
      setAlert('load-stores', 'Could not load Live Stores — ' + err.message, 'error');
    }
  }

  function bindStores() {
    els.storeForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const name = els.storeName.value.trim();
      const location = els.storeLocation.value.trim();
      const alias = els.storeAlias.value.trim();
      const usedRaw = els.storeUsed.value.trim();
      const used = usedRaw === '' ? 0 : Number(usedRaw);
      if (!name || !location) {
        setAlert('msg-store', 'Live Store name and location are required.', 'error');
        return;
      }
      if (!Number.isFinite(used) || used < 0 || used > 100) {
        setAlert('msg-store', 'Disk used % must be a number between 0 and 100.', 'error');
        return;
      }
      const payload = { name, location, used_pct: used };
      if (alias) payload.alias = alias;
      const submit = els.storeForm.querySelector('button[type="submit"]');
      if (submit) submit.disabled = true;
      try {
        const res = await api('POST', '/api/stores', payload);
        const store = res && res.store ? res.store : {};
        setAlert('msg-store', 'Live Store "' + store.name + '" added · disk state ' + store.disk_state + ' (' + store.used_pct + '% used).', 'ok');
        els.storeForm.reset();
      } catch (err) {
        setAlert('msg-store', 'Add Live Store failed — ' + err.message, 'error');
      } finally {
        if (submit) submit.disabled = false;
      }
      await loadStores();
    });
    els.storesBody.addEventListener('click', async (ev) => {
      const btn = closestFromEvent(ev, 'button[data-action="delete"]');
      if (!btn || btn.disabled) return;
      const name = btn.dataset.name || '';
      btn.disabled = true;
      try {
        await api('DELETE', '/api/stores/' + encodeURIComponent(name));
        setAlert('msg-store', 'Live Store "' + name + '" deleted.', 'ok');
      } catch (err) {
        setAlert('msg-store', 'Delete Live Store failed — ' + err.message, 'error');
      }
      await loadStores();
    });
  }

  /* ---------------------- Settings + Live Stream -------------------- */

  function setIdleValue(el, value) {
    if (!el) return;
    if (document.activeElement === el || el.dataset.dirty === '1') return;
    if (el.value !== value) el.value = value;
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
    } catch (err) {
      setAlert('load-stream', 'Could not load settings — ' + err.message, 'error');
      setAlert('load-settings', 'Could not load settings — ' + err.message, 'error');
    }
  }

  async function saveSettings(payload, msgId, okText) {
    try {
      const data = await api('POST', '/api/settings', payload);
      state.settings = data || null;
      for (const el of [els.settingsLiveUrl, els.settingsWarn, els.settingsCritical, els.settingsExpiry, els.liveStreamUrl]) {
        if (el) delete el.dataset.dirty;
      }
      syncSettingsInputs();
      renderLiveStream();
      setAlert(msgId, okText, 'ok');
      await loadStores();
      return true;
    } catch (err) {
      setAlert(msgId, 'Save settings failed — ' + err.message, 'error');
      return false;
    }
  }

  function bindLiveStream() {
    for (const el of [els.settingsLiveUrl, els.settingsWarn, els.settingsCritical, els.settingsExpiry, els.liveStreamUrl]) {
      if (el) el.addEventListener('input', () => { el.dataset.dirty = '1'; });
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
      const submit = els.settingsForm.querySelector('button[type="submit"]');
      if (submit) submit.disabled = true;
      await saveSettings(
        { live_stream_url: live, warn_pct: warn, critical_pct: crit, job_expiry_hours: exp },
        'msg-settings',
        'Settings saved: thresholds ' + warn + '% / ' + crit + '%, job expiry ' + (exp === 0 ? 'disabled' : exp + ' h') + '.'
      );
      if (submit) submit.disabled = false;
    });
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
      els.tapeJobsBody.appendChild(emptyRow(6, 'No Tape jobs yet. Run a Tape workflow above.'));
      return;
    }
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

  async function loadTape() {
    try {
      const [wfData, jobData] = await Promise.all([
        api('GET', '/api/workflows?action=Tape'),
        api('GET', '/api/jobs?action=Tape'),
      ]);
      state.tapeWorkflows = wfData && Array.isArray(wfData.workflows) ? wfData.workflows : [];
      state.tapeJobs = jobData && Array.isArray(jobData.jobs) ? jobData.jobs : [];
      if (state.tapeEditingId !== null && !state.tapeWorkflows.some((w) => w.id === state.tapeEditingId)) {
        resetTapeForm();
      }
      hideAlert('load-tape');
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
      return h('tr', null,
        h('td', { class: 'mono', text: '#' + id }),
        h('td', { class: 'strong', text: g.name }),
        h('td', { class: 'mono', text: g.address }),
        h('td', { class: 'mono', text: String(g.port) }),
        h('td', null, users.length
          ? h('div', { class: 'tag-list' }, users.map((u) => h('span', { class: 'tag', title: u.role, text: u.name + ' · ' + u.role })))
          : h('span', { class: 'muted', text: '—' })),
        h('td', null, h('div', { class: 'row-actions' },
          h('button', { class: 'btn sm action-edit', type: 'button', dataset: { action: 'edit', id }, title: 'Edit group #' + id }, 'Edit'),
          h('button', { class: 'btn sm danger action-delete', type: 'button', dataset: { action: 'delete', id }, title: 'Delete group #' + id }, 'Delete'))));
    }));
  }

  async function loadGroups() {
    try {
      const data = await api('GET', '/api/groups');
      state.groups = data && Array.isArray(data.groups) ? data.groups : [];
      if (state.groupEditingId !== null && !state.groups.some((g) => g.id === state.groupEditingId)) {
        resetGroupForm();
      }
      hideAlert('load-groups');
      renderGroups();
    } catch (err) {
      setAlert('load-groups', 'Could not load groups — ' + err.message, 'error');
    }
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
      const payload = { name, address, port, users: parsed.users };
      const editingId = state.groupEditingId;
      els.groupForm.dataset.busy = '1';
      els.groupSubmit.disabled = true;
      try {
        const res = editingId
          ? await api('PUT', '/api/groups/' + encodeURIComponent(editingId), payload)
          : await api('POST', '/api/groups', payload);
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
      if (btn.dataset.action === 'edit') {
        startGroupEdit(group);
        return;
      }
      if (btn.dataset.action === 'delete') {
        btn.disabled = true;
        try {
          await api('DELETE', '/api/groups/' + encodeURIComponent(id));
          if (state.groupEditingId === id) resetGroupForm();
          setAlert('msg-groups', 'Group #' + id + ' "' + group.name + '" deleted.', 'ok');
        } catch (err) {
          setAlert('msg-groups', 'Delete group failed — ' + err.message, 'error');
        }
        await loadGroups();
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
      const app = state.app;
      if (app === 'live-capture') {
        await loadChannels();
        await loadChannelGroups();
        renderChannels();
        await Promise.all([loadWorkflows(), loadJobs()]);
      } else if (app === 'tape-capture') {
        await loadChannels();
        await loadTape();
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
  bindDaiTools();
  bindSnmpTraps();
  syncSegment(els.chTrigger, els.chSegment);
  syncSegment(els.wfTrigger, els.wfSegment);
  syncSegment(els.tapeTrigger, els.tapeSegment);
  syncWfMode();
  resetTapeForm();
  resetGroupForm();
  syncRecordTimed();
  selectSelectionTab('channels');

  refresh();
  setInterval(refresh, REFRESH_MS);
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) refresh();
  });
})();
