//! 工具总览页「一键安装」：优先国内镜像，无国内源时走官方源。
//!
//! 两种安装方式：
//! - archive：curl 下载 → tar.exe 解压到 %LOCALAPPDATA%\DevToolbox\tools\<id> → 写用户 PATH
//! - winget ：调用系统 winget 从官方源静默安装（Docker / MySQL / PostgreSQL / Redis）

use crate::util::{broadcast_env_change, expand_env, where_exe, CREATE_NO_WINDOW};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};
use winreg::enums::*;
use winreg::{RegKey, RegValue};

const USER_ENV_KEY: &str = "Environment";
const SYS_ENV_KEY: &str = "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment";
const CANCELED: &str = "__canceled__";

#[derive(Default)]
pub struct ToolInstallState {
    pub running: Mutex<HashSet<String>>,
    pub pids: Mutex<HashMap<String, u32>>,
    pub canceled: Mutex<HashSet<String>>,
}

/// 暴露给前端的安装元数据（附在 ToolItem.install 上）
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct InstallMeta {
    pub method: String, // archive | winget
    pub source: String, // 下载来源说明
    pub note: String,   // 安装动作说明（确认弹窗展示）
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct InstallEvent {
    id: String,
    phase: String, // resolving | downloading | extracting | configuring | done | error | canceled
    message: String,
    received: u64,
    total: u64,
}

/// 解析出的下载源；sha256 仅在镜像能直接提供校验和时才有值（例如清华 PyPI 的 #sha256= fragment）
struct Source {
    url: String,
    file: String,
    sha256: Option<String>,
}

impl Source {
    fn new(url: impl Into<String>, file: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            file: file.into(),
            sha256: None,
        }
    }

    fn with_sha256(mut self, sha256: Option<String>) -> Self {
        self.sha256 = sha256;
        self
    }
}

enum Resolver {
    Static { url: &'static str, file: &'static str },
    Fn(fn() -> Result<Source, String>),
}

struct Recipe {
    method: &'static str,
    source: String,
    note: String,
    resolver: Option<Resolver>,
    target: &'static str, // 解压后需要加入 PATH 的可执行文件名
    phar: bool,           // composer.phar 特殊包装
    winget_id: &'static str,
    /// 额外传给 winget 的 --override 参数（如 VS Build Tools 需要指定 C++ 工作负载）
    winget_override: Option<&'static str>,
}

fn archive_recipe(source: &str, note: &str, resolver: Resolver, target: &'static str) -> Recipe {
    Recipe {
        method: "archive",
        source: source.to_string(),
        note: note.to_string(),
        resolver: Some(resolver),
        target,
        phar: false,
        winget_id: "",
        winget_override: None,
    }
}

fn phar_recipe(url: &'static str, file: &'static str, note: &str) -> Recipe {
    Recipe {
        method: "archive",
        source: "阿里云镜像".to_string(),
        note: note.to_string(),
        resolver: Some(Resolver::Static { url, file }),
        target: "",
        phar: true,
        winget_id: "",
        winget_override: None,
    }
}

fn winget_recipe(package_id: &'static str, note: &str) -> Recipe {
    Recipe {
        method: "winget",
        source: "winget 官方源".to_string(),
        note: note.to_string(),
        resolver: None,
        target: "",
        phar: false,
        winget_id: package_id,
        winget_override: None,
    }
}

/// 需要给安装器追加参数（winget --override）的配方
fn winget_recipe_override(package_id: &'static str, note: &str, ov: &'static str) -> Recipe {
    let mut r = winget_recipe(package_id, note);
    r.winget_override = Some(ov);
    r
}

