//! Fast bottleneck diagnostics: a dedicated high-rate sampler next to the ordinary one.
//!
//! The ordinary sampler (`sampler.rs`) refreshes every 2 s and keeps averages, which hides a
//! 200 ms stutter. This module mirrors TMOP's diagnostics architecture: a sampler that runs at
//! 100–2000 ms only while the page is open (or while "keep sampling" is on), keeps maximum and
//! P99 over the whole run, and can drop a mark whose 10 s before and after are preserved.
//!
//! On Windows the exact kernel counters come from PDH: commit limit, page reads, DPC and
//! interrupt time, per-core performance, disk/processor queues and GPU engines are real values,
//! layered over `sysinfo`'s disk and network throughput. Elsewhere the sampler stays usable with
//! `sysinfo` alone and marks those counters unavailable instead of showing a made-up number.

use crate::core::format::{bytes, bytes_rate};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Seconds of samples kept before and after a mark.
pub const PRE_SECS: f32 = 10.0;
pub const POST_SECS: f32 = 10.0;
/// Sampling intervals offered by the page, fastest first.
pub const INTERVALS_MS: [u32; 6] = [100, 200, 250, 500, 1000, 2000];
/// Samples kept for sparklines and percentiles (~7 min at 200 ms).
pub const RING_SAMPLES: usize = 2048;
/// Marks kept in memory; older ones go first.
pub const MAX_MARKS: usize = 12;

const MB: f64 = 1024.0 * 1024.0;

/// Round an arbitrary interval to the nearest one the page offers.
pub fn nearest_interval(ms: u64) -> u64 {
    let ms = ms.min(u32::MAX as u64) as u32;
    INTERVALS_MS
        .into_iter()
        .min_by_key(|offer| offer.abs_diff(ms))
        .unwrap_or(200) as u64
}

/// The counters the page knows. The first fourteen mirror TMOP's `Metric`; the last four are
/// native `sysinfo` throughput counters that make the cross-platform page useful.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Metric {
    CommitPct,
    PagefilePct,
    PagesInput,
    AvailableMb,
    DpcPct,
    InterruptPct,
    CpuPerfPct,
    DiskQueue,
    DiskTimePct,
    CpuPct,
    BusiestCorePct,
    ProcessorQueue,
    BusiestCorePerfPct,
    GpuPct,
    DiskRead,
    DiskWrite,
    NetRx,
    NetTx,
}

