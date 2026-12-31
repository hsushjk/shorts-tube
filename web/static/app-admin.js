/* Admin console: settings, libraries, logs, tasks, problems, users. */
import { $, api, applyAnnouncement, escapeHtml, hooks, loadCats, refreshMe, renderMaint, renderMarkdown, renderSide, segHtml, state, toast, toggleSide } from "./app-core.js";
import { t, tpl } from "./i18n.js";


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

// Re-render from the cached admin payload on a language switch: labels and server messages are
// built with t()/tpl() at render time, so only a re-render can put them back into Chinese.
// Unsaved edits survive because the render functions read admPending / adminNewLibs.
window.addEventListener("st:lang", () => {
  if (state.view === "admin" && state.adminData) renderAdminBody(state.adminData);
});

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
  admPending = {};
  adminNewLibs = [];
  state.adminDirty = false;
  updateAdminDirtyUI();
}

export function stopScanPolling() {
  clearTimeout(scanTimer);
  scanTimer = null;
}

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

/* ---------------- Overview ---------------- */
export function renderAdmOverview(pane, data) {
  const s = data.stats || {};
  const libs = data.libs.libraries || [];
  const users = data.users.users || [];
  const settings = data.settings || {};
  const b = data.branding || {};
  const on = !!state.maintenance;
  const ann = settings.announcement || "";
  pane.innerHTML = `
    <section class="adm-sec">
      <h3>概览</h3>
      <div class="ov-hero">
        <div class="ov-hero-text">
          <div class="ov-name">${escapeHtml(b.name || "Shorts Tube")}<span class="ov-pill${on ? " warn" : ""}">${on ? "维护中" : "正常服务"}</span></div>
          ${b.tagline ? `<div class="ov-tag">${escapeHtml(b.tagline)}</div>` : ""}
        </div>
      </div>
      <div class="adm-stat-grid">
        <div class="adm-stat"><span class="k">在线人数</span><span class="v">${s.online ?? 0}</span></div>
        <div class="adm-stat"><span class="k">视频</span><span class="v">${s.video_total ?? 0}</span></div>
        <div class="adm-stat"><span class="k">媒体库</span><span class="v">${libs.length}</span></div>
        <div class="adm-stat"><span class="k">成员</span><span class="v">${s.user_total ?? users.length}</span></div>
        <div class="adm-stat"><span class="k">版本</span><span class="v">${escapeHtml(s.version || "")}</span></div>
      </div>
    </section>
    <section class="adm-sec">
      <h3>公告</h3>
      <div class="ov-ann">${ann ? renderMarkdown(ann) : `<span class="hint">暂无公告。</span>`}</div>
    </section>
    <section class="adm-sec">
      <h3>品牌</h3>
      <div class="ov-brand">
        <img class="ov-logo" src="${escapeHtml(b.logo || "/static/icons/icon.svg")}" alt="">
        <div class="adm-kv">
          <div class="row"><span class="k">名称</span><span class="v">${escapeHtml(b.name || "")}${b.custom ? "" : "（默认）"}</span></div>
          <div class="row"><span class="k">图标</span><span class="v">${b.custom ? "自定义" : "默认"}</span></div>
        </div>
      </div>
    </section>
    <section class="adm-sec">
      <h3>运行</h3>
      <div class="adm-kv">
        <div class="row"><span class="k">监听地址</span><span class="v">${escapeHtml(s.host || "")}:${s.port ?? ""}</span></div>
        <div class="row"><span class="k">数据目录</span><span class="v">${escapeHtml(s.data_dir || "")}</span></div>
        <div class="row"><span class="k">配置文件</span><span class="v">${escapeHtml(s.config_path || "")}</span></div>
        <div class="row"><span class="k">任务</span><span class="v" id="pipelineInfo">…</span></div>
      </div>
    </section>`;
  startPipelinePolling();
}

/* ---------------- Task / logs helpers ---------------- */
export function taskProgressText(p) {
  const tr = (key) => t(key);
  if (!p) return tr("空闲");
  const parts = [];
  parts.push(`${tr("扫描")} ${p.scan_done || 0}/${p.scan_total || 0}`);
  parts.push(`${tr("编码")} ${p.probe_done || 0}/${p.probe_total || 0}`);
  parts.push(`${tr("转码")} ${p.transcode_done || 0}/${p.transcode_total || 0}`);
  parts.push(`${tr("封面")} ${p.cover_done || 0}/${p.cover_total || 0}`);
  return parts.join(" · ");
}

export function pipelineSummaryText(p, st) {
  const tr = (key) => t(key);
  if (!p) return tr("空闲");
  if (p.running) {
    const status = p.message_key ? tpl(p.message_key, p.message_args, p.message) : (p.message || tr("运行中"));
    return `${p.auto ? tr("自动扫描") : tr("手动扫描")} · ${status} · ${taskProgressText(p)}`;
  }
  const parts = [tr("空闲")];
  if (p.scan_done || p.added) parts.push(`${tr("新增")} ${p.added || 0}`);
  if (p.transcode_done) parts.push(`${tr("转码")} ${p.transcode_done}`);
  if (p.cover_done) parts.push(`${tr("封面")} ${p.cover_done}`);
  if (st && st.pending_pipeline != null) parts.push(`${tr("待处理")} ${st.pending_pipeline}`);
  return `${parts.join(" · ")} · ${taskProgressText(p)}`;
}

export function renderPipelineStatus() {
  const p = (scanStatus && scanStatus.pipeline) || null;
  const text = pipelineSummaryText(p, scanStatus);
  for (const id of ["pipelineInfo", "scanInfo", "libScanStatus", "pipelineLine", "taskProgress"]) {
    const el = $(id);
    if (el) el.textContent = text;
  }
  renderLibraryLogs();
}

