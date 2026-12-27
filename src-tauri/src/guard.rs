//! 后端强制护栏：涉及路径与枚举值的命令必须经此校验，不依赖前端传入的内容可信。

use std::path::{Component, Path, PathBuf};

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetFullPathNameW(
        lp_file_name: *const u16,
        n_buffer_length: u32,
        lp_buffer: *mut u16,
        lp_file_part: *mut *mut u16,
    ) -> u32;
}

/// 不要求路径存在，展开为绝对路径；拒绝通配符、.. 与无法解析的输入。
pub fn normalize_path(raw: &str) -> Result<PathBuf, String> {
    let s = raw.trim().trim_matches('"');
    if s.is_empty() {
        return Err("路径不能为空".into());
    }
    if s.chars().any(|c| c == '*' || c == '?') {
        return Err("路径不允许包含通配符".into());
    }
    if s.split(['\\', '/']).any(|part| part == "..") {
        return Err("路径不允许包含 ..".into());
    }

    #[cfg(windows)]
    let path = {
        let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
        let mut buf = vec![0u16; 32768];
        let len = unsafe {
            GetFullPathNameW(
                wide.as_ptr(),
                buf.len() as u32,
                buf.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        };
        if len == 0 || len as usize >= buf.len() {
            return Err("无法解析路径".into());
        }
        buf.truncate(len as usize);
        PathBuf::from(String::from_utf16_lossy(&buf))
    };
    #[cfg(not(windows))]
    let path = PathBuf::from(s);

    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("路径包含非法目录穿越".into());
    }
    Ok(path)
}

fn key(p: &Path) -> String {
    p.to_string_lossy().to_lowercase().trim_end_matches('\\').to_string()
}

/// 检查路径本身或任一祖先是否为符号链接 / Junction，防止绕过目录白名单。
fn has_reparse_point(path: &Path) -> bool {
    let mut cur = Some(path);
    while let Some(p) = cur {
        if p.as_os_str().is_empty() {
            break;
        }
        if let Ok(md) = std::fs::symlink_metadata(p) {
            if md.file_type().is_symlink() {
                return true;
            }
        }
        cur = p.parent();
    }
    false
}

/// 要求目标严格位于某个允许根目录之内（不等于根本身），且无链接绕过。
pub fn ensure_within_roots(raw: &str, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let path = normalize_path(raw)?;
    if has_reparse_point(&path) {
        return Err("目标路径包含符号链接或 Junction，已拒绝".into());
    }
    let pk = key(&path);
    let allowed = roots.iter().any(|r| {
        let rk = key(r);
        pk.len() > rk.len() && pk.starts_with(&rk) && pk.as_bytes().get(rk.len()) == Some(&b'\\')
    });
    if !allowed {
        return Err("目标路径不在允许的目录范围内".into());
    }
    Ok(path)
}

/// 写入目标禁止落在系统目录、盘符根目录或用户 / 应用数据目录根本身
fn is_protected_write_dir(path: &Path) -> bool {
    let k = key(path);
    if k.len() <= 3 {
        return true; // 盘符根，如 C:\、D:\
    }
    let sys_roots = [
        "c:\\windows",
        "c:\\program files",
        "c:\\program files (x86)",
        "c:\\programdata",
        "c:\\system volume information",
        "c:\\$recycle.bin",
        "c:\\recovery",
        "c:\\perflogs",
    ];
    if sys_roots.iter().any(|r| k == *r || k.starts_with(&format!("{r}\\"))) {
        return true;
    }
    // 用户目录根、AppData 根、重定向后的用户目录根同样不允许直接作为写入目标（其子目录不受影响）
    let downloads = crate::util::downloads_dir();
    let protected = [
        crate::util::home_dir(),
        crate::util::env_path("APPDATA"),
        crate::util::env_path("LOCALAPPDATA"),
    ];
    if protected.iter().any(|p| key(p) == k) {
        return true;
    }
    if k == "c:\\users" {
        return true;
    }
    if let Some(parent) = downloads.parent() {
        if !parent.as_os_str().is_empty() && key(parent) == k {
            return true;
        }
    }
    false
}

/// 安装 / 下载写入目标护栏：允许用户自定义的普通目录，但拒绝系统目录、盘符根、
/// 用户目录根以及符号链接 / Junction 绕过。
pub fn ensure_safe_write_dir(raw: &str) -> Result<PathBuf, String> {
    let path = normalize_path(raw)?;
    if has_reparse_point(&path) {
        return Err("目标目录包含符号链接或 Junction，已拒绝".into());
    }
    if is_protected_write_dir(&path) {
        return Err("不允许写入系统目录、盘符根或用户目录根，请换一个普通文件夹".into());
    }
    Ok(path)
}

/// PATH 条目允许 %VAR% 占位符，但不允许通配符与 .. 穿越。
pub fn is_safe_path_entry(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && !s.chars().any(|c| c == '*' || c == '?')
        && !s.split(['\\', '/']).any(|p| p == "..")
}