impl Metric {
    pub const COUNT: usize = 18;
    pub const ALL: [Metric; Self::COUNT] = [
        Self::CommitPct,
        Self::PagefilePct,
        Self::PagesInput,
        Self::AvailableMb,
        Self::DpcPct,
        Self::InterruptPct,
        Self::CpuPerfPct,
        Self::DiskQueue,
        Self::DiskTimePct,
        Self::CpuPct,
        Self::BusiestCorePct,
        Self::ProcessorQueue,
        Self::BusiestCorePerfPct,
        Self::GpuPct,
        Self::DiskRead,
        Self::DiskWrite,
        Self::NetRx,
        Self::NetTx,
    ];
    /// Group A: does the machine have enough memory?
    pub const MEMORY: [Metric; 4] = [Self::CommitPct, Self::PagefilePct, Self::PagesInput, Self::AvailableMb];
    /// Group B: evidence of a spike (single core, waits, GPU).
    pub const SPIKE: [Metric; 8] = [
        Self::BusiestCorePct,
        Self::ProcessorQueue,
        Self::BusiestCorePerfPct,
        Self::DpcPct,
        Self::InterruptPct,
        Self::DiskQueue,
        Self::DiskTimePct,
        Self::GpuPct,
    ];
    /// Group C: throughput counters `sysinfo` provides on every platform.
    pub const THROUGHPUT: [Metric; 4] = [Self::DiskRead, Self::DiskWrite, Self::NetRx, Self::NetTx];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::CommitPct => "commitPct",
            Self::PagefilePct => "pagefilePct",
            Self::PagesInput => "pagesInput",
            Self::AvailableMb => "availableMb",
            Self::DpcPct => "dpcPct",
            Self::InterruptPct => "interruptPct",
            Self::CpuPerfPct => "cpuPerfPct",
            Self::DiskQueue => "diskQueue",
            Self::DiskTimePct => "diskTimePct",
            Self::CpuPct => "cpuPct",
            Self::BusiestCorePct => "busiestCorePct",
            Self::ProcessorQueue => "processorQueue",
            Self::BusiestCorePerfPct => "busiestCorePerfPct",
            Self::GpuPct => "gpuPct",
            Self::DiskRead => "diskReadMBps",
            Self::DiskWrite => "diskWriteMBps",
            Self::NetRx => "netRxMBps",
            Self::NetTx => "netTxMBps",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::CommitPct => "提交内存占比",
            Self::PagefilePct => "交换区占用",
            Self::PagesInput => "页面回读",
            Self::AvailableMb => "可用内存",
            Self::DpcPct => "DPC 时间",
            Self::InterruptPct => "中断时间",
            Self::CpuPerfPct => "处理器性能",
            Self::DiskQueue => "磁盘队列",
            Self::DiskTimePct => "磁盘忙碌",
            Self::CpuPct => "CPU 总占用",
            Self::BusiestCorePct => "最忙逻辑核心",
            Self::ProcessorQueue => "处理器队列",
            Self::BusiestCorePerfPct => "最忙核心性能",
            Self::GpuPct => "最忙 GPU 引擎",
            Self::DiskRead => "磁盘读取",
            Self::DiskWrite => "磁盘写入",
            Self::NetRx => "网络接收",
            Self::NetTx => "网络发送",
        }
    }

    pub fn threshold_text(self) -> &'static str {
        match self {
            Self::CommitPct => "≥ 提交上限的 90%",
            Self::PagefilePct => "≥ 70%",
            Self::PagesInput => "≥ 100 页/秒",
            Self::AvailableMb => "< 1 GB",
            Self::DpcPct => "≥ 5%",
            Self::InterruptPct => "≥ 3%",
            Self::CpuPerfPct => "CPU > 60% 时 < 90%",
            Self::DiskQueue => "≥ 2",
            Self::DiskTimePct => "≥ 80%",
            Self::CpuPct => "≥ 95%",
            Self::BusiestCorePct => "≥ 95%",
            Self::ProcessorQueue => "> 逻辑核心数",
            Self::BusiestCorePerfPct => "核心繁忙时 < 90%",
            Self::GpuPct => "99%（本身不算故障）",
            Self::DiskRead | Self::DiskWrite => "≥ 200 MB/s",
            Self::NetRx | Self::NetTx => "≥ 100 MB/s",
        }
    }

    /// Counters that only Windows PDH can provide exactly.
    pub fn pdh_only(self) -> bool {
        matches!(
            self,
            Self::PagesInput
                | Self::DpcPct
                | Self::InterruptPct
                | Self::CpuPerfPct
                | Self::DiskQueue
                | Self::DiskTimePct
                | Self::BusiestCorePerfPct
                | Self::GpuPct
        )
    }

    /// Exact source on this run, for tooltips and the JSON report.
    pub fn source(self, pdh: bool) -> &'static str {
        if self.pdh_only() {
            if pdh {
                "PDH 实时计数器"
            } else {
                "需要 Windows PDH（当前为 sysinfo 降级）"
            }
        } else if pdh {
            match self {
                Self::CommitPct => "PDH：\\Memory\\Committed Bytes ÷ Commit Limit",
                Self::ProcessorQueue => "PDH：\\System\\Processor Queue Length",
                Self::BusiestCorePct => "PDH：\\Processor Information(*)\\% Processor Time",
                Self::CpuPct => "PDH：\\Processor(_Total)\\% Processor Time",
                Self::AvailableMb => "PDH：\\Memory\\Available MBytes",
                Self::PagefilePct => "PDH：\\Paging File(_Total)\\% Usage",
                _ => "sysinfo 实时采样",
            }
        } else {
            match self {
                Self::CommitPct => "近似值：物理内存 + 交换区占用 ÷ 上限",
                Self::ProcessorQueue => "近似值：系统 1 分钟负载均值",
                _ => "sysinfo 实时采样",
            }
        }
    }

    /// Why this counter has no exact value on the current run.
    pub fn unavailable(self, pdh: bool) -> Option<&'static str> {
        if self.pdh_only() && !pdh {
            Some(match self {
                Self::PagesInput => "需要 Windows PDH：\\Memory\\Pages Input/sec",
                Self::DpcPct => "需要 Windows PDH：\\Processor(_Total)\\% DPC Time",
                Self::InterruptPct => "需要 Windows PDH：\\Processor(_Total)\\% Interrupt Time",
                Self::CpuPerfPct => "需要 Windows PDH：% Processor Performance",
                Self::DiskQueue => "需要 Windows PDH：\\PhysicalDisk(_Total)\\Current Disk Queue Length",
                Self::DiskTimePct => "需要 Windows PDH：\\PhysicalDisk(_Total)\\% Disk Time",
                Self::BusiestCorePerfPct => "需要 Windows PDH：每核心 % Processor Performance",
                Self::GpuPct => "需要 Windows PDH：\\GPU Engine(*)\\% Utilization Percentage",
                _ => "unavailable",
            })
        } else {
            None
        }
    }

    pub fn higher_is_worse(self) -> bool {
        !matches!(self, Self::AvailableMb | Self::CpuPerfPct | Self::BusiestCorePerfPct)
    }

    pub fn format(self, v: f32) -> String {
        match self {
            Self::AvailableMb => bytes((v as f64 * MB) as u64),
            Self::PagesInput => format!("{v:.0}/s"),
            Self::DiskQueue | Self::ProcessorQueue => format!("{v:.1}"),
            Self::DpcPct | Self::InterruptPct => format!("{v:.1}%"),
            Self::DiskRead | Self::DiskWrite | Self::NetRx | Self::NetTx => {
                bytes_rate(v as f64 * MB)
            }
            _ => format!("{v:.0}%"),
        }
    }

    pub fn crosses(self, v: f32, logical: u16) -> bool {
        match self {
            Self::CommitPct => v >= 90.0,
            Self::PagefilePct => v >= 70.0,
            Self::PagesInput => v >= 100.0,
            Self::AvailableMb => v < 1024.0,
            Self::DpcPct => v >= 5.0,
            Self::InterruptPct => v >= 3.0,
            Self::CpuPerfPct => v < 90.0,
            Self::DiskQueue => v >= 2.0,
            Self::DiskTimePct => v >= 80.0,
            Self::CpuPct => v >= 95.0,
            Self::BusiestCorePct => v >= 95.0,
            Self::ProcessorQueue => v > logical.max(1) as f32,
            Self::BusiestCorePerfPct => v < 90.0,
            // A busy GPU is doing its job; the value is shown, not called a fault.
            Self::GpuPct => false,
            Self::DiskRead | Self::DiskWrite => v >= 200.0,
            Self::NetRx | Self::NetTx => v >= 100.0,
        }
    }

    /// A threshold hit, with the CPU-performance guard: a low clock on an idle machine is power
    /// saving, not throttling.
    pub fn is_bad(self, s: &DiagSample) -> bool {
        let crossed = s.get(self).is_some_and(|v| self.crosses(v, s.logical));
        match self {
            Self::CpuPerfPct | Self::BusiestCorePerfPct => {
                s.get(Self::CpuPct).is_some_and(|cpu| cpu >= 60.0) && crossed
            }
            _ => crossed,
        }
    }

    /// Whether this counter has an exact value on the current run.
    pub fn available(self, pdh: bool) -> bool {
        !self.pdh_only() || pdh
    }
}

