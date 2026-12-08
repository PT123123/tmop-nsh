//! Maps samples from `core` into the flat structures the Slint pages consume.
//!
//! Formatting, sorting, filtering and chart path generation live here, so the `.slint` files stay
//! purely declarative and the core stays UI-free.

use crate::core::diagnostics::{DiagView, MetricView};
use crate::core::format as fmt;
use crate::core::model::{HistoryPoint, ProcState, ProcessInfo, SystemDetails, SystemSnapshot};
use crate::core::sampler::Shared;
use crate::{DiagMarkRow, DiagRow, DiskRow, NetRow, ProcessRow, TopProcess};
use slint::Color;
use std::collections::{HashMap, VecDeque};

const GREEN: Color = Color::from_rgb_u8(48, 209, 88);
const ORANGE: Color = Color::from_rgb_u8(255, 159, 10);
const RED: Color = Color::from_rgb_u8(255, 69, 58);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Name,
    Pid,
    Cpu,
    Memory,
    Disk,
}

impl SortColumn {
    fn parse(value: &str) -> Self {
        match value {
            "name" => Self::Name,
            "pid" => Self::Pid,
            "memory" => Self::Memory,
            "disk" => Self::Disk,
            _ => Self::Cpu,
        }
    }

}

pub struct ViewModel {
    pub search: String,
    pub sort: SortColumn,
    pub asc: bool,
    pub selected_pid: i32,
    dirty: bool,
    last_process_seq: u64,
}

impl Default for ViewModel {
    fn default() -> Self {
        Self {
            search: String::new(),
            sort: SortColumn::Cpu,
            asc: false,
            selected_pid: -1,
            dirty: true,
            last_process_seq: u64::MAX,
        }
    }
}

impl ViewModel {
    pub fn set_search(&mut self, text: String) {
        self.search = text;
        self.dirty = true;
    }

    pub fn toggle_sort(&mut self, column: &str) {
        let column = SortColumn::parse(column);
        if self.sort == column {
            self.asc = !self.asc;
        } else {
            self.sort = column;
            self.asc = matches!(column, SortColumn::Name);
        }
        self.dirty = true;
    }

    pub fn select(&mut self, pid: i32) {
        self.selected_pid = pid;
    }

    /// Returns rows only when something changed, so the table model is not rebuilt every tick.
    pub fn process_rows(&mut self, shared: &Shared) -> Option<Vec<ProcessRow>> {
        if !self.dirty && self.last_process_seq == shared.process_seq {
            return None;
        }
        let needle = self.search.trim().to_lowercase();
        let mut filtered: Vec<&ProcessInfo> = shared
            .processes
            .iter()
            .filter(|process| {
                if needle.is_empty() {
                    return true;
                }
                process.name.to_lowercase().contains(&needle)
                    || process.pid.to_string().contains(&needle)
                    || process.user.to_lowercase().contains(&needle)
                    || process.exe.to_lowercase().contains(&needle)
            })
            .collect();

        filtered.sort_by(|a, b| {
            let ordering = match self.sort {
                SortColumn::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortColumn::Pid => a.pid.cmp(&b.pid),
                SortColumn::Cpu => a
                    .cpu_pct
                    .partial_cmp(&b.cpu_pct)
                    .unwrap_or(std::cmp::Ordering::Equal),
                SortColumn::Memory => a.memory.cmp(&b.memory),
                SortColumn::Disk => a
                    .disk_bps()
                    .partial_cmp(&b.disk_bps())
                    .unwrap_or(std::cmp::Ordering::Equal),
            };
            if self.asc { ordering } else { ordering.reverse() }
        });

        let rows = filtered
            .into_iter()
            .map(|process| {
                let (status, state_level) = state_label(process.state);
                ProcessRow {
                    pid: process.pid as i32,
                    name: process.name.clone().into(),
                    status: status.into(),
                    state_level,
                    cpu_text: cpu_text(process.cpu_pct).into(),
                    cpu: process.cpu_pct,
                    memory_text: fmt::bytes(process.memory).into(),
                    disk_text: fmt::bytes_rate(process.disk_bps()).into(),
                    detail: detail_of(process).into(),
                }
            })
            .collect();
        self.last_process_seq = shared.process_seq;
        self.dirty = false;
        Some(rows)
    }

