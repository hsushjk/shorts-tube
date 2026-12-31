// Frontend i18n: one catalogue (`./i18n/catalog.js`), one lookup path, and a thin DOM layer
// for legacy copy that is rendered as plain Chinese text. New code should prefer keys (`t()` /
// `tpl()`) over relying on the DOM walker.
//
// `MESSAGES` maps id -> English. UI copy ids are the Chinese source string (historical), server
// messages use semantic keys (`log.*`, `act.*`, `phase.*`). `PATTERNS` covers dynamic text with
// numbers or names; it is consulted last and should not grow for new copy.
import { MESSAGES, PATTERNS } from "./i18n/catalog.js";

export function lookupEn(key, fallback) {
  const probe = key || fallback || "";
  if (probe && Object.prototype.hasOwnProperty.call(MESSAGES, probe)) return MESSAGES[probe];
  if (fallback && key && fallback !== key && Object.prototype.hasOwnProperty.call(MESSAGES, fallback)) {
    return MESSAGES[fallback];
  }
  for (const [re, fn] of PATTERNS) {
    const m = probe.match(re);
    if (m) return fn(m);
  }
  return null;
}

/**
 * Pure translation used by t()/tpl() and by the Node tests: given a locale, an id, positional
 * args (for server keys, `{0}`) and/or named vars (`{name}`), returns the display string.
 */
export function translate(lang, key, args, fallback, vars) {
  const zhText = fallback || key || "";
  if (!key) {
    let out0 = zhText;
    if (vars) for (const k of Object.keys(vars)) out0 = out0.split("{" + k + "}").join(String(vars[k]));
    return out0;
  }
  let out = lang === "zh" ? zhText : (lookupEn(key, fallback) ?? zhText);
  (args || []).forEach((a, i) => { out = out.split("{" + i + "}").join(String(a)); });
  if (vars) for (const k of Object.keys(vars)) out = out.split("{" + k + "}").join(String(vars[k]));
  return out;
}

/** Renders a server message: prefers the English catalogue, falls back to the server text. */
export function tpl(key, args, fallback) {
  return translate(currentLang(), key, args, fallback);
}

const available = ["zh", "en"];

export function resolveLang() {
  let pref = "system";
  try { pref = (globalThis.STPrefs && STPrefs.get().lang) || "system"; } catch (e) { /* ignore */ }
  if (pref === "zh" || pref === "en") return pref;
  const nav = (typeof navigator !== "undefined" && navigator.language ? navigator.language : "zh-CN").toLowerCase();
  return nav.indexOf("zh") === 0 ? "zh" : "en";
}

let cachedLang = resolveLang();

export function langs() {
  return available.slice();
}

export function t(zh, vars) {
  return translate(currentLang(), zh, null, null, vars);
}

export function currentLang() {
  const r = resolveLang();
  if (r !== cachedLang) { cachedLang = r; }
  return r;
}

const CJK = /[\u3400-\u9fff]/;
const origText = new WeakMap();
const origAttr = new WeakMap();
const SKIP_SEL = ".md-body, .ann-body, .ov-ann, pre, code, .res-title, .card-title, .dbg";

function translateStr(text) {
  if (!CJK.test(text)) return text;
  return lookupEn(text, null) ?? text;
}

function skipNode(node) {
  const el = node.nodeType === 3 ? node.parentElement : node;
  if (!el || !el.closest) return false;
  return !!el.closest(SKIP_SEL);
}

function translateTextNode(node) {
  if (skipNode(node)) return;
  const raw = node.nodeValue;
  if (!raw) return;
  if (currentLang() === "en") {
    if (!CJK.test(raw)) return;
    if (!origText.has(node)) origText.set(node, raw);
    const m = raw.match(/^(\s*)([\s\S]*?)(\s*)$/);
    const core = m[2].replace(/\s+/g, " ");
    const tr = translateStr(core);
    if (tr !== core) {
      const target = m[1] + tr + m[3];
      if (target !== raw) node.nodeValue = target;
    }
  } else if (origText.has(node)) {
    const orig = origText.get(node);
    if (raw !== orig) node.nodeValue = orig;
  }
}

function translateAttrs(el) {
  if (!el || el.nodeType !== 1) return;
  for (const attr of ["placeholder", "aria-label", "title"]) {
    const val = el.getAttribute(attr);
    if (val == null) continue;
    let store = origAttr.get(el);
    if (!store) { store = {}; origAttr.set(el, store); }
    if (currentLang() === "en") {
      if (!CJK.test(val)) continue;
      if (!(attr in store)) store[attr] = val;
      const tr = translateStr(val.trim());
      if (tr !== val.trim()) el.setAttribute(attr, tr);
    } else if (attr in store) {
      if (val !== store[attr]) el.setAttribute(attr, store[attr]);
    }
  }
}

function walkAll(root, fn) {
  if (!root) return;
  if (root.nodeType === 3) { fn(root); return; }
  if (root.nodeType === 1) fn(root);
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT, {
    acceptNode(n) {
      return skipNode(n) ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT;
    },
  });
  let n;
  while ((n = walker.nextNode())) fn(n);
}

function translateAny(node) {
  if (node.nodeType === 3) translateTextNode(node);
  else if (node.nodeType === 1) translateAttrs(node);
}

let observer = null;
function ensureObserver() {
  if (observer || !document.body) return;
  observer = new MutationObserver((muts) => {
    for (const m of muts) {
      if (m.type === "childList") {
        m.addedNodes.forEach((n) => { if (n.isConnected) walkAll(n, translateAny); });
      } else if (m.type === "characterData") {
        if (m.target.isConnected && m.target.parentElement) translateTextNode(m.target);
      } else if (m.type === "attributes") {
        translateAttrs(m.target);
      }
    }
  });
  observer.observe(document.body, {
    childList: true,
    subtree: true,
    characterData: true,
    attributes: true,
    attributeFilter: ["placeholder", "aria-label", "title"],
  });
}

export function applyLanguage() {
  const lang = resolveLang();
  cachedLang = lang;
  document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
  if (!document.body) return;
  ensureObserver();
  walkAll(document.body, translateAny);
  // The DOM walker can only restore text nodes it has seen in their original language. Text
  // rendered by JavaScript while another language was active (server log lines, status rows)
  // has no Chinese original to restore, so views that own such data re-render themselves on
  // this event instead of relying on the walker.
  window.dispatchEvent(new CustomEvent("st:lang", { detail: { lang } }));
}

const isBrowser = typeof window !== "undefined" && typeof document !== "undefined";

if (isBrowser) {
  window.STI18N = { t, tpl, applyLanguage, resolveLang, currentLang, langs: () => available.slice() };
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => { ensureObserver(); applyLanguage(); });
  } else {
    ensureObserver();
    applyLanguage();
  }
}
