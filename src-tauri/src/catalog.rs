//! 下载中心「已安装」探测：按注册表卸载项、常见安装目录与 PATH 三条线索，
//! 判断清单里的软件是否已经装在本机，供 `DownloadCenter.vue` 显示「已安装」标记。
//! 全部只读，不写任何东西。

use crate::util::expand_env;
use serde::Serialize;
use std::path::{Path, PathBuf};
use winreg::enums::*;
use winreg::RegKey;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CatalogInstalled {
    /// 与下载中心清单的 item.id 对应
    pub id: String,
    pub version: String,
    pub location: String,
    /// 命中的线索：注册表 / 安装目录 / PATH
    pub source: String,
}

/// 单条探测规则
struct Rule {
    id: &'static str,
    /// 注册表 DisplayName 关键词（小写、前缀匹配，末尾必须是词边界）
    names: &'static [&'static str],
    /// PATH 上的命令名
    cmds: &'static [&'static str],
    /// 常见安装路径，支持 %ENV% 与单个 `*` 通配目录段
    paths: &'static [&'static str],
}

const RULES: &[Rule] = &[
    // ── 运行时与语言 ────────────────────────────────────────────
    Rule {
        id: "OpenJS.NodeJS.LTS",
        names: &["node.js"],
        cmds: &["node"],
        paths: &[r"%ProgramFiles%\nodejs\node.exe", r"%LOCALAPPDATA%\Programs\nodejs\node.exe"],
    },
    Rule { id: "pnpm.pnpm", names: &["pnpm"], cmds: &["pnpm"], paths: &[] },
    Rule {
        id: "CoreyButler.NVMforWindows",
        names: &["nvm for windows"],
        cmds: &["nvm"],
        paths: &[r"%APPDATA%\nvm\nvm.exe", r"%ProgramFiles%\nvm\nvm.exe"],
    },
    Rule { id: "Schniz.fnm", names: &["fnm"], cmds: &["fnm"], paths: &[] },
    Rule {
        id: "Python.Python.3.13",
        names: &["python 3.13"],
        cmds: &[],
        paths: &[r"%LOCALAPPDATA%\Programs\Python\Python313\python.exe", r"%ProgramFiles%\Python313\python.exe"],
    },
    Rule {
        id: "GoLang.Go",
        names: &["go programming language"],
        cmds: &["go"],
        paths: &[r"%ProgramFiles%\Go\bin\go.exe"],
    },
    Rule { id: "Rustlang.Rustup", names: &["rustup"], cmds: &["rustup"], paths: &[] },
    Rule {
        id: "Microsoft.DotNet.SDK.8",
        names: &[".net sdk 8", "microsoft .net sdk 8"],
        cmds: &[],
        paths: &[],
    },
    Rule {
        id: "EclipseAdoptium.Temurin.21.JDK",
        names: &["eclipse temurin jdk with hotspot 21", "eclipse temurin jdk 21"],
        cmds: &[],
        paths: &[r"%ProgramFiles%\Eclipse Adoptium\jdk-21*\bin\java.exe"],
    },
    // ── 编辑器与终端 ────────────────────────────────────────────
    Rule {
        id: "editor:vscode",
        names: &["microsoft visual studio code", "visual studio code"],
        cmds: &["code"],
        paths: &[
            r"%LOCALAPPDATA%\Programs\Microsoft VS Code\Code.exe",
            r"%ProgramFiles%\Microsoft VS Code\Code.exe",
            r"%ProgramFiles(x86)%\Microsoft VS Code\Code.exe",
        ],
    },
    Rule {
        id: "editor:hbuilderx",
        names: &["hbuilderx"],
        cmds: &["hbuilderx"],
        paths: &[
            r"%ProgramFiles%\HBuilderX\HBuilderX.exe",
            r"%ProgramFiles(x86)%\HBuilderX\HBuilderX.exe",
            r"%LOCALAPPDATA%\Programs\HBuilderX\HBuilderX.exe",
        ],
    },
    Rule {
        id: "editor:wechat",
        names: &["微信开发者工具", "wechat devtools"],
        cmds: &[],
        paths: &[
            r"%ProgramFiles(x86)%\Tencent\微信web开发者工具\微信开发者工具.exe",
            r"%ProgramFiles%\Tencent\微信web开发者工具\微信开发者工具.exe",
            r"%LOCALAPPDATA%\Programs\微信开发者工具\微信开发者工具.exe",
            r"%LOCALAPPDATA%\微信开发者工具\微信开发者工具.exe",
        ],
    },
    Rule {
        id: "editor:trae",
        names: &["trae"],
        cmds: &["trae"],
        paths: &[
            r"%LOCALAPPDATA%\Programs\Trae\Trae.exe",
            r"%LOCALAPPDATA%\Programs\Trae CN\Trae CN.exe",
            r"%LOCALAPPDATA%\Programs\TraeCN\Trae.exe",
            r"%ProgramFiles%\Trae\Trae.exe",
        ],
    },
    Rule {
        id: "editor:cursor",
        names: &["cursor"],
        cmds: &["cursor"],
        paths: &[
            r"%LOCALAPPDATA%\Programs\cursor\Cursor.exe",
            r"%LOCALAPPDATA%\Programs\Cursor\Cursor.exe",
            r"%ProgramFiles%\Cursor\Cursor.exe",
        ],
    },
    Rule {
        id: "editor:sublime",
        names: &["sublime text"],
        cmds: &[],
        paths: &[
            r"%ProgramFiles%\Sublime Text\sublime_text.exe",
            r"%ProgramFiles%\Sublime Text 3\sublime_text.exe",
            r"%LOCALAPPDATA%\Programs\Sublime Text\sublime_text.exe",
        ],
    },
    Rule {
        id: "editor:idea",
        names: &["intellij idea community edition"],
        cmds: &[],
        paths: &[
            r"%ProgramFiles%\JetBrains\IntelliJ IDEA Community Edition*\bin\idea64.exe",
            r"%LOCALAPPDATA%\Programs\IntelliJ IDEA Community Edition*\bin\idea64.exe",
        ],
    },
    Rule {
        id: "editor:androidstudio",
        names: &["android studio"],
        cmds: &[],
        paths: &[
            r"%ProgramFiles%\Android\Android Studio\bin\studio64.exe",
            r"%LOCALAPPDATA%\Programs\Android Studio\bin\studio64.exe",
            r"%ProgramFiles(x86)%\Android\Android Studio\bin\studio64.exe",
        ],
    },
    Rule {
        id: "editor:toolbox",
        names: &["jetbrains toolbox"],
        cmds: &[],
        paths: &[
            r"%LOCALAPPDATA%\JetBrains\Toolbox\bin\jetbrains-toolbox.exe",
            r"%LOCALAPPDATA%\JetBrains\Toolbox\jetbrains-toolbox.exe",
            r"%ProgramFiles%\JetBrains\Toolbox\jetbrains-toolbox.exe",
        ],
    },
    Rule {
        id: "Microsoft.WindowsTerminal",
        names: &["windows terminal"],
        cmds: &["wt"],
        paths: &[r"%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe"],
    },
    Rule {
        id: "Microsoft.PowerShell",
        names: &["powershell 7"],
        cmds: &["pwsh"],
        paths: &[r"%ProgramFiles%\PowerShell\7\pwsh.exe"],
    },
    Rule { id: "Notepad++.Notepad++", names: &["notepad++"], cmds: &[], paths: &[] },
    Rule {
        id: "voidtools.Everything",
        names: &["everything"],
        cmds: &[],
        paths: &[r"%ProgramFiles%\Everything\Everything.exe"],
    },
    // ── 数据库与容器 ────────────────────────────────────────────
    Rule {
        id: "Docker.DockerDesktop",
        names: &["docker desktop"],
        cmds: &["docker"],
        paths: &[r"%ProgramFiles%\Docker\Docker\Docker Desktop.exe"],
    },
    Rule { id: "Oracle.MySQL", names: &["mysql 8", "mysql server"], cmds: &[], paths: &[] },
    Rule { id: "PostgreSQL.PostgreSQL.18", names: &["postgresql 18"], cmds: &[], paths: &[] },
    Rule { id: "DBeaver.DBeaver.Community", names: &["dbeaver"], cmds: &[], paths: &[] },
    // ── 基础工具 ────────────────────────────────────────────────
    Rule {
        id: "Git.Git",
        names: &["git"],
        cmds: &["git"],
        paths: &[r"%ProgramFiles%\Git\cmd\git.exe", r"%LOCALAPPDATA%\Programs\Git\cmd\git.exe"],
    },
    Rule { id: "7zip.7zip", names: &["7-zip"], cmds: &[], paths: &[] },
    Rule { id: "Postman.Postman", names: &["postman"], cmds: &[], paths: &[] },
    Rule {
        id: "Microsoft.VisualStudio.2022.BuildTools",
        names: &["visual studio build tools", "microsoft visual studio build tools"],
        cmds: &[],
        paths: &[],
    },
    Rule { id: "LLVM.LLVM", names: &["llvm"], cmds: &[], paths: &[] },
];