    pub fn selected(&self, shared: &Shared) -> Option<SelectedInfo> {
        if self.selected_pid <= 0 {
            return None;
        }
        let pid = self.selected_pid as u32;
        shared.processes.iter().find(|process| process.pid == pid).map(|process| SelectedInfo {
            name: process.name.clone(),
            exe: if process.exe.is_empty() { "-".to_string() } else { process.exe.clone() },
            cmd: if process.cmd.is_empty() { "-".to_string() } else { truncate(&process.cmd, 120) },
            user: format!(
                "用户 {} · 父进程 {} · 运行 {}",
                if process.user.is_empty() { "-" } else { &process.user },
                process.parent.map(|pid| pid.to_string()).unwrap_or_else(|| "-".to_string()),
                fmt::duration(process.run_time)
            ),
        })
    }
}

pub struct SelectedInfo {
    pub name: String,
    pub exe: String,
    pub cmd: String,
    pub user: String,
}

pub struct OverviewUi {
    pub cpu_pct: f32,
    pub mem_pct: f32,
    pub cpu_text: String,
    pub mem_text: String,
    pub disk_text: String,
    pub net_text: String,
    pub cpu_detail: String,
    pub mem_detail: String,
    pub disk_detail: String,
    pub net_detail: String,
    pub cores: Vec<f32>,
    pub cpu_line: String,
    pub cpu_area: String,
    pub mem_line: String,
    pub mem_area: String,
    pub disk_line: String,
    pub disk_area: String,
    pub net_line: String,
    pub net_area: String,
    pub health_score: i32,
    pub health_color: Color,
    pub health_title: String,
    pub health_detail: String,
    pub ring_arc: String,
    pub top: Vec<TopProcess>,
    pub sys_os: String,
    pub sys_cpu: String,
    pub sys_uptime: String,
    pub sys_boot: String,
    pub sys_procs: String,
    pub sys_user: String,
}

