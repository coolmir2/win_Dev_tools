<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Download, DownloadCloud, ExternalLink, FolderOpen, Link2, PackageCheck, Play, Square, Terminal, X } from "lucide-vue-next";
import { api } from "@/api";
import { confirmAction } from "@/composables/confirm";
import { toast, toastError } from "@/composables/toast";
import { formatSize } from "@/utils/format";
import type { CatalogInstalled, DownloadProgress } from "@/types";

interface EditorMeta {
  key: string;
  homepage: string;
  sourceHint: string;
}

interface CatalogItem {
  name: string;
  id: string;
  desc: string;
  tag: string;
  /** 有 editor 时走「直接下载官方安装包」，否则走 winget */
  editor?: EditorMeta;
}

const catalog: { group: string; items: CatalogItem[] }[] = [
  {
    group: "运行时与语言",
    items: [
      { name: "Node.js LTS", id: "OpenJS.NodeJS.LTS", desc: "前端运行时，含 npm", tag: "必备" },
      { name: "pnpm", id: "pnpm.pnpm", desc: "磁盘占用低的包管理器", tag: "推荐" },
      { name: "nvm-windows", id: "CoreyButler.NVMforWindows", desc: "Node.js 多版本管理（nvm）", tag: "" },
      { name: "fnm", id: "Schniz.fnm", desc: "高速 Node.js 版本管理器", tag: "" },
      { name: "Python 3.13", id: "Python.Python.3.13", desc: "脚本 / 自动化（当前稳定版）", tag: "必备" },
      { name: "Go", id: "GoLang.Go", desc: "编译型后端语言", tag: "" },
      { name: "Rust (rustup)", id: "Rustlang.Rustup", desc: "Tauri 后端依赖", tag: "推荐" },
      { name: ".NET SDK 8", id: "Microsoft.DotNet.SDK.8", desc: "C# / WinForm / WPF", tag: "" },
      { name: "Temurin JDK 21", id: "EclipseAdoptium.Temurin.21.JDK", desc: "Java 运行时", tag: "" },
    ],
  },
  {
    group: "编辑器与终端",
    items: [
      {
        name: "Visual Studio Code",
        id: "editor:vscode",
        desc: "微软主力代码编辑器，轻量、插件生态丰富（exe 安装包）",
        tag: "必备",
        editor: { key: "vscode", homepage: "https://code.visualstudio.com/", sourceHint: "微软官方源" },
      },
      {
        name: "HBuilderX",
        id: "editor:hbuilderx",
        desc: "uni-app / 前端开发工具，zip 绿色包解压即用",
        tag: "国内源",
        editor: { key: "hbuilderx", homepage: "https://www.dcloud.io/hbuilderx.html", sourceHint: "DCloud 官方 CDN（国内）" },
      },
      {
        name: "微信开发者工具",
        id: "editor:wechat",
        desc: "小程序 / 公众号开发调试稳定版（exe 安装包）",
        tag: "国内源",
        editor: {
          key: "wechat",
          homepage: "https://developers.weixin.qq.com/miniprogram/dev/devtools/download.html",
          sourceHint: "腾讯官方 CDN（国内）",
        },
      },
      {
        name: "TRAE 国内版",
        id: "editor:trae",
        desc: "字节 AI 原生 IDE，内置智能体与代码补全",
        tag: "国内源",
        editor: { key: "trae", homepage: "https://www.trae.cn/ide/download", sourceHint: "字节官方 CDN（国内）" },
      },
      {
        name: "Cursor",
        id: "editor:cursor",
        desc: "AI 代码编辑器，支持多模型协作（exe 安装包）",
        tag: "AI IDE",
        editor: { key: "cursor", homepage: "https://www.cursor.com/", sourceHint: "Cursor 官方源" },
      },
      {
        name: "Sublime Text",
        id: "editor:sublime",
        desc: "启动极快的轻量文本 / 代码编辑器",
        tag: "轻量",
        editor: { key: "sublime", homepage: "https://www.sublimetext.com/download", sourceHint: "Sublime HQ 官方源" },
      },
      {
        name: "IntelliJ IDEA 社区版",
        id: "editor:idea",
        desc: "Java / Kotlin 开发 IDE（免费社区版）",
        tag: "Java",
        editor: { key: "idea", homepage: "https://www.jetbrains.com/idea/download/", sourceHint: "JetBrains 官方源" },
      },
      {
        name: "Android Studio",
        id: "editor:androidstudio",
        desc: "Android 官方 IDE，含 SDK 管理器与模拟器（exe 安装包）",
        tag: "Android",
        editor: { key: "androidstudio", homepage: "https://developer.android.com/studio", sourceHint: "Google 官方源" },
      },
      {
        name: "JetBrains Toolbox",
        id: "editor:toolbox",
        desc: "统一管理 IntelliJ IDEA、PyCharm、WebStorm 等",
        tag: "",
        editor: { key: "toolbox", homepage: "https://www.jetbrains.com/toolbox-app/", sourceHint: "JetBrains 官方源" },
      },
      { name: "Windows Terminal", id: "Microsoft.WindowsTerminal", desc: "多标签终端", tag: "推荐" },
      { name: "PowerShell 7", id: "Microsoft.PowerShell", desc: "新版跨平台 Shell", tag: "推荐" },
      { name: "Notepad++", id: "Notepad++.Notepad++", desc: "轻量文本编辑", tag: "" },
      { name: "Everything", id: "voidtools.Everything", desc: "秒级文件搜索", tag: "实用" },
    ],
  },
  {
    group: "数据库与容器",
    items: [
      { name: "Docker Desktop", id: "Docker.DockerDesktop", desc: "容器环境（依赖 WSL2）", tag: "" },
      { name: "MySQL 8", id: "Oracle.MySQL", desc: "关系型数据库", tag: "" },
      { name: "PostgreSQL 18", id: "PostgreSQL.PostgreSQL.18", desc: "关系型数据库（当前稳定版）", tag: "" },
      { name: "DBeaver", id: "DBeaver.DBeaver.Community", desc: "通用数据库客户端", tag: "推荐" },
    ],
  },
  {
    group: "基础工具",
    items: [
      { name: "Git", id: "Git.Git", desc: "版本控制", tag: "必备" },
      { name: "7-Zip", id: "7zip.7zip", desc: "压缩解压", tag: "必备" },
      { name: "Postman", id: "Postman.Postman", desc: "接口调试", tag: "" },
      { name: "MSVC 生成工具 2022", id: "Microsoft.VisualStudio.2022.BuildTools", desc: "C++ 编译工具链（含 cl.exe / MSVC），安装约需数分钟", tag: "推荐" },
      { name: "LLVM / Clang", id: "LLVM.LLVM", desc: "clang 编译器与 llvm 工具链", tag: "" },
    ],
  },
];