struct RegApp {
    name: String,
    version: String,
    location: String,
}

fn reg_str(key: &RegKey, name: &str) -> String {
    key.get_value::<String, _>(name)
        .map(|v| v.trim().trim_matches('"').to_string())
        .unwrap_or_default()
}

/// 与 `apps.rs::list_installed_apps` 采用同样的过滤条件，只取探测需要的三个字段。
fn collect_registry() -> Vec<RegApp> {
    let mut out = Vec::new();
    let bases = [
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
    ];
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for base in bases {
            let root = RegKey::predef(hive);
            let uninstall = match root.open_subkey(base) {
                Ok(k) => k,
                Err(_) => continue,
            };
            for sub in uninstall.enum_keys().flatten() {
                let key = match uninstall.open_subkey(&sub) {
                    Ok(k) => k,
                    Err(_) => continue,
                };
                let name = reg_str(&key, "DisplayName");
                if name.is_empty() {
                    continue;
                }
                let system_component: u32 = key.get_value("SystemComponent").unwrap_or(0);
                if system_component == 1 {
                    continue;
                }
                let release_type = reg_str(&key, "ReleaseType");
                if release_type.eq_ignore_ascii_case("Update")
                    || release_type.eq_ignore_ascii_case("Security Update")
                    || release_type.eq_ignore_ascii_case("Hotfix")
                {
                    continue;
                }
                if key.get_value::<String, _>("ParentKeyName").is_ok() {
                    continue;
                }
                out.push(RegApp {
                    name,
                    version: reg_str(&key, "DisplayVersion"),
                    location: reg_str(&key, "InstallLocation"),
                });
            }
        }
    }
    out
}