fn recipe_for(id: &str) -> Option<Recipe> {
    let r = match id {
        // ---------- 国内镜像直链下载 ----------
        "deno" => archive_recipe(
            "npmmirror 国内镜像",
            r"从 npmmirror 镜像下载 Deno 官方 Windows 版（约 42 MB），解压到 %LOCALAPPDATA%\DevToolbox\tools\deno，并把可执行文件目录写入当前用户的 PATH",
            Resolver::Fn(resolve_deno),
            "deno.exe",
        ),
        "bun" => archive_recipe(
            "npmmirror 国内镜像",
            r"从 npmmirror 镜像下载 Bun 官方 Windows 版（约 78 MB），解压到 %LOCALAPPDATA%\DevToolbox\tools\bun，并把可执行文件目录写入当前用户的 PATH",
            Resolver::Fn(resolve_bun),
            "bun.exe",
        ),
        "yarn" => archive_recipe(
            "npmmirror 国内镜像",
            r"从 npmmirror 镜像下载 Yarn 1.x（约 1.2 MB），解压到 %LOCALAPPDATA%\DevToolbox\tools\yarn，并把 bin 目录写入当前用户的 PATH；运行依赖本机已有 Node.js",
            Resolver::Fn(resolve_yarn),
            "yarn.cmd",
        ),
        "composer" => phar_recipe(
            "https://mirrors.aliyun.com/composer/composer.phar",
            "composer.phar",
            r"从阿里云镜像下载 composer.phar，生成 composer.bat 并安装到 %LOCALAPPDATA%\DevToolbox\tools\composer，写入当前用户的 PATH；Composer 依赖 PHP，本机未检测到 php 时安装后需补装 PHP 才能运行",
        ),
        "cmake" => archive_recipe(
            "清华 PyPI 国内镜像",
            r"从清华 PyPI 镜像下载 CMake 官方 Windows wheel（约 44 MB），解压到 %LOCALAPPDATA%\DevToolbox\tools\cmake，并把 cmake.exe 所在目录写入当前用户的 PATH",
            Resolver::Fn(resolve_cmake),
            "cmake.exe",
        ),
        "ninja" => archive_recipe(
            "清华 PyPI 国内镜像",
            r"从清华 PyPI 镜像下载 Ninja 官方 Windows wheel（约 0.5 MB），解压到 %LOCALAPPDATA%\DevToolbox\tools\ninja，并把 ninja.exe 所在目录写入当前用户的 PATH",
            Resolver::Fn(resolve_ninja),
            "ninja.exe",
        ),
        "gradle" => archive_recipe(
            "腾讯云国内镜像",
            r"从腾讯云镜像下载 Gradle 官方发行包（约 140 MB），解压到 %LOCALAPPDATA%\DevToolbox\tools\gradle，并把 bin 目录写入当前用户的 PATH；运行需要 JAVA_HOME",
            Resolver::Fn(resolve_gradle),
            "gradle.bat",
        ),
        "maven" => archive_recipe(
            "阿里云国内镜像",
            r"从阿里云镜像下载 Apache Maven 最新 3.x 发行包（约 9 MB），解压到 %LOCALAPPDATA%\DevToolbox\tools\maven，并把 bin 目录写入当前用户的 PATH；运行需要 JAVA_HOME",
            Resolver::Fn(resolve_maven),
            "mvn.cmd",
        ),
        // ---------- Android ----------
        "adb" => archive_recipe(
            "Google 官方源 dl.google.com（国内访问可能较慢）",
            r"从 Google 官方源下载 Android SDK Platform-Tools 最新版（约 10 MB，含 adb / fastboot / sqlite3），解压到 %LOCALAPPDATA%\DevToolbox\tools\adb，并把 platform-tools 目录写入当前用户的 PATH",
            Resolver::Static {
                url: "https://dl.google.com/android/repository/platform-tools-latest-windows.zip",
                file: "platform-tools.zip",
            },
            "adb.exe",
        ),
        "android_studio" => winget_recipe(
            "Google.AndroidStudio",
            "无国内镜像，通过 winget 官方源安装 Android Studio（约 1.2 GB，仅 IDE 主体，SDK / 模拟器需首次启动后在 SDK Manager 中下载；安装过程可能弹出管理员授权窗口）",
        ),
        // ---------- 官方源 ----------
        "php" => archive_recipe(
            "官方源 windows.php.net（国内暂无镜像）",
            r"从 PHP 官方 windows.php.net 下载最新 8.x NTS x64 压缩包（约 35 MB），解压到 %LOCALAPPDATA%\DevToolbox\tools\php，生成 php.ini（启用 curl / mbstring / openssl 等常用扩展）并把目录写入当前用户的 PATH；装完后 Composer 即可运行",
            Resolver::Fn(resolve_php),
            "php.exe",
        ),
        "nginx" => archive_recipe(
            "官方源 nginx.org",
            r"nginx 没有国内镜像，直接从 nginx.org 下载 Windows 稳定版（约 2 MB），解压到 %LOCALAPPDATA%\DevToolbox\tools\nginx，并把 nginx.exe 所在目录写入当前用户的 PATH",
            Resolver::Fn(resolve_nginx),
            "nginx.exe",
        ),
        "msvc" => winget_recipe_override(
            "Microsoft.VisualStudio.2022.BuildTools",
            r"无国内镜像，通过 winget 官方源安装 Visual Studio Build Tools 2022，并附加 C++ 生成工具工作负载（约 2~4 GB，耗时较长；安装过程会弹出管理员授权窗口）",
            "--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended",
        ),
        "clang" => winget_recipe(
            "LLVM.LLVM",
            r"无国内镜像，通过 winget 官方源安装 LLVM/Clang（约 1 GB，安装后通常自动把 clang 加入系统 PATH）",
        ),
        "nvm" => winget_recipe(
            "CoreyButler.NVMforWindows",
            r"无国内镜像，通过 winget 官方源安装 nvm-windows（Node.js 多版本管理器，约 10 MB；装好后可在终端用 nvm install / nvm use 安装切换 Node 版本，DevToolbox 会自动扫描到这些版本）",
        ),
        "fnm" => winget_recipe(
            "Schniz.fnm",
            r"无国内镜像，通过 winget 官方源安装 fnm（轻量 Node.js 多版本管理器，约 5 MB；装好后可用 fnm install / fnm use 安装切换 Node 版本，DevToolbox 会自动扫描到这些版本）",
        ),
        "docker" => winget_recipe(
            "Docker.DockerDesktop",
            "无国内镜像，通过 winget 官方源安装 Docker Desktop（约 600 MB，大体积下载需数分钟，可能弹出管理员授权窗口；依赖 WSL2，安装后通常需要重启）",
        ),
        "mysql" => winget_recipe(
            "Oracle.MySQL",
            "无国内镜像，通过 winget 官方源安装 MySQL Server 8.4（约 50 MB，安装过程可能弹出管理员授权窗口）",
        ),
        "psql" => winget_recipe(
            "PostgreSQL.PostgreSQL.18",
            "无国内镜像，通过 winget 官方源安装 PostgreSQL 18（约 400 MB，安装过程可能弹出管理员授权窗口）",
        ),
        "redis_cli" => winget_recipe(
            "Redis.Redis",
            "无国内镜像，通过 winget 官方源安装 Redis on Windows（MSOpenTech 3.0.504，含 redis-cli.exe，约 12 MB）",
        ),
        // ---------- 其余工具：winget 官方源兜底，换机器缺什么也能一键装 ----------
        "node" => winget_recipe("OpenJS.NodeJS.LTS", "通过 winget 官方源安装 Node.js LTS（含 npm）"),
        "python" => winget_recipe("Python.Python.3.13", "通过 winget 官方源安装 Python 3.13（含 pip）"),
        "java" => winget_recipe("EclipseAdoptium.Temurin.21.JDK", "通过 winget 官方源安装 Temurin JDK 21（自动配置 JAVA_HOME）"),
        "dotnet" => winget_recipe("Microsoft.DotNet.SDK.8", "通过 winget 官方源安装 .NET SDK 8"),
        "go" => winget_recipe("GoLang.Go", "通过 winget 官方源安装 Go"),
        "pnpm" => winget_recipe("pnpm.pnpm", "通过 winget 官方源安装 pnpm"),
        "uv" => winget_recipe("astral-sh.uv", "通过 winget 官方源安装 uv"),
        "git" => winget_recipe("Git.Git", "通过 winget 官方源安装 Git for Windows"),
        "rustc" => winget_recipe("Rustlang.Rustup", "通过 winget 官方源安装 rustup（同时提供 cargo）"),
        "cargo" => winget_recipe("Rustlang.Rustup", "通过 winget 官方源安装 rustup（同时提供 cargo）"),
        "vscode" => winget_recipe("Microsoft.VisualStudioCode", "通过 winget 官方源安装 VS Code"),
        "ffmpeg" => winget_recipe("Gyan.FFmpeg", "通过 winget 官方源安装 FFmpeg"),
        "curl" => winget_recipe("cURL.cURL", "通过 winget 官方源安装 curl"),
        "pwsh" => winget_recipe("Microsoft.PowerShell", "通过 winget 官方源安装 PowerShell 7"),
        _ => return None,
    };
    Some(r)
}

