// 通过 WebView2 远程调试端口驱动 DevToolbox 界面并逐页截图（仅开发期使用）
// 用法：node scripts/ui-shots.mjs [输出目录] [主题 dark|light]
import fs from "node:fs";
import path from "node:path";

const OUT_DIR = process.argv[2] || "screenshots";
const THEME = process.argv[3] || "";
const PORT = 9333;

const PAGES = [
  { hash: "#/dev/tools", file: "01-工具总览" },
  { hash: "#/dev/env", file: "02-环境变量" },
  { hash: "#/dev/downloads", file: "03-下载中心" },
  { hash: "#/dev/packages", file: "04-软件包配置" },
  { hash: "#/app/apps", file: "05-应用管理" },
  { hash: "#/app/residue", file: "06-残留检查" },
  { hash: "#/app/components", file: "07-系统组件" },
  { hash: "#/local/monitor", file: "08-系统监控" },
  { hash: "#/local/doctor", file: "09-环境诊断" },
];

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function findTarget() {
  for (let i = 0; i < 40; i++) {
    try {
      const res = await fetch(`http://127.0.0.1:${PORT}/json`);
      const list = await res.json();
      const page = list.find((t) => t.type === "page" && /5183/.test(t.url || ""));
      if (page) return page;
    } catch {
      /* 还没起来 */
    }
    await sleep(1000);
  }
  throw new Error("未找到 WebView2 调试目标，请确认已带 --remote-debugging-port 启动");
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
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.text || "evaluate failed");
  return r.result?.value;
}

await send("Page.enable");
await send("Runtime.enable");

const outDir = path.resolve(OUT_DIR);
fs.mkdirSync(outDir, { recursive: true });

// 视口尺寸信息
const info = await evaluate("JSON.stringify({w: innerWidth, h: innerHeight, dpr: devicePixelRatio})");
console.log("viewport:", info);

// 主题处理：dark / light 通过点击左下角主题按钮切换；system 则保持默认
if (THEME === "dark" || THEME === "light") {
  const cur = await evaluate("document.documentElement.dataset.theme");
  if (cur !== THEME) {
    await evaluate("document.querySelector('.theme-btn').click(); true");
    await sleep(400);
  }
  console.log("theme:", await evaluate("document.documentElement.dataset.theme"));
}

const results = [];
for (const p of PAGES) {
  await evaluate(`location.hash = ${JSON.stringify(p.hash)}; true`);
  await sleep(600);
  // 等页面数据加载完：没有加载条 / 旋转图标，且内容区出现 .page
  for (let i = 0; i < 60; i++) {
    const busy = await evaluate(
      "!!document.querySelector('.page .loading-line, .page .spin') || !document.querySelector('.page')"
    );
    if (!busy) break;
    await sleep(500);
  }
  await sleep(900); // 让动画和图表数据稳定
  const b64 = await evaluate(
    "(() => { return document.documentElement.dataset.theme; })()"
  );
  const shot = await send("Page.captureScreenshot", { format: "png", fromSurface: true });
  const file = path.join(outDir, `${p.file}.png`);
  fs.writeFileSync(file, Buffer.from(shot.data, "base64"));
  results.push({ file, hash: p.hash, theme: b64 });
  console.log("saved", file);
}

console.log(JSON.stringify(results, null, 2));
ws.close();
process.exit(0);