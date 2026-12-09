//! System page: machine details, storage and network interfaces.

use super::state::{Ui, UiData};
use super::theme as t;
use super::widgets::{bar, card, section};
use crate::core::format as fmt;
use nsh_core::prelude::*;

pub fn page(ui: Ui) -> impl IntoElement {
    scroll().flex_1().w_full().child(
        view()
            .p_5()
            .flex_col()
            .gap_4()
            .child(info_card(ui.clone()))
            .child(cores_card(ui.clone()))
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_3()
                    .child(disks_card(ui.clone()))
                    .child(nets_card(ui)),
            ),
    )
}

fn cores_card(ui: Ui) -> View {
    let count = ui.data.with(|data| {
        let from_snapshot = data.snap.per_core.len();
        if from_snapshot > 0 { from_snapshot } else { data.details.logical_cores }
    });
    card()
        .p_4()
        .flex_col()
        .gap_3()
        .child(section("逻辑核心", "实时占用热力图"))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .children((0..count).map(|index| core_cell(ui.clone(), index))),
        )
}

fn core_cell(ui: Ui, index: usize) -> View {
    let value_ui = ui.clone();
    let bar_ui = ui;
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
                    text(format!("核心 {}", index + 1))
                        .text_size(px(9.0))
                        .text_color(rgb(t::DIM)),
                )
                .child(
                    text(move || {
                        value_ui.data.with(|data| match data.snap.per_core.get(index) {
                            Some(usage) => format!("{usage:.0}%"),
                            None => "-".to_owned(),
                        })
                    })
                    .text_size(px(10.0))
                    .text_color(rgb(t::MUTED)),
                ),
        )
        .child(bar(
            move || {
                bar_ui.data.with(|data| {
                    data.snap.per_core.get(index).copied().unwrap_or(0.0) / 100.0
                })
            },
            t::ACCENT,
        ))
}

fn info_card(ui: Ui) -> View {
    view()
        .flex_row()
        .flex_wrap()
        .gap_3()
        .child(
            card()
                .p_4()
                .flex_1()
                .min_w(px(320.0))
                .flex_col()
                .gap_2()
                .child(section("系统信息", "本机"))
                .children([
                    info(ui.clone(), "系统", |data| text_or_dash(&data.details.os_name)),
                    info(ui.clone(), "版本", |data| text_or_dash(&data.details.os_version)),
                    info(ui.clone(), "内核", |data| text_or_dash(&data.details.kernel_version)),
                    info(ui.clone(), "主机名", |data| text_or_dash(&data.details.host_name)),
                    info(ui.clone(), "当前用户", |data| text_or_dash(&data.details.user_name)),
                    info(ui.clone(), "架构", |data| text_or_dash(&data.details.cpu_arch)),
                ]),
        )
        .child(
            card()
                .p_4()
                .flex_1()
                .min_w(px(320.0))
                .flex_col()
                .gap_2()
                .child(section("硬件与运行", "实时"))
                .children([
                    info(ui.clone(), "处理器", |data| text_or_dash(&data.details.cpu_brand)),
                    info(ui.clone(), "物理核心", |data| {
                        data.details.physical_cores.to_string()
                    }),
                    info(ui.clone(), "逻辑核心", |data| {
                        data.details.logical_cores.to_string()
                    }),
                    info(ui.clone(), "启动时间", |data| {
                        fmt::timestamp(data.details.boot_time)
                    }),
                    info(ui.clone(), "运行时长", |data| fmt::duration(data.snap.uptime)),
                    info(ui, "交换分区", |data| {
                        format!(
                            "{} / {}",
                            fmt::bytes(data.snap.swap_used),
                            fmt::bytes(data.snap.swap_total)
                        )
                    }),
                ]),
        )
}

fn info(
    ui: Ui,
    label: &'static str,
    pick: fn(&UiData) -> String,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_start()
        .gap_2()
        .py_1()
        .child(
            text(label)
                .w(px(76.0))
                .flex_shrink_0()
                .text_size(px(11.0))
                .text_color(rgb(t::MUTED)),
        )
        .child(
            text(move || ui.data.with(|data| pick(data)))
                .flex_1()
                .text_size(px(12.0))
                .truncate(),
        )
}

fn text_or_dash(value: &str) -> String {
    if value.is_empty() {
        "-".to_owned()
    } else {
        value.to_owned()
    }
}

