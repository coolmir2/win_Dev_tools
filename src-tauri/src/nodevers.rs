//! Node.js 多版本：扫描本机所有 Node 安装（系统安装、nvm-windows、fnm、Volta、DevToolbox 自带目录），
//! 支持切换当前用户 PATH 指向的版本，以及从 npmmirror 镜像下载安装指定的 x64 版本。

use crate::util::{broadcast_env_change, expand_env, is_admin, run_capture, where_exe};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;
use winreg::enums::*;
use winreg::{RegKey, RegValue};

const USER_ENV_KEY: &str = "Environment";
const SYS_ENV_KEY: &str = "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment";

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct NodeItem {
    pub path: String,
    pub version: String,
    pub source: String,
    pub is_on_path: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct NodeReport {
    pub nodes: Vec<NodeItem>,
    pub where_node: String,
    /// 系统 PATH 中所有包含 node.exe 的目录（会先于用户 PATH 命中；切换时通常需要一并清理）
    pub system_conflicts: Vec<String>,
    pub is_admin: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RemoteNodeVersion {
    pub version: String,
    pub lts: String,
    pub date: String,
}

fn norm(p: &str) -> String {
    let raw = p.trim().trim_matches('"').replace('/', "\\");
    let s = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    s.trim_end_matches(['\\', '/']).to_lowercase()
}

fn decode_utf16(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units).trim_end_matches('\0').to_string()
}

fn encode_utf16(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(|u| u.to_le_bytes())
        .collect()
}

fn read_reg_path(hive: isize, key_path: &str) -> String {
    let root = RegKey::predef(hive);
    match root.open_subkey_with_flags(key_path, KEY_READ) {
        Ok(key) => match key.get_raw_value("Path") {
            Ok(rv) => decode_utf16(&rv.bytes),
            Err(_) => String::new(),
        },
        Err(_) => String::new(),
    }
}

fn ver_key(s: &str) -> Vec<u32> {
    s.trim_start_matches(['v', 'V'])
        .split('.')
        .map(|p| {
            p.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse::<u32>()
                .unwrap_or(0)
        })
        .collect()
}

fn classify(path: &Path) -> &'static str {
    let l = norm(&path.to_string_lossy());
    if l.contains("\\devtoolbox\\tools\\node-versions\\") {
        "DevToolbox"
    } else if l.contains("\\node-versions\\") {
        "fnm"
    } else if l.contains("\\volta\\") {
        "Volta"
    } else if l.contains("\\nvm\\") || l.contains("\\nvm-windows\\") {
        "nvm-windows"
    } else {
        "本机安装"
    }
}

fn canonical_dir(dir: &Path) -> Option<PathBuf> {
    if !dir.join("node.exe").is_file() {
        return None;
    }
    let real = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let s = real.to_string_lossy();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s).to_string();
    Some(PathBuf::from(stripped))
}

