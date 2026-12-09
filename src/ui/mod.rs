//! Application shell: custom title bar, sidebar, header and page routing.

mod diagnostics;
mod overview;
mod processes;
mod state;
mod system;
mod theme;
mod widgets;

use nsh_base::title_bar;
use nsh_core::desktop::{TitleBarOptions, TitleBarStyle, WindowAttributes};
use nsh_core::element::desktop::window as app_window;
use nsh_core::element::input;
use nsh_core::prelude::*;
use state::Ui;
use std::time::Duration;
use theme as t;

#[component]
pub fn App() -> impl IntoElement {
    let ui = Ui::new();
    let tick = ui.clone();
    effect(move || {
        let base = tick.base.clone();
        let task = set_interval(Duration::from_secs(1), move || base.refresh());
        cleanup(move || task.cancel());
    });

    // The diagnostics sampler can run at 100 ms; publish its view at its own cadence so a fast
    // sample is never hidden behind the ordinary one-second system tick.
    let fast_tick = ui.clone();
    effect(move || {
        let base = fast_tick.base.clone();
        let task = set_interval(Duration::from_millis(100), move || base.refresh_fast());
        cleanup(move || task.cancel());
    });

    // The fast sampler runs while the diagnostics page is open, or always when "keep sampling"
    // is on. An explicit pause wins over both.
    let sampling_ui = ui.clone();
    effect(move || {
        let base = sampling_ui.base.clone();
        let page = sampling_ui.page;
        let keep = sampling_ui.keep_sampling;
        let paused = sampling_ui.diag_paused;
        let _ = (page.get(), keep.get(), paused.get());
        base.sync_sampling();
    });

    let mut bar = TitleBarOptions::default();
    bar.style = TitleBarStyle::Hidden;
    bar.height = Some(px(44.0));

    let mut attributes = WindowAttributes::default();
    attributes.title_bar = Some(bar);
    attributes.min_size = Some(Some(size(px(760.0), px(560.0))));

    app_window()
        .id("main")
        .title("TMOP NSH")
        .attributes(attributes)
        .content(move || shell(ui.clone()))
}

fn shell(ui: Ui) -> impl IntoElement {
    view()
        .w_full()
        .h_full()
        .flex_col()
        .bg(rgb(t::BG))
        .text_color(rgb(t::TEXT))
        .child(titlebar(ui.clone()))
        .child(
            view()
                .flex_1()
                .w_full()
                .flex_row()
                .overflow_hidden()
                .child(sidebar(ui.clone()))
                .child(
                    view()
                        .flex_1()
                        .flex_col()
                        .overflow_hidden()
                        .child(header(ui.clone()))
                        .child(pages(ui)),
                ),
        )
}

fn titlebar(ui: Ui) -> impl IntoElement {
    let notice_ui = ui.clone();
    let time_ui = ui;
    title_bar()
        .h(px(44.0))
        .bg(rgb(t::TITLE))
        .border_b_1()
        .border_color(rgb(t::BORDER))
        .child(
            view()
                .flex_1()
                .h_full()
                .flex_row()
                .items_center()
                .gap_3()
                .px_4()
                .child(
                    view()
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded(px(6.0))
                        .bg(rgb(t::ACCENT))
                        .items_center()
                        .justify_center()
                        .child(
                            text("T")
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff)),
                        ),
                )
                .child(
                    text("TMOP")
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    text("NSH")
                        .text_size(px(9.0))
                        .text_color(rgb(t::ACCENT))
                        .px_2()
                        .py_1()
                        .rounded(px(5.0))
                        .bg(rgba(t::alpha(t::ACCENT, 0x22))),
                )
                .child(view().flex_1())
                .child(
                    text(move || notice_ui.notice.get())
                        .text_size(px(11.0))
                        .text_color(rgb(t::ACCENT)),
                )
                .child(
                    text(move || {
                        format!(
                            "{} · {}",
                            time_ui.data.with(|data| data.updated.clone()),
                            state::interval_text(
                                time_ui.data.with(|data| data.diag.interval_ms)
                            )
                        )
                    })
                    .text_size(px(10.0))
                    .text_color(rgb(t::DIM)),
                ),
        )
}

fn sidebar(ui: Ui) -> impl IntoElement {
    let host_ui = ui.clone();
    view()
        .w(px(180.0))
        .h_full()
        .flex_shrink_0()
        .bg(rgb(t::SIDEBAR))
        .border_r_1()
        .border_color(rgb(t::BORDER))
        .flex_col()
        .py_3()
        .px_2()
        .gap_1()
        .child(nav_item(ui.clone(), 0, "概览", "实时总览"))
        .child(nav_item(ui.clone(), 1, "进程", "任务管理"))
        .child(nav_item(ui.clone(), 2, "诊断", "阈值采样"))
        .child(nav_item(ui.clone(), 3, "系统", "硬件信息"))
        .child(view().flex_1())
        .child(
            view()
                .p_3()
                .rounded(px(9.0))
                .bg(rgb(t::CARD_SOFT))
                .border_1()
                .border_color(rgb(t::BORDER_SOFT))
                .flex_col()
                .gap_1()
                .child(
                    text("TMOP NSH")
                        .text_size(px(10.0))
                        .text_color(rgb(t::MUTED)),
                )
                .child(
                    text(move || {
                        host_ui.data.with(|data| {
                            if data.details.host_name.is_empty() {
                                "轻量原生系统监控".to_owned()
                            } else {
                                data.details.host_name.clone()
                            }
                        })
                    })
                    .text_size(px(9.0))
                    .text_color(rgb(t::DIM))
                    .truncate(),
                )
                .child(
                    text("v0.4.3 · NSH 0.9")
                        .text_size(px(9.0))
                        .text_color(rgb(t::DIM)),
                ),
        )
}

