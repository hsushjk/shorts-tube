"use strict";

const $ = (id) => document.getElementById(id);

const PAGE_SIZE = 24;

const state = {
  me: null,
  brand: null,
  libraries: [],
  admin: false,
  likes: 0,
  history: 0,
  cats: [],
  catPath: "",
  catName: "全部",
  view: "feed",
  videos: [],
  seed: 0,
  feedCursor: null,
  feedToken: 0,
  feedStale: false,
  activeIndex: -1,
  likeSet: new Set(),
  sideOpen: false,
  drawerOpen: false,
  listKind: "",
  loading: false,
  maintenance: false,
  registrationOpen: true,
  splash: true,
  announcement: "",
  search: { q: "", page: 1, total: 0, videos: [] },
  list: { page: 1, total: 0, videos: [], editing: false, selected: new Set() },
  adminData: null,
  autoMuted: false,
  maintenanceText: "",
  adminTab: "overview",
  adminEditingLib: null,
  adminLibForm: false,
  adminNewUser: false,
  adminDirty: false,
  adminPendingLogo: null,
  customBtn: null,
  debug: false,
  landscapeFsCard: null,
};

let prefsPushTimer = null;

/* ---------------- Utilities ---------------- */
async function api(path, opts = {}) {
  const res = await fetch(path, {
    credentials: "same-origin",
    headers: opts.body ? { "Content-Type": "application/json" } : undefined,
    ...opts,
  });
  let data = null;
  try { data = await res.json(); } catch { /* not JSON */ }
  if (!res.ok) {
    const err = new Error((data && data.error) || `请求失败 (${res.status})`);
    err.status = res.status;
    err.data = data;
    if (res.status === 503 && data && data.maintenance) {
      state.maintenance = true;
      if (!(state.admin && state.me)) enterMaintenance();
    }
    throw err;
  }
  return data;
}

let toastTimer = null;
function toast(msg, ms = 2200) {
  const el = $("toast");
  el.textContent = msg;
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { el.hidden = true; }, ms);
}

function pad2(n) { return String(n).padStart(2, "0"); }

function fmtClock(sec) {
  if (!isFinite(sec) || sec < 0) sec = 0;
  const s = Math.floor(sec % 60);
  const m = Math.floor(sec / 60);
  return `${pad2(m)}:${pad2(s)}`;
}

function fmtDate(iso) {
  if (!iso) return "—";
  const d = new Date(iso);
  if (isNaN(d.getTime())) return "—";
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
}

function fmtDay(iso) {
  if (!iso) return "";
  const d = new Date(iso);
  if (isNaN(d.getTime())) return "";
  return `${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
}

function dayLabel(iso) {
  const d = new Date(iso);
  if (isNaN(d.getTime())) return "更早";
  const now = new Date();
  const startOf = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((startOf(now) - startOf(d)) / 86400000);
  if (diff === 0) return "今天";
  if (diff === 1) return "昨天";
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`;
}

function greeting() {
  const h = new Date().getHours();
  if (h >= 5 && h < 11) return "早上好";
  if (h >= 11 && h < 13) return "中午好";
  if (h >= 13 && h < 18) return "下午好";
  if (h >= 18 && h < 23) return "晚上好";
  return "晚安";
}

function applyBrand(brand) {
  if (!brand) return;
  state.brand = brand;
  if (brand.name) document.title = brand.name;
  const fav = document.querySelector('link[rel="icon"]');
  if (fav && brand.logo) {
    fav.href = brand.logo;
    fav.type = brand.custom ? "image/png" : "image/svg+xml";
  }
  const apple = document.querySelector('link[rel="apple-touch-icon"]');
  if (apple && brand.custom) {
    apple.href = `/brand/icon-192.png?v=${encodeURIComponent(brand.version || "")}`;
  }
  const man = document.querySelector('link[rel="manifest"]');
  if (man) man.href = "/manifest.webmanifest?v=" + encodeURIComponent(brand.version || "0");
}

