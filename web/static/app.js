"use strict";


/* ---------------- Utilities ---------------- */
function escapeHtml(s) {
  return String(s == null ? "" : s)
    .replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;").replace(/'/g, "&#39;");
}

/* ---------------- Global interactions ---------------- */
function wireGlobal() {
  $("menuBtn").addEventListener("click", () => toggleSide());
  $("catBtn").addEventListener("click", () => toggleDrawer());
  $("searchBtn").addEventListener("click", openSearch);
  $("searchBack").addEventListener("click", () => switchView("feed"));
  $("listBack").addEventListener("click", () => switchView("feed"));
  $("adminBack").addEventListener("click", () => switchView("feed"));
  const adminSaveBtn = $("adminSaveBtn");
  if (adminSaveBtn) adminSaveBtn.addEventListener("click", () => { if (typeof saveAllAdminSettings === "function") saveAllAdminSettings(); });
  const adminBodyEl = $("adminBody");
  if (adminBodyEl) {
    adminBodyEl.addEventListener("input", () => { if (typeof markAdminDirty === "function") markAdminDirty(); });
    adminBodyEl.addEventListener("change", () => { if (typeof markAdminDirty === "function") markAdminDirty(); });
  }
  window.addEventListener("beforeunload", (e) => {
    if (state.view === "admin" && state.adminDirty) {
      e.preventDefault();
      e.returnValue = "";
      return "";
    }
  });
  $("searchGo").addEventListener("click", () => doSearch(1));
  $("searchInput").addEventListener("keydown", (e) => { if (e.key === "Enter") doSearch(1); });
  $("searchInput").addEventListener("input", () => {
    const v = $("searchInput").value.trim();
    if (!v) renderSearchHist(); else { const h = $("searchHist"); if (h) h.hidden = true; }
  });
  $("searchInput").addEventListener("focus", () => {
    const v = $("searchInput").value.trim();
    if (!v && state.search.total === 0) renderSearchHist();
  });
  $("maintBtn").addEventListener("click", doMaintLogin);
  $("maintPass").addEventListener("keydown", (e) => { if (e.key === "Enter") doMaintLogin(); });
  $("maintUser").addEventListener("keydown", (e) => { if (e.key === "Enter") $("maintPass").focus(); });

  // First user gesture: release the temporary mute caused by autoplay policy.
  document.addEventListener("pointerdown", recoverSoundOnGesture, true);
  document.addEventListener("keydown", recoverSoundOnGesture, true);

  // Close announcement modal
  const annClose = $("annClose");
  if (annClose) annClose.addEventListener("click", closeAnnouncement);
  const annModal = $("annModal");
  if (annModal) {
    annModal.addEventListener("click", (e) => { if (e.target === annModal) closeAnnouncement(); });
  }

  // Close Markdown modal
  const mdClose = $("mdClose");
  if (mdClose) mdClose.addEventListener("click", closeMarkdownModal);
  const mdModal = $("mdModal");
  if (mdModal) {
    mdModal.addEventListener("click", (e) => {
      if (e.target === mdModal) closeMarkdownModal();
    });
  }
  // Close language drawer
  const langClose = $("langClose");
  if (langClose) langClose.addEventListener("click", closeLangSheet);
  const langSheet = $("langSheet");
  if (langSheet) {
    langSheet.addEventListener("click", (e) => {
      if (e.target === langSheet) closeLangSheet();
    });
  }

  // Maintenance page: five clicks on the logo within 1.5 s reveals the admin sign-in form.
  let maintClicks = 0, maintLast = 0;
  const maintLogoBtn = $("maintLogoBtn");
  if (maintLogoBtn) {
    maintLogoBtn.addEventListener("click", () => {
      const now = Date.now();
      if (now - maintLast > 1500) maintClicks = 0;
      maintLast = now;
      maintClicks += 1;
      if (maintClicks >= 5) {
        maintClicks = 0;
        const box = $("maintLogin");
        if (box) {
          box.hidden = false;
          setTimeout(() => { const u = $("maintUser"); if (u) u.focus(); }, 30);
        }
      }
    });
  }

  document.addEventListener("click", (e) => {
    if (!e.target.closest(".capsule") && !e.target.closest(".fab")) {
      document.querySelectorAll(".capsule").forEach((c) => { c.hidden = true; });
      document.querySelectorAll(".fab").forEach((f) => f.classList.remove("open"));
    }
    if (!state.drawerOpen) return;
    if (e.target.closest("#drawer") || e.target.closest("#catBtn")) return;
    toggleDrawer(false);
  });

  document.addEventListener("keydown", (e) => {
    if (state.sideOpen) {
      if (e.key === "Escape") toggleSide(false);
      return;
    }
    if (state.view === "maint") return;
    const ann = $("annModal");
    if (ann && !ann.hidden) { if (e.key === "Escape") closeAnnouncement(); return; }
    const md = $("mdModal");
    if (md && !md.hidden) { if (e.key === "Escape") closeMarkdownModal(); return; }
    const ls = $("langSheet");
    if (ls && !ls.hidden && e.key === "Escape") { closeLangSheet(); return; }
    if (state.view !== "feed") {
      if (e.key === "Escape") switchView("feed");
      return;
    }
    if (e.target && /input|textarea|select/i.test(e.target.tagName)) return;
    if (state.landscapeFsCard && (e.key === "ArrowDown" || e.key === "ArrowUp" || e.key === "j" || e.key === "k")) return;
    const scroll = $("feedScroll");
    if (e.key === "ArrowDown" || e.key === "j") { e.preventDefault(); scrollBy(1); }
    else if (e.key === "ArrowUp" || e.key === "k") { e.preventDefault(); scrollBy(-1); }
    else if (e.key === " ") {
      e.preventDefault();
      const card = $("feedInner").children[state.activeIndex];
      if (!card) return;
      const v = card.querySelector("video");
      if (v.paused) playWithFallback(v); else v.pause();
      syncPlayState(card);
    } else if (e.key === "m") {
      const sound = !isSoundOn();
      state.autoMuted = false;
      STPrefs.set({ sound: sound });
      applyMute();
      syncCapsules();
    } else if (e.key === "Escape") {
      toggleSide(false);
      toggleDrawer(false);
    }
  });

  let ticking = false;
  $("feedScroll").addEventListener("scroll", () => {
    if (ticking || state.sideOpen || state.landscapeFsCard) return;
    ticking = true;
    requestAnimationFrame(() => {
      ticking = false;
      if (state.sideOpen) return;
      const i = currentCardIndex();
      if (i !== state.activeIndex) setActive(i);
      maybePrefetch();
    });
  }, { passive: true });

  document.addEventListener("visibilitychange", () => {
    if (document.hidden) pauseAll();
    else resumeActive();
  });

  window.addEventListener("blur", () => pauseAll());
  window.addEventListener("focus", () => resumeActive());

  window.addEventListener("st:prefs", () => {
    applyMute();
    applyRate();
    if (typeof applyLoop === "function") applyLoop();
    syncCapsules();
    syncDebug();
    if (typeof refreshTracksAll === "function") refreshTracksAll();
    if (typeof applyLanguage === "function") applyLanguage();
    schedulePrefsPush();
  });

  window.addEventListener("pagehide", () => {
    document.querySelectorAll(".card video").forEach((vid) => {
      if (vid.currentTime > 0 && !vid.paused) {
        const card = vid.closest(".card");
        const idx = card ? Number(card.dataset.index) : -1;
        const v = idx >= 0 ? state.videos[idx] : null;
        if (v && typeof saveProgress === "function") saveProgress(vid, v, true);
      }
    });
  });

  // Click outside to close the sidebar.
  document.addEventListener("click", (e) => {
    if (!state.sideOpen) return;
    if (e.target.closest("#side") || e.target.closest("#menuBtn") || e.target.closest("#langSheet")) return;
    toggleSide(false);
  });
}