fn nav_item(ui: Ui, index: u8, label: &'static str, hint: &'static str) -> View {
    let page = ui.page;
    let active = move || page.get() == index;
    let press_ui = ui;
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(38.0))
        .px_2()
        .rounded(px(8.0))
        .cursor_pointer()
        .bg(move || {
            if active() {
                rgba(t::alpha(t::ACCENT, 0x1f))
            } else {
                rgba(0x00000000)
            }
        })
        .hover(|s| s.bg(rgba(0xffffff08)))
        .active(|s| s.opacity(0.7))
        .on_press(move || {
            press_ui.page.set(index);
            press_ui.notice.set(String::new());
        })
        .child(
            view()
                .w(px(3.0))
                .h(px(16.0))
                .rounded(px(2.0))
                .bg(move || {
                    if active() {
                        rgb(t::ACCENT)
                    } else {
                        rgba(0x00000000)
                    }
                }),
        )
        .child(
            text(label)
                .flex_1()
                .text_size(px(12.0))
                .text_color(move || {
                    if active() {
                        rgb(t::TEXT)
                    } else {
                        rgb(t::MUTED)
                    }
                }),
        )
        .child(
            text(hint)
                .text_size(px(9.0))
                .text_color(move || {
                    if active() {
                        rgb(t::DIM)
                    } else {
                        rgba(0xffffff00)
                    }
                }),
        )
}

fn header(ui: Ui) -> impl IntoElement {
    let title_ui = ui.clone();
    let subtitle_ui = ui.clone();
    let value_ui = ui.clone();
    let change_ui = ui.clone();
    view()
        .px_5()
        .py_3()
        .flex_col()
        .gap_3()
        .border_b_1()
        .border_color(rgb(t::BORDER_SOFT))
        .child(
            view()
                .flex_row()
                .items_center()
                .flex_wrap()
                .gap_3()
                .child(
                    view()
                        .flex_col()
                        .child(
                            text(move || page_titles(title_ui.page.get()).0)
                                .text_size(px(18.0))
                                .font_weight(FontWeight::BOLD),
                        )
                        .child(
                            text(move || page_titles(subtitle_ui.page.get()).1)
                                .text_size(px(11.0))
                                .text_color(rgb(t::MUTED)),
                        ),
                )
                .child(view().flex_1())
                .child(
                    view()
                        .w(px(280.0))
                        .h(px(30.0))
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .rounded(px(8.0))
                        .bg(rgba(0xffffff08))
                        .border_1()
                        .border_color(rgb(t::BORDER_SOFT))
                        .child(
                            text("⌕")
                                .text_size(px(12.0))
                                .text_color(rgb(t::DIM)),
                        )
                        .child(
                            input()
                                .value(move || value_ui.search.get())
                                .placeholder("搜索进程 / PID / 用户")
                                .flex_1()
                                .h_full()
                                .text_size(px(12.0))
                                .text_color(rgb(t::TEXT))
                                .on_change(move |value: &str| {
                                    change_ui.search.set(value.to_owned())
                                }),
                        ),
                ),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(widgets::stat(
                    ui.clone(),
                    "CPU",
                    t::ACCENT,
                    |data| crate::core::format::percent(data.snap.cpu_usage),
                    |data| {
                        format!(
                            "{} 核心",
                            data.snap.per_core.len()
                        )
                    },
                ))
                .child(widgets::stat(
                    ui.clone(),
                    "内存",
                    t::PURPLE,
                    |data| crate::core::format::percent(data.snap.mem_percent()),
                    |data| {
                        format!(
                            "可用 {}",
                            crate::core::format::bytes(
                                data.snap.mem_total.saturating_sub(data.snap.mem_used)
                            )
                        )
                    },
                ))
                .child(widgets::stat(
                    ui.clone(),
                    "磁盘",
                    t::ORANGE,
                    |data| crate::core::format::bytes_rate(data.snap.disk_bps()),
                    |_| "读 + 写".to_owned(),
                ))
                .child(widgets::stat(
                    ui,
                    "网络",
                    t::GREEN,
                    |data| crate::core::format::bytes_rate(data.snap.net_bps()),
                    |_| "收 + 发".to_owned(),
                )),
        )
}

fn page_titles(page: u8) -> (&'static str, &'static str) {
    match page {
        1 => ("进程", "按 CPU、内存或磁盘排序，选中后可结束任务"),
        2 => ("诊断", "实时阈值、穿越次数与手动标记"),
        3 => ("系统", "操作系统、硬件、磁盘与网络接口"),
        _ => ("概览", "CPU、内存、磁盘与网络实时状态"),
    }
}

fn pages(ui: Ui) -> impl IntoElement {
    let page = ui.page;
    let overview_ui = ui.clone();
    let processes_ui = ui.clone();
    let diagnostics_ui = ui.clone();
    let system_ui = ui;
    view()
        .flex_1()
        .w_full()
        .overflow_hidden()
        .child(when(
            move || page.get() == 0,
            move || overview::page(overview_ui.clone()),
        ))
        .child(when(
            move || page.get() == 1,
            move || processes::page(processes_ui.clone()),
        ))
        .child(when(
            move || page.get() == 2,
            move || diagnostics::page(diagnostics_ui.clone()),
        ))
        .child(when(
            move || page.get() == 3,
            move || system::page(system_ui.clone()),
        ))
}