/// One reading of all counters. `NAN` means the counter is unavailable in this sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiagSample {
    pub at: f32,
    values: [f32; Metric::COUNT],
    pub logical: u16,
    pub busiest_core: u8,
    pub busiest_core_perf: f32,
}

impl Default for DiagSample {
    fn default() -> Self {
        Self {
            at: 0.0,
            values: [f32::NAN; Metric::COUNT],
            logical: 0,
            busiest_core: u8::MAX,
            busiest_core_perf: f32::NAN,
        }
    }
}

impl DiagSample {
    pub fn new(at: f32) -> Self {
        Self {
            at,
            ..Default::default()
        }
    }

    pub fn get(&self, m: Metric) -> Option<f32> {
        let v = self.values[m.index()];
        v.is_finite().then_some(v)
    }

    pub fn set(&mut self, m: Metric, v: Option<f64>) {
        self.values[m.index()] = v
            .map(|x| x as f32)
            .filter(|x| x.is_finite())
            .unwrap_or(f32::NAN);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Stat {
    pub count: u64,
    pub bad: u64,
    pub last_bad: Option<f32>,
    pub max: f32,
    pub max_at: Option<f32>,
    pub min: f32,
    pub min_at: Option<f32>,
}

impl Default for Stat {
    fn default() -> Self {
        Self {
            count: 0,
            bad: 0,
            last_bad: None,
            max: f32::NAN,
            max_at: None,
            min: f32::NAN,
            min_at: None,
        }
    }
}

/// Current and peak use of one GPU engine, folded by engine type and adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct EngineStat {
    pub current: f32,
    pub peak: f32,
    pub peak_at: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub id: u64,
    pub label: String,
    pub at: f32,
    pub pending: bool,
    pub samples: Vec<DiagSample>,
}

#[derive(Clone, Debug, Default)]
pub struct Shared {
    pub seq: u64,
    pub latest: DiagSample,
    pub ring: VecDeque<DiagSample>,
    pub stats: [Stat; Metric::COUNT],
    pub engines: HashMap<String, EngineStat>,
    pub marks: Vec<Mark>,
    /// Counter paths that are absent on this machine, or reasons for a non-PDH downgrade.
    pub missing: Vec<&'static str>,
    /// Windows PDH is providing the exact counters.
    pub pdh: bool,
    pub interval_ms: u64,
    next_mark: u64,
}

impl Shared {
    fn publish(&mut self, sample: DiagSample, engines: Vec<(String, f32)>) {
        self.seq = self.seq.wrapping_add(1);
        for m in Metric::ALL {
            let Some(v) = sample.get(m) else { continue };
            let st = &mut self.stats[m.index()];
            st.count += 1;
            if st.max_at.is_none_or(|_| v > st.max) {
                st.max = v;
                st.max_at = Some(sample.at);
            }
            if st.min_at.is_none_or(|_| v < st.min) {
                st.min = v;
                st.min_at = Some(sample.at);
            }
            if m.is_bad(&sample) {
                st.bad += 1;
                st.last_bad = Some(sample.at);
            }
        }
        if self.ring.len() >= RING_SAMPLES {
            self.ring.pop_front();
        }
        for mark in &mut self.marks {
            if !mark.pending {
                continue;
            }
            if sample.at > mark.at + POST_SECS {
                mark.pending = false;
            } else if sample.at > mark.at {
                mark.samples.push(sample);
            }
        }
        for (name, value) in engines {
            let stat = self.engines.entry(name).or_default();
            stat.current = value;
            if stat.peak_at.is_none_or(|_| value > stat.peak) {
                stat.peak = value;
                stat.peak_at = Some(sample.at);
            }
        }
        self.latest = sample;
        self.ring.push_back(sample);
    }

