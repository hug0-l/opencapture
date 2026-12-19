/* OpenCapture console — self-contained dashboard logic (no external dependencies). */
(() => {
  'use strict';

  const REFRESH_MS = 2000;

  const state = {
    tab: 'channels',
    refreshing: false,
    pendingRefresh: false,
    versionLoaded: false,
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
    tabsNav: document.querySelector('.tabs'),
    channelsForm: $('channel-form'),
    chName: $('ch-name'),
    chSource: $('ch-source'),
    chTrigger: $('ch-trigger'),
    chSegment: $('ch-segment'),
    channelsBody: $('channels-body'),
    channelsCount: $('channels-count'),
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
    sourcesGrid: $('sources-grid'),
    sourcesCount: $('sources-count'),
    srtDefaults: $('srt-defaults'),
    jobsBody: $('jobs-body'),
    jobsCount: $('jobs-count'),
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

  /* ----------------------------- Channels --------------------------- */

  function renderChannels() {
    els.channelsCount.textContent = plural(state.channels.length, 'channel');
    const actions = [['record', 'Record'], ['stop', 'Stop'], ['complete', 'Complete'], ['reset', 'Reset']];
    const rows = state.channels.map((c) => {
      const id = String(c.id);
      const recurring = c.trigger === 'RecurringSegment';
      return h('tr', null,
        h('td', { class: 'mono', text: '#' + id }),
        h('td', { class: 'strong', text: c.name }),
        h('td', { text: c.source }),
        h('td', null, h('span', { class: 'tag', text: c.trigger })),
        h('td', null, badge(c.state)),
        h('td', { class: 'mono', text: recurring ? c.segment_minutes + ' min' : '—' }),
        h('td', null, h('div', { class: 'row-actions' },
          actions.map(([action, label]) => h('button', {
            class: 'btn sm action-' + action,
            type: 'button',
            dataset: { action, id },
            title: label + ' channel #' + id,
          }, label))
        ))
      );
    });
    els.channelsBody.replaceChildren();
    if (rows.length === 0) els.channelsBody.appendChild(emptyRow(7, 'No channels yet. Create one below.'));
    else append(els.channelsBody, rows);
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

  /* ----------------------------- Workflows -------------------------- */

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
          }, 'Delete')))
      );
    });
    els.workflowsBody.replaceChildren();
    if (rows.length === 0) els.workflowsBody.appendChild(emptyRow(7, 'No workflows yet. Create one below.'));
    else append(els.workflowsBody, rows);
  }

  async function loadWorkflows() {
    try {
      const data = await api('GET', '/api/workflows');
      state.workflows = data && Array.isArray(data.workflows) ? data.workflows : [];
      hideAlert('load-workflows');
      renderWorkflows();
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

  /* ------------------------------ Sources --------------------------- */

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
    } catch (err) {
      setAlert('load-sources', 'Could not load source types — ' + err.message, 'error');
    }
  }

  /* ------------------------------- Jobs ----------------------------- */

  function renderJobs() {
    els.jobsCount.textContent = plural(state.jobs.length, 'job');
    const names = new Map(state.channels.map((c) => [c.id, c.name]));
    const rows = state.jobs.map((job) => h('tr', null,
      h('td', { class: 'mono', text: '#' + job.id }),
      h('td', null,
        h('span', { class: 'mono', text: '#' + job.channel_id }),
        names.has(job.channel_id) ? ' ' + names.get(job.channel_id) : ''),
      h('td', { class: 'mono', text: job.base_name ? job.base_name : '—' }),
      h('td', null, badge(job.state))
    ));
    els.jobsBody.replaceChildren();
    if (rows.length === 0) els.jobsBody.appendChild(emptyRow(4, 'No jobs yet. Record a channel or run a workflow.'));
    else append(els.jobsBody, rows);
  }

  async function loadJobs() {
    try {
      const [jobsData, channelsData] = await Promise.all([api('GET', '/api/jobs'), api('GET', '/api/channels')]);
      state.jobs = jobsData && Array.isArray(jobsData.jobs) ? jobsData.jobs : [];
      state.channels = channelsData && Array.isArray(channelsData.channels) ? channelsData.channels : [];
      hideAlert('load-jobs');
      renderJobs();
    } catch (err) {
      setAlert('load-jobs', 'Could not load jobs — ' + err.message, 'error');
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

  /* ------------------------------ Tabs ------------------------------ */

  function selectTab(name) {
    if (!document.querySelector('section[data-panel="' + name + '"]')) return;
    state.tab = name;
    for (const btn of document.querySelectorAll('.tab[data-tab]')) {
      const selected = btn.dataset.tab === name;
      btn.setAttribute('aria-selected', selected ? 'true' : 'false');
      btn.tabIndex = selected ? 0 : -1;
    }
    for (const panel of document.querySelectorAll('section[data-panel]')) {
      panel.hidden = panel.dataset.panel !== name;
    }
    refresh();
  }

  function bindTabs() {
    els.tabsNav.addEventListener('click', (ev) => {
      const target = ev.target instanceof Element ? ev.target : ev.target.parentElement;
      const btn = target && target.closest('.tab[data-tab]');
      if (!btn) return;
      selectTab(btn.dataset.tab);
    });
    els.tabsNav.addEventListener('keydown', (ev) => {
      const tabs = Array.from(document.querySelectorAll('.tab[data-tab]'));
      const idx = tabs.indexOf(document.activeElement);
      if (idx === -1) return;
      let next = -1;
      if (ev.key === 'ArrowRight') next = (idx + 1) % tabs.length;
      else if (ev.key === 'ArrowLeft') next = (idx - 1 + tabs.length) % tabs.length;
      else if (ev.key === 'Home') next = 0;
      else if (ev.key === 'End') next = tabs.length - 1;
      if (next === -1) return;
      ev.preventDefault();
      tabs[next].focus();
      selectTab(tabs[next].dataset.tab);
    });
  }

  /* ------------------------------ Forms ----------------------------- */

  function bindChannels() {
    els.chTrigger.addEventListener('change', () => syncSegment(els.chTrigger, els.chSegment));

    els.channelsBody.addEventListener('click', (ev) => {
      const target = ev.target instanceof Element ? ev.target : ev.target.parentElement;
      const btn = target && target.closest('button[data-action]');
      if (!btn || btn.disabled) return;
      runChannelAction(btn.dataset.id, btn.dataset.action, btn);
    });

    els.channelsForm.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      if (els.channelsForm.dataset.busy === '1') return;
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
      const submitBtn = els.channelsForm.querySelector('button[type="submit"]');
      els.channelsForm.dataset.busy = '1';
      if (submitBtn) submitBtn.disabled = true;
      try {
        const res = await api('POST', '/api/channels', payload);
        setAlert('msg-channels', 'Channel #' + res.id + ' "' + res.channel.name + '" created (' + res.channel.state + ').', 'ok');
        els.channelsForm.reset();
        syncSegment(els.chTrigger, els.chSegment);
      } catch (err) {
        setAlert('msg-channels', 'Create channel failed — ' + err.message, 'error');
      } finally {
        delete els.channelsForm.dataset.busy;
        if (submitBtn) submitBtn.disabled = false;
      }
      await loadChannels();
    });
  }

  function bindWorkflows() {
    els.wfTrigger.addEventListener('change', () => syncSegment(els.wfTrigger, els.wfSegment));
    for (const radio of document.querySelectorAll('input[name="wf-mode"]')) {
      radio.addEventListener('change', syncWfMode);
    }

    els.workflowsBody.addEventListener('click', (ev) => {
      const target = ev.target instanceof Element ? ev.target : ev.target.parentElement;
      const btn = target && target.closest('button[data-action]');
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
    });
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
      const tab = state.tab;
      if (tab === 'channels') await loadChannels();
      else if (tab === 'workflows') await loadWorkflows();
      else if (tab === 'sources') await loadSources();
      else if (tab === 'jobs') await loadJobs();
      else if (tab === 'snmp') await loadSnmp();
    } finally {
      state.refreshing = false;
      if (state.pendingRefresh) {
        state.pendingRefresh = false;
        refresh();
      }
    }
  }

  bindTabs();
  bindChannels();
  bindWorkflows();
  syncSegment(els.chTrigger, els.chSegment);
  syncSegment(els.wfTrigger, els.wfSegment);
  syncWfMode();

  refresh();
  setInterval(refresh, REFRESH_MS);
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) refresh();
  });
})();
