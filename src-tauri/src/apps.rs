use crate::util::{dir_size, shell_open};
use serde::Serialize;
use std::path::Path;
use winreg::enums::*;
use winreg::RegKey;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub install_location: String,
    pub uninstall_string: String,
    pub quiet_uninstall: String,
    pub size_kb: u64,
    pub install_date: String,
    pub hive: String,
    pub key: String,
}

fn s(key: &RegKey, name: &str) -> String {
    key.get_value::<String, _>(name).unwrap_or_default().trim().to_string()
}

fn collect(hive_name: &str, hive: isize, path: &str, out: &mut Vec<AppInfo>) {
    let root = RegKey::predef(hive);
    let uninstall = match root.open_subkey(path) {
        Ok(k) => k,
        Err(_) => return,
    };
    for sub in uninstall.enum_keys().flatten() {
        let key = match uninstall.open_subkey(&sub) {
            Ok(k) => k,
            Err(_) => continue,
        };
        let name = s(&key, "DisplayName");
        if name.is_empty() {
            continue;
        }
        let system_component: u32 = key.get_value("SystemComponent").unwrap_or(0);
        if system_component == 1 {
            continue;
        }
        let release_type = s(&key, "ReleaseType");
        if release_type.eq_ignore_ascii_case("Update")
            || release_type.eq_ignore_ascii_case("Security Update")
            || release_type.eq_ignore_ascii_case("Hotfix")
        {
            continue;
        }
        if key.get_value::<String, _>("ParentKeyName").is_ok() {
            continue;
        }
        let uninstall_string = s(&key, "UninstallString");
        let quiet = s(&key, "QuietUninstallString");
        if uninstall_string.is_empty() && quiet.is_empty() {
            continue;
        }
        if name.starts_with("KB") && name.len() < 12 && uninstall_string.is_empty() {
            continue;
        }
        let size_kb: u32 = key.get_value("EstimatedSize").unwrap_or(0);
        out.push(AppInfo {
            name,
            version: s(&key, "DisplayVersion"),
            publisher: s(&key, "Publisher"),
            install_location: s(&key, "InstallLocation").trim_matches('"').to_string(),
            uninstall_string,
            quiet_uninstall: quiet,
            size_kb: size_kb as u64,
            install_date: s(&key, "InstallDate"),
            hive: hive_name.to_string(),
            key: sub,
        });
    }
}

#[tauri::command]
pub fn list_installed_apps() -> Vec<AppInfo> {
    let mut out = Vec::new();
    let bases = [
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
    ];
    for base in bases {
        collect("本机", HKEY_LOCAL_MACHINE, base, &mut out);
        collect("当前用户", HKEY_CURRENT_USER, base, &mut out);
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name) && a.version == b.version);
    out
}

#[cfg_attr(feature = "maintenance", tauri::command)]
#[allow(dead_code)]
pub fn run_uninstall(name: String, uninstall_string: String, quiet: bool) -> Result<String, String> {
    if uninstall_string.trim().is_empty() {
        return Err(format!("{} 没有可用的卸载命令，请到「应用和功能」中处理", name));
    }
    let cmdline = uninstall_string.trim().to_string();
    let mut cmd = std::process::Command::new("cmd.exe");
    cmd.args(["/C", &cmdline]);
    cmd.spawn()
        .map_err(|e| format!("启动卸载程序失败：{}", e))?;
    Ok(if quiet {
        format!("已启动 {} 的静默卸载，完成后可在列表中刷新确认", name)
    } else {
        format!("已启动 {} 的卸载程序，请在弹出的窗口中按提示完成", name)
    })
}

#[tauri::command]
pub fn app_dir_size(path: String) -> u64 {
    let p = Path::new(&path);
    if p.exists() {
        dir_size(p)
    } else {
        0
    }
}

#[tauri::command]
pub fn open_app_location(path: String) -> Result<(), String> {
    let p = crate::util::expand_env(&path);
    if p.trim().is_empty() {
        return Err("该应用未登记安装目录".into());
    }
    if !Path::new(&p).exists() {
        return Err(format!("目录不存在：{}", p));
    }
    shell_open(&p)
}