export function logLineHtml(l, withWho) {
  const who = withWho && l.who ? `<span class="log-who">${escapeHtml(t(l.who))}</span>` : "";
  const lv = (LOG_LEVEL_TEXT[l.level] || l.level);
  const msg = l.key ? tpl(l.key, l.args, l.msg) : l.msg;
  return `<div class="task-log ${escapeHtml(l.level)}"><span class="log-ts">${escapeHtml(l.ts)}</span><span class="log-lv">${escapeHtml(lv)}</span>${who}<span class="log-msg">${escapeHtml(msg)}</span></div>`;
}

export function renderLogList(boxId, logs, filter, onFilter) {
  const box = $(boxId);
  if (!box) return;
  const lvFilter = filter || "";
  // The 1.5s poll rebuilds this list even when nothing changed, which killed text
  // selection and scrolled the user to the top. Skip identical content and keep scroll.
  const first = logs[logs.length - 1];
  const last = logs[0];
  const key = `${lvFilter}|${logs.length}|${first ? first.ts + first.msg : ""}|${last ? last.ts + last.msg : ""}`;
  if (box.dataset.logKey === key) return;
  const prevTop = box.scrollTop;
  const atBottom = box.scrollHeight - box.scrollTop - box.clientHeight < 8;
  const sel = (lvFilter === "" ? logs : logs.filter((l) => l.level === lvFilter));
  const head = `<div class="log-filter">` +
    [["", "全部", "info"], ["info", "info", "info"], ["warn", "warning", "warn"], ["error", "error", "error"]]
      .map(([v, label, cls]) => `<button class="adm-mini log-filter-btn ${cls}${lvFilter === v ? " on" : ""}" data-log-level="${v}">${escapeHtml(label)}</button>`)
      .join("") + `</div>`;
  box.innerHTML = head + (sel.length
    ? sel.map((l) => logLineHtml(l, boxId === "activityBody")).join("")
    : `<div class="hint">暂无记录。</div>`);
  box.querySelectorAll("button[data-log-level]").forEach((b) => b.addEventListener("click", () => {
    onFilter(b.dataset.logLevel || "");
  }));
  box.dataset.logKey = key;
  box.scrollTop = atBottom ? box.scrollHeight : prevTop;
}

export function renderLibraryLogs() {
  if (!$("libLogBody") || !scanStatus) return;
  const logs = scanStatus.logs || [];
  renderLogList("libLogBody", logs, logLevelFilter, (lv) => { logLevelFilter = lv; renderLibraryLogs(); });
  const sum = scanStatus.log_summary || {};
  const info = $("libLogSummary");
  if (info) {
    const p = scanStatus.pipeline || {};
    const finished = !p.running && (p.phase === "done" || p.phase === "failed" || p.phase === "cancelled");
    info.innerHTML = finished ? renderTaskSummary(p, sum) : "";
  }
}

export function renderTaskSummary(p, sum) {
  const tr = (key) => t(key);
  const parts = [];
  parts.push(`${tr("任务完成")}：${taskProgressText(p)}`);
  if (p.added || p.updated || p.removed) {
    parts.push(`${tr("新增")} ${p.added || 0} · ${tr("更新")} ${p.updated || 0} · ${tr("移除")} ${p.removed || 0}`);
  }
  const lines = [`<div class="log-sum-line">${escapeHtml(parts.join(" · "))}</div>`];
  // Show the true total and, when the in-memory list overflowed, how many oldest entries were
  // dropped — never silently present a truncated list as if it were the whole story.
  const dropped = (n) => (n ? `，较早 ${n} 条已滚动淘汰` : "");
  if (sum.warn || (sum.warnings && sum.warnings.length)) {
    lines.push(`<div class="log-sum-warn">warning（${sum.warn}${dropped(sum.warnings_dropped)}）：` +
      (sum.warnings || []).map((w) => `<div>• ${escapeHtml(w.key ? tpl(w.key, w.args, w.msg) : w.msg)}</div>`).join("") + `</div>`);
  }
  if (sum.error || (sum.errors && sum.errors.length)) {
    lines.push(`<div class="log-sum-error">error（${sum.error}${dropped(sum.errors_dropped)}）：` +
      (sum.errors || []).map((e) => `<div>• ${escapeHtml(e.key ? tpl(e.key, e.args, e.msg) : e.msg)}</div>`).join("") + `</div>`);
  }
  return lines.join("");
}

export async function pollPipelineStatus() {
  if (!state.admin || state.view !== "admin") return;
  try {
    scanStatus = await api("/api/admin/scan/status");
  } catch { /* ignore transient errors */ }
  renderPipelineStatus();
  if (state.adminTab === "activity") await loadActivity();
  if (state.admin && state.view === "admin") {
    scanTimer = setTimeout(pollPipelineStatus, 1500);
  }
}

export function startPipelinePolling() {
  stopScanPolling();
  pollPipelineStatus();
}

/* ---------------- Libraries ---------------- */
export function renderLibraryAddBox(box) {
  return `<div class="lib-form-box lib-add-box" data-box-key="${box.key}">
    <div class="lib-box-head">
      <span>添加媒体库</span>
      <button class="adm-mini danger" data-box-cancel="${box.key}">取消</button>
    </div>
    <label class="lib-box-row"><span>名称</span><input class="field" data-box-field="name" placeholder="显示为分区名" maxlength="40" value="${escapeHtml(box.name || "")}" /></label>
    <label class="lib-box-row"><span>目录</span><input class="field" data-box-field="path" placeholder="/mnt/media/..." value="${escapeHtml(box.path || "")}" /></label>
    <label class="lib-box-row"><span>可见用户</span><input class="field" data-box-field="allowed" placeholder="留空 = 所有用户可见" value="${escapeHtml(box.allowed || "")}" /></label>
  </div>`;
}

