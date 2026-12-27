use crate::util::{env_path, home_dir, run_capture, shell_open};
use serde::Serialize;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ConfigOption {
    pub label: String,
    pub value: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PackageItem {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub file_path: String,
    pub current: String,
    pub options: Vec<ConfigOption>,
    pub kind: String,
    pub exists: bool,
}

fn opt(label: &str, value: &str) -> ConfigOption {
    ConfigOption {
        label: label.to_string(),
        value: value.to_string(),
    }
}

fn npmrc_path() -> PathBuf {
    home_dir().join(".npmrc")
}
fn yarnrc_path() -> PathBuf {
    home_dir().join(".yarnrc")
}
fn pip_ini_path() -> PathBuf {
    env_path("APPDATA").join("pip").join("pip.ini")
}
fn cargo_config_path() -> PathBuf {
    home_dir().join(".cargo").join("config.toml")
}
fn gitconfig_path() -> PathBuf {
    home_dir().join(".gitconfig")
}
fn go_env_path() -> PathBuf {
    env_path("APPDATA").join("go").join("env")
}
fn maven_settings_path() -> PathBuf {
    home_dir().join(".m2").join("settings.xml")
}

fn read_text(p: &PathBuf) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

fn write_text(p: &PathBuf, content: &str) -> Result<(), String> {
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{}", e))?;
    }
    std::fs::write(p, content).map_err(|e| format!("写入 {} 失败：{}", p.display(), e))
}

fn key_line_value(content: &str, key: &str) -> String {
    for line in content.lines() {
        let l = line.trim();
        if l.starts_with('#') || l.starts_with(';') {
            continue;
        }
        if let Some(pos) = l.find('=') {
            let (k, v) = l.split_at(pos);
            if k.trim().eq_ignore_ascii_case(key) {
                return v[1..].trim().trim_matches('"').to_string();
            }
        }
    }
    String::new()
}

/// 在 ini / toml 文本中设置键值，section 为 None 表示无分节文件
fn set_key_in_text(content: &str, section: Option<&str>, key: &str, value: Option<&str>) -> String {
    let mut lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();

    match section {
        None => {
            let mut replaced = false;
            let mut out: Vec<String> = Vec::new();
            for line in lines.into_iter() {
                let l = line.trim();
                let is_target = !l.starts_with('#')
                    && !l.starts_with(';')
                    && l.find('=').map(|pos| l[..pos].trim().eq_ignore_ascii_case(key)).unwrap_or(false);
                if is_target && !replaced {
                    replaced = true;
                    if let Some(v) = value {
                        out.push(format!("{}={}", key, v));
                    }
                    continue;
                }
                out.push(line);
            }
            if !replaced {
                if let Some(v) = value {
                    out.push(format!("{}={}", key, v));
                }
            }
            out.join("\n")
        }
        Some(sec) => {
            let header = format!("[{}]", sec);
            let mut header_idx: Option<usize> = None;
            for (i, line) in lines.iter().enumerate() {
                if line.trim().eq_ignore_ascii_case(&header) {
                    header_idx = Some(i);
                    break;
                }
            }
            let idx = match header_idx {
                Some(i) => i,
                None => {
                    if let Some(v) = value {
                        lines.push(String::new());
                        lines.push(header);
                        lines.push(format!("{} = {}", key, v));
                    }
                    return lines.join("\n");
                }
            };
            let mut end = lines.len();
            for i in (idx + 1)..lines.len() {
                if lines[i].trim().starts_with('[') {
                    end = i;
                    break;
                }
            }
            let mut replaced = false;
            let mut insert_pos = idx + 1;
            let mut new_lines: Vec<String> = Vec::new();
            for (i, line) in lines.iter().enumerate() {
                if i > idx && i < end {
                    let l = line.trim();
                    let is_target = !l.starts_with('#')
                        && l.find('=').map(|pos| l[..pos].trim().eq_ignore_ascii_case(key)).unwrap_or(false);
                    if is_target && !replaced {
                        replaced = true;
                        insert_pos = i;
                        if let Some(v) = value {
                            new_lines.push(format!("{} = {}", key, v));
                        }
                        continue;
                    }
                }
                new_lines.push(line.clone());
            }
            if !replaced {
                if let Some(v) = value {
                    new_lines.insert(insert_pos, format!("{} = {}", key, v));
                }
            }
            new_lines.join("\n")
        }
    }
}