pub fn overview_ui(shared: &Shared, diag: &DiagView) -> OverviewUi {
    let snapshot = &shared.system;
    let details = &shared.details;
    let history = &shared.history;

    let (cpu_line, cpu_area) = chart(history, |p| p.cpu as f64, Some(100.0));
    let (mem_line, mem_area) = chart(history, |p| p.memory_pct as f64, Some(100.0));
    let (disk_line, disk_area) = chart(history, |p| p.disk_bps, None);
    let (net_line, net_area) = chart(history, |p| p.net_bps, None);

    let hot = diag.hot_count();
    let warn = diag.warn_count();
    let score = (100i32 - hot as i32 * 26 - warn as i32 * 10).clamp(35, 100);
    let color = if hot > 0 {
        RED
    } else if warn > 0 {
        ORANGE
    } else {
        GREEN
    };
    let title = if hot > 0 {
        format!("检测到 {hot} 项指标超阈")
    } else if warn > 0 {
        "系统有轻微压力".to_string()
    } else {
        "系统运行良好".to_string()
    };
    let busiest = shared
        .processes
        .iter()
        .max_by(|a, b| a.cpu_pct.partial_cmp(&b.cpu_pct).unwrap_or(std::cmp::Ordering::Equal));
    let detail = if hot > 0 {
        "快速采样捕获到异常，请打开诊断页查看具体指标与峰值。".to_string()
    } else if let Some(process) = busiest.filter(|p| p.cpu_pct > 25.0) {
        format!(
            "{} 是当前占用最高的进程（{}）。若操作变慢，可在进程页结束它。",
            process.name,
            cpu_text(process.cpu_pct)
        )
    } else {
        format!(
            "{} 上运行平稳，内存占用 {}，共 {} 个进程。",
            if details.os_name.is_empty() { "当前系统" } else { &details.os_name },
            fmt::percent(snapshot.mem_percent()),
            snapshot.process_count
        )
    };

    let mut top: Vec<&ProcessInfo> = shared.processes.iter().collect();
    top.sort_by(|a, b| b.cpu_pct.partial_cmp(&a.cpu_pct).unwrap_or(std::cmp::Ordering::Equal));
    let top = top.into_iter()
        .take(6)
        .map(|process| TopProcess {
            name: process.name.clone().into(),
            detail: if process.user.is_empty() {
                short_exe(process).into()
            } else {
                process.user.clone().into()
            },
            cpu_text: cpu_text(process.cpu_pct).into(),
            memory_text: fmt::bytes(process.memory).into(),
            cpu: process.cpu_pct.clamp(0.0, 100.0),
        })
        .collect();

    let freq = if snapshot.cpu_freq_mhz > 0 {
        format!("{:.2} GHz", snapshot.cpu_freq_mhz as f64 / 1000.0)
    } else {
        format!("{} 线程", details.logical_cores)
    };

    OverviewUi {
        cpu_pct: snapshot.cpu_usage,
        mem_pct: snapshot.mem_percent(),
        cpu_text: fmt::percent(snapshot.cpu_usage),
        mem_text: fmt::percent(snapshot.mem_percent()),
        disk_text: fmt::bytes_rate(snapshot.disk_bps()),
        net_text: fmt::bytes_rate(snapshot.net_bps()),
        cpu_detail: format!("{} 核心 · {freq}", snapshot.per_core.len()),
        mem_detail: format!(
            "已用 {} / {}",
            fmt::bytes(snapshot.mem_used),
            fmt::bytes(snapshot.mem_total)
        ),
        disk_detail: format!(
            "读 {} · 写 {}",
            fmt::bytes_rate(snapshot.disk_read_bps),
            fmt::bytes_rate(snapshot.disk_write_bps)
        ),
        net_detail: format!(
            "↓ {} · ↑ {}",
            fmt::bytes_rate(snapshot.net_rx_bps),
            fmt::bytes_rate(snapshot.net_tx_bps)
        ),
        cores: snapshot.per_core.clone(),
        cpu_line,
        cpu_area,
        mem_line,
        mem_area,
        disk_line,
        disk_area,
        net_line,
        net_area,
        health_score: score,
        health_color: color,
        health_title: title,
        health_detail: detail,
        ring_arc: ring_arc(score),
        top,
        sys_os: if details.os_name.is_empty() { "-".to_string() } else { details.os_name.clone() },
        sys_cpu: if details.cpu_brand.is_empty() {
            "-".to_string()
        } else {
            format!("{} · {} 核", details.cpu_brand, details.logical_cores)
        },
        sys_uptime: fmt::duration(snapshot.uptime),
        sys_boot: if details.boot_time == 0 { "-".to_string() } else { fmt::timestamp(details.boot_time) },
        sys_procs: snapshot.process_count.to_string(),
        sys_user: if details.user_name.is_empty() { "-".to_string() } else { details.user_name.clone() },
    }
}

pub struct DiagUi {
    pub rows_memory: Vec<DiagRow>,
    pub rows_io: Vec<DiagRow>,
    pub marks: Vec<DiagMarkRow>,
    pub sample_info: String,
    pub verdict: String,
    pub verdict_detail: String,
    pub verdict_color: Color,
    pub live_cpu: String,
    pub live_memory: String,
    pub live_disk: String,
    pub live_net: String,
}

pub fn diag_ui(view: &DiagView, snapshot: &SystemSnapshot) -> DiagUi {
    let rows_memory = view.memory_group().iter().map(to_diag_row).collect();
    let rows_io = view.io_group().iter().map(to_diag_row).collect();
    let marks = view
        .marks
        .iter()
        .rev()
        .take(5)
        .map(|mark| DiagMarkRow {
            label: mark.label.clone().into(),
            summary: mark.summary.clone().into(),
        })
        .collect();
    let hot = view.hot_count();
    let warn = view.warn_count();
    let (verdict, base_detail, verdict_color) = if hot > 0 {
        (
            format!("检测到 {hot} 项指标超阈"),
            "查看下面标红的行，结合最大值与 P99 判断是否为持续问题。".to_string(),
            RED,
        )
    } else if warn > 0 {
        (
            format!("{warn} 项指标接近阈值"),
            "暂时没有超限，但峰值已接近阈值，建议继续观察。".to_string(),
            ORANGE,
        )
    } else {
        (
            "未发现明显瓶颈".to_string(),
            "快速采样没有捕获到内存、磁盘、CPU 或网络异常。".to_string(),
            GREEN,
        )
    };
    let verdict_detail = match view.metrics.iter().find(|metric| metric.level >= 1) {
        Some(metric) => format!("{base_detail} {}", metric.hint),
        None => base_detail,
    };
    DiagUi {
        rows_memory,
        rows_io,
        marks,
        sample_info: format!(
            "{} ms 采样 · {} 个样本 · {}",
            view.interval_ms,
            view.sample_count,
            if view.paused { "已暂停" } else { "运行中" }
        ),
        verdict,
        verdict_detail,
        verdict_color,
        live_cpu: fmt::percent(snapshot.cpu_usage),
        live_memory: fmt::percent(snapshot.mem_percent()),
        live_disk: fmt::bytes_rate(snapshot.disk_bps()),
        live_net: fmt::bytes_rate(snapshot.net_bps()),
    }
}

