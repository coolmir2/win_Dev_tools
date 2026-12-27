//! JDK 多版本扫描与切换。
//!
//! 切换逻辑（对齐 Windows 上 JAVA_HOME + PATH 的标准做法）：
//! 1. 用户环境变量 `JAVA_HOME` 指向所选 JDK；
//! 2. 用户 PATH 中移除旧 JDK 的 `bin` 与旧的 `%JAVA_HOME%\bin`，在最前面写入 `%JAVA_HOME%\bin`；
//! 3. Windows 会先匹配「系统 PATH」再匹配「用户 PATH」，如果系统 PATH 里有其它 java.exe
//!    （典型是 Oracle 安装包写入的 `Common Files\Oracle\Java\javapath`），仅改用户变量无法让
//!    `java` 命令切换过去——此时可选清理系统 PATH 中这些冲突项（需要管理员授权，走 UAC 提权脚本）。

use crate::util::{broadcast_env_change, expand_env, is_admin, run_capture, where_exe, safe_truncate};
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
pub struct JdkItem {
    pub path: String,
    pub version: String,
    pub vendor: String,
    /// 当前用户 JAVA_HOME 指向它
    pub is_current: bool,
    /// `where java` 第一个命中的就是它
    pub is_on_path: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct JdkReport {
    pub jdks: Vec<JdkItem>,
    /// 当前生效的 JAVA_HOME（优先用户变量，其次系统变量）
    pub java_home: String,
    /// 当前 `where java` 的首个命中路径
    pub where_java: String,
    /// 系统 PATH 中会抢在用户 PATH 之前的其它 java.exe 所在目录
    pub system_conflicts: Vec<String>,
    pub is_admin: bool,
}

// ==================== 基础工具 ====================

fn norm(p: &str) -> String {
    p.trim()
        .trim_matches('"')
        .trim_end_matches(|c| c == '\\' || c == '/')
        .replace('/', "\\")
        .to_lowercase()
}

fn decode_utf16(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&units)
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

fn read_reg_string(hive: isize, key_path: &str, name: &str) -> String {
    let root = RegKey::predef(hive);
    match root.open_subkey_with_flags(key_path, KEY_READ) {
        Ok(key) => key.get_value::<String, _>(name).unwrap_or_default(),
        Err(_) => String::new(),
    }
}

fn ver_key(s: &str) -> Vec<u32> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            cur.push(ch);
        } else if !cur.is_empty() {
            parts.push(cur.parse::<u32>().unwrap_or(0));
            cur.clear();
        }
    }
    if !cur.is_empty() {
        parts.push(cur.parse::<u32>().unwrap_or(0));
    }
    parts
}

// ==================== 扫描本机 JDK ====================

fn add_candidate(map: &mut BTreeMap<String, PathBuf>, raw: &str) {
    let s = raw.trim().trim_matches('"').trim_end_matches(|c| c == '\\' || c == '/');
    if s.is_empty() {
        return;
    }
    let pb = PathBuf::from(s);
    // 只收真正的 JDK（同时有 javac.exe 与 java.exe），排除 Oracle javapath 之类的 shim 目录与 JRE
    if pb.join("bin").join("javac.exe").is_file() && pb.join("bin").join("java.exe").is_file() {
        map.entry(norm(s)).or_insert(pb);
    }
}

fn scan_registry_tree(hive: isize, root_path: &str, depth: u32, out: &mut BTreeMap<String, PathBuf>) {
    if depth == 0 {
        return;
    }
    let root = RegKey::predef(hive);
    let key = match root.open_subkey_with_flags(root_path, KEY_READ) {
        Ok(k) => k,
        Err(_) => return,
    };
    for (name, _) in key.enum_values().flatten() {
        if name.eq_ignore_ascii_case("JavaHome") || name.eq_ignore_ascii_case("Path") {
            if let Ok(v) = key.get_value::<String, _>(&name) {
                add_candidate(out, &expand_env(&v));
            }
        }
    }
    for sub in key.enum_keys().flatten() {
        let child = format!("{}\\{}", root_path, sub);
        scan_registry_tree(hive, &child, depth - 1, out);
    }
}