fn disks_card(ui: Ui) -> View {
    let count = ui.data.with(|data| data.details.disks.len().min(6));
    card()
        .p_4()
        .flex_1()
        .min_w(px(340.0))
        .flex_col()
        .gap_2()
        .child(section("磁盘", "容量与吞吐"))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .py_1()
                .border_b_1()
                .border_color(rgb(t::BORDER_SOFT))
                .child(text("设备 / 挂载").flex_1().text_size(px(9.0)).text_color(rgb(t::DIM)))
                .child(text("使用率").w(px(40.0)).text_size(px(9.0)).text_color(rgb(t::DIM)).text_right())
                .child(text("可用 / 容量").w(px(190.0)).text_size(px(9.0)).text_color(rgb(t::DIM)).text_right()),
        )
        .children((0..count).map(move |index| {
            let label_ui = ui.clone();
            let kind_ui = ui.clone();
            let bar_ui = ui.clone();
            let detail_ui = ui.clone();
            view()
                .flex_col()
                .gap_1()
                .py_1()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            text(move || {
                                label_ui.data.with(|data| {
                                    data.details
                                        .disks
                                        .get(index)
                                        .map(|disk| {
                                            let mount = if disk.mount.is_empty() {
                                                "-".to_owned()
                                            } else {
                                                disk.mount.clone()
                                            };
                                            format!("{} · {}", disk.name, mount)
                                        })
                                        .unwrap_or_default()
                                })
                            })
                            .flex_1()
                            .text_size(px(11.0))
                            .truncate(),
                        )
                        .child(
                            text(move || {
                                kind_ui.data.with(|data| {
                                    data.details
                                        .disks
                                        .get(index)
                                        .map(|disk| disk.kind.clone())
                                        .unwrap_or_default()
                                })
                            })
                            .text_size(px(9.0))
                            .text_color(rgb(t::DIM)),
                        ),
                )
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
                        detail_ui.data.with(|data| {
                            data.details
                                .disks
                                .get(index)
                                .map(|disk| {
                                    format!(
                                        "{} 可用 / {} · {} · 读 {} 写 {}",
                                        fmt::bytes(disk.available),
                                        fmt::bytes(disk.total),
                                        disk.file_system,
                                        fmt::bytes_rate(disk.read_bps),
                                        fmt::bytes_rate(disk.write_bps)
                                    )
                                })
                                .unwrap_or_default()
                        })
                    })
                    .text_size(px(9.0))
                    .text_color(rgb(t::DIM))
                    .truncate(),
                )
        }))
}

fn nets_card(ui: Ui) -> View {
    let count = ui.data.with(|data| data.details.networks.len().min(6));
    card()
        .p_4()
        .flex_1()
        .min_w(px(340.0))
        .flex_col()
        .gap_2()
        .child(section("网络", "接口与流量"))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .py_1()
                .border_b_1()
                .border_color(rgb(t::BORDER_SOFT))
                .child(text("接口 / 地址").flex_1().text_size(px(9.0)).text_color(rgb(t::DIM)))
                .child(text("MAC").w(px(110.0)).text_size(px(9.0)).text_color(rgb(t::DIM)).text_right())
                .child(text("速率").w(px(150.0)).text_size(px(9.0)).text_color(rgb(t::DIM)).text_right()),
        )
        .children((0..count).map(move |index| {
            let label_ui = ui.clone();
            let mac_ui = ui.clone();
            let detail_ui = ui.clone();
            let totals_ui = ui.clone();
            view()
                .flex_col()
                .gap_1()
                .py_1()
                .border_b_1()
                .border_color(rgba(t::alpha(t::BORDER, 0x55)))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            text(move || {
                                label_ui.data.with(|data| {
                                    data.snap
                                        .networks
                                        .get(index)
                                        .map(|net| {
                                            let ips = if net.ips.is_empty() {
                                                "-".to_owned()
                                            } else {
                                                net.ips.join(", ")
                                            };
                                            format!("{} · {}", net.name, ips)
                                        })
                                        .unwrap_or_default()
                                })
                            })
                            .flex_1()
                            .text_size(px(11.0))
                            .truncate(),
                        )
                        .child(
                            text(move || {
                                mac_ui.data.with(|data| {
                                    data.snap
                                        .networks
                                        .get(index)
                                        .map(|net| net.mac.clone())
                                        .unwrap_or_default()
                                })
                            })
                            .text_size(px(9.0))
                            .text_color(rgb(t::DIM)),
                        ),
                )
                .child(
                    text(move || {
                        detail_ui.data.with(|data| {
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
                    .text_size(px(10.0))
                    .text_color(rgb(t::GREEN)),
                )
                .child(
                    text(move || {
                        totals_ui.data.with(|data| {
                            data.snap
                                .networks
                                .get(index)
                                .map(|net| {
                                    format!(
                                        "累计 ↓ {}   ↑ {}",
                                        fmt::bytes(net.total_received),
                                        fmt::bytes(net.total_transmitted)
                                    )
                                })
                                .unwrap_or_default()
                        })
                    })
                    .text_size(px(9.0))
                    .text_color(rgb(t::DIM)),
                )
        }))
}