pub fn install_meta(id: &str) -> Option<InstallMeta> {
    recipe_for(id).map(|r| InstallMeta {
        method: r.method.to_string(),
        source: r.source,
        note: r.note,
    })
}

// ==================== 安装源解析 ====================

pub(crate) fn curl_text(url: &str, timeout_secs: u64) -> Result<String, String> {
    let mut cmd = Command::new("curl.exe");
    cmd.args([
        "-fsSL",
        "--max-time",
        &timeout_secs.to_string(),
        "-A",
        "DevToolbox/1.0",
        url,
    ]);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().map_err(|e| format!("无法运行 curl.exe：{}", e))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(format!(
            "解析下载源失败：{}（{}）",
            url,
            crate::util::safe_truncate(&err.replace(['\r', '\n'], " "), 120)
        ))
    }
}

/// 从形如 {"name":"v1.0.0/"} 的 JSON 文本里取出某个字符串字段的全部值（只处理简单无转义字符串）
fn json_string_fields(text: &str, key: &str) -> Vec<String> {
    let needle = format!("\"{}\":\"", key);
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(pos) = rest.find(&needle) {
        let after = &rest[pos + needle.len()..];
        match after.find('"') {
            Some(end) => {
                out.push(after[..end].replace("\\/", "/"));
                rest = &after[end..];
            }
            None => break,
        }
    }
    out
}

