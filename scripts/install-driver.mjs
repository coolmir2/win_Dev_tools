// 通过 WebView2 调试端口驱动「工具总览」的一键安装并检查/截图（仅开发调试用）
// 前置：$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9333'; pnpm tauri dev
// 用法：
//   node scripts/install-driver.mjs list
//   node scripts/install-driver.mjs click <工具名>        // 点击绿色安装按钮并确认
//   node scripts/install-driver.mjs confirm <工具名>      // 只点击安装按钮（停在确认弹窗）
//   node scripts/install-driver.mjs dismiss               // 关闭确认弹窗（点取消）
//   node scripts/install-driver.mjs state <工具名>
//   node scripts/install-driver.mjs cancel <工具名>
//   node scripts/install-driver.mjs shot <输出文件>
//   node scripts/install-driver.mjs wait <工具名> <idle|done|missing> [超时秒=180]
//   node scripts/install-driver.mjs goto <hash>
import fs from "node:fs";
import path from "node:path";

const PORT = 9333;
const [cmd, arg1, arg2, arg3] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function findTarget() {
  for (let i = 0; i < 60; i++) {
    try {
      const list = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
      const page = list.find((t) => t.type === "page" && /5183/.test(t.url || ""));
      if (page) return page;
    } catch {
      /* 还没起来 */
    }
    await sleep(1000);
  }
  throw new Error("未找到 WebView2 调试目标（9333），请带 --remote-debugging-port=9333 启动 dev");
}

const target = await findTarget();
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
  ws.addEventListener("open", resolve, { once: true });
  ws.addEventListener("error", reject, { once: true });
});
let seq = 0;
const pending = new Map();
ws.addEventListener("message", (ev) => {
  const msg = JSON.parse(typeof ev.data === "string" ? ev.data : ev.data.toString());
  if (msg.id && pending.has(msg.id)) {
    const { resolve, reject } = pending.get(msg.id);
    pending.delete(msg.id);
    if (msg.error) reject(new Error(JSON.stringify(msg.error)));
    else resolve(msg.result);
  }
});
function send(method, params = {}) {
  const id = ++seq;
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject });
    ws.send(JSON.stringify({ id, method, params }));
  });
}
async function evaluate(expression) {
  const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text || "evaluate failed");
  return r.result?.value;
}

const cardExpr = (name) =>
  `Array.from(document.querySelectorAll('.tool-card')).find(c => (c.querySelector('.tool-name')?.textContent || '').trim() === ${JSON.stringify(name)})`;

async function stateOf(name) {
  const raw = await evaluate(`(() => {
    const card = ${cardExpr(arg1)};
    if (!card) return JSON.stringify(null);
    const btn = card.querySelector('.btn-install');
    const box = card.querySelector('.tool-install-box');
    const fill = card.querySelector('.tool-bar-fill');
    const modal = document.querySelector('.modal');
    return JSON.stringify({
      name: ${JSON.stringify(arg1)},
      badge: (card.querySelector('.badge')?.textContent || '').trim(),
      version: (card.querySelector('.tool-ver')?.textContent || '').trim(),
      installBtn: btn ? { text: btn.textContent.trim(), disabled: btn.disabled, title: btn.title } : null,
      installing: box ? {
        message: (box.querySelector('.tool-install-msg')?.textContent || '').trim(),
        pct: (box.querySelector('.tool-install-pct')?.textContent || '').trim(),
        foot: (box.querySelector('.tool-install-foot span')?.textContent || '').trim(),
        cancel: !!box.querySelector('.tool-install-foot .btn'),
        barWidth: fill ? fill.style.width : '',
        indet: fill ? fill.classList.contains('indet') : false,
      } : null,
      modal: modal ? modal.innerText.trim() : null,
      toasts: Array.from(document.querySelectorAll('.toast')).map(x => x.textContent.trim()),
    });
  })()`);
  return JSON.parse(raw || "null");
}

