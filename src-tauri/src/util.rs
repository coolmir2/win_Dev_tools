use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// CREATE_NO_WINDOW，避免调用命令行工具时闪出黑框
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[link(name = "shell32")]
extern "system" {
    fn IsUserAnAdmin() -> i32;
    fn ShellExecuteW(
        hwnd: isize,
        operation: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show_cmd: i32,
    ) -> isize;
    fn SHFileOperationW(op: *mut ShFileOpStructW) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn SendMessageTimeoutW(
        hwnd: isize,
        msg: u32,
        wparam: usize,
        lparam: isize,
        flags: u32,
        timeout: u32,
        result: *mut usize,
    ) -> isize;
}

#[repr(C)]
struct ShFileOpStructW {
    hwnd: isize,
    w_func: u32,
    p_from: *const u16,
    p_to: *const u16,
    f_flags: u16,
    f_any_operations_aborted: i32,
    h_name_mappings: *mut core::ffi::c_void,
    lpsz_progress_title: *const u16,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 执行外部命令并捕获输出（stdout + stderr），带超时
pub fn run_capture(program: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    capture_command(cmd, timeout, program)
}

/// 把子进程挂入 Job Object（KILL_ON_JOB_CLOSE）：句柄关闭即整棵进程树回收，
/// 超时时也用它整树终止，保证管道写端一定关闭、读线程能正常退出。
#[cfg(windows)]
mod job {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;

    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: u32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

    #[repr(C)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    struct BasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    struct ExtendedLimitInformation {
        basic_limit_information: BasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(attrs: *mut c_void, name: *const u16) -> isize;
        fn SetInformationJobObject(job: isize, class: u32, info: *const c_void, len: u32) -> i32;
        fn AssignProcessToJobObject(job: isize, process: isize) -> i32;
        fn TerminateJobObject(job: isize, exit_code: u32) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }

    pub struct Job {
        handle: isize,
    }

    impl Job {
        /// 失败时返回 None，调用方退回「只杀直接子进程 + 有界等待」的降级路径
        pub fn attach(child: &std::process::Child) -> Option<Job> {
            unsafe {
                let handle = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
                if handle == 0 {
                    return None;
                }
                let job = Job { handle };
                let mut info: ExtendedLimitInformation = std::mem::zeroed();
                info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let set_ok = SetInformationJobObject(
                    handle,
                    JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                    &info as *const ExtendedLimitInformation as *const c_void,
                    std::mem::size_of::<ExtendedLimitInformation>() as u32,
                );
                if set_ok == 0 {
                    return None;
                }
                let proc_handle = child.as_raw_handle() as isize;
                if AssignProcessToJobObject(handle, proc_handle) == 0 {
                    return None;
                }
                Some(job)
            }
        }

        pub fn terminate(&self) {
            unsafe {
                TerminateJobObject(self.handle, 1);
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

/// 执行并收集 stdout+stderr；超时或返回时整棵进程树会被回收（Windows Job Object），
/// 读取线程在有界时间内 join，不会因孙进程占用管道而永久挂起或泄漏。
fn capture_command(mut cmd: Command, timeout: Duration, label: &str) -> Result<String, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("无法启动 {}: {}", label, e))?;

    #[cfg(windows)]
    let job = job::Job::attach(&child);

    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();

    let (tx, rx) = std::sync::mpsc::channel::<(bool, Vec<u8>)>();
    let tx_out = tx.clone();
    let h_out = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut s) = out_pipe {
            let _ = std::io::Read::read_to_end(s, &mut buf);
        }
        let _ = tx_out.send((true, buf));
    });
    let h_err = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut s) = err_pipe {
            let _ = std::io::Read::read_to_end(s, &mut buf);
        }
        let _ = tx.send((false, buf));
    });

    let start = Instant::now();
    let mut timed_out = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {}
            Err(e) => {
                #[cfg(windows)]
                if let Some(ref j) = job {
                    j.terminate();
                }
                return Err(e.to_string());
            }
        }
        if start.elapsed() > timeout {
            #[cfg(windows)]
            if let Some(ref j) = job {
                j.terminate();
            }
            #[cfg(not(windows))]
            let _ = child.kill();
            let _ = child.wait();
            timed_out = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let (mut out_buf, mut err_buf) = (Vec::new(), Vec::new());
    let mut got_out = false;
    let mut got_err = false;
    // 正常退出给 1s 收尾；超时已整树终止的给 500ms
    let deadline = Instant::now()
        + if timed_out {
            Duration::from_millis(500)
        } else {
            Duration::from_secs(1)
        };
    while !(got_out && got_err) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match rx.recv_timeout(left) {
            Ok((true, b)) => {
                out_buf = b;
                got_out = true;
            }
            Ok((false, b)) => {
                err_buf = b;
                got_err = true;
            }
            Err(_) => break,
        }
    }

    // 子进程已退出但后代仍持有管道句柄（继承句柄场景）：整树回收强制释放管道，让读线程退出
    if !(got_out && got_err) {
        #[cfg(windows)]
        if let Some(ref j) = job {
            j.terminate();
        }
        let grace = Instant::now() + Duration::from_millis(500);
        while !(got_out && got_err) {
            let left = grace.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match rx.recv_timeout(left) {
                Ok((true, b)) => {
                    out_buf = b;
                    got_out = true;
                }
                Ok((false, b)) => {
                    err_buf = b;
                    got_err = true;
                }
                Err(_) => break,
            }
        }
    }

    // 关闭 Job（KILL_ON_JOB_CLOSE）：保证任何残留后代一并结束
    #[cfg(windows)]
    drop(job);

    // 已送完数据的读线程立即 join；极端情况下（无 Job 可挂且管道被外部进程继承）detach，绝不阻塞调用方
    if got_out {
        let _ = h_out.join();
    }
    if got_err {
        let _ = h_err.join();
    }

    let out = decode_output(&out_buf);
    let err = decode_output(&err_buf);
    Ok(format!("{}{}", out, err))
}

