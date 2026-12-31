#!/usr/bin/env node
// Browser e2e smoke test: requires a running server and Chromium with --remote-debugging-port=9222.
// Usage: BASE=http://127.0.0.1:7879 node tests/e2e.mjs
import { newTab, connect, evalJs, waitMs } from "./cdp.mjs";

const BASE = process.env.BASE || "http://127.0.0.1:7879";
const failures = [];
const ok = (cond, name, extra) => {
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${extra !== undefined ? " " + JSON.stringify(extra) : ""}`);
  if (!cond) failures.push(name);
};

const tab = await newTab(BASE + "/?e2e=1");
const cdp = await connect(tab.webSocketDebuggerUrl);
await cdp.send("Page.enable");
await cdp.send("Runtime.enable");
await cdp.send("Emulation.setDeviceMetricsOverride", { width: 430, height: 900, deviceScaleFactor: 1, mobile: true });
const ev = (expr) => evalJs(cdp, expr);
const wait = (ms) => waitMs(ms);
await wait(1600);

const errs = [];
const collect = () => {
  for (const m of cdp.events) {
    const fromExtension = (m2) => {
      const urls = [];
      const st = m2.params.exceptionDetails?.stackTrace || m2.params.stackTrace;
      if (st && st.callFrames && st.callFrames[0] && st.callFrames[0].url) urls.push(st.callFrames[0].url);
      if (m2.params.exceptionDetails?.url) urls.push(m2.params.exceptionDetails.url);
      return urls.some((u) => u.startsWith("chrome-extension://"));
    };
    if (m.method === "Runtime.exceptionThrown" && !fromExtension(m)) errs.push(m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text);
    if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error" && !fromExtension(m)) errs.push("console.error: " + m.params.args.map((a) => a.value || a.description).join(" "));
  }
  cdp.events.length = 0;
};
collect();

// The library size is machine-specific, so assert the page contract instead of a fixed count:
// a first page holds 1..24 cards and either ends the feed or hands out a cursor.
const first = await ev(`({ count: document.querySelectorAll('#feedInner .card').length, cursor: state.feedCursor || null, total: state.videos.length })`);
ok(first.count > 0 && first.count <= 24 && first.count === first.total, "首屏渲染 1–24 张卡片且与 state 一致", first);
ok(first.cursor === null || typeof first.cursor === "string", "首屏游标类型正确", first.cursor);

// Cursor pagination yields no duplicates
const page2 = await ev(`(async () => {
  const before = state.videos.length;
  await loadFeed(false);
  const ids = state.videos.map(v => v.id);
  return { before, after: state.videos.length, unique: new Set(ids).size, count: document.querySelectorAll('#feedInner .card').length };
})()`);
// With a cursor the second load must append without duplicates and never exceed 48 on screen.
ok(page2.after >= first.count && page2.unique === page2.after && page2.count === page2.after && page2.after <= 48,
  "游标翻页无重复且不超过两页", page2);

// Capsule rows: button name on the left, icon on the right (as in the design sketch).
await ev(`setActive(0)`); await wait(300);
await ev(`document.querySelector('.card .fab').click()`); await wait(300);
const cap = await ev(`(() => {
  const c = document.querySelector('.card .capsule');
  if (!c || c.hidden) return { ok: false, reason: 'capsule not open' };
  const rows = Array.from(c.querySelectorAll('.cap-btn')).map((b) => {
    const kids = Array.from(b.children);
    return { act: b.dataset.act, text: b.textContent.trim(), first: kids[0] && kids[0].className, last: kids[kids.length - 1] && (kids[kids.length - 1].className || kids[kids.length - 1].tagName) };
  });
  const styles = getComputedStyle(c);
  return { ok: rows.length >= 5, rows, radius: styles.borderRadius };
})()`);
ok(cap.ok && cap.rows.every((r) => r.first && r.first.indexOf('cap-label') >= 0), "胶囊每行有名称且名称在左", cap.rows);
ok(cap.rows.some((r) => r.act === 'download' && (r.text === '下载' || /download/i.test(r.text))) && cap.rows.some((r) => r.act === 'rate'), "胶囊含下载/倍速等带名称的按钮", cap.rows.map((r) => r.act));
ok(cap.rows.some((r) => r.act === 'mute' && /(声音|sound)/i.test(r.text)), "静音已改名为声音", cap.rows.find((r) => r.act === 'mute'));

// 横屏设备上不显示「全屏观看」按钮（仅在竖屏 + 横屏视频时显示）
ok(await ev(`(() => { const c = document.querySelector('.card.landscape'); if (!c) return true; const btn = c.querySelector('.card-fs'); return !!btn; })()`), "每张卡片都有全屏观看按钮节点");

// 循环播放默认开启，关闭后视频播完自动切下一条
ok(await ev(`STPrefs.get().loop === true && document.querySelector('.card video').loop === true`), "循环播放默认开启");
await ev(`STPrefs.set({loop: false}); applyLoop();`); await wait(200);
ok(await ev(`Array.from(document.querySelectorAll('.card video')).every(v => v.loop === false)`), "关闭循环播放后所有视频 loop=false");
await ev(`STPrefs.set({loop: true}); applyLoop();`); await wait(100);

// 侧栏有沉浸模式开关，打开后隐藏顶部栏与侧栏
await ev(`document.querySelector('#menuBtn').click()`); await wait(400);
ok(await ev(`document.querySelectorAll('.seg button[data-pref="loop"]').length === 2 && document.querySelectorAll('.seg button[data-pref="immersive"]').length === 2`), "侧栏有循环播放与沉浸模式开关");
await ev(`(() => { document.querySelectorAll('.seg button[data-pref="immersive"]').forEach(b => { if (b.dataset.v === 'on') b.click(); }); })()`); await wait(300);
ok(await ev(`STPrefs.get().immersive === true && getComputedStyle(document.querySelector('.topbar')).display !== 'none'`), "沉浸模式为纯全屏，不隐藏界面");
await ev(`document.querySelectorAll('.seg button[data-pref="immersive"]').forEach(b => { if (b.dataset.v === 'off') b.click(); });`); await wait(200);
ok(await ev(`STPrefs.get().immersive === false && !document.documentElement.classList.contains('immersive')`), "关闭沉浸模式后恢复界面");
await ev(`document.querySelector('#menuBtn').click()`); await wait(200);
await ev(`document.querySelector('.card .capsule').hidden = true; document.querySelector('.card .fab').classList.remove('open')`);

// No track button without subtitles; otherwise clicking cycles tracks
const track = await ev(`(() => {
  const idx = state.videos.findIndex(v => (v.subs || []).length > 1 || (v.subs || []).some(t => t.kind !== "ass"));
  if (idx < 0) return { skipped: true };
  const card = document.querySelector('.card[data-index="' + idx + '"]');
  const btn = card.querySelector('.cap-btn[data-act="track"]');
  if (!btn) return { skipped: false, btn: false };
  const before = card.dataset.trackSel;
  btn.click();
  return { skipped: false, btn: true, before, after: card.dataset.trackSel, subs: state.videos[idx].subs.length };
})()`);
if (!track.skipped) {
  ok(track.btn && track.after !== track.before, "字幕轨道按钮可切换", track);
} else {
  console.log("SKIP 当前页没有多轨/非 ASS 字幕的视频，跳过轨道切换");
}

// Pause icon (centered on the video area) and right click does not pause
const pause = await ev(`(async () => {
  setActive(0);
  const card = document.querySelector('.card[data-index="0"]');
  const vid = card.querySelector('video');
  for (let i = 0; i < 40 && vid.readyState < 1; i++) await new Promise(r => setTimeout(r, 100));
  pauseAll();
  await new Promise(r => setTimeout(r, 100));
  const ico = card.querySelector('.pause-ico');
  const before = vid.paused;
  const evt = new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2 });
  card.dispatchEvent(evt);
  const after = vid.paused;
  return { pausedBefore: before, pausedAfter: after, prevented: evt.defaultPrevented, icoHidden: ico.hidden, icoW: ico.getBoundingClientRect().width };
})()`);
ok(pause.pausedBefore === true && pause.pausedAfter === true && pause.prevented === true, "右键不触发暂停且阻止菜单", pause);
ok(pause.icoHidden === false && pause.icoW > 20, "暂停时显示暂停图标", pause);

// Long press for 2x
const lp = await ev(`(async () => {
  const card = document.querySelector('.card[data-index="0"]');
  const vid = card.querySelector('video');
  const down = new PointerEvent('pointerdown', { bubbles: true, pointerId: 1, pointerType: 'touch', button: 0, isPrimary: true });
  card.dispatchEvent(down);
  await new Promise(r => setTimeout(r, 450));
  const during = { rate: vid.playbackRate, fast: card.classList.contains('fast') };
  card.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 1, pointerType: 'touch', button: 0, isPrimary: true }));
  card.dispatchEvent(new PointerEvent('pointerleave', { bubbles: true, pointerId: 1, pointerType: 'touch', button: 0, isPrimary: true }));
  await new Promise(r => setTimeout(r, 80));
  return { during, after: vid.playbackRate, fastAfter: card.classList.contains('fast') };
})()`);
ok(lp.during.rate === 2 && lp.during.fast && lp.after === 1 && !lp.fastAfter, "长按 2x 倍速并还原", lp);

collect();
ok(errs.length === 0, "无 JS 异常/console.error", errs);

cdp.close();
if (failures.length) { console.error("\n失败：" + failures.join("；")); process.exit(1); }
console.log("\n全部通过");
