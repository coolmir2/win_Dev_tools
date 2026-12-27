import { invoke } from "@tauri-apps/api/core";
import type {
  AppInfo,
  ApplySummary,
  CatalogInstalled,
  CheckResult,
  ComponentItem,
  Dashboard,
  EditorDownload,
  EnvSnapshot,
  JdkReport,
  NodeReport,
  PackageItem,
  RemoteNodeVersion,
  ResidueItem,
  Snapshot,
  SystemBrief,
  ToolItem,
} from "./types";

export const api = {
  // 开发环境 · 工具总览
  scanToolchains: () => invoke<ToolItem[]>("scan_toolchains"),
  openToolLocation: (path: string) => invoke<void>("open_tool_location", { path }),
  installTool: (id: string) => invoke<string>("install_tool", { id }),
  cancelToolInstall: (id: string) => invoke<void>("cancel_tool_install", { id }),
  listJdks: () => invoke<JdkReport>("list_jdks"),
  switchJdk: (path: string, fixSystemPath: boolean) => invoke<string>("switch_jdk", { path, fixSystemPath }),
  listNodes: () => invoke<NodeReport>("list_nodes"),
  switchNode: (path: string, fixSystemPath: boolean) => invoke<string>("switch_node", { path, fixSystemPath }),
  listRemoteNodeVersions: () => invoke<RemoteNodeVersion[]>("list_remote_node_versions"),
  installNodeVersion: (version: string) => invoke<string>("install_node_version", { version }),

  // 开发环境 · 环境变量
  listEnvVars: () => invoke<EnvSnapshot>("list_env_vars"),
  setEnvVar: (scope: string, name: string, value: string) =>
    invoke<string>("set_env_var", { scope, name, value }),
  setPathEntries: (scope: string, entries: string[]) =>
    invoke<string>("set_path_entries", { scope, entries }),
  openEnvEditor: () => invoke<void>("open_env_editor"),

  // 下载中心
  startDownload: (url: string, fileName: string, dir: string) =>
    invoke<string>("start_download", { url, fileName, dir }),
  cancelDownload: (id: string) => invoke<void>("cancel_download", { id }),
  defaultDownloadDir: () => invoke<string>("default_download_dir"),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  openFolder: (path: string) => invoke<void>("open_folder", { path }),
  revealInExplorer: (path: string) => invoke<void>("reveal_in_explorer", { path }),
  resolveEditorDownload: (key: string) =>
    invoke<EditorDownload>("resolve_editor_download", { key }),
  wingetAvailable: () => invoke<boolean>("winget_available"),
  wingetInstall: (id: string, name: string) => invoke<string>("winget_install", { id, name }),
  detectCatalogInstalled: () => invoke<CatalogInstalled[]>("detect_catalog_installed"),

  // 软件包配置
  packageItems: () => invoke<PackageItem[]>("package_items"),
  applyPackage: (id: string, value: string) => invoke<string>("apply_package", { id, value }),
  applyRecommendedMirrors: () => invoke<ApplySummary>("apply_recommended_mirrors"),
  configPreview: (id: string) => invoke<string>("config_preview", { id }),
  openConfigFile: (id: string) => invoke<void>("open_config_file", { id }),

  // 应用维护 · 应用管理
  listInstalledApps: () => invoke<AppInfo[]>("list_installed_apps"),
  runUninstall: (name: string, uninstallString: string, quiet: boolean) =>
    invoke<string>("run_uninstall", { name, uninstallString, quiet }),
  appDirSize: (path: string) => invoke<number>("app_dir_size", { path }),
  openAppLocation: (path: string) => invoke<void>("open_app_location", { path }),

  // 应用维护 · 残留检查
  scanResidue: (keyword: string) => invoke<ResidueItem[]>("scan_residue", { keyword }),
  deleteResidue: (paths: string[]) => invoke<string>("delete_residue", { paths }),
  registryPathHint: (path: string) => invoke<string>("registry_path_hint", { path }),
  openStoragePath: (path: string) => invoke<void>("open_storage_path", { path }),

  // 应用维护 · 系统组件
  systemBrief: () => invoke<SystemBrief>("system_brief"),
  listComponents: () => invoke<ComponentItem[]>("list_components"),
  setLongPaths: (enabled: boolean) => invoke<string>("set_long_paths", { enabled }),
  setDeveloperMode: (enabled: boolean) => invoke<string>("set_developer_mode", { enabled }),
  openWindowsFeatures: () => invoke<void>("open_windows_features"),
  openInstalledUpdates: () => invoke<void>("open_installed_updates"),

  // 本机工具 · 系统监控
  monitorSnapshot: () => invoke<Snapshot>("monitor_snapshot"),
  killProcess: (pid: number) => invoke<string>("kill_process", { pid }),

  // 本机工具 · 环境诊断
  runDiagnostics: () => invoke<CheckResult[]>("run_diagnostics"),
  dashboard: () => invoke<Dashboard>("dashboard"),

  // 能力探测：维护类高危命令是否已编译进来
  maintenanceEnabled: () => invoke<boolean>("maintenance_enabled"),
};
