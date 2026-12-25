// Minimal Chrome DevTools Protocol client and helpers (Node 22+ built-in WebSocket).
// Requires Chromium/Chrome started with --remote-debugging-port=9222.
const PORT = Number(process.env.CDP_PORT || 9222);

export async function newTab(url) {
  const r = await fetch(
    `http://127.0.0.1:${PORT}/json/new?${encodeURIComponent(url || "about:blank")}`,
    { method: "PUT" }
  );
  return await r.json();
}
export async function connect(wsUrl) {
  const ws = new WebSocket(wsUrl);
  await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
  let id = 0; const pending = new Map(); const events = [];
  ws.onmessage = (ev) => {
    const m = JSON.parse(ev.data);
    if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
    else events.push(m);
  };
  const send = (method, params = {}) => new Promise((res) => { const i = ++id; pending.set(i, res); ws.send(JSON.stringify({ id: i, method, params })); });
  return { send, events, close: () => ws.close() };
}
export async function evalJs(cdp, expression, awaitPromise = true) {
  const r = await cdp.send("Runtime.evaluate", { expression, awaitPromise, returnByValue: true });
  if (r.result && r.result.exceptionDetails) throw new Error(JSON.stringify(r.result.exceptionDetails));
  return r.result && r.result.result ? r.result.result.value : undefined;
}
export const waitMs = (ms) => new Promise((r) => setTimeout(r, ms));
