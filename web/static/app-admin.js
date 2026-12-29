"use strict";

let thumbStatusTimer = null;

/* ---------------- Administration ---------------- */
const ADM_TABS = [
  ["overview", "概览"],
  ["libraries", "媒体库"],
  ["users", "成员"],
  ["announcement", "公告"],
  ["custom", "自定义按钮"],
  ["server", "服务器"],
];

async function openAdmin() {
  if (!state.admin) return;
  toggleSide(false);
  switchView("admin");
  await renderAdmin();
}

async function renderAdmin() {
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
  } catch (e) {
    body.innerHTML = `<div class="empty-hint">${escapeHtml(e.message || "加载失败")}</div>`;
  }
}

function renderAdminBody(data) {
  clearTimeout(thumbStatusTimer);
  thumbStatusTimer = null;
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
  const R = {
    overview: renderAdmOverview,
    libraries: renderAdmLibraries,
    users: renderAdmUsers,
    announcement: renderAdmAnnouncement,
    custom: renderAdmCustom,
    server: renderAdmServer,
  };
  (R[tab] || R.overview)(pane, data);
}

function renderAdmOverview(pane, data) {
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
        <div class="row"><span class="k">扫描状态</span><span class="v" id="scanInfo">…</span></div>
        <div class="row"><span class="k">封面生成</span><span class="v" id="thumbInfo">读取中…</span></div>
      </div>
    </section>`;
  pollScanOnce();
  pollThumbStatus($("thumbInfo"));
}

async function pollThumbStatus(hint) {
  if (!state.admin || !hint?.isConnected) return;
  try {
    const status = await api("/api/admin/thumbnails/status");
    if (!hint.isConnected) return;
    const active = Number(status.active) || 0;
    const pending = Number(status.pending) || 0;
    hint.textContent = active
      ? `正在生成 ${active} 个 · 未就绪 ${pending}`
      : `空闲 · 未就绪 ${pending}`;
  } catch (e) {
    if (hint.isConnected) hint.textContent = `状态读取失败：${e.message || "请求失败"}`;
  }
  if (hint.isConnected) thumbStatusTimer = setTimeout(() => pollThumbStatus(hint), 3000);
}

function renderAdmLibraries(pane, data) {
  const allowedQuality = [1080, 720, 480, 360];
  const rawQuality = Number(data.settings.transcode_height ?? 720);
  const quality = String(allowedQuality.reduce((a, b) => (Math.abs(b - rawQuality) < Math.abs(a - rawQuality) ? b : a), 720));
  const libs = data.libs.libraries || [];
  const editLib = state.adminEditingLib ? libs.find((l) => l.id === state.adminEditingLib) : null;
  const showForm = !!editLib || !!state.adminLibForm;
  const rows = libs.length ? libs.map((l) => `
    <div class="adm-lib-row">
      <div class="lib-main">
        <span class="lib-name">${escapeHtml(l.name)}<span class="tag">${l.videos} 个视频</span></span>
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
        <button class="btn-wide ghost" id="probeBtn">重新探测编码</button>
        <span class="admin-progress hint" id="scanInfo"></span>
      </div>
    </section>
    ${showForm ? `
    <section class="adm-sec">
      <h3>${editLib ? "编辑媒体库" : "添加媒体库"}</h3>
      <div class="adm-form">
        <div class="adm-frow">
          <label for="libName">名称</label>
          <div class="adm-fctl">
            <input class="field" id="libName" placeholder="显示为分区名" maxlength="40" value="${escapeHtml(editLib ? editLib.name : "")}" />
            <span class="hint">这个名字会作为分区名显示在用户端。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label for="libPath">目录</label>
          <div class="adm-fctl">
            <input class="field" id="libPath" placeholder="/mnt/media/..." value="${escapeHtml(editLib ? editLib.path : "")}" />
            <span class="hint">服务器上的绝对路径，保存后自动扫描。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label for="libAllowed">可见用户</label>
          <div class="adm-fctl">
            <input class="field" id="libAllowed" placeholder="留空 = 所有用户可见" value="${escapeHtml(editLib ? (editLib.allowed_users || []).join(", ") : "")}" />
            <span class="hint">逗号分隔用户名，管理员始终可见。</span>
          </div>
        </div>
      </div>
    </section>` : ""}
    <section class="adm-sec">
      <h3>扫描与转码</h3>
      <div class="adm-form">
        <div class="adm-frow">
          <label for="libExt">视频扩展名</label>
          <div class="adm-fctl">
            <input id="libExt" class="field" value="${escapeHtml((data.settings.extensions || []).join(", "))}" />
            <span class="hint">扫描时识别的扩展名，逗号分隔。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label>预转码</label>
          <div class="adm-fctl">
            ${segHtml("libTc", [["off", "关闭"], ["on", "开启"]], data.settings.transcode ? "on" : "off")}
            <span class="hint">开启后，扫描把浏览器不能直接播放的文件放进预转码队列，转换完成前不出现在用户端。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label>转码时机</label>
          <div class="adm-fctl">
            ${segHtml("libMode", [["idle", "空闲时段"], ["immediate", "导入后立即"]], data.settings.transcode_mode || "idle")}
            <span class="hint">空闲时段只在下面的时间窗内转换；导入后立即则每次扫描后马上开始。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label>空闲时段</label>
          <div class="adm-fctl">
            <div class="time-row">
              <input id="libStart" class="field" type="time" value="${escapeHtml(data.settings.transcode_start || "02:00")}" />
              <span class="time-sep">至</span>
              <input id="libEnd" class="field" type="time" value="${escapeHtml(data.settings.transcode_end || "06:00")}" />
            </div>
            <span class="hint">服务器时间；开始晚于结束表示跨夜，例如 23:00 至 06:00。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label>转码后</label>
          <div class="adm-fctl">
            ${segHtml("libTarget", [["copy", "另存副本"], ["overwrite", "覆盖原文件"]], data.settings.transcode_overwrite ? "overwrite" : "copy")}
            <span class="hint">另存副本写入同目录的 .transcoded.mp4 并保留原文件；覆盖会删除或替换原文件。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label>转码后清晰度</label>
          <div class="adm-fctl">
            ${segHtml("libHeight", [["1080", "1080p"], ["720", "720p"], ["480", "480p"], ["360", "360p"]], quality)}
            <span class="hint">低于该清晰度的视频保持原样，不会被放大。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label>队列</label>
          <div class="adm-fctl">
            <div class="tc-row">
              <span class="hint" id="tcInfo">待转码 ${data.settings.transcode_pending ?? 0} · 失败 ${data.settings.transcode_failed ?? 0}</span>
              <button class="adm-mini" id="tcRetry">重试失败</button>
            </div>
          </div>
        </div>
      </div>
    </section>
    ${showForm
      ? `<div class="adm-actions adm-save"><button class="btn-wide btn-green" id="libSave">保存</button><button class="btn-wide ghost" id="libCancel">取消</button></div>`
      : `<div class="adm-actions adm-save"><button class="btn-wide btn-green" id="scanCfgSave">保存</button></div>`}`;
  $("scanBtn").addEventListener("click", () => startScan());
  $("probeBtn").addEventListener("click", () => startScan(false, true));
  for (const pref of ["libTc", "libMode", "libTarget", "libHeight"]) {
    pane.querySelectorAll(`.seg button[data-pref="${pref}"]`).forEach((b) => b.addEventListener("click", () => {
      pane.querySelectorAll(`.seg button[data-pref="${pref}"]`).forEach((x) => x.classList.toggle("on", x === b));
      if (pref === "libMode") {
        const idle = pane.querySelector('.seg button[data-pref="libMode"].on')?.dataset.v === "idle";
        const st = $("libStart");
        const en = $("libEnd");
        if (st) st.disabled = !idle;
        if (en) en.disabled = !idle;
      }
    }));
  }
  const tcRetry = $("tcRetry");
  if (tcRetry) tcRetry.addEventListener("click", async () => {
    try {
      const r = await api("/api/admin/transcode/retry", { method: "POST" });
      toast(`已重新排队 ${r.retried ?? 0} 个`);
      await renderAdmin();
    } catch (e) { toast(e.message || "操作失败"); }
  });
  const cfgSave = $("scanCfgSave");
  if (cfgSave) cfgSave.addEventListener("click", async () => {
    const height = Number(pane.querySelector('.seg button[data-pref="libHeight"].on')?.dataset.v || 720);
    const extensions = $("libExt").value.split(/[,，\s]+/).map((x) => x.trim().replace(/^\./, "").toLowerCase()).filter(Boolean);
    if (!extensions.length) { toast("至少保留一个扩展名"); return; }
    const transcode = pane.querySelector('.seg button[data-pref="libTc"].on')?.dataset.v === "on";
    const mode = pane.querySelector('.seg button[data-pref="libMode"].on')?.dataset.v || "idle";
    const target = pane.querySelector('.seg button[data-pref="libTarget"].on')?.dataset.v || "copy";
    const start = $("libStart").value || "02:00";
    const end = $("libEnd").value || "06:00";
    const st = data.settings || {};
    try {
      await api("/api/admin/server", { method: "PUT", body: JSON.stringify({
        host: st.host, port: st.port, trust_proxy: !!st.trust_proxy, extensions, transcode, transcode_height: height,
        transcode_mode: mode, transcode_start: start, transcode_end: end, transcode_overwrite: target === "overwrite",
      }) });
      Object.assign(st, {
        extensions, transcode, transcode_height: height,
        transcode_mode: mode, transcode_start: start, transcode_end: end, transcode_overwrite: target === "overwrite",
      });
      toast("已保存");
    } catch (e) { toast(e.message || "保存失败"); }
  });
  $("libAdd").addEventListener("click", () => {
    state.adminEditingLib = null;
    state.adminLibForm = true;
    renderAdminBody(data);
  });
  const cancel = $("libCancel");
  if (cancel) cancel.addEventListener("click", () => {
    state.adminEditingLib = null;
    state.adminLibForm = false;
    renderAdminBody(data);
  });
  const save = $("libSave");
  if (save) save.addEventListener("click", async () => {
    const payload = {
      name: $("libName").value.trim(),
      path: $("libPath").value.trim(),
      allowed_users: $("libAllowed").value.split(",").map((x) => x.trim()).filter(Boolean),
    };
    if (!payload.name || !payload.path) { toast("名称和路径不能为空"); return; }
    try {
      if (editLib) await api(`/api/admin/libraries/${encodeURIComponent(editLib.id)}`, { method: "PUT", body: JSON.stringify(payload) });
      else await api("/api/admin/libraries", { method: "POST", body: JSON.stringify(payload) });
      state.adminEditingLib = null;
      state.adminLibForm = false;
      toast(editLib ? "媒体库已更新" : "媒体库已添加");
      await refreshMe();
      renderSide();
      loadCats();
      state.feedStale = true;
      await renderAdmin();
    } catch (e) { toast(e.message || "保存失败"); }
  });
  pane.querySelectorAll("button[data-lib-edit]").forEach((b) => b.addEventListener("click", () => {
    state.adminLibForm = false;
    state.adminEditingLib = b.dataset.libEdit;
    renderAdminBody(data);
  }));
  pane.querySelectorAll("button[data-lib-del]").forEach((b) => b.addEventListener("click", async () => {
    const id = b.dataset.libDel;
    const lib = libs.find((l) => l.id === id);
    if (!confirm(`删除媒体库「${lib ? lib.name : id}」？索引中该库的视频及收藏/足迹会一并清理（磁盘文件不会动）。`)) return;
    try {
      await api(`/api/admin/libraries/${encodeURIComponent(id)}`, { method: "DELETE" });
      state.adminEditingLib = null;
      state.adminLibForm = false;
      toast("媒体库已删除");
      await refreshMe();
      renderSide();
      loadCats();
      state.feedStale = true;
      await renderAdmin();
    } catch (e) { toast(e.message || "删除失败"); }
  }));
  pollScanOnce();
}

function renderAdmUsers(pane, data) {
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
    </section>` : ""}
    ${state.adminNewUser ? `<div class="adm-actions adm-save"><button class="btn-wide btn-green" id="newUserSave">保存</button><button class="btn-wide ghost" id="newUserCancel">取消</button></div>` : ""}`;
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

function renderAdmAnnouncement(pane, data) {
  pane.innerHTML = `
    <section class="adm-sec">
      <h3>公告</h3>
      <div class="adm-form">
        <div class="adm-frow">
          <label for="annText">内容</label>
          <div class="adm-fctl">
            <textarea id="annText" class="field" rows="5" placeholder="留空则无公告。支持 Markdown，例如：**今晚 23:00** 维护，预计持续 30 分钟。">${escapeHtml(data.settings.announcement || "")}</textarea>
          </div>
        </div>
      </div>
      <div class="adm-actions adm-save"><button class="btn-wide btn-green" id="annSave">保存</button></div>
    </section>`;
  $("annSave").addEventListener("click", async () => {
    const text = $("annText").value.trim();
    try {
      await api("/api/admin/announcement", { method: "PUT", body: JSON.stringify({ text }) });
      state.announcement = text;
      data.settings.announcement = text;
      try { sessionStorage.removeItem("st_ann_seen"); } catch { /* ignore */ }
      applyAnnouncement();
      toast(text ? "公告已保存" : "公告已清除");
    } catch (e) { toast(e.message || "保存失败"); }
  });
}

function renderAdmCustom(pane, data) {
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
          <div class="adm-fctl"><input id="cbLabel" class="field" maxlength="40" placeholder="例如：使用说明" value="${escapeHtml(c.label || "")}" /></div>
        </div>
        <div class="adm-frow">
          <label for="cbKind">动作</label>
          <div class="adm-fctl">
            <select id="cbKind" class="field">
              <option value="link"${kind === "link" ? " selected" : ""}>打开链接</option>
              <option value="markdown"${kind === "markdown" ? " selected" : ""}>弹出 Markdown 窗口</option>
              <option value="console"${kind === "console" ? " selected" : ""}>执行 JavaScript</option>
            </select>
            <span class="hint">链接在新标签页打开；Markdown 渲染在弹窗中；JavaScript 在浏览器中执行（谨慎使用）。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label for="cbPayload">内容</label>
          <div class="adm-fctl">
            <textarea id="cbPayload" class="field" rows="6" placeholder="${ph[kind]}">${escapeHtml(c.payload || "")}</textarea>
          </div>
        </div>
        <div class="adm-frow">
          <label>状态</label>
          <div class="adm-fctl">${segHtml("cbEnabled", [["off", "关闭"], ["on", "开启"]], c.enabled ? "on" : "off")}</div>
        </div>
        <div class="adm-frow">
          <label>仅管理员可见</label>
          <div class="adm-fctl">${segHtml("cbAdminOnly", [["off", "否"], ["on", "是"]], c.admin_only ? "on" : "off")}</div>
        </div>
      </div>
      <div class="adm-actions adm-save"><button class="btn-wide btn-green" id="cbSave">保存</button></div>
    </section>`;
  let enabled = !!c.enabled;
  let adminOnly = !!c.admin_only;
  pane.querySelectorAll('.seg button[data-pref="cbEnabled"]').forEach((b) => b.addEventListener("click", () => {
    enabled = b.dataset.v === "on";
    pane.querySelectorAll('.seg button[data-pref="cbEnabled"]').forEach((x) => x.classList.toggle("on", x === b));
  }));
  pane.querySelectorAll('.seg button[data-pref="cbAdminOnly"]').forEach((b) => b.addEventListener("click", () => {
    adminOnly = b.dataset.v === "on";
    pane.querySelectorAll('.seg button[data-pref="cbAdminOnly"]').forEach((x) => x.classList.toggle("on", x === b));
  }));
  const kindSel = $("cbKind");
  const payloadEl = $("cbPayload");
  kindSel.addEventListener("change", () => {
    payloadEl.placeholder = ph[kindSel.value] || "";
  });
  $("cbSave").addEventListener("click", async () => {
    const payload = {
      enabled,
      label: $("cbLabel").value.trim(),
      kind: kindSel.value,
      payload: payloadEl.value,
      admin_only: adminOnly,
    };
    try {
      const r = await api("/api/admin/custom-button", { method: "PUT", body: JSON.stringify(payload) });
      const saved = r.custom_button || { enabled, label: payload.label, kind: payload.kind, payload: payload.payload, admin_only: adminOnly };
      state.customBtn = saved;
      data.settings.custom_button = saved;
      renderSide();
      toast("自定义按钮已保存");
    } catch (e) { toast(e.message || "保存失败"); }
  });
}