export function renderAdmLibraries(pane, data) {
  const libs = data.libs.libraries || [];
  const editLibId = admGet("edit_lib_id", null);
  const editLib = editLibId ? libs.find((l) => l.id === editLibId) : null;
  const rows = libs.length ? libs.map((l) => `
    <div class="adm-lib-row">
      <div class="lib-main">
        <span class="lib-name">${escapeHtml(l.name)}<span class="lib-count">${l.videos} 个视频</span></span>
        <span class="lib-path">${escapeHtml(l.path)}${l.root_exists ? "" : "（路径不存在）"}</span>
        <span class="lib-meta">${(l.allowed_users || []).length ? "仅 " + escapeHtml(l.allowed_users.join("、")) + " 可见" : "所有用户可见"}</span>
      </div>
      <div class="lib-acts">
        <button class="adm-mini" data-lib-edit="${escapeHtml(l.id)}">编辑</button>
        <button class="adm-mini danger" data-lib-del="${escapeHtml(l.id)}">删除</button>
      </div>
    </div>`).join("") : `<div class="hint">还没有媒体库。</div>`;
  pane.innerHTML = `
    <section class="adm-sec">
      <h3>媒体库</h3>
      <div class="adm-rows" id="adminLibs">${rows}</div>
      <div class="adm-actions">
        <button class="btn-wide" id="libAdd">添加媒体库</button>
        <button class="btn-wide ghost" id="scanBtn">扫描媒体库</button>
        <span class="admin-progress hint" id="libScanStatus"></span>
      </div>
      <div id="libAddBoxes">${adminNewLibs.map(renderLibraryAddBox).join("")}</div>
      ${editLib ? `<div class="lib-form-box" id="libEditBox">
        <div class="lib-box-head"><span>编辑媒体库</span><button class="adm-mini danger" id="libEditCancel">取消</button></div>
        <label class="lib-box-row"><span>名称</span><input class="field" id="libEditName" maxlength="40" value="${escapeHtml(admGet("edit_lib_name", editLib.name))}" /></label>
        <label class="lib-box-row"><span>目录</span><input class="field" id="libEditPath" value="${escapeHtml(admGet("edit_lib_path", editLib.path))}" /></label>
        <label class="lib-box-row"><span>可见用户</span><input class="field" id="libEditAllowed" placeholder="留空 = 所有用户可见" value="${escapeHtml(admGet("edit_lib_allowed", (editLib.allowed_users || []).join(", ")))}" /></label>
        <span class="hint">保存（右上角）后生效；目录变更后需手动点「扫描媒体库」建立索引。</span>
      </div>` : ""}
    </section>
    <section class="adm-sec">
      <h3>媒体与预处理设置</h3>
      <div class="adm-form">
        <div class="adm-frow">
          <label for="libExt">视频扩展名</label>
          <div class="adm-fctl">
            <input id="libExt" class="field" value="${escapeHtml(admGet("extensions", (data.settings.extensions || []).join(", ")))}" />
            <span class="hint">扫描时识别的扩展名，逗号分隔。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label for="libThumbWidth">缩略图宽度</label>
          <div class="adm-fctl">
            <input id="libThumbWidth" class="field" type="number" min="120" max="1920" step="10" value="${escapeHtml(String(admGet("thumb_width", data.settings.thumb_width ?? 480)))}" />
            <span class="hint">封面宽度（像素），范围 120-1920；高度按比例。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label for="libThumbWorkers">缩略图并发</label>
          <div class="adm-fctl">
            <input id="libThumbWorkers" class="field" type="number" min="1" max="8" step="1" value="${escapeHtml(String(admGet("thumb_workers", data.settings.thumb_workers ?? 2)))}" />
            <span class="hint">生成封面的并发 ffmpeg 数量，1-8。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label for="libHeight">转码清晰度</label>
          <div class="adm-fctl">
            <select id="libHeight" class="field">
              ${[1080, 720, 480, 360].map((v) => `<option value="${v}"${Number(admGet("transcode_height", data.settings.transcode_height ?? 720)) === v ? " selected" : ""}>${v}p</option>`).join("")}
            </select>
            <span class="hint">浏览器不能直接播放的编码会被转成 H.264/AAC；低于该清晰度的视频不会被放大。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label>转码后</label>
          <div class="adm-fctl">
            ${segHtml("libTarget", [["copy", "另存副本"], ["overwrite", "覆盖原文件"]], admGet("transcode_overwrite", data.settings.transcode_overwrite) ? "overwrite" : "copy")}
            <span class="hint">另存副本写入同目录的 .transcoded.mp4 并保留原文件；覆盖会删除或替换原文件。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label>自动扫描</label>
          <div class="adm-fctl">
            ${switchHtml("libIdleToggle", !!admGet("idle_scan_enabled", data.settings.idle_scan_enabled))}
          </div>
        </div>
        <div class="adm-frow">
          <label>自动扫描时段</label>
          <div class="adm-fctl">
            <div class="time-row">
              <input id="libStart" class="field" type="time" value="${escapeHtml(admGet("idle_scan_start", data.settings.idle_scan_start || "02:00"))}" />
              <span class="time-sep">至</span>
              <input id="libEnd" class="field" type="time" value="${escapeHtml(admGet("idle_scan_end", data.settings.idle_scan_end || "06:00"))}" />
            </div>
            <span class="hint">服务器时间；开始晚于结束表示跨夜。仅当该时段内无人在线（不包括管理页）时，才自动执行。</span>
          </div>
        </div>
      </div>
    </section>
    <section class="adm-sec">
      <h3>任务</h3>
      <div class="adm-kv">
        <div class="row"><span class="k">当前任务</span><span class="v" id="taskProgress">…</span></div>
      </div>
    </section>
    <section class="adm-sec">
      <h3>媒体库日志</h3>
      <div class="log-limit-row">
        <label for="logLimitInput">任务日志上限</label>
        <input id="logLimitInput" class="field" type="number" min="1" max="5000" step="1" value="${escapeHtml(String(admGet("log_limit", data.settings.log_limit ?? 500)))}" />
        <span>条</span>
      </div>
      <div id="libLogSummary" class="log-summary"></div>
      <div id="libLogBody" class="log-body"></div>
    </section>`;

  bindPendingField($("libExt"), "extensions", { trim: true });
  bindPendingField($("libThumbWidth"), "thumb_width", { number: true });
  bindPendingField($("libThumbWorkers"), "thumb_workers", { number: true });
  bindPendingField($("libHeight"), "transcode_height", { number: true });
  bindPendingField($("libStart"), "idle_scan_start");
  bindPendingField($("libEnd"), "idle_scan_end");
  bindPendingField($("logLimitInput"), "log_limit", { number: true });
  bindPendingSeg(pane, "libTarget", "transcode_overwrite", (v) => v === "overwrite");
  bindPendingSwitch("libIdleToggle", "idle_scan_enabled");

  // Inline "添加媒体库" boxes: click again to stack more; each box has its own 取消.
  const renderBoxes = () => {
    const host = $("libAddBoxes");
    if (host) host.innerHTML = adminNewLibs.map(renderLibraryAddBox).join("");
    bindBoxEvents();
  };
  const bindBoxEvents = () => {
    pane.querySelectorAll(".lib-add-box").forEach((boxEl) => {
      const key = Number(boxEl.dataset.boxKey);
      const box = adminNewLibs.find((b) => b.key === key);
      if (!box) return;
      boxEl.querySelectorAll("[data-box-field]").forEach((inp) => {
        inp.addEventListener("input", () => {
          box[inp.dataset.boxField] = inp.value;
          markAdminDirty();
        });
      });
      const c = boxEl.querySelector("[data-box-cancel]");
      if (c) c.addEventListener("click", () => {
        adminNewLibs = adminNewLibs.filter((b) => b.key !== key);
        renderBoxes();
      });
    });
  };
  bindBoxEvents();
  $("libAdd").addEventListener("click", () => {
    adminNewLibs.push({ key: ++libBoxSeq, name: "", path: "", allowed: "" });
    renderBoxes();
    const boxes = pane.querySelectorAll(".lib-add-box");
    const last = boxes[boxes.length - 1];
    const f = last && last.querySelector('[data-box-field="name"]');
    if (f) f.focus();
  });
  if (editLib) {
    bindPendingField($("libEditName"), "edit_lib_name", { trim: true });
    bindPendingField($("libEditPath"), "edit_lib_path", { trim: true });
    bindPendingField($("libEditAllowed"), "edit_lib_allowed", { trim: true });
    const ec = $("libEditCancel");
    if (ec) ec.addEventListener("click", () => {
      delete admPending.edit_lib_id;
      delete admPending.edit_lib_name;
      delete admPending.edit_lib_path;
      delete admPending.edit_lib_allowed;
      renderAdminBody(data);
    });
  }
  pane.querySelectorAll("button[data-lib-edit]").forEach((b) => b.addEventListener("click", () => {
    admPending.edit_lib_id = b.dataset.libEdit;
    delete admPending.edit_lib_name;
    delete admPending.edit_lib_path;
    delete admPending.edit_lib_allowed;
    markAdminDirty();
    renderAdminBody(data);
  }));
  pane.querySelectorAll("button[data-lib-del]").forEach((b) => b.addEventListener("click", async () => {
    const id = b.dataset.libDel;
    const lib = libs.find((l) => l.id === id);
    if (!confirm(`删除媒体库「${lib ? lib.name : id}」？索引中该库的视频及收藏/足迹会一并清理（磁盘文件不会动）。`)) return;
    try {
      await api(`/api/admin/libraries/${encodeURIComponent(id)}`, { method: "DELETE" });
      delete admPending.edit_lib_id;
      toast("媒体库已删除");
      await refreshMe();
      renderSide();
      loadCats();
      state.feedStale = true;
      await renderAdmin();
    } catch (e) { toast(e.message || "删除失败"); }
  }));
  $("scanBtn").addEventListener("click", async () => {
    try {
      const r = await api("/api/admin/scan", { method: "POST" });
      if (r.started) toast("已开始扫描媒体库");
      else toast("正在扫描中，请稍候");
      await pollPipelineStatus();
    } catch (e) { toast(e.message || "启动失败"); }
  });
  renderPipelineStatus();
  startPipelinePolling();
}

