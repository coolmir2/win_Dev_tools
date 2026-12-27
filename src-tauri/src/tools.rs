use crate::util::{run_capture, run_cmdline, where_exe};
use serde::Serialize;
use std::time::Duration;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ToolItem {
    pub id: String,
    pub name: String,
    pub category: String,
    pub command: String,
    pub path: Option<String>,
    pub version: String,
    pub status: String, // ok | warn | missing
    pub hint: String,
    pub homepage: String,
    /// 一键安装信息：None 表示该工具暂无安装源
    pub install: Option<crate::toolinstall::InstallMeta>,
}

struct ToolDef {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    cmd: &'static str,
    args: &'static [&'static str],
    homepage: &'static str,
    hint: &'static str,
}

const TOOLS: &[ToolDef] = &[
    ToolDef { id: "node", name: "Node.js", category: "运行时", cmd: "node", args: &["-v"], homepage: "https://nodejs.org/zh-cn", hint: "前端运行时，Tauri / Vue 开发基础" },
    ToolDef { id: "deno", name: "Deno", category: "运行时", cmd: "deno", args: &["--version"], homepage: "https://deno.com/", hint: "现代 JS/TS 运行时" },
    ToolDef { id: "bun", name: "Bun", category: "运行时", cmd: "bun", args: &["--version"], homepage: "https://bun.sh/", hint: "一体化 JS 运行时与包管理器" },
    ToolDef { id: "python", name: "Python", category: "运行时", cmd: "python", args: &["--version"], homepage: "https://www.python.org/", hint: "脚本与自动化首选语言" },
    ToolDef { id: "java", name: "Java (JDK)", category: "运行时", cmd: "java", args: &["-version"], homepage: "https://adoptium.net/zh-CN/", hint: "JVM 运行时，注意 JAVA_HOME" },
    ToolDef { id: "dotnet", name: ".NET SDK", category: "运行时", cmd: "dotnet", args: &["--list-sdks"], homepage: "https://dotnet.microsoft.com/zh-cn/download", hint: "C# / .NET 桌面与服务端开发" },
    ToolDef { id: "go", name: "Go", category: "运行时", cmd: "go", args: &["version"], homepage: "https://go.dev/dl/", hint: "编译型后端语言，注意 GOPATH" },
    ToolDef { id: "php", name: "PHP", category: "运行时", cmd: "php", args: &["-v"], homepage: "https://windows.php.net/", hint: "PHP 运行时，Composer 依赖它" },
    ToolDef { id: "node_npm", name: "npm", category: "包管理器", cmd: "npm", args: &["-v"], homepage: "https://www.npmjs.com/", hint: "Node 自带，建议配置国内镜像" },
    ToolDef { id: "pnpm", name: "pnpm", category: "包管理器", cmd: "pnpm", args: &["-v"], homepage: "https://pnpm.io/zh/", hint: "磁盘占用小的包管理器" },
    ToolDef { id: "yarn", name: "Yarn", category: "包管理器", cmd: "yarn", args: &["-v"], homepage: "https://yarnpkg.com/", hint: "经典包管理器" },
    ToolDef { id: "pip", name: "pip", category: "包管理器", cmd: "pip", args: &["--version"], homepage: "https://pypi.org/", hint: "Python 包管理，建议配置国内镜像" },
    ToolDef { id: "uv", name: "uv", category: "包管理器", cmd: "uv", args: &["--version"], homepage: "https://docs.astral.sh/uv/", hint: "极快的 Python 包与环境管理" },
    ToolDef { id: "composer", name: "Composer", category: "包管理器", cmd: "composer", args: &["--version"], homepage: "https://getcomposer.org/", hint: "PHP 依赖管理" },
    ToolDef { id: "nvm", name: "nvm-windows", category: "包管理器", cmd: "nvm", args: &["version"], homepage: "https://github.com/coreybutler/nvm-windows", hint: "Node.js 多版本管理（nvm use 切换）" },
    ToolDef { id: "fnm", name: "fnm", category: "包管理器", cmd: "fnm", args: &["--version"], homepage: "https://github.com/Schniz/fnm", hint: "轻量 Node.js 多版本管理器" },
    ToolDef { id: "git", name: "Git", category: "构建与版本控制", cmd: "git", args: &["--version"], homepage: "https://git-scm.com/", hint: "版本控制，注意换行符与代理设置" },
    ToolDef { id: "cmake", name: "CMake", category: "构建与版本控制", cmd: "cmake", args: &["--version"], homepage: "https://cmake.org/download/", hint: "C/C++ 构建系统" },
    ToolDef { id: "ninja", name: "Ninja", category: "构建与版本控制", cmd: "ninja", args: &["--version"], homepage: "https://github.com/ninja-build/ninja", hint: "快速构建后端" },
    ToolDef { id: "msvc", name: "MSVC C++ 生成工具", category: "构建与版本控制", cmd: "cl", args: &["/Bv"], homepage: "https://visualstudio.microsoft.com/zh-hans/visual-cpp-build-tools/", hint: "C/C++ 编译器，Rust MSVC / Tauri / node-gyp 依赖" },
    ToolDef { id: "clang", name: "LLVM/Clang", category: "构建与版本控制", cmd: "clang", args: &["--version"], homepage: "https://llvm.org/", hint: "C/C++ 编译器（含 clang-format、lld）" },
    ToolDef { id: "maven", name: "Maven", category: "构建与版本控制", cmd: "mvn", args: &["-v"], homepage: "https://maven.apache.org/", hint: "Java 构建与依赖" },
    ToolDef { id: "gradle", name: "Gradle", category: "构建与版本控制", cmd: "gradle", args: &["-v"], homepage: "https://gradle.org/", hint: "Android / Java 构建" },
    ToolDef { id: "android_studio", name: "Android Studio", category: "构建与版本控制", cmd: "studio64.exe", args: &["--version"], homepage: "https://developer.android.com/studio", hint: "Android 官方 IDE，含 SDK 管理器与模拟器" },
    ToolDef { id: "adb", name: "Android SDK Platform-Tools", category: "构建与版本控制", cmd: "adb", args: &["--version"], homepage: "https://developer.android.com/tools/releases/platform-tools", hint: "Android 调试桥（adb / fastboot），连接真机与模拟器" },
    ToolDef { id: "rustc", name: "Rust (rustc)", category: "构建与版本控制", cmd: "rustc", args: &["--version"], homepage: "https://www.rust-lang.org/zh-CN", hint: "系统级语言，Tauri 后端" },
    ToolDef { id: "cargo", name: "Cargo", category: "构建与版本控制", cmd: "cargo", args: &["--version"], homepage: "https://crates.io/", hint: "Rust 包管理与构建" },
    ToolDef { id: "docker", name: "Docker", category: "服务与容器", cmd: "docker", args: &["--version"], homepage: "https://www.docker.com/", hint: "容器环境，注意 WSL2 依赖" },
    ToolDef { id: "mysql", name: "MySQL", category: "服务与容器", cmd: "mysql", args: &["--version"], homepage: "https://dev.mysql.com/downloads/", hint: "关系型数据库客户端" },
    ToolDef { id: "psql", name: "PostgreSQL", category: "服务与容器", cmd: "psql", args: &["--version"], homepage: "https://www.postgresql.org/download/windows/", hint: "PostgreSQL 客户端" },
    ToolDef { id: "redis_cli", name: "Redis CLI", category: "服务与容器", cmd: "redis-cli", args: &["--version"], homepage: "https://redis.io/downloads/", hint: "缓存服务客户端" },
    ToolDef { id: "nginx", name: "Nginx", category: "服务与容器", cmd: "nginx", args: &["-v"], homepage: "https://nginx.org/en/download.html", hint: "本地反向代理与静态服务" },
    ToolDef { id: "vscode", name: "VS Code", category: "编辑器与命令行", cmd: "code", args: &["--version"], homepage: "https://code.visualstudio.com/", hint: "主力编辑器，code 命令需加入 PATH" },
    ToolDef { id: "ffmpeg", name: "FFmpeg", category: "编辑器与命令行", cmd: "ffmpeg", args: &["-version"], homepage: "https://ffmpeg.org/download.html", hint: "音视频处理" },
    ToolDef { id: "curl", name: "curl", category: "编辑器与命令行", cmd: "curl", args: &["--version"], homepage: "https://curl.se/windows/", hint: "命令行 HTTP 工具" },
    ToolDef { id: "pwsh", name: "PowerShell 7+", category: "编辑器与命令行", cmd: "pwsh", args: &["-v"], homepage: "https://github.com/PowerShell/PowerShell/releases", hint: "跨平台新版 PowerShell" },
];