/// "2.9.10" / "v2.9.10" / "1.10.0.post1" → 可比较的数字序列
fn version_key(s: &str) -> Vec<u32> {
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

/// npmmirror 二进制镜像：列出 `category/` 目录，挑出版本号最大的子目录拼出文件地址
fn resolve_npmmirror(category: &str, prefix: &str, file: &str) -> Result<Source, String> {
    let list_url = format!("https://registry.npmmirror.com/-/binary/{}/", category);
    let txt = curl_text(&list_url, 25)?;
    let mut dirs: Vec<String> = json_string_fields(&txt, "name")
        .into_iter()
        .map(|n| n.trim_end_matches('/').to_string())
        .filter(|n| {
            if !n.starts_with(prefix) {
                return false;
            }
            let rest = &n[prefix.len()..];
            !rest.is_empty()
                && rest.contains('.')
                && rest.chars().all(|c| c.is_ascii_digit() || c == '.')
                && rest.chars().next().map_or(false, |c| c.is_ascii_digit())
        })
        .collect();
    dirs.sort_by(|a, b| version_key(a).cmp(&version_key(b)));
    let latest = dirs
        .last()
        .cloned()
        .ok_or_else(|| format!("未能在 {} 解析出最新版本目录", list_url))?;
    let url = format!(
        "https://registry.npmmirror.com/-/binary/{}/{}/{}",
        category, latest, file
    );
    Ok(Source::new(url, file))
}

fn resolve_deno() -> Result<Source, String> {
    resolve_npmmirror("deno", "v", "deno-x86_64-pc-windows-msvc.zip")
}

fn resolve_bun() -> Result<Source, String> {
    resolve_npmmirror("bun", "bun-v", "bun-windows-x64.zip")
}

fn resolve_yarn() -> Result<Source, String> {
    let txt = curl_text("https://registry.npmmirror.com/yarn/latest", 20)?;
    let tb = json_string_fields(&txt, "tarball")
        .into_iter()
        .find(|u| u.ends_with(".tgz"))
        .ok_or_else(|| "未能从 npmmirror 解析 Yarn 下载地址".to_string())?;
    // 元数据里若仍是 npmjs 官方地址，替换为 npmmirror 镜像
    let tb = if tb.contains("registry.npmmirror.com") {
        tb
    } else if let Some(rest) = tb.split("registry.npmjs.org").nth(1) {
        format!("https://registry.npmmirror.com{}", rest)
    } else {
        tb
    };
    let file = tb.rsplit('/').next().unwrap_or("yarn.tgz").to_string();
    Ok(Source::new(tb, file))
}

/// 清华 PyPI 镜像 simple 页：挑出 Windows 版 py3-none wheel 中版本最高的一个。
/// href 通常带 `#sha256=<hex>` fragment，直接作为下载后的校验和。
fn resolve_pypi_whl(pkg: &str) -> Result<Source, String> {
    let page_url = format!("https://pypi.tuna.tsinghua.edu.cn/simple/{}/", pkg);
    let html = curl_text(&page_url, 25)?;
    let suffix = "-py3-none-win_amd64.whl";
    let prefix = format!("{}-", pkg);
    let mut best: Option<(Vec<u32>, String, String, Option<String>)> = None;
    let mut rest = html.as_str();
    while let Some(pos) = rest.find("href=\"") {
        let after = &rest[pos + 6..];
        let end = match after.find('"') {
            Some(e) => e,
            None => break,
        };
        let href = &after[..end];
        rest = &after[end..];
        let sha256 = href
            .split('#')
            .nth(1)
            .and_then(|frag| frag.strip_prefix("sha256="))
            .map(|s| s.to_string());
        let clean = href.split('#').next().unwrap_or(href);
        if !clean.contains(suffix) {
            continue;
        }
        let file = clean.rsplit('/').next().unwrap_or("").to_string();
        let Some(ver) = file
            .strip_prefix(&prefix)
            .and_then(|s| s.strip_suffix(suffix))
        else {
            continue;
        };
        if ver.is_empty() || !ver.chars().next().map_or(false, |c| c.is_ascii_digit()) {
            continue;
        }
        let url = if clean.starts_with("http") {
            clean.to_string()
        } else {
            let rel = clean.trim_start_matches("./").trim_start_matches("../").trim_start_matches('/');
            let rel = match rel.find("packages/") {
                Some(i) => &rel[i..],
                None => rel,
            };
            format!("https://pypi.tuna.tsinghua.edu.cn/{}", rel)
        };
        let key = version_key(ver);
        if best.as_ref().map_or(true, |(k, _, _, _)| key > *k) {
            best = Some((key, url, file, sha256));
        }
    }
    best.map(|(_, u, f, sha)| Source::new(u, f).with_sha256(sha))
        .ok_or_else(|| format!("未在清华 PyPI 镜像找到 {} 的 Windows 安装包", pkg))
}

fn resolve_cmake() -> Result<Source, String> {
    resolve_pypi_whl("cmake")
}

fn resolve_ninja() -> Result<Source, String> {
    resolve_pypi_whl("ninja")
}

fn resolve_gradle() -> Result<Source, String> {
    let base = "https://mirrors.cloud.tencent.com/gradle/";
    let html = curl_text(base, 25)?;
    let mut best: Option<(Vec<u32>, String)> = None;
    let mut rest = html.as_str();
    while let Some(pos) = rest.find("gradle-") {
        let after = &rest[pos + 7..];
        rest = after;
        let ver_len = after
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .count();
        if ver_len == 0 {
            continue;
        }
        let ver = &after[..ver_len];
        if !ver.contains('.') || !after[ver_len..].starts_with("-bin.zip") {
            continue;
        }
        let file = format!("gradle-{}-bin.zip", ver);
        let key = version_key(ver);
        if best.as_ref().map_or(true, |(k, _)| key > *k) {
            best = Some((key, file));
        }
    }
    let (_, file) = best.ok_or_else(|| "未能在腾讯云镜像解析 Gradle 版本".to_string())?;
    Ok(Source::new(format!("{}{}", base, file), file))
}

fn resolve_maven() -> Result<Source, String> {
    let base = "https://mirrors.aliyun.com/apache/maven/maven-3/";
    let html = curl_text(base, 25)?;
    let mut best: Option<(Vec<u32>, String)> = None;
    let mut rest = html.as_str();
    while let Some(pos) = rest.find("href=\"") {
        let after = &rest[pos + 6..];
        rest = after;
        let end = match after.find('"') {
            Some(e) => e,
            None => break,
        };
        let href = &after[..end];
        // 只认 3.x 的版本目录，例如 href="3.9.16/"
        let dir = href.trim_end_matches('/');
        if !dir.starts_with("3.") || !dir.contains('.') {
            continue;
        }
        let rest_ver = &dir[2..];
        if rest_ver.is_empty()
            || !rest_ver.chars().all(|c| c.is_ascii_digit() || c == '.')
            || rest_ver.ends_with('.')
        {
            continue;
        }
        let key = version_key(dir);
        if best.as_ref().map_or(true, |(k, _)| key > *k) {
            best = Some((key, dir.to_string()));
        }
    }
    let ver = best.ok_or_else(|| "未能在阿里云镜像解析 Maven 版本目录".to_string())?.1;
    let file = format!("apache-maven-{}-bin.zip", ver);
    let url = format!("{}{}/binaries/{}", base, ver, file);
    Ok(Source::new(url, file))
}

/// PHP 官方 releases.json：取最新 8.x 分支的 x64 NTS（非线程安全，CLI / Composer 通用）压缩包
fn resolve_php() -> Result<Source, String> {
    let txt = curl_text("https://windows.php.net/downloads/releases/releases.json", 25)?;
    let root: serde_json::Value =
        serde_json::from_str(&txt).map_err(|e| format!("解析 PHP releases.json 失败：{}", e))?;
    let obj = root.as_object().ok_or_else(|| "PHP releases.json 格式异常".to_string())?;
    // 取 8.x 中最新的分支
    let mut branches: Vec<&String> = obj.keys().filter(|k| k.starts_with("8.")).collect();
    branches.sort_by(|a, b| version_key(a).cmp(&version_key(b)));
    for branch in branches.into_iter().rev() {
        let Some(node) = obj.get(branch) else { continue };
        let Some(fields) = node.as_object() else { continue };
        // 字段名形如 nts-vs17-x64 / nts-vs18-x64，取其中任意一个带 zip.path 的
        for (k, v) in fields {
            if !k.starts_with("nts-") || !k.ends_with("-x64") {
                continue;
            }
            if let Some(path) = v
                .get("zip")
                .and_then(|z| z.get("path"))
                .and_then(|p| p.as_str())
            {
                if path.ends_with(".zip") && !path.contains('/') && !path.contains('\\') {
                    return Ok(Source::new(
                        format!("https://windows.php.net/downloads/releases/{}", path),
                        path,
                    ));
                }
            }
        }
    }
    Err("未能在 PHP releases.json 找到 Windows x64 压缩包".to_string())
}

fn resolve_nginx() -> Result<Source, String> {
    let html = curl_text("https://nginx.org/en/download.html", 25)?;
    fn pick(hay: &str) -> Option<String> {
        let mut rest = hay;
        while let Some(pos) = rest.find("nginx-") {
            let after = &rest[pos + 6..];
            rest = after;
            let n = after
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .count();
            if n == 0 {
                continue;
            }
            // 数字/点会一路吃到 ".zip" 的点，这里去掉尾部多余的点再判断扩展名
            let ver = after[..n].trim_end_matches('.');
            let rest_part = &after[ver.len()..];
            if ver.contains('.') && rest_part.starts_with(".zip") {
                return Some(format!("nginx-{}.zip", ver));
            }
        }
        None
    }
    let file = html
        .find("Stable version")
        .and_then(|p| pick(&html[p..]))
        .or_else(|| pick(&html))
        .ok_or_else(|| "未能在 nginx.org 解析稳定版下载地址".to_string())?;
    Ok(Source::new(format!("https://nginx.org/download/{}", file), file))
}

// ==================== 目录与 PATH ====================

fn local_appdata() -> PathBuf {
    match std::env::var("LOCALAPPDATA") {
        Ok(v) if !v.trim().is_empty() => PathBuf::from(v),
        _ => crate::util::home_dir().join("AppData").join("Local"),
    }
}

pub(crate) fn tools_root() -> PathBuf {
    local_appdata().join("DevToolbox").join("tools")
}

pub(crate) fn downloads_dir() -> PathBuf {
    local_appdata().join("DevToolbox").join("downloads")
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

/// 把目录追加到「当前用户」PATH（HKCU\Environment），已存在则跳过；返回是否新写入
fn add_user_path(entry: &Path) -> Result<bool, String> {
    let entry_str = entry.to_string_lossy().to_string();
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let key = root
        .open_subkey_with_flags(USER_ENV_KEY, KEY_READ | KEY_WRITE)
        .map_err(|e| format!("无法打开注册表用户环境变量：{}", e))?;
    let raw = match key.get_raw_value("Path") {
        Ok(rv) => decode_utf16(&rv.bytes),
        Err(_) => String::new(),
    };
    let norm = |s: &str| {
        expand_env(s.trim().trim_matches('"').trim_end_matches('\\')).to_lowercase()
    };
    let target = norm(&entry_str);
    if raw
        .split(';')
        .any(|p| !p.trim().is_empty() && norm(p) == target)
    {
        return Ok(false);
    }
    let trimmed = raw.trim_end().trim_end_matches(';').to_string();
    let new_val = if trimmed.trim().is_empty() {
        entry_str.clone()
    } else {
        format!("{};{}", trimmed, entry_str)
    };
    let rv = RegValue {
        bytes: encode_utf16(&new_val),
        vtype: RegType::REG_EXPAND_SZ,
    };
    key.set_raw_value("Path", &rv)
        .map_err(|e| format!("写入用户 PATH 失败：{}", e))?;
    broadcast_env_change();
    Ok(true)
}

fn push_path_list(raw: &str, parts: &mut Vec<String>, seen: &mut HashSet<String>) {
    for p in raw.split(';') {
        let t = p.trim();
        if t.is_empty() {
            continue;
        }
        let key = t.trim_end_matches('\\').to_lowercase();
        if seen.insert(key) {
            parts.push(t.to_string());
        }
    }
}

/// 重新拼出当前进程的 PATH：系统 PATH + 用户 PATH（按新终端里的顺序），再补上父进程额外注入的条目。
/// 这样注册表里被清理/调整过的条目会立即反映到本进程，where.exe 立刻命中新装的工具或新切换的 JDK。
pub(crate) fn refresh_process_path() {
    let mut parts: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let sys = read_reg_path(HKEY_LOCAL_MACHINE, SYS_ENV_KEY);
    push_path_list(&expand_env(&sys), &mut parts, &mut seen);
    let user = read_reg_path(HKEY_CURRENT_USER, USER_ENV_KEY);
    push_path_list(&expand_env(&user), &mut parts, &mut seen);
    let cur = std::env::var("PATH").unwrap_or_default();
    push_path_list(&cur, &mut parts, &mut seen);
    std::env::set_var("PATH", parts.join(";"));
}

// ==================== 下载 / 解压 ====================

fn emit(app: &AppHandle, id: &str, phase: &str, message: &str, received: u64, total: u64) {
    let _ = app.emit(
        "tool-install",
        InstallEvent {
            id: id.to_string(),
            phase: phase.to_string(),
            message: message.to_string(),
            received,
            total,
        },
    );
}

fn is_canceled(app: &AppHandle, id: &str) -> bool {
    app.state::<ToolInstallState>()
        .canceled
        .lock()
        .map(|s| s.contains(id))
        .unwrap_or(false)
}

/// 流式计算文件 SHA256（大文件不整读进内存）
fn sha256_file(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| format!("读取下载文件失败：{}", e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("计算校验和失败：{}", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{:02x}", b)).collect())
}

fn head_total_size(url: &str) -> u64 {
    let mut cmd = Command::new("curl.exe");
    cmd.args(["-sIL", "--max-time", "12", "-A", "DevToolbox/1.0", url]);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = match cmd.output() {
        Ok(o) => o,
        Err(_) => return 0,
    };
    let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
    let mut total = 0u64;
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix("content-length:") {
            if let Ok(v) = rest.trim().parse::<u64>() {
                total = v;
            }
        }
    }
    total
}

fn curl_download(app: &AppHandle, id: &str, url: &str, dest: &Path, total: u64) -> Result<(), String> {
    let mut cmd = Command::new("curl.exe");
    cmd.args([
        "-L",
        "--fail",
        "--silent",
        "--show-error",
        "--retry",
        "2",
        "--retry-delay",
        "2",
        "-A",
        "DevToolbox/1.0",
        "-o",
        &dest.to_string_lossy(),
        url,
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("无法启动 curl.exe：{}", e))?;
    {
        if let Ok(mut pids) = app.state::<ToolInstallState>().pids.lock() {
            pids.insert(id.to_string(), child.id());
        }
    }

    let mut last_size = 0u64;
    let mut last_tick = Instant::now();
    let mut speed = 0f64;
    let mut last_emit = Instant::now() - Duration::from_secs(2);
    let exit_status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {}
            Err(_) => break None,
        }
        if is_canceled(app, id) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(dest);
            return Err(CANCELED.to_string());
        }
        let size = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(last_size);
        let now = Instant::now();
        let dt = now.duration_since(last_tick).as_secs_f64();
        if dt >= 0.25 {
            speed = (size as f64 - last_size as f64) / dt;
            last_size = size;
            last_tick = now;
        }
        if now.duration_since(last_emit) >= Duration::from_millis(350) {
            last_emit = now;
            emit(
                app,
                id,
                "downloading",
                &format!("正在下载 · {:.1} MB/s", speed.max(0.0) / 1048576.0),
                size,
                total,
            );
        }
        std::thread::sleep(Duration::from_millis(90));
    };

    let mut err_text = String::new();
    if let Some(mut err) = child.stderr.take() {
        use std::io::Read;
        let mut buf = Vec::new();
        let _ = err.read_to_end(&mut buf);
        err_text = String::from_utf8_lossy(&buf).trim().to_string();
    }
    if is_canceled(app, id) {
        let _ = std::fs::remove_file(dest);
        return Err(CANCELED.to_string());
    }
    match exit_status {
        Some(s) if s.success() => Ok(()),
        Some(s) => {
            let _ = std::fs::remove_file(dest);
            let brief = crate::util::safe_truncate(&err_text.replace(['\r', '\n'], " "), 140);
            Err(format!(
                "下载失败（curl 退出码 {}）{}",
                s.code().unwrap_or(-1),
                if brief.is_empty() {
                    String::new()
                } else {
                    format!("：{}", brief)
                }
            ))
        }
        None => {
            let _ = std::fs::remove_file(dest);
            Err("下载进程异常退出".to_string())
        }
    }
}

pub(crate) fn extract_archive(archive: &Path, dest: &Path) -> Result<(), String> {
    let mut cmd = Command::new("tar.exe");
    cmd.args([
        "-xf",
        &archive.to_string_lossy(),
        "-C",
        &dest.to_string_lossy(),
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().map_err(|e| format!("无法启动 tar.exe：{}", e))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(format!(
            "解压失败：{}",
            crate::util::safe_truncate(&err.replace(['\r', '\n'], " "), 160)
        ))
    }
}

/// PHP 解压后没有 php.ini 时，从 php.ini-development 复制一份并启用 Composer 常用的扩展。
/// 不启用这些扩展的话，php 能启动但 Composer 的 HTTPS 请求 / mbstring 处理会报错。
fn prepare_php_ini(root: &Path) -> bool {
    let ini = root.join("php.ini");
    if ini.is_file() {
        return false;
    }
    let dev = root.join("php.ini-development");
    let Ok(text) = std::fs::read_to_string(&dev) else {
        return false;
    };
    let enable = [
        "extension_dir",
        "extension=curl",
        "extension=fileinfo",
        "extension=mbstring",
        "extension=openssl",
        "extension=pdo_mysql",
        "extension=pdo_sqlite",
        "extension=sqlite3",
        "extension=zip",
    ];
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let mut replaced: Option<&str> = None;
        for key in enable {
            if key == "extension_dir" {
                // 形如：;extension_dir = "ext"
                if trimmed.eq_ignore_ascii_case(";extension_dir = \"ext\"")
                    || trimmed.eq_ignore_ascii_case("; extension_dir = \"ext\"")
                    || trimmed.eq_ignore_ascii_case(";extension_dir=\"ext\"")
                {
                    replaced = Some("extension_dir = \"ext\"");
                    break;
                }
            } else if trimmed.eq_ignore_ascii_case(&format!(";{}", key)) {
                replaced = Some(key);
                break;
            }
        }
        match replaced {
            Some(v) => out.push(v.to_string()),
            None => out.push(line.to_string()),
        }
    }
    if out.iter().any(|l| l.trim().eq_ignore_ascii_case("extension_dir = \"ext\"")) {
        // 已启用
    } else {
        out.insert(0, "extension_dir = \"ext\"".to_string());
    }
    std::fs::write(&ini, out.join("\r\n")).is_ok()
}

fn find_file(root: &Path, name: &str) -> Option<PathBuf> {
    let mut queue: std::collections::VecDeque<PathBuf> = std::collections::VecDeque::new();
    queue.push_back(root.to_path_buf());
    let mut guard = 0usize;
    while let Some(dir) = queue.pop_front() {
        guard += 1;
        if guard > 6000 {
            break;
        }
        let rd = match std::fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let ft = match entry.file_type() {
                Ok(t) => t,
                Err(_) => continue,
            };
            if ft.is_dir() {
                queue.push_back(p);
            } else if let Some(fname) = p.file_name().and_then(|s| s.to_str()) {
                if fname.eq_ignore_ascii_case(name) {
                    return Some(p);
                }
            }
        }
    }
    None
}