/* ---------------- Problems ---------------- */
export function renderAdmProblems(pane, _data) {
  const kinds = [["probe", "探测失败"], ["transcode", "转码失败"], ["missing", "文件缺失"], ["pending", "等待处理"]];
  pane.innerHTML = `
    <section class="adm-sec">
      <h3>问题文件</h3>
      <p class="hint">列出流水线无法自动处理的条目。点“重新扫描”会重试探测与转码失败项；文件缺失项在文件恢复后会自动回填。</p>
      <div class="adm-stat-grid" id="admProbCounts"></div>
      <div class="adm-tabs" id="admProbFilters">${kinds.map(([k, l]) => `<button class="adm-tab" data-kind="${k}">${l}</button>`).join("")}</div>
      <div class="adm-rows" id="admProbList"><div class="empty-hint">加载中…</div></div>
    </section>`;
  const load = async (kind) => {
    state.admProbKind = kind;
    pane.querySelectorAll("[data-kind]").forEach((b) => b.classList.toggle("active", b.dataset.kind === kind));
    const list = $("admProbList");
    try {
      const r = await api(`/api/admin/problems?kind=${encodeURIComponent(kind)}&limit=200`);
      const c = r.counts || {};
      $("admProbCounts").innerHTML = kinds
        .map(([k, l]) => `<div class="adm-stat"><span class="k">${l}</span><span class="v">${c[k] ?? 0}</span></div>`)
        .join("");
      const items = r.items || [];
      if (!items.length) {
        list.innerHTML = `<div class="empty-hint">没有该类问题。</div>`;
        return;
      }
      list.innerHTML = items
        .map((v) => `<div class="adm-lib-row">
          <div class="u-main">
            <div class="u-name">${escapeHtml(v.name)}</div>
            <div class="u-sub">${escapeHtml(v.library)}${v.folder ? " / " + escapeHtml(v.folder) : ""} · #${v.id} · ${escapeHtml(v.reason)}</div>
          </div>
        </div>`)
        .join("");
    } catch (e) {
      list.innerHTML = `<div class="hint">${escapeHtml(e.message || "加载失败")}</div>`;
    }
  };
  pane.querySelectorAll("[data-kind]").forEach((b) => b.addEventListener("click", () => load(b.dataset.kind)));
  load(state.admProbKind || "probe");
}