const CARGO_START: &str = "# >>> devtoolbox managed >>>";
const CARGO_END: &str = "# <<< devtoolbox managed <<<";

fn cargo_mirror_url(value: &str) -> String {
    // value 形如 sparse+https://...
    if value.is_empty() {
        String::new()
    } else {
        value.to_string()
    }
}

fn cargo_block(url: &str) -> String {
    format!(
        "{}\n[source.crates-io]\nreplace-with = \"dtb-mirror\"\n\n[source.dtb-mirror]\nregistry = \"{}\"\n{}",
        CARGO_START, url, CARGO_END
    )
}

fn strip_cargo_block(content: &str) -> String {
    if let Some(s) = content.find(CARGO_START) {
        if let Some(e) = content.find(CARGO_END) {
            if e > s {
                let mut out = String::new();
                out.push_str(content[..s].trim_end());
                out.push('\n');
                out.push_str(content[e + CARGO_END.len()..].trim_start());
                return out.trim().to_string();
            }
        }
    }
    content.to_string()
}

fn read_cargo_mirror() -> String {
    let content = read_text(&cargo_config_path());
    if let Some(s) = content.find(CARGO_START) {
        if let Some(e) = content.find(CARGO_END) {
            let block = &content[s..e];
            for line in block.lines() {
                if let Some(v) = line.trim().strip_prefix("registry") {
                    let v = v.trim_start_matches(|c: char| c == '=' || c.is_whitespace()).trim();
                    return v.trim_matches('"').to_string();
                }
            }
        }
    }
    String::new()
}

const MAVEN_START: &str = "<!-- >>> devtoolbox managed >>> -->";
const MAVEN_END: &str = "<!-- <<< devtoolbox managed <<< -->";

fn maven_mirror_block(url: &str) -> String {
    format!(
        "    {}\n    <mirror>\n      <id>devtoolbox-mirror</id>\n      <mirrorOf>*</mirrorOf>\n      <name>DevToolbox managed mirror</name>\n      <url>{}</url>\n    </mirror>\n    {}",
        MAVEN_START, url, MAVEN_END
    )
}

fn read_maven_mirror(content: &str) -> String {
    if let Some(s) = content.find(MAVEN_START) {
        if let Some(e_rel) = content[s..].find(MAVEN_END) {
            let block = &content[s + MAVEN_START.len()..s + e_rel];
            if let Some(u) = block.find("<url>") {
                let rest = &block[u + 5..];
                if let Some(end) = rest.find("</url>") {
                    return rest[..end].trim().to_string();
                }
            }
        }
    }
    String::new()
}

/// 只移除 devtoolbox 托管的 mirror 块，保留 settings.xml 中的其它内容
fn strip_maven_block(content: &str) -> String {
    if let Some(s) = content.find(MAVEN_START) {
        if let Some(e_rel) = content[s..].find(MAVEN_END) {
            let e = s + e_rel + MAVEN_END.len();
            let before = content[..s].trim_end_matches([' ', '\t', '\r', '\n']);
            let after = content[e..].trim_start_matches(['\r', '\n']);
            if after.is_empty() {
                return format!("{}\n", before);
            }
            return format!("{}\n{}", before, after);
        }
    }
    content.to_string()
}

fn default_maven_settings(block: Option<&str>) -> String {
    let mirrors = match block {
        Some(b) => format!("  <mirrors>\n{}\n  </mirrors>\n", b),
        None => String::new(),
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<settings xmlns=\"http://maven.apache.org/SETTINGS/1.0.0\"\n          xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"\n          xsi:schemaLocation=\"http://maven.apache.org/SETTINGS/1.0.0 https://maven.apache.org/xsd/settings-1.0.0.xsd\">\n{}</settings>\n",
        mirrors
    )
}

