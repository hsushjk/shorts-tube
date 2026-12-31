/* Player: feed rendering, playback, subtitles, danmaku wiring, debug overlay. */
import { t } from "./i18n.js";
import { $, ICON, STPrefs, api, escapeHtml, fmtClock, hooks, pad2, refreshSideNums, renderSide, scrollBy, state, svg, toast } from "./app-core.js";
import { attachDanmaku, clearDmCard, dmCards } from "./app-ass.js";



/* ---------------- Feed ---------------- */
export async function loadFeed(reset = false) {
  // A reset always preempts an in-flight request (stale responses are discarded by token);
  // regular page loads are ignored while loading.
  if (!reset && state.loading) return;
  const token = ++state.feedToken;
  state.loading = true;
  try {
    if (reset) {
      state.videos = [];
      state.activeIndex = -1;
      state.seed = 0;
      state.feedCursor = null;
      state.feedStale = false;
      $("feedInner").innerHTML = "";
      if (pauseRO) pauseRO.disconnect();
      dmCards.clear();
      $("feedScroll").scrollTop = 0;
    }
    const qs = new URLSearchParams({ limit: "24" });
    if (state.catPath) qs.set("library", state.catPath);
    if (!reset && state.seed) {
      qs.set("seed", String(state.seed));
      if (state.feedCursor) qs.set("cursor", state.feedCursor);
    }
    const data = await api("/api/feed?" + qs.toString());
    if (token !== state.feedToken) return; // superseded by a newer reset
    state.seed = data.seed || 0;
    state.feedCursor = data.next_cursor || null;
    const videos = data.videos || [];
    if (state.videos.length === 0 && videos.length === 0) {
      showFeedEmpty(!state.catPath ? "媒体库里还没有视频。<br>在管理页里点「扫描媒体库」建立索引。" : "这个分区下没有视频。");
      return;
    }
    $("feedEmpty").hidden = true;
    appendVideos(videos);
    ensurePlaying();
    maybePrefetch();
  } catch (e) {
    if (token === state.feedToken) toast(e.message || "加载失败");
  } finally {
    if (token === state.feedToken) state.loading = false;
  }
}

export function showFeedEmpty(html) {
  const el = $("feedEmpty");
  el.innerHTML = html;
  el.hidden = false;
}

export function appendVideos(videos) {
  const inner = $("feedInner");
  const seen = new Set(state.videos.map((x) => x.id));
  videos.forEach((v) => {
    if (seen.has(v.id)) return;
    seen.add(v.id);
    state.videos.push(v);
    inner.appendChild(buildCard(v, state.videos.length - 1));
  });
}

export function buildCard(v, index) {
  const p = STPrefs.get();
  const card = document.createElement("article");
  card.className = "card";
  card.dataset.index = String(index);
  card.dataset.id = String(v.id);
  card.dataset.trackSel = "";

  const vid = document.createElement("video");
  vid.setAttribute("playsinline", "");
  vid.loop = !!p.loop;
  vid.preload = "none";
  vid.muted = !isSoundOn();
  vid.playbackRate = p.rate;
  card.appendChild(vid);

  const layer = document.createElement("div");
  layer.className = "dm-layer";
  card.appendChild(layer);

  const status = document.createElement("div");
  status.className = "card-status";
  status.hidden = true;
  card.appendChild(status);

  const info = document.createElement("div");
  info.className = "card-info";
  const cat = v.library_name || "其他";
  info.innerHTML = `<span class="chip-cat">${escapeHtml(cat)}</span><h2 class="card-title">${escapeHtml(v.title)}</h2>`;
  card.appendChild(info);

  const pico = document.createElement("div");
  pico.className = "pause-ico";
  pico.hidden = true;
  pico.innerHTML = svg('<path d="M9 5.5v13M15 5.5v13"/>');
  card.appendChild(pico);

  const fab = document.createElement("button");
  fab.className = "fab";
  fab.setAttribute("aria-label", "更多");
  fab.innerHTML = svg(ICON.dots, "dot");
  card.appendChild(fab);

  const capsule = document.createElement("div");
  capsule.className = "capsule";
  capsule.hidden = true;
  const hasSubs = !!(v.subs && v.subs.length);
  // The subtitles button appears only for multiple tracks or non-ASS (SRT/VTT) subtitles;
  // a single ASS track is controlled by the danmaku toggle.
  const showTrack = hasSubs && (v.subs.length > 1 || v.subs.some((t) => t.kind !== "ass"));
  // Row layout like the reference: button name on the left, icon on the right.
  const capItem = (act, label, iconHtml, extraClass = "") =>
    `<button class="cap-btn${extraClass}" data-act="${act}" aria-label="${label}"><span class="cap-label">${label}</span>${iconHtml}</button>`;
  capsule.innerHTML = `
    ${capItem("download", "下载", svg(ICON.down))}
    ${capItem("like", "收藏", svg(ICON.heart))}
    ${capItem("dm", "弹幕", svg(ICON.dm))}
    ${showTrack ? capItem("track", "字幕", svg(ICON.sub)) : ""}
    ${capItem("rate", "倍速", `<span class="cap-rate-val">x1</span>`, " rate")}
    ${capItem("mute", "声音", `<span class="cap-ico">${svg(ICON.sound)}</span>`)}`;
  card.appendChild(capsule);

  const prog = document.createElement("div");
  prog.className = "prog";
  prog.innerHTML = `<div class="prog-time">00:00 / 00:00</div><div class="prog-track"><i></i></div>`;
  card.appendChild(prog);

  const fsBtn = document.createElement("button");
  fsBtn.className = "card-fs";
  fsBtn.type = "button";
  fsBtn.hidden = true;
  fsBtn.innerHTML = `${svg(ICON.expand)}<span>全屏观看</span>`;
  card.appendChild(fsBtn);

  const dbg = document.createElement("div");
  dbg.className = "dbg";
  dbg.hidden = true;
  card.appendChild(dbg);

  wireCard(card, vid, v);
  if (pauseRO) pauseRO.observe(card);
  return card;
}