fn add_node_dir(map: &mut BTreeMap<String, (PathBuf, &'static str)>, dir: &Path, source: &'static str) {
    let Some(real) = canonical_dir(dir) else { return };
    let key = norm(&real.to_string_lossy());
    if key.is_empty() {
        return;
    }
    map.entry(key).or_insert((real, source));
}

fn add_children(map: &mut BTreeMap<String, (PathBuf, &'static str)>, parent: &Path, source: &'static str) {
    let Ok(rd) = std::fs::read_dir(parent) else { return };
    for e in rd.flatten() {
        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            add_node_dir(map, &e.path(), source);
        }
    }
}

/// 扫描本机所有 Node 安装目录（只读）
fn collect_nodes() -> BTreeMap<String, (PathBuf, &'static str)> {
    let mut map: BTreeMap<String, (PathBuf, &'static str)> = BTreeMap::new();
    let appdata = std::env::var("APPDATA").map(PathBuf::from).ok();
    let local = std::env::var("LOCALAPPDATA").map(PathBuf::from).ok();
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());

    // 1) nvm-windows：%NVM_HOME%\v22.14.0\node.exe 或 %APPDATA%\nvm\v22.14.0
    let mut nvm_roots: Vec<PathBuf> = Vec::new();
    if let Ok(v) = std::env::var("NVM_HOME") {
        if !v.trim().is_empty() {
            nvm_roots.push(PathBuf::from(expand_env(&v)));
        }
    }
    if let Some(a) = &appdata {
        nvm_roots.push(a.join("nvm"));
    }
    for root in nvm_roots {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('v') || name.starts_with('V') {
                add_node_dir(&mut map, &e.path(), "nvm-windows");
            }
        }
    }

    // 2) fnm：%FNM_DIR%\node-versions\v22.14.0\installation\node.exe
    let mut fnm_roots: Vec<PathBuf> = Vec::new();
    if let Ok(v) = std::env::var("FNM_DIR") {
        if !v.trim().is_empty() {
            fnm_roots.push(PathBuf::from(expand_env(&v)));
        }
    }
    if let Some(a) = &appdata {
        fnm_roots.push(a.join("fnm"));
    }
    if let Some(l) = &local {
        fnm_roots.push(l.join("fnm"));
    }
    for root in fnm_roots {
        let versions_dir = root.join("node-versions");
        let Ok(rd) = std::fs::read_dir(&versions_dir) else { continue };
        for e in rd.flatten() {
            add_node_dir(&mut map, &e.path().join("installation"), "fnm");
        }
    }

    // 3) Volta：%VOLTA_HOME%\tools\image\node\22.14.0\node.exe
    let mut volta_roots: Vec<PathBuf> = Vec::new();
    if let Ok(v) = std::env::var("VOLTA_HOME") {
        if !v.trim().is_empty() {
            volta_roots.push(PathBuf::from(expand_env(&v)));
        }
    }
    if let Some(l) = &local {
        volta_roots.push(l.join("Volta"));
    }
    for root in volta_roots {
        add_children(&mut map, &root.join("tools").join("image").join("node"), "Volta");
    }

    // 4) DevToolbox 自己下载安装的版本：%LOCALAPPDATA%\DevToolbox\tools\node-versions\vX
    let dir = crate::toolinstall::tools_root().join("node-versions");
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if e.path().join("node.exe").is_file() {
                add_node_dir(&mut map, &e.path(), "DevToolbox");
            }
        }
    }

    // 5) where node 当前命中的版本（可能经由 nvm 的符号链接，canonical 后会落到真实版本目录）
    if let Ok(out) = run_capture("where.exe", &["node"], Duration::from_secs(6)) {
        for line in out.lines() {
            let p = Path::new(line.trim().trim_start_matches('\u{feff}'));
            if p.file_name().map(|s| s.eq_ignore_ascii_case("node.exe")).unwrap_or(false) {
                if let Some(dir) = p.parent() {
                    let label = classify(dir);
                    add_node_dir(&mut map, dir, label);
                }
            }
        }
    }

    // 6) 常见安装目录（含各盘符的 Program Files\nodejs 与 D:\nodejs 之类）
    let direct = [
        PathBuf::from(&pf).join("nodejs"),
        PathBuf::from(&pf86).join("nodejs"),
    ];
    for d in &direct {
        add_node_dir(&mut map, d, "本机安装");
    }
    if let Some(l) = &local {
        add_node_dir(&mut map, &l.join("Programs").join("nodejs"), "本机安装");
    }
    for d in b'C'..=b'H' {
        let root = PathBuf::from(format!("{}:\\", d as char));
        for rel in ["Program Files\\nodejs", "Program Files (x86)\\nodejs", "nodejs"] {
            add_node_dir(&mut map, &root.join(rel), "本机安装");
        }
        // 盘符一级目录里名字带 node 且包含 node.exe 的（如 D:\node-v22.14.0-win-x64）
        if let Ok(rd) = std::fs::read_dir(&root) {
            for e in rd.flatten() {
                if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    continue;
                }
                let name = e.file_name().to_string_lossy().to_lowercase();
                if !name.contains("node") {
                    continue;
                }
                let p = e.path();
                add_node_dir(&mut map, &p, "本机安装");
                add_node_dir(&mut map, &p.join("nodejs"), "本机安装");
            }
        }
    }
    map
}

fn node_version(dir: &Path) -> String {
    let exe = dir.join("node.exe");
    if let Ok(out) = run_capture(&exe.to_string_lossy(), &["-v"], Duration::from_secs(6)) {
        for line in out.lines() {
            let t = line.trim().trim_start_matches('\u{feff}');
            if let Some(v) = t.strip_prefix('v').or_else(|| t.strip_prefix('V')) {
                if v.chars().next().map_or(false, |c| c.is_ascii_digit()) {
                    return v.to_string();
                }
            }
        }
    }
    // 兜底：从目录名里提取版本号
    let name = dir.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mut best = String::new();
    for part in name.split(['v', 'V', '-', '_']) {
        if part.chars().next().map_or(false, |c| c.is_ascii_digit())
            && part.contains('.')
            && part.chars().all(|c| c.is_ascii_digit() || c == '.')
        {
            best = part.to_string();
            break;
        }
    }
    best
}

