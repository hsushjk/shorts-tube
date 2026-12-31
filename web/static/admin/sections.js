/* Admin console tab panes (overview, libraries, problems, activity, users, announcement,
   custom button, server) and their DOM event wiring. */
import {
  $, api, escapeHtml, loadCats, refreshMe, renderMarkdown, renderSide, segHtml, state, toast,
} from "../app-core.js";
import { t } from "../i18n.js";
import {
  admGet, admSet, markAdminDirty, bindPendingField, bindPendingSeg, bindPendingSwitch, switchHtml,
  getAdmPending, getAdminNewLibs, removeAdminNewLib, nextLibBoxKey,
} from "./state.js";
import { startPipelinePolling, pollPipelineStatus, renderPipelineStatus, loadActivity } from "./logs.js";
import { renderAdmin, renderAdminBody } from "../app-admin.js";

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
  const dir = String(admGet("log_file_dir", data.settings?.log_file_dir || "logs"));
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
      <div id="libAddBoxes">${getAdminNewLibs().map(renderLibraryAddBox).join("")}</div>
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
      <div class="adm-frow">
        <label>日志落盘</label>
        <div class="adm-fctl">
          ${switchHtml("logFileToggle", !!admGet("log_file_enabled", data.settings.log_file_enabled))}
          <span class="hint">${escapeHtml(t("默认关闭，日志只保存在内存；开启后异步写入 data/${dir}/pipeline.log 与 activity.log，不影响播放与扫描。", { dir }))}</span>
        </div>
      </div>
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
  bindPendingSwitch("logFileToggle", "log_file_enabled");

  // Inline "添加媒体库" boxes: click again to stack more; each box has its own 取消.
  const renderBoxes = () => {
    const host = $("libAddBoxes");
    if (host) host.innerHTML = getAdminNewLibs().map(renderLibraryAddBox).join("");
    bindBoxEvents();
  };
  const bindBoxEvents = () => {
    pane.querySelectorAll(".lib-add-box").forEach((boxEl) => {
      const key = Number(boxEl.dataset.boxKey);
      const box = getAdminNewLibs().find((b) => b.key === key);
      if (!box) return;
      boxEl.querySelectorAll("[data-box-field]").forEach((inp) => {
        inp.addEventListener("input", () => {
          box[inp.dataset.boxField] = inp.value;
          markAdminDirty();
        });
      });
      const c = boxEl.querySelector("[data-box-cancel]");
      if (c) c.addEventListener("click", () => {
        removeAdminNewLib(key);
        renderBoxes();
      });
    });
  };
  bindBoxEvents();
  $("libAdd").addEventListener("click", () => {
    getAdminNewLibs().push({ key: nextLibBoxKey(), name: "", path: "", allowed: "" });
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
      delete getAdmPending().edit_lib_id;
      delete getAdmPending().edit_lib_name;
      delete getAdmPending().edit_lib_path;
      delete getAdmPending().edit_lib_allowed;
      renderAdminBody(data);
    });
  }
  pane.querySelectorAll("button[data-lib-edit]").forEach((b) => b.addEventListener("click", () => {
    getAdmPending().edit_lib_id = b.dataset.libEdit;
    delete getAdmPending().edit_lib_name;
    delete getAdmPending().edit_lib_path;
    delete getAdmPending().edit_lib_allowed;
    markAdminDirty();
    renderAdminBody(data);
  }));
  pane.querySelectorAll("button[data-lib-del]").forEach((b) => b.addEventListener("click", async () => {
    const id = b.dataset.libDel;
    const lib = libs.find((l) => l.id === id);
    if (!confirm(`删除媒体库「${lib ? lib.name : id}」？索引中该库的视频及收藏/足迹会一并清理（磁盘文件不会动）。`)) return;
    try {
      await api(`/api/admin/libraries/${encodeURIComponent(id)}`, { method: "DELETE" });
      delete getAdmPending().edit_lib_id;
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
      delete getAdmPending().logo_data_url;
      delete getAdmPending().brand_name;
      delete getAdmPending().brand_tagline;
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