const ICON = {
  down: '<path d="M12 4v10m0 0l-4-4m4 4l4-4M5 19h14"/>',
  heart: '<path d="M12 20S5 15.6 5 10.4A4.4 4.4 0 0 1 12 7.4a4.4 4.4 0 0 1 7 3C19 15.6 12 20 12 20z"/>',
  dm: '<path d="M4 5h16v10.5H9.5L4 19z"/><path d="M8 9h8M8 12h5"/>',
  sub: '<rect x="3.5" y="5.5" width="17" height="13" rx="1.5"/><path d="M7 14.5h4M13 14.5h4"/>',
  sound: '<path d="M4 9.5h3L11 6v12l-4-3.5H4z"/><path d="M15 8.6a4.8 4.8 0 0 1 0 6.8"/>',
  mute: '<path d="M4 9.5h3L11 6v12l-4-3.5H4z"/><path d="M15.5 9.5l4 5M19.5 9.5l-4 5"/>',
  dots: '<circle cx="6" cy="12" r="1.7"/><circle cx="12" cy="12" r="1.7"/><circle cx="18" cy="12" r="1.7"/>',
  expand: '<path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"/>',
};

function svg(path, cls = "") {
  return `<svg class="${cls}" viewBox="0 0 24 24" aria-hidden="true">${path}</svg>`;
}

/* ---------------- Sidebar ---------------- */
function segHtml(pref, options, current) {
  const items = options
    .map(([val, label]) => `<button data-pref="${pref}" data-v="${val}" class="${String(current) === String(val) ? "on" : ""}">${label}</button>`)
    .join("");
  return `<div class="seg">${items}</div>`;
}

function langLabel(code) {
  if (code === "zh") return "中文";
  if (code === "en") return "English";
  return "跟随系统";
}

function renderLangSheet() {
  const list = $("langList");
  if (!list) return;
  const cur = STPrefs.get().lang;
  const codes = ["system"].concat((window.STI18N && typeof STI18N.langs === "function") ? STI18N.langs() : ["zh", "en"]);
  list.innerHTML = codes.map((c) => `<button class="sheet-item${c === cur ? " on" : ""}" data-lang="${c}"><span>${escapeHtml(langLabel(c))}</span>${c === cur ? '<span class="tick">✓</span>' : ""}</button>`).join("");
  list.querySelectorAll(".sheet-item").forEach((b) => b.addEventListener("click", () => {
    STPrefs.set({ lang: b.dataset.lang });
    if (typeof applyLanguage === "function") applyLanguage();
    closeLangSheet();
    renderSide();
  }));
}

function openLangSheet() {
  renderLangSheet();
  const el = $("langSheet");
  if (el) el.hidden = false;
}

function closeLangSheet() {
  const el = $("langSheet");
  if (el) el.hidden = true;
}

function snapshotSideInputs(root) {
  const active = document.activeElement;
  const values = [];
  root.querySelectorAll("input").forEach((el, i) => {
    if (!el.value && !el.checked) return;
    values.push({ i, id: el.id, value: el.value, checked: el.checked });
  });
  return { activeId: active && root.contains(active) ? active.id : "", values };
}

function restoreSideInputs(root, snap) {
  if (!snap) return;
  root.querySelectorAll("input").forEach((el, i) => {
    const v = snap.values.find((x) => x.i === i) || (el.id && snap.values.find((x) => x.id === el.id));
    if (!v) return;
    if (v.value) el.value = v.value;
    if (v.checked) el.checked = true;
  });
  if (!snap.activeId) return;
  const el = root.querySelector(`#${CSS.escape(snap.activeId)}`);
  if (!el) return;
  el.focus();
  try {
    const pos = el.value.length;
    el.setSelectionRange(pos, pos);
  } catch { /* not a text field */ }
}

