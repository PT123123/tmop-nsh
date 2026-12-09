//! Reactive application state: the sampler snapshot, the current page and the
//! derived process table.
//!
//! Samples are published by the background sampler. A one-second tick copies
//! only changed snapshots into a signal, so the UI redraws at most once per
//! sampler tick while all page content stays plain Rust.

use crate::core::diagnostics::DiagView;
use crate::core::fast_diag::{self, View as FastView};
use crate::core::format as fmt;
use crate::core::model::{HistoryPoint, ProcState, ProcessInfo, SystemDetails, SystemSnapshot};
use crate::core::processes;
use crate::core::sampler::{Sampler, Shared};
use nsh_core::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

/// The samplers, started once for the process lifetime.
static SAMPLER: OnceLock<Sampler> = OnceLock::new();
static FAST_SAMPLER: OnceLock<fast_diag::Sampler> = OnceLock::new();

fn shared() -> Arc<Mutex<Shared>> {
    SAMPLER
        .get_or_init(|| Sampler::start(2_000))
        .shared()
}

fn fast_sampler() -> &'static fast_diag::Sampler {
    FAST_SAMPLER.get_or_init(|| fast_diag::Sampler::start(200))
}

/// Everything a page draws, published as one immutable value per tick.
#[derive(Clone, Default)]
pub struct UiData {
    pub snap: SystemSnapshot,
    pub procs: Vec<ProcessInfo>,
    pub diag: DiagView,
    pub details: SystemDetails,
    pub history: Vec<HistoryPoint>,
    pub updated: String,
}

/// The signals every part of the UI shares.
#[derive(Clone)]
pub struct Base {
    pub page: Signal<u8>,
    pub data: Signal<Arc<UiData>>,
    pub search: Signal<String>,
    pub filter: Signal<u8>,
    pub sort: Signal<u8>,
    pub asc: Signal<bool>,
    pub selected: Signal<u32>,
    pub notice: Signal<String>,
    pub shared: Arc<Mutex<Shared>>,
    /// Fast diagnostics view, published independently of the 2 s system snapshot.
    pub fast: Signal<Arc<FastView>>,
    pub diag_interval: Signal<u64>,
    pub keep_sampling: Signal<bool>,
    pub diag_paused: Signal<bool>,
    pub guide: Signal<bool>,
    pub selected_mark: Signal<u64>,
    pub consumer_sort: Signal<u8>,
    pub consumer_asc: Signal<bool>,
    pub consumer_filter: Signal<String>,
    pub top_sort: Signal<u8>,
    last_seq: Rc<Cell<u64>>,
    last_fast_seq: Rc<Cell<u64>>,
    last_press: Rc<Cell<(u32, std::time::Instant)>>,
}

impl Base {
    pub fn new() -> Self {
        Self {
            page: signal(0_u8),
            data: signal_with(
                Arc::new(UiData::default()),
                SignalEquals::Never,
            ),
            search: signal(String::new()),
            filter: signal(0_u8),
            sort: signal(0_u8),
            asc: signal(false),
            selected: signal(u32::MAX),
            notice: signal(String::new()),
            shared: shared(),
            fast: signal_with(Arc::new(FastView::default()), SignalEquals::Never),
            diag_interval: signal(200_u64),
            keep_sampling: signal(false),
            diag_paused: signal(false),
            guide: signal(false),
            selected_mark: signal(0_u64),
            consumer_sort: signal(0_u8),
            consumer_asc: signal(false),
            consumer_filter: signal(String::new()),
            top_sort: signal(0_u8),
            last_seq: Rc::new(Cell::new(0)),
            last_fast_seq: Rc::new(Cell::new(0)),
            last_press: Rc::new(Cell::new((u32::MAX, std::time::Instant::now()))),
        }
    }

