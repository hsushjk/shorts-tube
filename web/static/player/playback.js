/* Playback controls: sound/mute/rate/loop, capsule state, immersive fullscreen. */
import { $, ICON, STPrefs, state, svg } from "../app-core.js";

/* Desired sound state; autoMuted = temporarily muted by browser autoplay policy (not persisted). */
export function isSoundOn() { return !!STPrefs.get().sound && !state.autoMuted; }

export function playWithFallback(vid) {
  if (!vid.currentSrc && !vid.src) return; // Source not attached yet (lazy loading)
  const want = !!STPrefs.get().sound;
  vid.muted = !want;
  const p = vid.play();
  if (p && p.then) {
    p.then(() => {
      if (want && state.autoMuted) { state.autoMuted = false; syncCapsules(); }
    }).catch(() => {
      if (!vid.muted) {
        state.autoMuted = true;
        vid.muted = true;
        syncCapsules();
        vid.play().catch(() => {});
      }
    });
  }
}

export function recoverSoundOnGesture(e) {
  if (!state.autoMuted || !STPrefs.get().sound) return;
  if (e && e.target && e.target.closest && e.target.closest('.cap-btn[data-act="mute"]')) return;
  state.autoMuted = false;
  const card = $("feedInner").children[state.activeIndex];
  const v = card && card.querySelector("video");
  if (v) {
    v.muted = false;
    if (v.paused) playWithFallback(v);
    else v.play().catch(() => { state.autoMuted = true; v.muted = true; syncCapsules(); });
  }
  syncCapsules();
}

export function applyMute() {
  const sound = !!STPrefs.get().sound;
  if (sound) state.autoMuted = false;
  document.querySelectorAll(".card video").forEach((v) => { v.muted = !sound; });
}

export function applyRate() {
  const rate = STPrefs.get().rate || 1;
  document.querySelectorAll(".card video").forEach((v) => { v.playbackRate = rate; });
}

/* Whether the active video loops; when off, finishing a video scrolls to the next one. */
export function applyLoop() {
  const loop = !!STPrefs.get().loop;
  document.querySelectorAll(".card video").forEach((v) => { v.loop = loop; });
}

export function syncCapsules() {
  const p = STPrefs.get();
  document.querySelectorAll(".card").forEach((card) => {
    const id = Number(card.dataset.id);
    const like = card.querySelector('.cap-btn[data-act="like"]');
    if (like) like.classList.toggle("on", state.likeSet.has(id));
    const dm = card.querySelector('.cap-btn[data-act="dm"]');
    if (dm) dm.classList.toggle("on", p.danmaku);
    const mute = card.querySelector('.cap-btn[data-act="mute"]');
    if (mute) {
      const on = isSoundOn();
      const iconHost = mute.querySelector(".cap-ico");
      if (iconHost) iconHost.innerHTML = svg(on ? ICON.sound : ICON.mute);
      mute.classList.toggle("on", !on);
    }
    const rate = card.querySelector('.cap-btn[data-act="rate"]');
    if (rate) {
      const val = rate.querySelector(".cap-rate-val");
      const txt = "x" + (Number.isInteger(p.rate) ? p.rate : p.rate.toFixed(1));
      if (val) val.textContent = txt;
    }
    const tr = card.querySelector('.cap-btn[data-act="track"]');
    if (tr) {
      const sel = card.dataset.trackSel || "";
      tr.classList.toggle("on", sel !== "-1" && (sel !== "" || p.danmaku));
    }
  });
}

/* Immersive mode is plain fullscreen (like F11): no interface chrome is hidden. */
export function applyImmersiveExtra() { /* fullscreen needs a user gesture; nothing to restore on load */ }

export async function applyImmersive(on) {
  if (on) {
    try {
      if (!document.fullscreenElement && document.documentElement.requestFullscreen) {
        await document.documentElement.requestFullscreen({ navigationUI: "hide" });
      }
    } catch (e) { /* fullscreen may be blocked without a gesture */ }
  } else {
    try {
      if (document.fullscreenElement && document.exitFullscreen) await document.exitFullscreen();
    } catch (e) { /* ignore */ }
  }
}