function switchHtml(id, on) {
  return `<button class="switch${on ? " on" : ""}" id="${id}" role="switch" aria-checked="${on}"><span class="switch-knob"></span></button>`;
}

function renderAdmServer(pane, data) {
  const s = data.stats || {};
  const branding = data.branding || {};
  const on = !!state.maintenance;
  const mtext = data.settings.maintenance_text || state.maintenanceText || "";
  pane.innerHTML = `
    <section class="adm-sec">
      <h3>服务器</h3>
      <div class="adm-form">
        <div class="adm-frow">
          <label for="srvHost">监听主机</label>
          <div class="adm-fctl"><input id="srvHost" class="field" value="${escapeHtml(s.host || "")}" /></div>
        </div>
        <div class="adm-frow">
          <label for="srvPort">端口</label>
          <div class="adm-fctl"><input id="srvPort" class="field" type="number" min="1" max="65535" value="${escapeHtml(String(s.port ?? ""))}" /></div>
        </div>
        <div class="adm-frow">
          <label>信任反向代理</label>
          <div class="adm-fctl">
            ${segHtml("srvTrust", [["off", "关闭"], ["on", "开启"]], data.settings.trust_proxy ? "on" : "off")}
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
            <input id="brandName" class="field" maxlength="40" value="${escapeHtml(branding.name || "")}" placeholder="${escapeHtml(branding.default_name || "")}" />
            <span class="hint">清空名称恢复默认。</span>
          </div>
        </div>
        <div class="adm-frow">
          <label for="brandTagline">副标题</label>
          <div class="adm-fctl">
            <input id="brandTagline" class="field" maxlength="120" value="${escapeHtml(data.settings.tagline || branding.tagline || "")}" />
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
          <div class="adm-fctl"><div class="brand-preview"><img id="brandPreview" src="${escapeHtml(branding.logo || "")}" alt=""></div></div>
        </div>
        <div class="adm-actions">
          <button class="btn-wide ghost" id="brandReset">恢复默认图标</button>
        </div>
      </div>
    </section>
    <section class="adm-sec">
      <h3>启动画面</h3>
      <div class="adm-kv"><div class="row"><span class="k">进入时显示启动画面</span><span class="v">${switchHtml("splashToggle", state.splash)}</span></div></div>
      <p class="hint">启动画面显示 logo 与品牌名称，跟随用户界面主题。</p>
    </section>
    <section class="adm-sec">
      <h3>注册</h3>
      <div class="adm-kv"><div class="row"><span class="k">允许新成员注册</span><span class="v">${switchHtml("regToggle", state.registrationOpen)}</span></div></div>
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
    </section>
    <div class="adm-actions adm-save"><button class="btn-wide btn-green" id="srvSave">保存</button></div>`;

  let pendingLogo = null;
  for (const pref of ["srvTrust"]) {
    pane.querySelectorAll(`.seg button[data-pref="${pref}"]`).forEach((b) => b.addEventListener("click", () => {
      pane.querySelectorAll(`.seg button[data-pref="${pref}"]`).forEach((x) => x.classList.toggle("on", x === b));
    }));
  }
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
      pendingLogo = String(fr.result || "");
      const preview = $("brandPreview");
      if (preview) preview.src = pendingLogo;
    };
    fr.readAsDataURL(file);
  });
  $("brandReset").addEventListener("click", async () => {
    if (!confirm("确认恢复默认图标？")) return;
    try {
      await api("/api/admin/branding/reset", { method: "POST" });
      pendingLogo = null;
      await refreshMe();
      renderSide();
      await renderAdmin();
      toast("已恢复默认图标");
    } catch (e) { toast(e.message || "操作失败"); }
  });
  const apply = async (on2, text) => {
    const r = await api("/api/admin/maintenance", { method: "PUT", body: JSON.stringify({ on: on2, text }) });
    state.maintenance = !!r.maintenance;
    state.maintenanceText = r.maintenance_text || "";
    data.settings.maintenance = state.maintenance;
    data.settings.maintenance_text = state.maintenanceText;
    applyAnnouncement();
    renderMaint();
  };
  $("splashToggle").addEventListener("click", async () => {
    try {
      const next = !state.splash;
      const r = await api("/api/admin/splash", { method: "PUT", body: JSON.stringify({ on: next }) });
      state.splash = r.splash !== false;
      data.settings.splash = state.splash;
      const btn = $("splashToggle");
      if (btn) {
        btn.classList.toggle("on", state.splash);
        btn.setAttribute("aria-checked", String(state.splash));
      }
      toast(state.splash ? "已开启启动画面" : "已关闭启动画面");
    } catch (e) { toast(e.message || "操作失败"); }
  });
  $("regToggle").addEventListener("click", async () => {
    try {
      const next = !state.registrationOpen;
      const r = await api("/api/admin/registration", { method: "PUT", body: JSON.stringify({ open: next }) });
      state.registrationOpen = r.registration_open !== false;
      data.settings.registration_open = state.registrationOpen;
      const btn = $("regToggle");
      if (btn) {
        btn.classList.toggle("on", state.registrationOpen);
        btn.setAttribute("aria-checked", String(state.registrationOpen));
      }
      renderSide();
      toast(state.registrationOpen ? "已开放注册" : "已关闭注册");
    } catch (e) { toast(e.message || "操作失败"); }
  });
  $("maintToggle").addEventListener("click", async () => {
    try {
      const text = $("maintTextInput").value.trim();
      await apply(!state.maintenance, text);
      const st = $("maintState");
      if (st) st.textContent = state.maintenance ? "维护中：普通用户只能看到维护页。" : "";
      const btn = $("maintToggle");
      if (btn) {
        btn.classList.toggle("on", state.maintenance);
        btn.setAttribute("aria-checked", String(state.maintenance));
      }
      toast(state.maintenance ? "已开启维护模式" : "已关闭维护模式");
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
  $("srvSave").addEventListener("click", async () => {
    const host = $("srvHost").value.trim();
    const port = Number($("srvPort").value);
    if (!host || !Number.isInteger(port) || port < 1 || port > 65535) { toast("请填写有效的主机和端口"); return; }
    const trustProxy = pane.querySelector('.seg button[data-pref="srvTrust"].on')?.dataset.v === "on";
    const tagline = $("brandTagline").value.trim();
    try {
      const r = await api("/api/admin/server", { method: "PUT", body: JSON.stringify({
        host, port, trust_proxy: trustProxy,
      }) });
      data.stats.host = host;
      data.stats.port = port;
      const name = $("brandName").value.trim();
      const brandPayload = { name, tagline };
      if (pendingLogo) brandPayload.logo_data_url = pendingLogo;
      await api("/api/admin/branding", { method: "PUT", body: JSON.stringify(brandPayload) });
      pendingLogo = null;
      await apply(!!state.maintenance, $("maintTextInput").value.trim());
      await refreshMe();
      renderSide();
      await renderAdmin();
      toast(r && r.restart_required ? "已保存，重启服务后生效" : "已保存");
    } catch (e) { toast(e.message || "保存失败"); }
  });
}

let scanTimer = null;
let scanAwait = false; // Scan triggered this session has not finished yet (waiting for result / conflict prompt)

async function startScan(force = false, probe = false) {
  try {
    const qs = [];
    if (force) qs.push("force=1");
    if (probe) qs.push("probe=1");
    const r = await api("/api/admin/scan" + (qs.length ? "?" + qs.join("&") : ""), { method: "POST" });
    if (r && r.started === false) toast("扫描已在进行中");
    scanAwait = true;
    pollScan();
  } catch (e) { toast(e.message || "启动失败"); }
}

function pollScan() {
  clearTimeout(scanTimer);
  scanTimer = setTimeout(pollScanOnce, 900);
}

async function pollScanOnce() {
  if (!state.admin) return;
  try {
    const s = await api("/api/admin/scan/status");
    renderScanProgress(s);
    if (s.running) pollScan();
    else if (scanAwait) {
      scanAwait = false;
      loadCats();
      state.feedStale = true;
      handleScanConflicts(s);
    }
  } catch { /* ignore */ }
}

// Empty-mount guard: when a library path is missing or no files were found, entries were not
// marked missing; ask the administrator whether to force it.
function handleScanConflicts(s) {
  const names = Array.isArray(s.protected) ? s.protected : [];
  if (!names.length) return;
  const ok = confirm(window.t(
    "扫描完成，但媒体库「{names}」没有扫到任何视频（可能是磁盘未挂载或目录为空）。已保留原有索引。仍要把这些库里找不到的视频标记为缺失吗？",
    { names: names.join("、") }
  ));
  if (ok) startScan(true);
}

function renderScanProgress(s) {
  const hint = $("scanInfo");
  if (!hint) return;
  const btn = $("scanBtn");
  if (s.running) {
    const probeInfo = s.probe_total ? ` · 编码 ${s.probed}/${s.probe_total}` : "";
    hint.textContent = `扫描中 ${s.scanned} 条 · 新增 ${s.added} · 更新 ${s.updated} · 移除 ${s.removed}${probeInfo}${s.errors ? ` · 错误 ${s.errors}` : ""}`;
    if (btn) btn.disabled = true;
    const pb = $("probeBtn");
    if (pb) pb.disabled = true;
  } else {
    if (btn) btn.disabled = false;
    const pb2 = $("probeBtn");
    if (pb2) pb2.disabled = false;
    if (s.phase === "done") {
      const probeInfo = s.probe_total ? ` · 编码 ${s.probed}/${s.probe_total}` : "";
      hint.textContent = `完成：新增 ${s.added} · 更新 ${s.updated} · 移除 ${s.removed}${probeInfo}`;
    }
  }
}