    pub fn refresh(&self) {
        let seq = {
            let guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            guard.system_seq
        };
        if seq == 0 || self.last_seq.get() == seq {
            return;
        }
        self.last_seq.set(seq);
        let data = {
            let guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            UiData {
                snap: guard.system.clone(),
                procs: guard.processes.clone(),
                diag: guard.diag.view(),
                details: guard.details.clone(),
                history: guard.history.iter().copied().collect(),
                updated: fmt::clock_now(),
            }
        };
        self.data.set(Arc::new(data));
    }

    /// Publishes a new fast-diagnostics sample. Called at 100 ms so a 100 ms sampler is not
    /// hidden behind the ordinary 1 s UI tick; unchanged sequences are ignored.
    pub fn refresh_fast(&self) {
        let sampler = fast_sampler();
        let seq = sampler.seq();
        if seq == 0 || self.last_fast_seq.get() == seq {
            return;
        }
        self.last_fast_seq.set(seq);
        self.fast.set(Arc::new(sampler.view()));
    }

    /// Rebuilds the UI data now, even without a new sampler tick.
    pub fn reload(&self) {
        self.last_seq.set(0);
        self.refresh();
        self.last_fast_seq.set(0);
        self.refresh_fast();
    }

    pub fn set_interval(&self, ms: u64) {
        let ms = fast_diag::nearest_interval(ms);
        fast_sampler().set_interval(ms);
        self.diag_interval.set(ms);
        self.notice.set(format!("采样间隔 {}", interval_text(ms)));
    }

    /// Pause when the user asked for it, or when the diagnostics page is closed and they did
    /// not enable background sampling. Called from the page/keep/pause effects.
    pub fn sync_sampling(&self) {
        let user_paused = self.diag_paused.get();
        let on_page = self.page.get() == 2;
        let keep = self.keep_sampling.get();
        fast_sampler().set_paused(user_paused || (!on_page && !keep));
    }

    pub fn toggle_pause(&self) {
        let paused = !self.diag_paused.get();
        self.diag_paused.set(paused);
        self.sync_sampling();
        self.notice.set(if paused {
            "快速采样已暂停".to_owned()
        } else {
            "快速采样已继续".to_owned()
        });
    }

    pub fn clear_diag(&self) {
        fast_sampler().reset();
        self.selected_mark.set(0);
        self.reload();
        self.notice.set("统计已清空".to_owned());
    }

    pub fn mark(&self) {
        let label = fmt::clock_now();
        match fast_sampler().mark(label) {
            Some(id) => {
                self.selected_mark.set(id);
                self.reload();
                self.notice.set("已标记：前后 10 秒已保留".to_owned());
            }
            None => self.notice.set("尚无样本，无法标记".to_owned()),
        }
    }

    pub fn copy_report(&self) {
        let view = self.fast.with(|view| fast_diag::report_json(view));
        let _ = set_clipboard_text(view);
        self.notice.set("诊断报告（JSON）已复制".to_owned());
    }

    pub fn kill_selected(&self) {
        let pid = self.selected.get();
        if pid == u32::MAX {
            return;
        }
        let message = match processes::end_task(pid) {
            Ok(()) => format!("已请求结束 PID {pid}"),
            Err(error) => error,
        };
        {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            guard.force_refresh = true;
        }
        self.notice.set(message);
    }

    pub fn copy_selected(&self, command: bool) {
        let text = self.rows_text(command);
        if text.is_empty() {
            return;
        }
        let _ = set_clipboard_text(text);
        self.notice.set(if command {
            "命令行已复制".to_owned()
        } else {
            "路径已复制".to_owned()
        });
    }

    /// Reveals the selected process's executable in the file manager.
    pub fn open_selected_location(&self) {
        let path = self.rows_text(false);
        if path.is_empty() {
            self.notice.set("该进程没有可执行文件路径".to_owned());
            return;
        }
        let _ = reveal_path(path);
        self.notice.set("已在文件管理器中定位".to_owned());
    }