function scrollBy(dir) {
  const scroll = $("feedScroll");
  const h = scroll.clientHeight || 1;
  scroll.scrollTo({ top: (state.activeIndex + dir) * h, behavior: "smooth" });
}

/* ---------------- Splash screen ---------------- */
function showSplash() {
  const el = $("splash");
  if (!el) return Promise.resolve();
  const brand = state.brand || {};
  const logo = $("splashLogo");
  if (logo && brand.logo) logo.src = brand.logo;
  const name = $("splashName");
  if (name && brand.name) name.textContent = brand.name;
  el.hidden = false;
  el.classList.remove("hide");
  const reduceMotion = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  return new Promise((resolve) => {
    setTimeout(() => {
      el.classList.add("hide");
      setTimeout(() => {
        el.hidden = true;
        el.classList.remove("hide");
        resolve();
      }, reduceMotion ? 0 : 350);
    }, 1500);
  });
}

/* ---------------- Startup ---------------- */
async function boot() {
  wireGlobal();
  if (typeof applyLanguage === "function") applyLanguage();
  startPresence();
  pingPresence();
  const d = await refreshMe();
  const splash = d && d.splash !== false ? showSplash : () => Promise.resolve();
  if (d && d.maintenance && !state.admin) {
    renderSide();
    renderMaint();
    switchView("maint");
    await splash();
    return;
  }
  applyServerPrefs(d);
  try {
    const likes = await api("/api/likes?limit=200");
    state.likeSet = new Set((likes.videos || []).map((v) => v.id));
  } catch { /* ignore when signed out */ }
  renderSide();
  if (typeof applyLanguage === "function") applyLanguage();
  if (STPrefs.get().immersive && !document.fullscreenElement) {
    // Fullscreen cannot be entered without a user gesture, so reset the stored switch.
    STPrefs.set({ immersive: false });
  }
  loadCats();
  await loadFeed(true);
  syncCapsules();
  await splash();
}


