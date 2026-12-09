//! Diagnostics: the fast bottleneck sampler, aligned with TMOP's page.
//!
//! A dedicated sampler runs at 100–2000 ms while this page is open, keeps the worst and P99 of
//! every counter, and can drop marks whose 10 s before and after are preserved for analysis.
//! On Windows the PDH counters give exact commit, DPC, interrupt, queue, per-core and GPU engine
//! values. Off Windows those counters stay in the table with an explicit "unavailable" note.

use super::state::{ProcRow, Ui};
use super::theme as t;
use super::widgets::{action_button, card, chip, fast_spark, section};
use crate::core::fast_diag::{self, Metric, View as FastView};
use crate::core::format as fmt;
use nsh_core::element::input;
use nsh_core::prelude::*;

fn interval_label(ms: u64) -> &'static str {
    match ms {
        100 => "100 ms",
        200 => "200 ms",
        250 => "250 ms",
        500 => "500 ms",
        1000 => "1 s",
        2000 => "2 s",
        _ => "",
    }
}

pub fn page(ui: Ui) -> impl IntoElement {
    scroll().flex_1().w_full().child(
        view()
            .p_3()
            .flex_col()
            .gap_3()
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(verdict_card(ui.clone()))
                    .child(live_strip(ui.clone())),
            )
            .child(controls(ui.clone()))
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(metric_table(
                        ui.clone(),
                        "A · 内存容量",
                        "提交 / 交换 / 可用",
                        &fast_diag::Metric::MEMORY,
                        None,
                    ))
                    .child(metric_table(
                        ui.clone(),
                        "B · 尖峰证据",
                        "单核 / 等待 / 驱动 / GPU",
                        &fast_diag::Metric::SPIKE,
                        None,
                    )),
            )
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(metric_table(
                        ui.clone(),
                        "C · I/O 吞吐",
                        "sysinfo 原生计数器",
                        &fast_diag::Metric::THROUGHPUT,
                        Some("磁盘与网络的速率由 sysinfo 提供；Windows 上其余计数器由 PDH 补齐。"),
                    ))
                    .child(engines_card(ui.clone()))
                    .child(marks_card(ui.clone())),
            )
            .child(consumers_card(ui.clone()))
            .child({
                let condition_ui = ui.clone();
                let content_ui = ui.clone();
                when(
                    move || condition_ui.selected_mark.get() != 0,
                    move || mark_detail(content_ui.clone()),
                )
            })
            .child({
                let condition_ui = ui.clone();
                let content_ui = ui;
                when(
                    move || condition_ui.guide.get(),
                    move || guide(content_ui.clone()),
                )
            }),
    )
}

