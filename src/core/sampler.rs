//! Background sampler. Owns a dedicated `sysinfo::System` and publishes immutable snapshots.
//!
//! The system-level counters are refreshed on every tick (configurable interval, 2 s by default)
//! for the diagnostics page, and the process list is refreshed on the same tick.

use crate::core::diagnostics::Diagnostics;
use crate::core::model::{
    DiskInfo, HistoryPoint, NetInfo, ProcState, ProcessInfo, SystemDetails, SystemSnapshot,
};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use sysinfo::{
    Disks, Networks, Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind, Users,
};

const HISTORY_SAMPLES: usize = 240;
const DETAILS_REFRESH: Duration = Duration::from_secs(10);
const PROCESS_REFRESH: Duration = Duration::from_secs(1);

pub struct Shared {
    pub system: SystemSnapshot,
    pub system_seq: u64,
    pub processes: Vec<ProcessInfo>,
    pub process_seq: u64,
    pub details: SystemDetails,
    pub history: VecDeque<HistoryPoint>,
    pub diag: Diagnostics,
    pub force_refresh: bool,
}

pub struct Sampler {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl Sampler {
    pub fn start(interval_ms: u64) -> Self {
        let interval_ms = interval_ms.clamp(100, 10_000);
        let shared = Arc::new(Mutex::new(Shared {
            system: SystemSnapshot::default(),
            system_seq: 0,
            processes: Vec::new(),
            process_seq: 0,
            details: SystemDetails::default(),
            history: VecDeque::with_capacity(HISTORY_SAMPLES),
            diag: Diagnostics::new(interval_ms),
            force_refresh: false,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let join = {
            let shared = Arc::clone(&shared);
            let stop = Arc::clone(&stop);
            thread::Builder::new()
                .name("tmop-sampler".to_string())
                .spawn(move || run(shared, stop, Duration::from_millis(interval_ms)))
                .ok()
        };
        Self { shared, stop, join }
    }

    pub fn shared(&self) -> Arc<Mutex<Shared>> {
        Arc::clone(&self.shared)
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(shared: Arc<Mutex<Shared>>, stop: Arc<AtomicBool>, interval: Duration) {
    let mut system = System::new_all()
        .or_else(|_| System::new())
        .expect("sysinfo could not be initialized");
    let mut disks = Disks::new_with_refreshed_list()
        .or_else(|_| Disks::new())
        .expect("disk list could not be initialized");
    let mut networks = Networks::new_with_refreshed_list()
        .or_else(|_| Networks::new())
        .expect("network list could not be initialized");
    let users = Users::new_with_refreshed_list().ok();

    // `sysinfo` needs two CPU samples with some time in between to report a usage figure.
    thread::sleep(interval);

    let mut previous_networks: HashMap<String, (u64, u64)> = networks
        .iter()
        .map(|(name, data)| {
            (
                name.to_string_lossy().to_string(),
                (data.received(), data.transmitted()),
            )
        })
        .collect();
    let mut previous_tick = Instant::now();
    let mut last_process_refresh = Instant::now();
    let mut last_details_refresh = Instant::now() - DETAILS_REFRESH;

    while !stop.load(Ordering::Relaxed) {
        thread::sleep(interval);
        let now = Instant::now();
        let elapsed = now.duration_since(previous_tick).as_secs_f64().max(0.001);
        previous_tick = now;

        system.refresh_cpu_usage();
        system.refresh_memory();
        disks.refresh(true);
        networks.refresh(true);

        let per_core: Vec<f32> = system.cpus().iter().map(|cpu| cpu.usage()).collect();
        let cpu_usage = system.global_cpu_usage();
        let cpu_freq_mhz = system
            .cpus()
            .first()
            .map(|cpu| cpu.frequency())
            .unwrap_or(0);

        let mut disk_infos = Vec::with_capacity(disks.len());
        let mut disk_read_bps = 0.0;
        let mut disk_write_bps = 0.0;
        for disk in disks.iter() {
            let usage = disk.usage();
            let read_bps = usage.read_bytes as f64 / elapsed;
            let write_bps = usage.written_bytes as f64 / elapsed;
            disk_read_bps += read_bps;
            disk_write_bps += write_bps;
            disk_infos.push(DiskInfo {
                name: disk.name().to_string_lossy().to_string(),
                mount: disk.mount_point().to_string_lossy().to_string(),
                file_system: disk.file_system().to_string_lossy().to_string(),
                kind: disk.kind().to_string(),
                total: disk.total_space(),
                available: disk.available_space(),
                read_bps,
                write_bps,
            });
        }

        let mut net_infos = Vec::with_capacity(networks.len());
        let mut net_rx_bps = 0.0;
        let mut net_tx_bps = 0.0;
        let mut next_networks = HashMap::with_capacity(networks.len());
        for (name, data) in networks.iter() {
            let name = name.to_string_lossy().to_string();
            let received = data.received();
            let transmitted = data.transmitted();
            let (prev_rx, prev_tx) = previous_networks
                .get(&name)
                .copied()
                .unwrap_or((received, transmitted));
            let rx_bps = received.saturating_sub(prev_rx) as f64 / elapsed;
            let tx_bps = transmitted.saturating_sub(prev_tx) as f64 / elapsed;
            net_rx_bps += rx_bps;
            net_tx_bps += tx_bps;
            next_networks.insert(name.clone(), (received, transmitted));
            net_infos.push(NetInfo {
                name,
                received_bps: rx_bps,
                transmitted_bps: tx_bps,
                total_received: received,
                total_transmitted: transmitted,
                mac: data.mac_address().to_string(),
                ips: data
                    .ip_networks()
                    .iter()
                    .map(|network| network.addr.to_string())
                    .collect(),
            });
        }
        previous_networks = next_networks;
        net_infos.sort_by(|a, b| {
            b.received_bps
                .partial_cmp(&a.received_bps)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let uptime = System::uptime().unwrap_or(0);

        let snapshot = SystemSnapshot {
            cpu_usage,
            per_core,
            cpu_freq_mhz,
            mem_used: system.used_memory(),
            mem_total: system.total_memory(),
            mem_available: system.available_memory(),
            swap_used: system.used_swap(),
            swap_total: system.total_swap(),
            disk_read_bps,
            disk_write_bps,
            net_rx_bps,
            net_tx_bps,
            process_count: system.processes().len(),
            uptime,
            disks: disk_infos,
            networks: net_infos,
        };

        let force_refresh = {
            let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
            let force = guard.force_refresh;
            guard.force_refresh = false;
            force
        };
        let refresh_processes = force_refresh || last_process_refresh.elapsed() >= PROCESS_REFRESH;
        let refresh_details = last_details_refresh.elapsed() >= DETAILS_REFRESH;

        // Collect the process list without holding the shared lock while sysinfo walks the system.
        let processes = if refresh_processes {
            let process_elapsed = last_process_refresh.elapsed().as_secs_f64().max(0.001);
            let logical = system.cpus().len().max(1) as f32;
            system.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing()
                    .with_cpu()
                    .with_memory()
                    .with_disk_usage()
                    .with_exe(UpdateKind::OnlyIfNotSet)
                    .with_cmd(UpdateKind::OnlyIfNotSet)
                    .with_user(UpdateKind::OnlyIfNotSet),
            );
            let mut list = Vec::with_capacity(system.processes().len());
            for (pid, process) in system.processes() {
                let usage = process.disk_usage();
                list.push(ProcessInfo {
                    pid: pid.as_u32(),
                    parent: process.parent().map(Pid::as_u32),
                    name: process.name().to_string_lossy().to_string(),
                    cpu_pct: (process.cpu_usage() / logical).clamp(0.0, 100.0),
                    memory: process.memory(),
                    private_memory: process.virtual_memory(),
                    disk_read_bps: usage.read_bytes as f64 / process_elapsed,
                    disk_write_bps: usage.written_bytes as f64 / process_elapsed,
                    state: map_state(process.status()),
                    exe: process
                        .exe()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                    cmd: process
                        .cmd()
                        .iter()
                        .map(|arg| arg.to_string_lossy().to_string())
                        .collect::<Vec<_>>()
                        .join(" "),
                    user: process
                        .user_id()
                        .and_then(|uid| users.as_ref().and_then(|u| u.get_user_by_id(uid)))
                        .map(|u| u.name().to_string())
                        .unwrap_or_default(),
                    run_time: process.run_time(),
                });
            }
            last_process_refresh = Instant::now();
            Some(list)
        } else {
            None
        };

        {
            let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
            let point = HistoryPoint {
                cpu: snapshot.cpu_usage,
                memory_pct: snapshot.mem_percent(),
                disk_bps: snapshot.disk_bps(),
                net_bps: snapshot.net_bps(),
            };
            guard.diag.push(&snapshot);
            guard.system = snapshot;
            guard.system_seq += 1;
            guard.history.push_back(point);
            while guard.history.len() > HISTORY_SAMPLES {
                guard.history.pop_front();
            }
            if let Some(processes) = processes {
                guard.processes = processes;
                guard.process_seq += 1;
            }
            if refresh_details || guard.details.logical_cores == 0 {
                guard.details = collect_details(&system, &disks, &networks, users.as_ref());
                last_details_refresh = Instant::now();
            }
        }
    }
}

fn collect_details(
    system: &System,
    disks: &Disks,
    networks: &Networks,
    _users: Option<&Users>,
) -> SystemDetails {
    let mut detail_disks: Vec<DiskInfo> = disks
        .iter()
        .map(|disk| DiskInfo {
            name: disk.name().to_string_lossy().to_string(),
            mount: disk.mount_point().to_string_lossy().to_string(),
            file_system: disk.file_system().to_string_lossy().to_string(),
            kind: disk.kind().to_string(),
            total: disk.total_space(),
            available: disk.available_space(),
            read_bps: 0.0,
            write_bps: 0.0,
        })
        .collect();
    detail_disks.sort_by(|a, b| a.mount.cmp(&b.mount));

    let mut detail_networks: Vec<NetInfo> = networks
        .iter()
        .map(|(name, data)| NetInfo {
            name: name.to_string_lossy().to_string(),
            received_bps: 0.0,
            transmitted_bps: 0.0,
            total_received: data.received(),
            total_transmitted: data.transmitted(),
            mac: data.mac_address().to_string(),
            ips: data
                .ip_networks()
                .iter()
                .map(|network| network.addr.to_string())
                .collect(),
        })
        .collect();
    detail_networks.sort_by(|a, b| a.name.cmp(&b.name));

    SystemDetails {
        os_name: System::long_os_version()
            .or_else(|_| System::name())
            .unwrap_or_else(|_| "未知系统".to_string()),
        os_version: System::os_version().unwrap_or_default(),
        kernel_version: System::kernel_version().unwrap_or_default(),
        host_name: System::host_name().unwrap_or_default(),
        user_name: std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_default(),
        cpu_brand: system
            .cpus()
            .first()
            .map(|cpu| cpu.brand().trim().to_string())
            .unwrap_or_default(),
        cpu_arch: System::cpu_arch(),
        physical_cores: System::physical_core_count().unwrap_or(0),
        logical_cores: system.cpus().len(),
        boot_time: System::boot_time().unwrap_or(0),
        disks: detail_disks,
        networks: detail_networks,
    }
}

fn map_state(status: sysinfo::ProcessStatus) -> ProcState {
    use sysinfo::ProcessStatus::*;
    match status {
        Run => ProcState::Run,
        Sleep | Wakekill | Waking | Parked | LockBlocked | UninterruptibleDiskSleep => {
            ProcState::Sleep
        }
        Idle => ProcState::Idle,
        Stop | Tracing => ProcState::Stop,
        Zombie => ProcState::Zombie,
        Dead => ProcState::Dead,
        Suspended => ProcState::Suspended,
        Unknown(_) => ProcState::Unknown,
    }
}