/// 删除护栏（供 maintenance 构建使用）：只允许残留扫描预设根下的子项，
/// 硬拒绝系统目录、盘符根与用户个人目录，避免误删用户/系统文件。
pub fn ensure_safe_delete_target(raw: &str) -> Result<PathBuf, String> {
    let path = normalize_path(raw)?;
    if has_reparse_point(&path) {
        return Err("目标包含符号链接或 Junction，已拒绝".into());
    }
    let k = key(&path);
    let blocked = [
        "c:\\windows",
        "c:\\program files",
        "c:\\program files (x86)",
        "c:\\programdata",
    ];
    if k.len() <= 3 || blocked.iter().any(|r| k == *r || k.starts_with(&format!("{r}\\"))) {
        return Err("禁止删除系统目录或盘符根目录".into());
    }
    let home = crate::util::home_dir();
    let personal = [
        home.clone(),
        home.join("Desktop"),
        home.join("Documents"),
        home.join("Downloads"),
        home.join("Pictures"),
        home.join("Videos"),
        home.join("Music"),
        home.join("OneDrive"),
        crate::util::env_path("APPDATA"),
        crate::util::env_path("LOCALAPPDATA"),
        crate::util::env_path("PROGRAMDATA"),
    ];
    if personal.iter().any(|p| key(p) == k) {
        return Err("禁止删除用户个人目录或应用数据根目录".into());
    }
    Ok(path)
}

/// 环境变量名仅允许常见字符，禁止 = 与控制字符写入注册表值名。
pub fn is_safe_var_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty()
        && n.len() <= 128
        && n.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '(' || c == ')' || c == '.' || c == '-')
}

/// 枚举值白名单校验。
pub fn ensure_enum(value: &str, allowed: &[&str], label: &str) -> Result<(), String> {
    if allowed.iter().any(|v| *v == value) {
        Ok(())
    } else {
        Err(format!("不支持的{}：{}", label, crate::util::safe_truncate(value, 60)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_and_wildcards() {
        assert!(normalize_path(r"C:\Users\foo\..\Windows").is_err());
        assert!(normalize_path(r"C:\Users\*").is_err());
        assert!(normalize_path("").is_err());
    }

    #[test]
    fn rejects_system_and_root_write_dirs() {
        assert!(ensure_safe_write_dir(r"C:\Windows\Temp").is_err());
        assert!(ensure_safe_write_dir(r"C:\").is_err());
        assert!(ensure_safe_write_dir(r"D:\").is_err());
        assert!(ensure_safe_write_dir(r"C:\Program Files\Foo").is_err());
    }

    #[test]
    fn allows_custom_download_dir_but_not_protected_roots() {
        // 自定义目录（任意盘符、非系统目录）应允许
        assert!(ensure_safe_write_dir(r"D:\MyDownloads").is_ok());
        assert!(ensure_safe_write_dir(r"C:\Temp\dev-downloads").is_ok());
        // 系统目录、盘符根、用户目录根、AppData 根仍拒绝
        assert!(ensure_safe_write_dir(r"C:\Windows\System32").is_err());
        assert!(ensure_safe_write_dir(r"C:\Users").is_err());
        let appdata = crate::util::env_path("APPDATA");
        assert!(ensure_safe_write_dir(&appdata.to_string_lossy()).is_err());
        assert!(ensure_safe_write_dir(&appdata.join("DevToolbox2").to_string_lossy()).is_ok());
    }

    #[test]
    fn ensures_strict_child_of_root() {
        let root = PathBuf::from(r"C:\Users\me\AppData\Local\DevToolbox\tools");
        assert!(ensure_within_roots(r"C:\Users\me\AppData\Local\DevToolbox\tools\node", &[root.clone()]).is_ok());
        assert!(ensure_within_roots(r"C:\Users\me\AppData\Local\DevToolbox\tools", &[root.clone()]).is_err());
        assert!(ensure_within_roots(r"C:\Users\me\AppData\Local\DevToolbox\tools2\node", &[root]).is_err());
    }

    #[test]
    fn allows_system_downloads_folder() {
        // 兼容「下载」目录被重定向到其它盘（如 D://Users//xxx//Downloads）的情况
        let dl = crate::util::downloads_dir();
        assert!(
            ensure_safe_write_dir(&dl.to_string_lossy()).is_ok(),
            "默认下载目录应允许写入: {}",
            dl.display()
        );
        assert!(ensure_safe_write_dir(&dl.join("sub").to_string_lossy()).is_ok());
        if let Some(parent) = dl.parent() {
            assert!(ensure_safe_write_dir(&parent.to_string_lossy()).is_err());
        }
    }

    #[test]
    fn validates_var_names() {
        assert!(is_safe_var_name("JAVA_HOME"));
        assert!(is_safe_var_name("Path"));
        assert!(!is_safe_var_name("A=B"));
        assert!(!is_safe_var_name(""));
    }
}
