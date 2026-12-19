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
    channels: [],
    workflows: [],
    jobs: [],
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

    // Source Manager workspace
    sourceWorkspaceTitle: $('source-workspace-title'),
    sourcesCount: $('sources-count'),
    srtDefaults: $('srt-defaults'),
    sourcesGrid: $('sources-grid'),
    configureSources: $('configure-sources'),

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

  function visibleChannels() {
    const pattern = els.channelFilter.value;
    const sort = els.channelSort.value;
    const comparators = {
      name: (a, b) => a.name.localeCompare(b.name),
      source: (a, b) => a.source.localeCompare(b.source) || a.name.localeCompare(b.name),
      trigger: (a, b) => String(a.trigger).localeCompare(String(b.trigger)) || a.name.localeCompare(b.name),
    };
    return state.channels.filter((c) => matchesFilter(c.name, pattern)).sort(comparators[sort] || comparators.name);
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

    // Channel Groups
    els.selectionGroups.replaceChildren(
      h('button', { class: 'sel-item active', type: 'button', 'aria-pressed': 'true', dataset: { group: 'all' }, title: 'All channels on this host' },
        h('span', { class: 'name', text: 'All Channels' }),
        h('span', { class: 'sel-count', text: String(channels.length) })),
    );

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

    const display = h('div', {
      class: 'preview-display',
      role: 'img',
      'aria-label': 'Preview Display placeholder for ' + c.name + ', state ' + c.state,
    },
      h('span', { class: 'pd-state', text: 'Preview Display · ' + word }),
      h('span', { class: 'pd-name', text: c.name }),
      h('span', { class: 'pd-sub', text: c.source + ' · ' + c.trigger }),
      h('span', { class: 'pd-note', text: 'Video preview is not available in this build' }));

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
      els.channelCards.appendChild(h('div', { class: 'cards-empty card', text: 'No channels match this Name Filter.' }));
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
    els.recordTimedNote.hidden = !anyRecurring;
    els.recordDialogSub.textContent = mode === 'gang'
      ? 'Choose channels to start. Only channels in Waiting or Queued can start recording.'
      : 'Start recording on this channel.';

    if (!els.recordDialog.open) els.recordDialog.showModal();
    const first = els.recordChannels.querySelector('input:not(:disabled)');
    if (first) first.focus();
    else els.recordConfirmBtn.focus();
  }

  function closeRecordDialog() {
    if (els.recordDialog.open) els.recordDialog.close();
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
    hideAlert('record-dialog-msg');
    state.recordDialog.busy = true;
    els.recordConfirmBtn.disabled = true;
    els.recordConfirmBtn.textContent = 'Recording…';

    const started = [];
    const failed = [];
    for (const id of selected) {
      try {
        const res = await api('POST', '/api/channels/' + encodeURIComponent(id) + '/record', {});
        started.push('#' + id + ' → ' + (res && res.state ? res.state : 'ok'));
      } catch (err) {
        failed.push('#' + id + ': ' + err.message);
      }
    }

    state.recordDialog.busy = false;
    resetRecordButton();
    closeRecordDialog();
    if (started.length && failed.length === 0) {
      setAlert('msg-channels', 'Record started: ' + started.join(', '), 'ok');
    } else if (started.length) {
      setAlert('msg-channels', 'Record started: ' + started.join(', ') + ' · Failed: ' + failed.join('; '), 'error');
    } else {
      setAlert('msg-channels', 'Record failed: ' + failed.join('; '), 'error');
    }
    await loadChannels();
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

    els.recordAllBtn.addEventListener('click', recordAll);
    els.stopAllBtn.addEventListener('click', stopAll);
    els.channelSort.addEventListener('change', renderChannels);
    els.channelFilter.addEventListener('input', renderChannels);
    els.channelFilter.title = 'Filter by workflow name; * is a wildcard';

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

  function renderWorkflows() {
    els.workflowsCount.textContent = plural(state.workflows.length, 'workflow');
    const rows = state.workflows.map((w) => {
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
          h('button', {
            class: 'btn sm danger action-delete',
            type: 'button',
            dataset: { action: 'delete', id },
            title: 'Delete workflow #' + id,
          }, 'Delete'))));
    });
    els.workflowsBody.replaceChildren();
    if (rows.length === 0) els.workflowsBody.appendChild(emptyRow(7, 'No workflows yet. Create one above.'));
    else append(els.workflowsBody, rows);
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

  function renderJobs() {
    els.jobsCount.textContent = plural(state.jobs.length, 'job');
    const names = new Map(state.channels.map((c) => [c.id, c.name]));
    const rows = state.jobs.map((job) => h('tr', null,
      h('td', { class: 'mono', text: '#' + job.id }),
      h('td', null,
        h('span', { class: 'mono', text: '#' + job.channel_id }),
        names.has(job.channel_id) ? ' ' + names.get(job.channel_id) : ''),
      h('td', { class: 'mono', text: job.base_name ? job.base_name : '—' }),
      h('td', null, badge(job.state))));
    els.jobsBody.replaceChildren();
    if (rows.length === 0) els.jobsBody.appendChild(emptyRow(4, 'No jobs yet. Record a channel or run a workflow.'));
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

  let cfgFieldSeq = 0;

  const CHECK = (label, key, extra) => Object.assign({ label, type: 'checkbox', key }, extra || {});
  const TEXT = (label, placeholder, key, extra) => Object.assign({ label, placeholder, key }, extra || {});
  const NUM = (label, key, min, max, placeholder, hint) => ({ label, type: 'number', key, min, max, placeholder, hint });
  const SELECT = (label, options, extra) => Object.assign({ label, type: 'select', options }, extra || {});

  /**
   * Documented "Configure Source" fields per source type, grouped by fieldset.
   * Every field is rendered disabled: this build exposes GET /api/source-types but no source
   * write API. Fields carrying `key` are prefilled from the type's `defaults` when present.
   */
  const CONFIGURE_SOURCE = [
    {
      kind: 'SDI',
      title: 'Configure Source - SDI',
      note: 'Opened from the Sources Panel edit control. While a source is captured only Name and Description remain editable.',
      groups: [
        { legend: 'Identity', fields: [TEXT('Name', 'SDI 1'), TEXT('Description', 'Practical description')] },
        { legend: 'Capability', fields: [
          CHECK('Force 8-Bit Video', 'force_8bit_video'),
          CHECK('Ignore VPID'),
          CHECK('Freeze on LOS'),
          CHECK('Preferred Processor'),
          CHECK('Use Inverse Telecine'),
          CHECK('Raw Ancillary Dump'),
          CHECK('Cisco ID3'),
          CHECK('Extended RS422 Status'),
        ] },
        { legend: 'Timecode', fields: [
          SELECT('Timecode Source', ['Source', 'Computer Clock', 'None', 'Analog LTC', 'RS422']),
          CHECK('Free Run Timecode'),
          NUM('Max Time-Shift', 'max_time_shift_secs', 0, 10, null, 'seconds; maximum 10'),
        ] },
        { legend: 'Loss of Signal', fields: [
          TEXT('LOS Video Test Pattern', 'Used when Freeze on LOS is off'),
          TEXT('LOS Audio Test Signal', 'Audio during loss of signal'),
        ] },
        { legend: 'Video / Format', fields: [
          SELECT('Video Mode', ['SingleLink Video Input', 'SingleLink Video Input with Loop Through', 'QuadLink Video Input', 'QuadLink Loop Thru Video Input']),
          TEXT('Initial Video Format', 'Incoming signal format'),
          NUM('Line Offset', null, -4, 4, '0', 'default 0; range -4..+4 lines'),
          CHECK('Ignore Format Match Check'),
          CHECK('PsF Hint'),
          SELECT('3G SDI Signal Level', ['Automatic', 'Level A', 'Level B']),
          SELECT('Quad-Link Image Division', ['Automatic', 'Square', '2SI']),
        ] },
        { legend: 'Overlays (Loop Thru)', fields: [
          CHECK('Overlay Border on Loop Thru'),
          CHECK('Overlay Source Name on Loop Thru'),
          CHECK('Overlay Timecode on Loop Thru'),
          CHECK('Overlay Workflows on Loop Thru'),
          TEXT('Overlay Border Color', 'Color'),
          NUM('Overlay Border Thickness', null, 0, null, null, 'pixels'),
        ] },
      ],
    },
    {
      kind: 'TS',
      title: 'Configure Source - Transport Stream',
      note: 'Transport Stream over UDP or RTP input. While captured only Name and Description remain editable.',
      groups: [
        { legend: 'Identity', fields: [TEXT('Name', 'TS 1'), TEXT('Description', 'Practical description')] },
        { legend: 'Network', fields: [
          TEXT('Multicast Group IP Address', '239.0.0.1', 'multicast_ip'),
          TEXT('Network Interface', 'Local NIC / IP'),
          CHECK('Enable SSM', 'enable_ssm'),
          TEXT('Source Filter', 'Accepted source IPs (SSM)'),
          NUM('Port Number', 'port', 1, 65535, '1234', 'UDP port'),
          NUM('Program Number', null, 1, 65535, 'First available', '1-65535 from PAT'),
          CHECK('TS over RTP', 'ts_over_rtp'),
        ] },
        { legend: 'Capability', fields: [
          NUM('Max Time-Shift', 'max_time_shift_secs', 0, 10, null, 'seconds; maximum 10'),
          CHECK('Force 8-Bit Video', 'force_8bit_video'),
          CHECK('Preferred Processor'),
          CHECK('Cisco ID3'),
          CHECK('Use Inverse Telecine'),
        ] },
        { legend: 'Timecode', fields: [
          SELECT('Timecode Source', ['Source', 'Computer Clock', 'None']),
          CHECK('Free Run Timecode'),
          CHECK('Compensate for Computer Clock Drift'),
        ] },
        { legend: 'Loss of Signal', fields: [
          CHECK('Freeze on LOS'),
          TEXT('LOS Video Test Pattern'),
          TEXT('LOS Audio Test Signal'),
        ] },
      ],
    },
    {
      kind: 'RTMP',
      title: 'Configure Source - RTMP',
      note: 'Once an RTMP source is created only Name, Description and Preferred Processor stay editable. The listener port lives in System Settings (default 1935).',
      groups: [
        { legend: 'Identity', fields: [TEXT('Name', 'RTMP 1'), TEXT('Description', 'Practical description')] },
        { legend: 'Stream', fields: [
          TEXT('Stream Name', 'myStream', 'stream_name'),
          NUM('Max Time-Shift', 'max_time_shift_secs', 0, 10, null, 'seconds; maximum 10'),
          CHECK('Preferred Processor'),
        ] },
        { legend: 'Timecode', fields: [
          SELECT('Timecode Source', ['Source', 'Computer Clock', 'None']),
          CHECK('Free Run Timecode'),
          CHECK('Compensate for Computer Clock Drift'),
        ] },
        { legend: 'Loss of Signal', fields: [
          CHECK('Freeze on LOS'),
          TEXT('LOS Video Test Pattern'),
          TEXT('LOS Audio Test Signal'),
        ] },
      ],
    },
    {
      kind: 'SRT',
      title: 'Configure Source - SRT',
      note: 'SRT receiver defaults are the normative OpenCapture values shown under SRT defaults above; flow control x 1472 must exceed the buffer size. While captured only Name stays editable.',
      groups: [
        { legend: 'Identity', fields: [TEXT('Name', 'SRT 1'), TEXT('Description', 'Practical description')] },
        { legend: 'Connection', fields: [
          CHECK('SRT Caller Mode'),
          TEXT('SRT Stream Address', 'Listener IP when caller mode is on'),
          TEXT('Network Interface', 'Server NIC IP'),
          NUM('Port Number', null, 1, 65535, 'Listener / caller port', 'listener and caller mode'),
          CHECK('AES Encryption'),
          TEXT('AES Encryption Passphrase', '10-79 characters'),
          TEXT('AES Encryption Key Length', 'Menu (options not documented)'),
        ] },
        { legend: 'Receiver tuning', fields: [
          NUM('SRT Buffer Size', 'buffer_bytes', 0, null, null, 'bytes; default 120 MB'),
          NUM('SRT Latency', 'latency_ms', 0, null, null, 'ms'),
          NUM('SRT Flow Control', 'flow_control_packets', 0, null, null, 'packets; flow control x 1472 must exceed the buffer'),
        ] },
        { legend: 'Capability', fields: [
          CHECK('Force 8-Bit Video', 'force_8bit_video'),
          CHECK('Preferred Processor'),
          NUM('Max Time-Shift', 'max_time_shift_secs', 0, 10, null, 'seconds; maximum 10'),
        ] },
        { legend: 'Timecode', fields: [
          SELECT('Timecode Source', ['Source', 'Computer Clock', 'None']),
          CHECK('Free Run Timecode'),
          CHECK('Compensate for Computer Clock Drift'),
        ] },
        { legend: 'Loss of Signal', fields: [
          CHECK('Freeze on LOS'),
          TEXT('LOS Video Test Pattern'),
          TEXT('LOS Audio Test Signal'),
        ] },
      ],
    },
    {
      kind: 'NDI',
      title: 'Configure Source - NDI',
      note: 'Stream is populated from NDI Access Discovery (TCP 5960). Creating a new NDI source is preferred over editing an existing one.',
      groups: [
        { legend: 'Identity', fields: [TEXT('Name', 'NDI 1'), TEXT('Description', 'Practical description')] },
        { legend: 'Discovery', fields: [
          TEXT('Stream', 'Stream identity from Access Discovery', 'stream'),
          NUM('Max Time-Shift', 'max_time_shift_secs', 0, 10, null, 'seconds; maximum 10'),
        ] },
        { legend: 'Timecode', fields: [
          SELECT('Timecode Source', ['Source', 'Computer Clock', 'None']),
          CHECK('Free Run Timecode'),
        ] },
        { legend: 'Loss of Signal', fields: [
          CHECK('Freeze on LOS'),
          TEXT('LOS Video Test Pattern'),
          TEXT('LOS Audio Test Signal'),
        ] },
      ],
    },
    {
      kind: 'ST2110',
      title: 'Configure Source - ST 2110',
      note: 'Requires the documented ST 2110 + NMOS option. NMOS registration defaults (registry API 1.3, node port 4212, connection port 3215) live in System Settings.',
      groups: [
        { legend: 'Identity', fields: [TEXT('Name', 'ST2110 1'), TEXT('Description', 'Practical description')] },
        { legend: 'Network & NMOS', fields: [
          TEXT('Network Interface', 'Primary interface'),
          TEXT('Secondary Network Interface', 'Secondary interface'),
          CHECK('NMOS', 'nmos'),
          NUM('Max Audio Streams', 'max_audio_streams', 1, 4, null, 'up to 4 discrete NMOS audio streams'),
          TEXT('Video SDP File', 'SDP URL (NMOS disabled)'),
          TEXT('Audio SDP File(s)', 'Up to 4 SDP URLs, one per line'),
          TEXT('Ancillary SDP File', 'Optional SDP URL for ancillary data'),
          TEXT('Video | Audio | Ancillary Media Index', 'Index of the media file'),
        ] },
        { legend: 'Capability', fields: [
          CHECK('Force 8-Bit Video', 'force_8bit_video'),
          CHECK('2022-7 HW Mode', null, { checkedByDefault: true }),
          NUM('Sync Timeout', null, 0, null, '2000', 'ms; default 2000'),
          CHECK('Preferred Processor'),
          TEXT('Initial Video Format', 'Format ingested without a video signal'),
          CHECK('Raw Ancillary Dump'),
        ] },
        { legend: 'Loss of Signal', fields: [
          CHECK('Freeze on LOS'),
          TEXT('LOS Video Test Pattern'),
          TEXT('LOS Audio Test Signal'),
        ] },
        { legend: 'Timecode', fields: [
          SELECT('Timecode Source', ['Source', 'Computer Timecode', 'None']),
          CHECK('Free Run Timecode'),
          NUM('Max Time-Shift', 'max_time_shift_secs', 0, 10, null, 'seconds; maximum 10'),
        ] },
      ],
    },
  ];

  function configField(field, defaults) {
    const id = 'cfg-' + (++cfgFieldSeq);
    const hasKey = field.key && Object.prototype.hasOwnProperty.call(defaults, field.key);
    const value = hasKey ? defaults[field.key] : undefined;

    if (field.type === 'checkbox') {
      const checked = value === true || (value === undefined && field.checkedByDefault === true);
      return h('label', { class: 'check cfg-check', for: id },
        h('input', { type: 'checkbox', id, disabled: true, checked }),
        h('span', { text: field.label }));
    }

    let input;
    if (field.type === 'select') {
      input = h('select', { id, disabled: true }, (field.options || []).map((option) => h('option', { value: option, text: option })));
    } else {
      const attrs = { id, type: field.type === 'number' ? 'number' : 'text', disabled: true };
      if (field.placeholder !== undefined && field.placeholder !== null) attrs.placeholder = field.placeholder;
      if (value !== undefined && value !== null) attrs.value = String(value);
      if (field.min !== undefined && field.min !== null) attrs.min = field.min;
      if (field.max !== undefined && field.max !== null) attrs.max = field.max;
      input = h('input', attrs);
    }
    return h('label', { class: 'cfg-field', for: id },
      h('span', { class: 'cfg-label', text: field.label }),
      input,
      field.hint ? h('span', { class: 'hint', text: field.hint }) : null);
  }

  function renderConfigureSources() {
    const defaultsByKind = new Map(state.sourceTypes.map((entry) => [String(entry.kind), entry.defaults || {}]));
    const cards = CONFIGURE_SOURCE.map((spec) => {
      const defaults = defaultsByKind.get(spec.kind) || {};
      const groups = spec.groups.map((group) => h('fieldset', { class: 'cfg-group' },
        h('legend', { text: group.legend }),
        h('div', { class: 'cfg-grid' }, group.fields.map((field) => configField(field, defaults)))));
      return h('details', { class: 'card cfg-card', dataset: { kind: spec.kind }, open: spec.kind === 'SRT' },
        h('summary', { class: 'cfg-summary' },
          h('span', { class: 'cfg-title', text: spec.title }),
          h('span', { class: 'tag', text: spec.kind }),
          h('span', { class: 'chip', text: 'read-only' })),
        h('p', { class: 'muted cfg-note', text: spec.note }),
        h('div', { class: 'cfg-groups' }, groups),
        h('div', { class: 'form-actions' },
          h('button', { class: 'btn primary', type: 'button', disabled: true, title: 'Source write API is not available in this build' }, 'Save'),
          h('span', { class: 'form-note', text: 'Disabled: source creation and editing are not backed by the API in this build.' })));
    });
    els.configureSources.replaceChildren(...cards);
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
      // Rebuild the Configure Source fieldsets only when the API payload changes, so a
      // details panel the user opened is not collapsed by the 2 s refresh.
      const signature = JSON.stringify(state.sourceTypes);
      if (signature !== state.sourcesSignature) {
        state.sourcesSignature = signature;
        renderConfigureSources();
      }
    } catch (err) {
      setAlert('load-sources', 'Could not load source types — ' + err.message, 'error');
    }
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
        await Promise.all([loadWorkflows(), loadJobs()]);
      } else if (Object.prototype.hasOwnProperty.call(SOURCE_APP_TO_VIEW, app)) {
        await loadSources();
      } else if (app === 'snmp') {
        await loadSnmp();
      }
      // Planned apps (Tape Capture, Group Portal, Live Stream) only refresh health.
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
  syncSegment(els.chTrigger, els.chSegment);
  syncSegment(els.wfTrigger, els.wfSegment);
  syncWfMode();
  selectSelectionTab('channels');

  refresh();
  setInterval(refresh, REFRESH_MS);
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) refresh();
  });
})();
