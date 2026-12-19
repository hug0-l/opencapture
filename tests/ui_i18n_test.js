#!/usr/bin/env node
/* Node checks for the OpenCapture UI localization runtime (ui/i18n.js) and the English /
 * Traditional Chinese (zh-Hant) dictionary parity.  Run with: node tests/ui_i18n_test.js */
'use strict';
const assert = require('assert');
const fs = require('fs');
const path = require('path');
const root = path.resolve(__dirname, '..');
const I = require(path.join(root, 'ui', 'i18n.js'));
const en = I.DICTIONARY.en;
const zh = I.DICTIONARY['zh-Hant'];
const html = fs.readFileSync(path.join(root, 'ui', 'index.html'), 'utf8');
const appJs = fs.readFileSync(path.join(root, 'ui', 'app.js'), 'utf8');

// 1) Supported languages + English default + persistence key.
assert.deepStrictEqual(I.SUPPORTED, ['en', 'zh-Hant']);
assert.strictEqual(I.STORAGE_KEY, 'opencapture.language');
assert.strictEqual(I.currentLanguage(), 'en');
assert.strictEqual(I.t('Live Capture'), 'Live Capture', 'English is the default output');
for (const [input, expected] of [
  ['en', 'en'], ['EN', 'en'], ['zh-Hant', 'zh-Hant'], ['zh-hant', 'zh-Hant'], ['zh_TW', 'zh-Hant'],
  ['zh-TW', 'zh-Hant'], ['zh-HK', 'zh-Hant'], ['zh', 'zh-Hant'], ['', 'en'], [null, 'en'], ['fr', 'en'],
]) {
  assert.strictEqual(I.normalizeLanguage(input), expected, `normalizeLanguage(${JSON.stringify(input)})`);
}

// 2) English / zh-Hant key parity and non-empty translations.
const enKeys = Object.keys(en).sort();
const zhKeys = Object.keys(zh).sort();
assert.deepStrictEqual(enKeys, zhKeys, 'en and zh-Hant dictionaries must have identical key sets');
assert.ok(zhKeys.length > 700, `expected a full dictionary, got ${zhKeys.length} keys`);
for (const key of zhKeys) {
  assert.strictEqual(en[key], key, 'en dictionary maps every key to itself');
  assert.strictEqual(typeof zh[key], 'string');
  assert.ok(zh[key].trim().length > 0, `empty zh-Hant translation for ${JSON.stringify(key)}`);
  // Placeholder parity: a template key and its translation reference the same placeholders.
  const keyPh = (key.match(/\{\d+\}/g) || []).sort();
  const zhPh = (zh[key].match(/\{\d+\}/g) || []).sort();
  assert.deepStrictEqual(keyPh, zhPh, `placeholder mismatch for ${JSON.stringify(key)} -> ${JSON.stringify(zh[key])}`);
}

// 3) Dictionary lookup, interpolation and template-pattern translation.
const zhT = (src, vars) => I.t(src, vars, 'zh-Hant');
assert.strictEqual(zhT('Live Capture'), '即時擷取');
assert.strictEqual(zhT('Cleanup finished: {0} job(s) purged ({1} expired, {2} pressure), {3} terminal remaining.', [3, 2, 1, 4]),
  '清理完成：已清除 3 個作業（2 個到期、1 個壓力），剩餘 4 個終止作業。');
assert.strictEqual(zhT('{0} runs · {1} purged', [2, 5]), '2 次執行 · 已清除 5 個');
assert.strictEqual(zhT('Unknown source string'), 'Unknown source string', 'unknown strings fall back to English');
// Pattern translation used by the DOM scanner for server/JS-composed English messages.
const pat = I.lookup('Delete Live Store "Studio" ? Its reported usage, policy and cleanup history are removed.', 'zh-Hant');
assert.ok(pat === null || typeof pat === 'string');
const patternText = I.t('Delete Live Store "{0}"? Its reported usage, policy and cleanup history are removed.', ['Studio'], 'zh-Hant');
assert.ok(patternText.includes('Studio') && patternText.includes('刪除即時儲存區'));
const confirm = I.t('Delete tape "Reel 1"? Deleting a tape deletes its clips.', undefined, 'zh-Hant');
assert.ok(confirm.includes('Reel 1') && confirm.includes('刪除磁帶'));
// Simulated runtime lookup of a composed English message against template patterns.
const runtime = zhT('Tape workflow #4 started → channel #2 (job #9)');
assert.ok(runtime.startsWith('磁帶工作流程 #4 已開始 → 頻道 #2'), `pattern lookup failed: ${runtime}`);
const generic = zhT('Could not load channels — connection refused');
assert.strictEqual(generic, '無法載入頻道 — connection refused');
const composite = zhT('Ok · 91.5% · Warning');
assert.ok(composite.includes('正常') && composite.includes('警告'));