/// 在已有/新建的 settings.xml 文本里增删 DevToolbox 托管的 mirror；url 为空表示移除
fn apply_maven_mirror_text(existing: &str, url: &str) -> Result<String, String> {
    let was_empty = existing.trim().is_empty();
    if was_empty && url.is_empty() {
        return Ok(String::new());
    }
    let base = strip_maven_block(existing);
    if url.is_empty() {
        return Ok(base);
    }
    let block = maven_mirror_block(url);
    if was_empty {
        return Ok(default_maven_settings(Some(&block)));
    }
    if let Some(pos) = base.find("</mirrors>") {
        // 找到 </mirrors> 所在行的行首，把托管块插在它前面并保持闭合标签原有缩进
        let line_start = base[..pos].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let mut out = String::new();
        if base[line_start..pos].trim().is_empty() {
            out.push_str(&base[..line_start]);
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&block);
            out.push('\n');
            out.push_str(&base[line_start..]);
            return Ok(out);
        }
        out.push_str(&base[..pos]);
        out.push('\n');
        out.push_str(&block);
        out.push('\n');
        out.push_str(&base[pos..]);
        return Ok(out);
    }
    if let Some(pos) = base.find("</settings>") {
        let mut out = String::new();
        out.push_str(&base[..pos]);
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str("  <mirrors>\n");
        out.push_str(&block);
        out.push_str("\n  </mirrors>\n");
        out.push_str(&base[pos..]);
        return Ok(out);
    }
    Err("已有自定义 settings.xml，但缺少 </mirrors> 或 </settings>，无法安全写入，请手动配置".into())
}

fn read_git_proxy() -> String {
    let content = read_text(&gitconfig_path());
    let mut in_http = false;
    for line in content.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_http = l.eq_ignore_ascii_case("[http]");
            continue;
        }
        if in_http {
            if let Some(pos) = l.find('=') {
                let k = l[..pos].trim();
                if k.eq_ignore_ascii_case("proxy") {
                    return l[pos + 1..].trim().trim_matches('"').to_string();
                }
            }
        }
    }
    String::new()
}

fn read_git_autocrlf() -> String {
    let out = run_capture("git", &["config", "--global", "core.autocrlf"], Duration::from_secs(6))
        .unwrap_or_default();
    out.trim().to_string()
}

fn current_of(id: &str) -> String {
    match id {
        "npm" => key_line_value(&read_text(&npmrc_path()), "registry"),
        "yarn" => key_line_value(&read_text(&yarnrc_path()), "registry"),
        "pip" => {
            let content = read_text(&pip_ini_path());
            let mut in_global = false;
            let mut val = String::new();
            for line in content.lines() {
                let l = line.trim();
                if l.starts_with('[') {
                    in_global = l.eq_ignore_ascii_case("[global]");
                    continue;
                }
                if in_global {
                    if let Some(pos) = l.find('=') {
                        if l[..pos].trim().eq_ignore_ascii_case("index-url") {
                            val = l[pos + 1..].trim().to_string();
                        }
                    }
                }
            }
            val
        }
        "cargo" => read_cargo_mirror(),
        "go" => key_line_value(&read_text(&go_env_path()), "GOPROXY"),
        "maven" => read_maven_mirror(&read_text(&maven_settings_path())),
        "git_proxy" => read_git_proxy(),
        "git_autocrlf" => read_git_autocrlf(),
        _ => String::new(),
    }
}

