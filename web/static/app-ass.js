/* ASS danmaku parser and renderer. */
import { t } from "./i18n.js";
import { $, STPrefs, api } from "./app-core.js";



/* ---------------- Danmaku (ASS renderer) ---------------- */
export const assCache = new Map();
export const dmCards = new Set();

export function assTimeToSec(s) {
  const m = String(s).trim().match(/^(\d+):(\d{1,2}):(\d{1,2})[.:](\d{1,2})$/);
  if (!m) return NaN;
  return +m[1] * 3600 + +m[2] * 60 + +m[3] + +m[4].padEnd(2, "0") / 100;
}

export function parseAss(text) {
  const events = [];
  let playResX = 1920, playResY = 1080, defFs = 40;
  let fmt = null, section = "";
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith(";")) continue;
    if (line.startsWith("[")) { section = line.toLowerCase(); continue; }
    if (section.startsWith("[script info")) {
      let m = line.match(/^PlayResX:\s*(\d+)/i); if (m) playResX = +m[1];
      m = line.match(/^PlayResY:\s*(\d+)/i); if (m) playResY = +m[1];
    } else if (section.startsWith("[v4+ styles")) {
      if (/^Style:/i.test(line)) {
        const fs = line.split(",")[2];
        if (fs && !isNaN(+fs.trim())) defFs = +fs.trim();
      }
    } else if (section.startsWith("[events")) {
      if (/^Format:/i.test(line)) {
        fmt = line.replace(/^Format:\s*/i, "").split(",").map((x) => x.trim().toLowerCase());
      } else if (/^Dialogue:/i.test(line)) {
        const parts = line.replace(/^Dialogue:\s*/i, "").split(",");
        if (parts.length < 10) continue;
        const head = parts.slice(0, 9);
        const rawText = parts.slice(9).join(",");
        const names = fmt || ["layer", "start", "end", "style", "name", "marginl", "marginr", "marginv", "effect"];
        const get = (n) => { const i = names.indexOf(n); return i >= 0 && i < 9 ? head[i] : ""; };
        const start = assTimeToSec(get("start"));
        const end = assTimeToSec(get("end"));
        if (isNaN(start) || isNaN(end) || end <= start) continue;
        if (/\{\\p\d/.test(rawText)) continue;
        const content = rawText.replace(/\{[^}]*\}/g, "").replace(/\\[Nn]/g, " ").trim();
        if (!content) continue;
        const mv = rawText.match(/\\move\(\s*([\d.-]+)\s*,\s*([\d.-]+)\s*,\s*([\d.-]+)\s*,\s*([\d.-]+)/);
        const an = rawText.match(/\\an(\d)/);
        const fs = rawText.match(/\\fs(\d+)/);
        const cM = rawText.match(/\\(?:1c|c|3c)&H([0-9A-Fa-f]{2,8})&?/i);
        let color = "";
        if (cM) {
          const h = cM[1].slice(-6).padStart(6, "0");   // &HAABBGGRR -> BBGGRR
          const b = parseInt(h.slice(0, 2), 16);
          const g = parseInt(h.slice(2, 4), 16);
          const rr = parseInt(h.slice(4, 6), 16);
          color = `rgb(${rr},${g},${b})`;
          if (h === "000000") color = "";                // Outline color, not the fill color
        }
        events.push({
          start, end, text: content,
          move: mv ? { x1: +mv[1], y1: +mv[2], x2: +mv[3], y2: +mv[4] } : null,
          an: an ? +an[1] : null,
          fs: fs ? +fs[1] : null,
          color,
          style: (get("style") || "").toLowerCase(),
        });
      }
    }
  }
  events.sort((a, b) => a.start - b.start);
  return { events, playResX, playResY, defFs };
}

export function clearDmCard(card) {
  for (const s of Array.from(dmCards)) {
    if (s.card === card) {
      s.items.forEach((it) => it.el.remove());
      dmCards.delete(s);
    }
  }
}

export function attachDanmaku(card, vid, mediaId, track = 0) {
  const layer = card.querySelector(".dm-layer");
  if (!layer) return;
  dmCards.add({ card, vid, layer, mediaId, track, ev: null, fetched: false, spawnIdx: 0, items: [], lastT: -1, laneBusy: new Map() });
}

