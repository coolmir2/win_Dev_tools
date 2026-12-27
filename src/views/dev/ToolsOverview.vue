<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { ArrowLeftRight, Boxes, CheckCircle2, Copy, Download, FolderOpen, Globe, LoaderCircle, RefreshCw, Search, ShieldAlert, TriangleAlert, X } from "lucide-vue-next";
import StatCard from "@/components/StatCard.vue";
import { api } from "@/api";
import { confirmAction } from "@/composables/confirm";
import { toast, toastError } from "@/composables/toast";
import {
  cancelToolInstall,
  initToolInstall,
  installTasks,
  startToolInstall,
  type InstallPhase,
  type InstallTask,
} from "@/composables/toolInstall";
import { formatSize, shortPath } from "@/utils/format";
import type { Dashboard, JdkReport, NodeReport, RemoteNodeVersion, ToolItem } from "@/types";

const tools = ref<ToolItem[]>([]);
const dash = ref<Dashboard | null>(null);
const loading = ref(false);
const loadError = ref("");
const search = ref("");
const cat = ref("全部");

// ---- JDK 多版本切换 ----
const jdkReport = ref<JdkReport | null>(null);
const jdkModal = ref(false);
const jdkPick = ref("");
const fixSystemPath = ref(true);
const switchingJdk = ref(false);
const jdkCount = computed(() => jdkReport.value?.jdks.length || 0);
const hasSysConflict = computed(() => (jdkReport.value?.systemConflicts.length || 0) > 0);

function samePath(a: string, b: string): boolean {
  const f = (s: string) => s.trim().replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
  return !!a && !!b && f(a) === f(b);
}

const canApplyJdk = computed(() => {
  const r = jdkReport.value;
  if (!r || !jdkPick.value) return false;
  if (!samePath(jdkPick.value, r.javaHome)) return true;
  // 已选当前版本时，只有在勾选了「清理系统 PATH 冲突」时才允许应用
  return fixSystemPath.value && hasSysConflict.value;
});
const applyJdkLabel = computed(() => {
  if (switchingJdk.value) return "正在切换…";
  const r = jdkReport.value;
  if (!r || !samePath(jdkPick.value, r.javaHome)) return "应用切换";
  return fixSystemPath.value && hasSysConflict.value ? "清理冲突并应用" : "已是当前版本";
});

// ---- Node.js 多版本切换 ----
const nodeReport = ref<NodeReport | null>(null);
const nodeModal = ref(false);
const nodePick = ref("");
const fixNodeSystemPath = ref(true);
const switchingNode = ref(false);
const nodeCount = computed(() => nodeReport.value?.nodes.length || 0);
/** 系统 PATH 中会抢先命中、且不是当前所选版本的 node 目录 */
const nodeConflicts = computed(() =>
  (nodeReport.value?.systemConflicts || []).filter((c) => !samePath(c, nodePick.value))
);
const nodeOnPath = computed(() => nodeReport.value?.nodes.find((n) => n.isOnPath) || null);
const canApplyNode = computed(() => {
  const r = nodeReport.value;
  if (!r || !nodePick.value) return false;
  if (!nodeOnPath.value || !samePath(nodePick.value, nodeOnPath.value.path)) return true;
  return fixNodeSystemPath.value && nodeConflicts.value.length > 0;
});
const applyNodeLabel = computed(() => {
  if (switchingNode.value) return "正在切换…";
  const cur = nodeOnPath.value;
  if (!cur || !samePath(nodePick.value, cur.path)) return "应用切换";
  return fixNodeSystemPath.value && nodeConflicts.value.length > 0 ? "清理冲突并应用" : "已是当前版本";
});

// 在线可安装的 LTS 版本
const remoteNodes = ref<RemoteNodeVersion[] | null>(null);
const remoteNodeLoading = ref(false);
const remoteNodeError = ref("");
const installingNodeVer = ref("");

async function loadRemoteNodes(force = false) {
  if (!force && (remoteNodes.value !== null || remoteNodeLoading.value)) return;
  remoteNodeLoading.value = true;
  remoteNodeError.value = "";
  try {
    remoteNodes.value = await api.listRemoteNodeVersions();
  } catch (e) {
    remoteNodes.value = [];
    remoteNodeError.value = String(e);
  } finally {
    remoteNodeLoading.value = false;
  }
}

