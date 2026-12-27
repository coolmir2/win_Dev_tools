use crate::util::{shell_open, CREATE_NO_WINDOW};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

/// 允许通过 winget 安装的包 ID 白名单（对应工具总览与下载中心内置清单）
const WINGET_IDS: &[&str] = &[
    "OpenJS.NodeJS.LTS", "pnpm.pnpm", "Python.Python.3.12", "Python.Python.3.13",
    "GoLang.Go", "Rustlang.Rustup", "Microsoft.DotNet.SDK.8",
    "EclipseAdoptium.Temurin.21.JDK", "Microsoft.VisualStudioCode",
    "Microsoft.WindowsTerminal", "Microsoft.PowerShell", "Notepad++.Notepad++",
    "voidtools.Everything", "Docker.DockerDesktop", "Oracle.MySQL",
    "PostgreSQL.PostgreSQL.16", "PostgreSQL.PostgreSQL.18", "dbeaver.dbeaver",
    "DBeaver.DBeaver.Community",
    "Redis.Redis", "Git.Git", "7zip.7zip", "Postman.Postman",
    "astral-sh.uv", "Gyan.FFmpeg", "cURL.cURL",
    "LLVM.LLVM", "Microsoft.VisualStudio.2022.BuildTools",
    "CoreyButler.NVMforWindows", "Schniz.fnm",
    "Google.AndroidStudio", "Google.PlatformTools",
];

#[derive(Default)]
pub struct DownloadState {
    pub pids: Mutex<HashMap<String, u32>>,
    pub canceled: Mutex<HashSet<String>>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ProgressPayload {
    id: String,
    file_name: String,
    received: u64,
    total: u64,
    state: String,
    message: String,
}

fn head_total_size(url: &str) -> u64 {
    let mut cmd = std::process::Command::new("curl.exe");
    cmd.args(["-sIL", "--max-time", "10", url]);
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
        if let Some(rest) = line.strip_prefix("content-length:") {
            if let Ok(v) = rest.trim().parse::<u64>() {
                total = v;
            }
        }
    }
    total
}

