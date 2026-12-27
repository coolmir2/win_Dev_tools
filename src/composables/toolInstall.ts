import { reactive } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api } from "@/api";
import { toast, toastError } from "@/composables/toast";
import type { ToolItem } from "@/types";

export type InstallPhase =
  | "resolving"
  | "downloading"
  | "extracting"
  | "configuring"
  | "verifying"
  | "done"
  | "error"
  | "canceled";

export interface ToolInstallEvent {
  id: string;
  phase: InstallPhase;
  message: string;
  received: number;
  total: number;
}

export interface InstallTask {
  id: string;
  name: string;
  phase: InstallPhase;
  message: string;
  received: number;
  total: number;
}

/** 正在安装（或安装完正在重新扫描）的工具，按工具 id 索引；模块级保存，切换页面不丢 */
export const installTasks = reactive<Record<string, InstallTask>>({});

let listening = false;
let onFinished: ((id: string, ok: boolean) => void) | null = null;

/** 在工具总览页挂载时调用；事件监听全局只注册一次 */
export function initToolInstall(onDone: (id: string, ok: boolean) => void) {
  onFinished = onDone;
  if (listening) return;
  listening = true;
  listen<ToolInstallEvent>("tool-install", (ev) => {
    const p = ev.payload;
    const task = installTasks[p.id];
    if (p.phase === "done" || p.phase === "error" || p.phase === "canceled") {
      const name = task?.name || p.id;
      if (p.phase === "done") {
        toast(`${name}：${p.message}`, "ok", 5200);
        // 交给页面去重新扫描，扫描完成后由页面清理任务
        onFinished?.(p.id, true);
        if (!task) return;
        task.phase = "verifying";
        task.message = "安装完成，正在重新扫描…";
        return;
      }
      delete installTasks[p.id];
      if (p.phase === "error") toast(`${name}：${p.message}`, "err", 6500);
      else toast(`${name}：已取消安装`, "warn");
      onFinished?.(p.id, false);
      return;
    }
    if (task) {
      task.phase = p.phase;
      task.message = p.message;
      task.received = p.received;
      task.total = p.total;
    } else {
      installTasks[p.id] = {
        id: p.id,
        name: p.id,
        phase: p.phase,
        message: p.message,
        received: p.received,
        total: p.total,
      };
    }
  }).catch(() => {
    listening = false;
  });
}

export async function startToolInstall(t: ToolItem) {
  if (!t.install || installTasks[t.id]) return;
  installTasks[t.id] = {
    id: t.id,
    name: t.name,
    phase: "resolving",
    message: "正在准备安装…",
    received: 0,
    total: 0,
  };
  try {
    await api.installTool(t.id);
  } catch (e) {
    delete installTasks[t.id];
    toastError(e);
  }
}

export async function cancelToolInstall(id: string) {
  try {
    await api.cancelToolInstall(id);
  } catch (e) {
    toastError(e);
  }
}