fn scan_dir_children(dir: &Path, out: &mut BTreeMap<String, PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                add_candidate(out, &e.path().to_string_lossy());
            }
        }
    }
}

fn collect_homes() -> BTreeMap<String, PathBuf> {
    let mut map: BTreeMap<String, PathBuf> = BTreeMap::new();

    // 1) 环境变量里的 JAVA_HOME
    for (hive, key) in [(HKEY_CURRENT_USER, USER_ENV_KEY), (HKEY_LOCAL_MACHINE, SYS_ENV_KEY)] {
        let v = read_reg_string(hive, key, "JAVA_HOME");
        if !v.trim().is_empty() {
            add_candidate(&mut map, &expand_env(&v));
        }
    }

    // 2) 各厂商安装时写入的注册表
    let reg_roots: &[(isize, &str, u32)] = &[
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\JavaSoft\\JDK", 2),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\JavaSoft\\Java Development Kit", 2),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\WOW6432Node\\JavaSoft\\JDK", 2),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\Eclipse Adoptium", 4),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\AdoptOpenJDK", 4),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\JDK", 4),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\Azul Systems\\Zulu", 3),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\Amazon\\Corretto", 4),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\BellSoft", 4),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\GraalVM", 4),
        (HKEY_CURRENT_USER, "SOFTWARE\\JavaSoft\\JDK", 2),
        (HKEY_CURRENT_USER, "SOFTWARE\\Eclipse Adoptium", 4),
        (HKEY_CURRENT_USER, "SOFTWARE\\Microsoft\\JDK", 4),
        (HKEY_CURRENT_USER, "SOFTWARE\\Azul Systems\\Zulu", 3),
        (HKEY_CURRENT_USER, "SOFTWARE\\Amazon\\Corretto", 4),
    ];
    for (hive, root, depth) in reg_roots {
        scan_registry_tree(*hive, root, *depth, &mut map);
    }

    // 3) where java 命中的 <home>\bin\java.exe
    if let Ok(out) = run_capture("where.exe", &["java"], Duration::from_secs(6)) {
        for line in out.lines() {
            let p = Path::new(line.trim().trim_start_matches('\u{feff}'));
            if !p.file_name().map(|s| s.eq_ignore_ascii_case("java.exe")).unwrap_or(false) {
                continue;
            }
            if let Some(bin) = p.parent() {
                if bin.file_name().map(|s| s.eq_ignore_ascii_case("bin")).unwrap_or(false) {
                    if let Some(home) = bin.parent() {
                        add_candidate(&mut map, &home.to_string_lossy());
                    }
                }
            }
        }
    }

    // 4) 常见安装目录
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string());
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let home = crate::util::home_dir().to_string_lossy().to_string();
    let dirs = vec![
        format!("{}\\Java", pf),
        format!("{}\\Eclipse Adoptium", pf),
        format!("{}\\AdoptOpenJDK", pf),
        format!("{}\\Microsoft", pf),
        format!("{}\\Zulu", pf),
        format!("{}\\Amazon Corretto", pf),
        format!("{}\\BellSoft", pf),
        format!("{}\\GraalVM", pf),
        format!("{}\\JetBrains", pf),
        format!("{}\\Android\\Android Studio\\jbr", pf),
        format!("{}\\Java", pf86),
        format!("{}\\Programs\\Eclipse Adoptium", local),
        format!("{}\\.jdks", home),
        format!("{}\\.gradle\\jdks", home),
    ];
    for d in &dirs {
        add_candidate(&mut map, d);
        scan_dir_children(Path::new(d), &mut map);
    }

    // 5) 各盘符一级目录里名字像 JDK 的目录及其子目录（例如 D:\Java\jdk-17）
    let keywords = ["jdk", "java", "jre", "graal", "zulu", "temurin", "corretto", "liberica", "openjdk"];
    for d in b'C'..=b'H' {
        let root = format!("{}:\\", d as char);
        let rd = match std::fs::read_dir(&root) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for e in rd.flatten() {
            if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            if !keywords.iter().any(|k| name.contains(k)) {
                continue;
            }
            let p = e.path();
            add_candidate(&mut map, &p.to_string_lossy());
            scan_dir_children(&p, &mut map);
        }
    }

    // 6) 同级目录：已找到的 JDK 旁边常放着其它版本（如 D:\Java\jdk-21）
    let initial: Vec<PathBuf> = map.values().cloned().collect();
    for h in initial {
        if let Some(parent) = h.parent() {
            scan_dir_children(parent, &mut map);
        }
    }
    map
}