pub struct SystemUi {
    pub os_name: String,
    pub os_version: String,
    pub kernel: String,
    pub host: String,
    pub user: String,
    pub cpu_brand: String,
    pub arch: String,
    pub physical: String,
    pub logical: String,
    pub mem_total: String,
    pub mem_used: String,
    pub mem_free: String,
    pub swap: String,
    pub mem_pct: f32,
    pub uptime: String,
    pub boot_time: String,
    pub process_count: String,
    pub disks: Vec<DiskRow>,
    pub networks: Vec<NetRow>,
}

pub fn system_ui(shared: &Shared) -> SystemUi {
    let details: &SystemDetails = &shared.details;
    let snapshot = &shared.system;

    let disk_rates: HashMap<&str, (f64, f64)> = snapshot
        .disks
        .iter()
        .map(|disk| (disk.mount.as_str(), (disk.read_bps, disk.write_bps)))
        .collect();

    let disks = details
        .disks
        .iter()
        .filter(|disk| disk.total > 0)
        .map(|disk| {
            let used = disk.total.saturating_sub(disk.available);
            let (read_bps, write_bps) = disk_rates.get(disk.mount.as_str()).copied().unwrap_or((0.0, 0.0));
            DiskRow {
                name: if disk.mount.is_empty() { disk.name.clone() } else { disk.mount.clone() }.into(),
                mount: if disk.mount.is_empty() { "-".to_string() } else { disk.name.clone() }.into(),
                fs: if disk.file_system.is_empty() { "-".to_string() } else { disk.file_system.clone() }.into(),
                size: fmt::bytes(disk.total).into(),
                free: fmt::bytes(disk.available).into(),
                kind: disk.kind.clone().into(),
                rate: format!("读 {} · 写 {}", fmt::bytes_rate(read_bps), fmt::bytes_rate(write_bps)).into(),
                used_pct: (used as f64 / disk.total as f64 * 100.0) as f32,
            }
        })
        .collect();

    let net_rates: HashMap<&str, (f64, f64)> = snapshot
        .networks
        .iter()
        .map(|net| (net.name.as_str(), (net.received_bps, net.transmitted_bps)))
        .collect();

    let networks = details
        .networks
        .iter()
        .map(|net| {
            let (rx_bps, tx_bps) = net_rates.get(net.name.as_str()).copied().unwrap_or((0.0, 0.0));
            NetRow {
                name: net.name.clone().into(),
                mac: if net.mac.is_empty() || net.mac == "00:00:00:00:00:00" {
                    "-".to_string()
                } else {
                    net.mac.clone()
                }
                .into(),
                ips: if net.ips.is_empty() { "-".to_string() } else { net.ips.join(", ") }.into(),
                rx: fmt::bytes(net.total_received).into(),
                tx: fmt::bytes(net.total_transmitted).into(),
                rate: format!("↓ {} · ↑ {}", fmt::bytes_rate(rx_bps), fmt::bytes_rate(tx_bps)).into(),
            }
        })
        .collect();

    let swap = if snapshot.swap_total == 0 {
        "无".to_string()
    } else {
        format!("{} / {}", fmt::bytes(snapshot.swap_used), fmt::bytes(snapshot.swap_total))
    };

    SystemUi {
        os_name: fallback(&details.os_name),
        os_version: fallback(&details.os_version),
        kernel: fallback(&details.kernel_version),
        host: fallback(&details.host_name),
        user: fallback(&details.user_name),
        cpu_brand: fallback(&details.cpu_brand),
        arch: fallback(&details.cpu_arch),
        physical: if details.physical_cores == 0 { "-".to_string() } else { details.physical_cores.to_string() },
        logical: if details.logical_cores == 0 { "-".to_string() } else { details.logical_cores.to_string() },
        mem_total: fmt::bytes(snapshot.mem_total),
        mem_used: fmt::bytes(snapshot.mem_used),
        mem_free: fmt::bytes(snapshot.mem_available),
        swap,
        mem_pct: snapshot.mem_percent(),
        uptime: fmt::duration(snapshot.uptime),
        boot_time: if details.boot_time == 0 { "-".to_string() } else { fmt::timestamp(details.boot_time) },
        process_count: snapshot.process_count.to_string(),
        disks,
        networks,
    }
}