function renderSide() {
  const p = STPrefs.get();
  const b = state.brand || {};
  const box = $("sideInner");

  const brandHtml = `<div class="side-brand" id="sideBrand">
      <img class="brand-logo" src="${escapeHtml(b.logo || "/static/icons/icon.svg")}" alt="">
      <div class="side-brand-text">
        <b>${escapeHtml(b.name || "Shorts")}</b>
        ${b.tagline ? `<span>${escapeHtml(b.tagline)}</span>` : ""}
      </div>
    </div>`;

  const inUser = state.me
    ? `<div class="side-user"><b>${escapeHtml(state.me.username)}</b><span>${state.me.role === "admin" ? "管理员" : greeting()}</span></div>
       <div class="side-stats">
         <button data-go="history"><span class="n">${state.history}</span><span class="l">足迹</span></button>
         <button data-go="likes"><span class="n">${state.likes}</span><span class="l">收藏</span></button>
       </div>`
    : `<div class="side-user"><b>未登录</b><span>登录后同步收藏与足迹</span></div>
       <div class="side-sec">
         <div class="auth-tabs"><button data-auth="login" class="on">登录</button><button data-auth="register"${state.registrationOpen ? "" : " hidden"}>注册</button></div>
         <div class="auth-form">
           <input id="authUser" placeholder="用户名" autocomplete="username" />
           <input id="authPass" type="password" placeholder="密码" autocomplete="current-password" />
           <button class="btn-wide" id="authSubmit">登录</button>
         </div>
       </div>`;

  const prefsHtml = `
    <div class="side-sec"><label>主题</label>${segHtml("theme", [["light", "浅色"], ["system", "跟随系统"], ["dark", "深色"]], p.theme)}</div>
    <div class="side-sec"><label>无痕浏览</label>${segHtml("incognito", [["off", "关闭"], ["on", "开启"]], p.incognito ? "on" : "off")}</div>
    <div class="side-sec"><label>界面缩放</label>${segHtml("scale", [["1", "小"], ["1.15", "标准"], ["1.3", "大"]], p.scale)}</div>
    <div class="side-sec"><label>弹幕字号</label>${segHtml("dmSize", [["small", "小"], ["large", "大"]], p.dmSize)}</div>
    <div class="side-sec"><label>循环播放</label>${segHtml("loop", [["on", "开启"], ["off", "关闭"]], p.loop ? "on" : "off")}</div>
    <div class="side-sec"><label>沉浸模式</label>${segHtml("immersive", [["off", "关闭"], ["on", "开启"]], p.immersive ? "on" : "off")}</div>
    <div class="side-sec"><label>语言</label><button class="side-lang-btn" id="langBtn"><span>${escapeHtml(langLabel(p.lang))}</span>${svg('<path d="M6 9l6 6 6-6"/>', "caret")}</button></div>`;

  const customHtml = customButtonVisible()
    ? `<button class="btn-wide ghost" id="customBtn">${escapeHtml(state.customBtn.label)}</button>`
    : "";
  const adminHtml = state.admin
    ? `<button class="btn-wide ghost" id="adminBtn">管理服务器</button>`
    : "";
  const footHtml = state.me
    ? `<div class="side-foot">${customHtml}${adminHtml}<button class="btn-wide ghost" id="pwBtn">修改密码</button><button class="btn-wide danger" id="logoutBtn">退出登录</button></div>`
    : ((customHtml || adminHtml) ? `<div class="side-foot">${customHtml}${adminHtml}</div>` : "");

  // A background refreshMe() can land while the user is typing in the login form; carry the
  // typed values, focus and caret across the re-render instead of dropping them.
  const snap = snapshotSideInputs(box);
  box.innerHTML = brandHtml + inUser + prefsHtml + footHtml;
  restoreSideInputs(box, snap);

  // Five clicks on the sidebar logo toggle the debug overlay (local memory only; not persisted).
  let brandClicks = 0, brandLast = 0;
  const brandEl = $("sideBrand");
  if (brandEl) {
    brandEl.addEventListener("click", () => {
      const now = Date.now();
      if (now - brandLast > 1500) brandClicks = 0;
      brandLast = now;
      brandClicks += 1;
      if (brandClicks >= 5) {
        brandClicks = 0;
        state.debug = !state.debug;
        syncDebug();
        toast(state.debug ? "调试已开启" : "调试已关闭");
      }
    });
  }

  // Preference controls
  box.querySelectorAll(".seg button").forEach((b2) => {
    b2.addEventListener("click", () => {
      const pref = b2.dataset.pref;
      const v = b2.dataset.v;
      const patch = {};
      if (pref === "scale") patch.scale = Number(v);
      else if (pref === "incognito") patch.incognito = v === "on";
      else if (pref === "dmSize") patch.dmSize = v;
      else if (pref === "loop") patch.loop = v === "on";
      else if (pref === "immersive") patch.immersive = v === "on";
      else patch.theme = v;
      STPrefs.set(patch);
      b2.parentElement.querySelectorAll("button").forEach((x) => x.classList.toggle("on", x === b2));
      if (pref === "loop" && typeof applyLoop === "function") applyLoop();
      if (pref === "immersive" && typeof applyImmersive === "function") {
        applyImmersive(v === "on");
        toast(v === "on" ? "已开启沉浸模式" : "已关闭沉浸模式");
      }
    });
  });

  const langBtn = $("langBtn");
  if (langBtn) langBtn.addEventListener("click", openLangSheet);

  // History / likes
  box.querySelectorAll(".side-stats button").forEach((b2) => {
    b2.addEventListener("click", () => openList(b2.dataset.go));
  });

  if (state.admin) {
    const ab = $("adminBtn");
    if (ab) ab.addEventListener("click", openAdmin);
  }

  const cb = $("customBtn");
  if (cb) cb.addEventListener("click", runCustomButton);

  if (state.me) {
    const out = $("logoutBtn");
    if (out) out.addEventListener("click", doLogout);
    const pw = $("pwBtn");
    if (pw) pw.addEventListener("click", changePasswordFlow);
  } else {
    let mode = "login";
    box.querySelectorAll(".auth-tabs button").forEach((b2) => {
      b2.addEventListener("click", () => {
        mode = b2.dataset.auth;
        box.querySelectorAll(".auth-tabs button").forEach((x) => x.classList.toggle("on", x === b2));
        $("authSubmit").textContent = mode === "login" ? "登录" : "注册";
        $("authPass").autocomplete = mode === "login" ? "current-password" : "new-password";
      });
    });
    const submit = () => doAuth(mode);
    $("authSubmit").addEventListener("click", submit);
    $("authPass").addEventListener("keydown", (e) => { if (e.key === "Enter") submit(); });
    $("authUser").addEventListener("keydown", (e) => { if (e.key === "Enter") $("authPass").focus(); });
  }
}