fn system_node_entries() -> Vec<String> {
    let raw = read_reg_path(HKEY_LOCAL_MACHINE, SYS_ENV_KEY);
    let mut out = Vec::new();
    for part in raw.split(';') {
        let t = part.trim();
        if t.is_empty() {
            continue;
        }
        let expanded = expand_env(t);
        if Path::new(&expanded).join("node.exe").is_file() {
            out.push(expanded.trim_end_matches(['\\', '/']).to_string());
        }
    }
    out
}

#[tauri::command]
pub fn list_nodes() -> NodeReport {
    let where_node = where_exe("node").unwrap_or_default();
    let where_parent = Path::new(&where_node)
        .parent()
        .and_then(|p| canonical_dir(p))
        .map(|p| norm(&p.to_string_lossy()))
        .unwrap_or_default();

    let mut nodes: Vec<NodeItem> = collect_nodes()
        .into_values()
        .map(|(dir, source)| {
            let path_str = dir.to_string_lossy().to_string();
            NodeItem {
                version: node_version(&dir),
                is_on_path: !where_parent.is_empty() && norm(&path_str) == where_parent,
                path: path_str,
                source: source.to_string(),
            }
        })
        .collect();
    nodes.sort_by(|a, b| {
        ver_key(&b.version)
            .cmp(&ver_key(&a.version))
            .then_with(|| a.path.cmp(&b.path))
    });

    NodeReport {
        nodes,
        where_node,
        system_conflicts: system_node_entries(),
        is_admin: is_admin(),
    }
}

// ==================== 切换 ====================

fn all_node_dirs() -> HashSet<String> {
    collect_nodes().into_keys().collect()
}

/// 重写用户 PATH：去掉所有已识别 Node 目录（含 %NVM_SYMLINK%），把所选版本目录放到最前面
fn rewrite_user_path(raw: &str, node_dirs: &HashSet<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for part in raw.split(';') {
        let t = part.trim();
        if t.is_empty() {
            continue;
        }
        let upper = t.to_ascii_uppercase();
        // nvm-windows 的 PATH 条目：变量未定义时 expand_env 不会展开，这里按名称直接识别
        if upper.contains("%NVM_HOME%") || upper.contains("%NVM_SYMLINK%") {
            continue;
        }
        let expanded = expand_env(t);
        if node_dirs.contains(&norm(&expanded)) {
            continue;
        }
        kept.push(t.to_string());
    }
    kept
}

fn rewrite_user_path_with_selected(raw: &str, node_dirs: &HashSet<String>, selected: &Path) -> String {
    let kept = rewrite_user_path(raw, node_dirs);
    let sel = selected.to_string_lossy().trim_end_matches(['\\', '/']).to_string();
    if kept.is_empty() {
        sel
    } else {
        format!("{};{}", sel, kept.join(";"))
    }
}