// ==================== 安装流程 ====================

fn run_install(app: &AppHandle, id: &str, recipe: &Recipe) -> Result<String, String> {
    if recipe.method == "winget" {
        return winget_flow(app, id, recipe);
    }

    emit(app, id, "resolving", "正在解析最新版本…", 0, 0);
    let source = match recipe.resolver.as_ref() {
        Some(Resolver::Static { url, file }) => Source::new(*url, *file),
        Some(Resolver::Fn(f)) => f()?,
        None => return Err("该工具缺少下载源".to_string()),
    };
    if is_canceled(app, id) {
        return Err(CANCELED.to_string());
    }

    let root_dir = tools_root().join(id);
    let dl_dir = downloads_dir();
    std::fs::create_dir_all(&dl_dir).map_err(|e| format!("创建下载目录失败：{}", e))?;
    let archive = crate::guard::ensure_within_roots(
        &dl_dir.join(&source.file).to_string_lossy(),
        &[dl_dir.clone()],
    )?;
    let _ = std::fs::remove_file(&archive);

    let total = head_total_size(&source.url);
    emit(
        app,
        id,
        "downloading",
        &format!("正在从{}下载 {}", recipe.source, source.file),
        0,
        total,
    );
    curl_download(app, id, &source.url, &archive, total)?;

    // 镜像能提供 SHA256 时强制校验；不匹配说明文件被篡改或镜像异常，直接删除
    if let Some(expected) = source.sha256.as_deref() {
        let actual = sha256_file(&archive)?;
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = std::fs::remove_file(&archive);
            return Err(format!(
                "下载文件 SHA256 校验失败，已删除（期望 {}，实际 {}）。请重试或更换下载源。",
                crate::util::safe_truncate(expected, 16),
                crate::util::safe_truncate(&actual, 16)
            ));
        }
    }

    emit(app, id, "extracting", "下载完成，正在解压…", 0, 0);
    if root_dir.exists() {
        std::fs::remove_dir_all(&root_dir)
            .map_err(|e| format!("清理旧的安装目录失败（文件可能被占用）：{}", e))?;
    }
    std::fs::create_dir_all(&root_dir).map_err(|e| format!("创建安装目录失败：{}", e))?;

    let (path_dir, done_msg) = if recipe.phar {
        let dest = root_dir.join("composer.phar");
        std::fs::copy(&archive, &dest).map_err(|e| format!("保存 composer.phar 失败：{}", e))?;
        let bat = "@echo off\r\nphp \"%~dp0composer.phar\" %*\r\n";
        std::fs::write(root_dir.join("composer.bat"), bat)
            .map_err(|e| format!("写入 composer.bat 失败：{}", e))?;
        let msg = if where_exe("php").is_some() {
            format!("已安装到 {}", root_dir.display())
        } else {
            format!(
                "已安装到 {}，但本机未检测到 PHP，需安装 PHP 后才能运行 Composer",
                root_dir.display()
            )
        };
        (root_dir.clone(), msg)
    } else {
        extract_archive(&archive, &root_dir)?;
        let found = find_file(&root_dir, recipe.target).ok_or_else(|| {
            format!(
                "解压完成但未找到 {}，请检查 {}",
                recipe.target,
                root_dir.display()
            )
        })?;
        let dir = found
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| root_dir.clone());
        let mut done = format!("已安装到 {}", root_dir.display());
        if id == "php" && prepare_php_ini(&root_dir) {
            done.push_str("，已生成 php.ini 并启用 curl / mbstring / openssl 等常用扩展");
        }
        (dir, done)
    };

    // 解压产物的实际 PATH 目录必须仍在 DevToolbox 自己的 tools 目录内
    let path_dir = crate::guard::ensure_within_roots(
        &path_dir.to_string_lossy(),
        &[tools_root()],
    )?;
    emit(app, id, "configuring", "正在写入当前用户的 PATH…", 0, 0);
    let added = add_user_path(&path_dir)?;
    refresh_process_path();
    let _ = std::fs::remove_file(&archive);

    Ok(if added {
        done_msg
    } else {
        format!("{}（PATH 中已存在）", done_msg)
    })
}