async function openNodeSwitch() {
  try {
    const r = await api.listNodes();
    nodeReport.value = r;
    if (!r.nodes.length) {
      toast("没有扫描到已安装的 Node.js", "warn");
      return;
    }
    nodePick.value = r.nodes.find((n) => n.isOnPath)?.path || r.nodes[0].path;
    fixNodeSystemPath.value = r.systemConflicts.length > 0;
    nodeModal.value = true;
    loadRemoteNodes();
  } catch (e) {
    toastError(e);
  }
}

function closeNodeModal() {
  if (!switchingNode.value && !installingNodeVer.value) nodeModal.value = false;
}

async function applyNodeSwitch() {
  const r = nodeReport.value;
  if (!r || !nodePick.value || switchingNode.value) return;
  switchingNode.value = true;
  try {
    const fix = fixNodeSystemPath.value && nodeConflicts.value.length > 0;
    const msg = await api.switchNode(nodePick.value, fix);
    toast(msg, "ok", 7000);
    nodeModal.value = false;
    await load();
  } catch (e) {
    toastError(e);
  } finally {
    switchingNode.value = false;
  }
}

async function installRemoteNode(v: RemoteNodeVersion) {
  if (installingNodeVer.value) return;
  const ok = await confirmAction({
    title: `下载并安装 Node.js v${v.version}`,
    message: `下载来源：npmmirror 国内镜像 · 约 30 MB`,
    detail: `将解压到 %LOCALAPPDATA%\\DevToolbox\\tools\\node-versions\\v${v.version}，不会修改 PATH。安装完成后需要在列表中选中它并点「应用切换」才会生效。`,
    confirmText: "开始下载",
    cancelText: "取消",
  });
  if (!ok) return;
  installingNodeVer.value = v.version;
  try {
    const msg = await api.installNodeVersion(v.version);
    toast(msg, "ok", 6000);
    const r = await api.listNodes();
    nodeReport.value = r;
    const hit =
      r.nodes.find((n) => n.source === "DevToolbox" && n.version === v.version) ||
      r.nodes.find((n) => n.version === v.version);
    if (hit) nodePick.value = hit.path;
  } catch (e) {
    toastError(e);
  } finally {
    installingNodeVer.value = "";
  }
}

const cats = computed(() => Array.from(new Set(tools.value.map((t) => t.category))));
const okCount = computed(() => tools.value.filter((t) => t.status !== "missing").length);
const missing = computed(() => tools.value.filter((t) => t.status === "missing"));

const filtered = computed(() => {
  const kw = search.value.trim().toLowerCase();
  return tools.value.filter((t) => {
    const hitCat = cat.value === "全部" || (cat.value === "缺失" ? t.status === "missing" : t.category === cat.value);
    const hitKw = !kw || (t.name + t.command + (t.path || "")).toLowerCase().includes(kw);
    return hitCat && hitKw;
  });
});

async function load() {
  loading.value = true;
  loadError.value = "";
  try {
    const [list, d, jr, nr] = await Promise.all([
      api.scanToolchains(),
      api.dashboard().catch(() => null),
      api.listJdks().catch(() => null),
      api.listNodes().catch(() => null),
    ]);
    tools.value = list;
    dash.value = d;
    jdkReport.value = jr;
    nodeReport.value = nr;
  } catch (e) {
    loadError.value = e instanceof Error ? `扫描失败：${e.message}` : "扫描失败，请重试";
    toastError(e);
  } finally {
    loading.value = false;
  }
}

async function openDir(t: ToolItem) {
  if (!t.path) return;
  try {
    await api.openToolLocation(t.path);
  } catch (e) {
    toastError(e);
  }
}

async function openHome(t: ToolItem) {
  try {
    await api.openUrl(t.homepage);
  } catch (e) {
    toastError(e);
  }
}

async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    toast(`已复制：${text}`, "ok");
  } catch {
    toast("复制失败", "err");
  }
}

async function openJdkSwitch() {
  try {
    const r = await api.listJdks();
    if (!r.jdks.length) {
      toast("没有扫描到已安装的 JDK", "warn");
      return;
    }
    jdkReport.value = r;
    jdkPick.value = r.jdks.find((j) => j.isCurrent)?.path || r.jdks[0].path;
    fixSystemPath.value = r.systemConflicts.length > 0;
    jdkModal.value = true;
  } catch (e) {
    toastError(e);
  }
}

function closeJdkModal() {
  if (!switchingJdk.value) jdkModal.value = false;
}

