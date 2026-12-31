/* Card layout: pause-icon placement, portrait landscape offset, landscape fullscreen. */
import { STPrefs, renderSide, state } from "../app-core.js";
import { applyLoop, playWithFallback } from "./playback.js";

export const pauseRO = typeof ResizeObserver !== "undefined"
  ? new ResizeObserver((entries) => { for (const e of entries) { placePauseIcon(e.target); updateLandscapeLayout(e.target); } })
  : null;

export function videoContentRect(card) {
  const vid = card.querySelector("video");
  const cw = card.clientWidth, ch = card.clientHeight;
  const vw = vid ? vid.videoWidth : 0, vh = vid ? vid.videoHeight : 0;
  if (!cw || !ch || !vw || !vh) return { x: 0, y: 0, w: cw, h: ch };
  const scale = Math.min(cw / vw, ch / vh);
  const w = vw * scale, h = vh * scale;
  let op = "50% 50%";
  try { op = getComputedStyle(vid).objectPosition || op; } catch (e) {}
  const parts = op.trim().split(/\s+/);
  const axis = (token, container, content) => {
    if (!token) return (container - content) / 2;
    if (token.endsWith("%")) return (container - content) * (parseFloat(token) / 100);
    if (token.endsWith("px")) return parseFloat(token);
    return (container - content) / 2;
  };
  return { x: axis(parts[0], cw, w), y: axis(parts[1], ch, h), w, h };
}

export function placePauseIcon(card) {
  const ico = card ? card.querySelector(".pause-ico") : null;
  if (!ico) return;
  const r = videoContentRect(card);
  ico.style.left = (r.x + r.w / 2) + "px";
  ico.style.top = (r.y + r.h / 2) + "px";
}

export function syncPlayState(card) {
  const vid = card.querySelector("video");
  const fab = card.querySelector(".fab");
  const ico = card.querySelector(".pause-ico");
  const active = Number(card.dataset.index) === state.activeIndex;
  if (fab) fab.style.opacity = vid.paused ? "0.55" : "1";
  const show = vid.paused && active;
  card.classList.toggle("is-paused", show);
  if (ico) {
    if (show) placePauseIcon(card);
    ico.hidden = !show;
  }
}

/* ---------------- Landscape layout / fullscreen ---------------- */
/* Landscape videos in portrait orientation: lift by an eighth of their rendered height on top of
   the base 42% offset, and show a 全屏观看 button under the picture.
   Landscape devices keep the original layout. */
export function portraitDevice() {
  return window.innerHeight >= window.innerWidth;
}

export function updateLandscapeLayout(card) {
  const vid = card && card.querySelector("video");
  const fsBtn = card && card.querySelector(".card-fs");
  if (!vid) return;
  const landscapeVideo = card.classList.contains("landscape");
  if (!landscapeVideo || !portraitDevice()) {
    vid.style.objectPosition = "";
    if (fsBtn) fsBtn.hidden = true;
    placePauseIcon(card);
    return;
  }
  const cw = card.clientWidth, ch = card.clientHeight;
  const vw = vid.videoWidth, vh = vid.videoHeight;
  if (!cw || !ch || !vw || !vh) return;
  const scale = Math.min(cw / vw, ch / vh);
  const h = vh * scale;
  const gap = Math.max(0, ch - h);
  // Base object-position is 50% 42%; lift an extra eighth of the picture height (gentler than before).
  const top = Math.max(0, gap * 0.42 - h / 8);
  vid.style.objectPosition = `50% ${Math.round(top)}px`;
  if (fsBtn) {
    fsBtn.hidden = false;
    fsBtn.style.top = Math.round(Math.min(ch - 46, top + h + 14)) + "px";
  }
  placePauseIcon(card);
}

export function refreshLandscapeLayouts() {
  document.querySelectorAll(".card").forEach((c) => {
    updateLandscapeLayout(c);
  });
}

/* Fullscreen landscape playback of one video. Keeps looping so it never scrolls to the next
   (possibly portrait) video. */
/* Clears the landscape-fullscreen lock. Every entry path (browser refusal, iOS native player
   dismissal, WebView without the API) must reach this, or scrolling and keyboard paging stay
   dead for the rest of the session. */
export function resetLandscapeFs() {
  if (!state.landscapeFsCard) return;
  state.landscapeFsCard = null;
  try { if (screen.orientation && screen.orientation.unlock) screen.orientation.unlock(); } catch (e) { /* ignore */ }
  applyLoop();
  refreshLandscapeLayouts();
}

export function enterLandscapeFullscreen(card, vid) {
  if (!card || !vid) return;
  state.landscapeFsCard = card;
  vid.loop = true;
  const target = card.requestFullscreen ? card : vid;
  if (target.requestFullscreen) {
    try {
      const p = target.requestFullscreen({ navigationUI: "hide" });
      if (p && p.then) p.then(() => playWithFallback(vid)).catch(() => resetLandscapeFs());
    } catch (e) {
      resetLandscapeFs();
      return;
    }
  } else if (typeof vid.webkitEnterFullscreen === "function") {
    // iOS plays the native player instead of fullscreening the page: no fullscreenchange fires,
    // the native end event is the only signal that the lock must be released.
    vid.addEventListener("webkitendfullscreen", () => resetLandscapeFs(), { once: true });
    try { vid.webkitEnterFullscreen(); } catch (e) { resetLandscapeFs(); return; }
  } else {
    resetLandscapeFs();
    return;
  }
  try {
    if (screen.orientation && screen.orientation.lock) {
      const p = screen.orientation.lock("landscape");
      if (p && p.catch) p.catch(() => {});
    }
  } catch (e) { /* orientation lock may be unavailable */ }
  playWithFallback(vid);
}

window.addEventListener("resize", refreshLandscapeLayouts);
window.addEventListener("orientationchange", () => setTimeout(refreshLandscapeLayouts, 120));

document.addEventListener("fullscreenchange", () => {
  const fe = document.fullscreenElement;
  if (state.landscapeFsCard) {
    const card = state.landscapeFsCard;
    const target = card.requestFullscreen ? card : card.querySelector("video");
    if (fe !== target && fe !== card) resetLandscapeFs();
  }
  if (!fe) {
    if (STPrefs.get().immersive) {
      STPrefs.set({ immersive: false });
      if (state.sideOpen) renderSide();
    }
  }
});