    fn pre_window(&self, at: f32) -> Vec<DiagSample> {
        self.ring
            .iter()
            .copied()
            .filter(|s| s.at >= at - PRE_SECS)
            .collect()
    }
}

/// What the page reads once per new sample.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub seq: u64,
    pub interval_ms: u64,
    pub latest: DiagSample,
    pub stats: [Stat; Metric::COUNT],
    /// P99 for metrics where high is worse, P1 for the others.
    pub pct: [Option<f32>; Metric::COUNT],
    pub ring_secs: f32,
    pub spark: Vec<DiagSample>,
    /// GPU engines sorted by current utilization, desc.
    pub engines: Vec<(String, EngineStat)>,
    pub marks: Vec<Mark>,
    pub missing: Vec<&'static str>,
    pub pdh: bool,
    pub started: bool,
    pub paused: bool,
}

/// The sampler. Dropping it stops its thread.
pub struct Sampler {
    shared: Arc<Mutex<Shared>>,
    tx: mpsc::Sender<Cmd>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

enum Cmd {
    Interval(u64),
    Pause(bool),
}

impl Sampler {
    pub fn start(interval_ms: u64) -> Self {
        let interval_ms = nearest_interval(interval_ms);
        let shared = Arc::new(Mutex::new(Shared {
            interval_ms,
            // Until the sampler thread reports back, assume the downgrade; on Windows it
            // replaces this with the paths of counters this machine actually lacks.
            missing: Metric::ALL
                .into_iter()
                .filter(|m| !m.available(false))
                .filter_map(|m| m.unavailable(false))
                .collect(),
            ..Default::default()
        }));
        let (tx, rx) = mpsc::channel::<Cmd>();
        let stop = Arc::new(AtomicBool::new(false));
        let thread_shared = Arc::clone(&shared);
        let thread_stop = Arc::clone(&stop);
        let join = thread::Builder::new()
            .name("tmop-fast-diag".to_owned())
            .spawn(move || run(thread_shared, thread_stop, rx, interval_ms))
            .ok();
        Self {
            shared,
            tx,
            stop,
            join,
        }
    }