fn short_vendor(v: &str) -> String {
    let l = v.to_lowercase();
    if l.contains("oracle") {
        "Oracle".to_string()
    } else if l.contains("adoptium") || l.contains("temurin") {
        "Eclipse Adoptium".to_string()
    } else if l.contains("microsoft") {
        "Microsoft".to_string()
    } else if l.contains("azul") {
        "Azul Zulu".to_string()
    } else if l.contains("amazon") || l.contains("corretto") {
        "Amazon Corretto".to_string()
    } else if l.contains("bellsoft") || l.contains("liberica") {
        "BellSoft Liberica".to_string()
    } else if l.contains("graal") {
        "GraalVM".to_string()
    } else if l.contains("red hat") {
        "Red Hat".to_string()
    } else if v.trim().is_empty() {
        "未知厂商".to_string()
    } else {
        v.trim().to_string()
    }
}

fn extract_java_version(raw: &str) -> String {
    for line in raw.lines() {
        if let Some(first_q) = line.find('"') {
            let rest = &line[first_q + 1..];
            if let Some(end_q) = rest.find('"') {
                let v = &rest[..end_q];
                if v.chars().next().map_or(false, |c| c.is_ascii_digit()) {
                    return v.to_string();
                }
            }
        }
    }
    String::new()
}

/// 读 JDK 自带的 release 文件；缺失时运行 java -version 兜底
fn read_release(home: &Path) -> (String, String) {
    let mut version = String::new();
    let mut vendor = String::new();
    if let Ok(txt) = std::fs::read_to_string(home.join("release")) {
        for line in txt.lines() {
            let line = line.trim();
            if let Some(v) = line.strip_prefix("JAVA_VERSION=") {
                version = v.trim().trim_matches('"').to_string();
            } else if let Some(v) = line.strip_prefix("IMPLEMENTOR=") {
                vendor = v.trim().trim_matches('"').to_string();
            }
        }
    }
    if version.is_empty() {
        let exe = home.join("bin").join("java.exe");
        if let Ok(o) = run_capture(&exe.to_string_lossy(), &["-version"], Duration::from_secs(8)) {
            version = extract_java_version(&o);
        }
    }
    (version, short_vendor(&vendor))
}

fn effective_java_home() -> String {
    let u = read_reg_string(HKEY_CURRENT_USER, USER_ENV_KEY, "JAVA_HOME");
    if !u.trim().is_empty() {
        return u.trim().to_string();
    }
    let s = read_reg_string(HKEY_LOCAL_MACHINE, SYS_ENV_KEY, "JAVA_HOME");
    if !s.trim().is_empty() {
        return s.trim().to_string();
    }
    std::env::var("JAVA_HOME").unwrap_or_default()
}

/// 系统 PATH 中所有包含 java.exe 的目录（会先于用户 PATH 被命中）
fn system_java_entries() -> Vec<String> {
    let raw = read_reg_path(HKEY_LOCAL_MACHINE, SYS_ENV_KEY);
    let mut out = Vec::new();
    for part in raw.split(';') {
        let t = part.trim();
        if t.is_empty() {
            continue;
        }
        let expanded = expand_env(t);
        let dir = Path::new(&expanded);
        if dir.join("java.exe").is_file() {
            out.push(
                expanded
                    .trim_end_matches(|c| c == '\\' || c == '/')
                    .to_string(),
            );
        }
    }
    out
}