const wingetReady = ref(false);
const group = ref("全部");
const downloadDir = ref("");
const url = ref("");
const fileName = ref("");
const downloads = reactive<DownloadProgress[]>([]);
const logs = reactive<Record<string, { name: string; lines: string[]; state: string }>>({});
const busy = reactive<Record<string, boolean>>({});
const editorBusy = reactive<Record<string, boolean>>({});
/** 本机已检测到的已安装软件，key 为清单 item.id */
const installed = reactive<Record<string, CatalogInstalled>>({});
const unlisteners: UnlistenFn[] = [];
/** 已从列表移除的任务，迟到的进度事件直接丢弃，避免「复活」 */
const ignored = new Set<string>();

const groups = ["全部", ...catalog.map((c) => c.group)];
const visible = computed(() =>
  group.value === "全部" ? catalog : catalog.filter((c) => c.group === group.value)
);
const activeCount = computed(() => downloads.filter((d) => d.state === "running").length);
/** 当前分组下已检测到的已安装数量 */
const installedCount = computed(() => visible.value.reduce((n, g) => n + g.items.filter((i) => installed[i.id]).length, 0));

function guessName(rawUrl: string): string {
  try {
    const u = new URL(rawUrl);
    const last = u.pathname.split("/").filter(Boolean).pop() || "download.bin";
    return decodeURIComponent(last);
  } catch {
    return "";
  }
}

async function copyCommand(id: string) {
  try {
    await navigator.clipboard.writeText(`winget install --id ${id} -e`);
    toast("命令已复制", "ok");
  } catch {
    toast("复制失败", "err");
  }
}

