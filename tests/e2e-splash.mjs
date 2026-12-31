#!/usr/bin/env node
// Browser e2e for the entry splash screen: requires a running server and Chromium
// with --remote-debugging-port=9222.
// Usage: BASE=http://127.0.0.1:7879 ADMIN_USER=<admin> ADMIN_PASS=<password> node tests/e2e-splash.mjs
// The splash setting is toggled off and back on; it is restored even if a check fails.
import { newTab, connect, evalJs, waitMs } from "./cdp.mjs";

const BASE = process.env.BASE || "http://127.0.0.1:7879";
const USER = process.env.ADMIN_USER || "";
const PASS = process.env.ADMIN_PASS || "";
const failures = [];
const ok = (cond, name, extra) => {
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${extra !== undefined ? " " + JSON.stringify(extra) : ""}`);
  if (!cond) failures.push(name);
};

const tab = await newTab("about:blank");
const cdp = await connect(tab.webSocketDebuggerUrl);
await cdp.send("Page.enable");
await cdp.send("Runtime.enable");
const ev = (expr) => evalJs(cdp, expr);
const wait = (ms) => waitMs(ms);

const OBS = `window.__splashLog = [];
(function () {
  const iv = setInterval(() => {
    const el = document.getElementById("splash");
    if (!el) return;
    const cs = getComputedStyle(el);
    const lg = document.getElementById("splashLogo");
    const nm = document.getElementById("splashName");
    window.__splashLog.push({
      t: Math.round(performance.now()), hidden: el.hidden, opacity: cs.opacity,
      logo: lg ? lg.getAttribute("src") : null, name: nm ? nm.textContent : null,
      bg: cs.backgroundColor, color: cs.color,
    });
    if (window.__splashLog.length > 120) clearInterval(iv);
  }, 50);
})();`;
await cdp.send("Page.addScriptToEvaluateOnNewDocument", { source: OBS });
const nav = async () => { await cdp.send("Page.navigate", { url: BASE + "/?e2e=1" }); await wait(2800); };

let loggedIn = false;
try {
  // Dark theme: splash shows logo + brand name, then hides after about one second.
  await nav();
  await ev("STPrefs.set({theme:'dark'})");
  await cdp.send("Page.reload");
  await wait(2800);
  let log = await ev("window.__splashLog");
  const vis = (log || []).filter((x) => !x.hidden && x.opacity !== "0");
  const first = vis[0] || {};
  const brand = await ev("state.brand || {}");
  ok(vis.length > 0, "splash shown on entry", log && log.slice(0, 3));
  ok(first.name === brand.name, "splash shows brand name", first.name);
  ok(!!first.logo && (String(first.logo).includes("logo") || String(first.logo).includes("icon")), "splash shows brand logo", first.logo);
  ok(first.bg === "rgb(13, 17, 23)", "splash follows dark theme", first.bg);
  const last = (log || []).slice(-1)[0] || {};
  ok(last.hidden === true, "splash hidden after ~1s", log && log.slice(-3));
  const lastVis = vis.length ? Math.max(...vis.map((x) => x.t)) : 0;
  ok(first.t < 1200 && lastVis >= 800 && lastVis < 2200, "splash duration roughly 1s+", { firstT: first.t, lastVis });

  // Light theme follows the preference.
  await ev("STPrefs.set({theme:'light'})");
  await cdp.send("Page.reload");
  await wait(2800);
  log = await ev("window.__splashLog");
  const fl = (log || []).filter((x) => !x.hidden && x.opacity !== "0")[0] || {};
  ok(fl.bg === "rgb(255, 255, 255)", "splash follows light theme", fl.bg);
  await ev("STPrefs.set({theme:'system'})");

  if (USER && PASS) {
    await ev(`fetch('/api/login',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({username:${JSON.stringify(USER)},password:${JSON.stringify(PASS)}})}).then(r=>r.status)`);
    await nav();
    loggedIn = true;
    await ev("openAdmin()");
    await wait(400);
    await ev(`document.querySelector('.adm-tab[data-tab="server"]').click()`);
    await wait(400);
    ok(await ev("!!document.getElementById('splashToggle')") === true, "admin server tab has splash toggle");
    // 开关只是登记待保存的改动，真正生效走 /api/admin/splash（与全局保存一致）。
    await ev("document.getElementById('splashToggle').click()");
    await wait(400);
    ok(await ev("state.adminDirty === true || (document.getElementById('adminUnsaved') && !document.getElementById('adminUnsaved').hidden)") === true, "toggle 标记未保存改动");
    const off = await ev(`fetch('/api/admin/splash',{method:'PUT',headers:{'Content-Type':'application/json'},body:JSON.stringify({on:false})}).then(r=>r.status)`);
    ok(off === 200, "关闭启动画面接口 200", off);
    await ev("location.reload()");
    await wait(2800);
    log = await ev("window.__splashLog");
    ok((log || []).filter((x) => !x.hidden && x.opacity !== "0").length === 0, "disabled splash never shown on reload");
    const on = await ev(`fetch('/api/admin/splash',{method:'PUT',headers:{'Content-Type':'application/json'},body:JSON.stringify({on:true})}).then(r=>r.status)`);
    ok(on === 200, "恢复启动画面接口 200", on);
    ok(await ev("fetch('/api/me').then(r=>r.json()).then(d=>d.splash)") === true, "server reports splash on");
  } else {
    console.log("SKIP admin splash toggle (ADMIN_USER / ADMIN_PASS not set)");
  }
} finally {
  if (loggedIn) {
    try {
      await ev("fetch('/api/admin/splash',{method:'PUT',headers:{'Content-Type':'application/json'},body:JSON.stringify({on:true})}).then(r=>r.status)");
    } catch {}
  }
  await cdp.send("Page.close");
  cdp.close();
}
if (failures.length) { console.log(`FAILED: ${failures.join(", ")}`); process.exit(1); }
console.log("ALL PASS");
