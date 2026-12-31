/* Watch progress: local and server-side persistence, resume position. */
import { STPrefs, api, state } from "../app-core.js";

/* ---------------- Resume playback ---------------- */
export const localProgKey = "st_progress";
export const progTimers = new Map();
// "account:video" keys known to have a resume position this session (cleared only if progress exists).
export const progKnown = new Set();
export const progKey = (v) => `${state.me ? state.me.id : 0}:${v.id}`;

export function localProgMap() {
  try {
    const m = JSON.parse(localStorage.getItem(localProgKey) || "{}");
    return m && typeof m === "object" ? m : {};
  } catch { return {}; }
}

export function localProgGet(id) {
  const p = localProgMap()[id];
  return p && typeof p.pos === "number" && isFinite(p.pos) ? p.pos : null;
}

export function localProgSet(id, pos, dur) {
  try {
    const m = localProgMap();
    if (pos == null) delete m[id];
    else m[id] = { pos: +pos.toFixed(1), dur: +dur.toFixed(1) };
    localStorage.setItem(localProgKey, JSON.stringify(m));
  } catch { /* ignore */ }
}

export function saveProgress(vid, v, immediate = false) {
  if (!v || !vid) return;
  if (STPrefs.get().incognito) return; // Incognito browsing does not record progress
  const dur = vid.duration;
  if (!isFinite(dur) || dur <= 0) return;
  const pos = vid.currentTime || 0;
  const edge = pos < 2 || pos > dur - 2;
  if (state.me) {
    if (edge) {
      // Restarting from the beginning or reaching the end clears the stored position so the next open starts fresh.
      const key = progKey(v);
      const known = progKnown.has(key) || (v.position != null && v.position > 2);
      if (!known) return;
      progKnown.delete(key);
      if (v.position != null) v.position = null;
      if (progTimers.has(v.id)) { clearTimeout(progTimers.get(v.id)); progTimers.delete(v.id); }
      api("/api/progress", { method: "POST", body: JSON.stringify({ media_id: v.id, position: 0, duration: dur }) }).catch(() => {});
      return;
    }
    progKnown.add(progKey(v));
    if (progTimers.has(v.id)) clearTimeout(progTimers.get(v.id));
    const send = () => api("/api/progress", { method: "POST", body: JSON.stringify({ media_id: v.id, position: pos, duration: dur }) }).catch(() => {});
    if (immediate) {
      progTimers.delete(v.id);
      send();
    } else {
      progTimers.set(v.id, setTimeout(() => { progTimers.delete(v.id); send(); }, 1200));
    }
  } else if (edge) {
    if (localProgGet(v.id) != null) localProgSet(v.id, null);
  } else {
    localProgSet(v.id, pos, dur);
  }
}

export function applyResume(card, vid, v) {
  if (card.dataset.resumed) return;
  card.dataset.resumed = "1";
  let p = null;
  if (v.position != null && isFinite(v.position)) p = v.position;
  else if (!state.me) p = localProgGet(v.id);
  if (p == null || p <= 2) return;
  const dur = vid.duration;
  if (isFinite(dur) && dur > 0 && p >= dur - 2) return;
  if (state.me) progKnown.add(progKey(v));
  try { vid.currentTime = p; } catch { /* ignore */ }
}