/// The verdict recaps the run: samples, elapsed time, threshold hits and the worst core.
fn verdict_card(ui: Ui) -> View {
    let score_ui = ui.clone();
    let title_ui = ui.clone();
    let detail_ui = ui.clone();
    let color_ui = ui.clone();
    card()
        .p_3()
        .w(px(260.0))
        .flex_shrink_0()
        .flex_col()
        .gap_1()
        .child(section("诊断结论", "本次运行"))
        .child(
            view()
                .flex_row()
                .items_end()
                .gap_2()
                .child(
                    text(move || verdict(&score_ui).0.to_string())
                        .text_size(px(28.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(move || rgb(verdict(&color_ui).2)),
                )
                .child(text("/ 100").text_size(px(11.0)).text_color(rgb(t::DIM)).pb_1()),
        )
        .child(
            text(move || verdict(&title_ui).1)
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(move || verdict(&detail_ui).3)
                .text_size(px(10.0))
                .text_color(rgb(t::MUTED)),
        )
}

fn verdict(ui: &Ui) -> (i32, String, u32, String) {
    ui.fast.with(|view| {
        let bad = count_bad(view);
        let warn = count_warn(view);
        let score = (100i32 - bad as i32 * 24 - warn as i32 * 9).clamp(35, 100);
        let color = t::level_color(if bad > 0 { 2 } else if warn > 0 { 1 } else { 0 });
        let title = if !view.started {
            "正在等待首个样本".to_owned()
        } else if bad > 0 {
            format!("{bad} 项指标曾越过阈值")
        } else if warn > 0 {
            format!("{warn} 项指标接近阈值")
        } else {
            "未发现瓶颈信号".to_owned()
        };
        let detail = format!(
            "{} · 每 {} · {} 样本 · {:.0}s · 标记 {}",
            if view.pdh { "PDH 真值" } else { "sysinfo" },
            super::state::interval_text(view.interval_ms),
            view.latest.at as u64,
            view.ring_secs,
            view.marks.len(),
        );
        (score, title, color, detail)
    })
}

fn count_bad(view: &FastView) -> usize {
    fast_diag::Metric::ALL
        .iter()
        .filter(|metric| view.stats[metric.index()].bad > 0)
        .count()
}

fn count_warn(view: &FastView) -> usize {
    fast_diag::Metric::ALL
        .iter()
        .filter(|metric| {
            let st = &view.stats[metric.index()];
            st.bad == 0
                && view.latest.get(**metric).is_some_and(|value| {
                    let threshold = threshold_of(**metric);
                    if metric.higher_is_worse() {
                        value >= threshold * 0.8
                    } else {
                        value <= threshold * 1.25
                    }
                })
        })
        .count()
}

fn threshold_of(metric: Metric) -> f32 {
    match metric {
        Metric::CommitPct => 90.0,
        Metric::PagefilePct => 70.0,
        Metric::PagesInput => 100.0,
        Metric::AvailableMb => 1024.0,
        Metric::DpcPct => 5.0,
        Metric::InterruptPct => 3.0,
        Metric::CpuPerfPct | Metric::BusiestCorePerfPct => 90.0,
        Metric::DiskQueue => 2.0,
        Metric::DiskTimePct => 80.0,
        Metric::CpuPct => 95.0,
        Metric::BusiestCorePct => 95.0,
        Metric::ProcessorQueue => 8.0,
        Metric::GpuPct => 99.0,
        Metric::DiskRead | Metric::DiskWrite => 200.0,
        Metric::NetRx | Metric::NetTx => 100.0,
    }
}

/// Four live values with their run worst and number of threshold hits.
fn live_strip(ui: Ui) -> View {
    view()
        .flex_1()
        .min_w(px(280.0))
        .flex_row()
        .flex_wrap()
        .gap_2()
        .children([
            live_cell(ui.clone(), "CPU 总占用", Metric::CpuPct, t::ACCENT),
            live_cell(ui.clone(), "最忙逻辑核心", Metric::BusiestCorePct, t::PURPLE),
            live_cell(ui.clone(), "可用内存", Metric::AvailableMb, t::GREEN),
            live_cell(ui, "磁盘读取", Metric::DiskRead, t::ORANGE),
        ])
}

fn live_cell(ui: Ui, label: &'static str, metric: Metric, color: u32) -> View {
    let value_ui = ui.clone();
    let worst_ui = ui.clone();
    let hits_ui = ui.clone();
    card()
        .p_2()
        .w(px(120.0))
        .flex_grow(1.0)
        .flex_col()
        .gap_1()
        .child(
            text(label)
                .text_size(px(10.0))
                .text_color(rgb(t::MUTED))
                .truncate(),
        )
        .child(
            text(move || metric_text(&value_ui, metric, false))
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color)),
        )
        .child(
            text(move || {
                format!(
                    "最差 {} · 超阈 {}",
                    metric_text(&worst_ui, metric, true),
                    hits(&hits_ui, metric)
                )
            })
            .text_size(px(9.0))
            .text_color(rgb(t::DIM))
            .truncate(),
        )
}

fn metric_text(ui: &Ui, metric: Metric, worst: bool) -> String {
    if !ui.fast.with(|view| metric.available(view.pdh)) {
        return "—".to_owned();
    }
    ui.fast.with(|view| {
        let value = if worst {
            let st = &view.stats[metric.index()];
            let raw = if metric.higher_is_worse() { st.max } else { st.min };
            if raw.is_nan() { None } else { Some(raw) }
        } else {
            view.latest.get(metric)
        };
        value
            .map(|value| metric.format(value))
            .unwrap_or_else(|| "—".to_owned())
    })
}

fn hits(ui: &Ui, metric: Metric) -> String {
    ui.fast
        .with(|view| view.stats[metric.index()].bad.to_string())
}