fn winget_flow(app: &AppHandle, id: &str, recipe: &Recipe) -> Result<String, String> {
    if where_exe("winget").is_none() {
        return Err("未检测到 winget，请先在「下载中心」确认系统已安装应用安装程序".to_string());
    }
    emit(
        app,
        id,
        "downloading",
        &format!(
            "正在通过 winget 从官方源安装 {}（大体积安装包需要数分钟，期间可能弹出管理员授权窗口）",
            recipe.winget_id
        ),
        0,
        0,
    );
    let mut cmd = Command::new("winget");
    let mut args: Vec<&str> = vec![
        "install",
        "--id",
        recipe.winget_id,
        "-e",
        "--silent",
        "--accept-package-agreements",
        "--accept-source-agreements",
        "--disable-interactivity",
    ];
    if let Some(ov) = recipe.winget_override {
        args.push("--override");
        args.push(ov);
    }
    cmd.args(&args)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("无法启动 winget：{}", e))?;
    {
        if let Ok(mut pids) = app.state::<ToolInstallState>().pids.lock() {
            pids.insert(id.to_string(), child.id());
        }
    }

    let start = Instant::now();
    let mut last_emit = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.code().unwrap_or(-1),
            Ok(None) => {}
            Err(e) => return Err(format!("等待 winget 失败：{}", e)),
        }
        if is_canceled(app, id) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CANCELED.to_string());
        }
        if last_emit.elapsed() >= Duration::from_secs(12) {
            last_emit = Instant::now();
            emit(
                app,
                id,
                "downloading",
                &format!(
                    "winget 正在安装 {}（已等待 {} 秒）…",
                    recipe.winget_id,
                    start.elapsed().as_secs()
                ),
                0,
                0,
            );
        }
        std::thread::sleep(Duration::from_millis(300));
    };

    refresh_process_path();
    if code == 0 || code == 3010 {
        Ok(format!(
            "已通过 winget 安装 {}，新开终端后生效（部分软件需要重启系统）",
            recipe.winget_id
        ))
    } else if code == -1978335189 {
        Ok(format!("{} 已安装且为最新版本", recipe.winget_id))
    } else {
        Err(format!(
            "winget 安装未成功（退出码 {}），可稍后重试或到「下载中心」手动安装",
            code
        ))
    }
}