async function refreshMe() {
  try {
    const d = await api("/api/me");
    state.me = d.user;
    state.admin = !!d.admin;
    state.libraries = d.libraries || [];
    state.likes = (d.stats && d.stats.likes) || 0;
    state.history = (d.stats && d.stats.history) || 0;
    state.maintenance = !!d.maintenance;
    state.maintenanceText = d.maintenance_text || "";
    state.registrationOpen = d.registration_open !== false;
    state.splash = d.splash !== false;
    state.announcement = d.announcement || "";
    state.customBtn = d.custom_button || null;
    applyBrand(d.brand);
    applyAnnouncement();
    renderMaint();
    return d;
  } catch { return null; }
}

function schedulePrefsPush(delay = 350) {
  if (!state.me) return;
  clearTimeout(prefsPushTimer);
  prefsPushTimer = setTimeout(pushPrefsNow, delay);
}

async function pushPrefsNow() {
  if (!state.me) return;
  try {
    await api("/api/prefs", { method: "PUT", body: JSON.stringify(STPrefs.get()) });
  } catch { /* ignore */ }
}

function applyServerPrefs(d) {
  if (!state.me) return;
  if (STPrefs.hasSaved()) pushPrefsNow();
  else if (d && d.prefs && typeof d.prefs === "object") STPrefs.merge(d.prefs);
}

