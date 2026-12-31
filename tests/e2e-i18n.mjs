// Language round-trip regression test.
//
// The bug this pins down: after switching zh -> en -> zh, text nodes that had been replaced with
// English used to stay English because translateTextNode() only recorded the original text when it
// contained CJK characters. Now every replacement records origText first.
//
// Requires a running instance. Defaults match tests/e2e.mjs (BASE env overrides).
import { newTab, connect, evalJs, waitMs } from "./cdp.mjs";

const BASE = process.env.BASE || "http://127.0.0.1:8800";
const tab = await newTab(`${BASE}/?e2e=1`);
const cdp = await connect(tab.webSocketDebuggerUrl);
await cdp.send("Runtime.enable");
await waitMs(1800);
const ev = (expr) => evalJs(cdp, expr);
const side = () => ev(`document.querySelector('.side')?.innerText || ''`);
const pickLang = async (code) => {
  await ev(`document.querySelector('#langBtn')?.click()`);
  await waitMs(250);
  await ev(`document.querySelector('.sheet-item[data-lang="${code}"]')?.click()`);
  await waitMs(600);
};

const fail = [];
await pickLang("zh");
const zh1 = await side();
await pickLang("en");
const en = await side();
await pickLang("zh");
const zh2 = await side();

if (!/管理员|未登录/.test(zh1)) fail.push("initial zh render");
if (!/Administrator|Not signed in/.test(en)) fail.push("en render");
if (!/管理员|未登录/.test(zh2)) fail.push("zh restored after round-trip");

// Admin labels are rendered from cached data: a language switch must re-render them too.
await ev(`fetch('/api/login',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({username:'admin',password:'testpass123'})})`);
await ev("location.reload()");
await waitMs(2400);
await ev("openAdmin()");
await waitMs(1200);
const adminZh = await ev(`document.querySelector('#adminBody')?.innerText.slice(0,300) || ''`);
await pickLang("en");
const adminEn = await ev(`document.querySelector('#adminBody')?.innerText.slice(0,300) || ''`);
await pickLang("zh");
const adminBack = await ev(`document.querySelector('#adminBody')?.innerText.slice(0,300) || ''`);
if (!/概览|运行状态|媒体库/.test(adminZh)) fail.push("admin zh");
if (!/Overview|Status|Libraries/i.test(adminEn)) fail.push("admin en");
if (!/概览|运行状态|媒体库/.test(adminBack)) fail.push("admin zh restored");

console.log(fail.length ? "FAILED: " + fail.join(", ") : "ALL PASS");
await cdp.send("Target.closeTarget", { targetId: tab.id }).catch(() => {});
process.exit(fail.length ? 1 : 0);
