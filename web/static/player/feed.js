/* Feed lifecycle: loading/pagination, active-card selection, play/pause on visibility. */
import { $, api, state, toast } from "../app-core.js";
import { dmCards } from "../app-ass.js";
import { pauseRO, syncPlayState } from "./layout.js";
import { saveProgress } from "./progress.js";
import { playWithFallback } from "./playback.js";
import { updateDebug } from "./debug.js";
import { attachSource, buildCard } from "./cards.js";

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

export function setActive(index) {
  const cards = $("feedInner").children;
  // Check the card before writing activeIndex: during a feed reset the scroll handler can fire
  // while the DOM is empty, and claiming an index without a card left the first video black.
  const card = cards[index];
  if (!card) return;
  if (index === state.activeIndex) {
    // Already active: still repair a card whose source was never attached (a reset can rebuild the
    // DOM while the index stays the same), otherwise the video would stay black with no request.
    const cur = card.querySelector("video");
    if (cur && !cur.dataset.loaded) {
      attachSource(card);
      playWithFallback(cur);
    }
    return;
  }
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