/// 从输出里提取版本号：优先取带小数点的数字串
fn extract_version(raw: &str) -> String {
    for line in raw.lines().take(6) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        for token in line.split(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == '(' || c == ')') {
            let cleaned: String = token
                .trim_matches(|c: char| c == '"' || c == '\'' || c == ':' || c == '[' || c == ']')
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .collect();
            if cleaned.contains('.') && cleaned.chars().next().map_or(false, |c| c.is_ascii_digit()) {
                return cleaned.trim_end_matches('.').to_string();
            }
        }
    }
    let first = raw
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_string();
    first.chars().take(48).collect()
}

/// 在给定 VS 安装目录下找最新的 MSVC 工具集（VC\Tools\MSVC\<ver> 且包含 cl.exe）
fn msvc_toolset_under(install: &std::path::Path) -> Option<String> {
    let root = install.join("VC").join("Tools").join("MSVC");
    let rd = std::fs::read_dir(&root).ok()?;
    let mut versions: Vec<String> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter_map(|e| e.file_name().to_str().map(|s| s.to_string()))
        .filter(|n| n.chars().next().map_or(false, |c| c.is_ascii_digit()))
        .filter(|n| {
            let base = root.join(n);
            ["bin\\Hostx64\\x64\\cl.exe", "bin\\Hostx86\\x64\\cl.exe", "bin\\Hostx64\\x86\\cl.exe"]
                .iter()
                .any(|rel| base.join(rel).is_file())
        })
        .collect();
    versions.sort_by(|a, b| {
        let k = |s: &str| -> Vec<u32> { s.split('.').filter_map(|p| p.parse::<u32>().ok()).collect() };
        k(a).cmp(&k(b))
    });
    versions.pop()
}