export function wireCard(card, vid, v) {
  vid.addEventListener("play", () => syncPlayState(card));
  vid.addEventListener("pause", () => syncPlayState(card));
  vid.addEventListener("ended", () => {
    if (state.landscapeFsCard === card) return; // landscape fullscreen never advances to the next video
    if (STPrefs.get().loop) return;
    // Loop is off: advance to the next video when this one finishes.
    const idx = Number(card.dataset.index);
    if (idx === state.activeIndex) scrollBy(1);
  });
  const fab = card.querySelector(".fab");
  const capsule = card.querySelector(".capsule");
  const prog = card.querySelector(".prog");
  const track = prog.querySelector(".prog-track");
  const fill = track.querySelector("i");
  const timeEl = prog.querySelector(".prog-time");

  const closeCap = () => {
    capsule.hidden = true;
    fab.classList.remove("open");
  };
  fab.addEventListener("click", (e) => {
    e.stopPropagation();
    const open = capsule.hidden;
    document.querySelectorAll(".capsule").forEach((c) => { c.hidden = true; });
    document.querySelectorAll(".fab").forEach((f) => f.classList.remove("open"));
    if (open) {
      capsule.hidden = false;
      fab.classList.add("open");
    }
  });

  capsule.querySelectorAll(".cap-btn").forEach((btn) => {
    btn.addEventListener("click", async (e) => {
      e.stopPropagation();
      const act = btn.dataset.act;
      if (act === "download") {
        const a = document.createElement("a");
        a.href = `/api/video/${v.id}`;
        a.download = `${v.title}.mp4`;
        document.body.appendChild(a);
        a.click();
        a.remove();
        toast("开始下载");
        closeCap();
      } else if (act === "like") {
        if (!state.me) { toast("登录后才能收藏"); return; }
        try {
          const r = await api("/api/like", { method: "POST", body: JSON.stringify({ media_id: v.id }) });
          if (r.liked) state.likeSet.add(v.id); else state.likeSet.delete(v.id);
          state.likes = Math.max(0, state.likes + (r.liked ? 1 : -1));
          syncCapsules();
          refreshSideNums();
        } catch (err) { toast(err.message || "操作失败"); }
      } else if (act === "dm") {
        const on = !STPrefs.get().danmaku;
        STPrefs.set({ danmaku: on });
        syncCapsules();
        toast(on ? "弹幕已开启" : "弹幕已关闭");
      } else if (act === "rate") {
        const cur = STPrefs.get().rate;
        let next = Math.round((cur + 0.5) * 10) / 10;
        if (next > 3.001) next = 0.5;
        STPrefs.set({ rate: next });
        applyRate();
        syncCapsules();
      } else if (act === "track") {
        const subs = v.subs || [];
        if (!subs.length) return;
        const order = [""].concat(subs.map((_, i) => String(i))).concat(["-1"]);
        const cur = card.dataset.trackSel || "";
        let p = order.indexOf(cur);
        if (p < 0) p = 0;
        const next = order[(p + 1) % order.length];
        card.dataset.trackSel = next;
        if (next !== "" && next !== "-1") {
          const t = subs[Number(next)];
          if (t && t.kind === "ass" && !STPrefs.get().danmaku) STPrefs.set({ danmaku: true });
        }
        applyTracks(card, vid, v);
        syncCapsules();
        let msg;
        if (next === "") msg = "字幕：自动（按文件最大）";
        else if (next === "-1") msg = "关闭字幕";
        else msg = "字幕：" + (subs[Number(next)].label || subs[Number(next)].kind);
        toast(msg);
      } else if (act === "mute") {
        const sound = !isSoundOn();
        state.autoMuted = false;
        STPrefs.set({ sound: sound });
        applyMute();
        syncCapsules();
      }
    });
  });

  const fsBtn = card.querySelector(".card-fs");
  if (fsBtn) fsBtn.addEventListener("click", (e) => {
    e.stopPropagation();
    enterLandscapeFullscreen(card, vid);
  });

  // Long press for 2x speed / tap to pause
  let pressTimer = null;
  let longPressed = false;
  let downX = 0, downY = 0, moved = false;
  const isControl = (t) => t && t.closest && t.closest("button,a,.capsule,.fab,.prog");
  const startFast = () => {
    card.classList.add("fast");
    prog.classList.add("fast");
  };
  const endFast = () => {
    card.classList.remove("fast");
    prog.classList.remove("fast");
  };

  card.addEventListener("contextmenu", (e) => e.preventDefault());

  card.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || isControl(e.target)) return;
    longPressed = false;
    downX = e.clientX;
    downY = e.clientY;
    moved = false;
    clearTimeout(pressTimer);
    pressTimer = setTimeout(() => {
      longPressed = true;
      vid.playbackRate = 2;
      startFast();
    }, 300);
  });
  // A vertical swipe is a feed gesture: once the pointer travels, the release must not toggle
  // playback. Browsers also send pointercancel for pan-y scrolling, which used to count as a tap.
  card.addEventListener("pointermove", (e) => {
    if (Math.hypot(e.clientX - downX, e.clientY - downY) > 10) moved = true;
  }, { passive: true });

  const endPress = (e, cancelled = false) => {
    clearTimeout(pressTimer);
    if (cancelled || moved) {
      longPressed = false;
      endFast();
      return;
    }
    if (e && typeof e.button === "number" && e.button !== 0) { longPressed = false; endFast(); return; }
    if (longPressed) {
      longPressed = false;
      vid.playbackRate = STPrefs.get().rate || 1;
      endFast();
      return;
    }
    if (e && isControl(e.target)) return;
    if (vid.paused) playWithFallback(vid); else vid.pause();
    syncPlayState(card);
  };
  card.addEventListener("pointerup", (e) => endPress(e, false));
  card.addEventListener("pointercancel", (e) => endPress(e, true));
  card.addEventListener("pointerleave", () => {
    clearTimeout(pressTimer);
    if (longPressed) {
      longPressed = false;
      vid.playbackRate = STPrefs.get().rate || 1;
      endFast();
    }
  });

  /* ---- Progress bar: dragging and time display ---- */
  let dragging = false;
  const updateTimeText = () => {
    const dur = isFinite(vid.duration) ? vid.duration : 0;
    timeEl.textContent = `${fmtClock(vid.currentTime || 0)} / ${fmtClock(dur)}`;
  };
  const seekTo = (clientX) => {
    const r = track.getBoundingClientRect();
    if (!r.width) return;
    const ratio = Math.min(1, Math.max(0, (clientX - r.left) / r.width));
    fill.style.width = (ratio * 100).toFixed(2) + "%";
    if (vid.duration && isFinite(vid.duration)) {
      try { vid.currentTime = ratio * vid.duration; } catch { /* ignore */ }
    }
    updateTimeText();
  };
  prog.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.preventDefault();
    dragging = true;
    prog.classList.add("dragging");
    prog.classList.add("show-time");
    try { prog.setPointerCapture(e.pointerId); } catch { /* ignore */ }
    seekTo(e.clientX);
  });
  prog.addEventListener("pointermove", (e) => {
    if (!dragging) return;
    e.stopPropagation();
    seekTo(e.clientX);
  });
  const endDrag = (e) => {
    if (!dragging) return;
    dragging = false;
    prog.classList.remove("dragging");
    try { prog.releasePointerCapture(e.pointerId); } catch { /* ignore */ }
    updateTimeText();
    setTimeout(() => {
      if (!dragging) prog.classList.remove("show-time");
    }, 1400);
  };
  prog.addEventListener("pointerup", endDrag);
  prog.addEventListener("pointercancel", endDrag);

  vid.addEventListener("timeupdate", () => {
    if (dragging) return;
    if (vid.duration) fill.style.width = ((vid.currentTime / vid.duration) * 100).toFixed(2) + "%";
    updateTimeText();
    const now = performance.now();
    if (now - (card.__lastSave || 0) > 2000) { card.__lastSave = now; saveProgress(vid, v); }
  });
  vid.addEventListener("pause", () => { if (vid.currentTime > 0) saveProgress(vid, v, true); });
  const onMeta = () => {
    applyResume(card, vid, v);
    updateTimeText();
    card.classList.toggle("landscape", vid.videoWidth > vid.videoHeight * 1.05);
    updateLandscapeLayout(card);
    updateDebug(card, vid, v);
  };
  vid.addEventListener("loadedmetadata", onMeta);
  if (vid.readyState >= 1) onMeta();
  vid.addEventListener("playing", () => { card.querySelector(".card-status").hidden = true; });
  vid.addEventListener("waiting", () => { setStatus(card, "加载中…"); });
}

