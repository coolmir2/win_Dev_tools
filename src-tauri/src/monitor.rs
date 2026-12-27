use serde::Serialize;
use std::sync::Mutex;
use std::time::Instant;
use sysinfo::{Disks, Networks, System};

pub struct MonitorState(pub Mutex<MonitorInner>);

pub struct MonitorInner {
    sys: System,
    disks: Disks,
    networks: Networks,
    last_tick: Instant,
    last_rx: u64,
    last_tx: u64,
}

impl MonitorInner {
    pub fn new() -> Self {
        let mut sys = System::new_all();
        sys.refresh_all();
        let disks = Disks::new_with_refreshed_list();
        let networks = Networks::new_with_refreshed_list();
        let rx: u64 = networks.list().values().map(|d| d.total_received()).sum();
        let tx: u64 = networks.list().values().map(|d| d.total_transmitted()).sum();
        Self {
            sys,
            disks,
            networks,
            last_tick: Instant::now(),
            last_rx: rx,
            last_tx: tx,
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProcInfo {
    pub pid: u32,
    pub name: String,
    pub cpu: f32,
    pub memory: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DiskInfo {
    pub name: String,
    pub mount: String,
    pub fs: String,
    pub total: u64,
    pub free: u64,
    pub used: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub cpu_usage: f32,
    pub cpu_model: String,
    pub cores: usize,
    pub cpu_per_core: Vec<f32>,
    pub mem_used: u64,
    pub mem_total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    pub uptime: u64,
    pub load1: f64,
    pub load5: f64,
    pub load15: f64,
    pub process_count: usize,
    pub processes: Vec<ProcInfo>,
    pub disks: Vec<DiskInfo>,
    pub net_rx_rate: u64,
    pub net_tx_rate: u64,
    pub net_rx_total: u64,
    pub net_tx_total: u64,
    pub timestamp: u64,
}

#[tauri::command]
pub fn monitor_snapshot(state: tauri::State<'_, MonitorState>) -> Result<Snapshot, String> {
    let mut inner = state.0.lock().map_err(|_| "监控状态锁定失败".to_string())?;

    inner.sys.refresh_cpu();
    inner.sys.refresh_memory();
    inner.sys.refresh_processes();
    inner.disks.refresh();
    inner.networks.refresh();

    let elapsed = inner.last_tick.elapsed().as_secs_f64().max(0.2);
    let rx_total: u64 = inner.networks.list().values().map(|d| d.total_received()).sum();
    let tx_total: u64 = inner.networks.list().values().map(|d| d.total_transmitted()).sum();
    let rx_delta = rx_total.saturating_sub(inner.last_rx);
    let tx_delta = tx_total.saturating_sub(inner.last_tx);
    inner.last_rx = rx_total;
    inner.last_tx = tx_total;
    inner.last_tick = Instant::now();

    let cpus = inner.sys.cpus();
    let per_core: Vec<f32> = cpus.iter().map(|c| (c.cpu_usage() * 10.0).round() / 10.0).collect();
    let cpu_usage = inner.sys.global_cpu_info().cpu_usage();
    let cpu_model = cpus
        .first()
        .map(|c| c.brand().trim().to_string())
        .unwrap_or_default();

    let mut processes: Vec<ProcInfo> = inner
        .sys
        .processes()
        .iter()
        .map(|(pid, p)| {
            let name = p
                .exe()
                .and_then(|e| e.file_name())
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_else(|| format!("PID {}", pid));
            ProcInfo {
                pid: pid.as_u32(),
                name,
                cpu: (p.cpu_usage() * 10.0).round() / 10.0,
                memory: p.memory(),
            }
        })
        .collect();
    processes.sort_by(|a, b| {
        b.cpu
            .partial_cmp(&a.cpu)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.memory.cmp(&a.memory))
    });
    let process_count = processes.len();
    processes.truncate(12);

    let disks: Vec<DiskInfo> = inner
        .disks
        .list()
        .iter()
        .map(|d| {
            let total = d.total_space();
            let free = d.available_space();
            DiskInfo {
                name: d.name().to_string_lossy().to_string(),
                mount: d.mount_point().to_string_lossy().to_string(),
                fs: d.file_system().to_string_lossy().to_string(),
                total,
                free,
                used: total.saturating_sub(free),
            }
        })
        .collect();

    let load = System::load_average();
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    Ok(Snapshot {
        cpu_usage,
        cpu_model,
        cores: cpus.len(),
        cpu_per_core: per_core,
        mem_used: inner.sys.used_memory(),
        mem_total: inner.sys.total_memory(),
        swap_used: inner.sys.used_swap(),
        swap_total: inner.sys.total_swap(),
        uptime: System::uptime(),
        load1: load.one,
        load5: load.five,
        load15: load.fifteen,
        process_count,
        processes,
        disks,
        net_rx_rate: (rx_delta as f64 / elapsed) as u64,
        net_tx_rate: (tx_delta as f64 / elapsed) as u64,
        net_rx_total: rx_total,
        net_tx_total: tx_total,
        timestamp,
    })
}

/// 仅 maintenance 构建暴露。直接调 sysinfo 结束进程，不再用 taskkill 文本输出判成败。
#[cfg_attr(feature = "maintenance", tauri::command)]
#[allow(dead_code)]
pub fn kill_process(pid: u32, state: tauri::State<'_, MonitorState>) -> Result<String, String> {
    const PROTECTED: &[&str] = &[
        "system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe",
        "services.exe", "lsass.exe", "lsaiso.exe", "dwm.exe", "svchost.exe", "explorer.exe",
        "fontdrvhost.exe", "sihost.exe", "taskhostw.exe",
    ];
    if pid == 0 || pid == std::process::id() {
        return Err("拒绝结束系统空闲进程或本程序自身".into());
    }
    let mut inner = state.0.lock().map_err(|_| "监控状态锁定失败".to_string())?;
    inner.sys.refresh_processes();
    let proc = inner
        .sys
        .process(sysinfo::Pid::from_u32(pid))
        .ok_or_else(|| format!("进程 {} 不存在或已退出", pid))?;
    let pname = proc
        .exe()
        .and_then(|e| e.file_name())
        .map(|f| f.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if PROTECTED.contains(&pname.as_str()) {
        return Err(format!("拒绝结束系统关键进程 {}", pname));
    }
    if proc.kill() {
        Ok(format!("已结束进程 {} ({})", pid, pname))
    } else {
        Err(format!("结束进程 {} 失败（权限不足或进程受保护）", pid))
    }
}