// ==================== Tauri 命令 ====================

#[tauri::command]
pub fn install_tool(app: AppHandle, state: State<'_, ToolInstallState>, id: String) -> Result<String, String> {
    let recipe = recipe_for(&id).ok_or_else(|| "该工具暂不支持一键安装".to_string())?;
    {
        let mut running = state.running.lock().map_err(|_| "状态锁定失败".to_string())?;
        if running.contains(&id) {
            return Err("该工具正在安装中".to_string());
        }
        running.insert(id.clone());
    }
    let app_clone = app.clone();
    let id_clone = id.clone();
    std::thread::spawn(move || {
        let result = run_install(&app_clone, &id_clone, &recipe);
        {
            let st = app_clone.state::<ToolInstallState>();
            if let Ok(mut r) = st.running.lock() {
                r.remove(&id_clone);
            }
            if let Ok(mut m) = st.pids.lock() {
                m.remove(&id_clone);
            }
            if let Ok(mut c) = st.canceled.lock() {
                c.remove(&id_clone);
            };
        }
        match result {
            Ok(msg) => emit(&app_clone, &id_clone, "done", &msg, 0, 0),
            Err(e) if e == CANCELED => emit(&app_clone, &id_clone, "canceled", "已取消安装", 0, 0),
            Err(e) => emit(&app_clone, &id_clone, "error", &e, 0, 0),
        }
    });
    Ok(format!("已开始安装 {}", id))
}

