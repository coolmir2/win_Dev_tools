use crate::util::{expand_env, is_admin, where_exe};
use serde::Serialize;
use std::net::TcpListener;
use winreg::enums::*;
use winreg::RegKey;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    pub id: String,
    pub name: String,
    pub group: String,
    pub status: String, // pass | warn | fail | info
    pub value: String,
    pub detail: String,
    pub fix: String,
    pub action: Option<String>,
    pub action_label: Option<String>,
}

const USER_ENV: &str = "Environment";
const SYS_ENV: &str = "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment";

fn read_reg_string(hive: isize, path: &str, name: &str) -> Option<String> {
    let root = RegKey::predef(hive);
    root.open_subkey(path).ok()?.get_value::<String, _>(name).ok()
}

fn read_env(name: &str) -> String {
    read_reg_string(HKEY_CURRENT_USER, USER_ENV, name).unwrap_or_default()
}

fn u32_reg(hive: isize, path: &str, name: &str) -> Option<u32> {
    let root = RegKey::predef(hive);
    root.open_subkey(path).ok()?.get_value::<u32, _>(name).ok()
}

fn check(id: &str, name: &str, group: &str, status: &str, value: &str, detail: &str, fix: &str) -> CheckResult {
    CheckResult {
        id: id.to_string(),
        name: name.to_string(),
        group: group.to_string(),
        status: status.to_string(),
        value: value.to_string(),
        detail: detail.to_string(),
        fix: fix.to_string(),
        action: None,
        action_label: None,
    }
}

fn with_action(mut c: CheckResult, action: &str, label: &str) -> CheckResult {
    c.action = Some(action.to_string());
    c.action_label = Some(label.to_string());
    c
}

