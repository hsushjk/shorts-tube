/* Admin console shared state: pending edits, new-library boxes, scan polling state and the
   small form-binding helpers every admin tab builds on. */
import { $, state } from "../app-core.js";

export let scanTimer = null;
export let scanStatus = null;
export const LOG_LEVEL_TEXT = { info: "info", warn: "warning", error: "error" };
export let logLevelFilter = "";
export let activityLevelFilter = "";

/* ---------------- Administration ---------------- */
export const ADM_TABS = [
  ["overview", "概览"],
  ["libraries", "媒体库"],
  ["activity", "活动"],
  ["problems", "问题文件"],
  ["users", "成员"],
  ["announcement", "公告"],
  ["custom", "自定义按钮"],
  ["server", "服务器"],
];

export let admPending = {};          // unsaved field overrides (key -> value)
export let adminNewLibs = [];        // inline "添加媒体库" boxes (each: {key, name, path, allowed})
export let libBoxSeq = 0;

export function admGet(key, fallback) {
  if (Object.prototype.hasOwnProperty.call(admPending, key)) return admPending[key];
  return fallback;
}
export function admSet(key, value) {
  admPending[key] = value;
  markAdminDirty();
}
export function markAdminDirty() {
  state.adminDirty = true;
  updateAdminDirtyUI();
}
export function updateAdminDirtyUI() {
  const pill = $("adminUnsaved");
  if (pill) pill.hidden = !state.adminDirty;
  // Never re-enable the button while a save is in flight: the dirty watchers fire on
  // every keystroke, and a re-enabled button allowed two concurrent saves to race.
  const btn = $("adminSaveBtn");
  if (btn) btn.disabled = !!state.adminSaving;
}
export function updateAdminSaveVisibility(show) {
  const btn = $("adminSaveBtn");
  if (btn) btn.hidden = !show;
}

export function resetAdminPending() {
  for (const k of Object.keys(admPending)) delete admPending[k];
  adminNewLibs.length = 0;
  state.adminDirty = false;
  updateAdminDirtyUI();
}

export function stopScanPolling() {
  clearTimeout(scanTimer);
  scanTimer = null;
}

/* Other modules cannot reassign an imported let binding, so mutable state is read and
   updated through the accessors below; the exported bindings above remain for the namespace
   re-exported to app.js and the e2e harness. */
export function getAdmPending() { return admPending; }
export function getAdminNewLibs() { return adminNewLibs; }
export function nextLibBoxKey() { return ++libBoxSeq; }
export function removeAdminNewLib(keyOrBox) {
  const target = keyOrBox && typeof keyOrBox === "object" ? keyOrBox.key : keyOrBox;
  for (let i = adminNewLibs.length - 1; i >= 0; i--) {
    if (adminNewLibs[i].key === target) adminNewLibs.splice(i, 1);
  }
}
export function getScanStatus() { return scanStatus; }
export function setScanStatus(v) { scanStatus = v; }
export function setScanTimer(v) { scanTimer = v; }
export function getLogLevelFilter() { return logLevelFilter; }
export function setLogLevelFilter(v) { logLevelFilter = v; }
export function getActivityLevelFilter() { return activityLevelFilter; }
export function setActivityLevelFilter(v) { activityLevelFilter = v; }

export function bindSeg(pane, pref, onChange) {
  const btns = pane.querySelectorAll(`.seg button[data-pref="${pref}"]`);
  btns.forEach((b) => b.addEventListener("click", () => {
    btns.forEach((x) => x.classList.toggle("on", x === b));
    if (onChange) onChange(b.dataset.v);
  }));
}

export function segVal(pane, pref) {
  return pane.querySelector(`.seg button[data-pref="${pref}"].on`)?.dataset.v;
}

/* Bind an input/select/textarea so its value is tracked in admPending (saved by the global Save). */
export function bindPendingField(el, key, opts = {}) {
  if (!el) return;
  const read = () => {
    if (opts.number) {
      const n = Number(el.value);
      return isNaN(n) ? el.value : n;
    }
    return opts.trim ? el.value.trim() : el.value;
  };
  el.addEventListener("input", () => admSet(key, read()));
  el.addEventListener("change", () => admSet(key, read()));
}
export function bindPendingSeg(pane, pref, key, transform) {
  bindSeg(pane, pref, (v) => admSet(key, transform ? transform(v) : v));
}
export function bindPendingSwitch(id, key, onChange) {
  const el = $(id);
  if (!el) return;
  el.addEventListener("click", () => {
    const next = !el.classList.contains("on");
    el.classList.toggle("on", next);
    el.setAttribute("aria-checked", String(next));
    admSet(key, next);
    if (onChange) onChange(next);
  });
}

export function switchHtml(id, on) {
  return `<button class="switch${on ? " on" : ""}" id="${id}" role="switch" aria-checked="${on}"><span class="switch-knob"></span></button>`;
}