/// Sampling controls: interval, run state, marks, report and the guide.
fn controls(ui: Ui) -> View {
    let status_ui = ui.clone();
    card()
        .p_3()
        .flex_col()
        .gap_2()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(section("采样控制", "间隔 · 运行 · 标记"))
                .child(text("间隔").text_size(px(11.0)).text_color(rgb(t::DIM)))
                .child(interval_chips(ui.clone()))
                .child(view().flex_1())
                .child(
                    text(move || status_text(&status_ui))
                        .text_size(px(10.0))
                        .text_color(rgb(t::DIM)),
                ),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child({
                    let pause_ui = ui.clone();
                    action_button("暂停 / 继续", t::ACCENT, move || pause_ui.toggle_pause())
                })
                .child({
                    let clear_ui = ui.clone();
                    action_button("清空统计", t::ORANGE, move || clear_ui.clear_diag())
                })
                .child({
                    let mark_ui = ui.clone();
                    action_button("打标记", t::PURPLE, move || mark_ui.mark())
                })
                .child({
                    let copy_ui = ui.clone();
                    action_button("复制 JSON 报告", t::GREEN, move || copy_ui.copy_report())
                })
                .child({
                    let keep_signal = ui.keep_sampling;
                    chip(
                        "后台持续采样",
                        move || keep_signal.get(),
                        move || keep_signal.update(|value| *value = !*value),
                    )
                })
                .child({
                    let guide_signal = ui.guide;
                    chip(
                        "使用说明",
                        move || guide_signal.get(),
                        move || guide_signal.update(|value| *value = !*value),
                    )
                }),
        )
}

fn interval_chips(ui: Ui) -> View {
    view()
        .flex_row()
        .flex_wrap()
        .gap_2()
        .children(fast_diag::INTERVALS_MS.map(|ms| {
            let interval_signal = ui.diag_interval;
            let interval_ui = ui.clone();
            chip(
                interval_label(ms as u64),
                move || interval_signal.get() == ms as u64,
                move || interval_ui.set_interval(ms as u64),
            )
        }))
}

fn status_text(ui: &Ui) -> String {
    let paused = ui.diag_paused.get();
    let interval = ui.fast.with(|view| view.interval_ms);
    let missing = ui.fast.with(|view| view.missing.len());
    format!(
        "{}{} · {} 项 PDH 专有计数器不可用（已在表中注明）",
        if paused { "采样已暂停；" } else { "采样进行中；" },
        super::state::interval_text(interval),
        missing,
    )
}

/// Column widths of the metric tables. They are narrow enough for two tables to
/// sit side by side, and the trend column takes whatever room is left, so a
/// table never spills out of its card nor leaves a gap between its name and its
/// numbers.
const METRIC_NAME_W: f32 = 104.0;
const METRIC_NAME_MIN_W: f32 = 68.0;
const METRIC_NUM_W: f32 = 56.0;
const METRIC_PCT_W: f32 = 56.0;
const METRIC_HITS_W: f32 = 30.0;
const METRIC_TREND_W: f32 = 60.0;

/// One of the counter tables. Every row carries its threshold in a tooltip, like TMOP does.
fn metric_table(
    ui: Ui,
    title: &'static str,
    hint: &'static str,
    metrics: &[Metric],
    footnote: Option<&'static str>,
) -> View {
    card()
        .p_3()
        .flex_1()
        .min_w(px(360.0))
        .overflow_hidden()
        .flex_col()
        .gap_1()
        .child(section(title, hint))
        .child(metric_header())
        .children(metrics.iter().copied().map(|metric| metric_row(ui.clone(), metric)))
        .child(when(
            move || footnote.is_some(),
            move || {
                text(footnote.unwrap_or_default())
                    .text_size(px(9.0))
                    .text_color(rgb(t::DIM))
                    .mt_1()
            },
        ))
}

fn metric_header() -> View {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .py_1()
        .border_b_1()
        .border_color(rgb(t::BORDER_SOFT))
        .child(
            text("指标")
                .w(px(METRIC_NAME_W))
                .min_w(px(METRIC_NAME_MIN_W))
                .flex_shrink(1.0)
                .text_size(px(10.0))
                .text_color(rgb(t::DIM))
                .truncate(),
        )
        .child(num_head("当前", METRIC_NUM_W))
        .child(num_head("最差", METRIC_NUM_W))
        .child(num_head("P99/P1", METRIC_PCT_W))
        .child(num_head("超阈", METRIC_HITS_W))
        .child(
            text("趋势")
                .flex_1()
                .min_w(px(METRIC_TREND_W))
                .text_size(px(10.0))
                .text_color(rgb(t::DIM))
                .text_right(),
        )
}

fn num_head(label: &'static str, width: f32) -> impl IntoElement {
    text(label)
        .w(px(width))
        .flex_shrink_0()
        .text_size(px(10.0))
        .text_color(rgb(t::DIM))
        .text_right()
}