async function startDownload() {
  if (!url.value.trim()) {
    toast("先粘贴下载链接", "warn");
    return;
  }
  const name = fileName.value.trim() || guessName(url.value.trim());
  if (!name) {
    toast("无法从链接推断文件名，请手动填写", "warn");
    return;
  }
  try {
    // 必须使用后端返回的真实任务 id：进度与取消都靠它匹配
    const id = await api.startDownload(url.value.trim(), name, downloadDir.value);
    downloads.unshift({
      id,
      fileName: name,
      received: 0,
      total: 0,
      state: "running",
      message: "准备中",
    });
    toast(`开始下载 ${name}`, "ok");
  } catch (e) {
    toastError(e);
  }
}

async function loadDefaultDir() {
  try {
    downloadDir.value = await api.defaultDownloadDir();
  } catch (e) {
    toastError(e);
  }
}

async function detectInstalled() {
  try {
    const list = await api.detectCatalogInstalled();
    for (const key of Object.keys(installed)) delete installed[key];
    for (const it of list) installed[it.id] = it;
  } catch {
    /* 探测失败不影响下载与安装主流程 */
  }
}

function installedTip(info: CatalogInstalled): string {
  const parts = [`已通过${info.source}检测到`];
  if (info.version) parts.push(`版本 ${info.version}`);
  if (info.location) parts.push(info.location);
  return parts.join(" · ");
}

async function downloadEditor(item: CatalogItem) {
  const ed = item.editor;
  if (!ed || editorBusy[ed.key]) return;
  editorBusy[ed.key] = true;
  try {
    // 只解析并下载官方安装包，不执行、不静默安装，下载完成后由用户自行安装
    const info = await api.resolveEditorDownload(ed.key);
    const dir = downloadDir.value.trim() || (await api.defaultDownloadDir());
    if (!dir) {
      toast("未获取到下载目录，请先在上方填写保存目录", "warn");
      return;
    }
    if (!downloadDir.value.trim()) downloadDir.value = dir;
    const id = await api.startDownload(info.url, info.fileName, dir);
    downloads.unshift({
      id,
      fileName: info.fileName,
      received: 0,
      total: 0,
      state: "running",
      message: "准备中",
    });
    toast(`开始下载 ${item.name}${info.version ? " " + info.version : ""}（${info.source}）`, "ok");
  } catch (e) {
    toastError(e);
  } finally {
    editorBusy[ed.key] = false;
  }
}

async function openHomepage(url: string) {
  try {
    await api.openUrl(url);
  } catch (e) {
    toastError(e);
  }
}

async function reveal(path: string) {
  try {
    await api.revealInExplorer(path);
  } catch (e) {
    toastError(e);
  }
}

async function clearList() {
  const running = downloads.filter((d) => d.state === "running");
  if (running.length) {
    const ok = await confirmAction({
      title: "清空下载列表",
      message: `还有 ${running.length} 个下载正在进行，清空列表会同时取消这些任务。`,
      danger: true,
      confirmText: "取消并清空",
    });
    if (!ok) return;
    for (const d of running) {
      ignored.add(d.id);
      try {
        await api.cancelDownload(d.id);
      } catch {
        /* 任务可能刚好结束 */
      }
    }
  }
  for (const d of downloads) ignored.add(d.id);
  downloads.splice(0, downloads.length);
}

async function install(item: CatalogItem) {
  if (busy[item.id]) return;
  busy[item.id] = true;
  logs[item.id] = { name: item.name, lines: [], state: "running" };
  try {
    toast(await api.wingetInstall(item.id, item.name), "ok");
  } catch (e) {
    busy[item.id] = false;
    toastError(e);
  }
}

async function cancel(id: string) {
  try {
    await api.cancelDownload(id);
  } catch (e) {
    toastError(e);
  }
}

async function openDir() {
  try {
    await api.openFolder(downloadDir.value);
  } catch (e) {
    toastError(e);
  }
}

