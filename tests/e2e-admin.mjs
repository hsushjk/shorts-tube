#!/usr/bin/env node
// Browser e2e (admin page, read-only assertions): requires a running server and Chromium
// with --remote-debugging-port=9222.
// Usage: BASE=http://127.0.0.1:7879 ADMIN_USER=<admin> ADMIN_PASS=<password> node tests/e2e-admin.mjs
// Signs in and out as administrator and checks page structure only; no settings are modified.
import { newTab, connect, evalJs, waitMs } from "./cdp.mjs";

const BASE = process.env.BASE || "http://127.0.0.1:7879";
const USER = process.env.ADMIN_USER || "";
const PASS = process.env.ADMIN_PASS || "";
if (!USER || !PASS) { console.log("SKIP 需要 ADMIN_USER / ADMIN_PASS"); process.exit(0); }

const failures = [];
const ok = (cond, name, extra) => {
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${extra !== undefined ? " " + JSON.stringify(extra) : ""}`);
  if (!cond) failures.push(name);
};

const tab = await newTab(BASE + "/");
const cdp = await connect(tab.webSocketDebuggerUrl);
await cdp.send("Page.enable");
await cdp.send("Runtime.enable");
await cdp.send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
const ev = (expr) => evalJs(cdp, expr);
const wait = (ms) => waitMs(ms);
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
await wait(1500);

const login = await ev(`(async () => {
  try {
    await api("/api/login", { method: "POST", body: JSON.stringify({ username: ${JSON.stringify(USER)}, password: ${JSON.stringify(PASS)} }) });
    return true;
  } catch (e) { return String(e.message || e); }
})()`);
ok(login === true, "管理员登录接口", login);
await ev(`location.reload()`);
await wait(1800);
collect();

ok(await ev(`!!(state.me && state.me.role === "admin")`), "登录态为管理员");
ok(await ev(`!!document.querySelector('#adminBtn')`), "侧栏显示「管理服务器」按钮");

await ev(`document.querySelector('#adminBtn').click()`);
await wait(700);
ok(await ev(`state.view === 'admin'`), "进入管理页");

const tabs = await ev(`(async () => {
  const out = [];
  for (const btn of document.querySelectorAll('.adm-tab')) {
    btn.click();
    await new Promise(r => setTimeout(r, 250));
    out.push({
      tab: btn.dataset.tab,
      h3: (document.querySelector('.adm-pane h3') || {}).textContent || '',
      body: document.body.innerText,
    });
  }
  return out;
})()`);
ok(tabs.length === 6, "管理页 6 个页签", tabs.map((t) => t.tab));
ok(tabs.every((t) => t.tab && t.h3.trim().length > 0), "每个页签都有内容标题", tabs.map((t) => t.h3));
ok(tabs.some((t) => t.tab === "overview" && /8978|online|Online|在线/i.test(t.body)), "概览含在线人数/统计", tabs.find((t) => t.tab === "overview")?.h3);
ok(!(await ev(`!!document.querySelector('#scanForce')`)), "已移除强制扫描勾选框");

await ev(`document.querySelector('.adm-tab[data-tab="libraries"]').click()`);
await wait(300);
ok(await ev(`!!document.querySelector('#scanBtn') && document.querySelectorAll('.adm-lib-row').length >= 1`), "媒体库页有库列表和扫描按钮");
ok(await ev(`!!document.querySelector('#libAdd') && !!document.querySelector('#probeBtn') && !!document.querySelector('#libExt') && document.querySelectorAll('.seg button[data-pref="libHeight"]').length === 4 && !!document.querySelector('#libStart') && !!document.querySelector('#libEnd') && !!document.querySelector('#tcRetry') && document.querySelectorAll('.seg button[data-pref="libTc"]').length === 2 && document.querySelectorAll('.seg button[data-pref="libMode"]').length === 2 && document.querySelectorAll('.seg button[data-pref="libTarget"]').length === 2 && !!document.querySelector('#scanCfgSave')`), "媒体库页有新增入口、重新探测编码与转码队列设置");

await ev(`document.querySelector('.adm-tab[data-tab="announcement"]').click()`);
await wait(300);
ok(await ev(`!!document.querySelector('#annText') && !!document.querySelector('#annSave')`), "公告页有 Markdown 编辑与保存");

await ev(`document.querySelector('.adm-tab[data-tab="custom"]').click()`);
await wait(300);
ok(await ev(`!!document.querySelector('#cbLabel') && !!document.querySelector('#cbKind') && !!document.querySelector('#cbPayload') && !!document.querySelector('#cbSave') && document.querySelectorAll('.seg button[data-pref="cbEnabled"]').length === 2`), "自定义按钮页表单完整");

await ev(`document.querySelector('.adm-tab[data-tab="server"]').click()`);
await wait(300);
ok(await ev(`!!document.querySelector('#srvHost') && !!document.querySelector('#srvSave') && !!document.querySelector('#brandTagline') && !!document.querySelector('#brandReset') && !!document.querySelector('#maintToggle') && document.querySelectorAll('.seg button[data-pref="srvTrust"]').length === 2 && document.querySelectorAll('.adm-pane .switch').length === 3 && !document.querySelector('#srvExt') && !document.querySelector('#srvHeight')`), "服务器页含监听/信任代理/副标题与三个开关且不含转码设置");

const saveBtns = await ev(`Array.from(document.querySelectorAll('.adm-pane .adm-save .btn-wide')).map(b => ({ w: b.getBoundingClientRect().width, green: getComputedStyle(b).backgroundColor }))`);
ok(saveBtns.length === 1 && saveBtns[0].green === "rgb(31, 136, 61)", "服务器页底部唯一绿色保存按钮", saveBtns);

await ev(`document.querySelector('#adminBack').click()`);
await wait(400);
ok(await ev(`state.view === 'feed'`), "返回推荐页");

const out = await ev(`(async () => { await doLogout(); return { me: state.me, view: state.view, auth: !!document.querySelector('#authUser') }; })()`);
await wait(300);
ok(out.me === null && out.auth, "退出登录回到未登录态", out);

collect();
ok(errs.length === 0, "无 JS 异常/console.error", errs);

cdp.close();
if (failures.length) { console.error("\n失败：" + failures.join("；")); process.exit(1); }
console.log("\n全部通过");