fn metric_row(ui: Ui, metric: Metric) -> impl IntoElement {
    let stripe_ui = ui.clone();
    let pct_ui = ui.clone();
    let hits_ui = ui.clone();
    let pdh = ui.fast.with(|view| view.pdh);
    let available = metric.available(pdh);
    let tooltip = format!(
        "信号条件：{}. {}",
        metric.threshold_text(),
        metric.source(pdh)
    );
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .py_1()
        .border_b_1()
        .border_color(rgba(t::alpha(t::BORDER, 0x55)))
        .tooltip(text(tooltip).text_size(px(10.0)))
        .child(
            view()
                .w(px(3.0))
                .h(px(14.0))
                .flex_shrink_0()
                .rounded(px(2.0))
                .bg(move || rgb(stripe_color(&stripe_ui, metric))),
        )
        .child(
            view()
                .w(px(METRIC_NAME_W))
                .min_w(px(METRIC_NAME_MIN_W))
                .flex_shrink(1.0)
                .flex_col()
                .child(
                    text(metric.label())
                        .text_size(px(11.0))
                        .text_color(if available {
                            rgb(t::TEXT)
                        } else {
                            rgb(t::DIM)
                        })
                        .truncate(),
                )
                .child(
                    text(if available {
                        metric.threshold_text()
                    } else {
                        "不可用 · 需 PDH"
                    })
                    .text_size(px(9.0))
                    .text_color(rgb(t::DIM))
                    .truncate(),
                ),
        )
        .child(num_cell(ui.clone(), metric, false, if available { t::ACCENT } else { t::DIM }))
        .child(num_cell(ui.clone(), metric, true, t::MUTED))
        .child(
            text(move || pct_text(&pct_ui, metric))
                .w(px(METRIC_PCT_W))
                .flex_shrink_0()
                .text_size(px(10.0))
                .text_color(rgb(t::MUTED))
                .text_right()
                .truncate(),
        )
        .child(
            text(move || hits(&hits_ui, metric))
                .w(px(METRIC_HITS_W))
                .flex_shrink_0()
                .text_size(px(10.0))
                .text_color(rgb(t::ORANGE))
                .text_right(),
        )
        .child(if available {
            fast_spark(ui, metric, t::ACCENT).into_element()
        } else {
            text("—")
                .flex_1()
                .min_w(px(METRIC_TREND_W))
                .text_size(px(10.0))
                .text_color(rgb(t::DIM))
                .text_right()
                .into_element()
        })
}

fn num_cell(ui: Ui, metric: Metric, worst: bool, color: u32) -> impl IntoElement {
    text(move || metric_text(&ui, metric, worst))
        .w(px(METRIC_NUM_W))
        .flex_shrink_0()
        .text_size(px(10.0))
        .text_color(rgb(color))
        .text_right()
        .truncate()
}

fn pct_text(ui: &Ui, metric: Metric) -> String {
    if !ui.fast.with(|view| metric.available(view.pdh)) {
        return "—".to_owned();
    }
    ui.fast.with(|view| {
        view.pct[metric.index()]
            .map(|value| metric.format(value))
            .unwrap_or_else(|| "—".to_owned())
    })
}

fn stripe_color(ui: &Ui, metric: Metric) -> u32 {
    if !ui.fast.with(|view| metric.available(view.pdh)) {
        return t::DIM;
    }
    ui.fast.with(|view| {
        let st = &view.stats[metric.index()];
        if st.bad == 0 {
            t::TRACK
        } else if view
            .latest
            .get(metric)
            .is_some_and(|value| metric.crosses(value, view.latest.logical))
        {
            t::RED
        } else {
            t::ORANGE
        }
    })
}

/// Column widths of the consumer table. The process name takes the slack and
/// carries the executable path under it, so a wide card shows more instead of
/// showing air.
const PROC_INDEX_W: f32 = 20.0;
const PROC_NAME_W: f32 = 132.0;
const PROC_NAME_MIN_W: f32 = 96.0;
const PROC_PID_W: f32 = 52.0;
const PROC_STATE_W: f32 = 46.0;
const PROC_CPU_W: f32 = 54.0;
const PROC_MEM_W: f32 = 72.0;
const PROC_PRIVATE_W: f32 = 72.0;
const PROC_DISK_W: f32 = 72.0;
const PROC_TIME_W: f32 = 64.0;

