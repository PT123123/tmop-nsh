//! Human-readable formatting helpers.

const KB: f64 = 1024.0;
const MB: f64 = KB * 1024.0;
const GB: f64 = MB * 1024.0;
const TB: f64 = GB * 1024.0;

pub fn bytes(n: u64) -> String {
    let v = n as f64;
    if v >= TB {
        format!("{:.2} TB", v / TB)
    } else if v >= GB {
        format!("{:.2} GB", v / GB)
    } else if v >= MB {
        format!("{:.1} MB", v / MB)
    } else if v >= KB {
        format!("{:.0} KB", v / KB)
    } else {
        format!("{} B", n)
    }
}

pub fn bytes_rate(bps: f64) -> String {
    let v = bps.max(0.0);
    if v >= TB {
        format!("{:.2} TB/s", v / TB)
    } else if v >= GB {
        format!("{:.2} GB/s", v / GB)
    } else if v >= MB {
        format!("{:.1} MB/s", v / MB)
    } else if v >= KB {
        format!("{:.0} KB/s", v / KB)
    } else {
        format!("{:.0} B/s", v)
    }
}

pub fn percent(v: f32) -> String {
    format!("{v:.1}%")
}

/// Duration in days, hours, minutes and seconds, e.g. `3 天 04:12:33`.
pub fn duration(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let minutes = (secs % 3_600) / 60;
    let seconds = secs % 60;
    if days > 0 {
        format!("{days} 天 {hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    }
}

pub fn timestamp(unix_secs: u64) -> String {
    use chrono::{Local, TimeZone};
    match Local.timestamp_opt(unix_secs as i64, 0).single() {
        Some(dt) => dt.format("%Y-%m-%d %H:%M").to_string(),
        None => "-".to_string(),
    }
}

pub fn clock_now() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

/// Names of the two per-process memory counters. Windows reports the working
/// set and the private commit; the other systems report the resident set and
/// the virtual size, so the labels follow the platform.
pub const WORKING_SET_LABEL: &str = if cfg!(target_os = "windows") {
    "工作集"
} else {
    "常驻内存"
};

pub const PRIVATE_MEMORY_LABEL: &str = if cfg!(target_os = "windows") {
    "私有内存"
} else {
    "虚拟内存"
};

/// What each memory column means, shown as a tooltip next to the header.
pub fn memory_hint() -> &'static str {
    if cfg!(target_os = "windows") {
        "工作集＝驻留物理内存；私有内存＝进程独占的提交量（PrivateUsage）"
    } else {
        "常驻内存＝驻留物理内存（RSS）；虚拟内存＝进程申请的地址空间"
    }
}