async function doAuth(mode) {
  const username = $("authUser").value.trim();
  const password = $("authPass").value;
  if (!username || !password) return toast("请输入用户名和密码");
  try {
    await api(`/api/${mode}`, { method: "POST", body: JSON.stringify({ username, password }) });
    const d = await refreshMe();
    applyServerPrefs(d);
    try {
      const likes = await api("/api/likes?limit=200");
      state.likeSet = new Set((likes.videos || []).map((v) => v.id));
    } catch { /* ignore */ }
    renderSide();
    syncCapsules();
    pingPresence();
    if (state.maintenance && !state.admin) enterMaintenance();
    toast(mode === "login" ? "已登录" : "已注册");
  } catch (e) {
    toast(e.message || "操作失败");
  }
}

async function changePasswordFlow() {
  const oldPw = window.prompt("请输入原密码");
  if (oldPw === null) return;
  const newPw = window.prompt("请输入新密码（至少 6 位）");
  if (newPw === null) return;
  try {
    await api("/api/password", { method: "POST", body: JSON.stringify({ old_password: oldPw, new_password: newPw }) });
    toast("密码已修改");
  } catch (e) {
    toast(e.message || "修改失败");
  }
}

async function doLogout() {
  try { await api("/api/logout", { method: "POST" }); } catch { /* ignore */ }
  state.me = null;
  state.admin = false;
  state.likeSet = new Set();
  state.likes = 0;
  state.history = 0;
  const d = await refreshMe();
  if (state.view === "admin" || state.view === "maint" || (d && state.maintenance)) {
    switchView(d && state.maintenance ? "maint" : "feed");
  }
  renderSide();
  syncCapsules();
  toast("已退出登录");
}

function toggleSide(force) {
  const open = force === undefined ? !state.sideOpen : force;
  state.sideOpen = open;
  $("app").classList.toggle("side-open", open);
  $("side").setAttribute("aria-hidden", open ? "false" : "true");
  // aria-hidden alone leaves the inputs tabbable; inert also removes them from the
  // tab order and from screen readers while the drawer is closed.
  $("side").inert = !open;
  if (open) {
    pauseAll();
    refreshMe().then(renderSide);
  } else {
    resumeActive();
  }
}

/* ---------------- Announcement / maintenance ---------------- */
function sanitizeHtml(html) {
  const ALLOWED = new Set(["BR","B","STRONG","I","EM","U","P","DIV","SPAN","A","UL","OL","LI","H1","H2","H3","H4","SMALL","CODE","PRE","BLOCKQUOTE"]);
  const DROP = new Set(["SCRIPT","STYLE","IFRAME","OBJECT","EMBED","LINK","META","BASE","FORM","INPUT","BUTTON","SVG"]);
  const tpl = document.createElement("template");
  tpl.innerHTML = String(html == null ? "" : html);
  const walk = (node) => {
    [...node.childNodes].forEach((n) => {
      if (n.nodeType === 1) {
        if (DROP.has(n.tagName)) { n.remove(); return; }
        if (!ALLOWED.has(n.tagName)) {
          walk(n);
          const kids = [...n.childNodes];
          n.replaceWith(...kids);
          return;
        }
        [...n.attributes].forEach((a) => {
          const name = a.name.toLowerCase();
          if (!(n.tagName === "A" && name === "href")) n.removeAttribute(a.name);
        });
        if (n.tagName === "A") {
          const href = n.getAttribute("href") || "";
          if (!/^(https?:|mailto:|\/)/i.test(href)) n.removeAttribute("href");
          n.setAttribute("target", "_blank");
          n.setAttribute("rel", "noopener");
        }
        walk(n);
      }
    });
  };
  walk(tpl.content);
  return tpl.innerHTML;
}

