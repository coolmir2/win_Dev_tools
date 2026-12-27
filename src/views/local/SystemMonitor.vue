<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { Activity, Download, Gauge, MemoryStick, Network, Pause, Play, Trash2, Upload } from "lucide-vue-next";
import Sparkline from "@/components/Sparkline.vue";
import StatCard from "@/components/StatCard.vue";
import { api } from "@/api";
import { capabilities } from "@/composables/capabilities";
import { confirmAction } from "@/composables/confirm";
import { toast, toastError } from "@/composables/toast";
import { formatRate, formatSize, formatUptime, pct } from "@/utils/format";
import type { Snapshot } from "@/types";

const snap = ref<Snapshot | null>(null);
const running = ref(true);
const cpuHistory = ref<number[]>([]);
const memHistory = ref<number[]>([]);
const netHistory = ref<number[]>([]);
let timer = 0;

const memPct = computed(() => (snap.value ? pct(snap.value.memUsed, snap.value.memTotal) : 0));
const netMax = computed(() => Math.max(1024 * 128, ...netHistory.value) * 1.2);
const netValue = computed(() => (snap.value ? snap.value.netRxRate + snap.value.netTxRate : 0));

let ticking = false;

async function tick() {
  if (ticking) return;
  ticking = true;
  try {
    const s = await api.monitorSnapshot();
    snap.value = s;
    cpuHistory.value = [...cpuHistory.value, s.cpuUsage].slice(-60);
    memHistory.value = [...memHistory.value, pct(s.memUsed, s.memTotal)].slice(-60);
    netHistory.value = [...netHistory.value, s.netRxRate + s.netTxRate].slice(-60);
  } catch (e) {
    if (running.value) toastError(e);
    running.value = false;
  } finally {
    ticking = false;
  }
}

function toggle() {
  running.value = !running.value;
  if (running.value) tick();
}

async function kill(pid: number, name: string) {
  const ok = await confirmAction({
    title: "结束进程",
    message: `确定结束 ${name}（PID ${pid}）吗？`,
    detail: "未保存的数据可能丢失，系统进程被结束后可能影响系统稳定性。",
    danger: true,
    confirmText: "结束进程",
  });
  if (!ok) return;
  try {
    toast(await api.killProcess(pid), "ok");
    await tick();
  } catch (e) {
    toastError(e);
  }
}

onMounted(async () => {
  await tick();
  timer = window.setInterval(() => {
    if (running.value) tick();
  }, 2000);
});
onUnmounted(() => window.clearInterval(timer));
</script>

