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

const tab = await newTab(BASE + "/?e2e=1");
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
// The admin page renders after five API calls (stats + library counts walk the filesystem on a
// large library), so wait for the tabs instead of a fixed delay.
for (let i = 0; i < 30; i++) {
  if (await ev(`document.querySelectorAll('.adm-tab').length > 0`)) break;
  await wait(250);
}
ok(await ev(`state.view === 'admin'`), "进入管理页");
ok(await ev(`document.querySelectorAll('.adm-tab').length > 0`), "管理页页签渲染完成");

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
ok(tabs.length >= 6 && ["overview", "libraries", "activity"].every((k) => tabs.some((t) => t.tab === k)), "管理页含概览/媒体库/活动等页签", tabs.map((t) => t.tab));
ok(tabs.every((t) => t.tab && t.h3.trim().length > 0), "每个页签都有内容标题", tabs.map((t) => t.h3));
ok(tabs.some((t) => t.tab === "overview" && /在线|Online/i.test(t.body)), "概览含在线人数/统计", tabs.find((t) => t.tab === "overview")?.h3);
ok(!(await ev(`!!document.querySelector('#scanForce')`)), "已移除强制扫描勾选框");
await ev(`document.querySelector('.adm-tab[data-tab="overview"]').click()`);
await wait(800);
ok(await ev(`(() => { const el = document.querySelector('#pipelineInfo'); return !!el && el.textContent.trim().length > 0; })()`), "概览显示任务状态");
ok(await ev(`!document.querySelector('.adm-tab[data-tab="queue"]') && !document.querySelector('#queueList') && !document.querySelector('#taskCreate')`), "队列页签与任务创建 UI 已移除");

await ev(`document.querySelector('.adm-tab[data-tab="libraries"]').click()`);
await wait(1200);
ok(await ev(`document.querySelectorAll('.adm-lib-row').length >= 1`), "媒体库页有库列表");
ok(await ev(`(() => { const c = document.querySelector('.adm-lib-row .lib-count'); return !!c && c.tagName === 'SPAN' && getComputedStyle(c).borderTopWidth !== '0px' && /\\d/.test(c.textContent) && /(个视频|video)/i.test(c.textContent); })()`), "媒体库视频数带独立边框徽标");
ok(await ev(`!!document.querySelector('#libAdd') && !!document.querySelector('#scanBtn') && !!document.querySelector('#libExt') && !!document.querySelector('#libThumbWidth') && !!document.querySelector('#libThumbWorkers') && !!document.querySelector('#libHeight') && !!document.querySelector('#libStart') && !!document.querySelector('#libEnd') && !!document.querySelector('#libIdleToggle') && document.querySelectorAll('#scanBtn').length === 1 && !document.querySelector('#probeBtn') && !document.querySelector('#libTc')`), "媒体库页只有单一「扫描媒体库」入口与预处理/自动扫描设置");
ok(await ev(`!document.querySelector('#scanCfgSave') && !document.querySelector('#libSave')`), "媒体库页不再有页面内保存按钮（改用顶部保存）");
ok(await ev(`!!document.querySelector('#libLogBody') && !!document.querySelector('#taskProgress') && /(Library logs|媒体库日志)/.test(document.querySelector('.adm-pane').innerText)`), "媒体库页底部有任务与媒体库日志区块");
ok(await ev(`/(任务日志上限|Task log limit)/.test(document.querySelector('.adm-pane').innerText) && !!document.querySelector('#logLimitInput')`), "媒体库日志有任务日志上限设置");
ok(await ev(`!document.querySelector('.adm-pane').innerText.includes('仅保存在内存中') && !/扫描会依次完成/.test(document.querySelector('.adm-pane').innerText)`), "冗余提示文案已删除");
ok(await ev(`document.querySelector('.adm-pane').innerText.includes('Auto scan') || document.querySelector('.adm-pane').innerText.includes('自动扫描')`), "自动扫描标签已简化");
ok(await ev(`!document.querySelector('.adm-pane').innerText.includes('关闭后不会自动扫描')`), "自动扫描冗余说明已删除");

// 添加媒体库：仍加在页面内，可多次点击叠加多个小表单框，每个框可单独取消
await ev(`document.querySelector('#libAdd').click()`); await wait(120);
await ev(`document.querySelector('#libAdd').click()`); await wait(120);
ok(await ev(`document.querySelectorAll('.lib-add-box').length === 2 && !!document.querySelector('#libAddBoxes')`), "点击两次「添加媒体库」在页面内出现两个小表单框");
await ev(`document.querySelector('.lib-add-box [data-box-cancel]').click()`); await wait(120);
ok(await ev(`document.querySelectorAll('.lib-add-box').length === 1`), "每个小表单框的「取消」只撤掉该框");
await ev(`document.querySelector('.lib-add-box [data-box-cancel]').click()`); await wait(120);
ok(await ev(`document.querySelectorAll('.lib-add-box').length === 0`), "全部取消后小表单框全部消失");