#[tauri::command]
pub fn run_diagnostics() -> Vec<CheckResult> {
    let mut list: Vec<CheckResult> = Vec::new();
    let user_path = read_env("Path");
    let sys_path = read_reg_string(HKEY_LOCAL_MACHINE, SYS_ENV, "Path").unwrap_or_default();
    let joined = format!("{};{}", sys_path, user_path);

    // 1 权限
    let admin = is_admin();
    list.push(with_action(
        check(
            "admin",
            "管理员权限",
            "权限与系统",
            if admin { "pass" } else { "info" },
            if admin { "已提权运行" } else { "普通权限" },
            if admin {
                "可以修改系统级环境变量、系统组件开关"
            } else {
                "当前只能修改用户级配置；系统级操作会提示权限不足"
            },
            "需要系统级改动时，右键 exe → 以管理员身份运行",
        ),
        "info:admin",
        "了解",
    ));

    // 2 PATH 重复
    let entries: Vec<String> = joined
        .split(';')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let mut seen: Vec<String> = Vec::new();
    let mut dup: Vec<String> = Vec::new();
    for e in &entries {
        let norm = expand_env(e).trim_end_matches('\\').to_lowercase();
        if seen.contains(&norm) {
            dup.push(e.clone());
        } else {
            seen.push(norm);
        }
    }
    list.push(with_action(
        check(
            "path_dup",
            "PATH 重复条目",
            "环境变量",
            if dup.is_empty() { "pass" } else { "warn" },
            &format!("{} 条重复", dup.len()),
            &if dup.is_empty() {
                "PATH 中没有重复目录".to_string()
            } else {
                format!("重复：{}", dup.iter().take(3).cloned().collect::<Vec<_>>().join("; "))
            },
            "在「环境变量 → PATH 编辑」里删除重复项，可加快命令解析",
        ),
        "goto:envvars",
        "去清理",
    ));

    // 3 PATH 无效目录
    let invalid: Vec<String> = entries
        .iter()
        .filter(|e| !std::path::Path::new(&expand_env(e)).exists())
        .cloned()
        .collect();
    list.push(with_action(
        check(
            "path_invalid",
            "PATH 无效目录",
            "环境变量",
            if invalid.is_empty() { "pass" } else { "warn" },
            &format!("{} 条无效", invalid.len()),
            &if invalid.is_empty() {
                "PATH 中所有目录都存在".to_string()
            } else {
                format!("不存在：{}", invalid.iter().take(3).cloned().collect::<Vec<_>>().join("; "))
            },
            "删除已卸载软件残留的 PATH 条目，避免命令解析报错",
        ),
        "goto:envvars",
        "去检查",
    ));

    // 4 PATH 长度
    let len = joined.len();
    list.push(check(
        "path_len",
        "PATH 长度",
        "环境变量",
        if len > 8192 { "fail" } else if len > 2047 { "warn" } else { "pass" },
        &format!("{} 字符", len),
        if len > 2047 {
            "超过 2047 字符时，部分老程序与图形界面会截断 PATH"
        } else {
            "长度正常"
        },
        "合并或删除不常用目录，必要时用脚本按需追加 PATH",
    ));

    // 5 关键命令
    let key_tools = ["node", "npm", "git", "python", "pnpm"];
    let missing: Vec<&str> = key_tools.iter().copied().filter(|t| where_exe(t).is_none()).collect();
    list.push(with_action(
        check(
            "key_tools",
            "核心命令行工具",
            "开发工具链",
            if missing.is_empty() { "pass" } else if missing.len() < 3 { "warn" } else { "fail" },
            &format!("{}/{} 可用", key_tools.len() - missing.len(), key_tools.len()),
            &if missing.is_empty() {
                "node / npm / git / python / pnpm 均可调用".to_string()
            } else {
                format!("未找到：{}", missing.join(", "))
            },
            "用「工具总览」查看缺失项的安装包与官网地址",
        ),
        "goto:tools",
        "查看工具总览",
    ));

    // 6 同名变量冲突
    let mut conflicts: Vec<String> = Vec::new();
    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(USER_ENV) {
        for (name, _) in key.enum_values().flatten() {
            if name.eq_ignore_ascii_case("Path") {
                continue;
            }
            if read_reg_string(HKEY_LOCAL_MACHINE, SYS_ENV, &name).is_some() {
                conflicts.push(name);
            }
        }
    }
    list.push(check(
        "env_conflict",
        "用户 / 系统同名变量",
        "环境变量",
        if conflicts.is_empty() { "pass" } else { "warn" },
        &format!("{} 组冲突", conflicts.len()),
        &if conflicts.is_empty() {
            "没有同名变量覆盖".to_string()
        } else {
            format!("用户级会覆盖系统级：{}", conflicts.join(", "))
        },
        "确认取值后删除多余的一份，避免不同终端拿到不同值",
    ));

    // 7 TEMP 可写
    let temp = std::env::var("TEMP").unwrap_or_default();
    let temp_ok = !temp.is_empty() && std::path::Path::new(&temp).exists();
    list.push(check(
        "temp",
        "临时目录",
        "环境变量",
        if temp_ok { "pass" } else { "fail" },
        if temp.is_empty() { "未设置" } else { &temp },
        if temp_ok { "TEMP 目录存在，可被编译工具使用" } else { "TEMP 指向的目录不存在，编译与安装会失败" },
        "把 TEMP / TMP 重新指向 %LOCALAPPDATA%\\Temp",
    ));

    // 8 npm 镜像
    let npmrc = crate::util::home_dir().join(".npmrc");
    let npmrc_text = std::fs::read_to_string(&npmrc).unwrap_or_default();
    let npm_registry = npmrc_text
        .lines()
        .find(|l| l.trim().to_lowercase().starts_with("registry="))
        .map(|l| l.split('=').nth(1).unwrap_or("").trim().to_string())
        .unwrap_or_default();
    let is_mirror = npm_registry.contains("npmmirror") || npm_registry.contains("tencent") || npm_registry.contains("huawei") || npm_registry.contains("taobao");
    list.push(with_action(
        check(
            "npm_registry",
            "npm 镜像源",
            "网络与镜像",
            if is_mirror { "pass" } else if npm_registry.is_empty() { "warn" } else { "info" },
            if npm_registry.is_empty() { "未配置（走官方源）" } else { &npm_registry },
            if is_mirror {
                "已使用国内镜像，npm / pnpm 安装速度正常"
            } else {
                "官方源在国内常出现超时、卡在 idealTree"
            },
            "在「软件包配置」里切到淘宝 npmmirror",
        ),
        "goto:packages",
        "去切换镜像",
    ));

    // 9 pip 镜像
    let pip_ini = std::path::Path::new(&std::env::var("APPDATA").unwrap_or_default()).join("pip\\pip.ini");
    let pip_text = std::fs::read_to_string(&pip_ini).unwrap_or_default();
    let pip_mirror = pip_text.to_lowercase().contains("tuna") || pip_text.to_lowercase().contains("aliyun") || pip_text.to_lowercase().contains("tencent");
    list.push(with_action(
        check(
            "pip_index",
            "pip 镜像源",
            "网络与镜像",
            if pip_mirror { "pass" } else { "warn" },
            if pip_mirror { "已配置国内镜像" } else { "未配置" },
            if pip_mirror { "pip install 走国内源" } else { "默认走 pypi.org，安装大包容易超时" },
            "在「软件包配置」里一键配置清华源",
        ),
        "goto:packages",
        "去配置",
    ));

    // 10 Git 代理
    let gitconfig = crate::util::home_dir().join(".gitconfig");
    let git_text = std::fs::read_to_string(&gitconfig).unwrap_or_default().to_lowercase();
    let has_proxy = git_text.contains("proxy =");
    list.push(with_action(
        check(
            "git_proxy",
            "Git 代理",
            "网络与镜像",
            if has_proxy { "pass" } else { "info" },
            if has_proxy { "已设置代理" } else { "未设置代理" },
            if has_proxy { "拉取 GitHub 走本地代理" } else { "GitHub 直连慢时可配置本地代理端口" },
            "在「软件包配置 → Git 代理」填入本机代理端口",
        ),
        "goto:packages",
        "去配置",
    ));

    // 11 长路径
    let long_paths = u32_reg(
        HKEY_LOCAL_MACHINE,
        "SYSTEM\\CurrentControlSet\\Control\\FileSystem",
        "LongPathsEnabled",
    )
    .unwrap_or(0);
    list.push(with_action(
        check(
            "long_paths",
            "长路径支持",
            "运行时组件",
            if long_paths == 1 { "pass" } else { "warn" },
            if long_paths == 1 { "已开启" } else { "未开启" },
            "node_modules、Cargo target 深层路径超过 260 字符会报路径过长",
            "开启后需要重启，且在「系统组件」页可一键切换",
        ),
        "set:longpaths",
        "一键开启",
    ));

    // 12 开发者模式
    let dev_mode = u32_reg(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AppModelUnlock",
        "AllowDevelopmentWithoutDevLicense",
    )
    .unwrap_or(0);
    list.push(with_action(
        check(
            "dev_mode",
            "开发者模式",
            "运行时组件",
            if dev_mode == 1 { "pass" } else { "info" },
            if dev_mode == 1 { "已开启" } else { "未开启" },
            "调试 UWP / 侧载应用、部分 MSIX 工具需要",
            "一般 Web / 桌面开发可不开，需要时在「系统组件」里开启",
        ),
        "set:devmode",
        "一键开启",
    ));

    // 13 WebView2
    let wv2 = read_reg_string(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
        "pv",
    )
    .unwrap_or_default();
    list.push(check(
        "webview2",
        "WebView2 运行时",
        "运行时组件",
        if wv2.is_empty() { "fail" } else { "pass" },
        if wv2.is_empty() { "未安装" } else { &wv2 },
        if wv2.is_empty() {
            "Tauri 打包的程序依赖它，缺失会白屏"
        } else {
            "桌面程序渲染内核就绪"
        },
        "到微软官网安装 Evergreen Runtime",
    ));

    // 14 系统盘空间
    let disks = sysinfo::Disks::new_with_refreshed_list();
    if let Some(d) = disks.list().iter().find(|d| d.mount_point().to_string_lossy().starts_with("C")) {
        let total = d.total_space().max(1);
        let free = d.available_space();
        let pct = free as f64 / total as f64 * 100.0;
        list.push(check(
            "disk_space",
            "系统盘剩余空间",
            "权限与系统",
            if pct < 5.0 { "fail" } else if pct < 12.0 { "warn" } else { "pass" },
            &format!("{} 剩余 {:.0}%", d.mount_point().to_string_lossy(), pct),
            &format!(
                "可用 {} / 共 {}；低于 10% 时编译缓存与虚拟内存都会受影响",
                crate::util::format_size(free),
                crate::util::format_size(total)
            ),
            "清理系统盘的大目录或卸载不常用的软件",
        ));
    }

    // 15 系统代理
    let proxy_enable = u32_reg(
        HKEY_CURRENT_USER,
        "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings",
        "ProxyEnable",
    )
    .unwrap_or(0);
    let proxy_server = read_reg_string(
        HKEY_CURRENT_USER,
        "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings",
        "ProxyServer",
    )
    .unwrap_or_default();
    let proxy_detail = if proxy_enable == 1 {
        format!("代理服务器：{}", proxy_server)
    } else {
        "IE / WinINET 代理未开启，部分命令行工具不读取系统代理".to_string()
    };
    list.push(check(
        "sys_proxy",
        "系统代理",
        "网络与镜像",
        "info",
        if proxy_enable == 1 { "已开启" } else { "未开启" },
        &proxy_detail,
        "命令行工具需要单独配置 http_proxy 环境变量或 Git 代理",
    ));

    // 16 常用端口
    let ports = [3000u16, 5173, 8080, 3306];
    let busy: Vec<String> = ports
        .iter()
        .filter(|p| TcpListener::bind(("127.0.0.1", **p)).is_err())
        .map(|p| p.to_string())
        .collect();
    let port_detail = if busy.is_empty() {
        "3000/5173/8080/3306 空闲".to_string()
    } else {
        format!("被占用：{}", busy.join(", "))
    };
    list.push(check(
        "ports",
        "常用开发端口",
        "权限与系统",
        if busy.is_empty() { "pass" } else { "info" },
        &port_detail,
        "Vite 默认 5173、Node 常用 3000；被占用时启动开发服务器会换端口",
        "用「系统监控」的进程列表定位占用端口的程序",
    ));

    // 17 PowerShell 执行策略
    let policy = read_reg_string(
        HKEY_CURRENT_USER,
        "Software\\Microsoft\\PowerShell\\1\\ShellIds\\Microsoft.PowerShell",
        "ExecutionPolicy",
    )
    .or_else(|| {
        read_reg_string(
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Microsoft\\PowerShell\\1\\ShellIds\\Microsoft.PowerShell",
            "ExecutionPolicy",
        )
    })
    .unwrap_or_else(|| "未设置（默认 Restricted）".to_string());
    let policy_ok = policy.to_lowercase().contains("remotesigned") || policy.to_lowercase().contains("bypass") || policy.to_lowercase().contains("unrestricted");
    list.push(check(
        "ps_policy",
        "PowerShell 执行策略",
        "开发工具链",
        if policy_ok { "pass" } else { "warn" },
        &policy,
        "策略过严时 npm.ps1 / pnpm.ps1 会被拒绝执行",
        "在 PowerShell 里执行：Set-ExecutionPolicy -Scope CurrentUser RemoteSigned",
    ));

    // 18 TLS 1.2
    let tls = u32_reg(
        HKEY_LOCAL_MACHINE,
        "SYSTEM\\CurrentControlSet\\Control\\SecurityProviders\\SCHANNEL\\Protocols\\TLS 1.2\\Client",
        "Enabled",
    )
    .unwrap_or(1);
    list.push(check(
        "tls12",
        "TLS 1.2 客户端",
        "网络与镜像",
        if tls == 0 { "fail" } else { "pass" },
        if tls == 0 { "已禁用" } else { "已启用" },
        "npm / pip / git 走 HTTPS 都依赖 TLS 1.2",
        "若被组策略禁用，需要 IT 恢复 SCHANNEL 设置",
    ));

    let group_order = |g: &str| match g {
        "权限与系统" => 0,
        "环境变量" => 1,
        "开发工具链" => 2,
        "网络与镜像" => 3,
        _ => 4,
    };
    list.sort_by(|a, b| group_order(&a.group).cmp(&group_order(&b.group)));
    list
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub hostname: String,
    pub os_name: String,
    pub is_admin: bool,
    pub user_path_count: usize,
    pub system_path_count: usize,
    pub user_var_count: usize,
    pub system_var_count: usize,
    pub app_count: usize,
    pub disk_total: u64,
    pub disk_free: u64,
    pub mem_total: u64,
    pub mem_used: u64,
    pub cpu_usage: f32,
}

