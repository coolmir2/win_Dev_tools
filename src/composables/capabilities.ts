import { reactive } from "vue";
import { api } from "@/api";

/** 后端编译能力：维护类命令只有 --features maintenance 构建才注册 */
export const capabilities = reactive({
  maintenance: false,
});

let initialized = false;

export async function initCapabilities() {
  if (initialized) return;
  initialized = true;
  try {
    capabilities.maintenance = await api.maintenanceEnabled();
  } catch {
    capabilities.maintenance = false;
  }
}
