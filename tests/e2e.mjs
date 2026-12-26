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

const tab = await newTab(BASE + "/");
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

ok(await ev(`document.querySelectorAll('#feedInner .card').length`) === 24, "首屏 24 张卡片");
ok(typeof (await ev(`state.feedCursor`)) === "string" && (await ev(`state.feedCursor`)) !== "", "首屏返回 next_cursor");

// Cursor pagination yields no duplicates
const page2 = await ev(`(async () => {
  const before = state.videos.length;
  await loadFeed(false);
  const ids = state.videos.map(v => v.id);
  return { before, after: state.videos.length, unique: new Set(ids).size, count: document.querySelectorAll('#feedInner .card').length };
})()`);
ok(page2.after === 48 && page2.unique === 48 && page2.count === 48, "游标翻页追加 24 条且无重复", page2);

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
