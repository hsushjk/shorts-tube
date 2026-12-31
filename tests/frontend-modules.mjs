#!/usr/bin/env node
// Static/module-load smoke test for the split frontend modules (no browser required).
// Ensures every module can be imported as an ES module and that the compatibility entry
// modules still expose the export names the rest of the app and the e2e harness rely on.
// Run: node tests/frontend-modules.mjs
const stub = () => {
  const el = {
    addEventListener() {}, removeEventListener() {}, querySelector() { return null; },
    querySelectorAll() { return []; }, getAttribute() { return null; }, setAttribute() {},
    classList: { add() {}, remove() {}, toggle() {}, contains() { return false; } },
    style: {}, hidden: false, innerHTML: "", textContent: "", dataset: {}, appendChild() {},
    closest() { return null; }, scrollTop: 0, scrollHeight: 0, clientHeight: 0,
  };
  return el;
};
globalThis.window = { addEventListener() {}, removeEventListener() {}, dispatchEvent() {}, matchMedia() { return { matches: false, addEventListener() {} }; } };
globalThis.document = {
  addEventListener() {}, readyState: "complete", body: null,
  documentElement: { lang: "" },
  querySelector() { return null; }, querySelectorAll() { return []; },
  createElement() { return stub(); }, createTreeWalker() { return { nextNode() { return null; } }; },
  getElementById() { return null; },
};
globalThis.localStorage = { getItem() { return null; }, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem() { return null; }, setItem() {}, removeItem() {} };
try { Object.defineProperty(globalThis, "navigator", { value: { language: "zh-CN" }, configurable: true }); } catch { /* already present */ }
globalThis.requestAnimationFrame = () => 0;
globalThis.cancelAnimationFrame = () => {};
globalThis.matchMedia = () => ({ matches: false, addEventListener() {} });
globalThis.CustomEvent = class CustomEvent { constructor(t, o) { this.type = t; this.detail = o && o.detail; } };
globalThis.MutationObserver = class MutationObserver { observe() {} disconnect() {} };
globalThis.IntersectionObserver = class IntersectionObserver { observe() {} disconnect() {} };
globalThis.ResizeObserver = class ResizeObserver { observe() {} disconnect() {} };
globalThis.STPrefs = { get() { return { lang: "system" }; } };
globalThis.location = { search: "", href: "http://localhost/" };
globalThis.fetch = () => Promise.reject(new Error("no network in node test"));
globalThis.performance = { now: () => Date.now() };

const assert = (cond, msg) => { if (!cond) { console.error("FAIL:", msg); process.exitCode = 1; } };

const player = await import("../web/static/app-player.js");
assert(Object.keys(player).length >= 50, `player entry exports ${Object.keys(player).length}`);
for (const name of ["buildCard", "loadFeed", "appendVideos", "setActive", "resumeActive", "pauseAll", "maybePrefetch", "currentCardIndex", "isSoundOn", "playWithFallback", "recoverSoundOnGesture", "applyMute", "applyRate", "applyLoop", "syncCapsules", "saveProgress", "applyTracks", "refreshTracksAll", "syncPlayState", "syncDebug"]) {
  assert(typeof player[name] === "function", `player export ${name}`);
}
assert("pauseRO" in player, "player export pauseRO");

const admin = await import("../web/static/app-admin.js");
for (const name of ["openAdmin", "renderAdmin", "renderAdminBody", "renderAdmOverview", "renderAdmLibraries", "renderAdmUsers", "renderAdmServer", "renderAdmActivity", "renderAdmProblems", "renderAdmAnnouncement", "renderAdmCustom", "saveAllAdminSettings", "admGet", "admSet", "markAdminDirty", "updateAdminDirtyUI", "updateAdminSaveVisibility", "resetAdminPending", "stopScanPolling", "bindSeg", "segVal", "bindPendingField", "bindPendingSeg", "bindPendingSwitch", "switchHtml", "taskProgressText", "pipelineSummaryText", "logLineHtml", "renderLogList", "startPipelinePolling"]) {
  assert(typeof admin[name] === "function", `admin export ${name}`);
}

const i18n = await import("../web/static/i18n.js");
for (const name of ["t", "tpl", "applyLanguage", "resolveLang", "currentLang", "langs", "translate", "lookupEn"]) {
  assert(typeof i18n[name] === "function", `i18n export ${name}`);
}
assert(i18n.translate("en", "搜索") === "Search", "i18n translate works in node");

const lists = await import("../web/static/app-lists.js");
assert(typeof lists.doSearch === "function" && typeof lists.openList === "function", "lists exports");

if (process.exitCode) {
  console.error("frontend module tests FAILED");
} else {
  console.log("frontend module tests passed:", Object.keys(player).length, "player exports,", Object.keys(admin).length, "admin exports");
}
