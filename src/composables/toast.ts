import { reactive } from "vue";

export type ToastType = "ok" | "err" | "warn" | "info";

export interface ToastItem {
  id: number;
  type: ToastType;
  message: string;
}

export const toasts = reactive<ToastItem[]>([]);
let seq = 1;

export function toast(message: string, type: ToastType = "ok", duration = 3200) {
  const id = seq++;
  toasts.push({ id, type, message });
  window.setTimeout(() => {
    const idx = toasts.findIndex((t) => t.id === id);
    if (idx >= 0) toasts.splice(idx, 1);
  }, duration);
}

export function toastError(e: unknown) {
  const msg = typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
  toast(msg || "操作失败", "err", 4500);
}