fn unique_target(dir: &std::path::Path, file_name: &str) -> std::path::PathBuf {
    let mut target = dir.join(file_name);
    if !target.exists() {
        return target;
    }
    let p = std::path::Path::new(file_name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = p.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    let mut i = 1;
    loop {
        let name = format!("{} ({}){}", stem, i, ext);
        target = dir.join(name);
        if !target.exists() {
            return target;
        }
        i += 1;
        if i > 999 {
            return target;
        }
    }
}

#[tauri::command]
pub fn start_download(
    app: AppHandle,
    url: String,
    file_name: String,
    dir: String,
) -> Result<String, String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("仅支持 http / https 链接".into());
    }
    let safe_name = file_name.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_");
    if safe_name.trim().is_empty() || safe_name.contains("..") {
        return Err("文件名无效".into());
    }
    let dir_path = crate::guard::ensure_safe_write_dir(&dir)?;
    std::fs::create_dir_all(&dir_path).map_err(|e| format!("创建目录失败：{}", e))?;

    let id = format!("dl-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    let final_path = unique_target(&dir_path, &safe_name);
    let tmp_path = final_path.with_extension(format!(
        "{}.part",
        final_path.extension().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
    ));
    let total = head_total_size(&url);

    let id_clone = id.clone();
    let app_clone = app.clone();
    let url_clone = url.clone();
    let name_clone = safe_name.clone();

    std::thread::spawn(move || {
        let mut cmd = std::process::Command::new("curl.exe");
        cmd.args([
            "-L",
            "--fail",
            "--silent",
            "--show-error",
            "--retry",
            "2",
            "-o",
            &tmp_path.to_string_lossy().to_string(),
            &url_clone,
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = app_clone.emit(
                    "download-progress",
                    ProgressPayload {
                        id: id_clone,
                        file_name: name_clone,
                        received: 0,
                        total,
                        state: "error".into(),
                        message: format!("无法启动 curl：{}", e),
                    },
                );
                return;
            }
        };
        let pid = child.id();
        {
            let state = app_clone.state::<DownloadState>();
            if let Ok(mut map) = state.pids.lock() {
                map.insert(id_clone.clone(), pid);
            };
        }

        let mut last_size = 0u64;
        let mut last_tick = Instant::now();
        let mut speed = 0f64;

        let mut exit_ok = false;
        loop {
            match child.try_wait() {
                Ok(Some(s)) => {
                    exit_ok = s.success();
                    break;
                }
                Ok(None) => {}
                Err(_) => break,
            }
            let size = std::fs::metadata(&tmp_path).map(|m| m.len()).unwrap_or(last_size);
            let now = Instant::now();
            let dt = now.duration_since(last_tick).as_secs_f64();
            if dt >= 0.2 {
                speed = (size as f64 - last_size as f64) / dt;
                last_size = size;
                last_tick = now;
            }
            let _ = app_clone.emit(
                "download-progress",
                ProgressPayload {
                    id: id_clone.clone(),
                    file_name: name_clone.clone(),
                    received: size,
                    total,
                    state: "running".into(),
                    message: format!("{:.1} MB/s", speed / 1024.0 / 1024.0),
                },
            );
            std::thread::sleep(Duration::from_millis(400));
        }

        let status_ok = exit_ok;
        let mut canceled = false;
        {
            let state = app_clone.state::<DownloadState>();
            if let Ok(mut set) = state.canceled.lock() {
                canceled = set.remove(&id_clone);
            };
            if let Ok(mut map) = state.pids.lock() {
                map.remove(&id_clone);
            };
        }

        if canceled {
            let _ = std::fs::remove_file(&tmp_path);
            let _ = app_clone.emit(
                "download-progress",
                ProgressPayload {
                    id: id_clone,
                    file_name: name_clone,
                    received: 0,
                    total,
                    state: "canceled".into(),
                    message: "已取消".into(),
                },
            );
            return;
        }

        if status_ok {
            match std::fs::rename(&tmp_path, &final_path) {
                Ok(_) => {
                    let _ = app_clone.emit(
                        "download-progress",
                        ProgressPayload {
                            id: id_clone,
                            file_name: name_clone,
                            received: std::fs::metadata(&final_path).map(|m| m.len()).unwrap_or(0),
                            total,
                            state: "done".into(),
                            message: final_path.to_string_lossy().to_string(),
                        },
                    );
                }
                Err(e) => {
                    let _ = app_clone.emit(
                        "download-progress",
                        ProgressPayload {
                            id: id_clone,
                            file_name: name_clone,
                            received: 0,
                            total,
                            state: "error".into(),
                            message: format!("保存文件失败：{}", e),
                        },
                    );
                }
            }
        } else {
            let _ = std::fs::remove_file(&tmp_path);
            let _ = app_clone.emit(
                "download-progress",
                ProgressPayload {
                    id: id_clone,
                    file_name: name_clone,
                    received: 0,
                    total,
                    state: "error".into(),
                    message: "下载失败：网络不可达或链接已失效".into(),
                },
            );
        }
    });

    Ok(id)
}

#[tauri::command]
pub fn cancel_download(state: State<'_, DownloadState>, id: String) -> Result<(), String> {
    let pid = {
        let map = state.pids.lock().map_err(|_| "状态锁定失败".to_string())?;
        map.get(&id).copied()
    };
    if let Some(pid) = pid {
        if let Ok(mut set) = state.canceled.lock() {
            set.insert(id);
        }
        let _ = crate::util::run_shell(
            &format!("taskkill /F /T /PID {}", pid),
            Duration::from_secs(5),
        );
        Ok(())
    } else {
        Err("任务不存在或已结束".into())
    }
}

#[tauri::command]
pub fn default_download_dir() -> String {
    crate::util::downloads_dir().to_string_lossy().to_string()
}

#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("仅支持 http / https 链接".into());
    }
    shell_open(&url)
}

#[tauri::command]
pub fn open_folder(path: String) -> Result<(), String> {
    let p = crate::guard::normalize_path(&crate::util::expand_env(&path))?;
    if !p.exists() {
        return Err(format!("目录不存在：{}", p.display()));
    }
    shell_open(&p.to_string_lossy())
}