#[tauri::command]
pub fn package_items() -> Vec<PackageItem> {
    let defs: [(&str, &str, &str, PathBuf, &str); 8] = [
        (
            "npm",
            "npm / pnpm 镜像源",
            "写入 ~/.npmrc，node_modules 安装速度直接受影响；pnpm 共用同一份配置",
            npmrc_path(),
            "enum",
        ),
        (
            "pip",
            "pip 镜像源",
            "写入 %APPDATA%\\pip\\pip.ini，加速 Python 依赖安装",
            pip_ini_path(),
            "enum",
        ),
        (
            "go",
            "Go 模块代理（GOPROXY）",
            "写入 %APPDATA%\\go\\env（等同 go env -w GOPROXY=…），国内拉取 Go 模块提速",
            go_env_path(),
            "enum",
        ),
        (
            "cargo",
            "Cargo 镜像源",
            "写入 ~/.cargo/config.toml，使用 devtoolbox 托管区块，不破坏已有配置",
            cargo_config_path(),
            "enum",
        ),
        (
            "maven",
            "Maven 镜像源",
            "写入 ~/.m2/settings.xml 的 <mirrors> 区块（只增删 DevToolbox 托管条目），加速 Java 依赖下载",
            maven_settings_path(),
            "enum",
        ),
        (
            "yarn",
            "Yarn 镜像源",
            "写入 ~/.yarnrc（Yarn 1.x 生效）",
            yarnrc_path(),
            "enum",
        ),
        (
            "git_proxy",
            "Git 代理",
            "写入 ~/.gitconfig 的 http/https.proxy，拉 GitHub 必备",
            gitconfig_path(),
            "enum",
        ),
        (
            "git_autocrlf",
            "Git 换行符策略",
            "core.autocrlf，Windows 与 Linux 协作时避免满仓库 diff",
            gitconfig_path(),
            "enum",
        ),
    ];

    defs.iter()
        .map(|(id, name, desc, path, kind)| PackageItem {
            id: id.to_string(),
            name: name.to_string(),
            desc: desc.to_string(),
            file_path: path.to_string_lossy().to_string(),
            current: current_of(id),
            options: options_of(id),
            kind: kind.to_string(),
            exists: path.exists(),
        })
        .collect()
}

fn options_of(id: &str) -> Vec<ConfigOption> {
    match id {
        "npm" => vec![
            opt("淘宝 npmmirror（推荐）", "https://registry.npmmirror.com"),
            opt("腾讯云", "https://mirrors.cloud.tencent.com/npm/"),
            opt("华为云", "https://repo.huaweicloud.com/repository/npm/"),
            opt("官方源", "https://registry.npmjs.org"),
        ],
        "yarn" => vec![
            opt("淘宝 npmmirror（推荐）", "https://registry.npmmirror.com"),
            opt("腾讯云", "https://mirrors.cloud.tencent.com/npm/"),
            opt("官方源", "https://registry.yarnpkg.com"),
        ],
        "pip" => vec![
            opt("清华 TUNA（推荐）", "https://pypi.tuna.tsinghua.edu.cn/simple"),
            opt("阿里云", "https://mirrors.aliyun.com/pypi/simple/"),
            opt("腾讯云", "https://mirrors.cloud.tencent.com/pypi/simple"),
            opt("官方源", "https://pypi.org/simple"),
        ],
        "go" => vec![
            opt("goproxy.cn（推荐）", "https://goproxy.cn,direct"),
            opt("阿里云", "https://mirrors.aliyun.com/goproxy/,direct"),
            opt("官方默认（proxy.golang.org）", "https://proxy.golang.org,direct"),
        ],
        "maven" => vec![
            opt("阿里云公共仓库（推荐）", "https://maven.aliyun.com/repository/public"),
            opt("华为云", "https://repo.huaweicloud.com/repository/maven/"),
            opt("官方源（不使用镜像）", ""),
        ],
        "cargo" => vec![
            opt("清华 TUNA（推荐）", "sparse+https://mirrors.tuna.tsinghua.edu.cn/crates.io-index/"),
            opt("中科大 USTC", "sparse+https://mirrors.ustc.edu.cn/crates.io-index/"),
            opt("字节 RustFS", "sparse+https://rsproxy.cn/index/"),
            opt("官方源（不使用镜像）", ""),
        ],
        "git_proxy" => vec![
            opt("不使用代理", ""),
            opt("127.0.0.1:7890（Clash）", "http://127.0.0.1:7890"),
            opt("127.0.0.1:10809（v2rayN）", "http://127.0.0.1:10809"),
            opt("127.0.0.1:1080（SOCKS5）", "socks5://127.0.0.1:1080"),
        ],
        "git_autocrlf" => vec![
            opt("false（推荐，保持原样）", "false"),
            opt("true（提交转 LF，检出转 CRLF）", "true"),
            opt("input（提交转 LF，检出不变）", "input"),
        ],
        _ => vec![],
    }
}