/// MSVC 通常不在 PATH 里（只在开发者命令行中注入），改用 vswhere 与目录扫描探测
fn probe_msvc(def: &'static ToolDef) -> ToolItem {
    use std::path::{Path, PathBuf};
    let mut install_dir: Option<PathBuf> = None;
    let mut toolset: Option<String> = None;

    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());

    // 1) 首选 vswhere（VS 官方安装器自带的查询工具）
    let vswhere = PathBuf::from(&pf86)
        .join("Microsoft Visual Studio")
        .join("Installer")
        .join("vswhere.exe");
    if vswhere.is_file() {
        if let Ok(out) = run_capture(
            &vswhere.to_string_lossy(),
            &[
                "-products",
                "*",
                "-latest",
                "-requires",
                "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                "-property",
                "installationPath",
            ],
            Duration::from_secs(10),
        ) {
            let p = out.lines().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("");
            if !p.is_empty() && Path::new(p).is_dir() {
                install_dir = Some(PathBuf::from(p));
                toolset = msvc_toolset_under(Path::new(p));
            }
        }
    }

    // 2) 兜底：扫描 Program Files 下 Visual Studio 的产品目录
    if toolset.is_none() {
        for base in [&pf86, &pf] {
            let vs_root = PathBuf::from(base).join("Microsoft Visual Studio");
            let Ok(years) = std::fs::read_dir(&vs_root) else { continue };
            for year in years.flatten() {
                let Ok(editions) = std::fs::read_dir(year.path()) else { continue };
                for ed in editions.flatten() {
                    if let Some(v) = msvc_toolset_under(&ed.path()) {
                        install_dir = Some(ed.path());
                        toolset = Some(v);
                    }
                }
            }
            if toolset.is_some() {
                break;
            }
        }
    }

    let (path, version, status) = match (install_dir, toolset) {
        (Some(p), Some(v)) => (Some(p.to_string_lossy().to_string()), v, "ok"),
        _ => (None, String::new(), "missing"),
    };
    ToolItem {
        id: def.id.to_string(),
        name: def.name.to_string(),
        category: def.category.to_string(),
        command: def.cmd.to_string(),
        path,
        version,
        status: status.to_string(),
        hint: def.hint.to_string(),
        homepage: def.homepage.to_string(),
        install: crate::toolinstall::install_meta(def.id),
    }
}

