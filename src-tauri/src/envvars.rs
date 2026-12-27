use crate::util::{broadcast_env_change, expand_env, is_admin, shell_open_params};
use serde::Serialize;
use winreg::enums::*;
use winreg::{RegKey, RegValue};

const USER_ENV_KEY: &str = "Environment";
const SYS_ENV_KEY: &str = "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment";

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PathEntry {
    pub raw: String,
    pub expanded: String,
    pub exists: bool,
    pub duplicate: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EnvVar {
    pub name: String,
    pub value: String,
    pub value_type: String,
    pub scope: String,
    pub path_entries: Vec<PathEntry>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvSnapshot {
    pub user: Vec<EnvVar>,
    pub system: Vec<EnvVar>,
    pub is_admin: bool,
}

fn utf16_decimal(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

fn to_utf16_bytes(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(|u| u.to_le_bytes())
        .collect()
}

fn decode_value(rv: &RegValue) -> (String, String) {
    match rv.vtype {
        RegType::REG_SZ => (utf16_decimal(&rv.bytes), "字符串".into()),
        RegType::REG_EXPAND_SZ => (utf16_decimal(&rv.bytes), "可扩展字符串".into()),
        RegType::REG_DWORD => {
            let v = if rv.bytes.len() >= 4 {
                u32::from_le_bytes([rv.bytes[0], rv.bytes[1], rv.bytes[2], rv.bytes[3]])
            } else {
                0
            };
            (v.to_string(), "DWORD".into())
        }
        RegType::REG_MULTI_SZ => {
            let s = utf16_decimal(&rv.bytes).replace('\u{0}', "\n");
            (s, "多字符串".into())
        }
        RegType::REG_QWORD => {
            let mut b = [0u8; 8];
            for (i, byte) in rv.bytes.iter().take(8).enumerate() {
                b[i] = *byte;
            }
            (u64::from_le_bytes(b).to_string(), "QWORD".into())
        }
        _ => (format!("<{} 字节二进制>", rv.bytes.len()), "二进制".into()),
    }
}

fn build_path_entries(raw: &str) -> Vec<PathEntry> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for part in raw.split(';') {
        let item = part.trim();
        if item.is_empty() {
            continue;
        }
        let expanded = expand_env(item);
        let norm = expanded.trim_end_matches('\\').to_lowercase();
        let duplicate = seen.contains(&norm);
        if !duplicate {
            seen.push(norm);
        }
        out.push(PathEntry {
            raw: item.to_string(),
            exists: std::path::Path::new(&expanded).exists(),
            expanded,
            duplicate,
        });
    }
    out
}

fn read_scope(hive: isize, path: &str, scope: &str) -> Vec<EnvVar> {
    let root = RegKey::predef(hive);
    let key = match root.open_subkey_with_flags(path, KEY_READ) {
        Ok(k) => k,
        Err(_) => return Vec::new(),
    };
    let mut list = Vec::new();
    for (name, rv) in key.enum_values().flatten() {
        let (value, value_type) = decode_value(&rv);
        let path_entries = if name.eq_ignore_ascii_case("Path") {
            build_path_entries(&value)
        } else {
            Vec::new()
        };
        list.push(EnvVar {
            name,
            value,
            value_type,
            scope: scope.to_string(),
            path_entries,
        });
    }
    list.sort_by(|a, b| {
        b.name
            .eq_ignore_ascii_case("Path")
            .cmp(&a.name.eq_ignore_ascii_case("Path"))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    list
}

#[tauri::command]
pub fn list_env_vars() -> EnvSnapshot {
    EnvSnapshot {
        user: read_scope(HKEY_CURRENT_USER, USER_ENV_KEY, "user"),
        system: read_scope(HKEY_LOCAL_MACHINE, SYS_ENV_KEY, "system"),
        is_admin: is_admin(),
    }
}

fn write_value(hive: isize, key_path: &str, name: &str, value: Option<&str>) -> Result<(), String> {
    let root = RegKey::predef(hive);
    let key = root
        .open_subkey_with_flags(key_path, KEY_READ | KEY_WRITE)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => {
                "权限不足：修改系统级变量需要以管理员身份运行本程序".to_string()
            }
            _ => format!("打开注册表失败：{}", e),
        })?;

    match value {
        None => {
            let _ = key.delete_value(name);
        }
        Some(v) => {
            let rv = RegValue {
                bytes: to_utf16_bytes(v),
                vtype: RegType::REG_EXPAND_SZ,
            };
            key.set_raw_value(name, &rv)
                .map_err(|e| format!("写入失败：{}", e))?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn set_env_var(scope: String, name: String, value: String) -> Result<String, String> {
    if !crate::guard::is_safe_var_name(&name) {
        return Err("变量名包含非法字符".into());
    }
    let (hive, key) = if scope == "system" {
        (HKEY_LOCAL_MACHINE, SYS_ENV_KEY)
    } else {
        (HKEY_CURRENT_USER, USER_ENV_KEY)
    };
    let trimmed = value.trim_end();
    if trimmed.is_empty() {
        write_value(hive, key, name.trim(), None)?;
        broadcast_env_change();
        return Ok(format!("已删除变量 {}", name.trim()));
    }
    write_value(hive, key, name.trim(), Some(trimmed))?;
    broadcast_env_change();
    Ok(format!("已保存变量 {}", name.trim()))
}

#[tauri::command]
pub fn set_path_entries(scope: String, entries: Vec<String>) -> Result<String, String> {
    let (hive, key) = if scope == "system" {
        (HKEY_LOCAL_MACHINE, SYS_ENV_KEY)
    } else {
        (HKEY_CURRENT_USER, USER_ENV_KEY)
    };
    let mut seen: Vec<String> = Vec::new();
    let mut cleaned: Vec<String> = Vec::new();
    for raw in entries {
        let item = raw.trim().to_string();
        if item.is_empty() {
            continue;
        }
        if !crate::guard::is_safe_path_entry(&item) {
            return Err("PATH 条目包含通配符或 .. 穿越".into());
        }
        let norm = expand_env(&item).trim_end_matches('\\').to_lowercase();
        if seen.contains(&norm) {
            continue;
        }
        seen.push(norm);
        cleaned.push(item);
    }
    if cleaned.is_empty() {
        return Err("PATH 不能为空，已拒绝写入".into());
    }
    let joined = cleaned.join(";");
    write_value(hive, key, "Path", Some(&joined))?;
    broadcast_env_change();
    Ok(format!("PATH 已更新，共 {} 条", cleaned.len()))
}

#[tauri::command]
pub fn open_env_editor() -> Result<(), String> {
    // 独立启动环境变量对话框，不经过 capture_command，避免被 Job 一并回收
    shell_open_params("rundll32.exe", "sysdm.cpl,EditEnvironmentVariables")
}
