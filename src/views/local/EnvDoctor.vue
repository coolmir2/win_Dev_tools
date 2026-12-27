<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useRouter } from "vue-router";
import { AlertTriangle, CheckCircle2, Info, Lightbulb, RefreshCw, ShieldCheck, Stethoscope, XCircle } from "lucide-vue-next";
import StatCard from "@/components/StatCard.vue";
import { api } from "@/api";
import { confirmAction } from "@/composables/confirm";
import { toast, toastError } from "@/composables/toast";
import type { CheckResult } from "@/types";

const router = useRouter();
const checks = ref<CheckResult[]>([]);
const loading = ref(false);
const acting = ref(false);
const showPassed = ref(true);

const groups = computed(() => {
  const map = new Map<string, CheckResult[]>();
  for (const c of checks.value) {
    if (!showPassed.value && c.status === "pass") continue;
    if (!map.has(c.group)) map.set(c.group, []);
    map.get(c.group)!.push(c);
  }
  return Array.from(map.entries());
});
const passCount = computed(() => checks.value.filter((c) => c.status === "pass").length);
const warnCount = computed(() => checks.value.filter((c) => c.status === "warn").length);
const failCount = computed(() => checks.value.filter((c) => c.status === "fail").length);
const infoCount = computed(() => checks.value.filter((c) => c.status === "info").length);

const iconOf = (s: string) =>
  s === "pass" ? CheckCircle2 : s === "warn" ? AlertTriangle : s === "fail" ? XCircle : Info;

async function run() {
  if (loading.value) return;
  loading.value = true;
  try {
    checks.value = await api.runDiagnostics();
    toast(`体检完成：${passCount.value} 项通过，${warnCount.value} 项建议处理`, warnCount.value + failCount.value ? "warn" : "ok");
  } catch (e) {
    toastError(e);
  } finally {
    loading.value = false;
  }
}

async function handleAction(c: CheckResult) {
  if (acting.value) return;
  const a = c.action || "";
  if (a.startsWith("goto:")) {
    const key = a.slice(5);
    const map: Record<string, string> = {
      tools: "/dev/tools",
      envvars: "/dev/env",
      packages: "/dev/packages",
    };
    if (map[key]) router.push(map[key]);
    return;
  }
  if (a === "set:longpaths" || a === "set:devmode") {
    const isLong = a === "set:longpaths";
    const ok = await confirmAction({
      title: isLong ? "开启长路径支持" : "开启开发者模式",
      message: isLong ? "将写入 HKLM 注册表开启 LongPathsEnabled。" : "将写入 HKLM 注册表开启开发者模式。",
      detail: "需要管理员权限，部分设置重启后生效。",
    });
    if (!ok) return;
    acting.value = true;
    try {
      toast(isLong ? await api.setLongPaths(true) : await api.setDeveloperMode(true), "ok");
      await run();
    } catch (e) {
      toastError(e);
    } finally {
      acting.value = false;
    }
    return;
  }
  if (a === "info:admin") {
    toast("需要系统级改动时再以管理员身份重启程序即可", "info");
  }
}

onMounted(run);
</script>

<template>
  <div class="page">
    <div class="grid grid-4">
      <StatCard label="通过" :value="passCount" :meta="`共 ${checks.length} 项检查`" tone="ok" />
      <StatCard label="建议处理" :value="warnCount" meta="不影响使用但会拖慢开发" :tone="warnCount ? 'warn' : 'default'" />
      <StatCard label="需要修复" :value="failCount" meta="会直接导致工具无法使用" :tone="failCount ? 'err' : 'default'" />
      <StatCard label="仅提示" :value="infoCount" meta="环境差异，无需处理" />
    </div>

    <div class="card">
      <div class="card-head">
        <div>
          <div class="card-title"><Stethoscope :size="14" /> 环境体检报告</div>
          <div class="card-desc">检查 PATH、镜像、代理、组件开关、端口占用等 18 项常见问题</div>
        </div>
        <div class="hstack">
          <button class="chip" :class="{ active: showPassed }" @click="showPassed = !showPassed">
            {{ showPassed ? "隐藏通过项" : "显示通过项" }}
          </button>
          <button class="btn btn-primary" :disabled="loading" @click="run">
            <RefreshCw :size="14" :class="{ spin: loading }" /> {{ loading ? "体检中…" : "重新体检" }}
          </button>
        </div>
      </div>
      <div v-if="loading" class="loading-line"></div>
      <div class="card-body flush">
        <div v-for="[group, list] in groups" :key="group" style="padding: 6px 0">
          <div class="small mute" style="padding: 8px 16px 2px">{{ group }}</div>
          <div class="check-item" v-for="c in list" :key="c.id">
            <div class="check-icon" :class="c.status">
              <component :is="iconOf(c.status)" :size="15" />
            </div>
            <div class="grow" style="min-width: 0">
              <div class="hstack wrap">
                <b style="font-weight: 600">{{ c.name }}</b>
                <span class="badge" :class="c.status === 'pass' ? 'badge-ok' : c.status === 'warn' ? 'badge-warn' : c.status === 'fail' ? 'badge-err' : 'badge-info'">
                  {{ c.value }}
                </span>
              </div>
              <div class="small dim" style="margin-top: 3px">{{ c.detail }}</div>
              <div v-if="c.status !== 'pass'" class="small mute hstack" style="margin-top: 4px; gap: 5px">
                <Lightbulb :size="12" color="var(--warn)" />
                {{ c.fix }}
              </div>
            </div>
            <button v-if="c.action && c.status !== 'pass'" class="btn btn-sm" :disabled="acting" @click="handleAction(c)">
              <ShieldCheck :size="12" /> {{ c.actionLabel || "处理" }}
            </button>
          </div>
        </div>
        <div v-if="!checks.length && !loading" class="empty"><Stethoscope :size="26" /> 还没有体检结果</div>
      </div>
    </div>
  </div>
</template>