#[tauri::command]
pub fn switch_node(path: String, fix_system_path: bool) -> Result<String, String> {
    let raw = PathBuf::from(
        path.trim()
            .trim_matches('"')
            .trim_end_matches(['\\', '/']),
    );
    let selected = match canonical_dir(&raw) {
        Some(p) => p,
        None => return Err("所选目录不是有效的 Node 安装（缺少 node.exe）".into()),
    };
    let map = collect_nodes();
    if !map.contains_key(&norm(&selected.to_string_lossy())) {
        return Err("所选 Node 不在本机扫描结果中，请重新扫描后选择".into());
    }
    let selected_norm = norm(&selected.to_string_lossy());

    // 1) 系统 PATH 中会抢先命中的其它 node.exe 目录
    let conflicts: Vec<String> = system_node_entries()
        .into_iter()
        .filter(|e| norm(e) != selected_norm)
        .collect();

    // 2) 需要时清理系统 PATH（先做，失败则整体放弃，不留半截状态）
    let mut cleaned: Vec<String> = Vec::new();
    if fix_system_path && !conflicts.is_empty() {
        let targets: HashSet<String> = conflicts.iter().map(|c| norm(c)).collect();
        if is_admin() {
            let root = RegKey::predef(HKEY_LOCAL_MACHINE);
            let key = root
                .open_subkey_with_flags(SYS_ENV_KEY, KEY_READ | KEY_WRITE)
                .map_err(|e| format!("打开系统 PATH 失败：{}", e))?;
            let rv = key
                .get_raw_value("Path")
                .map_err(|e| format!("读取系统 PATH 失败：{}", e))?;
            let vtype = rv.vtype;
            let (kept, removed) = crate::jdks::filter_system_path(&decode_utf16(&rv.bytes), &targets);
            if !removed.is_empty() {
                let rv2 = RegValue {
                    bytes: encode_utf16(&kept),
                    vtype,
                };
                key.set_raw_value("Path", &rv2)
                    .map_err(|e| format!("写入系统 PATH 失败：{}", e))?;
            }
            cleaned = removed;
        } else {
            cleaned = crate::jdks::elevate_remove_system_entries(&conflicts)?;
        }
    }

    // 3) 写用户 PATH
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let env = hkcu
        .open_subkey_with_flags(USER_ENV_KEY, KEY_READ | KEY_WRITE)
        .map_err(|e| format!("无法打开用户环境变量：{}", e))?;
    let raw_path = match env.get_raw_value("Path") {
        Ok(rv) => decode_utf16(&rv.bytes),
        Err(_) => String::new(),
    };
    let node_dirs = all_node_dirs();
    let new_path = rewrite_user_path_with_selected(&raw_path, &node_dirs, &selected);
    let rv = RegValue {
        bytes: encode_utf16(&new_path),
        vtype: RegType::REG_EXPAND_SZ,
    };
    env.set_raw_value("Path", &rv)
        .map_err(|e| format!("写入用户 PATH 失败：{}", e))?;

    // 4) 刷新本进程 PATH，让工具扫描立即生效
    crate::toolinstall::refresh_process_path();
    broadcast_env_change();

    let version = node_version(&selected);
    let mut msg = format!(
        "已切换到 Node.js {}：用户 PATH 已更新，新开终端后 node / npm 都会使用该版本",
        if version.is_empty() { selected.to_string_lossy().to_string() } else { version }
    );
    if !cleaned.is_empty() {
        msg.push_str(&format!("；已清理系统 PATH 冲突项：{}", cleaned.join("、")));
    } else if !conflicts.is_empty() {
        msg.push_str(&format!(
            "；注意：系统 PATH 中的 {} 优先级更高，新终端里的 node 命令仍会指向它，如需切换请重新切换并勾选“清理系统 PATH 冲突项”",
            conflicts.join("、")
        ));
    }
    Ok(msg)
}

// ==================== 在线版本列表与下载 ====================

#[tauri::command]
pub fn list_remote_node_versions() -> Result<Vec<RemoteNodeVersion>, String> {
    let txt = crate::toolinstall::curl_text(
        "https://registry.npmmirror.com/-/binary/node/index.json",
        25,
    )?;
    let arr: serde_json::Value =
        serde_json::from_str(&txt).map_err(|e| format!("解析 Node 版本索引失败：{}", e))?;
    let rows = arr
        .as_array()
        .ok_or_else(|| "Node 版本索引格式异常".to_string())?;

    // 每个大版本只保留最新的一个 LTS 正式版
    let mut best: BTreeMap<u32, (Vec<u32>, RemoteNodeVersion)> = BTreeMap::new();
    for row in rows {
        let Some(ver_raw) = row.get("version").and_then(|v| v.as_str()) else { continue };
        let ver = ver_raw.trim_start_matches('v').to_string();
        if ver.contains('-') {
            continue; // 跳过 nightly / rc / alpha 等预发布版
        }
        let lts = match row.get("lts") {
            Some(serde_json::Value::String(s)) if !s.is_empty() => s.clone(),
            _ => continue, // 非 LTS 不列入
        };
        let has_win_zip = row
            .get("files")
            .and_then(|f| f.as_array())
            .map(|a| a.iter().any(|x| x.as_str() == Some("win-x64-zip")))
            .unwrap_or(false);
        if !has_win_zip {
            continue;
        }
        let key = ver_key(&ver);
        let Some(major) = key.first().copied() else { continue };
        let date = row.get("date").and_then(|d| d.as_str()).unwrap_or("").to_string();
        let item = RemoteNodeVersion {
            version: ver,
            lts,
            date,
        };
        match best.get(&major) {
            Some((k, _)) if *k >= key => {}
            _ => {
                best.insert(major, (key, item));
            }
        }
    }
    let mut list: Vec<(Vec<u32>, RemoteNodeVersion)> = best.into_values().collect();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(list.into_iter().take(5).map(|(_, v)| v).collect())
}

fn valid_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 4 && p.chars().all(|c| c.is_ascii_digit()))
        && version.len() <= 16
}