/// The eight processes using the most CPU / memory / disk, with its own sort and filter.
fn consumers_card(ui: Ui) -> View {
    let filter_signal = ui.consumer_filter;
    card()
        .p_3()
        .flex_1()
        .min_w(px(600.0))
        .flex_col()
        .gap_2()
        .child(section("占用最高", "可与进程页联动"))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .children([
                    sort_chip(ui.clone(), "CPU", 0),
                    sort_chip(ui.clone(), "内存", 1),
                    sort_chip(ui.clone(), "私有", 3),
                    sort_chip(ui.clone(), "磁盘", 2),
                ])
                .child(view().flex_1())
                .child(
                    input()
                        .value(move || filter_signal.get())
                        .placeholder("筛选进程")
                        .w(px(140.0))
                        .h(px(24.0))
                        .px_2()
                        .rounded(px(6.0))
                        .bg(rgba(0xffffff08))
                        .border_1()
                        .border_color(rgb(t::BORDER_SOFT))
                        .text_size(px(11.0))
                        .on_change(move |value: &str| {
                            filter_signal.set(value.to_owned())
                        }),
                ),
        )
        .child(consumer_header())
        .child(each(
            move || ui.consumers.with(|rows| rows.clone()),
            |row: &ProcRow| row.pid,
            move |row: ReadSignal<ProcRow>, index: ReadSignal<usize>| {
                consumer_row(ui.clone(), row, index)
            },
        ))
}

fn consumer_header() -> View {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .py_1()
        .border_b_1()
        .border_color(rgb(t::BORDER_SOFT))
        .child(
            text("进程")
                .w(px(PROC_NAME_W))
                .min_w(px(PROC_NAME_MIN_W))
                .flex_grow(1.0)
                .flex_shrink(1.0)
                .text_size(px(10.0))
                .text_color(rgb(t::DIM)),
        )
        .child(head_cell("PID", PROC_PID_W))
        .child(head_cell("状态", PROC_STATE_W))
        .child(head_cell("CPU", PROC_CPU_W))
        .child(
            text(fmt::WORKING_SET_LABEL)
                .w(px(PROC_MEM_W))
                .flex_shrink_0()
                .text_size(px(10.0))
                .text_color(rgb(t::DIM))
                .text_right()
                .tooltip(text(fmt::memory_hint()).text_size(px(10.0))),
        )
        .child(
            text(fmt::PRIVATE_MEMORY_LABEL)
                .w(px(PROC_PRIVATE_W))
                .flex_shrink_0()
                .text_size(px(10.0))
                .text_color(rgb(t::DIM))
                .text_right()
                .tooltip(text(fmt::memory_hint()).text_size(px(10.0))),
        )
        .child(head_cell("磁盘", PROC_DISK_W))
        .child(head_cell("运行时长", PROC_TIME_W))
}

fn head_cell(label: &'static str, width: f32) -> impl IntoElement {
    text(label)
        .w(px(width))
        .flex_shrink_0()
        .text_size(px(10.0))
        .text_color(rgb(t::DIM))
        .text_right()
}

fn sort_chip(ui: Ui, label: &'static str, sort: u8) -> View {
    let sort_signal = ui.consumer_sort;
    let asc_signal = ui.consumer_asc;
    chip(
        label,
        move || sort_signal.get() == sort,
        move || {
            if sort_signal.get() == sort {
                asc_signal.update(|asc| *asc = !*asc);
            } else {
                sort_signal.set(sort);
                asc_signal.set(false);
            }
        },
    )
}