    /// Selects a row and opens its location on the second press within 400 ms.
    pub fn press_process(&self, pid: u32) {
        let now = std::time::Instant::now();
        let last = self.last_press.get();
        self.last_press.set((pid, now));
        self.selected.set(pid);
        if last.0 == pid && now.duration_since(last.1) < std::time::Duration::from_millis(400) {
            self.open_selected_location();
        }
    }

    fn rows_text(&self, command: bool) -> String {
        let pid = self.selected.get();
        if pid == u32::MAX {
            return String::new();
        }
        let rows = self.data.with(|data| {
            data.procs
                .iter()
                .find(|process| process.pid == pid)
                .map(|process| {
                    if command && !process.cmd.is_empty() {
                        process.cmd.clone()
                    } else {
                        process.exe.clone()
                    }
                })
        });
        rows.unwrap_or_default()
    }
}

impl Default for Base {
    fn default() -> Self {
        Self::new()
    }
}

/// One row of the process table, flattened and formatted.
#[derive(Clone, Default, PartialEq)]
pub struct ProcRow {
    pub pid: u32,
    pub name: String,
    pub user: String,
    pub state: String,
    pub cpu: f32,
    pub cpu_text: String,
    pub mem: u64,
    pub mem_text: String,
    pub private_mem: u64,
    pub private_text: String,
    pub disk: f64,
    pub disk_text: String,
    pub run_time: String,
    pub exe: String,
    pub cmd: String,
    pub parent: String,
}

/// The UI handle: shared signals plus the derived, filtered process table.
#[derive(Clone)]
pub struct Ui {
    pub base: Base,
    pub rows: Memo<Vec<ProcRow>>,
    /// The selected mark's before/at/worst analysis, recomputed only when the mark or the
    /// sampler view changes.
    pub mark_rows: Memo<Vec<fast_diag::MarkRow>>,
    /// Top consumers for the diagnostics page, sorted by its own controls.
    pub consumers: Memo<Vec<ProcRow>>,
    /// Top consumers for the overview page, sorted by its own controls.
    pub top: Memo<Vec<ProcRow>>,
}

impl std::ops::Deref for Ui {
    type Target = Base;

    fn deref(&self) -> &Base {
        &self.base
    }
}

impl Ui {
    pub fn new() -> Self {
        let base = Base::new();
        let source = base.clone();
        let rows = computed(move || build_rows(&source));
        let mark_source = base.clone();
        let mark_rows = computed(move || {
            let id = mark_source.selected_mark.get();
            if id == 0 {
                return Vec::new();
            }
            mark_source.fast.with(|view| {
                view.marks
                    .iter()
                    .find(|mark| mark.id == id)
                    .map(fast_diag::mark_rows)
                    .unwrap_or_default()
            })
        });
        let consumer_source = base.clone();
        let consumers = computed(move || build_consumers(&consumer_source));
        let top_source = base.clone();
        let top = computed(move || build_top(&top_source));
        Self {
            base,
            rows,
            mark_rows,
            consumers,
            top,
        }
    }
}

impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}

fn build_rows(base: &Base) -> Vec<ProcRow> {
    let search = base.search.get().trim().to_lowercase();
    let filter = base.filter.get();
    let sort = base.sort.get();
    let asc = base.asc.get();
    let mut rows: Vec<ProcRow> = base
        .data
        .with(|data| {
            data.procs
                .iter()
                .filter(|process| accepts(process, filter))
                .filter(|process| {
                    search.is_empty()
                        || process.name.to_lowercase().contains(&search)
                        || process.user.to_lowercase().contains(&search)
                        || process.cmd.to_lowercase().contains(&search)
                        || process.pid.to_string().contains(&search)
                })
                .map(row_of)
                .collect()
        });
    rows.sort_by(|a, b| {
        let order = match sort {
            1 => b.mem.cmp(&a.mem),
            2 => b
                .disk
                .partial_cmp(&a.disk)
                .unwrap_or(std::cmp::Ordering::Equal),
            3 => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            4 => a.pid.cmp(&b.pid),
            5 => a.user.cmp(&b.user),
            6 => a.state.cmp(&b.state),
            7 => b.private_mem.cmp(&a.private_mem),
            _ => b
                .cpu
                .partial_cmp(&a.cpu)
                .unwrap_or(std::cmp::Ordering::Equal),
        };
        if asc {
            order.reverse()
        } else {
            order
        }
    });
    rows
}

