/* Subtitle tracks and danmaku wiring for ASS / SRT / VTT sidecars. */
import { STPrefs, state } from "../app-core.js";
import { attachDanmaku, clearDmCard } from "../app-ass.js";

/* ---------------- Subtitles / multiple ASS tracks ---------------- */
export function applyTracks(card, vid, v) {
  const subs = v.subs || [];
  const sel = card.dataset.trackSel || "";
  const on = !!STPrefs.get().danmaku;
  const key = sel + "|" + (on ? 1 : 0) + "|" + subs.map((t) => t.size || 0).join(",") + "|" + (v.has_ass ? 1 : 0);
  if (card.dataset.trackKey === key) return;
  card.dataset.trackKey = key;
  clearDmCard(card);
  card.querySelectorAll("track").forEach((t) => t.remove());
  if (sel === "-1") return;
  if (!subs.length) {
    // Legacy data (no subs field in the index): fall back to a same-name .ass file.
    if (v.has_ass && on) attachDanmaku(card, vid, v.id);
    return;
  }
  if (sel === "") {
    // Auto: every ASS track is danmaku and may be layered (one ASS per language / one per effect
    // layer), so keep attaching all of them exactly like before. Only when the video has no ASS
    // at all do we fall back to a native SRT/VTT sidecar, richest first.
    const assTracks = subs.map((t, i) => ({ t, i })).filter(({ t }) => t.kind === "ass");
    if (assTracks.length) {
      if (on) assTracks.forEach(({ i }) => attachDanmaku(card, vid, v.id, i));
      return;
    }
    const natives = subs
      .map((t, i) => ({ t, i }))
      .sort((a, b) => (b.t.size || 0) - (a.t.size || 0));
    let k = 0;
    const tryNext = () => {
      const cur = natives[k++];
      if (!cur) return;
      if (card.dataset.trackKey !== key) return; // superseded by a newer applyTracks call
      attachNativeSub(card, vid, v, cur.i, cur.t, tryNext);
    };
    tryNext();
    return;
  }
  const idx = Number(sel);
  const t = subs[idx];
  if (!t) return;
  if (t.kind === "ass") {
    if (on) attachDanmaku(card, vid, v.id, idx);
  } else {
    attachNativeSub(card, vid, v, idx, t, null);
  }
}

/* Adds one SRT/VTT track as a native <track>; `onFail` is called if the file cannot load. */
export function attachNativeSub(card, vid, v, idx, t, onFail) {
  const el = document.createElement("track");
  el.kind = "subtitles";
  el.label = t.label || t.kind;
  el.srclang = t.label || "und";
  el.src = `/api/sub/${v.id}/${idx}`;
  el.default = true;
  if (onFail) el.addEventListener("error", () => { el.remove(); onFail(); }, { once: true });
  vid.appendChild(el);
  try { el.track.mode = "showing"; } catch { /* ignore */ }
}

export function refreshTracksAll() {
  document.querySelectorAll(".card").forEach((card) => {
    const idx = Number(card.dataset.index);
    const v = state.videos[idx];
    const vid = card.querySelector("video");
    if (v && vid && card.dataset.loaded) applyTracks(card, vid, v);
  });
}