#[tauri::command]
pub fn apply_package(id: String, value: String) -> Result<String, String> {
    // 后端强制白名单：只接受该配置项预置的选项值（空串表示清除）
    let options = options_of(&id);
    let allowed: Vec<&str> = options.iter().map(|o| o.value.as_str()).collect();
    if !value.is_empty() {
        crate::guard::ensure_enum(&value, &allowed, "配置项")?;
    }
    match id.as_str() {
        "npm" => {
            let p = npmrc_path();
            let content = set_key_in_text(&read_text(&p), None, "registry", if value.is_empty() { None } else { Some(&value) });
            write_text(&p, &content)?;
            Ok(format!("npm / pnpm 镜像已切换为 {}", if value.is_empty() { "默认" } else { &value }))
        }
        "yarn" => {
            let p = yarnrc_path();
            let content = set_key_in_text(&read_text(&p), None, "registry", if value.is_empty() { None } else { Some(&value) });
            write_text(&p, &content)?;
            Ok("Yarn 镜像已更新".into())
        }
        "pip" => {
            let p = pip_ini_path();
            let content = set_key_in_text(&read_text(&p), Some("global"), "index-url", if value.is_empty() { None } else { Some(&value) });
            let content = if content.trim().is_empty() { "[global]\n".to_string() } else { content };
            write_text(&p, &content)?;
            Ok("pip 镜像已更新".into())
        }
        "go" => {
            let p = go_env_path();
            let content = set_key_in_text(
                &read_text(&p),
                None,
                "GOPROXY",
                if value.is_empty() { None } else { Some(&value) },
            );
            write_text(&p, &content)?;
            Ok(format!(
                "Go GOPROXY 已设置为 {}",
                if value.is_empty() { "默认" } else { &value }
            ))
        }
        "maven" => {
            let p = maven_settings_path();
            if value.is_empty() && !p.exists() {
                return Ok("未配置 Maven 镜像（无需修改）".into());
            }
            let existing = read_text(&p);
            let content = apply_maven_mirror_text(&existing, &value)?;
            write_text(&p, &content)?;
            Ok(if value.is_empty() {
                "已移除 Maven 镜像，恢复原配置".into()
            } else {
                format!("Maven 镜像已切换为 {}", value)
            })
        }
        "cargo" => {
            let p = cargo_config_path();
            let base = strip_cargo_block(&read_text(&p));
            let url = cargo_mirror_url(&value);
            let content = if url.is_empty() {
                base
            } else if base.trim().is_empty() {
                cargo_block(&url)
            } else {
                format!("{}\n\n{}", base.trim_end(), cargo_block(&url))
            };
            write_text(&p, &content)?;
            Ok(if url.is_empty() {
                "已移除 Cargo 镜像，恢复官方源".into()
            } else {
                format!("Cargo 镜像已切换为 {}", url)
            })
        }
        "git_proxy" => {
            if value.is_empty() {
                let _ = run_capture("git", &["config", "--global", "--unset", "http.proxy"], Duration::from_secs(8));
                let _ = run_capture("git", &["config", "--global", "--unset", "https.proxy"], Duration::from_secs(8));
                Ok("已清除 Git 代理".into())
            } else {
                run_capture("git", &["config", "--global", "http.proxy", &value], Duration::from_secs(8))?;
                run_capture("git", &["config", "--global", "https.proxy", &value], Duration::from_secs(8))?;
                Ok(format!("Git 代理已设置为 {}", value))
            }
        }
        "git_autocrlf" => {
            run_capture("git", &["config", "--global", "core.autocrlf", &value], Duration::from_secs(8))?;
            Ok(format!("core.autocrlf 已设置为 {}", value))
        }
        _ => Err("未知配置项".into()),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplySummary {
    pub applied: Vec<String>,
    pub failed: Vec<String>,
}

#[tauri::command]
pub fn apply_recommended_mirrors() -> ApplySummary {
    let mut applied = Vec::new();
    let mut failed = Vec::new();
    let tasks: &[(&str, &str)] = &[
        ("npm", "https://registry.npmmirror.com"),
        ("yarn", "https://registry.npmmirror.com"),
        ("pip", "https://pypi.tuna.tsinghua.edu.cn/simple"),
        ("cargo", "sparse+https://mirrors.tuna.tsinghua.edu.cn/crates.io-index/"),
        ("go", "https://goproxy.cn,direct"),
        ("maven", "https://maven.aliyun.com/repository/public"),
    ];
    for (id, value) in tasks {
        match apply_package(id.to_string(), value.to_string()) {
            Ok(msg) => applied.push(msg),
            Err(e) => failed.push(format!("{}: {}", id, e)),
        }
    }
    ApplySummary { applied, failed }
}

#[tauri::command]
pub fn config_preview(id: String) -> String {
    let p = match id.as_str() {
        "npm" => npmrc_path(),
        "yarn" => yarnrc_path(),
        "pip" => pip_ini_path(),
        "go" => go_env_path(),
        "maven" => maven_settings_path(),
        "cargo" => cargo_config_path(),
        "git_proxy" | "git_autocrlf" => gitconfig_path(),
        _ => return String::new(),
    };
    let text = read_text(&p);
    if text.is_empty() {
        format!("// {} 尚不存在", p.display())
    } else {
        text
    }
}

#[tauri::command]
pub fn open_config_file(id: String) -> Result<(), String> {
    let p = match id.as_str() {
        "npm" => npmrc_path(),
        "yarn" => yarnrc_path(),
        "pip" => pip_ini_path(),
        "go" => go_env_path(),
        "maven" => maven_settings_path(),
        "cargo" => cargo_config_path(),
        _ => gitconfig_path(),
    };
    if !p.exists() {
        return Err(format!("文件不存在：{}", p.display()));
    }
    shell_open(&p.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maven_mirror_block_roundtrip() {
        let s1 = apply_maven_mirror_text("", "https://maven.aliyun.com/repository/public").unwrap();
        assert!(s1.contains("<url>https://maven.aliyun.com/repository/public</url>"));
        assert_eq!(read_maven_mirror(&s1), "https://maven.aliyun.com/repository/public");
        // 切换到另一个镜像：只保留一个托管块
        let s2 = apply_maven_mirror_text(&s1, "https://repo.huaweicloud.com/repository/maven/").unwrap();
        assert_eq!(s2.matches(MAVEN_START).count(), 1);
        assert_eq!(read_maven_mirror(&s2), "https://repo.huaweicloud.com/repository/maven/");
        // 移除托管块后仍是合法 settings.xml
        let s3 = apply_maven_mirror_text(&s2, "").unwrap();
        assert!(!s3.contains("devtoolbox-mirror"));
        assert!(s3.contains("</settings>"));
        // 已有自定义 settings.xml：保留原 mirror 与其它配置，移除后应还原
        let custom = "<?xml version=\"1.0\"?>\n<settings>\n  <mirrors>\n    <mirror><id>corp</id><url>http://corp/repo</url></mirror>\n  </mirrors>\n  <localRepository>D:/repo</localRepository>\n</settings>\n";
        let c1 = apply_maven_mirror_text(custom, "https://maven.aliyun.com/repository/public").unwrap();
        assert!(c1.contains("<id>corp</id>"));
        assert!(c1.contains("<localRepository>D:/repo</localRepository>"));
        assert_eq!(read_maven_mirror(&c1), "https://maven.aliyun.com/repository/public");
        let c2 = apply_maven_mirror_text(&c1, "").unwrap();
        assert_eq!(c2, custom);
    }

    #[test]
    fn go_env_key_line() {
        let s = set_key_in_text(
            "GOPROXY=https://proxy.golang.org,direct\nGOSUMDB=sum.golang.google.cn\n",
            None,
            "GOPROXY",
            Some("https://goproxy.cn,direct"),
        );
        assert!(s.contains("GOPROXY=https://goproxy.cn,direct"));
        assert!(s.contains("GOSUMDB=sum.golang.google.cn"));
        assert_eq!(key_line_value(&s, "GOPROXY"), "https://goproxy.cn,direct");
    }
}
