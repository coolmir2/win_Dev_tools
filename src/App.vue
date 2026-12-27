<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useRoute } from "vue-router";
import {
  Activity,
  AppWindow,
  Boxes,
  DownloadCloud,
  Layers,
  Moon,
  Package,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
  Stethoscope,
  Sun,
  Trash2,
  Wrench,
} from "lucide-vue-next";
import ConfirmHost from "@/components/ConfirmHost.vue";
import ToastHost from "@/components/ToastHost.vue";
import { api } from "@/api";
import { initCapabilities } from "@/composables/capabilities";
import {
  resetThemeToSystem,
  resolvedTheme,
  themeMode,
  toggleTheme,
} from "@/composables/theme";
import type { Dashboard } from "@/types";

const route = useRoute();
const dash = ref<Dashboard | null>(null);

const themeLabel = computed(() => {
  if (themeMode.value === "system") {
    return resolvedTheme.value === "dark" ? "跟随系统 · 深色" : "跟随系统 · 浅色";
  }
  return resolvedTheme.value === "dark" ? "深色模式" : "浅色模式";
});
const themeTip = computed(() =>
  `${resolvedTheme.value === "dark" ? "点击切换为浅色" : "点击切换为深色"}（右键恢复跟随系统）`
);

const groups = [
  {
    label: "开发环境",
    items: [
      { to: "/dev/tools", text: "工具总览", icon: Boxes },
      { to: "/dev/env", text: "环境变量", icon: SlidersHorizontal },
      { to: "/dev/downloads", text: "下载中心", icon: DownloadCloud },
      { to: "/dev/packages", text: "软件包配置", icon: Package },
    ],
  },
  {
    label: "应用维护",
    items: [
      { to: "/app/apps", text: "应用管理", icon: AppWindow },
      { to: "/app/residue", text: "残留检查", icon: Trash2 },
      { to: "/app/components", text: "系统组件", icon: Layers },
    ],
  },
  {
    label: "本机工具",
    items: [
      { to: "/local/monitor", text: "系统监控", icon: Activity },
      { to: "/local/doctor", text: "环境诊断", icon: Stethoscope },
    ],
  },
];

const title = computed(() => (route.meta.title as string) || "DevToolbox");
const sub = computed(() => (route.meta.sub as string) || "");

onMounted(async () => {
  void initCapabilities();
  try {
    dash.value = await api.dashboard();
  } catch {
    dash.value = null;
  }
});
</script>

<template>
  <div class="app">
    <aside class="sidebar">
      <div class="brand">
        <div class="brand-logo"><Wrench :size="18" /></div>
        <div class="brand-text">
          <div class="brand-name">DevToolbox</div>
          <div class="brand-sub">Windows 开发工具箱</div>
        </div>
      </div>

      <nav class="nav">
        <template v-for="g in groups" :key="g.label">
          <div class="nav-group-label">{{ g.label }}</div>
          <RouterLink v-for="item in g.items" :key="item.to" :to="item.to" custom v-slot="{ navigate }">
            <div
              class="nav-item"
              :class="{ active: route.path === item.to }"
              @click="navigate"
            >
              <component :is="item.icon" :size="16" />
              <span>{{ item.text }}</span>
            </div>
          </RouterLink>
        </template>
      </nav>

      <div class="sidebar-foot">
        <div class="foot-row">
          <span>主机</span>
          <b>{{ dash?.hostname || "—" }}</b>
        </div>
        <div class="foot-row">
          <span>系统</span>
          <b style="max-width: 130px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap">
            {{ dash?.osName || "—" }}
          </b>
        </div>
        <div class="foot-row">
          <span>版本</span>
          <b>v0.1.0</b>
        </div>
        <div class="theme-row">
          <button
            class="theme-btn"
            type="button"
            :title="themeTip"
            :aria-label="themeTip"
            @click="toggleTheme"
            @contextmenu.prevent="resetThemeToSystem"
          >
            <component :is="resolvedTheme === 'dark' ? Sun : Moon" :size="15" />
          </button>
          <span class="theme-label">{{ themeLabel }}</span>
        </div>
      </div>
    </aside>

    <main class="main">
      <header class="topbar">
        <div>
          <h1>{{ title }}</h1>
          <div class="sub">{{ sub }}</div>
        </div>
        <div class="topbar-actions">
          <span class="badge" :class="dash?.isAdmin ? 'badge-ok' : 'badge'">
            <component :is="dash?.isAdmin ? ShieldCheck : ShieldAlert" :size="12" />
            {{ dash?.isAdmin ? "管理员权限" : "普通权限" }}
          </span>
        </div>
      </header>

      <div class="content">
        <RouterView v-slot="{ Component }">
          <component :is="Component" />
        </RouterView>
      </div>
    </main>

    <ConfirmHost />
    <ToastHost />
  </div>
</template>