onMounted(async () => {
  try {
    wingetReady.value = await api.wingetAvailable();
    downloadDir.value = await api.defaultDownloadDir();
  } catch {
    downloadDir.value = "C:\\Users\\Public\\Downloads";
  }
  void detectInstalled();
  try {
    const u1 = await listen<DownloadProgress>("download-progress", (ev) => {
      const p = ev.payload;
      if (ignored.delete(p.id)) return;
      const idx = downloads.findIndex((d) => d.id === p.id);
      if (idx >= 0) {
        downloads[idx] = { ...p };
      } else {
        downloads.unshift({ ...p });
      }
      if (p.state !== "running") {
        toast(`${p.fileName}：${p.state === "done" ? "下载完成" : p.state === "canceled" ? "已取消" : p.message}`, p.state === "done" ? "ok" : "err");
      }
    });
    const u2 = await listen<{ id: string; name: string; line: string; state: string }>("winget-log", (ev) => {
      const { id, name, line, state } = ev.payload;
      if (!logs[id]) logs[id] = { name, lines: [], state };
      if (line) {
        logs[id].lines.push(line);
        if (logs[id].lines.length > 400) logs[id].lines.splice(0, logs[id].lines.length - 400);
      }
      logs[id].state = state;
      if (state !== "running") {
        busy[id] = false;
        toast(`${name}：${line}`, state === "done" ? "ok" : "err", 5000);
        if (state === "done") void detectInstalled();
      }
    });
    unlisteners.push(u1, u2);
  } catch {
    /* 浏览器预览环境忽略 */
  }
});

onUnmounted(() => unlisteners.forEach((u) => u()));
</script>