#[tauri::command]
pub fn list_jdks() -> JdkReport {
    let java_home = effective_java_home();
    let where_java = where_exe("java").unwrap_or_default();
    let where_parent = Path::new(&where_java)
        .parent()
        .map(|p| norm(&p.to_string_lossy()))
        .unwrap_or_default();

    let mut jdks: Vec<JdkItem> = collect_homes()
        .into_values()
        .map(|home| {
            let (version, vendor) = read_release(&home);
            let path_str = home.to_string_lossy().to_string();
            let bin_norm = norm(&home.join("bin").to_string_lossy());
            JdkItem {
                is_current: !java_home.is_empty() && norm(&java_home) == norm(&path_str),
                is_on_path: !where_parent.is_empty() && where_parent == bin_norm,
                path: path_str,
                version,
                vendor,
            }
        })
        .collect();
    jdks.sort_by(|a, b| {
        ver_key(&b.version)
            .cmp(&ver_key(&a.version))
            .then_with(|| a.path.cmp(&b.path))
    });

    let selected_bin = if java_home.is_empty() {
        String::new()
    } else {
        format!("{}\\bin", norm(&java_home))
    };
    let system_conflicts: Vec<String> = system_java_entries()
        .into_iter()
        .filter(|e| norm(e) != selected_bin)
        .collect();

    JdkReport {
        jdks,
        java_home,
        where_java,
        system_conflicts,
        is_admin: is_admin(),
    }
}

// ==================== 切换 ====================

fn all_jdk_bin_norms() -> HashSet<String> {
    collect_homes()
        .into_values()
        .map(|h| norm(&h.join("bin").to_string_lossy()))
        .collect()
}

/// 重写用户 PATH：去掉旧的 JDK bin 与 %JAVA_HOME%\bin，把 %JAVA_HOME%\bin 放到最前面
fn rewrite_user_path(raw: &str, jdk_bins: &HashSet<String>) -> String {
    let mut kept: Vec<String> = Vec::new();
    for part in raw.split(';') {
        let t = part.trim();
        if t.is_empty() {
            continue;
        }
        let placeholder_form = t.replace('/', "\\").to_lowercase();
        if placeholder_form == "%java_home%\\bin" {
            continue;
        }
        if jdk_bins.contains(&norm(&expand_env(t))) {
            continue;
        }
        kept.push(t.to_string());
    }
    if kept.is_empty() {
        "%JAVA_HOME%\\bin".to_string()
    } else {
        format!("%JAVA_HOME%\\bin;{}", kept.join(";"))
    }
}

pub(crate) fn filter_system_path(raw: &str, targets: &HashSet<String>) -> (String, Vec<String>) {
    let mut kept: Vec<String> = Vec::new();
    let mut removed: Vec<String> = Vec::new();
    for part in raw.split(';') {
        let t = part.trim();
        if t.is_empty() {
            continue;
        }
        let expanded = expand_env(t);
        if targets.contains(&norm(&expanded)) {
            removed.push(expanded.trim_end_matches(|c| c == '\\' || c == '/').to_string());
        } else {
            kept.push(t.to_string());
        }
    }
    (kept.join(";"), removed)
}

