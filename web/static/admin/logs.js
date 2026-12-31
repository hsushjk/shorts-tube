/* Admin console: task progress, pipeline status polling, and the task/activity log lists. */
import { $, api, escapeHtml, state } from "../app-core.js";
import { t, tpl } from "../i18n.js";
import {
  LOG_LEVEL_TEXT, getScanStatus, setScanStatus, setScanTimer, stopScanPolling,
  getLogLevelFilter, setLogLevelFilter, getActivityLevelFilter, setActivityLevelFilter,
} from "./state.js";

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
  const st = getScanStatus();
  const p = (st && st.pipeline) || null;
  const text = pipelineSummaryText(p, st);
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
  const st = getScanStatus();
  if (!$("libLogBody") || !st) return;
  const logs = st.logs || [];
  renderLogList("libLogBody", logs, getLogLevelFilter(), (lv) => { setLogLevelFilter(lv); renderLibraryLogs(); });
  const sum = st.log_summary || {};
  const info = $("libLogSummary");
  if (info) {
    const p = st.pipeline || {};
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
    setScanStatus(await api("/api/admin/scan/status"));
  } catch { /* ignore transient errors */ }
  renderPipelineStatus();
  if (state.adminTab === "activity") await loadActivity();
  if (state.admin && state.view === "admin") {
    setScanTimer(setTimeout(pollPipelineStatus, 1500));
  }
}

export function startPipelinePolling() {
  stopScanPolling();
  pollPipelineStatus();
}

export async function loadActivity() {
  const box = $("activityBody");
  if (!box) return;
  try {
    const d = await api("/api/admin/activity");
    const entries = (d.activity || []).slice().reverse();
    renderLogList("activityBody", entries, getActivityLevelFilter(), (lv) => { setActivityLevelFilter(lv); loadActivity(); });
  } catch (e) {
    box.innerHTML = `<div class="hint">${escapeHtml(e.message || "读取失败")}</div>`;
  }
}