/// Top consumers on the diagnostics page: same rows, its own sort column and name filter.
fn build_consumers(base: &Base) -> Vec<ProcRow> {
    let search = base.consumer_filter.get().trim().to_lowercase();
    let sort = base.consumer_sort.get();
    let asc = base.consumer_asc.get();
    let mut rows: Vec<ProcRow> = base
        .data
        .with(|data| {
            data.procs
                .iter()
                .filter(|process| {
                    search.is_empty()
                        || process.name.to_lowercase().contains(&search)
                        || process.exe.to_lowercase().contains(&search)
                })
                .map(row_of)
                .collect()
        });
    rows.sort_by(|a, b| {
        let order = match sort {
            1 => b.mem.cmp(&a.mem),
            2 => b.disk.partial_cmp(&a.disk).unwrap_or(std::cmp::Ordering::Equal),
            3 => b.private_mem.cmp(&a.private_mem),
            _ => b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal),
        };
        if asc { order.reverse() } else { order }
    });
    rows.truncate(8);
    rows
}

/// Top consumers on the overview page: sorted by its own column, five rows only.
fn build_top(base: &Base) -> Vec<ProcRow> {
    let sort = base.top_sort.get();
    let mut rows: Vec<ProcRow> = base
        .data
        .with(|data| data.procs.iter().map(row_of).collect());
    rows.sort_by(|a, b| {
        let order = match sort {
            1 => b.mem.cmp(&a.mem),
            2 => b.disk.partial_cmp(&a.disk).unwrap_or(std::cmp::Ordering::Equal),
            3 => b.private_mem.cmp(&a.private_mem),
            _ => b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal),
        };
        order
    });
    rows.truncate(5);
    rows
}

fn accepts(process: &ProcessInfo, filter: u8) -> bool {
    match filter {
        1 => process.state == ProcState::Run,
        2 => matches!(process.state, ProcState::Sleep | ProcState::Idle),
        3 => process.cpu_pct >= 1.0,
        _ => true,
    }
}

fn row_of(process: &ProcessInfo) -> ProcRow {
    ProcRow {
        pid: process.pid,
        name: process.name.clone(),
        user: process.user.clone(),
        state: state_text(process.state).to_owned(),
        cpu: process.cpu_pct,
        cpu_text: fmt::percent(process.cpu_pct),
        mem: process.memory,
        mem_text: fmt::bytes(process.memory),
        private_mem: process.private_memory,
        private_text: fmt::bytes(process.private_memory),
        disk: process.disk_bps(),
        disk_text: fmt::bytes_rate(process.disk_bps()),
        run_time: fmt::duration(process.run_time),
        exe: process.exe.clone(),
        cmd: process.cmd.clone(),
        parent: process
            .parent
            .map(|pid| pid.to_string())
            .unwrap_or_else(|| "-".to_owned()),
    }
}

pub fn state_text(state: ProcState) -> &'static str {
    match state {
        ProcState::Run => "运行",
        ProcState::Sleep => "休眠",
        ProcState::Idle => "空闲",
        ProcState::Stop => "停止",
        ProcState::Zombie => "僵尸",
        ProcState::Dead => "结束",
        ProcState::Suspended => "挂起",
        ProcState::Unknown => "未知",
    }
}

pub fn interval_text(ms: u64) -> String {
    if ms >= 1000 && ms % 1000 == 0 {
        format!("{} s", ms / 1000)
    } else {
        format!("{ms} ms")
    }
}
