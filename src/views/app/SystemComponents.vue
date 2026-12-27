<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { Cpu, HardDrive, Layers, RefreshCw, ShieldCheck, Terminal, Wrench } from "lucide-vue-next";
import StatCard from "@/components/StatCard.vue";
import { api } from "@/api";
import { confirmAction } from "@/composables/confirm";
import { toast, toastError } from "@/composables/toast";
import { formatSize, formatUptime } from "@/utils/format";
import type { ComponentItem, SystemBrief } from "@/types";

const brief = ref<SystemBrief | null>(null);
const comps = ref<ComponentItem[]>([]);
const loading = ref(false);
const toggling = ref(false);

const grouped = computed(() => {
  const map = new Map<string, ComponentItem[]>();
  for (const c of comps.value) {
    if (!map.has(c.category)) map.set(c.category, []);
    map.get(c.category)!.push(c);
  }
  return Array.from(map.entries());
});

const missingCount = computed(() => comps.value.filter((c) => c.status === "missing").length);
const warnCount = computed(() => comps.value.filter((c) => c.status === "warn").length);

async function load() {
  loading.value = true;
  try {
    const [b, c] = await Promise.all([api.systemBrief(), api.listComponents()]);
    brief.value = b;
    comps.value = c;
  } catch (e) {
    toastError(e);
  } finally {
    loading.value = false;
  }
}

async function toggleSwitch(name: "longpaths" | "devmode", enabled: boolean) {
  if (toggling.value) return;
  toggling.value = true;
  try {
    const ok = await confirmAction({
      title: name === "longpaths" ? "切换长路径支持" : "切换开发者模式",
      message: `即将${enabled ? "开启" : "关闭"}${name === "longpaths" ? "长路径支持" : "开发者模式"}，会写入 HKLM 注册表。`,
      detail: "需要管理员权限；部分设置重启后完全生效。",
    });
    if (!ok) return;
    const msg = name === "longpaths" ? await api.setLongPaths(enabled) : await api.setDeveloperMode(enabled);
    toast(msg, "ok");
    await load();
  } catch (e) {
    toastError(e);
  } finally {
    toggling.value = false;
  }
}

async function openSystemTool(kind: "features" | "updates" | "system32") {
  try {
    if (kind === "features") await api.openWindowsFeatures();
    else if (kind === "updates") await api.openInstalledUpdates();
    else await api.openFolder("C:\\Windows\\System32");
  } catch (e) {
    toastError(e);
  }
}

onMounted(load);
</script>

<template>
  <div class="page">
    <div class="grid grid-4">
      <StatCard label="操作系统" :value="brief?.osName || '—'" :meta="brief ? `${brief.osVersion} · ${brief.osBuild}` : ''" />
      <StatCard label="处理器" :value="brief ? `${brief.cores} 核` : '—'" :meta="brief ? brief.cpu.slice(0, 42) : ''" />
      <StatCard label="内存" :value="brief ? formatSize(brief.memTotal) : '—'" :meta="brief ? `已运行 ${formatUptime(brief.uptime)}` : ''" />
      <StatCard
        label="组件体检"
        :value="`${comps.length - missingCount}/${comps.length}`"
        :meta="`缺失 ${missingCount} · 待关注 ${warnCount}`"
        :tone="missingCount ? 'warn' : 'ok'"
      />
    </div>

    <div class="card">
      <div class="card-head">
        <div>
          <div class="card-title"><Layers :size="14" /> 系统与开发组件</div>
          <div class="card-desc">运行时、SDK、系统开关一屏看完；带按钮的条目可直接切换</div>
        </div>
        <div class="hstack">
          <button class="btn btn-sm" @click="openSystemTool('features')"><Wrench :size="13" /> Windows 功能</button>
          <button class="btn btn-sm" @click="openSystemTool('updates')"><ShieldCheck :size="13" /> 更新历史</button>
          <button class="btn btn-sm" :disabled="loading" @click="load"><RefreshCw :size="13" :class="{ spin: loading }" /></button>
        </div>
      </div>
      <div class="card-body vstack" style="gap: 18px">
        <div v-for="[cat, list] in grouped" :key="cat">
          <div class="small mute" style="margin-bottom: 6px">{{ cat }}</div>
          <div class="plist">
            <div v-for="c in list" :key="c.name" class="plist-row">
              <span class="dot" :class="c.status === 'ok' ? 'dot-ok' : c.status === 'warn' ? 'dot-warn' : 'dot-err'" />
              <div class="grow" style="min-width: 0">
                <div style="font-weight: 500">{{ c.name }}</div>
                <div class="small mute ellipsis" :title="c.detail">{{ c.detail }}</div>
              </div>
              <span class="badge badge-mono" :class="c.status === 'ok' ? 'badge-ok' : c.status === 'warn' ? 'badge-warn' : 'badge-err'">
                {{ c.version || "未安装" }}
              </span>
              <button
                v-if="c.name === '长路径支持'"
                class="btn btn-sm"
                :disabled="toggling"
                @click="toggleSwitch('longpaths', !c.version.includes('已开启'))"
              >
                {{ c.version.includes("已开启") ? "关闭" : "开启" }}
              </button>
              <button
                v-if="c.name === '开发者模式'"
                class="btn btn-sm"
                :disabled="toggling"
                @click="toggleSwitch('devmode', !c.version.includes('已开启'))"
              >
                {{ c.version.includes("已开启") ? "关闭" : "开启" }}
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>

    <div class="grid grid-2">
      <div class="card">
        <div class="card-head"><div class="card-title"><Cpu :size="14" /> 本机信息</div></div>
        <div class="card-body">
          <dl class="kv" v-if="brief">
            <dt>主机名</dt><dd>{{ brief.hostname }}</dd>
            <dt>当前用户</dt><dd>{{ brief.username }}</dd>
            <dt>架构</dt><dd>{{ brief.arch }}</dd>
            <dt>系统版本</dt><dd>{{ brief.osName }} {{ brief.osVersion }}</dd>
            <dt>内部版本</dt><dd>{{ brief.osBuild }}</dd>
            <dt>权限</dt><dd>{{ brief.isAdmin ? "管理员" : "普通用户" }}</dd>
          </dl>
        </div>
      </div>
      <div class="card">
        <div class="card-head"><div class="card-title"><Terminal :size="14" /> 一键入口</div></div>
        <div class="card-body vstack">
          <button class="btn" @click="openSystemTool('features')"><Wrench :size="13" /> 打开「启用或关闭 Windows 功能」</button>
          <button class="btn" @click="openSystemTool('updates')"><ShieldCheck :size="13" /> 查看 Windows 更新历史</button>
          <button class="btn" @click="openSystemTool('system32')"><HardDrive :size="13" /> 打开 System32 目录</button>
          <div class="small mute">缺少 .NET Framework / VC++ 运行库时，到「下载中心」用 winget 安装对应运行库。</div>
        </div>
      </div>
    </div>
  </div>
</template>