/// 前缀匹配 + 词边界：`Git` 命中 `Git` / `Git version 2.x`，不命中 `GitHub Desktop`。
fn name_matches(display: &str, kw: &str) -> bool {
    let d = display.trim().to_lowercase();
    if !d.starts_with(kw) {
        return false;
    }
    match d[kw.len()..].chars().next() {
        None => true,
        Some(c) => !c.is_ascii_alphanumeric(),
    }
}

/// 解析 `%ENV%` 路径；含单个 `*` 时按该段的目录名前缀做一次通配（如 `IntelliJ IDEA Community Edition*`）。
fn resolve_exe(raw: &str) -> Option<PathBuf> {
    let p = expand_env(raw);
    if !p.contains('*') {
        let pb = PathBuf::from(&p);
        return pb.is_file().then_some(pb);
    }
    let star = p.find('*')?;
    let (head, tail) = (&p[..star], &p[star + 1..]);
    let head_path = Path::new(head);
    let parent = head_path.parent()?.to_path_buf();
    let prefix = head_path.file_name()?.to_string_lossy().to_lowercase();
    let suffix = tail.trim_start_matches('\\').to_string();
    for entry in std::fs::read_dir(parent).ok()?.flatten() {
        let n = entry.file_name().to_string_lossy().to_lowercase();
        if n.starts_with(&prefix) {
            let cand = entry.path().join(&suffix);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// 不额外拉起进程，直接按当前进程 PATH（含用户 PATH）找命令
fn find_on_path(cmd: &str) -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let direct = dir.join(cmd);
        if direct.is_file() {
            return Some(direct.to_string_lossy().to_string());
        }
        for ext in ["exe", "cmd", "bat", "com"] {
            let cand = dir.join(format!("{cmd}.{ext}"));
            if cand.is_file() {
                return Some(cand.to_string_lossy().to_string());
            }
        }
    }
    None
}

fn json_version(file: &Path) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v.get("version")
        .and_then(|x| x.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// 从可执行文件位置反推版本：VS Code 系读 `resources\app\package.json`，
/// JetBrains 系读 `product-info.json` 或 `build.txt`。
fn read_version(exe: &Path) -> String {
    let dir = match exe.parent() {
        Some(d) => d,
        None => return String::new(),
    };
    if let Some(v) = json_version(&dir.join("resources").join("app").join("package.json")) {
        return v;
    }
    if let Some(v) = json_version(&dir.join("product-info.json")) {
        return v;
    }
    if let Some(parent) = dir.parent() {
        if let Some(v) = json_version(&parent.join("product-info.json")) {
            return v;
        }
        if let Ok(text) = std::fs::read_to_string(parent.join("build.txt")) {
            let t = text.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    String::new()
}

#[tauri::command]
pub fn detect_catalog_installed() -> Vec<CatalogInstalled> {
    let reg = collect_registry();
    let mut out = Vec::new();
    for rule in RULES {
        let mut hit: Option<CatalogInstalled> = None;

        // 1) 注册表卸载项：名称最权威，通常带版本与安装位置
        if let Some(app) = reg
            .iter()
            .find(|a| rule.names.iter().any(|kw| name_matches(&a.name, kw)))
        {
            hit = Some(CatalogInstalled {
                id: rule.id.to_string(),
                version: app.version.clone(),
                location: app.location.clone(),
                source: "注册表".into(),
            });
        }

        // 2) 常见安装目录
        let mut path_hit: Option<PathBuf> = None;
        for raw in rule.paths {
            if let Some(exe) = resolve_exe(raw) {
                if hit.is_none() {
                    hit = Some(CatalogInstalled {
                        id: rule.id.to_string(),
                        version: read_version(&exe),
                        location: exe.to_string_lossy().to_string(),
                        source: "安装目录".into(),
                    });
                }
                path_hit = Some(exe);
                break;
            }
        }

        // 3) PATH 上的命令（绿色版 / 非标准安装的兜底）
        if hit.is_none() {
            for cmd in rule.cmds {
                if let Some(exe) = find_on_path(cmd) {
                    hit = Some(CatalogInstalled {
                        id: rule.id.to_string(),
                        version: read_version(Path::new(&exe)),
                        location: exe,
                        source: "PATH".into(),
                    });
                    break;
                }
            }
        }

        // 注册表命中但缺版本 / 位置时，用安装目录补全
        if let Some(mut h) = hit {
            if h.version.is_empty() || h.location.is_empty() {
                let exe = path_hit.or_else(|| {
                    rule.paths
                        .iter()
                        .find_map(|raw| resolve_exe(raw))
                });
                if let Some(exe) = exe {
                    if h.version.is_empty() {
                        h.version = read_version(&exe);
                    }
                    if h.location.is_empty() {
                        h.location = exe.to_string_lossy().to_string();
                    }
                }
            }
            out.push(h);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_matching_respects_word_boundary() {
        assert!(name_matches("Git", "git"));
        assert!(name_matches("Git version 2.45", "git"));
        assert!(!name_matches("GitHub Desktop", "git"));
        assert!(name_matches("Node.js", "node.js"));
        assert!(name_matches("Node.js LTS", "node.js"));
        assert!(name_matches("Python 3.13.1 (64-bit)", "python 3.13"));
        assert!(!name_matches("Python 3.12.0 (64-bit)", "python 3.13"));
        assert!(name_matches("Visual Studio Code", "visual studio code"));
        assert!(name_matches("微信开发者工具 1.06", "微信开发者工具"));
    }

    #[test]
    fn rule_ids_are_unique_and_detection_is_safe() {
        let mut ids: Vec<&str> = RULES.iter().map(|r| r.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), RULES.len(), "规则 id 存在重复");
        // 不应 panic；结果里的 id 必须属于规则表
        for item in detect_catalog_installed() {
            assert!(RULES.iter().any(|r| r.id == item.id));
        }
    }
}
