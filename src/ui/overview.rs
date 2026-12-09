//! The overview page: live cards, per-core heat, health and top processes.

use super::state::{ProcRow, Ui, UiData};
use super::theme as t;
use super::widgets::{bar, card, chip, section, spark, stat};
use crate::core::format as fmt;
use crate::core::model::HistoryPoint;
use nsh_core::prelude::*;

pub fn page(ui: Ui) -> impl IntoElement {
    scroll()
        .flex_1()
        .w_full()
        .child(
            view()
                .p_5()
                .h_full()
                .flex_col()
                .gap_4()
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_3()
                        .child(metric_card(
                            ui.clone(),
                            "CPU",
                            t::ACCENT,
                            |data| fmt::percent(data.snap.cpu_usage),
                            |data| {
                                format!(
                                    "{} 核心 · {:.2} GHz",
                                    data.snap.per_core.len(),
                                    data.snap.cpu_freq_mhz as f64 / 1000.0
                                )
                            },
                            |point| point.cpu as f64,
                            Some([0.0, 100.0]),
                        ))
                        .child(metric_card(
                            ui.clone(),
                            "内存",
                            t::PURPLE,
                            |data| fmt::percent(data.snap.mem_percent()),
                            |data| {
                                format!(
                                    "{} / {}",
                                    fmt::bytes(data.snap.mem_used),
                                    fmt::bytes(data.snap.mem_total)
                                )
                            },
                            |point| point.memory_pct as f64,
                            Some([0.0, 100.0]),
                        ))
                        .child(metric_card(
                            ui.clone(),
                            "磁盘",
                            t::ORANGE,
                            |data| fmt::bytes_rate(data.snap.disk_bps()),
                            |data| {
                                format!(
                                    "读 {} · 写 {}",
                                    fmt::bytes_rate(data.snap.disk_read_bps),
                                    fmt::bytes_rate(data.snap.disk_write_bps)
                                )
                            },
                            |point| point.disk_bps,
                            None,
                        ))
                        .child(metric_card(
                            ui.clone(),
                            "网络",
                            t::GREEN,
                            |data| fmt::bytes_rate(data.snap.net_bps()),
                            |data| {
                                format!(
                                    "↓ {} · ↑ {}",
                                    fmt::bytes_rate(data.snap.net_rx_bps),
                                    fmt::bytes_rate(data.snap.net_tx_bps)
                                )
                            },
                            |point| point.net_bps,
                            None,
                        )),
                )
                .child(cores_card(ui.clone()))
                .child(
                    view()
                        .flex_row()
                        .gap_3()
                        .child(health_card(ui.clone()))
                        .child(top_card(ui.clone())),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_3()
                        .child(disks_card(ui.clone()))
                        .child(nets_card(ui.clone())),
                )
                .child(view().flex_1())
                .child(system_strip(ui)),
        )
}

fn metric_card(
    ui: Ui,
    label: &'static str,
    color: u32,
    value: impl Fn(&UiData) -> String + 'static,
    hint: impl Fn(&UiData) -> String + 'static,
    pick: fn(&HistoryPoint) -> f64,
    domain: Option<[f64; 2]>,
) -> View {
    let hint_ui = ui.clone();
    let value_ui = ui.clone();
    card()
        .p_4()
        .w(px(250.0))
        .flex_grow(1.0)
        .min_w(px(240.0))
        .flex_col()
        .gap_2()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    view()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded(px(3.0))
                        .bg(rgb(color)),
                )
                .child(text(label).text_size(px(11.0)).text_color(rgb(t::MUTED)))
                .child(view().flex_1())
                .child(
                    text(move || hint_ui.data.with(|data| hint(data)))
                        .text_size(px(10.0))
                        .text_color(rgb(t::DIM)),
                ),
        )
        .child(
            text(move || value_ui.data.with(|data| value(data)))
                .text_size(px(24.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(spark(ui, pick, color, domain))
}

fn cores_card(ui: Ui) -> View {
    let items_ui = ui;
    card()
        .p_4()
        .flex_col()
        .gap_3()
        .child(section("处理器核心", "实时占用"))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(each(
                    move || {
                        items_ui.data.with(|data| {
                            data.snap
                                .per_core
                                .iter()
                                .copied()
                                .enumerate()
                                .collect::<Vec<(usize, f32)>>()
                        })
                    },
                    |(index, _)| *index,
                    |item, _index| core_cell(item),
                )),
        )
}

fn core_cell(item: ReadSignal<(usize, f32)>) -> View {
    view()
        .w(px(86.0))
        .min_w(px(70.0))
        .p_2()
        .rounded(px(8.0))
        .bg(rgb(t::CARD_SOFT))
        .flex_col()
        .gap_1()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(move || item.with(|(index, _)| format!("核心 {}", index + 1)))
                        .text_size(px(9.0))
                        .text_color(rgb(t::DIM)),
                )
                .child(
                    text(move || item.with(|(_, usage)| format!("{usage:.0}%")))
                        .text_size(px(10.0))
                        .text_color(rgb(t::MUTED)),
                ),
        )
        .child(bar(
            move || item.with(|(_, usage)| usage / 100.0),
            t::ACCENT,
        ))
}