async function applyJdkSwitch() {
  const r = jdkReport.value;
  if (!r || !jdkPick.value || switchingJdk.value) return;
  switchingJdk.value = true;
  try {
    const fix = fixSystemPath.value && r.systemConflicts.length > 0;
    const msg = await api.switchJdk(jdkPick.value, fix);
    toast(msg, "ok", 7000);
    jdkModal.value = false;
    await load();
  } catch (e) {
    toastError(e);
  } finally {
    switchingJdk.value = false;
  }
}

/** 点击绿色「安装」：先确认（来源 / 动作 / 影响），再开始下载安装 */
async function installTool(t: ToolItem) {
  if (!t.install || installTasks[t.id]) return;
  const ok = await confirmAction({
    title: `安装 ${t.name}`,
    message: `下载来源：${t.install.source}`,
    detail: `${t.install.note}。安装过程会下载文件，并修改当前用户的 PATH 环境变量（已存在则跳过，可在「环境变量」页撤销）。`,
    confirmText: "开始安装",
    cancelText: "取消",
  });
  if (!ok) return;
  await startToolInstall(t);
}

/** 后端推送 done 后：重新扫描工具链，确认能探测到新装工具 */
async function handleFinished(id: string, ok: boolean) {
  if (!ok) return;
  const task = installTasks[id];
  if (!task) return;
  task.phase = "verifying";
  task.message = "安装完成，正在重新扫描…";
  await load();
  const item = tools.value.find((x) => x.id === id);
  if (item && item.status === "missing") {
    toast(`${task.name} 已安装，但重新扫描仍未在 PATH 中检测到，请重启本程序或新开终端后再试`, "warn", 7000);
  }
  delete installTasks[id];
}

const phaseText: Record<string, string> = {
  resolving: "解析版本",
  downloading: "下载中",
  extracting: "解压",
  configuring: "写入 PATH",
  verifying: "重新扫描",
};

function taskPercent(task: InstallTask): number {
  if (task.phase === "extracting" || task.phase === "configuring" || task.phase === "verifying") return 100;
  if (task.total > 0) return Math.min(100, Math.round((task.received / task.total) * 100));
  return 0;
}

function taskIndeterminate(task: InstallTask): boolean {
  return task.phase === "resolving" || (task.phase === "downloading" && task.total <= 0);
}

function canCancel(t: ToolItem): boolean {
  const task = installTasks[t.id];
  return !!task && task.phase === "downloading" && t.install?.method === "archive";
}

function phaseLabel(phase: InstallPhase): string {
  return phaseText[phase] || "";
}

onMounted(() => {
  initToolInstall(handleFinished);
  load();
});
</script>