/* ---------------- Activity ---------------- */
export function renderAdmActivity(pane, _data) {
  pane.innerHTML = `
    <section class="adm-sec">
      <h3>活动</h3>
      <div class="log-limit-row">
        <label for="activityLimitInput">任务日志上限</label>
        <input id="activityLimitInput" class="field" type="number" min="1" max="5000" step="1" value="${escapeHtml(String(admGet("activity_limit", (_data && _data.settings ? _data.settings.activity_limit : 500) ?? 500)))}" />
        <span>条</span>
      </div>
      <div class="adm-activity-box" id="activityBody"></div>
    </section>`;
  bindPendingField($("activityLimitInput"), "activity_limit", { number: true });
  loadActivity();
}

export async function loadActivity() {
  const box = $("activityBody");
  if (!box) return;
  try {
    const d = await api("/api/admin/activity");
    const entries = (d.activity || []).slice().reverse();
    renderLogList("activityBody", entries, activityLevelFilter, (lv) => { activityLevelFilter = lv; loadActivity(); });
  } catch (e) {
    box.innerHTML = `<div class="hint">${escapeHtml(e.message || "读取失败")}</div>`;
  }
}

/* ---------------- Users ---------------- */
export function renderAdmUsers(pane, data) {
  const users = data.users.users || [];
  const rows = users.map((u) => {
    const self = state.me && u.id === state.me.id;
    return `<div class="adm-user-row">
      <div class="u-main">
        <span class="who">${escapeHtml(u.username)}</span>
        <span class="tag">${u.role === "admin" ? "管理员" : "成员"}</span>
        ${self ? `<span class="tag">当前账号</span>` : ""}
      </div>
      <div class="u-acts">
        <button class="adm-mini" data-id="${u.id}" data-role="${u.role}" ${self ? "disabled" : ""}>${u.role === "admin" ? "设为成员" : "设为管理员"}</button>
        <button class="adm-mini" data-pw="${u.id}">重置密码</button>
        <button class="adm-mini del" data-del="${u.id}" ${self ? "disabled" : ""}>删除</button>
      </div>
    </div>`;
  }).join("") || `<div class="hint">暂无成员。</div>`;
  pane.innerHTML = `
    <section class="adm-sec">
      <h3>成员</h3>
      <div class="adm-rows" id="adminUsers">${rows}</div>
      <div class="adm-actions">
        <button class="btn-wide" id="userAdd">添加成员</button>
      </div>
    </section>
    ${state.adminNewUser ? `
    <section class="adm-sec">
      <h3>添加成员</h3>
      <div class="adm-form">
        <div class="adm-frow">
          <label for="newUserName">用户名</label>
          <div class="adm-fctl"><input class="field" id="newUserName" placeholder="2-24 个字符" maxlength="24" autocomplete="off" /></div>
        </div>
        <div class="adm-frow">
          <label for="newUserPass">密码</label>
          <div class="adm-fctl"><input class="field" id="newUserPass" type="password" placeholder="至少 6 位" autocomplete="new-password" /></div>
        </div>
        <div class="adm-frow">
          <label for="newUserRole">角色</label>
          <div class="adm-fctl"><select class="field" id="newUserRole"><option value="user">成员</option><option value="admin">管理员</option></select></div>
        </div>
      </div>
      <div class="adm-actions adm-save"><button class="btn-wide btn-green" id="newUserSave">保存</button><button class="btn-wide ghost" id="newUserCancel">取消</button></div>
    </section>` : ""}`;
  $("userAdd").addEventListener("click", () => {
    state.adminNewUser = true;
    renderAdminBody(data);
  });
  const newCancel = $("newUserCancel");
  if (newCancel) newCancel.addEventListener("click", () => {
    state.adminNewUser = false;
    renderAdminBody(data);
  });
  const newSave = $("newUserSave");
  if (newSave) newSave.addEventListener("click", async () => {
    const username = $("newUserName").value.trim();
    const password = $("newUserPass").value;
    if (!username || password.length < 6) { toast("用户名不能为空，密码至少 6 位"); return; }
    try {
      await api("/api/admin/users/create", { method: "POST", body: JSON.stringify({ username, password, role: $("newUserRole").value }) });
      state.adminNewUser = false;
      toast("成员已创建");
      await renderAdmin();
    } catch (e) { toast(e.message || "创建失败"); }
  });
  $("adminUsers").querySelectorAll("button[data-id]").forEach((b) => {
    b.addEventListener("click", async () => {
      const role = b.dataset.role === "admin" ? "user" : "admin";
      try {
        await api("/api/admin/users/role", { method: "PUT", body: JSON.stringify({ id: Number(b.dataset.id), role }) });
        await renderAdmin();
      } catch (e) { toast(e.message || "操作失败"); }
    });
  });
  $("adminUsers").querySelectorAll("button[data-pw]").forEach((b) => {
    b.addEventListener("click", async () => {
      const id = Number(b.dataset.pw);
      const who = users.find((u) => u.id === id);
      const name = who ? who.username : String(id);
      const pw = prompt(`为「${name}」设置新密码（至少 6 位）`);
      if (pw == null) return;
      if (pw.length < 6) { toast("密码至少 6 位"); return; }
      try {
        await api("/api/admin/users/password", { method: "POST", body: JSON.stringify({ id, password: pw }) });
        toast("密码已重置");
      } catch (e) { toast(e.message || "操作失败"); }
    });
  });
  $("adminUsers").querySelectorAll("button[data-del]").forEach((b) => {
    b.addEventListener("click", async () => {
      const id = Number(b.dataset.del);
      const who = users.find((u) => u.id === id);
      const name = who ? who.username : String(id);
      if (!confirm(`删除用户「${name}」？其收藏和足迹也会一并删除。`)) return;
      try {
        await api("/api/admin/users/delete", { method: "POST", body: JSON.stringify({ id }) });
        await renderAdmin();
        toast("用户已删除");
      } catch (e) { toast(e.message || "操作失败"); }
    });
  });
}