fn health_card(ui: Ui) -> View {
    let score_ui = ui.clone();
    let color_ui = ui.clone();
    let title_ui = ui.clone();
    let detail_ui = ui.clone();
    let ok_ui = ui.clone();
    let warn_ui = ui.clone();
    let hot_ui = ui.clone();
    card()
        .p_4()
        .w(px(250.0))
        .flex_shrink_0()
        .flex_col()
        .gap_2()
        .child(section("健康度", "快速诊断"))
        .child(
            view()
                .flex_row()
                .items_end()
                .gap_2()
                .child(
                    text(move || health(&score_ui).0.to_string())
                        .text_size(px(40.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(move || rgb(health(&color_ui).3)),
                )
                .child(
                    text("/ 100")
                        .text_size(px(11.0))
                        .text_color(rgb(t::DIM))
                        .pb_1(),
                ),
        )
        .child(
            text(move || health(&title_ui).1)
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(move || health(&detail_ui).2)
                .text_size(px(11.0))
                .text_color(rgb(t::MUTED)),
        )
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(health_pill("正常", t::GREEN, move || {
                    ok_ui.data.with(|data| {
                        data.diag.metrics.len() - data.diag.hot_count() - data.diag.warn_count()
                    })
                }))
                .child(health_pill("留意", t::ORANGE, move || {
                    warn_ui.data.with(|data| data.diag.warn_count())
                }))
                .child(health_pill("超阈", t::RED, move || {
                    hot_ui.data.with(|data| data.diag.hot_count())
                })),
        )
}

fn health(ui: &Ui) -> (i32, String, String, u32) {
    ui.data.with(|data| {
        let hot = data.diag.hot_count();
        let warn = data.diag.warn_count();
        let score = (100i32 - hot as i32 * 26 - warn as i32 * 10).clamp(35, 100);
        let color = if hot > 0 {
            t::RED
        } else if warn > 0 {
            t::ORANGE
        } else {
            t::GREEN
        };
        let title = if hot > 0 {
            format!("检测到 {hot} 项指标超阈")
        } else if warn > 0 {
            format!("{warn} 项指标接近阈值")
        } else {
            "系统运行良好".to_owned()
        };
        let detail = format!(
            "{} · CPU {} · 内存 {}",
            data.snap.process_count,
            fmt::percent(data.snap.cpu_usage),
            fmt::percent(data.snap.mem_percent())
        );
        (score, title, detail, color)
    })
}

fn health_pill(
    label: &'static str,
    color: u32,
    count: impl Fn() -> usize + 'static,
) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .px_2()
        .py_1()
        .rounded(px(6.0))
        .bg(rgba(t::alpha(color, 0x18)))
        .child(
            view()
                .w(px(5.0))
                .h(px(5.0))
                .rounded(px(3.0))
                .bg(rgb(color)),
        )
        .child(
            text(move || format!("{label} {}", count()))
                .text_size(px(10.0))
                .text_color(rgb(color)),
        )
}

/// Column widths of the top-consumers table on the overview page.
const TOP_INDEX_W: f32 = 18.0;
const TOP_NAME_W: f32 = 120.0;
const TOP_NAME_MIN_W: f32 = 88.0;
const TOP_CPU_W: f32 = 54.0;
const TOP_MEM_W: f32 = 68.0;
const TOP_PRIVATE_W: f32 = 68.0;
const TOP_DISK_W: f32 = 68.0;