fn to_diag_row(metric: &MetricView) -> DiagRow {
    DiagRow {
        name: metric.name.clone().into(),
        current: metric.current.clone().into(),
        max: metric.max.clone().into(),
        p99: metric.p99.clone().into(),
        threshold: metric.threshold.clone().into(),
        crossings: metric.crossings as i32,
        level: metric.level as i32,
    }
}

fn chart(history: &VecDeque<HistoryPoint>, pick: impl Fn(&HistoryPoint) -> f64, fixed_max: Option<f64>) -> (String, String) {
    const W: f64 = 1000.0;
    const H: f64 = 320.0;
    const PAD: f64 = 10.0;

    let mut values: Vec<f64> = history.iter().map(&pick).filter(|v| v.is_finite()).collect();
    if values.len() < 2 {
        let first = values.first().copied().unwrap_or(0.0);
        values = vec![first, first];
    }
    let peak = values.iter().copied().fold(0.0f64, f64::max);
    let max = fixed_max.unwrap_or_else(|| (peak * 1.2).max(1.0)).max(1.0);
    let denominator = (values.len() - 1) as f64;

    let mut line = String::with_capacity(values.len() * 18);
    for (index, value) in values.iter().enumerate() {
        let x = index as f64 / denominator * W;
        let y = H - PAD - (value / max).clamp(0.0, 1.0) * (H - PAD * 2.0);
        if index == 0 {
            line.push_str(&format!("M {x:.1} {y:.1}"));
        } else {
            line.push_str(&format!(" L {x:.1} {y:.1}"));
        }
    }
    let area = format!("{line} L {W:.1} {H:.1} L 0 {H:.1} Z");
    (line, area)
}

fn ring_arc(score: i32) -> String {
    let sweep = score.clamp(0, 100) as f64 * 3.6;
    if sweep < 2.0 {
        return String::new();
    }
    let steps = 90;
    let mut path = String::with_capacity(steps * 18);
    for index in 0..=steps {
        let angle = (sweep * index as f64 / steps as f64 - 90.0).to_radians();
        let x = 50.0 + 44.0 * angle.cos();
        let y = 50.0 + 44.0 * angle.sin();
        if index == 0 {
            path.push_str(&format!("M {x:.2} {y:.2}"));
        } else {
            path.push_str(&format!(" L {x:.2} {y:.2}"));
        }
    }
    path
}

fn state_label(state: ProcState) -> (&'static str, i32) {
    match state {
        ProcState::Run => ("运行中", 0),
        ProcState::Sleep | ProcState::Idle => ("睡眠", 1),
        ProcState::Stop | ProcState::Suspended => ("已暂停", 2),
        ProcState::Zombie | ProcState::Dead => ("已退出", 2),
        ProcState::Unknown => ("未知", 1),
    }
}

fn cpu_text(value: f32) -> String {
    if value > 0.0 && value < 0.1 {
        "<0.1%".to_string()
    } else {
        format!("{value:.1}%")
    }
}

fn detail_of(process: &ProcessInfo) -> String {
    if !process.exe.is_empty() {
        truncate(&process.exe, 100)
    } else if !process.cmd.is_empty() {
        truncate(&process.cmd, 100)
    } else if !process.user.is_empty() {
        process.user.clone()
    } else {
        "-".to_string()
    }
}

fn short_exe(process: &ProcessInfo) -> String {
    std::path::Path::new(&process.exe)
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "-".to_string())
}

fn truncate(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        value.to_string()
    } else {
        let mut out: String = value.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

fn fallback(value: &str) -> String {
    if value.trim().is_empty() {
        "-".to_string()
    } else {
        value.to_string()
    }
}
