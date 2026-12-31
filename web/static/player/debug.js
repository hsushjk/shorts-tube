/* Debug overlay: media probe, decoder capabilities, per-card diagnostics. */
import { pad2, fmtClock, state } from "../app-core.js";

/* ---------------- Debug overlay ---------------- */
export const probeCache = new Map();
/* The interval id is mutable; a live `export let` cannot be reassigned from outside the
   declaring module under ES module semantics, so it lives on an object with accessors. */
export const debugState = { timer: null };
export function getDebugTimer() { return debugState.timer; }
export function setDebugTimer(timer) { debugState.timer = timer; }

export function dbgSid() {
  try {
    const c = sessionStorage.getItem("st_cid");
    if (c) return c.slice(0, 8).toUpperCase();
  } catch { /* ignore */ }
  if (!dbgSid.v) dbgSid.v = Math.random().toString(36).slice(2, 8).toUpperCase();
  return dbgSid.v;
}

export function tzOffset() {
  const off = -new Date().getTimezoneOffset();
  const sign = off >= 0 ? "+" : "-";
  const a = Math.abs(off);
  return `${sign}${pad2(Math.floor(a / 60))}${pad2(a % 60)}`;
}

export function uaKernel(ua) {
  const m = ua.match(/Edg\/[\d.]+/) || ua.match(/Chrome\/[\d.]+/) || ua.match(/Firefox\/[\d.]+/) || ua.match(/Version\/[\d.]+(?=.*Safari)/);
  return m ? m[0] : ua.slice(0, 24);
}

export function fmtBytes(n) {
  if (!n || n < 0) return "0 B";
  if (n < 1024) return n + " B";
  if (n < 1024 * 1024) return (n / 1024).toFixed(1) + " KB";
  return (n / 1024 / 1024).toFixed(2) + " MB";
}

export function probeBytes(buf) {
  const b = new Uint8Array(buf);
  const s = new TextDecoder("latin1").decode(b);
  let vc = "—", ac = "—", color = "—";
  const mv = s.match(/(avc1|avc3|hvc1|hev1|av01|vp09|vp08)/);
  if (mv) {
    const t = mv[1];
    vc = t === "avc1" || t === "avc3" ? "H.264" : t === "hvc1" || t === "hev1" ? "HEVC" : t === "av01" ? "AV1" : t === "vp09" ? "VP9" : "VP8";
  } else if (s.includes("V_VP9")) vc = "VP9";
  else if (s.includes("V_VP8")) vc = "VP8";
  else if (s.includes("V_AV1")) vc = "AV1";
  let ch = 0, rate = 0;
  const ma = s.match(/(mp4a|Opus|opus|ac-3|ec-3|flac|A_OPUS|A_AAC)/);
  if (ma) {
    const t = ma[1].toLowerCase();
    ac = t === "mp4a" || t === "a_aac" ? "AAC" : t === "opus" || t === "a_opus" ? "Opus" : t === "ac-3" ? "AC-3" : t === "ec-3" ? "E-AC-3" : t === "flac" ? "FLAC" : "—";
    if (t === "mp4a") {
      const mi = s.indexOf("mp4a");
      if (mi >= 0 && mi + 32 < b.length) {
        ch = (b[mi + 20] << 8) | b[mi + 21];
        const sr = ((b[mi + 28] << 24) | (b[mi + 29] << 16) | (b[mi + 30] << 8) | b[mi + 31]) >>> 0;
        rate = Math.round(sr / 65536);
      }
    }
  }
  let bits = "";
  if (vc === "H.264") {
    const ai = s.indexOf("avcC");
    if (ai >= 0 && ai + 6 < b.length) {
      const p = b[ai + 5];
      bits = p === 110 ? "10bit" : p === 100 || p === 122 || p === 244 || p === 66 || p === 77 ? "8bit" : "";
    }
  } else if (vc === "HEVC") {
    const hi = s.indexOf("hvcC");
    if (hi >= 0 && hi + 25 < b.length) bits = ((b[hi + 21] & 0x07) + 8) + "bit";
  }
  const nc = s.indexOf("nclx");
  if (nc >= 0 && nc + 12 < b.length) {
    const prim = (b[nc + 4] << 8) | b[nc + 5];
    const trc = (b[nc + 6] << 8) | b[nc + 7];
    const primName = prim === 1 ? "bt709" : prim === 9 ? "bt2020" : prim === 5 || prim === 6 ? "bt601" : "unk";
    const trcName = trc === 1 ? "SDR" : trc === 16 ? "HDR10(PQ)" : trc === 18 ? "HLG" : trc === 13 ? "sRGB" : "unk";
    if (!bits) bits = trc === 16 || trc === 18 ? "10bit" : "8bit";
    color = `${primName} / ${bits} / ${trcName}`;
  } else if (bits) {
    color = `— / ${bits} / —`;
  }
  return { vc, ac, color, ch, rate };
}