fn consumer_row(ui: Ui, row: ReadSignal<ProcRow>, index: ReadSignal<usize>) -> impl IntoElement {
    let pid = row.with(|row| row.pid);
    let page_ui = ui.clone();
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .py_1()
        .border_b_1()
        .border_color(rgba(t::alpha(t::BORDER, 0x55)))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xffffff08)))
        .on_press(move || {
            page_ui.selected.set(pid);
            page_ui.page.set(1);
        })
        .child(
            text(move || format!("{:>2}", index.get() + 1))
                .w(px(PROC_INDEX_W))
                .flex_shrink_0()
                .text_size(px(10.0))
                .text_color(rgb(t::DIM)),
        )
        .child(
            view()
                .w(px(PROC_NAME_W))
                .min_w(px(PROC_NAME_MIN_W))
                .flex_grow(1.0)
                .flex_shrink(1.0)
                .flex_col()
                .child(
                    text(move || row.with(|row| row.name.clone()))
                        .text_size(px(11.0))
                        .truncate(),
                )
                .child(
                    text(move || row.with(|row| row.exe.clone()))
                        .text_size(px(9.0))
                        .text_color(rgb(t::DIM))
                        .truncate(),
                ),
        )
        .child(
            text(move || row.with(|row| row.pid.to_string()))
                .w(px(PROC_PID_W))
                .flex_shrink_0()
                .text_size(px(10.0))
                .text_color(rgb(t::DIM))
                .text_right(),
        )
        .child(
            text(move || row.with(|row| row.state.clone()))
                .w(px(PROC_STATE_W))
                .flex_shrink_0()
                .text_size(px(10.0))
                .text_color(rgb(t::MUTED))
                .text_right(),
        )
        .child(
            text(move || row.with(|row| row.cpu_text.clone()))
                .w(px(PROC_CPU_W))
                .flex_shrink_0()
                .text_size(px(10.0))
                .text_color(rgb(t::ACCENT))
                .text_right(),
        )
        .child(
            text(move || row.with(|row| row.mem_text.clone()))
                .w(px(PROC_MEM_W))
                .flex_shrink_0()
                .text_size(px(10.0))
                .text_color(rgb(t::PURPLE))
                .text_right(),
        )
        .child(
            text(move || row.with(|row| row.private_text.clone()))
                .w(px(PROC_PRIVATE_W))
                .flex_shrink_0()
                .text_size(px(10.0))
                .text_color(rgb(t::CYAN))
                .text_right(),
        )
        .child(
            text(move || row.with(|row| row.disk_text.clone()))
                .w(px(PROC_DISK_W))
                .flex_shrink_0()
                .text_size(px(10.0))
                .text_color(rgb(t::ORANGE))
                .text_right()
                .truncate(),
        )
        .child(
            text(move || row.with(|row| row.run_time.clone()))
                .w(px(PROC_TIME_W))
                .flex_shrink_0()
                .text_size(px(10.0))
                .text_color(rgb(t::MUTED))
                .text_right(),
        )
}

/// PDH gives one value per GPU engine instance; fold by adapter/engine type and show the busiest
/// eight. Without PDH, say so instead of showing an empty table.
fn engines_card(ui: Ui) -> View {
    let table_cond = ui.clone();
    let note_cond = ui.clone();
    let table_ui = ui.clone();
    let note_ui = ui;
    card()
        .p_3()
        .w(px(240.0))
        .flex_shrink_0()
        .flex_col()
        .gap_2()
        .child(section("GPU 引擎", "按引擎，而非总量"))
        .child(when(
            move || table_cond.fast.with(|view| view.pdh && !view.engines.is_empty()),
            move || engine_table(table_ui.clone()),
        ))
        .child(when(
            move || !note_cond.fast.with(|view| view.pdh && !view.engines.is_empty()),
            move || engine_note(note_ui.clone()),
        ))
}

fn engine_table(ui: Ui) -> View {
    view()
        .flex_col()
        .gap_1()
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(
                    text("引擎")
                        .flex_1()
                        .text_size(px(9.0))
                        .text_color(rgb(t::DIM)),
                )
                .child(
                    text("当前")
                        .w(px(42.0))
                        .text_size(px(9.0))
                        .text_color(rgb(t::DIM))
                        .text_right(),
                )
                .child(
                    text("峰值")
                        .w(px(42.0))
                        .text_size(px(9.0))
                        .text_color(rgb(t::DIM))
                        .text_right(),
                ),
        )
        .children((0..6).map(move |index| engine_row(ui.clone(), index)))
}

fn engine_row(ui: Ui, index: usize) -> View {
    let name_ui = ui.clone();
    let current_ui = ui.clone();
    let peak_ui = ui;
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .py_1()
        .border_b_1()
        .border_color(rgba(t::alpha(t::BORDER, 0x55)))
        .child(
            text(move || {
                name_ui
                    .fast
                    .with(|view| view.engines.get(index).map(|(name, _)| name.clone()).unwrap_or_default())
            })
            .flex_1()
            .min_w(px(70.0))
            .text_size(px(10.0))
            .truncate(),
        )
        .child(
            text(move || {
                current_ui
                    .fast
                    .with(|view| view.engines.get(index).map(|(_, stat)| format!("{:.0}%", stat.current)).unwrap_or_default())
            })
            .w(px(42.0))
            .text_size(px(10.0))
            .text_color(rgb(t::ACCENT))
            .text_right(),
        )
        .child(
            text(move || {
                peak_ui
                    .fast
                    .with(|view| view.engines.get(index).map(|(_, stat)| format!("{:.0}%", stat.peak)).unwrap_or_default())
            })
            .w(px(42.0))
            .text_size(px(10.0))
            .text_color(rgb(t::MUTED))
            .text_right(),
        )
}

