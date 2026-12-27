// 通过 WebView2 调试端口在 DevToolbox 页面中执行一段 JS（开发调试用）
// 用法：node scripts/cdp-eval.mjs "expression"
const PORT = 9333;
const expr = process.argv[2];
if (!expr) {
  console.error("missing expression");
  process.exit(1);
}
const list = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
const page = list.find((t) => t.type === "page" && /5183/.test(t.url || ""));
if (!page) {
  console.error("no page target");
  process.exit(1);
}
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((res, rej) => {
  ws.addEventListener("open", res, { once: true });
  ws.addEventListener("error", rej, { once: true });
});
ws.addEventListener("message", (ev) => {
  const msg = JSON.parse(ev.data.toString());
  if (msg.id === 1) {
    console.log(JSON.stringify(msg.result?.result?.value ?? msg.result ?? msg.error));
    ws.close();
    process.exit(0);
  }
});
ws.send(
  JSON.stringify({
    id: 1,
    method: "Runtime.evaluate",
    params: { expression: expr, awaitPromise: true, returnByValue: true },
  })
);