/* ---------------- Announcement ---------------- */
export function renderAdmAnnouncement(pane, data) {
  pane.innerHTML = `
    <section class="adm-sec">
      <h3>公告</h3>
      <div class="adm-form">
        <div class="adm-frow">
          <label for="annText">内容</label>
          <div class="adm-fctl">
            <textarea id="annText" class="field" rows="5" placeholder="留空则无公告。支持 Markdown，例如：**今晚 23:00** 维护，预计持续 30 分钟。">${escapeHtml(admGet("announcement", data.settings.announcement || ""))}</textarea>
          </div>
        </div>
      </div>
    </section>`;
  bindPendingField($("annText"), "announcement");
}

/* ---------------- Custom button ---------------- */
export function renderAdmCustom(pane, data) {
  const c = data.settings.custom_button || { enabled: false, label: "", kind: "link", payload: "", admin_only: false };
  const kind = ["link", "markdown", "console"].includes(c.kind) ? c.kind : "link";
  const ph = {
    link: "https://example.com 或 /static/page.html",
    markdown: "在弹窗中渲染的 Markdown 文本，例如：\n# 使用说明\n- 第一条\n- 第二条",
    console: "在浏览器中执行的 JavaScript 代码，例如：\nconsole.log('hello')",
  };
  pane.innerHTML = `
    <section class="adm-sec">
      <h3>自定义按钮</h3>
      <div class="adm-form">
        <div class="adm-frow">
          <label for="cbLabel">按钮文字</label>
          <div class="adm-fctl"><input id="cbLabel" class="field" maxlength="40" placeholder="例如：使用说明" value="${escapeHtml(admGet("custom_label", c.label || ""))}" /></div>
        </div>
        <div class="adm-frow">
          <label for="cbKind">动作</label>
          <div class="adm-fctl">
            <select id="cbKind" class="field">
              <option value="link"${admGet("custom_kind", kind) === "link" ? " selected" : ""}>打开链接</option>
              <option value="markdown"${admGet("custom_kind", kind) === "markdown" ? " selected" : ""}>弹出 Markdown 窗口</option>
              <option value="console"${admGet("custom_kind", kind) === "console" ? " selected" : ""}>执行 JavaScript</option>
            </select>
            <span class="hint">链接在新标签页打开；Markdown 渲染在弹窗中；JavaScript 在浏览器中执行（谨慎使用）。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label for="cbPayload">内容</label>
          <div class="adm-fctl">
            <textarea id="cbPayload" class="field" rows="6" placeholder="${ph[admGet("custom_kind", kind)]}">${escapeHtml(admGet("custom_payload", c.payload || ""))}</textarea>
          </div>
        </div>
        <div class="adm-frow">
          <label>状态</label>
          <div class="adm-fctl">${segHtml("cbEnabled", [["off", "关闭"], ["on", "开启"]], admGet("custom_enabled", c.enabled) ? "on" : "off")}</div>
        </div>
        <div class="adm-frow">
          <label>仅管理员可见</label>
          <div class="adm-fctl">${segHtml("cbAdminOnly", [["off", "否"], ["on", "是"]], admGet("custom_admin_only", c.admin_only) ? "on" : "off")}</div>
        </div>
      </div>
    </section>`;
  bindPendingField($("cbLabel"), "custom_label", { trim: true });
  bindPendingField($("cbKind"), "custom_kind");
  bindPendingField($("cbPayload"), "custom_payload");
  bindPendingSeg(pane, "cbEnabled", "custom_enabled", (v) => v === "on");
  bindPendingSeg(pane, "cbAdminOnly", "custom_admin_only", (v) => v === "on");
  const kindSel = $("cbKind");
  const payloadEl = $("cbPayload");
  kindSel.addEventListener("change", () => {
    payloadEl.placeholder = ph[kindSel.value] || "";
  });
}

/* ---------------- Server ---------------- */
export function switchHtml(id, on) {
  return `<button class="switch${on ? " on" : ""}" id="${id}" role="switch" aria-checked="${on}"><span class="switch-knob"></span></button>`;
}