#[tauri::command]
pub fn reveal_in_explorer(path: String) -> Result<(), String> {
    let p = crate::guard::normalize_path(&crate::util::expand_env(&path))?;
    if p.is_file() {
        std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", p.to_string_lossy()))
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("打开资源管理器失败：{}", e))
    } else {
        open_folder(path)
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct WingetLog {
    id: String,
    name: String,
    line: String,
    state: String, // running | done | error
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EditorDownload {
    url: String,
    file_name: String,
    version: String,
    source: String,
}

fn last_url_segment(url: &str) -> String {
    url.split('?')
        .next()
        .unwrap_or(url)
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_string()
}

fn effective_url(url: &str) -> Result<String, String> {
    let mut cmd = std::process::Command::new("curl.exe");
    cmd.args(["-sIL", "--max-time", "20", "-o", "NUL", "-w", "%{url_effective}", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("无法运行 curl.exe：{}", e))?;
    if !out.status.success() {
        return Err("获取最新版本失败：网络不可达或接口异常".into());
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.starts_with("http://") || s.starts_with("https://") {
        Ok(s)
    } else {
        Err("获取最新版本失败：未返回有效下载地址".into())
    }
}

fn parse_json(text: &str, what: &str) -> Result<serde_json::Value, String> {
    serde_json::from_str(text).map_err(|_| format!("解析 {} 返回内容失败", what))
}

fn jetbrains_release(code: &str, what: &str) -> Result<EditorDownload, String> {
    let api = format!(
        "https://data.services.jetbrains.com/products/releases?code={}&latest=true&type=release",
        code
    );
    let txt = crate::toolinstall::curl_text(&api, 25)?;
    let v = parse_json(&txt, what)?;
    let rel = v
        .get(code)
        .and_then(|a| a.get(0))
        .ok_or_else(|| format!("{} 未返回可用版本", what))?;
    let url = rel
        .pointer("/downloads/windows/link")
        .and_then(|x| x.as_str())
        .ok_or_else(|| format!("{} 未提供 Windows 安装包", what))?
        .to_string();
    if !url.starts_with("https://") {
        return Err(format!("{} 安装包地址无效", what));
    }
    let version = rel
        .get("version")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let mut file_name = last_url_segment(&url);
    if file_name.is_empty() {
        file_name = format!("{}-{}.exe", code.to_lowercase(), version);
    }
    Ok(EditorDownload {
        url,
        file_name,
        version,
        source: "JetBrains 官方源".into(),
    })
}

/// 解析常用编辑器的最新官方安装包地址（只返回地址，不执行安装）
#[tauri::command]
pub fn resolve_editor_download(key: String) -> Result<EditorDownload, String> {
    match key.as_str() {
        "vscode" => {
            let txt = crate::toolinstall::curl_text(
                "https://update.code.visualstudio.com/api/update/win32-x64-user/stable/latest",
                20,
            )?;
            let v = parse_json(&txt, "VS Code")?;
            let url = v
                .get("url")
                .and_then(|x| x.as_str())
                .ok_or("VS Code 未返回下载地址")?
                .to_string();
            if !url.starts_with("https://") {
                return Err("VS Code 下载地址无效".into());
            }
            let version = v
                .get("productVersion")
                .or_else(|| v.get("name"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let ver_tag = if version.is_empty() { "latest".to_string() } else { version.clone() };
            Ok(EditorDownload {
                url,
                file_name: format!("VSCodeUserSetup-x64-{}.exe", ver_tag),
                version,
                source: "微软官方源".into(),
            })
        }
        "hbuilderx" => {
            let txt = crate::toolinstall::curl_text(
                "https://download1.dcloud.net.cn/hbuilderx/release.json",
                20,
            )?;
            let v = parse_json(&txt, "HBuilderX")?;
            let version = v
                .get("version")
                .and_then(|x| x.as_str())
                .ok_or("HBuilderX 未返回版本号")?
                .to_string();
            let files = v
                .get("files")
                .and_then(|x| x.as_array())
                .ok_or("HBuilderX 未返回下载列表")?;
            let win = files
                .iter()
                .find(|f| f.get("code").and_then(|x| x.as_str()) == Some("win_simple"))
                .ok_or("HBuilderX 未提供 Windows 安装包")?;
            let url = win
                .get("path")
                .and_then(|x| x.as_str())
                .ok_or("HBuilderX 安装包地址为空")?
                .to_string();
            if !url.starts_with("https://") {
                return Err("HBuilderX 下载地址无效".into());
            }
            let mut file_name = last_url_segment(&url);
            if !file_name.to_lowercase().ends_with(".zip") {
                file_name = format!("HBuilderX.{}.zip", version);
            }
            Ok(EditorDownload {
                url,
                file_name,
                version,
                source: "DCloud 官方 CDN（国内）".into(),
            })
        }
        "wechat" => {
            let url = effective_url(
                "https://servicewechat.com/wxa-dev-logic/download_redirect?type=x64&from=mpwiki&download_version=stable&version_type=1",
            )?;
            let mut file_name = last_url_segment(&url);
            if !file_name.starts_with("wechat_devtools_") || !file_name.to_lowercase().ends_with(".exe") {
                file_name = "wechat_devtools_stable_x64.exe".into();
            }
            let version = file_name
                .trim_start_matches("wechat_devtools_")
                .split("_win32")
                .next()
                .unwrap_or("")
                .to_string();
            Ok(EditorDownload {
                url,
                file_name,
                version,
                source: "腾讯官方 CDN（国内）".into(),
            })
        }
        "trae" => Ok(EditorDownload {
            url: "https://lf-cdn.trae.com.cn/obj/trae-com-cn/pkg/app/releases/stable/2.3.102387/win32/TRAE_CN-Setup-x64.exe".into(),
            file_name: "TRAE_CN-Setup-x64-3.4.18.exe".into(),
            version: "3.4.18".into(),
            source: "字节官方 CDN（国内）".into(),
        }),
        "cursor" => {
            let txt = crate::toolinstall::curl_text(
                "https://cursor.com/api/download?platform=win32-x64-user&releaseTrack=stable",
                20,
            )?;
            let v = parse_json(&txt, "Cursor")?;
            let url = v
                .get("downloadUrl")
                .and_then(|x| x.as_str())
                .ok_or("Cursor 未返回下载地址")?
                .to_string();
            if !url.starts_with("https://") {
                return Err("Cursor 下载地址无效".into());
            }
            let version = v
                .get("version")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let ver_tag = if version.is_empty() { "latest".to_string() } else { version.clone() };
            Ok(EditorDownload {
                url,
                file_name: format!("CursorUserSetup-x64-{}.exe", ver_tag),
                version,
                source: "Cursor 官方源".into(),
            })
        }
        "sublime" => {
            let html = crate::toolinstall::curl_text("https://www.sublimetext.com/download", 25)?;
            let idx = html.find("Build ").ok_or("解析 Sublime Text 版本失败")?;
            let build: String = html[idx + 6..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .take(4)
                .collect();
            if build.len() != 4 {
                return Err("解析 Sublime Text 版本失败".into());
            }
            let url = format!(
                "https://download.sublimetext.com/sublime_text_build_{}_x64_setup.exe",
                build
            );
            Ok(EditorDownload {
                url,
                file_name: format!("sublime_text_build_{}_x64_setup.exe", build),
                version: build,
                source: "Sublime HQ 官方源".into(),
            })
        }
        "idea" => jetbrains_release("IIC", "IntelliJ IDEA 社区版"),
        "toolbox" => jetbrains_release("TBA", "JetBrains Toolbox"),
        "androidstudio" => resolve_android_studio(),
        _ => Err("未知的编辑器类型".into()),
    }
}

/// 从 Android Studio 下载页 HTML 中解析 Windows 安装包的直链与版本号
fn parse_android_studio_link(html: &str) -> Option<(String, String)> {
    const PREFIX: &str = "android-studio-";
    const SUFFIX: &str = "-windows.exe";

    // 1) 优先取页面里完整的 https 直链
    let mut from = 0usize;
    while let Some(rel) = html[from..].find(SUFFIX) {
        let end = from + rel + SUFFIX.len();
        let start = html[..end]
            .rfind(|c: char| matches!(c, '"' | '\'' | ' ' | '<' | '>' | '(' | ')' | '\n' | '\r' | '\t'))
            .map(|i| i + 1)
            .unwrap_or(0);
        let raw = &html[start..end];
        let url = if raw.starts_with("https://") {
            raw.to_string()
        } else if raw.starts_with("//") {
            format!("https:{}", raw)
        } else {
            String::new()
        };
        if !url.is_empty() {
            if let Some(vp) = url.rfind(PREFIX) {
                let ver = url[vp + PREFIX.len()..url.len() - SUFFIX.len()].to_string();
                if !ver.is_empty() && ver.chars().next().map_or(false, |c| c.is_ascii_digit()) {
                    return Some((url, ver));
                }
            }
        }
        from = end;
    }

    // 2) 兜底：页面只暴露了文件名，按 Google 固定的 CDN 路径拼接
    let mut from = 0usize;
    while let Some(pos) = html[from..].find(PREFIX) {
        let rest = &html[from + pos + PREFIX.len()..];
        if let Some(e) = rest.find(SUFFIX) {
            let ver = &rest[..e];
            let plausible = !ver.is_empty()
                && ver.len() <= 40
                && ver.chars().next().map_or(false, |c| c.is_ascii_digit())
                && ver.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
            if plausible {
                let url = format!(
                    "https://redirector.gvt1.com/edgedl/android/studio/install/{}/android-studio-{}-windows.exe",
                    ver, ver
                );
                return Some((url, ver.to_string()));
            }
        }
        from += pos + PREFIX.len();
    }
    None
}

fn resolve_android_studio() -> Result<EditorDownload, String> {
    let html = crate::toolinstall::curl_text("https://developer.android.com/studio", 25)?;
    let (url, version) = parse_android_studio_link(&html)
        .ok_or("未能从 Android Studio 官网解析出 Windows 安装包地址，请点击「官网」手动下载")?;
    Ok(EditorDownload {
        url,
        file_name: format!("android-studio-{}-windows.exe", version),
        version,
        source: "Google 官方源".into(),
    })
}

#[tauri::command]
pub fn winget_available() -> bool {
    crate::util::where_exe("winget").is_some()
}

#[tauri::command]
pub fn winget_install(app: AppHandle, id: String, name: String) -> Result<String, String> {
    crate::guard::ensure_enum(&id, WINGET_IDS, "winget 包 ID")?;
    if crate::util::where_exe("winget").is_none() {
        return Err("未检测到 winget，请先在 Microsoft Store 安装「应用安装程序」".into());
    }
    let id_clone = id.clone();
    let name_clone = name.clone();
    std::thread::spawn(move || {
        use std::io::BufRead;
        let mut cmd = std::process::Command::new("winget");
        let mut args: Vec<String> = vec![
            "install".into(),
            "--id".into(),
            id_clone.clone(),
            "-e".into(),
            "--accept-package-agreements".into(),
            "--accept-source-agreements".into(),
        ];
        // VS Build Tools 必须指定 C++ 工作负载，否则只会装上空壳
        if id_clone == "Microsoft.VisualStudio.2022.BuildTools" {
            args.push("--override".into());
            args.push(
                "--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
                    .into(),
            );
        }
        cmd.args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = app.emit(
                    "winget-log",
                    WingetLog {
                        id: id_clone,
                        name: name_clone,
                        line: format!("无法启动 winget：{}", e),
                        state: "error".into(),
                    },
                );
                return;
            }
        };

        if let Some(err) = child.stderr.take() {
            let app_e = app.clone();
            let id_e = id_clone.clone();
            let name_e = name_clone.clone();
            std::thread::spawn(move || {
                let reader = std::io::BufReader::new(err);
                for line in reader.lines().map_while(Result::ok) {
                    let _ = app_e.emit(
                        "winget-log",
                        WingetLog {
                            id: id_e.clone(),
                            name: name_e.clone(),
                            line,
                            state: "running".into(),
                        },
                    );
                }
            });
        }

        if let Some(out) = child.stdout.take() {
            let reader = std::io::BufReader::new(out);
            for line in reader.lines().map_while(Result::ok) {
                let _ = app.emit(
                    "winget-log",
                    WingetLog {
                        id: id_clone.clone(),
                        name: name_clone.clone(),
                        line,
                        state: "running".into(),
                    },
                );
            }
        }

        let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
        let _ = app.emit(
            "winget-log",
            WingetLog {
                id: id_clone,
                name: name_clone,
                line: if code == 0 {
                    "安装完成".to_string()
                } else {
                    format!("安装结束，退出码 {}", code)
                },
                state: if code == 0 { "done".into() } else { "error".into() },
            },
        );
    });
    Ok(format!("已开始用 winget 安装 {}", name))
}

#[cfg(test)]
mod tests {
    use super::parse_android_studio_link;

    #[test]
    fn parses_full_android_studio_url() {
        let html = r#"<a href="https://redirector.gvt1.com/edgedl/android/studio/install/2025.1.1.11/android-studio-2025.1.1.11-windows.exe">下载</a>"#;
        let (url, ver) = parse_android_studio_link(html).unwrap();
        assert_eq!(ver, "2025.1.1.11");
        assert_eq!(
            url,
            "https://redirector.gvt1.com/edgedl/android/studio/install/2025.1.1.11/android-studio-2025.1.1.11-windows.exe"
        );
    }

    #[test]
    fn parses_bare_android_studio_file_name() {
        let html = r#"<script>downloadFile('android-studio-2024.3.2.14-windows.exe')</script>"#;
        let (url, ver) = parse_android_studio_link(html).unwrap();
        assert_eq!(ver, "2024.3.2.14");
        assert_eq!(
            url,
            "https://redirector.gvt1.com/edgedl/android/studio/install/2024.3.2.14/android-studio-2024.3.2.14-windows.exe"
        );
    }

    #[test]
    fn ignores_unrelated_page() {
        assert!(parse_android_studio_link("<html><body>no download here</body></html>").is_none());
    }
}
