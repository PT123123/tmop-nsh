//! Windows PDH counters for the fast diagnostics sampler.
//!
//! English counter names are used on purpose: they resolve on a localized Windows too. This is
//! the same wrapper TMOP uses, kept separate from `sysinfo` so the sampler can layer exact
//! kernel counters over the cross-platform throughput readings.

use std::collections::HashMap;
use windows::core::PCWSTR;
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW, PDH_FMT, PDH_FMT_COUNTERVALUE,
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_HCOUNTER, PDH_HQUERY,
};

/// PDH_FMT_DOUBLE | PDH_FMT_NOCAP100
const FMT: PDH_FMT = PDH_FMT(0x0000_0200 | 0x0000_8000);
const PDH_MORE_DATA: u32 = 0x8000_07D2;

/// Counters the diagnostics page reads. `_Total` instances give a machine-wide value; `(*)` gives
/// one instance per logical core or GPU engine, read through [`Pdh::array`].
pub const COUNTERS: &[(&str, &str)] = &[
    ("commit", r"\Memory\Committed Bytes"),
    ("commit_limit", r"\Memory\Commit Limit"),
    ("pagefile", r"\Paging File(_Total)\% Usage"),
    ("pages_input", r"\Memory\Pages Input/sec"),
    ("available", r"\Memory\Available MBytes"),
    ("dpc", r"\Processor(_Total)\% DPC Time"),
    ("interrupt", r"\Processor(_Total)\% Interrupt Time"),
    ("cpu", r"\Processor(_Total)\% Processor Time"),
    ("cpu_each", r"\Processor Information(*)\% Processor Time"),
    ("cpu_perf", r"\Processor Information(_Total)\% Processor Performance"),
    ("cpu_perf_each", r"\Processor Information(*)\% Processor Performance"),
    ("processor_queue", r"\System\Processor Queue Length"),
    ("disk_queue", r"\PhysicalDisk(_Total)\Current Disk Queue Length"),
    ("disk_time", r"\PhysicalDisk(_Total)\% Disk Time"),
    ("gpu_engine", r"\GPU Engine(*)\Utilization Percentage"),
];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// An open PDH query. Counters this machine does not have are simply absent; see [`Pdh::has`].
pub struct Pdh {
    query: PDH_HQUERY,
    counters: HashMap<&'static str, PDH_HCOUNTER>,
}

impl Pdh {
    /// Opens a query and adds every known counter. Returns `None` only when the query itself
    /// cannot be opened, in which case the sampler falls back to `sysinfo` values.
    pub fn new() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut counters = HashMap::new();
        for (key, path) in COUNTERS {
            let w = wide(path);
            let mut counter = PDH_HCOUNTER::default();
            if unsafe { PdhAddEnglishCounterW(query, PCWSTR(w.as_ptr()), 0, &mut counter) } == 0 {
                counters.insert(*key, counter);
            }
        }
        unsafe {
            PdhCollectQueryData(query);
        }
        Some(Self { query, counters })
    }

    pub fn collect(&self) {
        unsafe {
            PdhCollectQueryData(self.query);
        }
    }

    pub fn has(&self, key: &str) -> bool {
        self.counters.contains_key(key)
    }

    pub fn value(&self, key: &str) -> Option<f64> {
        let counter = *self.counters.get(key)?;
        let mut value = PDH_FMT_COUNTERVALUE::default();
        let status = unsafe { PdhGetFormattedCounterValue(counter, FMT, None, &mut value) };
        if status != 0 || value.CStatus > 1 {
            return None;
        }
        let result = unsafe { value.Anonymous.doubleValue };
        result.is_finite().then_some(result)
    }

    /// All instances of a wildcard counter, as `(instance name, value)`.
    pub fn array(&self, key: &str) -> Vec<(String, f64)> {
        let Some(&counter) = self.counters.get(key) else {
            return Vec::new();
        };
        let mut size = 0u32;
        let mut count = 0u32;
        let status = unsafe { PdhGetFormattedCounterArrayW(counter, FMT, &mut size, &mut count, None) };
        if status != PDH_MORE_DATA || size == 0 {
            return Vec::new();
        }
        // u64 backing keeps the item structs aligned.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8) + 1];
        let items = buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        let status = unsafe { PdhGetFormattedCounterArrayW(counter, FMT, &mut size, &mut count, Some(items)) };
        if status != 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count as usize {
            let item = unsafe { &*items.add(i) };
            if item.FmtValue.CStatus > 1 {
                continue;
            }
            let value = unsafe { item.FmtValue.Anonymous.doubleValue };
            if !value.is_finite() {
                continue;
            }
            let name = unsafe { item.szName.to_string() }.unwrap_or_default();
            out.push((name, value));
        }
        out
    }
}

impl Drop for Pdh {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

/// `pid_123_luid_0x00000000_0x0000D1B5_engtype_3D` -> `(123, luid, "3D")`.
pub fn parse_gpu_instance(name: &str) -> Option<(u32, String, String)> {
    let pid = name.strip_prefix("pid_")?.split('_').next()?.parse().ok()?;
    let luid_start = name.find("luid_")? + 5;
    let luid = name[luid_start..]
        .split('_')
        .take(2)
        .collect::<Vec<_>>()
        .join("_");
    let engine = name.rsplit_once("engtype_")?.1.to_string();
    Some((pid, luid, engine))
}

/// Short adapter label: `0x00000000_0x0000D1B5` -> `D1B5`.
pub fn short_luid(luid: &str) -> String {
    luid.rsplit('_')
        .next()
        .unwrap_or(luid)
        .trim_start_matches("0x")
        .trim_start_matches('0')
        .to_string()
}

/// Logical processor index of a `\Processor Information` instance (`"0,7"` -> 7), group 0 only.
pub fn core_index(name: &str) -> Option<u8> {
    let (group, index) = name.split_once(',')?;
    if group.trim() != "0" {
        return None;
    }
    index
        .trim()
        .parse::<u32>()
        .ok()
        .map(|number| number.min(255) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn parses_windows_instance_names() {
        assert_eq!(core_index("0,7"), Some(7));
        assert_eq!(core_index("1,3"), None);
        assert_eq!(core_index("_Total"), None);
        let (pid, luid, engine) =
            parse_gpu_instance("pid_123_luid_0x00000000_0x0000D1B5_engtype_3D").unwrap();
        assert_eq!(pid, 123);
        assert_eq!(short_luid(&luid), "D1B5");
        assert_eq!(engine, "3D");
    }

    #[test]
    fn reads_live_counters() {
        let Some(pdh) = Pdh::new() else {
            eprintln!("PDH query unavailable on this machine; skipped");
            return;
        };
        std::thread::sleep(Duration::from_millis(250));
        pdh.collect();
        std::thread::sleep(Duration::from_millis(250));
        pdh.collect();
        for key in ["commit", "commit_limit", "cpu", "dpc", "interrupt", "processor_queue"] {
            if pdh.has(key) {
                eprintln!("{key} = {:?}", pdh.value(key));
            }
        }
        assert!(pdh.has("cpu"), "the CPU counter should exist on Windows");
        assert!(pdh.value("cpu").is_some(), "the CPU counter should have a value");
    }
}