/// 解码子进程输出。第三方命令行程序的输出编码并不统一：
/// - 大多数开发工具输出 UTF-8；
/// - cmd.exe 的本地化提示按系统 OEM 代码页输出（中文 Windows 为 GBK/936）；
/// - wsl.exe 等系统工具输出 UTF-16LE（可能没有 BOM）。
/// 之前一律用 from_utf8_lossy，中文提示会被解成「'pwsh' X」这样的乱码。
pub fn decode_output(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return decode_utf16_le(&bytes[2..]);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let swapped: Vec<u8> = bytes[2..].chunks_exact(2).flat_map(|c| [c[1], c[0]]).collect();
        return decode_utf16_le(&swapped);
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).to_string();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    // 无 BOM 的 UTF-16LE：ASCII 字符的高字节为 0，奇数位大量 0x00、偶数位几乎不为 0
    if bytes.len() >= 4 && bytes.len() % 2 == 0 {
        let pairs = bytes.len() / 2;
        let odd_zero = bytes.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
        let even_zero = bytes.iter().step_by(2).filter(|&&b| b == 0).count();
        if odd_zero * 2 >= pairs && even_zero * 10 < pairs {
            return decode_utf16_le(bytes);
        }
    }
    // Windows 本地代码页兜底（cmd.exe 的 GBK 报错等）
    #[cfg(windows)]
    {
        let oem = unsafe { multi_byte::GetOEMCP() };
        if let Some(s) = multi_byte::mbcs_to_string(oem, bytes) {
            return s;
        }
        let acp = unsafe { multi_byte::GetACP() };
        if acp != oem {
            if let Some(s) = multi_byte::mbcs_to_string(acp, bytes) {
                return s;
            }
        }
    }
    String::from_utf8_lossy(bytes).to_string()
}

fn decode_utf16_le(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
        .trim_end_matches('\0')
        .to_string()
}

#[cfg(windows)]
mod multi_byte {
    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetOEMCP() -> u32;
        pub fn GetACP() -> u32;
        pub fn MultiByteToWideChar(
            code_page: u32,
            flags: u32,
            mb_str: *const u8,
            cb_multi_byte: i32,
            wide_str: *mut u16,
            cch_wide_char: i32,
        ) -> i32;
    }

    pub fn mbcs_to_string(codepage: u32, bytes: &[u8]) -> Option<String> {
        if bytes.is_empty() {
            return Some(String::new());
        }
        let len = unsafe {
            MultiByteToWideChar(codepage, 0, bytes.as_ptr(), bytes.len() as i32, std::ptr::null_mut(), 0)
        };
        if len <= 0 {
            return None;
        }
        let mut buf: Vec<u16> = vec![0; len as usize];
        let n = unsafe {
            MultiByteToWideChar(codepage, 0, bytes.as_ptr(), bytes.len() as i32, buf.as_mut_ptr(), len)
        };
        if n <= 0 {
            return None;
        }
        buf.truncate(n as usize);
        Some(String::from_utf16_lossy(&buf))
    }
}

