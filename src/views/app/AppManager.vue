<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { AppWindow, FolderOpen, RefreshCw, Search, Trash2, Zap } from "lucide-vue-next";
import StatCard from "@/components/StatCard.vue";
import { api } from "@/api";
import { capabilities } from "@/composables/capabilities";
import { confirmAction } from "@/composables/confirm";
import { toast, toastError } from "@/composables/toast";
import { formatDate, formatSize } from "@/utils/format";
import type { AppInfo } from "@/types";

const apps = ref<AppInfo[]>([]);
const loading = ref(false);
const search = ref("");
const sortBy = ref<"name" | "size" | "date">("name");

const filtered = computed(() => {
  const kw = search.value.trim().toLowerCase();
  const list = apps.value.filter(
    (a) => !kw || a.name.toLowerCase().includes(kw) || a.publisher.toLowerCase().includes(kw)
  );
  if (sortBy.value === "size") return [...list].sort((a, b) => b.sizeKb - a.sizeKb);
  if (sortBy.value === "date") return [...list].sort((a, b) => b.installDate.localeCompare(a.installDate));
  return list;
});

const totalSize = computed(() => apps.value.reduce((s, a) => s + a.sizeKb * 1024, 0));
const knownSize = computed(() => apps.value.filter((a) => a.sizeKb > 0).length);
const biggest = computed(() => [...apps.value].sort((a, b) => b.sizeKb - a.sizeKb)[0]);

async function load() {
  loading.value = true;
  try {
    apps.value = await api.listInstalledApps();
  } catch (e) {
    toastError(e);
  } finally {
    loading.value = false;
  }
}

async function uninstall(app: AppInfo, quiet: boolean) {
  const ok = await confirmAction({
    title: quiet ? "静默卸载" : "卸载应用",
    message: `确定要卸载 ${app.name} ${app.version} 吗？`,
    detail: quiet ? `将执行：${app.quietUninstall}` : `将调用：${app.uninstallString}\n卸载程序可能会弹出自己的确认窗口。`,
    danger: true,
    confirmText: "开始卸载",
  });
  if (!ok) return;
  try {
    toast(await api.runUninstall(app.name, quiet ? app.quietUninstall || app.uninstallString : app.uninstallString, quiet), "ok");
  } catch (e) {
    toastError(e);
  }
}

async function openDir(app: AppInfo) {
  try {
    await api.openAppLocation(app.installLocation);
  } catch (e) {
    toastError(e);
  }
}

onMounted(load);
</script>

<template>
  <div class="page">
    <div class="grid grid-4">
      <StatCard label="已安装应用" :value="apps.length" meta="来自注册表卸载项" />
      <StatCard label="登记占用合计" :value="formatSize(totalSize)" :meta="`${knownSize} 个应用登记了大小`" />
      <StatCard label="占用最大" :value="biggest ? formatSize(biggest.sizeKb * 1024) : '—'" :meta="biggest?.name || ''" />
      <StatCard label="数据来源" value="4 处" meta="HKLM 64 / 32 位 + HKCU" />
    </div>

    <div class="card">
      <div class="card-head">
        <div class="hstack grow wrap">
          <div class="search" style="max-width: 320px">
            <Search :size="14" />
            <input v-model="search" class="input" placeholder="搜索应用名或发布者" />
          </div>
          <select v-model="sortBy" class="select" style="width: 150px">
            <option value="name">按名称排序</option>
            <option value="size">按占用排序</option>
            <option value="date">按安装日期排序</option>
          </select>
        </div>
        <button class="btn btn-sm" :disabled="loading" @click="load"><RefreshCw :size="13" :class="{ spin: loading }" /> 刷新</button>
      </div>
      <div v-if="loading" class="loading-line"></div>
      <div class="tbl-wrap" style="max-height: 620px">
        <table class="tbl">
          <thead>
            <tr>
              <th>应用</th>
              <th style="width: 130px">版本</th>
              <th style="width: 100px" class="num">占用</th>
              <th style="width: 110px">安装日期</th>
              <th style="width: 150px"></th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="a in filtered" :key="a.key + a.name">
              <td>
                <div class="cell-main">{{ a.name }}</div>
                <div class="cell-sub">{{ a.publisher || "未知发布者" }} · {{ a.hive }}</div>
              </td>
              <td class="mono small dim">{{ a.version || "—" }}</td>
              <td class="num small dim">{{ a.sizeKb ? formatSize(a.sizeKb * 1024) : "—" }}</td>
              <td class="small mute">{{ formatDate(a.installDate) }}</td>
              <td>
                <div class="row-actions">
                  <button class="btn btn-sm btn-ghost" :disabled="!a.installLocation" @click="openDir(a)"><FolderOpen :size="12" /></button>
                  <button
                    v-if="a.quietUninstall"
                    class="btn btn-sm btn-ghost"
                    :disabled="!capabilities.maintenance"
                    :title="capabilities.maintenance ? '静默卸载' : '静默卸载需使用 maintenance 构建'"
                    @click="uninstall(a, true)"
                  ><Zap :size="12" /></button>
                  <button
                    class="btn btn-sm btn-danger"
                    :disabled="!capabilities.maintenance"
                    :title="capabilities.maintenance ? '通过卸载程序卸载' : '卸载需使用 maintenance 构建'"
                    @click="uninstall(a, false)"
                  ><Trash2 :size="12" /> 卸载</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
        <div v-if="!filtered.length && !loading" class="empty"><AppWindow :size="26" /> 没有匹配的应用</div>
      </div>
    </div>
  </div>
</template>
