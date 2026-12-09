//! Plain data structures shared between the sampler and the UI layer.

/// A system-wide sample taken on every sampler tick.
#[derive(Clone, Default)]
pub struct SystemSnapshot {
    pub cpu_usage: f32,
    pub per_core: Vec<f32>,
    pub cpu_freq_mhz: u64,
    pub mem_used: u64,
    pub mem_total: u64,
    pub mem_available: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    pub disk_read_bps: f64,
    pub disk_write_bps: f64,
    pub net_rx_bps: f64,
    pub net_tx_bps: f64,
    pub process_count: usize,
    pub uptime: u64,
    pub disks: Vec<DiskInfo>,
    pub networks: Vec<NetInfo>,
}

impl SystemSnapshot {
    pub fn mem_percent(&self) -> f32 {
        if self.mem_total == 0 {
            0.0
        } else {
            (self.mem_used as f64 / self.mem_total as f64 * 100.0) as f32
        }
    }

    pub fn disk_bps(&self) -> f64 {
        self.disk_read_bps + self.disk_write_bps
    }

    pub fn net_bps(&self) -> f64 {
        self.net_rx_bps + self.net_tx_bps
    }

    pub fn busiest_core(&self) -> f32 {
        self.per_core.iter().copied().fold(0.0, f32::max)
    }
}

#[derive(Clone, Default)]
pub struct DiskInfo {
    pub name: String,
    pub mount: String,
    pub file_system: String,
    pub kind: String,
    pub total: u64,
    pub available: u64,
    pub read_bps: f64,
    pub write_bps: f64,
}

#[derive(Clone, Default)]
pub struct NetInfo {
    pub name: String,
    pub received_bps: f64,
    pub transmitted_bps: f64,
    pub total_received: u64,
    pub total_transmitted: u64,
    pub mac: String,
    pub ips: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ProcState {
    #[default]
    Unknown,
    Run,
    Sleep,
    Idle,
    Stop,
    Zombie,
    Dead,
    Suspended,
}

#[derive(Clone, Default)]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent: Option<u32>,
    pub name: String,
    /// Percentage of the whole machine (all logical cores).
    pub cpu_pct: f32,
    /// Resident memory: the working set on Windows, the RSS elsewhere.
    pub memory: u64,
    /// Memory the process keeps to itself: the private commit on Windows
    /// (`PrivateUsage`), the virtual size elsewhere.
    pub private_memory: u64,
    pub disk_read_bps: f64,
    pub disk_write_bps: f64,
    pub state: ProcState,
    pub exe: String,
    pub cmd: String,
    pub user: String,
    pub run_time: u64,
}

impl ProcessInfo {
    pub fn disk_bps(&self) -> f64 {
        self.disk_read_bps + self.disk_write_bps
    }
}

/// One point of the short-term history used by the overview sparklines.
#[derive(Clone, Copy, Default)]
pub struct HistoryPoint {
    pub cpu: f32,
    pub memory_pct: f32,
    pub disk_bps: f64,
    pub net_bps: f64,
}

/// Relatively static machine information, collected by the sampler thread.
#[derive(Clone, Default)]
pub struct SystemDetails {
    pub os_name: String,
    pub os_version: String,
    pub kernel_version: String,
    pub host_name: String,
    pub user_name: String,
    pub cpu_brand: String,
    pub cpu_arch: String,
    pub physical_cores: usize,
    pub logical_cores: usize,
    pub boot_time: u64,
    pub disks: Vec<DiskInfo>,
    pub networks: Vec<NetInfo>,
}
