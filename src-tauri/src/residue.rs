use crate::util::{dir_size, env_path, home_dir, recycle_paths, shell_open};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::State;
use winreg::enums::*;
use winreg::RegKey;

/// 最近一次扫描命中的可删除路径（规范化后的小写串）。delete_residue 只接受这里面的条目，
/// 防止前端（或被篡改的前端）传入任意路径。
#[derive(Default)]
pub struct ResidueState(pub Mutex<HashSet<String>>);

fn path_key(raw: &str) -> Option<String> {
    crate::guard::normalize_path(raw).ok().map(|p| {
        p.to_string_lossy()
            .to_lowercase()
            .trim_end_matches('\\')
            .to_string()
    })
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ResidueItem {
    pub path: String,
    pub kind: String, // folder | file | registry
    pub size: u64,
    pub detail: String,
}

fn root_dirs() -> Vec<(PathBuf, String)> {
    let mut list: Vec<(PathBuf, String)> = Vec::new();
    let push = |list: &mut Vec<(PathBuf, String)>, p: PathBuf, label: &str| {
        if p.exists() {
            list.push((p, label.to_string()));
        }
    };
    push(&mut list, env_path("APPDATA"), "%APPDATA%");
    push(&mut list, env_path("LOCALAPPDATA"), "%LOCALAPPDATA%");
    push(&mut list, env_path("LOCALAPPDATA").join("Programs"), "%LOCALAPPDATA%\\Programs");
    push(&mut list, env_path("PROGRAMDATA"), "%PROGRAMDATA%");
    push(&mut list, env_path("ProgramFiles"), "%ProgramFiles%");
    push(&mut list, env_path("ProgramFiles(x86)"), "%ProgramFiles(x86)%");
    push(&mut list, home_dir(), "%USERPROFILE%");
    list
}

fn matches(name: &str, keyword: &str) -> bool {
    let n = name.to_lowercase();
    keyword
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|k| !k.is_empty())
        .any(|k| n.contains(&k.to_lowercase()))
}

fn scan_registry(keyword: &str, out: &mut Vec<ResidueItem>) {
    let targets = [
        ("HKCU", HKEY_CURRENT_USER, "Software"),
        ("HKLM", HKEY_LOCAL_MACHINE, "SOFTWARE"),
        ("HKLM", HKEY_LOCAL_MACHINE, "SOFTWARE\\WOW6432Node"),
    ];
    for (hive_name, hive, path) in targets {
        let root = RegKey::predef(hive);
        let key = match root.open_subkey(path) {
            Ok(k) => k,
            Err(_) => continue,
        };
        for sub in key.enum_keys().flatten() {
            if matches(&sub, keyword) {
                out.push(ResidueItem {
                    path: format!("{}\\{}\\{}", hive_name, path, sub),
                    kind: "registry".into(),
                    size: 0,
                    detail: "注册表残留项（需人工确认后清理）".into(),
                });
            }
        }
    }
}

#[tauri::command]
pub fn scan_residue(
    keyword: String,
    state: State<'_, ResidueState>,
) -> Result<Vec<ResidueItem>, String> {
    let kw = keyword.trim().to_string();
    if kw.chars().count() < 2 {
        return Err("请至少输入 2 个字符的软件名关键词".into());
    }
    let mut out: Vec<ResidueItem> = Vec::new();

    for (root, label) in root_dirs() {
        let entries = match std::fs::read_dir(&root) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if matches(&name, &kw) {
                out.push(ResidueItem {
                    path: entry.path().to_string_lossy().to_string(),
                    kind: if is_dir { "folder" } else { "file" }.into(),
                    size: 0,
                    detail: if is_dir {
                        format!("目录 · 位于 {}", label)
                    } else {
                        format!("文件 · 位于 {}", label)
                    },
                });
                continue;
            }
            if !is_dir {
                continue;
            }
            // 第二层：多数残留目录形如 Vendor\Product
            if let Ok(children) = std::fs::read_dir(entry.path()) {
                for child in children.flatten() {
                    let cname = child.file_name().to_string_lossy().to_string();
                    let c_is_dir = child.file_type().map(|t| t.is_dir()).unwrap_or(false);
                    if matches(&cname, &kw) {
                        out.push(ResidueItem {
                            path: child.path().to_string_lossy().to_string(),
                            kind: if c_is_dir { "folder" } else { "file" }.into(),
                            size: 0,
                            detail: format!("目录 · 位于 {} 内", label),
                        });
                    }
                }
            }
            if out.len() > 400 {
                break;
            }
        }
        if out.len() > 400 {
            break;
        }
    }

    scan_registry(&kw, &mut out);

    // 并发统计前 24 个目录的体积，避免长时间阻塞
    let folders: Vec<usize> = out
        .iter()
        .enumerate()
        .filter(|(_, i)| i.kind == "folder")
        .map(|(idx, _)| idx)
        .take(24)
        .collect();
    let mut handles = Vec::new();
    for idx in folders {
        let p = out[idx].path.clone();
        handles.push((idx, std::thread::spawn(move || dir_size(Path::new(&p)))));
    }
    for (idx, h) in handles {
        if let Ok(size) = h.join() {
            out[idx].size = size;
        }
    }

    out.sort_by(|a, b| b.size.cmp(&a.size));

    // 记录本次扫描的可删除目标，供 delete_residue 做白名单校验
    {
        let mut allowed = state.0.lock().map_err(|_| "残留状态锁定失败".to_string())?;
        allowed.clear();
        for item in out.iter().filter(|i| i.kind != "registry") {
            if let Some(k) = path_key(&item.path) {
                allowed.insert(k);
            }
        }
    }

    Ok(out)
}

#[cfg_attr(feature = "maintenance", tauri::command)]
#[allow(dead_code)]
pub fn delete_residue(
    paths: Vec<String>,
    state: State<'_, ResidueState>,
) -> Result<String, String> {
    let fs_paths: Vec<String> = paths
        .into_iter()
        .filter(|p| !p.starts_with("HKLM") && !p.starts_with("HKCU"))
        .collect();
    if fs_paths.is_empty() {
        return Err("注册表项不支持自动删除，请用命令 reg delete 手动处理".into());
    }
    {
        // 只允许删除本次扫描结果中的路径；任何不在白名单里的条目整批拒绝
        let allowed = state.0.lock().map_err(|_| "残留状态锁定失败".to_string())?;
        for p in &fs_paths {
            let key = path_key(p).ok_or_else(|| format!("无法解析路径：{}", p))?;
            if !allowed.contains(&key) {
                return Err("只能删除本次扫描结果中的条目，请重新扫描后再试".into());
            }
        }
    }
    let n = recycle_paths(&fs_paths)?;
    Ok(format!("已把 {} 个条目移入回收站，可从回收站还原", n))
}

#[tauri::command]
pub fn registry_path_hint(path: String) -> String {
    let parts: Vec<&str> = path.splitn(3, '\\').collect();
    match parts.as_slice() {
        ["HKCU", rest @ ..] => format!("HKEY_CURRENT_USER\\{}", rest.join("\\")),
        ["HKLM", rest @ ..] => format!("HKEY_LOCAL_MACHINE\\{}", rest.join("\\")),
        _ => path,
    }
}

/// 在资源管理器中打开残留条目所在路径（保留原命令名 open_storage_path）
#[tauri::command]
pub fn open_storage_path(path: String) -> Result<(), String> {
    let p = crate::util::expand_env(&path);
    if !Path::new(&p).exists() {
        return Err("路径不存在".into());
    }
    shell_open(&p)
}