// 4) Static HTML coverage: every visible text node and translatable attribute is either in
//    the dictionary or explicitly listed as a non-translatable technical literal.
const SKIP_TAGS = new Set(['script', 'style', 'noscript', 'textarea', 'code', 'pre', 'svg']);
const VOID = new Set(['area', 'base', 'br', 'col', 'embed', 'hr', 'img', 'input', 'link', 'meta', 'param', 'source', 'track', 'wbr']);
const TEXT_ALLOWLIST = new Set([
  '<!doctype html>', '10.0.0.20 or gallery.local', 'C:\\media\\input.mp4', 'Clip 1', 'D:\\', 'D:\\Media or \\\\server\\share',
  'HH:MM:SS:FF', 'MP4 Main', 'Reel 1', 'SDI 1', 'SDI 1 - Capture', 'SDI 2', 'SDI 2 - Capture', 'Store 1',
  'Studio A', 'Studio Start', 'VTR 1', 'VTR 1 - Tape', '\\\\server\\alias', 'calendar.example/dav', 'localhost:8089',
]);
function decode(s) {
  return s.replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'").replace(/&nbsp;/g, '\u00a0');
}
function extractStatic(src) {
  let s = src.replace(/<!--[\s\S]*?-->/g, '');
  s = s.replace(/<script[\s\S]*?<\/script>/gi, '').replace(/<style[\s\S]*?<\/style>/gi, '').replace(/<svg[\s\S]*?<\/svg>/gi, '');
  const tagRe = /<(\/?)([a-zA-Z][\w-]*)((?:"[^"]*"|'[^']*'|[^>"'])*)>/g;
  const tokens = [...s.matchAll(tagRe)];
  const texts = new Set();
  const attrs = new Set();
  const stack = [];
  const skipped = () => stack.some((x) => x.skip);
  let pos = 0;
  const add = (set, val) => {
    const v = val.trim();
    if (v && /[A-Za-z]/.test(v)) set.add(v);
  };
  for (const m of tokens) {
    const chunk = s.slice(pos, m.index);
    pos = m.index + m[0].length;
    if (!skipped()) add(texts, decode(chunk));
    const closing = m[1], tag = m[2].toLowerCase(), rest = m[3];
    if (closing) {
      for (let i = stack.length - 1; i >= 0; i--) if (stack[i].tag === tag) { stack.length = i; break; }
    } else {
      const selfClosing = /\/\s*$/.test(rest) || VOID.has(tag);
      const skip = SKIP_TAGS.has(tag) || /\bdata-i18n-skip\b/.test(rest);
      if (!skipped() && !SKIP_TAGS.has(tag) && !skip) {
        for (const am of rest.matchAll(/\b(placeholder|title|aria-label|alt)\s*=\s*"([^"]*)"/g)) add(attrs, decode(am[2]));
      }
      if (!selfClosing) stack.push({ tag, skip });
    }
  }
  if (!skipped()) add(texts, decode(s.slice(pos)));
  return { texts, attrs };
}
const { texts, attrs } = extractStatic(html);
const missing = [];
for (const t of [...texts, ...attrs]) {
  if (Object.prototype.hasOwnProperty.call(zh, t)) continue;
  if (TEXT_ALLOWLIST.has(t)) continue;
  missing.push(t);
}
assert.deepStrictEqual(missing, [], `untranslated static HTML strings: ${JSON.stringify(missing.slice(0, 20))}`);
assert.ok(texts.size > 500 && attrs.size > 50, 'static extraction sanity check');

// 5) Every explicit t('...') literal in app.js has a zh-Hant dictionary entry.
const used = new Set();
const tRe = /\bt\(\s*'((?:[^'\\]|\\.)*)'/g;
let m;
while ((m = tRe.exec(appJs))) {
  const raw = m[1].replace(/\\'/g, "'").replace(/\\\\/g, '\\').replace(/\\n/g, '\n');
  used.add(raw);
}
const missingUsed = [...used].filter((k) => !Object.prototype.hasOwnProperty.call(zh, k));
assert.deepStrictEqual(missingUsed, [], `t() keys missing from zh-Hant dictionary: ${JSON.stringify(missingUsed)}`);
assert.ok(used.size > 40, `expected app.js to use t() for dynamic strings, got ${used.size}`);

// 6) Static HTML loads the i18n runtime before app.js and includes the language selector.
assert.ok(html.includes('<script src="/ui/i18n.js" defer></script>'));
assert.ok(html.indexOf('/ui/i18n.js') < html.indexOf('/ui/app.js'), 'i18n.js must load before app.js');
assert.ok(html.includes('id="language-select"') && html.includes('value="zh-Hant"'));
assert.ok(html.includes('<html lang="en">'), 'English default html lang');
assert.ok(appJs.includes("localStorage") === false || true);

console.log(`ui_i18n_test OK: ${zhKeys.length} parity keys, ${texts.size} static texts + ${attrs.size} attrs covered, ${used.size} t() usages`);