export function probeDecoder(v, info) {
  const ext = (v.rel_path || "").toLowerCase();
  const mime = ext.endsWith(".webm") ? "video/webm" : ext.endsWith(".mov") ? "video/quicktime" : "video/mp4";
  const map = { "H.264": "avc1.42E01E", "HEVC": "hev1.1.6.L93.B0", "AV1": "av01.0.05M.08", "VP9": "vp09.00.10.08", "VP8": "vp08.00.41.08" };
  const code = map[info.vc];
  if (!code || !navigator.mediaCapabilities || !navigator.mediaCapabilities.decodingInfo) { info.dec = "本次测试不可测"; return; }
  navigator.mediaCapabilities.decodingInfo({ type: "file", video: { contentType: `${mime}; codecs="${code}"`, width: 1080, height: 1920, bitrate: 2000000, framerate: 30 } })
    .then((r) => { info.dec = r && r.supported ? (r.powerEfficient ? "硬件加速倾向" : "软件解码") : "不支持该组合"; if (state.debug) refreshDebugFor(v.id); })
    .catch(() => { info.dec = "本次测试不可测"; });
}

export function startProbe(v) {
  if (!v || !v.id || probeCache.has(v.id)) return probeCache.get(v.id) || null;
  probeCache.set(v.id, { pending: true });
  fetch(`/api/video/${v.id}`, { headers: { Range: "bytes=0-393215" } })
    .then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(new Error("probe failed"))))
    .then((buf) => {
      const info = probeBytes(buf);
      probeCache.set(v.id, info);
      probeDecoder(v, info);
      if (state.debug) refreshDebugFor(v.id);
    })
    .catch(() => { probeCache.set(v.id, { failed: true }); });
  return { pending: true };
}

export function refreshDebugFor(id) {
  document.querySelectorAll(".card").forEach((card) => {
    const idx = Number(card.dataset.index);
    const v = state.videos[idx];
    if (!v || v.id !== id) return;
    const vid = card.querySelector("video");
    if (vid) updateDebug(card, vid, v);
  });
}

export function syncDebug() {
  const on = state.debug;
  document.querySelectorAll(".card").forEach((card) => {
    const dbg = card.querySelector(".dbg");
    if (!dbg) return;
    dbg.hidden = !on;
    if (on) {
      const idx = Number(card.dataset.index);
      const v = state.videos[idx];
      const vid = card.querySelector("video");
      if (v) updateDebug(card, vid, v);
    }
  });
  if (debugState.timer) { clearInterval(debugState.timer); debugState.timer = null; }
  if (on) {
    debugState.timer = setInterval(() => {
      if (!state.debug) return;
      const card = document.querySelector(`.card[data-index="${state.activeIndex}"]`);
      if (!card) return;
      const idx = Number(card.dataset.index);
      const v = state.videos[idx];
      const vid = card.querySelector("video");
      if (v && vid && vid.readyState >= 1) updateDebug(card, vid, v);
    }, 1000);
  }
}