fn top_card(ui: Ui) -> View {
    let hint_ui = ui.clone();
    card()
        .p_4()
        .flex_1()
        .min_w(px(400.0))
        .flex_col()
        .gap_2()
        .child(section("占用最高", "按 CPU / 内存 / 磁盘切换"))
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(top_chip(ui.clone(), "CPU", 0))
                .child(top_chip(ui.clone(), "内存", 1))
                .child(top_chip(ui.clone(), "私有", 3))
                .child(top_chip(ui.clone(), "磁盘", 2)),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .py_1()
                .border_b_1()
                .border_color(rgb(t::BORDER_SOFT))
                .child(
                    text("进程")
                        .w(px(TOP_NAME_W))
                        .min_w(px(TOP_NAME_MIN_W))
                        .flex_grow(1.0)
                        .flex_shrink(1.0)
                        .text_size(px(10.0))
                        .text_color(rgb(t::DIM)),
                )
                .child(top_head("CPU", TOP_CPU_W))
                .child(
                    text(fmt::WORKING_SET_LABEL)
                        .w(px(TOP_MEM_W))
                        .flex_shrink_0()
                        .text_size(px(10.0))
                        .text_color(rgb(t::DIM))
                        .text_right()
                        .tooltip(text(fmt::memory_hint()).text_size(px(10.0))),
                )
                .child(
                    text(fmt::PRIVATE_MEMORY_LABEL)
                        .w(px(TOP_PRIVATE_W))
                        .flex_shrink_0()
                        .text_size(px(10.0))
                        .text_color(rgb(t::DIM))
                        .text_right()
                        .tooltip(text(fmt::memory_hint()).text_size(px(10.0))),
                )
                .child(top_head("磁盘", TOP_DISK_W)),
        )
        .children((0..5).map(|index| top_row(ui.clone(), index)))
        .child(
            text(move || {
                let sort = hint_ui.top_sort.get();
                let label = match sort {
                    1 => "内存",
                    2 => "磁盘",
                    3 => "私有内存",
                    _ => "CPU",
                };
                format!("按 {label} 排序 · 在进程页可结束任务、复制路径或命令行。")
            })
            .text_size(px(10.0))
            .text_color(rgb(t::DIM)),
        )
}

fn top_head(label: &'static str, width: f32) -> impl IntoElement {
    text(label)
        .w(px(width))
        .flex_shrink_0()
        .text_size(px(10.0))
        .text_color(rgb(t::DIM))
        .text_right()
}

fn top_chip(ui: Ui, label: &'static str, sort: u8) -> View {
    let sort_signal = ui.top_sort;
    chip(
        label,
        move || sort_signal.get() == sort,
        move || sort_signal.set(sort),
    )
}

fn top_row(ui: Ui, index: usize) -> View {
    let name_ui = ui.clone();
    let path_ui = name_ui.clone();
    let cpu_ui = ui.clone();
    let mem_ui = ui.clone();
    let private_ui = ui.clone();
    let disk_ui = ui;
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .py_1()
        .child(
            text(move || format!("{}", index + 1))
                .w(px(TOP_INDEX_W))
                .flex_shrink_0()
                .text_size(px(10.0))
                .text_color(rgb(t::DIM)),
        )
        .child(
            view()
                .w(px(TOP_NAME_W))
                .min_w(px(TOP_NAME_MIN_W))
                .flex_grow(1.0)
                .flex_shrink(1.0)
                .flex_col()
                .child(
                    text(move || top_name(&name_ui, index))
                        .text_size(px(12.0))
                        .truncate(),
                )
                .child(
                    text(move || top_path(&path_ui, index))
                        .text_size(px(9.0))
                        .text_color(rgb(t::DIM))
                        .truncate(),
                ),
        )
        .child(
            text(move || top_field(&cpu_ui, index, |row| row.cpu_text.clone()))
                .w(px(TOP_CPU_W))
                .flex_shrink_0()
                .text_size(px(11.0))
                .text_color(rgb(t::ACCENT))
                .text_right(),
        )
        .child(
            text(move || top_field(&mem_ui, index, |row| row.mem_text.clone()))
                .w(px(TOP_MEM_W))
                .flex_shrink_0()
                .text_size(px(11.0))
                .text_color(rgb(t::PURPLE))
                .text_right(),
        )
        .child(
            text(move || top_field(&private_ui, index, |row| row.private_text.clone()))
                .w(px(TOP_PRIVATE_W))
                .flex_shrink_0()
                .text_size(px(11.0))
                .text_color(rgb(t::CYAN))
                .text_right(),
        )
        .child(
            text(move || top_field(&disk_ui, index, |row| row.disk_text.clone()))
                .w(px(TOP_DISK_W))
                .flex_shrink_0()
                .text_size(px(11.0))
                .text_color(rgb(t::ORANGE))
                .text_right()
                .truncate(),
        )
}

fn top_name(ui: &Ui, index: usize) -> String {
    ui.top
        .with(|rows| rows.get(index).map(|row| row.name.clone()).unwrap_or_default())
}

fn top_path(ui: &Ui, index: usize) -> String {
    ui.top
        .with(|rows| rows.get(index).map(|row| row.exe.clone()).unwrap_or_default())
}

fn top_field(ui: &Ui, index: usize, pick: fn(&ProcRow) -> String) -> String {
    ui.top
        .with(|rows| rows.get(index).map(pick).unwrap_or_default())
}

