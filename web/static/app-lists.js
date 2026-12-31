/* Search / history / likes lists and view switching. */
import { $, PAGE_SIZE, api, applyAnnouncement, dayLabel, escapeHtml, fmtDay, hooks, refreshMe, renderMaint, renderSide, state, toast, toggleDrawer, toggleSide } from "./app-core.js";
import { dmCards } from "./app-ass.js";
import { appendVideos, buildCard, ensurePlaying, loadFeed, pauseAll, pauseRO, resumeActive, setActive } from "./app-player.js";
import { stopScanPolling, updateAdminDirtyUI, updateAdminSaveVisibility } from "./app-admin.js";



/* ---------------- Search / lists / pagination ---------------- */
export function getSearchHist() {
  try {
    const arr = JSON.parse(localStorage.getItem("st_search_hist") || "[]");
    return Array.isArray(arr) ? arr.filter((x) => typeof x === "string" && x.trim()).slice(0, 20) : [];
  } catch { return []; }
}

export function saveSearchHist(arr) {
  try { localStorage.setItem("st_search_hist", JSON.stringify(arr.slice(0, 20))); } catch { /* ignore */ }
}

export function pushSearchHist(q) {
  const arr = getSearchHist().filter((x) => x !== q);
  arr.unshift(q);
  saveSearchHist(arr);
}

export function renderSearchHist() {
  const box = $("searchHist");
  if (!box) return;
  const arr = getSearchHist();
  if (!arr.length) { box.hidden = true; box.innerHTML = ""; return; }
  box.innerHTML = `<div class="hist-list">${arr.map((q) => `<div class="hist-row"><button class="hist-item" data-hist="${escapeHtml(q)}">${escapeHtml(q)}</button><button class="hist-del" data-hist-del="${escapeHtml(q)}" aria-label="删除">×</button></div>`).join("")}</div>
    <button class="hist-clear" id="histClear">清空搜索记录</button>`;
  box.hidden = false;
  box.querySelectorAll(".hist-item").forEach((b) => b.addEventListener("click", () => {
    $("searchInput").value = b.dataset.hist;
    doSearch(1);
  }));
  box.querySelectorAll(".hist-del").forEach((b) => b.addEventListener("click", () => {
    const q = b.dataset.histDel;
    saveSearchHist(getSearchHist().filter((x) => x !== q));
    renderSearchHist();
  }));
  const clear = $("histClear");
  if (clear) clear.addEventListener("click", () => {
    saveSearchHist([]);
    renderSearchHist();
  });
}

export function openSearch() {
  toggleDrawer(false);
  switchView("search");
  const input = $("searchInput");
  input.value = "";
  $("searchBody").innerHTML = `<div class="empty-hint">输入关键词，匹配标题、分区或目录路径。</div>`;
  $("searchPager").hidden = true;
  state.search = { q: "", page: 1, total: 0, videos: [] };
  renderSearchHist();
  setTimeout(() => input.focus(), 30);
}

// Monotonic token: a slow response for an older query must not overwrite a newer one.
export let searchSeq = 0;

export async function doSearch(page = 1) {
  const seq = ++searchSeq;
  const q = $("searchInput").value.trim();
  const body = $("searchBody");
  const pager = $("searchPager");
  if (!q) {
    state.search = { q: "", page: 1, total: 0, videos: [], cursors: [null] };
    body.innerHTML = `<div class="empty-hint">输入关键词，匹配标题、分区或目录路径。</div>`;
    pager.hidden = true;
    renderSearchHist();
    return;
  }
  // Page 1 starts a fresh cursor chain; later pages reuse the cursor returned for that page so
  // deep pages do not fall back to a large OFFSET scan on the server.
  if (page <= 1) {
    pushSearchHist(q);
    state.search.cursors = [null];
    page = 1;
  } else {
    const cursor = (state.search.cursors || [])[page - 1];
    if (!cursor) {
      body.innerHTML = `<div class="empty-hint">没有更多结果了。</div>`;
      return;
    }
  }
  const hist = $("searchHist");
  if (hist) hist.hidden = true;
  state.search.q = q;
  state.search.page = page;
  body.innerHTML = `<div class="empty-hint">搜索中…</div>`;
  try {
    const cursor = (state.search.cursors || [])[page - 1];
    const qs = `q=${encodeURIComponent(q)}&limit=${PAGE_SIZE}${cursor ? `&cursor=${encodeURIComponent(cursor)}` : ""}`;
    const d = await api(`/api/search?${qs}`);
    if (seq !== searchSeq) return;
    const videos = d.videos || [];
    state.search.total = d.total || 0;
    state.search.videos = videos;
    state.search.cursors = state.search.cursors || [null];
    state.search.cursors[page] = d.next_cursor || null;
    renderResCards(body, videos, `没有找到「${q}」相关的视频。`);
    renderPager(pager, page, state.search.total, (p) => doSearch(p), !!d.next_cursor);
  } catch (e) {
    if (seq !== searchSeq) return;
    body.innerHTML = `<div class="empty-hint">${escapeHtml(e.message || "搜索失败")}</div>`;
    pager.hidden = true;
  }
}