export function renderAdmServer(pane, data) {
  const s = data.stats || {};
  const branding = data.branding || {};
  const on = !!admGet("maintenance", state.maintenance);
  const mtext = admGet("maintenance_text", data.settings.maintenance_text || state.maintenanceText || "");
  pane.innerHTML = `
    <section class="adm-sec">
      <h3>服务器</h3>
      <div class="adm-form">
        <div class="adm-frow">
          <label for="srvHost">监听主机</label>
          <div class="adm-fctl"><input id="srvHost" class="field" value="${escapeHtml(admGet("host", s.host || ""))}" /></div>
        </div>
        <div class="adm-frow">
          <label for="srvPort">端口</label>
          <div class="adm-fctl"><input id="srvPort" class="field" type="number" min="1" max="65535" value="${escapeHtml(String(admGet("port", s.port ?? "")))}" /></div>
        </div>
        <div class="adm-frow">
          <label>信任反向代理</label>
          <div class="adm-fctl">
            ${segHtml("srvTrust", [["off", "关闭"], ["on", "开启"]], admGet("trust_proxy", data.settings.trust_proxy) ? "on" : "off")}
            <span class="hint">放在 Nginx、Caddy 等反向代理之后时开启，用于从 X-Forwarded-For 取真实客户端 IP。</span>
          </div>
        </div>
      </div>
    </section>
    <section class="adm-sec">
      <h3>品牌</h3>
      <div class="adm-form">
        <div class="adm-frow">
          <label for="brandName">名称</label>
          <div class="adm-fctl">
            <input id="brandName" class="field" maxlength="40" value="${escapeHtml(admGet("brand_name", branding.name || ""))}" placeholder="${escapeHtml(branding.default_name || "")}" />
            <span class="hint">清空名称恢复默认。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label for="brandTagline">副标题</label>
          <div class="adm-fctl">
            <input id="brandTagline" class="field" maxlength="120" value="${escapeHtml(admGet("brand_tagline", data.settings.tagline || branding.tagline || ""))}" />
            <span class="hint">显示在侧栏品牌名称下方，可留空。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label for="brandLogo">Logo</label>
          <div class="adm-fctl">
            <input id="brandLogo" class="field" type="file" accept="image/png,image/jpeg,image/webp" />
            <span class="hint">上传图片会生成 192/512 的 PWA 图标与页面图标（自动加圆角，最大 4MB）。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label>预览</label>
          <div class="adm-fctl"><div class="brand-preview"><img id="brandPreview" src="${escapeHtml(admGet("logo_data_url", branding.logo || ""))}" alt=""></div></div>
        </div>
        <div class="adm-actions">
          <button class="btn-wide ghost" id="brandReset">恢复默认图标</button>
        </div>
      </div>
    </section>
    <section class="adm-sec">
      <h3>启动画面</h3>
      <div class="adm-kv"><div class="row"><span class="k">进入时显示启动画面</span><span class="v">${switchHtml("splashToggle", admGet("splash", state.splash))}</span></div></div>
      <p class="hint">启动画面显示 logo 与品牌名称，跟随用户界面主题。</p>
    </section>
    <section class="adm-sec">
      <h3>注册</h3>
      <div class="adm-kv"><div class="row"><span class="k">允许新成员注册</span><span class="v">${switchHtml("regToggle", admGet("registration_open", state.registrationOpen))}</span></div></div>
    </section>
    <section class="adm-sec">
      <h3>维护模式</h3>
      <div class="adm-kv"><div class="row"><span class="k">开启维护模式</span><span class="v">${switchHtml("maintToggle", on)}</span></div></div>
      <p class="hint" id="maintState">${on ? "维护中：普通用户只能看到维护页。" : ""}</p>
      <div class="adm-form">
        <div class="adm-frow">
          <label for="maintTextInput">维护文案</label>
          <div class="adm-fctl">
            <textarea id="maintTextInput" class="field" rows="3" placeholder="例如：系统维护中，预计 30 分钟后恢复。">${escapeHtml(mtext)}</textarea>
            <span class="hint">显示在维护页；留空使用默认文案。</span>
          </div>
        </div>
      </div>
      <p class="hint">开启后，普通用户只能看到维护页（logo + 品牌 + 维护中 + 文案），无法播放、搜索或登录。管理员不受影响。在维护页连击 logo 5 次可弹出管理员登录入口。</p>
    </section>
    <section class="adm-sec">
      <h3>服务控制</h3>
      <div class="adm-actions">
        <button class="btn-wide ghost" id="srvRestart">重启服务</button>
        <button class="btn-wide danger" id="srvStop">关闭服务</button>
      </div>
      <p class="hint">重启会短暂中断服务并自动恢复；关闭后服务停止，需要在服务器主机上重新启动。</p>
    </section>`;

  bindPendingField($("srvHost"), "host", { trim: true });
  bindPendingField($("srvPort"), "port", { number: true });
  bindPendingSeg(pane, "srvTrust", "trust_proxy", (v) => v === "on");
  bindPendingField($("brandName"), "brand_name", { trim: true });
  bindPendingField($("brandTagline"), "brand_tagline", { trim: true });
  bindPendingSwitch("splashToggle", "splash");
  bindPendingSwitch("regToggle", "registration_open");
  bindPendingSwitch("maintToggle", "maintenance", (on2) => {
    const st = $("maintState");
    if (st) st.textContent = on2 ? "维护中：普通用户只能看到维护页。" : "";
  });
  bindPendingField($("maintTextInput"), "maintenance_text", { trim: true });

  $("brandLogo").addEventListener("change", (e) => {
    const file = e.target.files && e.target.files[0];
    if (!file) return;
    if (file.size > 4 * 1024 * 1024) {
      toast("图片太大（最大 4MB）");
      e.target.value = "";
      return;
    }
    const fr = new FileReader();
    fr.onload = () => {
      const dataUrl = String(fr.result || "");
      admSet("logo_data_url", dataUrl);
      const preview = $("brandPreview");
      if (preview) preview.src = dataUrl;
    };
    fr.readAsDataURL(file);
  });
  $("brandReset").addEventListener("click", async () => {
    if (!confirm("确认恢复默认图标？")) return;
    try {
      await api("/api/admin/branding/reset", { method: "POST" });
      delete admPending.logo_data_url;
      delete admPending.brand_name;
      delete admPending.brand_tagline;
      await refreshMe();
      renderSide();
      await renderAdmin();
      toast("已恢复默认图标");
    } catch (e) { toast(e.message || "操作失败"); }
  });
  $("srvRestart").addEventListener("click", async () => {
    if (!confirm("确认重启服务？")) return;
    try { await api("/api/admin/restart", { method: "POST" }); } catch (e) { toast(e.message || "操作失败"); return; }
    toast("正在重启…");
    let ok = false;
    for (let i = 0; i < 30; i++) {
      await new Promise((r) => setTimeout(r, 700));
      try { await api("/api/me"); ok = true; break; } catch { /* wait for the server to recover */ }
    }
    if (ok) { toast("服务已重启"); setTimeout(() => location.reload(), 500); }
    else toast("重启失败，请检查服务日志");
  });
  $("srvStop").addEventListener("click", async () => {
    if (!confirm("确认关闭服务？")) return;
    try { await api("/api/admin/shutdown", { method: "POST" }); } catch (e) { toast(e.message || "操作失败"); return; }
    const p2 = $("admPane");
    if (p2) p2.innerHTML = `<div class="empty-hint">服务已关闭，可在服务器主机上重新启动。</div>`;
    toast("服务已关闭");
  });
}

