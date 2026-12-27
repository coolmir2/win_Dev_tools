import { computed, ref, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";

export type ThemeMode = "system" | "dark" | "light";
export type ResolvedTheme = "dark" | "light";

const STORAGE_KEY = "devtoolbox.theme";

function readSaved(): ThemeMode {
  try {
    const v = window.localStorage.getItem(STORAGE_KEY);
    if (v === "dark" || v === "light" || v === "system") return v;
  } catch {
    /* 本地存储不可用时按系统主题处理 */
  }
  return "system";
}

const media = typeof window !== "undefined" && window.matchMedia
  ? window.matchMedia("(prefers-color-scheme: dark)")
  : null;

const systemDark = ref(media ? media.matches : true);
if (media) {
  media.addEventListener("change", (e) => {
    systemDark.value = e.matches;
  });
}

/** system = 跟随系统（默认）；dark / light = 用户手动点击后的固定选择 */
export const themeMode = ref<ThemeMode>(readSaved());

export const resolvedTheme = computed<ResolvedTheme>(() =>
  themeMode.value === "system" ? (systemDark.value ? "dark" : "light") : themeMode.value
);

function applyToDocument(theme: ResolvedTheme) {
  const root = document.documentElement;
  root.dataset.theme = theme;
  root.style.colorScheme = theme;
}

function applyToNativeWindow(theme: ResolvedTheme) {
  // 同步原生标题栏明暗；非 Tauri 环境（纯浏览器预览）忽略
  try {
    getCurrentWindow().setTheme(theme).catch(() => {});
  } catch {
    /* ignore */
  }
}

let initialized = false;

export function initTheme() {
  if (initialized) return;
  initialized = true;
  applyToDocument(resolvedTheme.value);
  applyToNativeWindow(resolvedTheme.value);

  watch(
    themeMode,
    (m) => {
      try {
        window.localStorage.setItem(STORAGE_KEY, m);
      } catch {
        /* ignore */
      }
    },
    { immediate: false }
  );

  watch(
    resolvedTheme,
    (t) => {
      applyToDocument(t);
      applyToNativeWindow(t);
    },
    { immediate: false }
  );
}

/** 点击图标：在深色 / 浅色之间来回切换（会记住用户的选择） */
export function toggleTheme() {
  themeMode.value = resolvedTheme.value === "dark" ? "light" : "dark";
}

/** 右键图标：恢复“跟随系统” */
export function resetThemeToSystem() {
  themeMode.value = "system";
}

// 模块加载即应用（早于 Vue 挂载，避免首次渲染闪烁）
initTheme();