export function renderPager(pagerEl, page, total, onPage, hasNext = null) {
  const pages = Math.max(1, Math.ceil(total / PAGE_SIZE));
  if (total <= PAGE_SIZE) {
    pagerEl.hidden = true;
    pagerEl.innerHTML = "";
    return;
  }
  const canNext = hasNext === null ? page < pages : !!hasNext && page < pages;
  pagerEl.hidden = false;
  pagerEl.innerHTML = `<button class="pg-btn" data-pg="prev" ${page <= 1 ? "disabled" : ""}>上一页</button>
    <span class="pg-info">第 ${page} / ${pages} 页</span>
    <button class="pg-btn" data-pg="next" ${canNext ? "" : "disabled"}>下一页</button>`;
  pagerEl.querySelectorAll(".pg-btn").forEach((b) => {
    b.addEventListener("click", () => {
      if (b.disabled) return;
      const next = page + (b.dataset.pg === "next" ? 1 : -1);
      if (next >= 1 && next <= pages) onPage(next);
    });
  });
}

export function resCardHtml(v, sel, editing, timeText) {
  const cat = v.library_name || "其他";
  const poster = v.has_poster ? `style="background-image:url('/api/poster/${v.id}')"` : "";
  const check = editing ? `<span class="res-check${sel ? " on" : ""}"></span>` : "";
  const time = timeText ? `<span class="res-time">${escapeHtml(timeText)}</span>` : "";
  return `<button class="res-card${sel ? " selected" : ""}" data-id="${v.id}">
    <div class="res-thumb" ${poster}>${check}<span class="res-cat">${escapeHtml(cat)}</span>${time}</div>
    <div class="res-title">${escapeHtml(v.title)}</div>
  </button>`;
}

export function renderResCards(box, videos, emptyText) {
  if (!videos.length) {
    box.innerHTML = `<div class="empty-hint">${escapeHtml(emptyText)}</div>`;
    return;
  }
  box.innerHTML = videos.map((v) => resCardHtml(v, false, false)).join("");
  box.querySelectorAll(".res-card").forEach((b) => {
    b.addEventListener("click", () => {
      const id = Number(b.dataset.id);
      const v = videos.find((x) => x.id === id);
      if (v) playSingle(v);
    });
  });
}

export async function openList(kind) {
  state.listKind = kind;
  state.list = { page: 1, total: 0, videos: [], editing: false, selected: new Set() };
  toggleSide(false);
  switchView("list");
  $("listTitle").textContent = kind === "likes" ? "收藏" : "足迹";
  renderListTools();
  await loadListPage(1);
}

export async function loadListPage(page) {
  state.list.page = page;
  state.list.selected = new Set();
  const body = $("listBody");
  const pager = $("listPager");
  body.innerHTML = `<div class="empty-hint">加载中…</div>`;
  pager.hidden = true;
  if (!state.me) {
    body.innerHTML = `<div class="empty-hint">登录后才能查看。</div>`;
    return;
  }
  try {
    const offset = (page - 1) * PAGE_SIZE;
    const url = state.listKind === "likes"
      ? `/api/likes?limit=${PAGE_SIZE}&offset=${offset}`
      : `/api/history?limit=${PAGE_SIZE}&offset=${offset}`;
    const d = await api(url);
    const videos = d.videos || [];
    if (!videos.length && page > 1 && (d.total || 0) > 0) {
      return loadListPage(page - 1);
    }
    state.list.total = d.total || 0;
    state.list.videos = videos;
    renderListBody();
    renderPager(pager, state.list.page, state.list.total, (p) => loadListPage(p));
    renderListTools();
  } catch (e) {
    body.innerHTML = `<div class="empty-hint">${escapeHtml(e.message || "加载失败")}</div>`;
    pager.hidden = true;
  }
}

export function renderListBody() {
  const body = $("listBody");
  const videos = state.list.videos;
  const editing = state.list.editing;
  const selected = state.list.selected;
  if (!videos.length) {
    body.innerHTML = `<div class="empty-hint">${escapeHtml(state.listKind === "likes" ? "还没有收藏的视频。" : "还没有观看记录。")}</div>`;
    return;
  }
  if (state.listKind === "history") {
    // Group by time
    let html = "";
    let last = "";
    videos.forEach((v) => {
      const day = dayLabel(v.viewed_at);
      if (day !== last) {
        html += `<div class="group-title">${escapeHtml(day)}</div>`;
        last = day;
      }
      html += resCardHtml(v, selected.has(v.id), editing, fmtDay(v.viewed_at));
    });
    body.innerHTML = html;
  } else {
    body.innerHTML = videos.map((v) => resCardHtml(v, selected.has(v.id), editing)).join("");
  }
  body.querySelectorAll(".res-card").forEach((b) => {
    b.addEventListener("click", () => {
      const id = Number(b.dataset.id);
      if (state.list.editing) {
        if (state.list.selected.has(id)) state.list.selected.delete(id);
        else state.list.selected.add(id);
        renderListBody();
        renderListTools();
        return;
      }
      const v = videos.find((x) => x.id === id);
      if (v) playSingle(v);
    });
  });
}