/// 通过 cmd /c 执行（兼容 .cmd / .bat 形式的命令包装器）
pub fn run_shell(cmdline: &str, timeout: Duration) -> Result<String, String> {
    run_capture("cmd.exe", &["/d", "/s", "/c", cmdline], timeout)
}

/// 执行整条 cmd 命令行（原样透传，不会因参数转义丢失引号）
pub fn run_cmdline(cmdline: &str, timeout: Duration) -> Result<String, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("cmd.exe");
        cmd.raw_arg(format!("/d /s /c \"{}\"", cmdline));
        capture_command(cmd, timeout, "cmd.exe")
    }
    #[cfg(not(windows))]
    {
        let _ = (cmdline, timeout);
        Err("仅支持 Windows".into())
    }
}

/// 用 where 查找命令所在路径（优先可执行文件，避免命中同名的无扩展名 shell 脚本）
pub fn where_exe(name: &str) -> Option<String> {
    let out = run_capture("where.exe", &[name], Duration::from_secs(6)).ok()?;
    let candidates: Vec<String> = out
        .lines()
        .map(|l| l.trim().trim_start_matches('\u{feff}'))
        .filter(|l| !l.is_empty() && Path::new(l).exists())
        .map(|s| s.to_string())
        .collect();
    candidates
        .iter()
        .find(|l| {
            let low = l.to_lowercase();
            low.ends_with(".exe") || low.ends_with(".cmd") || low.ends_with(".bat") || low.ends_with(".com")
        })
        .or_else(|| candidates.first())
        .cloned()
}

/// 展开 %VAR% 形式的环境变量引用
pub fn expand_env(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '%') {
                let name: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                if !name.is_empty() {
                    if let Ok(v) = std::env::var(&name) {
                        out.push_str(&v);
                        i = i + rel_end + 2;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub fn env_path(name: &str) -> PathBuf {
    std::env::var(name).map(PathBuf::from).unwrap_or_default()
}

pub fn home_dir() -> PathBuf {
    env_path("USERPROFILE")
}

/// 系统「下载」文件夹的真实位置：优先读注册表，兼容用户改过路径 / 重定向到其它盘的情况
pub fn downloads_dir() -> PathBuf {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders")
        {
            if let Ok(v) = key.get_value::<String, _>("{374DE290-123F-4565-9164-39C4925E467B}") {
                let v = v.trim();
                if !v.is_empty() {
                    return PathBuf::from(expand_env(v));
                }
            }
        }
    }
    home_dir().join("Downloads")
}

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{} B", bytes)
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / KB / KB)
    } else if b < KB * KB * KB * KB {
        format!("{:.2} GB", b / KB / KB / KB)
    } else {
        format!("{:.2} TB", b / KB / KB / KB / KB)
    }
}

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

/// 通知系统环境变量已变更，新开的进程能拿到最新值
pub fn broadcast_env_change() {
    unsafe {
        SendMessageTimeoutW(0xFFFF, 0x001A, 0, 0, 0x0002, 2000, std::ptr::null_mut());
    }
}

/// 用系统默认方式打开路径 / 网址 / exe（ShellExecute）
pub fn shell_open(target: &str) -> Result<(), String> {
    shell_open_params(target, "")
}

/// 带参数的 ShellExecuteW（用于 rundll32 等需要参数的系统对话框）
pub fn shell_open_params(target: &str, params: &str) -> Result<(), String> {
    let op = wide("open");
    let file = wide(target);
    let par = wide(params);
    let rc = unsafe {
        ShellExecuteW(
            0,
            op.as_ptr(),
            file.as_ptr(),
            if params.is_empty() { std::ptr::null() } else { par.as_ptr() },
            std::ptr::null(),
            1,
        )
    };
    if rc as isize > 32 {
        Ok(())
    } else {
        Err(format!("打开失败（错误码 {}）", rc))
    }
}

/// 删除到回收站（可撤销），返回成功处理的条目数
#[allow(dead_code)]
pub fn recycle_paths(paths: &[String]) -> Result<usize, String> {
    let mut processed = 0usize;
    for p in paths {
        let path = crate::guard::ensure_safe_delete_target(p)?;
        if !path.exists() {
            continue;
        }
        let mut buf: Vec<u16> = path.to_string_lossy().encode_utf16().collect();
        buf.push(0);
        buf.push(0);
        let mut op = ShFileOpStructW {
            hwnd: 0,
            w_func: 3, // FO_DELETE
            p_from: buf.as_ptr(),
            p_to: std::ptr::null(),
            f_flags: 0x40 | 0x10 | 0x04 | 0x400, // ALLOWUNDO | NOCONFIRMATION | SILENT | NOERRORUI
            f_any_operations_aborted: 0,
            h_name_mappings: std::ptr::null_mut(),
            lpsz_progress_title: std::ptr::null(),
        };
        let rc = unsafe { SHFileOperationW(&mut op) };
        if rc == 0 && op.f_any_operations_aborted == 0 {
            processed += 1;
        }
    }
    if processed == 0 {
        Err("未能移入回收站（可能权限不足或路径已不存在）".into())
    } else {
        Ok(processed)
    }
}