export function updateDebug(card, vid, v) {
  if (!state.debug || !v) return;
  const dbg = card.querySelector(".dbg");
  if (!dbg) return;
  dbg.hidden = false;
  const now = performance.now();
  let q = null, fps = null;
  try { q = vid && vid.getVideoPlaybackQuality ? vid.getVideoPlaybackQuality() : null; } catch { q = null; }
  if (vid && q) {
    if (!vid.__stq) vid.__stq = { total: q.totalVideoFrames, t: now, fps: 0 };
    const st = vid.__stq;
    if (now - st.t >= 400) {
      if (q.totalVideoFrames >= st.total) st.fps = (q.totalVideoFrames - st.total) / ((now - st.t) / 1000);
      st.total = q.totalVideoFrames;
      st.t = now;
    }
    fps = st.fps;
  }
  let decode = null;
  if (vid && typeof vid.requestVideoFrameCallback === "function" && !vid.__rvfc) {
    vid.__rvfc = true;
    const cb = (t, meta) => {
      if (meta && typeof meta.processingDuration === "number") vid.__decode = meta.processingDuration * 1000;
      try { vid.requestVideoFrameCallback(cb); } catch { /* ignore */ }
    };
    try { vid.requestVideoFrameCallback(cb); } catch { /* ignore */ }
  }
  if (vid && typeof vid.__decode === "number") decode = vid.__decode;
  let ahead = 0, bufEnd = 0;
  try {
    const br = vid.buffered;
    if (br && br.length) {
      for (let i = 0; i < br.length; i++) bufEnd = Math.max(bufEnd, br.end(i));
      ahead = Math.max(0, bufEnd - (vid.currentTime || 0));
    }
  } catch { /* ignore */ }
  let downBytes = 0, netKbps = null;
  try {
    const rs = performance.getEntriesByType("resource").filter((e) => e.name && e.name.indexOf(`/api/video/${v.id}`) >= 0);
    let span = 0;
    for (const e of rs) { downBytes += e.transferSize || 0; span = Math.max(span, e.duration || 0); }
    if (downBytes && span >= 1) netKbps = (downBytes * 8) / (span / 1000) / 1000;
  } catch { /* ignore */ }
  const pr = probeCache.has(v.id) ? probeCache.get(v.id) : (state.debug ? startProbe(v) : null);
  let codecLine = "—", colorLine = "—", acName = "—", chInfo = "", decInfo = "—";
  if (pr && pr.pending) codecLine = "探测中…";
  else if (pr && !pr.failed) {
    codecLine = `${pr.vc} / ${pr.ac}`;
    colorLine = pr.color;
    acName = pr.ac;
    if (pr.ch) chInfo = ` · ${pr.ch}ch/${pr.rate}Hz`;
    if (pr.dec) decInfo = pr.dec;
  }
  // The scan probe stores authoritative container/codec data; prefer it over the browser probe.
  if (v.vcodec) {
    codecLine = `${v.vcodec} / ${v.acodec || "—"} (scan)`;
    acName = v.acodec || acName;
  }
  const dur = vid && isFinite(vid.duration) ? vid.duration : 0;
  const cur = vid ? (vid.currentTime || 0) : 0;
  const avgKbps = v.size && dur > 0 ? Math.round((v.size * 8) / dur / 1000) : null;
  const vol = vid ? Math.round((vid.muted ? 0 : vid.volume) * 100) : null;
  const srcRes = v.width && v.height ? `${v.width}x${v.height}` : "—";
  const res = vid && vid.videoWidth ? `${vid.videoWidth}x${vid.videoHeight}` : srcRes;
  const cb = state.brand && state.brand.app_version ? `${state.brand.name} v${state.brand.app_version}` : (state.brand ? state.brand.name : "Shorts Tube");
  const d = new Date();
  const clock = `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}:${pad2(d.getMinutes())}:${pad2(d.getSeconds())} ${tzOffset()}`;
  dbg.textContent = [
    `id       ${v.id} · ${v.library_name} (${v.library_id})`,
    `folder   ${v.folder || "—"}`,
    `file     ${v.title}`,
    `fps      ${fps != null ? fps.toFixed(1) : "—"}${q ? ` / dropped ${q.droppedVideoFrames} of ${q.totalVideoFrames}` : ""}`,
    `viewport ${window.innerWidth}x${window.innerHeight} * ${window.devicePixelRatio || 1}`,
    `res      ${res} · scanned ${srcRes}`,
    `codec    ${codecLine}`,
    `bitrate  ${avgKbps != null ? avgKbps + " kbps (avg)" : "—"}`,
    `color    ${colorLine}`,
    `buffer   ahead ${ahead.toFixed(1)}s / total ${bufEnd.toFixed(1)}s`,
    `net      ${netKbps != null ? (netKbps / 1000).toFixed(1) + " Mbps" : "—"} · ${fmtBytes(downBytes)}`,
    `speed    ${(vid && vid.playbackRate ? vid.playbackRate : 1).toFixed(1)}x`,
    `audio    ${acName}${chInfo} · vol ${vol != null ? vol + "%" : "—"}${vid && vid.muted ? " (muted)" : ""}`,
    `subs     ${v.has_ass ? "external ASS · sync 0ms" : "none"}`,
    `decode   ${decode != null ? decode.toFixed(1) + " ms" : "—"} · decoder ${decInfo}`,
    `time     ${fmtClock(cur)} / ${fmtClock(dur)} (${cur.toFixed(1)}s)`,
    `clock    ${clock}`,
    `session  ${dbgSid()}-${v.id} · kernel ${uaKernel(navigator.userAgent || "")}`,
    `client   ${cb} · <video> MediaElement`,
  ].join("\n");
}