export function renderListTools() {
  const el = $("listTools");
  if (!el) return;
  if (!state.me) { el.innerHTML = ""; return; }
  if (!state.list.editing) {
    el.innerHTML = `<button id="editBtn">管理</button>`;
    $("editBtn").addEventListener("click", () => {
      state.list.editing = true;
      state.list.selected = new Set();
      renderListTools();
      renderListBody();
    });
    return;
  }
  const n = state.list.selected.size;
  el.innerHTML = `
    <button id="selAllBtn">全选</button>
    <button id="selInvBtn">反选</button>
    <button id="delBtn" class="go" ${n === 0 ? "disabled" : ""}>删除${n ? `(${n})` : ""}</button>
    <button id="doneBtn">完成</button>`;
  $("selAllBtn").addEventListener("click", () => {
    state.list.videos.forEach((v) => state.list.selected.add(v.id));
    renderListTools();
    renderListBody();
  });
  $("selInvBtn").addEventListener("click", () => {
    const next = new Set();
    state.list.videos.forEach((v) => { if (!state.list.selected.has(v.id)) next.add(v.id); });
    state.list.selected = next;
    renderListTools();
    renderListBody();
  });
  $("doneBtn").addEventListener("click", () => {
    state.list.editing = false;
    state.list.selected = new Set();
    renderListTools();
    renderListBody();
  });
  $("delBtn").addEventListener("click", async () => {
    const ids = Array.from(state.list.selected);
    if (!ids.length) return;
    try {
      const url = state.listKind === "likes" ? "/api/likes/delete" : "/api/history/delete";
      await api(url, { method: "POST", body: JSON.stringify({ ids }) });
      state.list.selected = new Set();
      toast(`已删除 ${ids.length} 条`);
      await refreshMe();
      renderSide();
      await loadListPage(state.list.page);
    } catch (e) {
      toast(e.message || "删除失败");
    }
  });
}

export async function playSingle(v) {
  toggleDrawer(false);
  // The target video may belong to another library; switch to it so the selected section stays consistent.
  if (v && v.library_id && state.catPath && state.catPath !== v.library_id) {
    state.catPath = v.library_id;
    state.catName = v.library_name || "全部";
  }
  state.videos = [v].concat(state.videos.filter((x) => x.id !== v.id));
  state.activeIndex = -1;
  state.seed = 0;
  state.feedCursor = null;
  state.loading = false;
  state.feedStale = false; // the feed is built below; switchView must not reset it a second time
  state.feedToken++; // Discards the in-flight request
  $("feedInner").innerHTML = "";
  if (pauseRO) pauseRO.disconnect();
  dmCards.clear();
  switchView("feed");
  // Reset the scroll only after the feed view is visible. While it is display:none this is a
  // no-op, and the previous offset would persist: the playlist starts at the clicked video, but
  // the viewport stays on the card that was at that offset before, showing a different clip.
  $("feedScroll").scrollTop = 0;
  state.videos.forEach((x, i) => $("feedInner").appendChild(buildCard(x, i)));
  setActive(0);
  $("feedScroll").scrollTop = 0;
  loadFeed(false).catch(() => {}); // Fetches the first page in the background (appendVideos deduplicates by id)
}

/* ---------------- View switching ---------------- */
export function switchView(view) {
  if (state.view === "admin" && view !== "admin" && state.adminDirty) {
    if (!confirm("有未保存的更改，确定离开管理页面吗？")) return;
    state.adminDirty = false;
    hooks.updateAdminDirtyUI?.();
  }
  state.view = view;
  $("viewFeed").hidden = view !== "feed";
  $("viewSearch").hidden = view !== "search";
  $("viewList").hidden = view !== "list";
  $("viewAdmin").hidden = view !== "admin";
  $("viewMaint").hidden = view !== "maint";
  document.querySelector(".topbar").hidden = view !== "feed";
  if (view !== "admin") {
    hooks.stopScanPolling?.();
    hooks.updateAdminSaveVisibility?.(false);
  }
  if (view !== "feed") pauseAll();
  if (view === "maint") renderMaint();
  applyAnnouncement();
  if (view === "feed") {
    if (state.feedStale) {
      state.feedStale = false;
      loadFeed(true).catch(() => {});
    } else {
      // Returning from another view: use ensurePlaying so an active card whose source was never
      // attached (or was dropped) gets one instead of staying black.
      if (state.activeIndex >= 0) ensurePlaying(); else resumeActive();
    }
  }
}


Object.assign(hooks, { openList, switchView });