/// 递归统计目录占用（跳过符号链接与无权限目录）
pub fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    let mut guard = 0usize;
    while let Some(p) = stack.pop() {
        guard += 1;
        if guard > 200_000 {
            break;
        }
        let rd = match std::fs::read_dir(&p) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for entry in rd.flatten() {
            let ft = match entry.file_type() {
                Ok(t) => t,
                Err(_) => continue,
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(entry.path());
            } else if let Ok(md) = entry.metadata() {
                total += md.len();
            }
        }
    }
    total
}

pub fn safe_truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let t: String = s.chars().take(max).collect();
        format!("{}…", t)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn capture_command_normal_output() {
        let out = run_capture("cmd.exe", &["/d", "/c", "echo hello"], Duration::from_secs(5)).unwrap();
        assert!(out.contains("hello"));
    }

    #[test]
    fn capture_command_timeout_reaps_tree_and_threads() {
        // cmd 启动一个继承 stdout 管道且长期不退出的子进程（start /b 的 ping），
        // 超时后应整树回收 + 读线程及时退出，不阻塞、不泄漏。
        let t = Instant::now();
        let r = run_shell("start /b ping -n 30 127.0.0.1 & ping -n 30 127.0.0.1", Duration::from_millis(600));
        let elapsed = t.elapsed();
        assert!(r.is_ok(), "run_shell 失败: {:?}", r);
        assert!(elapsed >= Duration::from_millis(550), "未真正等到超时，测试无效: {:?}", elapsed);
        assert!(elapsed < Duration::from_millis(900), "整树回收未在超时后立即完成（疑似 Job 未生效）: {:?}", elapsed);
    }

    #[test]
    fn decode_output_handles_utf8_gbk_and_utf16() {
        // UTF-8 原样返回
        assert_eq!(decode_output(b"PowerShell 7.6.4\r\n"), "PowerShell 7.6.4\r\n");
        // 无 BOM 的 UTF-16LE（wsl.exe --status 的真实输出形态）
        let u16le: Vec<u8> = "默认版本: 2\r\n".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(decode_output(&u16le), "默认版本: 2\r\n");
        // 带 BOM 的 UTF-16LE
        let mut bom = vec![0xFF, 0xFE];
        bom.extend_from_slice(&u16le);
        assert_eq!(decode_output(&bom), "默认版本: 2\r\n");
        // 非 UTF-8 字节按系统本地代码页解码：中文 Windows 的 OEM 是 936（GBK），
        // 英文/其它区域设置的 runner 不是 936，不能硬编码期望为「测试」
        let gbk = [0xB2u8, 0xE2, 0xCA, 0xD4];
        let oem = unsafe { super::multi_byte::GetOEMCP() };
        let decoded = decode_output(&gbk);
        assert!(!decoded.contains('\u{FFFD}'));
        if oem == 936 {
            assert_eq!(decoded, "测试");
        } else {
            // 其它 OEM 代码页（如 CI runner 的 437）下，应等于该代码页的解码结果
            let expected = super::multi_byte::mbcs_to_string(oem, &gbk).unwrap_or_default();
            assert_eq!(decoded, expected);
        }
    }

    #[test]
    fn run_shell_decodes_chinese_cmd_output() {
        // cmd 的中文提示按系统 OEM 代码页输出，之前会被解码成替换符。
        // 非中文区域设置（如 GitHub 的英文 runner，OEM 437）下 cmd 无法表示中文，
        // 会输出 '?' 占位，这不是解码问题，因此只在中文 OEM 环境校验中文内容。
        let out = run_shell("echo 中文测试", Duration::from_secs(5)).unwrap();
        assert!(!out.contains('\u{FFFD}'), "输出含替换符（解码失败）: {:?}", out);
        assert!(!out.trim().is_empty(), "cmd 输出为空: {:?}", out);
        let oem = unsafe { super::multi_byte::GetOEMCP() };
        if oem == 936 {
            assert!(out.contains("中文测试"), "中文输出被破坏: {:?}", out);
        }
    }
}