<template>
  <div class="page">
    <div class="grid grid-2">
      <div class="card">
        <div class="card-head">
          <div>
            <div class="card-title"><Link2 :size="14" /> 按链接下载</div>
            <div class="card-desc">粘贴任意 http/https 直链，下载到本地目录并显示进度</div>
          </div>
        </div>
        <div class="card-body vstack" style="gap: 10px">
          <input v-model="url" class="input mono" placeholder="https://example.com/tool-node-v22.zip" @input="fileName = ''" />
          <div class="hstack">
            <input v-model="fileName" class="input mono" :placeholder="guessName(url) || '文件名（留空自动识别）'" />
            <button class="btn btn-primary" @click="startDownload"><DownloadCloud :size="14" /> 开始下载</button>
          </div>
          <div class="hstack">
            <input v-model="downloadDir" class="input mono" placeholder="保存目录" />
            <button class="btn" @click="loadDefaultDir">默认</button>
            <button class="btn btn-icon" @click="openDir"><FolderOpen :size="14" /></button>
          </div>
        </div>
      </div>

      <div class="card">
        <div class="card-head">
          <div>
            <div class="card-title"><PackageCheck :size="14" /> winget 一键安装</div>
            <div class="card-desc">调用系统 winget 静默安装，安装日志实时回显</div>
          </div>
          <span class="badge" :class="wingetReady ? 'badge-ok' : 'badge-err'">{{ wingetReady ? "winget 可用" : "winget 不可用" }}</span>
        </div>
        <div class="card-body">
          <div v-if="Object.keys(logs).length === 0" class="empty" style="padding: 20px 8px">
            <Terminal :size="24" />
            点击右侧清单里的「安装」，这里会显示实时日志
          </div>
          <div v-for="(log, id) in logs" :key="id" style="margin-bottom: 12px">
            <div class="between" style="margin-bottom: 6px">
              <div class="hstack">
                <span class="dot" :class="log.state === 'done' ? 'dot-ok' : log.state === 'error' ? 'dot-err' : 'dot-warn'" />
                <b style="font-weight: 500">{{ log.name }}</b>
                <span class="small mute">{{ log.state === "running" ? "安装中" : log.state === "done" ? "完成" : "失败" }}</span>
              </div>
              <button class="btn btn-sm btn-ghost" @click="delete logs[id]"><X :size="12" /></button>
            </div>
            <pre class="code" style="max-height: 120px">{{ log.lines.slice(-8).join("\n") || "等待输出…" }}</pre>
          </div>
        </div>
      </div>
    </div>

    <div v-if="downloads.length" class="card">
      <div class="card-head">
        <div class="card-title"><DownloadCloud :size="14" /> 下载任务 <span class="badge badge-info">{{ activeCount }} 进行中</span></div>
        <button class="btn btn-sm btn-ghost" @click="clearList">清空列表</button>
      </div>
      <div class="card-body vstack" style="gap: 12px">
        <div v-for="d in downloads" :key="d.id">
          <div class="between" style="margin-bottom: 5px">
            <div class="hstack grow" style="min-width: 0">
              <span class="mono ellipsis">{{ d.fileName }}</span>
              <span class="badge" :class="d.state === 'done' ? 'badge-ok' : d.state === 'running' ? 'badge-info' : 'badge-err'">
                {{ d.state === "running" ? d.message : d.state === "done" ? "已完成" : d.state === "canceled" ? "已取消" : "失败" }}
              </span>
            </div>
            <div class="hstack">
              <span class="small mute mono">
                {{ formatSize(d.received) }}<template v-if="d.total"> / {{ formatSize(d.total) }}</template>
              </span>
              <button v-if="d.state === 'running'" class="btn btn-sm btn-ghost" @click="cancel(d.id)"><Square :size="12" /> 取消</button>
              <button v-if="d.state === 'done'" class="btn btn-sm btn-ghost" @click="reveal(d.message)"><FolderOpen :size="12" /></button>
            </div>
          </div>
          <div class="bar">
            <div
              class="bar-fill"
              :class="d.state === 'done' ? 'ok' : d.state === 'error' ? 'err' : ''"
              :style="{ width: d.total ? `${Math.min(100, (d.received / d.total) * 100)}%` : d.state === 'done' ? '100%' : '30%' }"
            />
          </div>
        </div>
      </div>
    </div>

    <div class="card">
      <div class="card-head">
        <div class="hstack wrap">
          <button v-for="g in groups" :key="g" class="chip" :class="{ active: group === g }" @click="group = g">{{ g }}</button>
        </div>
        <span class="small mute">
          绿色按钮直接下载官方安装包（国内源优先），其余由 winget 安装
          <template v-if="installedCount"> · 已检测到 {{ installedCount }} 个已安装</template>
        </span>
      </div>
      <div class="card-body">
        <div v-for="g in visible" :key="g.group" style="margin-bottom: 16px">
          <div class="small mute" style="margin-bottom: 8px">{{ g.group }}</div>
          <div class="tool-grid">
            <div v-for="item in g.items" :key="item.id" class="tool-card">
              <div class="tool-card-top">
                <div>
                  <div class="tool-name">
                    {{ item.name }}
                    <span v-if="item.tag" class="badge badge-info">{{ item.tag }}</span>
                    <span v-if="installed[item.id]" class="badge badge-ok badge-installed" :title="installedTip(installed[item.id])">
                      已安装<template v-if="installed[item.id].version"> {{ installed[item.id].version }}</template>
                    </span>
                  </div>
                  <div class="tool-hint">{{ item.desc }}</div>
                </div>
              </div>
              <div class="tool-path" :title="installed[item.id]?.location || (item.editor ? item.editor.sourceHint : item.id)">
                {{ installed[item.id]?.location || (item.editor ? item.editor.sourceHint : item.id) }}
              </div>
              <div class="tool-actions">
                <template v-if="item.editor">
                  <button
                    class="btn btn-sm"
                    :class="{ 'btn-install': !installed[item.id] }"
                    :disabled="editorBusy[item.editor.key]"
                    @click="downloadEditor(item)"
                  >
                    <Download :size="12" /> {{ editorBusy[item.editor.key] ? "解析中…" : installed[item.id] ? "重新下载" : "下载安装包" }}
                  </button>
                  <button class="btn btn-sm btn-ghost" @click="openHomepage(item.editor.homepage)">
                    <ExternalLink :size="12" /> 官网
                  </button>
                </template>
                <template v-else>
                  <button class="btn btn-sm" :disabled="!wingetReady || busy[item.id]" @click="install(item)">
                    <Play :size="12" /> {{ busy[item.id] ? "安装中…" : installed[item.id] ? "重装" : "安装" }}
                  </button>
                  <button class="btn btn-sm btn-ghost" @click="copyCommand(item.id)">复制命令</button>
                </template>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