    pub fn set_interval(&self, interval_ms: u64) {
        let ms = nearest_interval(interval_ms);
        let _ = self.tx.send(Cmd::Interval(ms));
    }

    pub fn set_paused(&self, paused: bool) {
        let _ = self.tx.send(Cmd::Pause(paused));
    }

    pub fn seq(&self) -> u64 {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .seq
    }

    /// Add a mark at the latest sample; the 10 s before are taken from the ring and the
    /// sampler thread appends 10 s after.
    pub fn mark(&self, label: String) -> Option<u64> {
        let mut g = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        if g.ring.is_empty() {
            return None;
        }
        let at = g.latest.at;
        g.next_mark += 1;
        let id = g.next_mark;
        let samples = g.pre_window(at);
        g.marks.push(Mark {
            id,
            label,
            at,
            pending: true,
            samples,
        });
        while g.marks.len() > MAX_MARKS {
            g.marks.remove(0);
        }
        Some(id)
    }

    /// Start a fresh run: samples, stats, marks and the live view are cleared.
    pub fn reset(&self) {
        let mut g = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        g.ring.clear();
        g.stats = [Stat::default(); Metric::COUNT];
        g.engines.clear();
        g.marks.clear();
        g.latest = DiagSample::default();
        g.seq = g.seq.wrapping_add(1);
    }