/* ---------------- Global save (top-right button, covers every admin tab) ---------------- */
export async function saveAllAdminSettings() {
  if (state.adminSaving) return;
  const data = state.adminData || {};
  const st = data.settings || {};
  const stats = data.stats || {};
  const branding = data.branding || {};
  const btn = $("adminSaveBtn");

  const read = (key, fallback) => admGet(key, fallback);
  // Keys that reached the server: they leave admPending so a retry cannot apply them twice
  // (a duplicated library POST used to return 400 and block every later save).
  const applied = [];
  const clearPending = (...keys) => { for (const k of keys) delete admPending[k]; };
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

    // 3. Announcement
    if (Object.prototype.hasOwnProperty.call(admPending, "announcement")) {
      const text = String(admPending.announcement || "").trim();
      await api("/api/admin/announcement", { method: "PUT", body: JSON.stringify({ text }) });
      state.announcement = text;
      try { sessionStorage.removeItem("st_ann_seen"); } catch { /* ignore */ }
      applyAnnouncement();
      clearPending("announcement");
      applied.push("公告");
    }

    // 4. Custom button
    const cb = st.custom_button || { enabled: false, label: "", kind: "link", payload: "", admin_only: false };
    const cbDirty = ["custom_label", "custom_kind", "custom_payload", "custom_enabled", "custom_admin_only"].some((k) => Object.prototype.hasOwnProperty.call(admPending, k));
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
    const brandDirty = ["brand_name", "brand_tagline", "logo_data_url"].some((k) => Object.prototype.hasOwnProperty.call(admPending, k));
    if (brandDirty) {
      const brandPayload = {
        name: String(read("brand_name", branding.name || "")).trim(),
        tagline: String(read("brand_tagline", st.tagline || branding.tagline || "")).trim(),
      };
      if (admPending.logo_data_url) brandPayload.logo_data_url = admPending.logo_data_url;
      await api("/api/admin/branding", { method: "PUT", body: JSON.stringify(brandPayload) });
      if (branding) { branding.name = brandPayload.name; branding.tagline = brandPayload.tagline; }
      st.tagline = brandPayload.tagline;
      clearPending("brand_name", "brand_tagline", "logo_data_url");
      applied.push("品牌设置");
    }

    // 6. Maintenance / registration / splash switches
    if (Object.prototype.hasOwnProperty.call(admPending, "maintenance") || Object.prototype.hasOwnProperty.call(admPending, "maintenance_text")) {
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
    if (Object.prototype.hasOwnProperty.call(admPending, "registration_open")) {
      const rr = await api("/api/admin/registration", { method: "PUT", body: JSON.stringify({ open: !!admPending.registration_open }) });
      state.registrationOpen = rr.registration_open !== false;
      clearPending("registration_open");
      renderSide();
      applied.push("注册开关");
    }
    if (Object.prototype.hasOwnProperty.call(admPending, "splash")) {
      const sr = await api("/api/admin/splash", { method: "PUT", body: JSON.stringify({ on: !!admPending.splash }) });
      state.splash = sr.splash !== false;
      clearPending("splash");
      applied.push("启动动画");
    }

    // 7. New libraries from inline boxes (valid ones only)
    for (const box of [...adminNewLibs]) {
      const name = (box.name || "").trim();
      const path = (box.path || "").trim();
      if (!name && !path) continue;
      if (!name || !path) { toast(`媒体库「${name || path}」名称和路径不能为空`); return; }
      const allowed = (box.allowed || "").split(/[,，]/).map((x) => x.trim()).filter(Boolean);
      await api("/api/admin/libraries", { method: "POST", body: JSON.stringify({ name, path, allowed_users: allowed }) });
      adminNewLibs = adminNewLibs.filter((b) => b !== box);
      applied.push(`媒体库「${name}」`);
    }

    // 8. Edited library
    if (admPending.edit_lib_id) {
      const id = admPending.edit_lib_id;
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
    // Everything that succeeded has left admPending; re-render so the form shows exactly
    // what is still unsaved, and say which part was already applied.
    try { await renderAdmin(); } catch { /* keep the current view */ }
    const reason = e && e.message ? e.message : "保存失败";
    toast(applied.length ? `已保存：${applied.join("、")}；其余未保存（${reason}）` : reason);
  } finally {
    state.adminSaving = false;
    updateAdminDirtyUI();
  }
}


Object.assign(hooks, { openAdmin, stopScanPolling, updateAdminDirtyUI, updateAdminSaveVisibility });