<template>
  <div class="page">
    <div class="grid grid-4">
      <StatCard label="CPU 使用率" :value="snap ? snap.cpuUsage.toFixed(0) : '—'" unit="%" :meta="snap ? `${snap.cores} 线程 · 负载 ${snap.load1.toFixed(2)}` : ''" :tone="snap && snap.cpuUsage > 85 ? 'warn' : 'default'">
        <Sparkline :data="cpuHistory" :height="34" />
      </StatCard>
      <StatCard
        label="内存"
        :value="snap ? formatSize(snap.memUsed) : '—'"
        :meta="snap ? `共 ${formatSize(snap.memTotal)} · 已用 ${memPct.toFixed(0)}%` : ''"
        :tone="memPct > 88 ? 'warn' : 'default'"
      >
        <Sparkline :data="memHistory" :height="34" color="#a77bff" />
      </StatCard>
      <StatCard
        label="网络吞吐"
        :value="formatRate(netValue)"
        :meta="snap ? `↓ ${formatRate(snap.netRxRate)} · ↑ ${formatRate(snap.netTxRate)}` : ''"
      >
        <Sparkline :data="netHistory" :height="34" :max="netMax" color="#43c06a" />
      </StatCard>
      <StatCard label="运行时长" :value="snap ? formatUptime(snap.uptime) : '—'" :meta="snap ? `进程 ${snap.processCount} 个` : ''" />
    </div>

    <div class="grid grid-2">
      <div class="card">
        <div class="card-head">
          <div class="card-title"><Activity :size="14" /> CPU 近 2 分钟</div>
          <div class="hstack">
            <span class="small mute mono">{{ snap ? snap.cpuModel.slice(0, 40) : "" }}</span>
            <button class="btn btn-sm" @click="toggle">
              <component :is="running ? Pause : Play" :size="12" /> {{ running ? "暂停" : "继续" }}
            </button>
          </div>
        </div>
        <div class="card-body vstack" style="gap: 14px">
          <Sparkline :data="cpuHistory" :height="110" />
          <div class="grid" style="grid-template-columns: repeat(auto-fill, minmax(64px, 1fr)); gap: 8px">
            <div v-for="(c, i) in snap?.cpuPerCore || []" :key="i" class="meter">
              <div class="between small mute"><span>#{{ i }}</span><span class="mono">{{ c.toFixed(0) }}%</span></div>
              <div class="bar" style="height: 4px">
                <div class="bar-fill" :class="c > 85 ? 'warn' : ''" :style="{ width: `${c}%` }" />
              </div>
            </div>
          </div>
        </div>
      </div>

      <div class="card">
        <div class="card-head">
          <div class="card-title"><Gauge :size="14" /> 磁盘</div>
          <div class="small mute">按容量占用</div>
        </div>
        <div class="card-body vstack" style="gap: 14px">
          <div v-for="d in snap?.disks || []" :key="d.mount" class="meter">
            <div class="between">
              <div class="hstack">
                <span class="mono">{{ d.mount }}</span>
                <span class="badge">{{ d.fs }}</span>
              </div>
              <span class="small mute mono">
                {{ formatSize(d.used) }} / {{ formatSize(d.total) }} · 可用 {{ formatSize(d.free) }}
              </span>
            </div>
            <div class="bar" style="height: 7px">
              <div
                class="bar-fill"
                :class="(d.used / (d.total || 1)) * 100 > 88 ? 'err' : (d.used / (d.total || 1)) * 100 > 72 ? 'warn' : 'ok'"
                :style="{ width: `${pct(d.used, d.total)}%` }"
              />
            </div>
          </div>
          <div v-if="!snap?.disks.length" class="empty">未读取到磁盘信息</div>

          <div class="divider"></div>
          <div class="grid grid-2">
            <div class="hstack"><Download :size="14" color="var(--ok)" /><div><div class="small mute">累计下行</div><div class="mono">{{ snap ? formatSize(snap.netRxTotal) : "—" }}</div></div></div>
            <div class="hstack"><Upload :size="14" color="var(--accent-2)" /><div><div class="small mute">累计上行</div><div class="mono">{{ snap ? formatSize(snap.netTxTotal) : "—" }}</div></div></div>
          </div>
          <div class="small mute"><Network :size="11" style="vertical-align: -1px" /> 数据每 2 秒采样一次，切换页面后自动停止</div>
        </div>
      </div>
    </div>

    <div class="card">
      <div class="card-head">
        <div class="card-title"><MemoryStick :size="14" /> 高占用进程</div>
        <span class="small mute">按 CPU 排序，取前 12</span>
      </div>
      <div class="tbl-wrap" style="max-height: 380px">
        <table class="tbl">
          <thead>
            <tr>
              <th>进程</th>
              <th style="width: 90px" class="num">PID</th>
              <th style="width: 110px" class="num">CPU</th>
              <th style="width: 120px" class="num">内存</th>
              <th style="width: 90px"></th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="p in snap?.processes || []" :key="p.pid">
              <td class="mono small">{{ p.name }}</td>
              <td class="num small mute">{{ p.pid }}</td>
              <td class="num small" :style="p.cpu > 30 ? { color: 'var(--warn)' } : undefined">{{ p.cpu.toFixed(1) }}%</td>
              <td class="num small dim">{{ formatSize(p.memory) }}</td>
              <td>
                <div class="row-actions">
                  <button
                    class="btn btn-sm btn-ghost"
                    :disabled="!capabilities.maintenance"
                    :title="capabilities.maintenance ? '结束进程' : '结束进程需使用 maintenance 构建'"
                    @click="kill(p.pid, p.name)"
                  ><Trash2 :size="12" /></button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>
  </div>
</template>