/* ---------------- Custom button / Markdown modal / presence ---------------- */
function customButtonVisible() {
  const c = state.customBtn;
  if (!c || !c.enabled) return false;
  if (c.admin_only) return !!(state.me && state.admin);
  return true;
}

function mdEscape(s) {
  return String(s == null ? "" : s)
    .replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function mdSafeUrl(u) {
  const v = String(u || "").trim();
  if (/^https?:\/\//i.test(v) || /^mailto:/i.test(v) || v.startsWith("/")) return v;
  return "";
}

function mdInline(text) {
  let out = mdEscape(text);
  out = out.replace(/`([^`]+)`/g, (_, c) => `<code>${c}</code>`);
  out = out.replace(/\*\*([^*]+)\*\*/g, "<b>$1</b>");
  out = out.replace(/(^|[^*])\*([^*\n]+)\*/g, "$1<i>$2</i>");
  out = out.replace(/~~([^~]+)~~/g, "<s>$1</s>");
  out = out.replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, (all, label, url) => {
    const safe = mdSafeUrl(url);
    if (!safe) return label;
    return `<a href="${mdEscape(safe)}" target="_blank" rel="noopener noreferrer">${label}</a>`;
  });
  return out;
}

function renderMarkdown(src) {
  const lines = String(src || "").replace(/\r\n?/g, "\n").split("\n");
  let html = "";
  let i = 0;
  let para = [];
  let listKind = "";
  let listItems = [];

  const flushPara = () => {
    if (!para.length) return;
    html += `<p>${para.map(mdInline).join("<br>")}</p>`;
    para = [];
  };
  const flushList = () => {
    if (!listItems.length) return;
    html += `<${listKind}>${listItems.map((x) => `<li>${mdInline(x)}</li>`).join("")}</${listKind}>`;
    listItems = [];
    listKind = "";
  };
  const flushAll = () => { flushPara(); flushList(); };

  while (i < lines.length) {
    const line = lines[i];
    const fence = line.match(/^\s*(```|~~~)\s*([A-Za-z0-9_+-]*)\s*$/);
    if (fence) {
      flushAll();
      const closeRe = new RegExp("^\\s*" + fence[1] + "\\s*$");
      i += 1;
      const buf = [];
      while (i < lines.length && !closeRe.test(lines[i])) { buf.push(lines[i]); i += 1; }
      i += 1;
      html += `<pre><code>${mdEscape(buf.join("\n"))}</code></pre>`;
      continue;
    }
    if (/^\s*$/.test(line)) { flushAll(); i += 1; continue; }
    const hr = line.match(/^\s*([-*_])(\s*\1){2,}\s*$/);
    if (hr) { flushAll(); html += "<hr>"; i += 1; continue; }
    const head = line.match(/^\s*(#{1,4})\s+(.*?)\s*#*\s*$/);
    if (head) {
      flushAll();
      const lvl = Math.min(head[1].length + 1, 4);
      html += `<h${lvl}>${mdInline(head[2])}</h${lvl}>`;
      i += 1; continue;
    }
    const quote = line.match(/^\s*>\s?(.*)$/);
    if (quote) {
      flushAll();
      const buf = [quote[1]];
      i += 1;
      while (i < lines.length) {
        const q2 = lines[i].match(/^\s*>\s?(.*)$/);
        if (!q2) break;
        buf.push(q2[1]); i += 1;
      }
      html += `<blockquote>${buf.map(mdInline).join("<br>")}</blockquote>`;
      continue;
    }
    const ul = line.match(/^\s*[-*+]\s+(.*)$/);
    const ol = line.match(/^\s*\d+[.)]\s+(.*)$/);
    if (ul || ol) {
      flushPara();
      const kind = ul ? "ul" : "ol";
      const text = (ul || ol)[1];
      if (listKind && listKind !== kind) flushList();
      listKind = kind;
      listItems.push(text);
      i += 1; continue;
    }
    flushList();
    para.push(line.trim());
    i += 1;
  }
  flushAll();
  return html;
}

