<script setup lang="ts">
import { computed, ref } from "vue";
import { ClipboardCopy, FolderOpen, Search, ShieldAlert, Trash2 } from "lucide-vue-next";
import { api } from "@/api";
import { capabilities } from "@/composables/capabilities";
import { confirmAction } from "@/composables/confirm";
import { toast, toastError } from "@/composables/toast";
import { formatSize, shortPath } from "@/utils/format";
import type { ResidueItem } from "@/types";

const keyword = ref("");
const results = ref<ResidueItem[]>([]);
const scanning = ref(false);
const picked = ref<string[]>([]);
const quick = ["Adobe", "网易", "腾讯", "Steam", "迅雷", "WPS", "QQ", "Docker"];

const totalSize = computed(() => results.value.reduce((s, r) => s + r.size, 0));
const folderCount = computed(() => results.value.filter((r) => r.kind === "folder").length);
const regCount = computed(() => results.value.filter((r) => r.kind === "registry").length);

const scanned = ref(false);

async function scan(word?: string) {
  if (scanning.value) return;
  const kw = (word ?? keyword.value).trim();
  if (kw.length < 2) {
    toast("请输入至少 2 个字符的软件名关键词", "warn");
    return;
  }
  keyword.value = kw;
  scanning.value = true;
  picked.value = [];
  try {
    results.value = await api.scanResidue(kw);
    scanned.value = true;
    toast(`扫描完成，找到 ${results.value.length} 项`, results.value.length ? "ok" : "warn");
  } catch (e) {
    toastError(e);
  } finally {
    scanning.value = false;
  }
}

function toggle(path: string) {
  const i = picked.value.indexOf(path);
  if (i >= 0) picked.value.splice(i, 1);
  else picked.value.push(path);
}

const allPicked = computed(() => results.value.length > 0 && picked.value.length === results.value.length);
function toggleAll() {
  picked.value = allPicked.value ? [] : results.value.map((r) => r.path);
}

async function removeSelected() {
  const targets = picked.value.filter((p) => !p.startsWith("HKLM") && !p.startsWith("HKCU"));
  if (!targets.length) {
    toast("请先勾选要清理的目录或文件（注册表项需手动处理）", "warn");
    return;
  }
  const ok = await confirmAction({
    title: "清理残留",
    message: `将把 ${targets.length} 个目录/文件移入回收站。`,
    detail: "移入回收站后仍可从回收站还原；请确认这些目录确实属于已卸载软件。",
    danger: true,
    confirmText: "移入回收站",
  });
  if (!ok) return;
  try {
    toast(await api.deleteResidue(targets), "ok");
    results.value = results.value.filter((r) => !targets.includes(r.path));
    picked.value = [];
  } catch (e) {
    toastError(e);
  }
}

async function openReg(path: string) {
  try {
    const hint = await api.registryPathHint(path);
    await navigator.clipboard.writeText(hint);
    toast(`已复制注册表路径，粘贴到注册表编辑器（regedit）地址栏即可定位：${hint}`, "ok", 5000);
  } catch (e) {
    toastError(e);
  }
}

async function copyPath(path: string) {
  try {
    await navigator.clipboard.writeText(path);
    toast("路径已复制", "ok");
  } catch {
    toast("复制失败", "err");
  }
}

async function openPath(path: string) {
  try {
    await api.openStoragePath(path);
  } catch (e) {
    toastError(e);
  }
}
</script>

<template>
  <div class="page">
    <div class="card">
      <div class="card-head">
        <div class="hstack grow wrap">
          <div class="search" style="max-width: 320px">
            <Search :size="14" />
            <input v-model="keyword" class="input" placeholder="输入已卸载软件的关键词，例如 Adobe" @keyup.enter="scan()" />
          </div>
          <button class="btn btn-primary" :disabled="scanning" @click="scan()">
            <Search :size="14" :class="{ spin: scanning }" /> {{ scanning ? "扫描中…" : "开始扫描" }}
          </button>
        </div>
        <div class="hstack">
          <span class="small mute">扫描 %APPDATA% / %LOCALAPPDATA% / ProgramData / Program Files 与注册表</span>
        </div>
      </div>
      <div class="card-body vstack" style="gap: 12px">
        <div class="hstack wrap">
          <span class="small mute">常用：</span>
          <button v-for="q in quick" :key="q" class="chip" :disabled="scanning" @click="scan(q)">{{ q }}</button>
        </div>
        <div v-if="results.length" class="hstack wrap small">
          <span class="badge badge-info">共 {{ results.length }} 项</span>
          <span class="badge">目录 {{ folderCount }}</span>
          <span class="badge">注册表 {{ regCount }}</span>
          <span class="badge">已统计体积 {{ formatSize(totalSize) }}</span>
        </div>
      </div>
    </div>

    <div v-if="results.length" class="card">
      <div class="card-head">
        <div class="hstack">
          <button class="btn btn-sm" @click="toggleAll">{{ allPicked ? "取消全选" : "全选" }}</button>
          <span class="small mute">已选 {{ picked.length }}</span>
        </div>
        <button
          class="btn btn-sm btn-danger"
          :disabled="!capabilities.maintenance"
          :title="capabilities.maintenance ? '移入回收站' : '残留删除需使用 maintenance 构建'"
          @click="removeSelected"
        >
          <Trash2 :size="13" /> 清理所选
        </button>
      </div>
      <div class="tbl-wrap" style="max-height: 560px">
        <table class="tbl">
          <thead>
            <tr>
              <th style="width: 34px"></th>
              <th>路径</th>
              <th style="width: 90px">类型</th>
              <th style="width: 90px" class="num">体积</th>
              <th style="width: 120px"></th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="r in results" :key="r.path">
              <td><input type="checkbox" :checked="picked.includes(r.path)" @change="toggle(r.path)" /></td>
              <td>
                <div class="mono small" style="word-break: break-all">{{ r.path }}</div>
                <div class="cell-sub">{{ r.detail }}</div>
              </td>
              <td>
                <span class="badge" :class="r.kind === 'registry' ? 'badge-warn' : 'badge-info'">
                  {{ r.kind === "registry" ? "注册表" : r.kind === "folder" ? "目录" : "文件" }}
                </span>
              </td>
              <td class="num small dim">{{ r.size ? formatSize(r.size) : "—" }}</td>
              <td>
                <div class="row-actions">
                  <button v-if="r.kind !== 'registry'" class="btn btn-sm btn-ghost" @click="openPath(r.path)"><FolderOpen :size="12" /></button>
                  <button v-if="r.kind === 'registry'" class="btn btn-sm btn-ghost" title="复制完整注册表路径（粘贴到 regedit 地址栏定位）" @click="openReg(r.path)"><ShieldAlert :size="12" /></button>
                  <button class="btn btn-sm btn-ghost" @click="copyPath(r.path)"><ClipboardCopy :size="12" /></button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>

    <div v-else class="card">
      <div class="empty" style="padding: 56px 16px">
        <Search :size="28" />
        <template v-if="scanned">没有找到与「{{ keyword }}」匹配的残留</template>
        <template v-else>输入软件关键词后开始扫描，结果会按体积排序</template>
        <div class="small mute">只做只读扫描，清理动作会二次确认并移入回收站</div>
      </div>
    </div>
  </div>
</template>