fn engine_note(ui: Ui) -> View {
    let hint_ui = ui.clone();
    view()
        .flex_col()
        .gap_2()
        .child(
            text(move || {
                if ui.fast.with(|view| view.pdh) {
                    "PDH 已连接，但本机没有 GPU Engine 计数器，或当前没有活动引擎。".to_owned()
                } else {
                    "当前数据源为 sysinfo：没有 \\GPU Engine(*)\\Utilization Percentage 计数器。".to_owned()
                }
            })
            .text_size(px(11.0))
            .text_color(rgb(t::MUTED)),
        )
        .child(
            text(move || {
                if hint_ui.fast.with(|view| view.pdh) {
                    String::new()
                } else {
                    "如需逐引擎占用，请使用 Windows 版 TMOP（PDH）。".to_owned()
                }
            })
            .text_size(px(10.0))
            .text_color(rgb(t::DIM)),
        )
}

/// The mark ring: clicking a chip selects it and shows its before/after analysis below.
fn marks_card(ui: Ui) -> View {
    let empty_ui = ui.clone();
    let items_ui = ui.clone();
    card()
        .p_3()
        .w(px(220.0))
        .flex_shrink_0()
        .flex_col()
        .gap_2()
        .child(section("标记", "前后 10 秒 · 最多 12 个"))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(each(
                    move || items_ui.fast.with(|view| view.marks.clone()),
                    |mark: &fast_diag::Mark| mark.id,
                    move |mark: ReadSignal<fast_diag::Mark>, _: ReadSignal<usize>| {
                        mark_chip(ui.clone(), mark)
                    },
                )),
        )
        .child(when(
            move || empty_ui.fast.with(|view| view.marks.is_empty()),
            move || {
                text("还没有标记。点击「打标记」保存当前时刻前后 10 秒的采样。")
                    .text_size(px(10.0))
                    .text_color(rgb(t::DIM))
            },
        ))
}

fn mark_chip(ui: Ui, mark: ReadSignal<fast_diag::Mark>) -> impl IntoElement {
    let bg_ui = ui.clone();
    let press_ui = ui;
    view()
        .px_3()
        .py_1()
        .rounded(px(7.0))
        .cursor_pointer()
        .bg(move || {
            if bg_ui.selected_mark.get() == mark.with(|mark| mark.id) {
                rgba(t::alpha(t::PURPLE, 0x30))
            } else {
                rgba(0xffffff08)
            }
        })
        .border_1()
        .border_color(rgba(t::alpha(t::PURPLE, 0x55)))
        .hover(|s| s.bg(rgba(0xffffff12)))
        .text_color(rgb(t::PURPLE))
        .on_press(move || press_ui.selected_mark.set(mark.with(|mark| mark.id)))
        .child(
            text(move || mark.with(|mark| mark.label.clone()))
                .text_size(px(11.0)),
        )
}

/// Before / at-mark / worst / threshold-hits table for the selected mark.
fn mark_detail(ui: Ui) -> View {
    let header_ui = ui.clone();
    card()
        .p_4()
        .flex_col()
        .gap_2()
        .child(section("标记分析", "选中的标记"))
        .child(
            text(move || {
                let id = ui.selected_mark.get();
                ui.fast.with(|view| {
                    view.marks
                        .iter()
                        .find(|mark| mark.id == id)
                        .map(|mark| {
                            format!(
                                "{} · {:.0} s 处 · {} 个样本{}",
                                mark.label,
                                mark.at,
                                mark.samples.len(),
                                if mark.pending {
                                    " · 仍在收集后 10 秒"
                                } else {
                                    ""
                                }
                            )
                        })
                        .unwrap_or_default()
                })
            })
            .text_size(px(10.0))
            .text_color(rgb(t::DIM)),
        )
        .child(
            view()
                .flex_row()
                .gap_2()
                .py_1()
                .border_b_1()
                .border_color(rgb(t::BORDER_SOFT))
                .child(detail_head("指标", true))
                .child(detail_head("前 10s", false))
                .child(detail_head("标记时", false))
                .child(detail_head("最差", false))
                .child(detail_head("超阈", false)),
        )
        .child(each(
            move || header_ui.mark_rows.with(|rows| rows.clone()),
            |row: &fast_diag::MarkRow| row.metric.index(),
            move |row: ReadSignal<fast_diag::MarkRow>, _: ReadSignal<usize>| {
                mark_detail_row(row)
            },
        ))
}