/// 从 npmmirror 下载并解压指定 Node 版本到 %LOCALAPPDATA%\DevToolbox\tools\node-versions\vX
/// 同步执行（约 30 MB，通常十余秒）；前端调用时展示加载态。
#[tauri::command]
pub fn install_node_version(version: String) -> Result<String, String> {
    let ver = version.trim().trim_start_matches('v').to_string();
    if !valid_version(&ver) {
        return Err("版本号格式不正确（应形如 22.14.0）".into());
    }
    let tools = crate::toolinstall::tools_root();
    let dest_raw = tools.join("node-versions").join(format!("v{}", ver));
    let dest = crate::guard::ensure_within_roots(&dest_raw.to_string_lossy(), &[tools])
        .map_err(|e| format!("安装目录不合法：{}", e))?;
    if dest.join("node.exe").is_file() {
        return Ok(format!(
            "Node.js v{} 已存在（{}）",
            ver,
            dest.display()
        ));
    }

    let dl_dir = crate::toolinstall::downloads_dir();
    std::fs::create_dir_all(&dl_dir).map_err(|e| format!("创建下载目录失败：{}", e))?;
    let file_name = format!("node-v{}-win-x64.zip", ver);
    let archive = dl_dir.join(&file_name);
    let _ = std::fs::remove_file(&archive);
    let url = format!(
        "https://registry.npmmirror.com/-/binary/node/v{}/{}",
        ver, file_name
    );
    run_capture(
        "curl.exe",
        &[
            "-fsSL",
            "--retry",
            "2",
            "--max-time",
            "540",
            "-o",
            &archive.to_string_lossy(),
            &url,
        ],
        Duration::from_secs(560),
    )
    .map_err(|e| format!("下载 Node.js v{} 失败：{}", ver, e))?;
    if !archive.is_file() || std::fs::metadata(&archive).map(|m| m.len()).unwrap_or(0) < 1_000_000 {
        let _ = std::fs::remove_file(&archive);
        return Err(format!(
            "下载 Node.js v{} 失败（文件不存在或过小），请检查网络后重试",
            ver
        ));
    }

    if dest.exists() {
        std::fs::remove_dir_all(&dest).map_err(|e| format!("清理旧目录失败：{}", e))?;
    }
    std::fs::create_dir_all(&dest).map_err(|e| format!("创建安装目录失败：{}", e))?;
    let extract = crate::toolinstall::extract_archive(&archive, &dest);
    let _ = std::fs::remove_file(&archive);
    extract?;
    if !dest.join("node.exe").is_file() {
        return Err(format!(
            "解压完成但未找到 node.exe（{}）",
            dest.display()
        ));
    }
    Ok(format!(
        "Node.js v{} 已安装到 {}，现在可以在列表中选中并切换",
        ver,
        dest.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_nodes_readonly() {
        let r = list_nodes();
        println!(
            "where_node={:?} conflicts={:?}",
            r.where_node, r.system_conflicts
        );
        for n in &r.nodes {
            println!(
                "  {} | {} | {} | onPath={}",
                n.version, n.source, n.path, n.is_on_path
            );
        }
        for n in &r.nodes {
            assert!(Path::new(&n.path).join("node.exe").is_file());
            assert!(!n.version.is_empty(), "无法读取 {} 的版本", n.path);
        }
    }

    #[test]
    fn rewrite_user_path_rules() {
        let mut dirs = HashSet::new();
        dirs.insert(norm(r"D:\Program Files\nodejs"));
        dirs.insert(norm(r"C:\Users\me\AppData\Roaming\nvm\v22.14.0"));
        let raw = r"C:\Windows;D:\Program Files\nodejs;C:\Users\me\AppData\Roaming\npm;%NVM_HOME%\v20.11.0";
        let out = rewrite_user_path(raw, &dirs).join(";");
        assert_eq!(out, r"C:\Windows;C:\Users\me\AppData\Roaming\npm");
        let with_sel = rewrite_user_path_with_selected(raw, &dirs, Path::new(r"C:\Users\me\AppData\Roaming\nvm\v22.14.0"));
        assert_eq!(
            with_sel,
            r"C:\Users\me\AppData\Roaming\nvm\v22.14.0;C:\Windows;C:\Users\me\AppData\Roaming\npm"
        );
        // 再执行一次应保持幂等
        let again = rewrite_user_path_with_selected(&with_sel, &dirs, Path::new(r"C:\Users\me\AppData\Roaming\nvm\v22.14.0"));
        assert_eq!(again, with_sel);
    }

    #[test]
    fn validates_node_version_format() {
        assert!(valid_version("22.14.0"));
        assert!(!valid_version("22.14"));
        assert!(!valid_version("v22.14.0"));
        assert!(!valid_version("22.14.0; rm -rf"));
        assert!(!valid_version("22.14.0-rc.1"));
    }
}