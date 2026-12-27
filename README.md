# DevToolbox · Windows 开发工具箱

面向 Windows 开发者的本地工具箱，基于 **Tauri 2 + Vue 3 + Rust**，产出单文件便携 exe，使用系统原生 WebView2，所有数据均来自本机真实探测（PATH、注册表、系统接口）。

## 功能

| 分组 | 页面 | 能力 |
| --- | --- | --- |
| 开发环境 | 工具总览 | 探测 34 个常见开发工具，缺失项一键安装（国内镜像优先），支持 JDK / Node 多版本切换 |
| 开发环境 | 环境变量 | 用户 / 系统变量查看与编辑，PATH 逐条管理 |
| 开发环境 | 下载中心 | 常用编辑器官方安装包直下、按链接下载、winget 一键安装，自动标记本机已安装的软件 |
| 开发环境 | 软件包配置 | npm / pnpm / pip / Go / Cargo / Maven / Yarn / Git 镜像源与代理配置 |
| 应用维护 | 应用管理 | 读取注册表卸载项，支持搜索、查看位置、卸载 |
| 应用维护 | 残留检查 | 按关键词扫描残留目录与注册表项，清理进回收站 |
| 应用维护 | 系统组件 | .NET / VC++ / WebView2 / Windows SDK / WSL 体检，开发者模式与长路径开关 |
| 本机工具 | 系统监控 | CPU / 内存 / 网络实时曲线、磁盘占用、高占用进程 |
| 本机工具 | 环境诊断 | 环境体检并给出处理建议 |

支持浅色 / 深色主题，默认跟随系统，可手动切换并记忆。

## 安全约定

- 只读探测无需权限；配置类写操作先二次确认，修改系统级配置需管理员权限。
- 卸载、删除残留、结束进程类命令默认**不编入**，需 `--features maintenance` 启用；删除走回收站并受后端路径护栏约束。
- 后端对路径、winget 包 ID、配置项、环境变量名做白名单与边界校验；下载与安装目标限制在下载目录和 `%LOCALAPPDATA%\DevToolbox` 内。
- 工具安装对来源哈希做校验，不一致立即中止并清理。

## 开发与构建

```powershell
pnpm install
pnpm tauri dev                    # 开发模式
pnpm tauri build --no-bundle      # 产出便携 exe：src-tauri/target/release/dev-toolbox.exe
```

> 若绕过 Tauri CLI 直接 `cargo build --release`，必须加 `--features tauri/custom-protocol`，否则 exe 不会内嵌前端资源，运行时会去连 `localhost:5183` 并显示拒绝连接。

质量检查：

```powershell
pnpm typecheck
cargo test --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml --all-features
```

CI 见 `.github/workflows/ci.yml`。联网解析测试默认 `#[ignore]`，需手动执行 `resolve_sources -- --ignored --nocapture`。

## 目录

```
src/                     前端（Vue 3 + vue-router hash 模式）
  views/dev|app|local/   9 个页面
src-tauri/src/           Rust 后端，一页一模块
scripts/                 开发期辅助脚本
```

## 许可证

[MIT](./LICENSE)