#[tauri::command]
pub fn cancel_tool_install(state: State<'_, ToolInstallState>, id: String) -> Result<(), String> {
    let pid = {
        let map = state.pids.lock().map_err(|_| "状态锁定失败".to_string())?;
        map.get(&id).copied()
    };
    let Some(pid) = pid else {
        return Err("当前没有可取消的安装任务".to_string());
    };
    if let Ok(mut set) = state.canceled.lock() {
        set.insert(id);
    }
    crate::util::run_shell(&format!("taskkill /F /T /PID {}", pid), Duration::from_secs(5))
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 手动联调（需联网）：`cargo test resolve_sources -- --ignored --nocapture`
    #[test]
    #[ignore = "联网测试，默认不跑；手动运行 cargo test resolve_sources -- --ignored --nocapture"]
    fn resolve_sources() {
        let list: Vec<(&str, fn() -> Result<Source, String>)> = vec![
            ("deno", resolve_deno),
            ("bun", resolve_bun),
            ("yarn", resolve_yarn),
            ("cmake", resolve_cmake),
            ("ninja", resolve_ninja),
            ("gradle", resolve_gradle),
            ("maven", resolve_maven),
            ("php", resolve_php),
            ("nginx", resolve_nginx),
        ];
        for (name, f) in list {
            match f() {
                Ok(src) => {
                    let total = head_total_size(&src.url);
                    println!(
                        "{name}: {} [{}] size={} sha256={}",
                        src.url,
                        src.file,
                        total,
                        src.sha256.as_deref().map(|s| crate::util::safe_truncate(s, 16)).unwrap_or_else(|| "未提供".into())
                    );
                    assert!(total > 0, "{name} 下载地址无 content-length：{}", src.url);
                }
                Err(e) => panic!("{name} 解析失败：{e}"),
            }
        }
    }

    #[test]
    fn sha256_file_known_vector() {
        // "abc" 的标准 SHA-256
        let path = std::env::temp_dir().join(format!(
            "devtoolbox-sha256-test-{}.txt",
            std::process::id()
        ));
        std::fs::write(&path, b"abc").unwrap();
        let got = sha256_file(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            got.unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}