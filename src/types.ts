export interface JdkItem {
  path: string;
  version: string;
  vendor: string;
  /** 当前用户 JAVA_HOME 指向它 */
  isCurrent: boolean;
  /** where java 第一个命中的就是它 */
  isOnPath: boolean;
}

export interface JdkReport {
  jdks: JdkItem[];
  javaHome: string;
  whereJava: string;
  /** 系统 PATH 中会抢在用户 PATH 之前的其它 java.exe 目录 */
  systemConflicts: string[];
  isAdmin: boolean;
}

export interface ToolInstallMeta {
  method: "archive" | "winget";
  /** 下载来源说明，如「npmmirror 国内镜像」「winget 官方源」 */
  source: string;
  /** 安装动作与影响说明（确认弹窗展示） */
  note: string;
}

export interface ToolItem {
  id: string;
  name: string;
  category: string;
  command: string;
  path: string | null;
  version: string;
  status: "ok" | "warn" | "missing";
  hint: string;
  homepage: string;
  /** 一键安装信息；null 表示该工具暂无安装源 */
  install?: ToolInstallMeta | null;
}

export interface PathEntry {
  raw: string;
  expanded: string;
  exists: boolean;
  duplicate: boolean;
}

export interface EnvVar {
  name: string;
  value: string;
  valueType: string;
  scope: "user" | "system";
  pathEntries: PathEntry[];
}

export interface EnvSnapshot {
  user: EnvVar[];
  system: EnvVar[];
  isAdmin: boolean;
}

export interface ConfigOption {
  label: string;
  value: string;
}

export interface PackageItem {
  id: string;
  name: string;
  desc: string;
  filePath: string;
  current: string;
  options: ConfigOption[];
  kind: string;
  exists: boolean;
}

export interface AppInfo {
  name: string;
  version: string;
  publisher: string;
  installLocation: string;
  uninstallString: string;
  quietUninstall: string;
  sizeKb: number;
  installDate: string;
  hive: string;
  key: string;
}

export interface ResidueItem {
  path: string;
  kind: "folder" | "file" | "registry";
  size: number;
  detail: string;
}

export interface SystemBrief {
  osName: string;
  osVersion: string;
  osBuild: string;
  arch: string;
  hostname: string;
  username: string;
  cpu: string;
  cores: number;
  memTotal: number;
  isAdmin: boolean;
  uptime: number;
}

export interface ComponentItem {
  name: string;
  version: string;
  detail: string;
  status: "ok" | "warn" | "missing";
  category: string;
}

export interface ProcInfo {
  pid: number;
  name: string;
  cpu: number;
  memory: number;
}

export interface DiskInfo {
  name: string;
  mount: string;
  fs: string;
  total: number;
  free: number;
  used: number;
}

export interface Snapshot {
  cpuUsage: number;
  cpuModel: string;
  cores: number;
  cpuPerCore: number[];
  memUsed: number;
  memTotal: number;
  swapUsed: number;
  swapTotal: number;
  uptime: number;
  load1: number;
  load5: number;
  load15: number;
  processCount: number;
  processes: ProcInfo[];
  disks: DiskInfo[];
  netRxRate: number;
  netTxRate: number;
  netRxTotal: number;
  netTxTotal: number;
  timestamp: number;
}

export interface CheckResult {
  id: string;
  name: string;
  group: string;
  status: "pass" | "warn" | "fail" | "info";
  value: string;
  detail: string;
  fix: string;
  action: string | null;
  actionLabel: string | null;
}

export interface Dashboard {
  hostname: string;
  osName: string;
  isAdmin: boolean;
  userPathCount: number;
  systemPathCount: number;
  userVarCount: number;
  systemVarCount: number;
  appCount: number;
  diskTotal: number;
  diskFree: number;
  memTotal: number;
  memUsed: number;
  cpuUsage: number;
}

export interface DownloadProgress {
  id: string;
  fileName: string;
  received: number;
  total: number;
  state: "running" | "done" | "error" | "canceled";
  message: string;
}

export interface EditorDownload {
  url: string;
  fileName: string;
  version: string;
  source: string;
}

export interface ApplySummary {
  applied: string[];
  failed: string[];
}

export interface NodeItem {
  path: string;
  version: string;
  source: string;
  /** 当前用户 PATH 最前面命中的就是它 */
  isOnPath: boolean;
}

export interface NodeReport {
  nodes: NodeItem[];
  whereNode: string;
  /** 系统 PATH 中会抢在用户 PATH 之前的其它 node.exe 目录 */
  systemConflicts: string[];
  isAdmin: boolean;
}

export interface CatalogInstalled {
  /** 对应下载中心清单的 item.id */
  id: string;
  version: string;
  location: string;
  /** 命中线索：注册表 / 安装目录 / PATH */
  source: string;
}

export interface RemoteNodeVersion {
  version: string;
  lts: string;
  date: string;
}