#[tauri::command]
pub fn dashboard() -> Dashboard {
    let user_path = read_env("Path");
    let sys_path = read_reg_string(HKEY_LOCAL_MACHINE, SYS_ENV, "Path").unwrap_or_default();
    let count_entries = |p: &str| p.split(';').filter(|s| !s.trim().is_empty()).count();
    let count_vars = |hive: isize, key: &str| -> usize {
        RegKey::predef(hive)
            .open_subkey(key)
            .ok()
            .map(|k| k.enum_values().flatten().count())
            .unwrap_or(0)
    };
    let mut sys = sysinfo::System::new_all();
    sys.refresh_all();
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let (mut total, mut free) = (0u64, 0u64);
    if let Some(d) = disks.list().iter().find(|d| d.mount_point().to_string_lossy().starts_with("C")) {
        total = d.total_space();
        free = d.available_space();
    }
    let _ = expand_env("");
    Dashboard {
        hostname: std::env::var("COMPUTERNAME").unwrap_or_default(),
        os_name: {
            let nt = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
            let product = read_reg_string(HKEY_LOCAL_MACHINE, nt, "ProductName").unwrap_or_default();
            let build: u32 = read_reg_string(HKEY_LOCAL_MACHINE, nt, "CurrentBuild")
                .and_then(|b| b.parse().ok())
                .unwrap_or(0);
            let family = if build >= 22000 { "Windows 11" } else { "Windows 10" };
            format!("{} {}", family, product.replace("Windows 10", "").replace("Windows 11", "").trim())
        },
        is_admin: is_admin(),
        user_path_count: count_entries(&user_path),
        system_path_count: count_entries(&sys_path),
        user_var_count: count_vars(HKEY_CURRENT_USER, USER_ENV),
        system_var_count: count_vars(HKEY_LOCAL_MACHINE, SYS_ENV),
        app_count: crate::apps::list_installed_apps().len(),
        disk_total: total,
        disk_free: free,
        mem_total: sys.total_memory(),
        mem_used: sys.used_memory(),
        cpu_usage: sys.global_cpu_info().cpu_usage(),
    }
}