/// 从简单 JSON 文本里取一个字符串字段（避免为探测引入额外解析逻辑）
fn json_field(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let idx = text.find(&needle)?;
    let rest = &text[idx + needle.len()..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start().strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Android Studio 不在 PATH 里，按默认安装目录探测；版本取自安装目录下的 product-info.json
fn probe_android_studio(def: &'static ToolDef) -> ToolItem {
    use std::path::PathBuf;
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let mut dirs = vec![
        PathBuf::from(&pf).join("Android").join("Android Studio"),
        PathBuf::from(&pf86).join("Android").join("Android Studio"),
    ];
    if !local.is_empty() {
        dirs.push(PathBuf::from(&local).join("Programs").join("Android Studio"));
    }
    let exe = dirs.iter().map(|d| d.join("bin").join("studio64.exe")).find(|p| p.is_file());
    let (path, version, status) = match exe {
        Some(p) => {
            let root = p.parent().and_then(|x| x.parent()).map(|x| x.to_path_buf());
            let mut version = String::new();
            if let Some(root) = root.as_ref() {
                if let Ok(info) = std::fs::read_to_string(root.join("product-info.json")) {
                    version = json_field(&info, "versionString")
                        .filter(|s| !s.is_empty())
                        .or_else(|| json_field(&info, "version"))
                        .unwrap_or_default();
                }
                if version.is_empty() {
                    if let Ok(build) = std::fs::read_to_string(root.join("build.txt")) {
                        version = build.trim().chars().take(48).collect();
                    }
                }
            }
            (Some(p.to_string_lossy().to_string()), version, "ok")
        }
        None => (None, String::new(), "missing"),
    };
    ToolItem {
        id: def.id.to_string(),
        name: def.name.to_string(),
        category: def.category.to_string(),
        command: def.cmd.to_string(),
        path,
        version,
        status: status.to_string(),
        hint: def.hint.to_string(),
        homepage: def.homepage.to_string(),
        install: crate::toolinstall::install_meta(def.id),
    }
}

fn probe(def: &'static ToolDef) -> ToolItem {
    if def.id == "msvc" {
        return probe_msvc(def);
    }
    if def.id == "android_studio" {
        return probe_android_studio(def);
    }
    let path = where_exe(def.cmd);
    let mut version = String::new();
    let mut status = "missing".to_string();

    if let Some(ref exe) = path {
        let argline = def.args.join(" ");
        let lower = exe.to_lowercase();
        let output = if lower.ends_with(".cmd") || lower.ends_with(".bat") {
            let cmdline = format!("\"{}\" {}", exe, argline);
            run_cmdline(&cmdline, Duration::from_secs(10))
        } else {
            run_capture(exe, def.args, Duration::from_secs(10))
        };
        match output {
            Ok(raw) => {
                let v = extract_version(&raw);
                if v.is_empty() {
                    status = "warn".into();
                } else {
                    version = v;
                    status = "ok".into();
                }
            }
            Err(_) => {
                status = "warn".into();
            }
        }
    }

    ToolItem {
        id: def.id.to_string(),
        name: def.name.to_string(),
        category: def.category.to_string(),
        command: def.cmd.to_string(),
        path,
        version,
        status,
        hint: def.hint.to_string(),
        homepage: def.homepage.to_string(),
        install: crate::toolinstall::install_meta(def.id),
    }
}

#[tauri::command]
pub fn scan_toolchains() -> Vec<ToolItem> {
    let handles: Vec<_> = TOOLS.iter().map(|d| std::thread::spawn(move || probe(d))).collect();
    let mut items: Vec<ToolItem> = handles.into_iter().filter_map(|h| h.join().ok()).collect();
    let order = |c: &str| match c {
        "运行时" => 0,
        "包管理器" => 1,
        "构建与版本控制" => 2,
        "服务与容器" => 3,
        _ => 4,
    };
    items.sort_by(|a, b| {
        order(&a.category)
            .cmp(&order(&b.category))
            .then_with(|| a.name.cmp(&b.name))
    });
    items
}

#[tauri::command]
pub fn open_tool_location(path: String) -> Result<(), String> {
    let p = std::path::Path::new(&path);
    let dir = if p.is_file() { p.parent().map(|x| x.to_path_buf()) } else { Some(p.to_path_buf()) };
    match dir {
        Some(d) if d.exists() => crate::util::shell_open(&d.to_string_lossy()),
        _ => Err("路径不存在".into()),
    }
}