/// 非管理员：写临时 ps1，经 UAC 提权后清理系统 PATH 里的冲突项
pub(crate) fn elevate_remove_system_entries(conflicts: &[String]) -> Result<Vec<String>, String> {
    let temp = std::env::var("TEMP")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    use std::hash::{BuildHasher, Hasher};
    let rnd = std::collections::hash_map::RandomState::new().build_hasher().finish();
    let stamp = format!(
        "{}-{}-{:x}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0),
        rnd
    );
    let script = temp.join(format!("devtoolbox-jdkfix-{}.ps1", stamp));
    let marker = temp.join(format!("devtoolbox-jdkfix-{}.ok", stamp));
    let _ = std::fs::remove_file(&marker);

    let mut remove_lines = String::new();
    for c in conflicts {
        let esc = norm(c).replace('\'', "''");
        remove_lines.push_str(&format!("  '{}',\n", esc));
    }
    let marker_esc = marker.to_string_lossy().replace('\'', "''");
    let body = format!(
        r#"$ErrorActionPreference = 'Stop'
$remove = @(
{remove_lines})
$key = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Control\Session Manager\Environment', $true)
if ($null -eq $key) {{ throw 'cannot open HKLM Environment' }}
$raw = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
$kept = New-Object System.Collections.Generic.List[string]
foreach ($part in ($raw -split ';')) {{
  $t = $part.Trim()
  if ($t -eq '') {{ continue }}
  $e = [Environment]::ExpandEnvironmentVariables($t).Trim().TrimEnd('\').TrimEnd('/').ToLowerInvariant()
  if ($remove -contains $e) {{ continue }}
  $kept.Add($t)
}}
$key.SetValue('Path', ($kept -join ';'), [Microsoft.Win32.RegistryValueKind]::ExpandString)
$key.Close()
Set-Content -LiteralPath '{marker_esc}' -Value 'OK' -Encoding ASCII
"#
    );
    std::fs::write(&script, body).map_err(|e| format!("写入提权脚本失败：{}", e))?;

    let script_arg = script.to_string_lossy().replace('\'', "''");
    let ps_cmd = format!(
        "$p = Start-Process -FilePath 'powershell.exe' -Verb RunAs -PassThru -Wait -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','{}'; exit $p.ExitCode",
        script_arg
    );
    let out = run_capture(
        "powershell.exe",
        &["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps_cmd],
        Duration::from_secs(150),
    );
    let _ = std::fs::remove_file(&script);
    let ok = marker.is_file();
    let _ = std::fs::remove_file(&marker);
    if !ok {
        let detail = out
            .unwrap_or_default()
            .replace(['\r', '\n'], " ");
        let brief = safe_truncate(detail.trim(), 120);
        return Err(format!(
            "未获得管理员授权，已取消切换（未修改任何设置）。{}",
            if brief.is_empty() { String::new() } else { format!("详情：{}", brief) }
        ));
    }
    Ok(conflicts.to_vec())
}

#[tauri::command]
pub fn switch_jdk(path: String, fix_system_path: bool) -> Result<String, String> {
    let home = PathBuf::from(
        path.trim()
            .trim_matches('"')
            .trim_end_matches(|c| c == '\\' || c == '/'),
    );
    if !home.join("bin").join("javac.exe").is_file() || !home.join("bin").join("java.exe").is_file() {
        return Err("所选目录不是有效的 JDK（缺少 bin\\java.exe 或 bin\\javac.exe）".into());
    }
    let home_str = home.to_string_lossy().to_string();
    // 后端白名单：只接受本机扫描发现的 JDK，不接受前端传入的任意目录
    if !collect_homes().contains_key(&norm(&home_str)) {
        return Err("所选 JDK 不在本机扫描结果中，请重新扫描后选择".into());
    }
    let selected_bin = home.join("bin");

    // 1) 系统 PATH 中会抢先命中的其它 java 路径
    let conflicts: Vec<String> = system_java_entries()
        .into_iter()
        .filter(|e| norm(e) != norm(&selected_bin.to_string_lossy()))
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
            let (kept, removed) = filter_system_path(&decode_utf16(&rv.bytes), &targets);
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
            cleaned = elevate_remove_system_entries(&conflicts)?;
        }
    }

    // 3) 写用户级 JAVA_HOME 与 PATH
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let env = hkcu
        .open_subkey_with_flags(USER_ENV_KEY, KEY_READ | KEY_WRITE)
        .map_err(|e| format!("无法打开用户环境变量：{}", e))?;
    env.set_value("JAVA_HOME", &home_str)
        .map_err(|e| format!("写入 JAVA_HOME 失败：{}", e))?;
    let raw_path = match env.get_raw_value("Path") {
        Ok(rv) => decode_utf16(&rv.bytes),
        Err(_) => String::new(),
    };
    let jdk_bins = all_jdk_bin_norms();
    let new_path = rewrite_user_path(&raw_path, &jdk_bins);
    let rv = RegValue {
        bytes: encode_utf16(&new_path),
        vtype: RegType::REG_EXPAND_SZ,
    };
    env.set_raw_value("Path", &rv)
        .map_err(|e| format!("写入用户 PATH 失败：{}", e))?;

    // 4) 刷新本进程环境（JAVA_HOME + PATH），让工具扫描与子进程立即生效
    std::env::set_var("JAVA_HOME", &home_str);
    crate::toolinstall::refresh_process_path();
    broadcast_env_change();

    // 5) 汇总结果
    let (version, _) = read_release(&home);
    let mut msg = format!(
        "已切换到 JDK {}：JAVA_HOME 与用户 PATH 已更新，新开终端后 Maven / Gradle / IDEA 都会使用该版本",
        if version.is_empty() { home_str.clone() } else { version }
    );
    if !cleaned.is_empty() {
        msg.push_str(&format!("；已清理系统 PATH 冲突项：{}", cleaned.join("、")));
    } else if !conflicts.is_empty() {
        msg.push_str(&format!(
            "；注意：系统 PATH 中的 {} 优先级更高，新终端里的 java 命令仍会指向它，如需一并切换请重新切换并勾选“清理系统 PATH 冲突项”",
            conflicts.join("、")
        ));
    }
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_local_jdks_readonly() {
        let r = list_jdks();
        println!(
            "java_home={:?} where_java={:?} conflicts={:?}",
            r.java_home, r.where_java, r.system_conflicts
        );
        for j in &r.jdks {
            println!(
                "  {} | {} | {} | current={} onPath={}",
                j.version, j.vendor, j.path, j.is_current, j.is_on_path
            );
        }
        assert!(!r.jdks.is_empty(), "本机应至少扫描到一个 JDK");
        for j in &r.jdks {
            assert!(Path::new(&j.path).join("bin").join("javac.exe").is_file());
            assert!(!j.version.is_empty());
        }
    }

    #[test]
    fn rewrite_user_path_rules() {
        let mut bins = HashSet::new();
        bins.insert(norm(r"D:\Java\jdk-17\bin"));
        bins.insert(norm(r"D:\Java\jdk-21\bin"));
        let raw = r"D:/tools/bin;D:\Java\jdk-17\bin;%JAVA_HOME%\bin;D:\Java\apache-maven-3.9.16\bin;C:\Windows";
        let out = rewrite_user_path(raw, &bins);
        assert_eq!(
            out,
            r"%JAVA_HOME%\bin;D:/tools/bin;D:\Java\apache-maven-3.9.16\bin;C:\Windows"
        );
        // 已经是正确形态时再次执行应保持幂等
        assert_eq!(rewrite_user_path(&out, &bins), out);
    }

    #[test]
    fn filter_system_path_rules() {
        let mut targets = HashSet::new();
        targets.insert(norm(r"C:\Program Files\Common Files\Oracle\Java\javapath"));
        let raw = r"%SystemRoot%\system32;C:\Program Files\Common Files\Oracle\Java\javapath;C:\Windows";
        let (kept, removed) = filter_system_path(raw, &targets);
        assert_eq!(kept, r"%SystemRoot%\system32;C:\Windows");
        assert_eq!(removed.len(), 1);
        assert!(removed[0].to_lowercase().contains("javapath"));
    }
}