<template>
  <div class="page">
    <div class="grid grid-4">
      <StatCard
        label="已识别工具"
        :value="`${okCount}/${tools.length || 0}`"
        meta="来自 PATH 与 where 探测"
        :tone="okCount === tools.length && tools.length > 0 ? 'ok' : 'default'"
      />
      <StatCard label="缺失工具" :value="missing.length" meta="点卡片上的绿色「安装」即可下载安装" :tone="missing.length ? 'warn' : 'ok'" />
      <StatCard
        label="PATH 条目"
        :value="(dash?.systemPathCount || 0) + (dash?.userPathCount || 0)"
        meta="系统 + 用户"
      />
      <StatCard label="系统盘可用" :value="dash ? `${Math.round(((dash.diskFree || 0) / (dash.diskTotal || 1)) * 100)}%` : '—'" meta="低于 12% 建议清理" />
    </div>

    <div class="card">
      <div class="card-head">
        <div class="hstack grow wrap">
          <div class="search" style="max-width: 280px">
            <Search :size="14" />
            <input v-model="search" class="input" placeholder="搜索工具名 / 命令 / 路径" />
          </div>
          <button class="chip" :class="{ active: cat === '全部' }" @click="cat = '全部'">全部</button>
          <button v-for="c in cats" :key="c" class="chip" :class="{ active: cat === c }" @click="cat = c">{{ c }}</button>
          <button class="chip" :class="{ active: cat === '缺失' }" @click="cat = '缺失'">
            <TriangleAlert :size="12" /> 缺失 {{ missing.length }}
          </button>
        </div>
        <button class="btn btn-sm" :disabled="loading" @click="load">
          <RefreshCw :size="13" :class="{ spin: loading }" /> 重新扫描
        </button>
      </div>
      <div v-if="loading" class="loading-line"></div>
      <div class="card-body">
        <div v-if="!filtered.length && !loading" class="empty">
          <Boxes :size="28" />
          <template v-if="loadError">
            {{ loadError }}
            <button class="btn btn-sm" @click="load">重试</button>
          </template>
          <template v-else>{{ tools.length ? "没有匹配的工具" : "扫描完成，未发现任何工具" }}</template>
        </div>
        <div v-else class="tool-grid">
          <div v-for="t in filtered" :key="t.id" class="tool-card">
            <div class="tool-card-top">
              <div class="tool-title-wrap">
                <div class="tool-name">
                  <span
                    class="dot"
                    :class="t.status === 'ok' ? 'dot-ok' : t.status === 'warn' ? 'dot-warn' : 'dot-err'"
                  />
                  {{ t.name }}
                </div>
                <div class="tool-hint">{{ t.hint }}</div>
              </div>
              <div class="tool-side">
                <span v-if="t.version" class="tool-ver">{{ t.version }}</span>
                <span v-else-if="t.status === 'warn'" class="badge badge-warn">版本未知</span>
                <span v-else class="badge badge-err">未安装</span>
                <button
                  v-if="t.status === 'missing' && t.install"
                  class="btn btn-sm btn-install"
                  :disabled="!!installTasks[t.id]"
                  :title="`${t.install.source} · ${t.install.note}`"
                  @click="installTool(t)"
                >
                  <LoaderCircle v-if="installTasks[t.id]" :size="12" class="spin" />
                  <Download v-else :size="12" />
                  {{ installTasks[t.id] ? "安装中" : "安装" }}
                </button>
              </div>
            </div>
            <div class="tool-path" :title="t.path || ''">{{ t.path ? shortPath(t.path, 46) : `未在 PATH 中找到 ${t.command}` }}</div>
            <div v-if="t.id === 'java' && jdkCount > 1 && jdkReport" class="tool-jdk-info">
              已发现 {{ jdkCount }} 个 JDK：{{ jdkReport.jdks.map((j) => j.version).join(" / ") }}
            </div>
            <div v-if="t.id === 'node' && nodeCount > 0 && nodeReport" class="tool-jdk-info">
              已发现 {{ nodeCount }} 个 Node：{{ nodeReport.nodes.slice(0, 6).map((n) => `v${n.version}`).join(" / ") }}{{ nodeCount > 6 ? " …" : "" }}
            </div>

            <div v-if="installTasks[t.id]" class="tool-install-box">
              <div class="tool-install-row">
                <span class="tool-install-msg" :title="installTasks[t.id].message">
                  <LoaderCircle :size="12" class="spin" />
                  {{ installTasks[t.id].message }}
                </span>
                <span v-if="!taskIndeterminate(installTasks[t.id])" class="tool-install-pct">{{ taskPercent(installTasks[t.id]) }}%</span>
              </div>
              <div class="tool-bar">
                <div
                  class="tool-bar-fill"
                  :class="{ indet: taskIndeterminate(installTasks[t.id]) }"
                  :style="taskIndeterminate(installTasks[t.id]) ? {} : { width: `${Math.max(taskPercent(installTasks[t.id]), 3)}%` }"
                ></div>
              </div>
              <div class="tool-install-foot">
                <span>
                  {{ phaseLabel(installTasks[t.id].phase) }}
                  <template v-if="installTasks[t.id].phase === 'downloading' && installTasks[t.id].received > 0">
                    · {{ formatSize(installTasks[t.id].received) }}<template v-if="installTasks[t.id].total > 0"> / {{ formatSize(installTasks[t.id].total) }}</template>
                  </template>
                </span>
                <button v-if="canCancel(t)" class="btn btn-sm btn-ghost" @click="cancelToolInstall(t.id)">
                  <X :size="12" /> 取消
                </button>
              </div>
            </div>

            <div class="tool-actions">
              <button v-if="t.id === 'java' && jdkCount > 1" class="btn btn-sm btn-switch" @click="openJdkSwitch">
                <ArrowLeftRight :size="12" /> 切换 JDK
              </button>
              <button v-if="t.id === 'node' && nodeCount >= 1" class="btn btn-sm btn-switch" @click="openNodeSwitch">
                <ArrowLeftRight :size="12" /> 切换 Node
              </button>
              <button class="btn btn-sm btn-ghost" :disabled="!t.path" @click="openDir(t)">
                <FolderOpen :size="12" /> 目录
              </button>
              <button class="btn btn-sm btn-ghost" @click="openHome(t)"><Globe :size="12" /> 官网</button>
              <button class="btn btn-sm btn-ghost" @click="copy(t.command)"><Copy :size="12" /> 命令</button>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- JDK 多版本切换弹窗 -->
    <Transition name="fade">
      <div v-if="jdkModal && jdkReport" class="mask" @click.self="closeJdkModal">
        <div class="modal jdk-modal">
          <div class="modal-head">
            <ArrowLeftRight :size="18" color="var(--accent)" />
            切换 JDK 版本
          </div>
          <div class="modal-body">
            <div class="jdk-note">
              切换会修改当前用户的 <code>JAVA_HOME</code> 与 <code>PATH</code>（写入 <code>%JAVA_HOME%\bin</code>，旧的 JDK 路径会被移除）；Maven、Gradle、IDEA 都按 <code>JAVA_HOME</code> 运行。
            </div>
            <div class="jdk-list">
              <label v-for="j in jdkReport.jdks" :key="j.path" class="jdk-row" :class="{ active: samePath(jdkPick, j.path) }">
                <input type="radio" name="jdk-pick" :value="j.path" v-model="jdkPick" />
                <div class="jdk-main">
                  <div class="jdk-title">
                    <span class="jdk-ver">JDK {{ j.version }}</span>
                    <span class="jdk-vendor">{{ j.vendor }}</span>
                    <span v-if="j.isCurrent" class="badge badge-ok">当前 JAVA_HOME</span>
                    <span v-if="j.isOnPath" class="badge badge-info">java 命令</span>
                    <span v-if="samePath(jdkPick, j.path) && !samePath(j.path, jdkReport.javaHome)" class="badge badge-warn">将切换到此版本</span>
                  </div>
                  <div class="jdk-path" :title="j.path">{{ j.path }}</div>
                </div>
              </label>
            </div>

            <div v-if="jdkReport.systemConflicts.length" class="jdk-warn">
              <div class="jdk-warn-title"><ShieldAlert :size="14" /> 系统 PATH 中有优先级更高的 Java 路径</div>
              <div class="jdk-warn-desc">
                Windows 会先匹配系统 PATH 再匹配用户 PATH，系统里的
                <code v-for="c in jdkReport.systemConflicts" :key="c">{{ c }}</code>
                会抢先命中（当前 <code>java</code> 命令指向：{{ jdkReport.whereJava || "—" }}）。如果只改用户变量，新开终端里的 <code>java -version</code> 仍是旧版本，但 Maven / Gradle / IDEA 读取 <code>JAVA_HOME</code>，不受影响。
              </div>
              <label class="jdk-check">
                <input type="checkbox" v-model="fixSystemPath" />
                同时清理系统 PATH 中的冲突项（会弹出管理员授权窗口；仅移除包含 java.exe 的旧 Java 路径，其它系统 PATH 条目不动）
              </label>
            </div>
            <div v-else class="jdk-ok">
              <CheckCircle2 :size="13" /> 系统 PATH 无冲突，切换后 <code>java</code> 命令与 <code>JAVA_HOME</code> 都会指向所选 JDK
            </div>
          </div>
          <div class="modal-foot">
            <button class="btn btn-ghost" :disabled="switchingJdk" @click="closeJdkModal">取消</button>
            <button class="btn btn-primary" :disabled="switchingJdk || !canApplyJdk" @click="applyJdkSwitch">
              <LoaderCircle v-if="switchingJdk" :size="13" class="spin" />
              {{ applyJdkLabel }}
            </button>
          </div>
        </div>
      </div>
    </Transition>

    <!-- Node.js 多版本切换弹窗 -->
    <Transition name="fade">
      <div v-if="nodeModal && nodeReport" class="mask" @click.self="closeNodeModal">
        <div class="modal jdk-modal">
          <div class="modal-head">
            <ArrowLeftRight :size="18" color="var(--accent)" />
            切换 Node.js 版本
          </div>
          <div class="modal-body">
            <div class="jdk-note">
              切换会重写当前用户的 <code>PATH</code>：把所选版本的目录放到最前面，并移除其它已识别 Node 目录的条目。新开终端后 <code>node -v</code> 生效，已打开的终端和 IDE 需重启。
            </div>
            <div class="jdk-list">
              <label v-for="n in nodeReport.nodes" :key="n.path" class="jdk-row" :class="{ active: samePath(nodePick, n.path) }">
                <input type="radio" name="node-pick" :value="n.path" v-model="nodePick" />
                <div class="jdk-main">
                  <div class="jdk-title">
                    <span class="jdk-ver">Node {{ n.version }}</span>
                    <span class="jdk-vendor">{{ n.source }}</span>
                    <span v-if="n.isOnPath" class="badge badge-ok">当前 node 命令</span>
                    <span
                      v-if="samePath(nodePick, n.path) && !samePath(n.path, nodeOnPath?.path || '')"
                      class="badge badge-warn"
                    >将切换到此版本</span>
                  </div>
                  <div class="jdk-path" :title="n.path">{{ n.path }}</div>
                </div>
              </label>
            </div>

            <div v-if="nodeConflicts.length" class="jdk-warn">
              <div class="jdk-warn-title"><ShieldAlert :size="14" /> 系统 PATH 中有优先级更高的 Node 路径</div>
              <div class="jdk-warn-desc">
                Windows 会先匹配系统 PATH 再匹配用户 PATH，系统里的
                <code v-for="c in nodeConflicts" :key="c">{{ c }}</code>
                会抢先命中（当前 <code>node</code> 命令指向：{{ nodeReport.whereNode || "—" }}）。如果不清理，新开终端里的 <code>node -v</code> 仍是旧版本。
              </div>
              <label class="jdk-check">
                <input type="checkbox" v-model="fixNodeSystemPath" />
                同时清理系统 PATH 中的冲突项（会弹出管理员授权窗口；仅移除包含 node.exe 的旧 Node 路径，其它系统 PATH 条目不动）
              </label>
            </div>
            <div v-else class="jdk-ok">
              <CheckCircle2 :size="13" /> 系统 PATH 无冲突，切换后 <code>node</code> 命令会指向所选版本
            </div>

            <div class="node-install-section">
              <div class="node-install-head">
                <span class="node-install-title"><Download :size="13" /> 安装其他版本</span>
                <button class="btn btn-sm btn-ghost" :disabled="remoteNodeLoading" @click="loadRemoteNodes(true)">
                  <RefreshCw :size="12" :class="{ spin: remoteNodeLoading }" /> 刷新
                </button>
              </div>
              <div class="small mute">从 npmmirror 国内镜像下载官方 win-x64 压缩包，解压到 DevToolbox 工具目录，不会改动 PATH。</div>
              <div v-if="remoteNodeLoading" class="small mute node-remote-status">
                <LoaderCircle :size="12" class="spin" /> 正在获取可安装的 LTS 版本…
              </div>
              <div v-else-if="remoteNodeError" class="small mute node-remote-status">
                获取版本列表失败：{{ remoteNodeError }}
              </div>
              <div v-else-if="remoteNodes && remoteNodes.length" class="node-remote-list">
                <div v-for="rv in remoteNodes" :key="rv.version" class="node-remote-row">
                  <div class="node-remote-info">
                    <span class="node-remote-ver">v{{ rv.version }}</span>
                    <span class="badge badge-info">{{ rv.lts }} LTS</span>
                    <span v-if="rv.date" class="small mute">{{ rv.date.slice(0, 10) }}</span>
                  </div>
                  <button class="btn btn-sm btn-install" :disabled="!!installingNodeVer" @click="installRemoteNode(rv)">
                    <LoaderCircle v-if="installingNodeVer === rv.version" :size="12" class="spin" />
                    <Download v-else :size="12" />
                    {{ installingNodeVer === rv.version ? "下载中…" : installingNodeVer ? "请稍候" : "下载安装" }}
                  </button>
                </div>
              </div>
              <div v-else class="small mute node-remote-status">暂无可安装的版本</div>
            </div>
          </div>
          <div class="modal-foot">
            <button class="btn btn-ghost" :disabled="switchingNode || !!installingNodeVer" @click="closeNodeModal">取消</button>
            <button class="btn btn-primary" :disabled="switchingNode || !!installingNodeVer || !canApplyNode" @click="applyNodeSwitch">
              <LoaderCircle v-if="switchingNode" :size="13" class="spin" />
              {{ applyNodeLabel }}
            </button>
          </div>
        </div>
      </div>
    </Transition>
  </div>
</template>