function openMarkdownModal(title, md) {
  const modal = $("mdModal");
  if (!modal) return;
  const tEl = $("mdTitle");
  const bEl = $("mdBody");
  if (tEl) tEl.textContent = title || "";
  if (bEl) bEl.innerHTML = renderMarkdown(md || "");
  modal.hidden = false;
}

function closeMarkdownModal() {
  const m = $("mdModal");
  if (m) m.hidden = true;
}

function runCustomButton() {
  const c = state.customBtn;
  if (!c || !c.enabled) return;
  if (c.kind === "link") {
    const url = mdSafeUrl(c.payload);
    if (!url) { toast("链接无效"); return; }
    window.open(url, "_blank", "noopener,noreferrer");
  } else if (c.kind === "markdown") {
    openMarkdownModal(c.label || "", c.payload || "");
  } else if (c.kind === "console") {
    try {
      // Browser-side script configured by the administrator.
      (new Function(c.payload || ""))();
      toast("已执行");
    } catch (e) {
      toast(`执行失败：${(e && e.message) || e}`);
    }
  }
}

let presenceTimer = null;
let visitorSid = "";
function presenceSid() {
  if (visitorSid) return visitorSid;
  try {
    const k = "st_sid";
    let v = localStorage.getItem(k) || "";
    if (!/^[A-Za-z0-9_-]{8,64}$/.test(v)) {
      v = Math.random().toString(36).slice(2) + Date.now().toString(36);
      localStorage.setItem(k, v);
    }
    visitorSid = v;
  } catch (e) {
    visitorSid = "";
  }
  return visitorSid;
}
function pingPresence() {
  // Every open page counts (signed-in users and anonymous visitors alike); the sid distinguishes
  // visitors behind the same address. The response also carries the "task in progress" notice.
  const sid = presenceSid();
  api("/api/presence", { method: "POST", body: JSON.stringify(sid ? { sid } : {}) })
    .then((r) => {
      state.online = r && typeof r.online === "number" ? r.online : state.online;
      if (r && r.automation) showAutomationNotice(r.automation);
    })
    .catch(() => {});
}
function startPresence() {
  if (presenceTimer) return;
  presenceTimer = setInterval(pingPresence, 10000);
  document.addEventListener("visibilitychange", () => { if (!document.hidden) pingPresence(); });
}
let automationTimer = null;
function showAutomationNotice(_msg) {
  const el = $("automationBar");
  if (!el) return;
  el.textContent = t("自动化工作执行中，期间可能会带来卡顿");
  el.hidden = false;
  clearTimeout(automationTimer);
  automationTimer = setTimeout(() => { el.hidden = true; }, 8000);
}

// Register the service worker so the app is installable and its shell opens offline.
if ("serviceWorker" in navigator) {
  window.addEventListener("load", () => {
    navigator.serviceWorker.register("/sw.js").catch(() => {});
  });
}

boot();