// 顶部全局保存按钮 + 未保存黄色提示 + 浏览器离开提示
ok(await ev(`!!document.querySelector('#adminSaveBtn') && !!document.querySelector('#adminUnsaved')`), "管理页顶部有保存按钮与未保存提示");
ok(await ev(`document.querySelector('#adminUnsaved').hidden === true && state.adminDirty === false`), "未修改时未保存提示隐藏");
await ev(`(() => { const el = $('libThumbWidth'); el.value = '500'; el.dispatchEvent(new Event('input', { bubbles: true })); })()`);
await wait(120);
ok(await ev(`state.adminDirty === true && document.querySelector('#adminUnsaved').hidden === false`), "修改设置后黄色未保存提示出现");
ok(await ev(`(() => { const e = new Event('beforeunload', { cancelable: true }); window.dispatchEvent(e); return e.defaultPrevented; })()`), "未保存时关闭/离开触发浏览器原生提示");
await ev(`resetAdminPending(); renderAdmin();`); await wait(400);
ok(await ev(`state.adminDirty === false && document.querySelector('#adminUnsaved').hidden === true`), "重新加载后未保存提示清除");

await ev(`document.querySelector('.adm-tab[data-tab="activity"]').click()`);
await wait(500);
ok(await ev(`!!document.querySelector('#activityBody') && !!document.querySelector('#activityBody .log-filter')`), "活动页有分级筛选与记录区");
ok(await ev(`!!document.querySelector('#activityLimitInput') && /(任务日志上限|Task log limit)/.test(document.querySelector('.adm-pane').innerText)`), "活动页有任务日志上限设置");

await ev(`document.querySelector('.adm-tab[data-tab="announcement"]').click()`);
await wait(300);
ok(await ev(`!!document.querySelector('#annText') && !document.querySelector('#annSave')`), "公告页有 Markdown 编辑（保存改在顶部）");

await ev(`document.querySelector('.adm-tab[data-tab="custom"]').click()`);
await wait(300);
ok(await ev(`!!document.querySelector('#cbLabel') && !!document.querySelector('#cbKind') && !!document.querySelector('#cbPayload') && !document.querySelector('#cbSave') && document.querySelectorAll('.seg button[data-pref="cbEnabled"]').length === 2`), "自定义按钮页表单完整");

await ev(`document.querySelector('.adm-tab[data-tab="server"]').click()`);
await wait(300);
ok(await ev(`!!document.querySelector('#srvHost') && !document.querySelector('#srvSave') && !!document.querySelector('#brandTagline') && !!document.querySelector('#brandReset') && !!document.querySelector('#maintToggle') && document.querySelectorAll('.seg button[data-pref="srvTrust"]').length === 2 && document.querySelectorAll('.adm-pane .switch').length === 3 && !document.querySelector('#srvExt') && !document.querySelector('#srvHeight')`), "服务器页含监听/信任代理/副标题与三个开关且不含转码设置");

const saveBtns = await ev(`Array.from(document.querySelectorAll('.adm-pane .adm-save .btn-wide')).map(b => ({ w: b.getBoundingClientRect().width, green: getComputedStyle(b).backgroundColor }))`);
ok(saveBtns.length === 0 && await ev(`!!document.querySelector('#adminSaveBtn') && getComputedStyle(document.querySelector('#adminSaveBtn')).backgroundColor === "rgb(31, 136, 61)"`), "页面内无保存按钮，顶部有唯一绿色保存按钮", saveBtns);

await ev(`document.querySelector('#adminBack').click()`);
await wait(400);
ok(await ev(`state.view === 'feed'`), "返回推荐页");
ok(await ev(`scanTimer === null`), "离开管理页后停止轮询扫描状态");

const out = await ev(`(async () => { await doLogout(); return { me: state.me, view: state.view, auth: !!document.querySelector('#authUser') }; })()`);
await wait(300);
ok(out.me === null && out.auth, "退出登录回到未登录态", out);

collect();
ok(errs.length === 0, "无 JS 异常/console.error", errs);

cdp.close();
if (failures.length) { console.error("\n失败：" + failures.join("；")); process.exit(1); }
console.log("\n全部通过");