function applyAnnouncement() {
  const el = $("annModal");
  if (!el) return;
  const text = (state.announcement || "").trim();
  if (!text || state.view !== "feed") { el.hidden = true; return; }
  let seen = "";
  try { seen = sessionStorage.getItem("st_ann_seen") || ""; } catch { /* ignore */ }
  if (seen === text) { el.hidden = true; return; }
  const body = $("annBody");
  if (body) body.innerHTML = renderMarkdown(text);
  el.hidden = false;
}

function closeAnnouncement() {
  const el = $("annModal");
  if (!el) return;
  try { sessionStorage.setItem("st_ann_seen", (state.announcement || "").trim()); } catch { /* ignore */ }
  el.hidden = true;
}

function renderMaint() {
  const logo = $("maintLogo");
  const brand = $("maintBrand");
  const text = $("maintText");
  const b = state.brand || {};
  if (logo) logo.src = b.logo || "/static/icons/icon.svg";
  if (brand) brand.textContent = b.name || "Shorts Tube";
  if (text) text.textContent = (state.maintenanceText || "").trim() || "服务器正在维护，请稍后再试。";
  const login = $("maintLogin");
  if (login) login.hidden = true;
}

function enterMaintenance() {
  if (state.admin && state.me) return;
  pauseAll();
  renderMaint();
  switchView("maint");
  refreshMe().then(renderMaint).catch(() => {});
}

async function doMaintLogin() {
  const username = $("maintUser").value.trim();
  const password = $("maintPass").value;
  if (!username || !password) return toast("请输入用户名和密码");
  try {
    await api("/api/login", { method: "POST", body: JSON.stringify({ username, password }) });
    const d = await refreshMe();
    applyServerPrefs(d);
    if (state.admin) {
      $("maintPass").value = "";
      renderSide();
      pingPresence();
      switchView("feed");
      loadCats();
      await loadFeed(true);
      syncCapsules();
      toast("已以管理员身份登录");
    } else {
      toast("该账号没有管理权限");
    }
  } catch (e) {
    toast(e.message || "登录失败");
  }
}

/* ---------------- Library drawer ---------------- */
async function loadCats() {
  let data;
  try { data = await api("/api/libraries"); } catch { return; }
  const libs = (data && data.libraries) || [];
  // Each library is presented as a section in the UI.
  state.cats = libs
    .map((l) => ({ path: l.id, name: l.name, total: l.videos || 0 }))
    .sort((a, b) => b.total - a.total);
  state.allCount = state.cats.reduce((sum, c) => sum + c.total, 0);
  if (state.catPath && !state.cats.some((c) => c.path === state.catPath)) {
    state.catPath = "";
    state.catName = "全部";
  }
  renderDrawer();
}

function renderDrawer() {
  const list = $("drawerList");
  const items = [{ path: "", name: "全部", total: state.allCount }].concat(state.cats);
  list.innerHTML = items
    .map(
      (c) =>
        `<button class="drawer-item ${state.catPath === c.path ? "on" : ""}" data-path="${escapeHtml(c.path)}" data-name="${escapeHtml(c.name)}">
           <span>${escapeHtml(c.name)}</span><span class="n">${c.total || 0}</span>
         </button>`
    )
    .join("");
  list.querySelectorAll(".drawer-item").forEach((b) => {
    b.addEventListener("click", () => setCat(b.dataset.path, b.dataset.name));
  });
}

function toggleDrawer(force) {
  if (state.sideOpen) return;
  const open = force === undefined ? !state.drawerOpen : force;
  state.drawerOpen = open;
  $("drawer").hidden = !open;
  $("catBtn").setAttribute("aria-expanded", open ? "true" : "false");
}

function setCat(path, name) {
  state.catPath = path || "";
  state.catName = name || "全部";
  $("catLabel").textContent = state.catName;
  toggleDrawer(false);
  loadFeed(true).then(() => resumeActive());
}