fn detail_head(label: &'static str, grow: bool) -> impl IntoElement {
    let cell = text(label)
        .text_size(px(10.0))
        .text_color(rgb(t::DIM));
    if grow {
        cell.flex_1()
    } else {
        cell.w(px(90.0)).flex_shrink_0().text_right()
    }
}

/// Which column of a mark row a cell shows.
#[derive(Clone, Copy)]
enum MarkColumn {
    Before,
    AtMark,
    Worst,
}

fn format_mark_value(value: Option<f32>, metric: Metric) -> String {
    value
        .map(|value| metric.format(value))
        .unwrap_or_else(|| "—".to_owned())
}

fn mark_detail_row(row: ReadSignal<fast_diag::MarkRow>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .py_1()
        .border_b_1()
        .border_color(rgba(t::alpha(t::BORDER, 0x55)))
        .child(
            text(move || row.with(|row| row.metric.label()))
                .flex_1()
                .min_w(px(90.0))
                .text_size(px(11.0))
                .text_color(move || {
                    if row.with(|row| row.before.is_some() || row.worst.is_some()) {
                        rgb(t::TEXT)
                    } else {
                        rgb(t::DIM)
                    }
                }),
        )
        .child(detail_cell(row, MarkColumn::Before))
        .child(detail_cell(row, MarkColumn::AtMark))
        .child(detail_cell(row, MarkColumn::Worst))
        .child(
            text(move || row.with(|row| row.bad.to_string()))
                .w(px(90.0))
                .flex_shrink_0()
                .text_size(px(10.0))
                .text_color(rgb(t::ORANGE))
                .text_right(),
        )
}

fn detail_cell(
    row: ReadSignal<fast_diag::MarkRow>,
    column: MarkColumn,
) -> impl IntoElement {
    text(move || {
        row.with(|row| {
            let value = match column {
                MarkColumn::Before => row.before,
                MarkColumn::AtMark => row.at_mark,
                MarkColumn::Worst => row.worst,
            };
            format_mark_value(value, row.metric)
        })
    })
        .w(px(90.0))
        .flex_shrink_0()
        .text_size(px(10.0))
        .text_color(rgb(t::MUTED))
        .text_right()
        .truncate()
}

/// What the counters mean and how to read the page.
fn guide(ui: Ui) -> View {
    let close_ui = ui.clone();
    card()
        .p_4()
        .flex_col()
        .gap_2()
        .child(
            view()
                .flex_row()
                .items_center()
                .child(section("使用说明", "如何判断卡顿来源"))
                .child(view().flex_1())
                .child(chip("收起", || false, move || close_ui.guide.set(false))),
        )
        .child(guide_line(
            "A · 内存容量",
            "提交内存接近上限、交换区被使用、可用内存低于 1 GB，都会让程序频繁等待内存。",
        ))
        .child(guide_line(
            "B · 尖峰证据",
            "单核跑满说明单线程瓶颈；DPC / 中断偏高通常是驱动；磁盘队列与忙碌时间说明存储是瓶颈。Windows 上这些值来自 PDH 实时计数器，其他平台会标为不可用。",
        ))
        .child(guide_line(
            "C · I/O 吞吐",
            "磁盘与网络的实时速率由 sysinfo 提供；Windows 上其余计数器由 PDH 补齐。",
        ))
        .child(guide_line(
            "标记",
            "在卡顿发生时点「打标记」，前后 10 秒的样本会保留在原位，选中标记即可逐项对比标记前后的最差值和超阈次数。",
        ))
        .child(guide_line(
            "报告",
            "「复制 JSON 报告」会把统计、阈值、不可用项与每个标记的分析复制到剪贴板。",
        ))
}

fn guide_line(title: &'static str, body: &'static str) -> View {
    view()
        .flex_col()
        .gap_1()
        .child(
            text(title)
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(t::ACCENT)),
        )
        .child(text(body).text_size(px(10.0)).text_color(rgb(t::MUTED)))
}