export function setStatus(card, text) {
  const el = card.querySelector(".card-status");
  if (!el) return;
  el.textContent = text;
  el.hidden = !text;
}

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

export function attachSource(card) {
  const vid = card.querySelector("video");
  const idx = Number(card.dataset.index);
  const v = state.videos[idx];
  if (!v) return;
  if (!vid.dataset.loaded) {
    vid.dataset.loaded = "1";
    setStatus(card, "加载中…");
    // A 404 / unsupported codec / dropped connection used to leave a black card forever because
    // dataset.loaded stayed set and nothing ever retried. Reset the flag and offer a retry.
    vid.addEventListener("error", () => {
      vid.dataset.loaded = "";
      setStatus(card, "视频加载失败");
      const st = card.querySelector(".card-status");
      if (!st) return;
      st.dataset.retry = "1";
      st.onclick = (ev) => {
        ev.stopPropagation();
        st.onclick = null;
        st.dataset.retry = "";
        vid.removeAttribute("src");
        vid.load();
        attachSource(card);
        if (idx === state.activeIndex) playWithFallback(vid);
      };
    });
    vid.src = `/api/video/${v.id}`;
  }
  applyTracks(card, vid, v);
  updateDebug(card, vid, v);
}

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

export function setActive(index) {
  const cards = $("feedInner").children;
  // Check the card BEFORE writing activeIndex: during a feed reset the scroll handler can fire
  // while the DOM is empty, and claiming an index without a card left the first video black.
  const card = cards[index];
  if (!card) return;
  if (index === state.activeIndex) return;
  if (state.activeIndex >= 0 && cards[state.activeIndex]) {
    const prevCard = cards[state.activeIndex];
    const prevVideo = prevCard.querySelector("video");
    if (prevVideo) {
      saveProgress(prevVideo, state.videos[state.activeIndex], true);
      prevVideo.pause();
    }
    syncPlayState(prevCard);
  }
  state.activeIndex = index;
  attachSource(card);
  const vid = card.querySelector("video");
  playWithFallback(vid);
  syncPlayState(card);
  const v = state.videos[index];
  if (v && state.me && !STPrefs.get().incognito) {
    api("/api/view", { method: "POST", body: JSON.stringify({ media_id: v.id }) }).catch(() => {});
  }
  if (v) updateDebug(card, vid, v);
}