if (cmd === "list") {
  const raw = await evaluate(`(() => {
    const rows = Array.from(document.querySelectorAll('.tool-card')).map(c => ({
      name: (c.querySelector('.tool-name')?.textContent || '').trim(),
      badge: (c.querySelector('.badge')?.textContent || '').trim(),
      version: (c.querySelector('.tool-ver')?.textContent || '').trim(),
      install: !!c.querySelector('.btn-install'),
      btnDisabled: c.querySelector('.btn-install')?.disabled ?? null,
      source: c.querySelector('.btn-install')?.title || '',
    }));
    return JSON.stringify(rows);
  })()`);
  console.log(JSON.stringify(JSON.parse(raw), null, 1));
} else if (cmd === "goto") {
  await evaluate(`location.hash = ${JSON.stringify(arg1)}; true`);
  await sleep(1200);
  console.log("ok");
} else if (cmd === "state") {
  console.log(JSON.stringify(await stateOf(arg1), null, 1));
} else if (cmd === "confirm") {
  const r = await evaluate(`(() => {
    const card = ${cardExpr(arg1)};
    if (!card) return 'no carD';
    const btn = card.querySelector('.btn-install');
    if (!btn) return 'no install btn';
    btn.click();
    return 'clicked';
  })()`);
  await sleep(450);
  const s = await stateOf(arg1);
  console.log(r, "\nmodal:", s?.modal);
} else if (cmd === "dismiss") {
  await evaluate(`(() => { const b = Array.from(document.querySelectorAll('.modal-foot .btn')).find(x => !x.classList.contains('btn-primary')); b?.click(); return !!b; })()`);
  await sleep(300);
  console.log("dismissed");
} else if (cmd === "click") {
  const r = await evaluate(`(() => {
    const card = ${cardExpr(arg1)};
    if (!card) return 'no card';
    const btn = card.querySelector('.btn-install');
    if (!btn) return 'no install btn';
    if (btn.disabled) return 'btn disabled';
    btn.click();
    return 'clicked';
  })()`);
  await sleep(450);
  const modalText = await evaluate(`document.querySelector('.modal')?.innerText.trim() || ''`);
  if (modalText) {
    // 先记录确认弹窗文本，再点「开始安装」
    console.log("CONFIRM_DIALOG:\n" + modalText + "\n---");
    await evaluate(`document.querySelector('.modal-foot .btn-primary')?.click(); true`);
    await sleep(300);
  }
  console.log("start:", r);
  console.log(JSON.stringify(await stateOf(arg1)));
} else if (cmd === "cancel") {
  const r = await evaluate(`(() => {
    const card = ${cardExpr(arg1)};
    const b = card?.querySelector('.tool-install-foot .btn');
    if (!b) return 'no cancel btn';
    b.click();
    return 'cancel clicked';
  })()`);
  await sleep(800);
  console.log(r);
  console.log(JSON.stringify(await stateOf(arg1)));
} else if (cmd === "wait") {
  const mode = arg2 || "idle";
  const timeout = Number(arg3 || 240) * 1000;
  const start = Date.now();
  let last = "";
  while (Date.now() - start < timeout) {
    const s = await stateOf(arg1);
    const snap = JSON.stringify(s);
    if (snap !== last) {
      last = snap;
      console.log(new Date().toISOString().slice(11, 19), snap);
    }
    if (mode === "idle" && s && !s.installing && !s.installBtn?.disabled) break;
    if (mode === "done" && s && s.installing == null && s.badge !== "未安装" && s.badge !== "版本未知") break;
    if (mode === "missing" && s && s.installing == null) break;
    await sleep(600);
  }
  console.log("final:", JSON.stringify(await stateOf(arg1)));
} else if (cmd === "shot") {
  const out = path.resolve(arg1 || "screenshots/tmp.png");
  fs.mkdirSync(path.dirname(out), { recursive: true });
  const shot = await send("Page.captureScreenshot", { format: "png", fromSurface: true });
  fs.writeFileSync(out, Buffer.from(shot.data, "base64"));
  console.log("saved", out);
} else {
  console.error("unknown cmd");
  process.exit(1);
}
ws.close();
process.exit(0);