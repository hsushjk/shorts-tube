/* Card rendering: the card DOM, its controls, click/swipe/progress wiring, and source attachment. */
import { ICON, STPrefs, api, escapeHtml, fmtClock, refreshSideNums, scrollBy, state, svg, toast } from "../app-core.js";
import { applyResume, saveProgress } from "./progress.js";
import { applyMute, applyRate, isSoundOn, playWithFallback, syncCapsules } from "./playback.js";
import { applyTracks } from "./tracks.js";
import { updateDebug } from "./debug.js";
import { enterLandscapeFullscreen, pauseRO, syncPlayState, updateLandscapeLayout } from "./layout.js";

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
