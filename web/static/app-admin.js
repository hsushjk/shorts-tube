/* Admin console entry: tab shell, data loading, and the compatible re-export surface used by
   app.js (namespace -> globalThis.__st), app-lists.js and tests/e2e-admin.mjs. The admin
   implementation lives in ./admin/state.js, ./admin/logs.js, ./admin/sections.js and
   ./admin/save.js. */
import { $, api, escapeHtml, hooks, state, toggleSide } from "./app-core.js";
import { ADM_TABS, stopScanPolling, updateAdminDirtyUI, updateAdminSaveVisibility } from "./admin/state.js";
import {
  renderAdmOverview, renderAdmLibraries, renderAdmActivity, renderAdmProblems,
  renderAdmUsers, renderAdmAnnouncement, renderAdmCustom, renderAdmServer,
} from "./admin/sections.js";

export * from "./admin/state.js";
export * from "./admin/logs.js";
export * from "./admin/sections.js";
export * from "./admin/save.js";

// Re-render from the cached admin payload on a language switch: labels and server messages are
// built with t()/tpl() at render time, so only a re-render can put them back into Chinese.
// Unsaved edits survive because the render functions read admPending / adminNewLibs.
window.addEventListener("st:lang", () => {
  if (state.view === "admin" && state.adminData) renderAdminBody(state.adminData);
});

export async function openAdmin() {
  if (!state.admin) return;
  toggleSide(false);
  hooks.switchView?.("admin");
  updateAdminSaveVisibility(true);
  await renderAdmin();
}

export async function renderAdmin() {
  const body = $("adminBody");
  if (!body) return;
  body.innerHTML = `<div class="empty-hint">加载中…</div>`;
  try {
    const data = await Promise.all([
      api("/api/admin/stats"),
      api("/api/admin/libraries"),
      api("/api/admin/users"),
      api("/api/admin/settings"),
      api("/api/admin/branding"),
    ]);
    state.adminData = { stats: data[0], libs: data[1], users: data[2], settings: data[3], branding: data[4] };
    renderAdminBody(state.adminData);
    updateAdminDirtyUI();
  } catch (e) {
    body.innerHTML = `<div class="empty-hint">${escapeHtml(e.message || "加载失败")}</div>`;
  }
}

export function renderAdminBody(data) {
  stopScanPolling();
  const body = $("adminBody");
  if (!body) return;
  const tab = ADM_TABS.some(([k]) => k === state.adminTab) ? state.adminTab : "overview";
  const tabs = ADM_TABS.map(([k, label]) => `<button class="adm-tab${k === tab ? " active" : ""}" data-tab="${k}">${label}</button>`).join("");
  body.innerHTML = `<div class="adm-tabs" id="admTabs">${tabs}</div><div class="adm-pane" id="admPane"></div>`;
  $("admTabs").querySelectorAll(".adm-tab").forEach((b) => b.addEventListener("click", () => {
    state.adminTab = b.dataset.tab;
    renderAdminBody(data);
  }));
  const pane = $("admPane");
  updateAdminDirtyUI();
  const R = {
    overview: renderAdmOverview,
    libraries: renderAdmLibraries,
    activity: renderAdmActivity,
    problems: renderAdmProblems,
    users: renderAdmUsers,
    announcement: renderAdmAnnouncement,
    custom: renderAdmCustom,
    server: renderAdmServer,
  };
  (R[tab] || R.overview)(pane, data);
}

Object.assign(hooks, { openAdmin, stopScanPolling, updateAdminDirtyUI, updateAdminSaveVisibility });