fn disks_card(ui: Ui) -> View {
    card()
        .p_4()
        .flex_1()
        .min_w(px(300.0))
        .flex_col()
        .gap_2()
        .child(section("存储空间", "按容量"))
        .children((0..3).map(move |index| {
            let name_ui = ui.clone();
            let bar_ui = ui.clone();
            let size_ui = ui.clone();
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .py_1()
                .child(
                    view()
                        .w(px(58.0))
                        .flex_shrink_0()
                        .child(
                            text(move || {
                                name_ui.data.with(|data| {
                                    data.details
                                        .disks
                                        .get(index)
                                        .map(|disk| {
                                            if disk.mount.is_empty() {
                                                disk.name.clone()
                                            } else {
                                                disk.mount.clone()
                                            }
                                        })
                                        .unwrap_or_default()
                                })
                            })
                            .text_size(px(11.0)),
                        ),
                )
                .child(
                    view()
                        .flex_1()
                        .flex_col()
                        .gap_1()
                        .child(bar(
                            move || {
                                bar_ui.data.with(|data| {
                                    data.details
                                        .disks
                                        .get(index)
                                        .map(|disk| {
                                            let used = disk.total.saturating_sub(disk.available);
                                            if disk.total == 0 {
                                                0.0
                                            } else {
                                                used as f32 / disk.total as f32
                                            }
                                        })
                                        .unwrap_or(0.0)
                                })
                            },
                            t::ORANGE,
                        ))
                        .child(
                            text(move || {
                                size_ui.data.with(|data| {
                                    data.details
                                        .disks
                                        .get(index)
                                        .map(|disk| {
                                            format!(
                                                "可用 {} / {}",
                                                fmt::bytes(disk.available),
                                                fmt::bytes(disk.total)
                                            )
                                        })
                                        .unwrap_or_default()
                                })
                            })
                            .text_size(px(10.0))
                            .text_color(rgb(t::DIM)),
                        ),
                )
        }))
}

fn nets_card(ui: Ui) -> View {
    card()
        .p_4()
        .flex_1()
        .min_w(px(300.0))
        .flex_col()
        .gap_2()
        .child(section("网络接口", "实时速率"))
        .children((0..3).map(move |index| {
            let name_ui = ui.clone();
            let rate_ui = ui.clone();
            let ip_ui = ui.clone();
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .py_1()
                .child(
                    view()
                        .w(px(58.0))
                        .flex_shrink_0()
                        .child(
                            text(move || {
                                name_ui.data.with(|data| {
                                    data.snap
                                        .networks
                                        .get(index)
                                        .map(|net| net.name.clone())
                                        .unwrap_or_default()
                                })
                            })
                            .text_size(px(11.0))
                            .truncate(),
                        ),
                )
                .child(
                    view()
                        .flex_1()
                        .flex_col()
                        .child(
                            text(move || {
                                rate_ui.data.with(|data| {
                                    data.snap
                                        .networks
                                        .get(index)
                                        .map(|net| {
                                            format!(
                                                "↓ {}   ↑ {}",
                                                fmt::bytes_rate(net.received_bps),
                                                fmt::bytes_rate(net.transmitted_bps)
                                            )
                                        })
                                        .unwrap_or_default()
                                })
                            })
                            .text_size(px(11.0)),
                        )
                        .child(
                            text(move || {
                                ip_ui.data.with(|data| {
                                    data.snap
                                        .networks
                                        .get(index)
                                        .map(|net| {
                                            net.ips
                                                .first()
                                                .cloned()
                                                .unwrap_or_else(|| "-".to_owned())
                                        })
                                        .unwrap_or_default()
                                })
                            })
                            .text_size(px(10.0))
                            .text_color(rgb(t::DIM)),
                        ),
                )
        }))
}

fn system_strip(ui: Ui) -> View {
    view()
        .flex_row()
        .flex_wrap()
        .gap_3()
        .child(stat(
            ui.clone(),
            "系统",
            t::CYAN,
            |data| {
                if data.details.os_name.is_empty() {
                    "-".to_owned()
                } else {
                    data.details.os_name.clone()
                }
            },
            |data| data.details.host_name.clone(),
        ))
        .child(stat(
            ui.clone(),
            "运行时长",
            t::GREEN,
            |data| fmt::duration(data.snap.uptime),
            |data| fmt::timestamp(data.details.boot_time),
        ))
        .child(stat(
            ui.clone(),
            "进程",
            t::ORANGE,
            |data| data.snap.process_count.to_string(),
            |data| format!("{} 逻辑核心", data.details.logical_cores),
        ))
        .child(stat(
            ui,
            "采样",
            t::PURPLE,
            |data| interval_text(data.diag.interval_ms),
            |_| "实时刷新".to_owned(),
        ))
}

fn interval_text(ms: u64) -> String {
    super::state::interval_text(ms)
}
