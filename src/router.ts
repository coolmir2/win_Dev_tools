import { createRouter, createWebHashHistory } from "vue-router";

const routes = [
  { path: "/", redirect: "/dev/tools" },
  {
    path: "/dev/tools",
    component: () => import("@/views/dev/ToolsOverview.vue"),
    meta: { title: "工具总览", sub: "本机开发工具链体检：缺失项一键安装（国内镜像优先），支持 JDK / Node 多版本切换" },
  },
  {
    path: "/dev/env",
    component: () => import("@/views/dev/EnvVars.vue"),
    meta: { title: "环境变量", sub: "用户 / 系统变量的查看、编辑与 PATH 逐条管理" },
  },
  {
    path: "/dev/downloads",
    component: () => import("@/views/dev/DownloadCenter.vue"),
    meta: { title: "下载中心", sub: "常用编辑器直接下载安装包，winget 一键安装常用开发软件，或按链接下载到本地" },
  },
  {
    path: "/dev/packages",
    component: () => import("@/views/dev/PackageConfig.vue"),
    meta: { title: "软件包配置", sub: "npm / pip / Go / Cargo / Maven / Git 镜像与代理，一次配好不再卡安装" },
  },
  {
    path: "/app/apps",
    component: () => import("@/views/app/AppManager.vue"),
    meta: { title: "应用管理", sub: "读取注册表卸载项，查看占用并执行卸载" },
  },
  {
    path: "/app/residue",
    component: () => import("@/views/app/ResidueCheck.vue"),
    meta: { title: "残留检查", sub: "按关键词扫描卸载后遗留的目录与注册表项" },
  },
  {
    path: "/app/components",
    component: () => import("@/views/app/SystemComponents.vue"),
    meta: { title: "系统组件", sub: "运行库、SDK、WSL 与系统开发开关的体检与切换" },
  },
  {
    path: "/local/monitor",
    component: () => import("@/views/local/SystemMonitor.vue"),
    meta: { title: "系统监控", sub: "CPU、内存、磁盘、网络与高占用进程实时采样" },
  },
  {
    path: "/local/doctor",
    component: () => import("@/views/local/EnvDoctor.vue"),
    meta: { title: "环境诊断", sub: "一键体检 PATH、镜像、组件与端口等常见开发环境问题" },
  },
];

export const router = createRouter({
  history: createWebHashHistory(),
  routes,
});