    pub fn view(&self) -> View {
        let g = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        let mut v = View {
            seq: g.seq,
            interval_ms: g.interval_ms,
            latest: g.latest,
            stats: g.stats,
            marks: g.marks.clone(),
            engines: g.engines.iter().map(|(k, e)| (k.clone(), *e)).collect(),
            missing: g.missing.clone(),
            pdh: g.pdh,
            started: !g.ring.is_empty(),
            paused: false,
            ..Default::default()
        };
        v.spark = g.ring.iter().rev().take(240).rev().copied().collect();
        v.engines.sort_by(|a, b| b.1.current.total_cmp(&a.1.current).then_with(|| a.0.cmp(&b.0)));
        if let (Some(first), Some(last)) = (g.ring.front(), g.ring.back()) {
            v.ring_secs = (last.at - first.at).max(0.0);
        }
        for m in Metric::ALL {
            v.pct[m.index()] = percentile(&g.ring, m, m.higher_is_worse());
        }
        v
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn percentile(ring: &VecDeque<DiagSample>, m: Metric, high: bool) -> Option<f32> {
    let mut values: Vec<f32> = ring.iter().filter_map(|s| s.get(m)).collect();
    if values.is_empty() {
        return None;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    let idx = if high {
        ((values.len() as f64 * 0.99) as usize).min(values.len() - 1)
    } else {
        ((values.len() as f64 * 0.01) as usize).min(values.len() - 1)
    };
    Some(values[idx])
}

fn run(shared: Arc<Mutex<Shared>>, stop: Arc<AtomicBool>, rx: mpsc::Receiver<Cmd>, interval_ms: u64) {
    use sysinfo::{Disks, Networks, System};

    let mut system = System::new_all()
        .or_else(|_| System::new())
        .expect("sysinfo could not be initialized");
    let mut disks = Disks::new_with_refreshed_list()
        .or_else(|_| Disks::new())
        .expect("disk list could not be initialized");
    let mut networks = Networks::new_with_refreshed_list()
        .or_else(|_| Networks::new())
        .expect("network list could not be initialized");
    let logical = system.cpus().len().max(1) as u16;

    #[cfg(windows)]
    let pdh = crate::core::pdh::Pdh::new();
    #[cfg(windows)]
    if let Some(ref query) = pdh {
        use crate::core::pdh::COUNTERS;
        let absent: Vec<&'static str> = COUNTERS
            .iter()
            .filter(|(key, _)| !query.has(key))
            .map(|(_, path)| *path)
            .collect();
        if let Ok(mut guard) = shared.lock() {
            guard.pdh = true;
            guard.missing = absent;
        }
    }

    let start = Instant::now();
    let mut interval = Duration::from_millis(interval_ms);
    let mut next = Instant::now() + interval;
    let mut paused = false;
    let mut warmup = 2;
    let mut prev_disk = (0.0_f64, 0.0_f64);
    let mut prev_net = (0.0_f64, 0.0_f64);
    let mut prev_at = Instant::now();

    while !stop.load(Ordering::Relaxed) {
        let wait = next.saturating_duration_since(Instant::now());
        match rx.recv_timeout(wait.max(Duration::from_millis(1))) {
            Ok(Cmd::Interval(ms)) => {
                interval = Duration::from_millis(ms);
                if let Ok(mut g) = shared.lock() {
                    g.interval_ms = ms;
                }
                next = Instant::now() + interval;
                continue;
            }
            Ok(Cmd::Pause(value)) => {
                paused = value;
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if Instant::now() < next {
            continue;
        }

        system.refresh_cpu_usage();
        system.refresh_memory();
        disks.refresh(true);
        networks.refresh(true);

        if paused {
            next += interval;
            if next <= Instant::now() {
                next = Instant::now() + interval;
            }
            continue;
        }

        let now = Instant::now();
        let elapsed = now.duration_since(prev_at).as_secs_f64().max(0.001);
        prev_at = now;
        let mut read = 0.0_f64;
        let mut written = 0.0_f64;
        for disk in disks.iter() {
            let usage = disk.usage();
            read += usage.read_bytes as f64;
            written += usage.written_bytes as f64;
        }
        // sysinfo's disk counters are cumulative bytes; the ordinary sampler uses the same idea.
        let disk_read = ((read - prev_disk.0).max(0.0) / elapsed / MB) as f32;
        let disk_write = ((written - prev_disk.1).max(0.0) / elapsed / MB) as f32;
        prev_disk = (read, written);

        let mut rx_bytes = 0.0_f64;
        let mut tx_bytes = 0.0_f64;
        for data in networks.iter().map(|(_, data)| data) {
            rx_bytes += data.received() as f64;
            tx_bytes += data.transmitted() as f64;
        }
        let net_rx = ((rx_bytes - prev_net.0).max(0.0) / elapsed / MB) as f32;
        let net_tx = ((tx_bytes - prev_net.1).max(0.0) / elapsed / MB) as f32;
        prev_net = (rx_bytes, tx_bytes);

        // The first rate readings of a fresh query can be wild; settle them before publishing.
        if warmup > 0 {
            #[cfg(windows)]
            if let Some(ref query) = pdh {
                query.collect();
            }
            warmup -= 1;
            next += interval;
            if next <= Instant::now() {
                next = Instant::now() + interval;
            }
            continue;
        }

        let mut sample = DiagSample::new(start.elapsed().as_secs_f32());
        sample.logical = logical;
        let mut busiest = (0.0_f32, u8::MAX);
        for (index, cpu) in system.cpus().iter().enumerate() {
            let usage = cpu.usage().clamp(0.0, 100.0);
            if usage > busiest.0 {
                busiest = (usage, index.min(u8::MAX as usize) as u8);
            }
        }
        sample.busiest_core = busiest.1;
        let total = system.global_cpu_usage().clamp(0.0, 100.0);
        let mem_total = system.total_memory() as f64;
        let swap_total = system.total_swap() as f64;
        let mem_used = system.used_memory() as f64;
        let swap_used = system.used_swap() as f64;
        let commit_pct = if mem_total + swap_total > 0.0 {
            (mem_used + swap_used) / (mem_total + swap_total) * 100.0
        } else {
            0.0
        };
        let pagefile_pct = if swap_total > 0.0 {
            swap_used / swap_total * 100.0
        } else {
            0.0
        };
        let load = System::load_average().map(|l| l.one as f32).unwrap_or(0.0);

        sample.set(Metric::CommitPct, Some(commit_pct));
        sample.set(Metric::PagefilePct, Some(pagefile_pct));
        sample.set(Metric::AvailableMb, Some(system.available_memory() as f64 / MB));
        sample.set(Metric::CpuPct, Some(total as f64));
        sample.set(Metric::BusiestCorePct, Some(busiest.0 as f64));
        sample.set(Metric::ProcessorQueue, Some(load as f64));
        sample.set(Metric::DiskRead, Some(disk_read as f64));
        sample.set(Metric::DiskWrite, Some(disk_write as f64));
        sample.set(Metric::NetRx, Some(net_rx as f64));
        sample.set(Metric::NetTx, Some(net_tx as f64));

        #[cfg(windows)]
        let mut engines: Vec<(String, f32)> = Vec::new();
        #[cfg(not(windows))]
        let engines: Vec<(String, f32)> = Vec::new();

        #[cfg(windows)]
        if let Some(ref query) = pdh {
            use crate::core::pdh as winpdh;
            query.collect();

            let commit = query.value("commit").unwrap_or(0.0);
            let limit = query.value("commit_limit").unwrap_or(0.0);
            if limit > 0.0 {
                sample.set(Metric::CommitPct, Some(commit / limit * 100.0));
            }
            sample.set(Metric::PagefilePct, query.value("pagefile"));
            sample.set(Metric::PagesInput, query.value("pages_input"));
            sample.set(Metric::AvailableMb, query.value("available"));
            sample.set(Metric::DpcPct, query.value("dpc"));
            sample.set(Metric::InterruptPct, query.value("interrupt"));
            sample.set(Metric::CpuPerfPct, query.value("cpu_perf"));
            sample.set(Metric::CpuPct, query.value("cpu"));
            sample.set(Metric::ProcessorQueue, query.value("processor_queue"));
            sample.set(Metric::DiskQueue, query.value("disk_queue"));
            sample.set(Metric::DiskTimePct, query.value("disk_time"));

            // One saturated core must not be hidden by the machine-wide average. Only processor
            // group 0 is considered, matching the core view on the System page.
            let usages = query.array("cpu_each");
            let perfs = query.array("cpu_perf_each");
            let mut busiest: Option<(f32, u8, Option<f32>)> = None;
            for (name, value) in &usages {
                let Some(core) = winpdh::core_index(name) else { continue };
                let pct = (*value as f32).clamp(0.0, 100.0);
                let perf = perfs
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, value)| *value as f32)
                    .filter(|value| value.is_finite());
                if busiest.is_none_or(|(old, ..)| pct > old) {
                    busiest = Some((pct, core, perf));
                }
            }
            if let Some((pct, core, perf)) = busiest {
                sample.busiest_core = core;
                sample.busiest_core_perf = perf.unwrap_or(f32::NAN);
                sample.set(Metric::BusiestCorePct, Some(pct as f64));
                if pct >= 60.0 {
                    sample.set(Metric::BusiestCorePerfPct, perf.map(f64::from));
                }
            }

            // A process has one instance per GPU context; fold by adapter and engine type.
            let mut folded: HashMap<String, f64> = HashMap::new();
            for (name, value) in query.array("gpu_engine") {
                if let Some((_, luid, engine)) = winpdh::parse_gpu_instance(&name) {
                    *folded
                        .entry(format!("{engine} · {}", winpdh::short_luid(&luid)))
                        .or_default() += value;
                }
            }
            engines = folded
                .into_iter()
                .map(|(name, value)| (name, value.min(100.0) as f32))
                .collect();
            sample.set(
                Metric::GpuPct,
                engines.iter().map(|(_, value)| *value).reduce(f32::max).map(f64::from),
            );
        }

        if let Ok(mut g) = shared.lock() {
            g.publish(sample, engines);
        }
        next += interval;
        if next <= Instant::now() {
            next = Instant::now() + interval;
        }
    }
}

/// One row of a mark's before/after analysis.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkRow {
    pub metric: Metric,
    pub before: Option<f32>,
    pub at_mark: Option<f32>,
    pub worst: Option<f32>,
    pub worst_offset: Option<f32>,
    pub first_bad: Option<f32>,
    pub bad: u32,
}

pub fn mark_rows(mark: &Mark) -> Vec<MarkRow> {
    Metric::ALL
        .into_iter()
        .map(|m| {
            let mut worst: Option<(f32, f32)> = None;
            let mut first_bad = None;
            let mut bad = 0;
            let mut before = (0.0_f64, 0usize);
            let mut at_mark = None;
            for s in &mark.samples {
                let Some(v) = s.get(m) else { continue };
                let rel = s.at - mark.at;
                if rel < 0.0 {
                    before.0 += v as f64;
                    before.1 += 1;
                }
                if rel <= 0.0 {
                    at_mark = Some(v);
                }
                let better = |a: f32, b: f32| {
                    if m.higher_is_worse() { a > b } else { a < b }
                };
                if worst.is_none_or(|(w, _)| better(v, w)) {
                    worst = Some((v, rel));
                }
                if m.is_bad(s) {
                    bad += 1;
                    if first_bad.is_none_or(|f| rel < f) {
                        first_bad = Some(rel);
                    }
                }
            }
            MarkRow {
                metric: m,
                before: (before.1 > 0).then(|| (before.0 / before.1 as f64) as f32),
                at_mark,
                worst: worst.map(|w| w.0),
                worst_offset: worst.map(|w| w.1),
                first_bad,
                bad,
            }
        })
        .collect()
}

pub fn busiest_at(mark: &Mark) -> Option<(u8, f32, Option<f32>)> {
    let s = mark
        .samples
        .iter()
        .rfind(|s| s.at <= mark.at)
        .or_else(|| mark.samples.first())?;
    if s.busiest_core == u8::MAX {
        return None;
    }
    let perf = s.busiest_core_perf.is_finite().then_some(s.busiest_core_perf);
    Some((s.busiest_core, s.get(Metric::BusiestCorePct)?, perf))
}

/// The JSON payload copied by "Copy report": enough to analyse a run without the app.
pub fn report_json(view: &View) -> String {
    let pdh = view.pdh;
    let metrics: Vec<serde_json::Value> = Metric::ALL
        .into_iter()
        .map(|m| {
            let st = &view.stats[m.index()];
            let worst = if m.higher_is_worse() { st.max } else { st.min };
            serde_json::json!({
                "key": m.key(),
                "label": m.label(),
                "available": m.available(pdh),
                "source": m.source(pdh),
                "unavailableReason": m.unavailable(pdh),
                "current": view.latest.get(m),
                "worst": if worst.is_nan() { None } else { Some(worst) },
                "pct": view.pct[m.index()],
                "thresholdHits": st.bad,
                "samples": st.count,
                "threshold": m.threshold_text(),
            })
        })
        .collect();
    let marks: Vec<serde_json::Value> = view
        .marks
        .iter()
        .map(|mk| {
            let rows: Vec<serde_json::Value> = mark_rows(mk)
                .into_iter()
                .map(|r| {
                    serde_json::json!({
                        "key": r.metric.key(),
                        "before": r.before,
                        "atMark": r.at_mark,
                        "worst": r.worst,
                        "worstOffsetSeconds": r.worst_offset,
                        "firstThresholdOffsetSeconds": r.first_bad,
                        "thresholdHits": r.bad,
                    })
                })
                .collect();
            let busiest = busiest_at(mk).map(|(core, pct, perf)| {
                serde_json::json!({ "core": core, "processorTime": pct, "processorPerformance": perf })
            });
            serde_json::json!({
                "id": mk.id,
                "time": mk.label,
                "secondsSinceStart": mk.at,
                "pending": mk.pending,
                "samples": mk.samples.len(),
                "busiestCore": busiest,
                "metrics": rows,
            })
        })
        .collect();
    let engines: Vec<serde_json::Value> = view
        .engines
        .iter()
        .map(|(name, stat)| {
            serde_json::json!({
                "name": name,
                "currentPct": stat.current,
                "peakPct": stat.peak,
                "peakAtSeconds": stat.peak_at,
            })
        })
        .collect();
    serde_json::json!({
        "tool": "TMOP NSH diagnostics",
        "sampledEveryMs": view.interval_ms,
        "observedSeconds": view.latest.at,
        "ringSeconds": view.ring_secs,
        "logicalProcessors": view.latest.logical,
        "dataSource": if pdh { "Windows PDH + sysinfo" } else { "sysinfo" },
        "unavailableCounters": view.missing,
        "metrics": metrics,
        "gpuEngines": engines,
        "marks": marks,
    })
    .to_string()
}
