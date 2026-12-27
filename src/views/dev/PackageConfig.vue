<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import { FileCode2, FolderOpen, PencilLine, Rocket, RotateCw, Sparkles } from "lucide-vue-next";
import { api } from "@/api";
import { confirmAction } from "@/composables/confirm";
import { toast, toastError } from "@/composables/toast";
import { shortPath } from "@/utils/format";
import type { PackageItem } from "@/types";

const items = ref<PackageItem[]>([]);
const loading = ref(false);
const loadError = ref("");
const selected = reactive<Record<string, string>>({});
const previewOpen = ref(false);
const previewTitle = ref("");
const previewText = ref("");
const applying = reactive<Record<string, boolean>>({});
const applyingAll = ref(false);

/** 当前值不在预设选项里时（例如本机已有自定义 GOPROXY 链），尽量匹配到最接近的预设项 */
function initialSelection(it: PackageItem): string {
  if (!it.current) return it.options[0]?.value ?? "";
  if (it.options.some((o) => o.value === it.current)) return it.current;
  if (it.id === "go") {
    const first = it.current.split(",")[0].trim().toLowerCase();
    const hit = it.options.find((o) => o.value && o.value.split(",")[0].trim().toLowerCase() === first);
    if (hit) return hit.value;
  }
  return it.current;
}

async function load() {
  loading.value = true;
  loadError.value = "";
  try {
    items.value = await api.packageItems();
    for (const it of items.value) {
      if (!(it.id in selected)) selected[it.id] = initialSelection(it);
    }
  } catch (e) {
    loadError.value = e instanceof Error ? `加载配置失败：${e.message}` : "加载配置失败，请重试";
    toastError(e);
  } finally {
    loading.value = false;
  }
}

async function openConfig(item: PackageItem) {
  try {
    await api.openConfigFile(item.id);
  } catch (e) {
    toastError(e);
  }
}

function labelOf(item: PackageItem, value: string) {
  return item.options.find((o) => o.value === value)?.label || value || "未配置";
}

async function applyOne(item: PackageItem) {
  const target = selected[item.id];
  const ok = await confirmAction({
    title: "修改软件包配置",
    message: `${item.name} 将写入：${labelOf(item, target)}`,
    detail: `目标文件：${item.filePath}\n只修改对应键值，其他内容保持不变。`,
  });
  if (!ok) return;
  applying[item.id] = true;
  try {
    toast(await api.applyPackage(item.id, target ?? ""), "ok");
    await load();
  } catch (e) {
    toastError(e);
  } finally {
    applying[item.id] = false;
  }
}

async function applyRecommended() {
  if (applyingAll.value) return;
  const ok = await confirmAction({
    title: "一键配置国内镜像",
    message: "将把 npm / Yarn / pip / Cargo / Go / Maven 切换到国内镜像源。",
    detail: "分别写入 .npmrc、.yarnrc、pip.ini、Cargo config.toml、Go env（%APPDATA%\\go\\env）与 Maven settings.xml；只修改对应镜像项，其他内容保持不变。如公司要求走内网私服，请逐项单独设置。",
    confirmText: "开始配置",
  });
  if (!ok) return;
  applyingAll.value = true;
  try {
    const res = await api.applyRecommendedMirrors();
    if (res.failed.length) {
      toast(`已完成 ${res.applied.length} 项，失败 ${res.failed.length} 项：${res.failed[0]}`, "warn", 5000);
    } else {
      toast(`已配置 ${res.applied.length} 项镜像源`, "ok");
    }
    await load();
  } catch (e) {
    toastError(e);
  } finally {
    applyingAll.value = false;
  }
}

async function preview(item: PackageItem) {
  try {
    previewText.value = await api.configPreview(item.id);
    previewTitle.value = item.filePath;
    previewOpen.value = true;
  } catch (e) {
    toastError(e);
  }
}

onMounted(load);
</script>

<template>
  <div class="page">
    <div class="card">
      <div class="card-head">
        <div>
          <div class="card-title"><Sparkles :size="14" /> 常用镜像与代理</div>
          <div class="card-desc">直接改写各包管理器的配置文件，写入前二次确认，写入后自动同步当前值</div>
        </div>
        <div class="hstack">
          <button class="btn btn-sm" :disabled="loading" @click="load"><RotateCw :size="13" :class="{ spin: loading }" /></button>
          <button class="btn btn-primary" :disabled="applyingAll" @click="applyRecommended">
            <Rocket :size="14" /> {{ applyingAll ? "配置中…" : "一键配置国内镜像" }}
          </button>
        </div>
      </div>
    </div>

    <div v-if="loadError" class="card">
      <div class="card-body hstack">
        <span class="small" style="color: var(--err)">{{ loadError }}</span>
        <button class="btn btn-sm" @click="load">重试</button>
      </div>
    </div>

    <div class="grid grid-2">
      <div v-for="item in items" :key="item.id" class="card">
        <div class="card-head">
          <div style="min-width: 0">
            <div class="card-title">
              {{ item.name }}
              <span class="badge" :class="item.exists ? 'badge-ok' : 'badge'">{{ item.exists ? "已存在" : "待创建" }}</span>
            </div>
            <div class="card-desc ellipsis" :title="item.filePath">{{ shortPath(item.filePath, 44) }}</div>
          </div>
          <button class="btn btn-sm btn-ghost" @click="preview(item)"><FileCode2 :size="13" /></button>
        </div>
        <div class="card-body vstack" style="gap: 12px">
          <div class="small mute">{{ item.desc }}</div>
          <div class="code" style="max-height: 60px; padding: 8px 10px">{{ item.current || "（未配置，使用默认值）" }}</div>
          <div class="hstack wrap">
            <button
              v-for="opt in item.options"
              :key="opt.value"
              class="chip"
              :class="{ active: selected[item.id] === opt.value }"
              @click="selected[item.id] = opt.value"
            >
              {{ opt.label }}
            </button>
          </div>
          <div class="hstack">
            <button class="btn btn-primary" :disabled="applying[item.id] || selected[item.id] === item.current" @click="applyOne(item)">
              <PencilLine :size="13" /> {{ applying[item.id] ? "写入中…" : "应用" }}
            </button>
            <button class="btn" :disabled="!item.exists" @click="openConfig(item)"><FolderOpen :size="13" /> 打开配置</button>
            <span v-if="item.current && selected[item.id] === item.current" class="small mute">当前已是该值</span>
          </div>
        </div>
      </div>
    </div>

    <Transition name="fade">
      <div v-if="previewOpen" class="mask" @click.self="previewOpen = false">
        <div class="modal" style="width: 560px">
          <div class="modal-head"><FileCode2 :size="16" /> 配置文件内容</div>
          <div class="modal-body">
            <div class="small mute" style="margin-bottom: 8px">{{ previewTitle }}</div>
            <pre class="code" style="max-height: 360px">{{ previewText }}</pre>
          </div>
          <div class="modal-foot">
            <button class="btn" @click="previewOpen = false">关闭</button>
          </div>
        </div>
      </div>
    </Transition>
  </div>
</template>