export function resumeActive() {
  if (state.view !== "feed" || state.sideOpen) return;
  const card = $("feedInner").children[state.activeIndex];
  if (!card) return;
  const vid = card.querySelector("video");
  if (vid) playWithFallback(vid);
}

export function ensurePlaying() {
  if (state.activeIndex < 0 && state.videos.length > 0) {
    setActive(0);
    return;
  }
  // The active card may exist without a source (e.g. a late scroll event won the race against
  // appendVideos): give it one instead of only resuming an empty <video>.
  const card = $("feedInner").children[state.activeIndex];
  const activeVid = card && card.querySelector("video");
  if (activeVid && !activeVid.dataset.loaded) attachSource(card);
  resumeActive();
}

export function pauseAll() {
  document.querySelectorAll(".card video").forEach((v) => {
    const card = v.closest(".card");
    const idx = card ? Number(card.dataset.index) : -1;
    const meta = idx >= 0 ? state.videos[idx] : null;
    if (meta && v.currentTime > 0) saveProgress(v, meta, true);
    v.pause();
  });
}

export function maybePrefetch() {
  const next = state.activeIndex + 1;
  const card = $("feedInner").children[next];
  if (card) {
    const v = state.videos[next];
    if (v && !card.querySelector("video").dataset.loaded) {
      card.querySelector("video").preload = "metadata";
      attachSource(card);
    }
  }
  if (state.feedCursor && state.videos.length > 0) {
    if (state.activeIndex >= state.videos.length - 6) loadFeed(false);
  }
}

export function currentCardIndex() {
  const scroll = $("feedScroll");
  const h = scroll.clientHeight || 1;
  return Math.round(scroll.scrollTop / h);
}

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

/* ---------------- Debug overlay ---------------- */
export const probeCache = new Map();
export let debugTimer = null;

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
  if (debugTimer) { clearInterval(debugTimer); debugTimer = null; }
  if (on) {
    debugTimer = setInterval(() => {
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


Object.assign(hooks, { applyImmersive, applyLoop, loadFeed, pauseAll, resumeActive, syncCapsules, syncDebug });
