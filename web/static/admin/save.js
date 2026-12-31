/* Admin console: the global Save button handler that covers every admin tab. */
import {
  $, api, applyAnnouncement, loadCats, refreshMe, renderMaint, renderSide, state, toast,
} from "../app-core.js";
import { admGet, getAdmPending, getAdminNewLibs, removeAdminNewLib, resetAdminPending, updateAdminDirtyUI } from "./state.js";
import { renderAdmin } from "../app-admin.js";

/* ---------------- Global save (top-right button, covers every admin tab) ---------------- */
export async function saveAllAdminSettings() {
  if (state.adminSaving) return;
  const data = state.adminData || {};
  const st = data.settings || {};
  const stats = data.stats || {};
  const branding = data.branding || {};
  const btn = $("adminSaveBtn");
  const pending = getAdmPending();

  const read = (key, fallback) => admGet(key, fallback);
  // Keys that reached the server: they leave pending so a retry cannot apply them twice
  // (a duplicated library POST used to return 400 and block every later save).
  const applied = [];
  const clearPending = (...keys) => { for (const k of keys) delete pending[k]; };
  const host = String(read("host", stats.host || "0.0.0.0")).trim();
  const port = Number(read("port", stats.port || 7879));
  if (!host || !Number.isInteger(port) || port < 1 || port > 65535) { toast("请填写有效的主机和端口"); return; }
  const extensions = String(read("extensions", (st.extensions || []).join(", ")))
    .split(/[,，\s]+/).map((x) => x.trim().replace(/^\./, "").toLowerCase()).filter(Boolean);
  if (!extensions.length) { toast("至少保留一个扩展名"); return; }
  const thumb_width = Number(read("thumb_width", st.thumb_width ?? 480));
  const thumb_workers = Number(read("thumb_workers", st.thumb_workers ?? 2));
  if (!Number.isInteger(thumb_width) || thumb_width < 120 || thumb_width > 1920) { toast("缩略图宽度需在 120-1920 之间"); return; }
  if (!Number.isInteger(thumb_workers) || thumb_workers < 1 || thumb_workers > 8) { toast("缩略图并发数需在 1-8 之间"); return; }
  const transcode_height = Number(read("transcode_height", st.transcode_height ?? 720));
  const transcode_overwrite = !!read("transcode_overwrite", st.transcode_overwrite);
  const idle_scan_enabled = !!read("idle_scan_enabled", st.idle_scan_enabled);
  const idle_scan_start = String(read("idle_scan_start", st.idle_scan_start || "02:00"));
  const idle_scan_end = String(read("idle_scan_end", st.idle_scan_end || "06:00"));
  const logLimitRaw = Number(read("log_limit", st.log_limit ?? 500));
  if (!Number.isInteger(logLimitRaw) || logLimitRaw < 1 || logLimitRaw > 5000) { toast("日志条数需在 1-5000 之间"); return; }

  // Validation above returns early on purpose: nothing has been saved yet, and the button
  // must stay usable. From here on the save is "in flight" and the finally block restores it.
  state.adminSaving = true;
  if (btn) btn.disabled = true;
  let restartRequired = false;
  try {
    // 1. Server + media settings
    const r = await api("/api/admin/server", { method: "PUT", body: JSON.stringify({
      host, port, trust_proxy: !!read("trust_proxy", st.trust_proxy),
      extensions, thumb_width, thumb_workers,
      transcode_height, transcode_overwrite, idle_scan_start, idle_scan_end, idle_scan_enabled,
    }) });
    restartRequired = !!(r && r.restart_required);
    Object.assign(st, { host, port, extensions, thumb_width, thumb_workers, transcode_height, transcode_overwrite, idle_scan_start, idle_scan_end, idle_scan_enabled });
    clearPending("host", "port", "trust_proxy", "extensions", "thumb_width", "thumb_workers",
      "transcode_height", "transcode_overwrite", "idle_scan_start", "idle_scan_end", "idle_scan_enabled");
    applied.push("服务器与媒体设置");

    // 2. Log ring limits (task log + activity feed)
    if (logLimitRaw !== Number(st.log_limit ?? 500)) {
      await api("/api/admin/log-limit", { method: "PUT", body: JSON.stringify({ limit: logLimitRaw }) });
      st.log_limit = logLimitRaw;
    }
    clearPending("log_limit");
    const actLimitRaw = Number(read("activity_limit", st.activity_limit ?? 500));
    if (!Number.isInteger(actLimitRaw) || actLimitRaw < 1 || actLimitRaw > 5000) { toast("任务日志上限需在 1-5000 之间"); return; }
    if (actLimitRaw !== Number(st.activity_limit ?? 500)) {
      await api("/api/admin/log-limit", { method: "PUT", body: JSON.stringify({ limit: actLimitRaw, target: "activity" }) });
      st.activity_limit = actLimitRaw;
    }
    clearPending("activity_limit");

    // 2b. Optional on-disk logging (hot-applied on the server)
    const logFileEnabled = !!read("log_file_enabled", st.log_file_enabled);
    if (logFileEnabled !== !!st.log_file_enabled) {
      await api("/api/admin/logging", { method: "PUT", body: JSON.stringify({ enabled: logFileEnabled }) });
      st.log_file_enabled = logFileEnabled;
      applied.push("日志落盘");
    }
    clearPending("log_file_enabled");

    // 3. Announcement
    if (Object.prototype.hasOwnProperty.call(pending, "announcement")) {
      const text = String(pending.announcement || "").trim();
      await api("/api/admin/announcement", { method: "PUT", body: JSON.stringify({ text }) });
      state.announcement = text;
      try { sessionStorage.removeItem("st_ann_seen"); } catch { /* ignore */ }
      applyAnnouncement();
      clearPending("announcement");
      applied.push("公告");
    }

    // 4. Custom button
    const cb = st.custom_button || { enabled: false, label: "", kind: "link", payload: "", admin_only: false };
    const cbDirty = ["custom_label", "custom_kind", "custom_payload", "custom_enabled", "custom_admin_only"].some((k) => Object.prototype.hasOwnProperty.call(pending, k));
    if (cbDirty) {
      const payload = {
        enabled: !!read("custom_enabled", cb.enabled),
        label: String(read("custom_label", cb.label || "")).trim(),
        kind: String(read("custom_kind", cb.kind || "link")),
        payload: String(read("custom_payload", cb.payload || "")),
        admin_only: !!read("custom_admin_only", cb.admin_only),
      };
      const cr = await api("/api/admin/custom-button", { method: "PUT", body: JSON.stringify(payload) });
      state.customBtn = cr.custom_button || payload;
      clearPending("custom_label", "custom_kind", "custom_payload", "custom_enabled", "custom_admin_only");
      renderSide();
      applied.push("自定义按钮");
    }

    // 5. Branding
    const brandDirty = ["brand_name", "brand_tagline", "logo_data_url"].some((k) => Object.prototype.hasOwnProperty.call(pending, k));
    if (brandDirty) {
      const brandPayload = {
        name: String(read("brand_name", branding.name || "")).trim(),
        tagline: String(read("brand_tagline", st.tagline || branding.tagline || "")).trim(),
      };
      if (pending.logo_data_url) brandPayload.logo_data_url = pending.logo_data_url;
      await api("/api/admin/branding", { method: "PUT", body: JSON.stringify(brandPayload) });
      if (branding) { branding.name = brandPayload.name; branding.tagline = brandPayload.tagline; }
      st.tagline = brandPayload.tagline;
      clearPending("brand_name", "brand_tagline", "logo_data_url");
      applied.push("品牌设置");
    }

    // 6. Maintenance / registration / splash switches
    if (Object.prototype.hasOwnProperty.call(pending, "maintenance") || Object.prototype.hasOwnProperty.call(pending, "maintenance_text")) {
      const mr = await api("/api/admin/maintenance", {
        method: "PUT",
        body: JSON.stringify({
          on: !!read("maintenance", state.maintenance),
          text: String(read("maintenance_text", st.maintenance_text || "")).trim(),
        }),
      });
      state.maintenance = !!mr.maintenance;
      state.maintenanceText = mr.maintenance_text || "";
      st.maintenance_text = state.maintenanceText;
      clearPending("maintenance", "maintenance_text");
      applyAnnouncement();
      renderMaint();
      applied.push("维护模式");
    }
    if (Object.prototype.hasOwnProperty.call(pending, "registration_open")) {
      const rr = await api("/api/admin/registration", { method: "PUT", body: JSON.stringify({ open: !!pending.registration_open }) });
      state.registrationOpen = rr.registration_open !== false;
      clearPending("registration_open");
      renderSide();
      applied.push("注册开关");
    }
    if (Object.prototype.hasOwnProperty.call(pending, "splash")) {
      const sr = await api("/api/admin/splash", { method: "PUT", body: JSON.stringify({ on: !!pending.splash }) });
      state.splash = sr.splash !== false;
      clearPending("splash");
      applied.push("启动动画");
    }

    // 7. New libraries from inline boxes (valid ones only)
    for (const box of [...getAdminNewLibs()]) {
      const name = (box.name || "").trim();
      const path = (box.path || "").trim();
      if (!name && !path) continue;
      if (!name || !path) { toast(`媒体库「${name || path}」名称和路径不能为空`); return; }
      const allowed = (box.allowed || "").split(/[,，]/).map((x) => x.trim()).filter(Boolean);
      await api("/api/admin/libraries", { method: "POST", body: JSON.stringify({ name, path, allowed_users: allowed }) });
      removeAdminNewLib(box);
      applied.push(`媒体库「${name}」`);
    }

    // 8. Edited library
    if (pending.edit_lib_id) {
      const id = pending.edit_lib_id;
      const lib = (data.libs && data.libs.libraries || []).find((l) => l.id === id);
      const name = String(read("edit_lib_name", lib ? lib.name : "")).trim();
      const path = String(read("edit_lib_path", lib ? lib.path : "")).trim();
      const allowed = String(read("edit_lib_allowed", lib ? (lib.allowed_users || []).join(", ") : ""))
        .split(/[,，]/).map((x) => x.trim()).filter(Boolean);
      if (!name || !path) { toast("名称和路径不能为空"); return; }
      await api(`/api/admin/libraries/${encodeURIComponent(id)}`, { method: "PUT", body: JSON.stringify({ name, path, allowed_users: allowed }) });
      clearPending("edit_lib_id", "edit_lib_name", "edit_lib_path", "edit_lib_allowed");
      applied.push(`媒体库「${name}」修改`);
    }

    resetAdminPending();
    state.adminNewUser = false;
    await refreshMe();
    renderSide();
    loadCats();
    state.feedStale = true;
    await renderAdmin();
    toast(restartRequired ? "已保存，重启服务后生效" : "已保存");
  } catch (e) {
    // Everything that succeeded has left pending; re-render so the form shows exactly
    // what is still unsaved, and say which part was already applied.
    try { await renderAdmin(); } catch { /* keep the current view */ }
    const reason = e && e.message ? e.message : "保存失败";
    toast(applied.length ? `已保存：${applied.join("、")}；其余未保存（${reason}）` : reason);
  } finally {
    state.adminSaving = false;
    updateAdminDirtyUI();
  }
}