export const assFailAt = new Map(); // key -> timestamp of last failed fetch; retry after 30s

export async function fetchAss(mediaId, track = 0) {
  const key = track ? `${mediaId}:${track}` : `${mediaId}`;
  if (assCache.has(key)) return assCache.get(key);
  const failed = assFailAt.get(key);
  if (failed && Date.now() - failed < 30000) return null;
  let parsed = null;
  try {
    const url = track ? `/api/ass/${mediaId}?track=${track}` : `/api/ass/${mediaId}`;
    const r = await fetch(url, { credentials: "same-origin" });
    if (r.ok) parsed = parseAss(await r.text());
  } catch { /* no danmaku or network error: fail silently */ }
  if (parsed) {
    assCache.set(key, parsed);
    assFailAt.delete(key);
  } else {
    assFailAt.set(key, Date.now()); // transient failure (e.g. the request lost a race): allow a retry later
  }
  return parsed;
}

export function dmAnchorCss(an) {
  switch (an) {
    case 8: case 4: case 6: return " translate(-50%, 0)";
    case 2: case 1: case 3: return " translate(-50%, -100%)";
    default: return " translate(-50%, -50%)";
  }
}

export function dmSafeBottom(s, H) {
  // The bottom info block (category chip + title) is a safe area: video may
  // extend behind it, but danmaku must stay above it.
  const now = performance.now ? performance.now() : Date.now();
  if (s.safeH === H && s.safeAt != null && now - s.safeAt < 600) return s.safeBottom || 0;
  s.safeH = H;
  s.safeAt = now;
  let safe = 26; // progress bar (1.4rem) + breathing room
  const info = s.card.querySelector(".card-info");
  if (info) {
    const cr = s.card.getBoundingClientRect();
    const ir = info.getBoundingClientRect();
    if (ir.height > 0) safe = Math.max(safe, cr.bottom - ir.top + 8);
  }
  s.safeBottom = Math.max(0, Math.min(safe, H - 60));
  return s.safeBottom;
}

export function dmSpawn(s, e, t) {
  const el = document.createElement("div");
  el.className = "dm-el";
  el.textContent = e.text;
  const W = s.layer.clientWidth || 400;
  const H = s.layer.clientHeight || 600;
  const sx = W / (s.ev.playResX || 1920);
  const sy = H / (s.ev.playResY || 1080);
  const dmBig = STPrefs.get().dmSize === "large";
  const fs = dmBig ? Math.max(12, Math.min(38, (e.fs || s.ev.defFs) * sx * 1.5)) : Math.max(10, Math.min(26, (e.fs || s.ev.defFs) * sx * 1.2));
  el.style.fontSize = fs.toFixed(1) + "px";
  if (e.color) el.style.color = e.color;

  // Lane allocation: at most one comment per row within a short interval to avoid overlap.
  const laneH = Math.max(fs * 1.45, 16);
  const maxY = Math.max(laneH, H - dmSafeBottom(s, H));
  const maxLanes = Math.max(1, Math.floor(maxY / laneH) - 1);
  let laneY = null;
  if (e.move) {
    let lane = Math.round((e.move.y1 * sy) / laneH);
    if (!isFinite(lane) || lane < 0) lane = 0;
    // Rescale the source row proportionally into the rows that remain above the
    // safe area, then take the nearest free row (alternating up/down) so crowded
    // comments stack instead of overlapping.
    const fullLanes = Math.max(2, Math.round(H / laneH));
    if (lane > fullLanes - 1) lane = fullLanes - 1;
    lane = Math.round((lane * (maxLanes - 1)) / (fullLanes - 1));
    const want = lane;
    for (let d = 0; d < maxLanes; d++) {
      const cand = d % 2 === 0 ? want - d / 2 : want + (d + 1) / 2;
      if (cand >= 0 && cand < maxLanes && (s.laneBusy.get(cand) || 0) <= t) { lane = cand; break; }
    }
    s.laneBusy.set(lane, t + 1.15);
    laneY = Math.min(maxY - laneH, lane * laneH);
  }

  s.layer.appendChild(el);
  s.items.push({ e, el, start: e.start, end: e.end, w: 0, laneY });
}

