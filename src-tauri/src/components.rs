use crate::util::{env_path, is_admin, run_capture, run_shell, shell_open, where_exe};
use serde::Serialize;
use std::time::Duration;
use winreg::enums::*;
use winreg::RegKey;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SystemBrief {
    pub os_name: String,
    pub os_version: String,
    pub os_build: String,
    pub arch: String,
    pub hostname: String,
    pub username: String,
    pub cpu: String,
    pub cores: usize,
    pub mem_total: u64,
    pub is_admin: bool,
    pub uptime: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ComponentItem {
    pub name: String,
    pub version: String,
    pub detail: String,
    pub status: String, // ok | warn | missing
    pub category: String,
}

fn reg_str(hive: isize, path: &str, name: &str) -> String {
    let root = RegKey::predef(hive);
    root.open_subkey(path)
        .ok()
        .and_then(|k| k.get_value::<String, _>(name).ok())
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn reg_u32(hive: isize, path: &str, name: &str) -> u32 {
    let root = RegKey::predef(hive);
    root.open_subkey(path)
        .ok()
        .and_then(|k| k.get_value::<u32, _>(name).ok())
        .unwrap_or(0)
}

fn os_brief_parts() -> (String, String, String) {
    let nt = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let product = reg_str(HKEY_LOCAL_MACHINE, nt, "ProductName");
    let display = reg_str(HKEY_LOCAL_MACHINE, nt, "DisplayVersion");
    let build = reg_str(HKEY_LOCAL_MACHINE, nt, "CurrentBuild");
    let ubr = reg_u32(HKEY_LOCAL_MACHINE, nt, "UBR");
    let build_num: u32 = build.parse().unwrap_or(0);
    let family = if build_num >= 22000 { "Windows 11" } else { "Windows 10" };
    let edition = product.replace("Windows 10", "").replace("Windows 11", "").trim().to_string();
    let name = if edition.is_empty() {
        family.to_string()
    } else {
        format!("{} {}", family, edition)
    };
    let build_full = if ubr > 0 {
        format!("{}.{}", build, ubr)
    } else {
        build.clone()
    };
    (name, display, build_full)
}

#[tauri::command]
pub fn system_brief() -> SystemBrief {
    let (os_name, os_version, os_build) = os_brief_parts();
    let mut sys = sysinfo::System::new_all();
    sys.refresh_all();
    let cpu = sys
        .cpus()
        .first()
        .map(|c| c.brand().trim().to_string())
        .unwrap_or_default();
    SystemBrief {
        os_name,
        os_version,
        os_build,
        arch: std::env::consts::ARCH.to_string(),
        hostname: std::env::var("COMPUTERNAME").unwrap_or_default(),
        username: std::env::var("USERNAME").unwrap_or_default(),
        cpu,
        cores: sys.cpus().len(),
        mem_total: sys.total_memory(),
        is_admin: is_admin(),
        uptime: sysinfo::System::uptime(),
    }
}

fn dotnet_framework_version(release: u32) -> String {
    if release == 0 {
        return String::new();
    }
    let v = if release >= 533320 {
        "4.8.1"
    } else if release >= 528040 {
        "4.8"
    } else if release >= 461808 {
        "4.7.2"
    } else if release >= 460798 {
        "4.7.1"
    } else if release >= 460000 {
        "4.7"
    } else if release >= 394802 {
        "4.6.2"
    } else if release >= 393295 {
        "4.6"
    } else if release >= 379893 {
        "4.5.2"
    } else if release >= 378675 {
        "4.5.1"
    } else {
        "4.5 以下"
    };
    format!("{} (Release {})", v, release)
}

fn vc_redist_versions() -> Vec<String> {
    let mut versions: Vec<String> = Vec::new();
    for (hive, base) in [
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
    ] {
        let root = RegKey::predef(hive);
        if let Ok(un) = root.open_subkey(base) {
            for sub in un.enum_keys().flatten() {
                if let Ok(k) = un.open_subkey(&sub) {
                    let name: String = k.get_value("DisplayName").unwrap_or_default();
                    if name.to_lowercase().contains("visual c++") {
                        let ver: String = k.get_value("DisplayVersion").unwrap_or_default();
                        if !ver.is_empty() && !versions.contains(&ver) {
                            versions.push(ver);
                        }
                    }
                }
            }
        }
    }
    versions.sort();
    versions.dedup();
    versions
}

#[tauri::command]
pub fn list_components() -> Vec<ComponentItem> {
    let mut items: Vec<ComponentItem> = Vec::new();

    // .NET Framework
    let release = reg_u32(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\NET Framework Setup\\NDP\\v4\\Full",
        "Release",
    );
    let dotnet_fw = dotnet_framework_version(release);
    items.push(ComponentItem {
        name: ".NET Framework".into(),
        version: dotnet_fw.clone(),
        detail: if dotnet_fw.is_empty() {
            "未检测到 .NET Framework 4.x，部分老工具需要它".into()
        } else {
            "WPF / WinForm / 旧版工业软件依赖".into()
        },
        status: if dotnet_fw.is_empty() { "missing".into() } else { "ok".into() },
        category: "运行时".into(),
    });

    // .NET SDK
    let sdks = run_shell("dotnet --list-sdks", Duration::from_secs(10)).unwrap_or_default();
    let sdk_list: Vec<String> = sdks
        .lines()
        .filter(|l| !l.trim().is_empty() && l.contains('['))
        .map(|l| l.trim().to_string())
        .collect();
    if sdk_list.is_empty() {
        items.push(ComponentItem {
            name: ".NET SDK".into(),
            version: String::new(),
            detail: "未安装或未加入 PATH（dotnet 命令不可用）".into(),
            status: "missing".into(),
            category: "运行时".into(),
        });
    } else {
        for line in sdk_list.iter().take(6) {
            let ver = line.split_whitespace().next().unwrap_or("").to_string();
            let loc = line
                .split('[')
                .nth(1)
                .map(|s| s.trim_end_matches(']').to_string())
                .unwrap_or_default();
            items.push(ComponentItem {
                name: format!(".NET SDK {}", ver),
                version: ver,
                detail: loc,
                status: "ok".into(),
                category: "运行时".into(),
            });
        }
    }

    // WebView2
    let wv2 = {
        let a = reg_str(
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
            "pv",
        );
        if a.is_empty() {
            reg_str(
                HKEY_CURRENT_USER,
                "Software\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
                "pv",
            )
        } else {
            a
        }
    };
    items.push(ComponentItem {
        name: "WebView2 运行时".into(),
        version: wv2.clone(),
        detail: if wv2.is_empty() {
            "Tauri / 新版桌面程序渲染依赖，缺失会导致白屏".into()
        } else {
            "Tauri 桌面程序渲染内核".into()
        },
        status: if wv2.is_empty() { "missing".into() } else { "ok".into() },
        category: "运行时".into(),
    });

    // VC++ 运行库
    let vc = vc_redist_versions();
    items.push(ComponentItem {
        name: "Visual C++ 运行库".into(),
        version: if vc.is_empty() { String::new() } else { vc.join(" / ") },
        detail: if vc.is_empty() {
            "未安装 VC++ 运行库，多数 C/C++ 编译产物无法启动".into()
        } else {
            format!("已安装 {} 个版本", vc.len())
        },
        status: if vc.is_empty() { "missing".into() } else { "ok".into() },
        category: "运行时".into(),
    });

    // Windows SDK
    let sdk_ver = reg_str(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Microsoft SDKs\\Windows\\v10.0",
        "ProductVersion",
    );
    let sdk_dir = reg_str(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Microsoft SDKs\\Windows\\v10.0",
        "InstallationFolder",
    );
    items.push(ComponentItem {
        name: "Windows SDK".into(),
        version: sdk_ver.clone(),
        detail: if sdk_ver.is_empty() {
            "未检测到 Windows 10/11 SDK".into()
        } else {
            sdk_dir
        },
        status: if sdk_ver.is_empty() { "missing".into() } else { "ok".into() },
        category: "开发组件".into(),
    });

    // WSL
    let wsl_out = run_capture("wsl.exe", &["--status"], Duration::from_secs(6)).unwrap_or_default();
    let wsl_ok = where_exe("wsl.exe").is_some() && !wsl_out.contains("未安装");
    let wsl_detail = if wsl_out.trim().is_empty() {
        "未检测到 WSL".to_string()
    } else {
        let line = wsl_out
            .lines()
            .map(|l| l.trim().trim_start_matches('\u{feff}'))
            .find(|l| l.contains("默认版本") || l.contains("Default Version"))
            .unwrap_or("已安装")
            .to_string();
        line
    };
    items.push(ComponentItem {
        name: "WSL".into(),
        version: if wsl_ok { "已安装".into() } else { String::new() },
        detail: wsl_detail,
        status: if wsl_ok { "ok".into() } else { "missing".into() },
        category: "开发组件".into(),
    });

    // 开发者模式
    let dev_mode = reg_u32(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AppModelUnlock",
        "AllowDevelopmentWithoutDevLicense",
    );
    items.push(ComponentItem {
        name: "开发者模式".into(),
        version: if dev_mode == 1 { "已开启".into() } else { "未开启".into() },
        detail: "开启后可侧载应用、使用部分调试能力".into(),
        status: if dev_mode == 1 { "ok".into() } else { "warn".into() },
        category: "开发组件".into(),
    });

    // 长路径支持
    let long_paths = reg_u32(
        HKEY_LOCAL_MACHINE,
        "SYSTEM\\CurrentControlSet\\Control\\FileSystem",
        "LongPathsEnabled",
    );
    items.push(ComponentItem {
        name: "长路径支持".into(),
        version: if long_paths == 1 { "已开启".into() } else { "未开启".into() },
        detail: "node_modules / Cargo 深层路径超过 260 字符时会报错".into(),
        status: if long_paths == 1 { "ok".into() } else { "warn".into() },
        category: "开发组件".into(),
    });

    // PowerShell：先找独立安装的 PowerShell 7（pwsh），找不到就只展示内置 Windows PowerShell。
    // 之前直接 `cmd /c pwsh -v` 且不判断成功与否：未安装 pwsh 时 cmd 的中文报错被当成版本号，
    // 再叠加 GBK 输出按 UTF-8 解码，就显示成了一排乱码。
    let pwsh_ver = where_exe("pwsh")
        .and_then(|exe| {
            run_capture(
                &exe,
                &[
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "$PSVersionTable.PSVersion.ToString()",
                ],
                Duration::from_secs(8),
            )
            .ok()
        })
        .map(|out| {
            out.lines()
                .map(|l| l.trim())
                .find(|l| !l.is_empty())
                .unwrap_or("")
                .to_string()
        })
        .filter(|v| {
            !v.is_empty()
                && v.chars().next().map_or(false, |c| c.is_ascii_digit())
                && v.chars().all(|c| c.is_ascii_digit() || c == '.')
        });
    let ps51 = reg_str(HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\PowerShell\\3\\PowerShellEngine", "PowerShellVersion");
    let (ps_ver, ps_detail, ps_status) = match pwsh_ver {
        Some(v) => (
            if ps51.trim().is_empty() {
                format!("PowerShell {}", v)
            } else {
                format!("PowerShell {} (内置 {})", v, ps51.trim())
            },
            "脚本与自动化执行环境（已安装 PowerShell 7）".to_string(),
            "ok",
        ),
        None => (
            if ps51.trim().is_empty() {
                "Windows PowerShell".to_string()
            } else {
                ps51.trim().to_string()
            },
            "脚本与自动化执行环境（仅内置 Windows PowerShell，未检测到 PowerShell 7）".to_string(),
            "warn",
        ),
    };
    items.push(ComponentItem {
        name: "PowerShell".into(),
        version: ps_ver,
        detail: ps_detail,
        status: ps_status.into(),
        category: "开发组件".into(),
    });

    // 终端
    let wt = env_path("LOCALAPPDATA").join("Microsoft\\WindowsApps\\wt.exe");
    items.push(ComponentItem {
        name: "Windows Terminal".into(),
        version: if wt.exists() { "已安装".into() } else { String::new() },
        detail: "多标签终端，替代传统控制台".into(),
        status: if wt.exists() { "ok".into() } else { "missing".into() },
        category: "开发组件".into(),
    });

    items.sort_by(|a, b| a.category.cmp(&b.category).then_with(|| a.name.cmp(&b.name)));
    items
}

#[tauri::command]
pub fn set_long_paths(enabled: bool) -> Result<String, String> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let key = hklm
        .open_subkey_with_flags("SYSTEM\\CurrentControlSet\\Control\\FileSystem", KEY_READ | KEY_WRITE)
        .map_err(|_| "需要以管理员身份运行才能修改长路径设置".to_string())?;
    key.set_value("LongPathsEnabled", &if enabled { 1u32 } else { 0u32 })
        .map_err(|e| format!("写入失败：{}", e))?;
    Ok(if enabled {
        "已开启长路径支持，重启后完全生效".into()
    } else {
        "已关闭长路径支持".into()
    })
}

#[tauri::command]
pub fn set_developer_mode(enabled: bool) -> Result<String, String> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let key = hklm
        .open_subkey_with_flags(
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AppModelUnlock",
            KEY_READ | KEY_WRITE,
        )
        .map_err(|_| "需要以管理员身份运行才能切换开发者模式".to_string())?;
    key.set_value("AllowDevelopmentWithoutDevLicense", &if enabled { 1u32 } else { 0u32 })
        .map_err(|e| format!("写入失败：{}", e))?;
    Ok(if enabled { "开发者模式已开启".into() } else { "开发者模式已关闭".into() })
}

#[tauri::command]
pub fn open_windows_features() -> Result<(), String> {
    // 独立启动系统对话框，不进 capture_command 的 Job，避免子进程树随命令返回被回收
    shell_open("optionalfeatures.exe")
}

#[tauri::command]
pub fn open_installed_updates() -> Result<(), String> {
    shell_open("ms-settings:windowsupdate-history")
}
