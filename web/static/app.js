/* Entry module: global wiring, boot sequence, custom button, presence. */
import * as coreNs from "./app-core.js";
import * as playerNs from "./app-player.js";
import * as listsNs from "./app-lists.js";
import * as adminNs from "./app-admin.js";
import * as assNs from "./app-ass.js";
import * as i18nNs from "./i18n.js";
import { applyLanguage, t } from "./i18n.js";
import { $, STPrefs, hooks, api, applyServerPrefs, closeAnnouncement, closeLangSheet, closeMarkdownModal, doMaintLogin, loadCats, mdSafeUrl, openMarkdownModal, refreshMe, renderMaint, renderSide, schedulePrefsPush, scrollBy, state, toast, toggleDrawer, toggleSide } from "./app-core.js";
import { applyLoop, applyMute, applyRate, currentCardIndex, isSoundOn, loadFeed, maybePrefetch, pauseAll, playWithFallback, recoverSoundOnGesture, refreshTracksAll, resumeActive, saveProgress, setActive, syncCapsules, syncDebug, syncPlayState } from "./app-player.js";
import { doSearch, openSearch, renderSearchHist, switchView } from "./app-lists.js";
import { markAdminDirty, saveAllAdminSettings } from "./app-admin.js";



/* ---------------- Utilities ---------------- */
/* ---------------- Global interactions ---------------- */
export function wireGlobal() {
  $("menuBtn").addEventListener("click", () => toggleSide());
  $("catBtn").addEventListener("click", () => toggleDrawer());
  $("searchBtn").addEventListener("click", openSearch);
  $("searchBack").addEventListener("click", () => switchView("feed"));
  $("listBack").addEventListener("click", () => switchView("feed"));
  $("adminBack").addEventListener("click", () => switchView("feed"));
  const adminSaveBtn = $("adminSaveBtn");
  if (adminSaveBtn) adminSaveBtn.addEventListener("click", () => { saveAllAdminSettings(); });
  const adminBodyEl = $("adminBody");
  if (adminBodyEl) {
    adminBodyEl.addEventListener("input", () => { markAdminDirty(); });
    adminBodyEl.addEventListener("change", () => { markAdminDirty(); });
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
    applyLoop();
    syncCapsules();
    syncDebug();
    refreshTracksAll();
    applyLanguage();
    schedulePrefsPush();
  });

  window.addEventListener("pagehide", () => {
    document.querySelectorAll(".card video").forEach((vid) => {
      if (vid.currentTime > 0 && !vid.paused) {
        const card = vid.closest(".card");
        const idx = card ? Number(card.dataset.index) : -1;
        const v = idx >= 0 ? state.videos[idx] : null;
        if (v) saveProgress(vid, v, true);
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

/* ---------------- Splash screen ---------------- */
export function showSplash() {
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
export async function boot() {
  wireGlobal();
  applyLanguage();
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
  applyLanguage();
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
export function customButtonVisible() {
  const c = state.customBtn;
  if (!c || !c.enabled) return false;
  if (c.admin_only) return !!(state.me && state.admin);
  return true;
}

export function runCustomButton() {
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

export let presenceTimer = null;
export let visitorSid = "";
export function presenceSid() {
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
export function pingPresence() {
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
export function startPresence() {
  if (presenceTimer) return;
  presenceTimer = setInterval(pingPresence, 10000);
  document.addEventListener("visibilitychange", () => { if (!document.hidden) pingPresence(); });
}
export let automationTimer = null;
export function showAutomationNotice(_msg) {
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

/* Explicit debug/test handle: tests/e2e*.mjs drive the UI through this object instead of relying
   on accidental globals. Nothing in the app itself reads it. */
globalThis.__st = Object.assign({}, coreNs, playerNs, listsNs, adminNs, assNs, i18nNs);

/* Opt-in globals for the browser test harness: tests load "/?e2e=1" and then refer to state/api/…
   directly. Production pages never take this branch, so no globals leak. */
if (new URLSearchParams(location.search).has("e2e")) Object.assign(globalThis, globalThis.__st);

Object.assign(hooks, { customButtonVisible, runCustomButton, pingPresence });

boot();