export function dmTick() {
  // Schedule the next frame first: every early return below (hidden tab, no danmaku card) must
  // not kill the loop, otherwise danmaku stops for good after the first empty frame.
  requestAnimationFrame(dmTick);
  // Skip entirely while the tab is hidden or no card has danmaku attached: the old loop burned
  // 60fps of CPU in the background on every open tab.
  if (document.visibilityState === "hidden" || dmCards.size === 0) return;
  for (const s of dmCards) {
    if (!s.card.isConnected) {
      s.items.forEach((it) => it.el.remove());
      dmCards.delete(s);
      continue;
    }
    if (!STPrefs.get().danmaku) {
      if (s.items.length) { s.items.forEach((it) => it.el.remove()); s.items = []; s.lastT = -1; }
      continue;
    }
    if (!s.fetched && !s.vid.paused && s.vid.readyState >= 2) {
      s.fetched = true;
      fetchAss(s.mediaId, s.track).then((ev) => { s.ev = ev; if (!ev) s.fetched = false; });
    }
    if (!s.ev || !s.ev.events || !s.ev.events.length) continue;
    if (s.vid.paused) {
      // Paused cards keep their .dm-el nodes forever otherwise: the infinite feed would leak a
      // layer's worth of DOM for every video the user skimmed past.
      if (s.items.length) {
        s.items.forEach((it) => it.el.remove());
        s.items = [];
        s.lastT = -1;
      }
      continue;
    }
    const t = s.vid.currentTime;
    if (Math.abs(t - s.lastT) > 1.2) {
      s.items.forEach((it) => it.el.remove());
      s.items = [];
      s.laneBusy.clear();
      const evs = s.ev.events;
      let lo = 0, hi = evs.length;
      while (lo < hi) { const mid = (lo + hi) >> 1; if (evs[mid].start < t) lo = mid + 1; else hi = mid; }
      s.spawnIdx = lo;
    }
    s.lastT = t;
    const evs = s.ev.events;
    while (s.spawnIdx < evs.length && evs[s.spawnIdx].start <= t) {
      const e = evs[s.spawnIdx++];
      if (t < e.end && s.items.length < 60) dmSpawn(s, e, t);
    }
    const W = s.layer.clientWidth, H = s.layer.clientHeight;
    const safeBottom = dmSafeBottom(s, H);
    const maxY = Math.max(20, H - safeBottom);
    const sx = W / (s.ev.playResX || 1920);
    const sy = H / (s.ev.playResY || 1080);
    for (let i = s.items.length - 1; i >= 0; i--) {
      const it = s.items[i];
      const p = (t - it.start) / (it.end - it.start);
      if (p >= 1 || p < 0) { it.el.remove(); s.items.splice(i, 1); continue; }
      const e = it.e;
      const fs = parseFloat(it.el.style.fontSize) || 20;
      if (e.move) {
        const x = (e.move.x1 + (e.move.x2 - e.move.x1) * p) * sx;
        const y = it.laneY != null ? it.laneY : (e.move.y1 + (e.move.y2 - e.move.y1) * p) * sy;
        it.el.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px)` + dmAnchorCss(e.an || 5);
      } else if (e.an === 8 || e.an === 4 || e.an === 6 || e.style.includes("top")) {
        const lane = (it.start | 0) % 4;
        it.el.style.transform = `translate(${(W / 2).toFixed(0)}px, ${(8 + lane * fs * 1.35).toFixed(1)}px) translate(-50%, 0)`;
      } else if (e.an === 2 || e.an === 1 || e.an === 3 || e.style.includes("bot")) {
        const lane = (it.start | 0) % 3;
        // Stack bottom-anchored comments upwards from the safe-area boundary.
        const by = Math.max(fs * 1.2, maxY - lane * fs * 1.35);
        it.el.style.transform = `translate(${(W / 2).toFixed(0)}px, ${by.toFixed(1)}px) translate(-50%, -100%)`;
      } else {
        if (!it.w) it.w = it.el.offsetWidth || 200;
        const x = W - (W + it.w) * p;
        const maxLane = Math.max(1, Math.floor((maxY - 6) / (fs * 1.35)));
        const lane = (it.start | 0) % maxLane;
        it.el.style.transform = `translate(${x.toFixed(1)}px, ${(6 + lane * fs * 1.35).toFixed(1)}px)`;
      }
    }
  }
  // (next frame was scheduled at the top)
}
requestAnimationFrame(dmTick);
