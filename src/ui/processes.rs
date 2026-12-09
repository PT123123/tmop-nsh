//! The process table: filter, sort, inspect and end tasks.

use super::state::{ProcRow, Ui};
use super::theme as t;
use super::widgets::{action_button, bar, chip};
use crate::core::format as fmt;
use nsh_core::prelude::*;

pub fn page(ui: Ui) -> impl IntoElement {
    view()
        .flex_1()
        .flex_col()
        .overflow_hidden()
        .child(toolbar(ui.clone()))
        .child(header_row())
        .child(details(ui.clone()))
        .child(
            list(
                {
                    let count_ui = ui.clone();
                    move || count_ui.rows.with(|rows| rows.len())
                },
                {
                    let row_ui = ui;
                    move |at: Position| proc_row(row_ui.clone(), at.index())
                },
            )
            .flex_1()
            .w_full(),
        )
}

fn toolbar(ui: Ui) -> View {
    let (filter, sort) = (ui.filter, ui.sort);
    let count_ui = ui.clone();
    view()
        .px_5()
        .py_3()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap_2()
        .border_b_1()
        .border_color(rgb(t::BORDER_SOFT))
        .child(
            text("进程")
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(move || format!("{} 项", count_ui.rows.with(|rows| rows.len())))
                .text_size(px(11.0))
                .text_color(rgb(t::MUTED)),
        )
        .child(view().w(px(8.0)))
        .child(chip(
            "全部",
            move || filter.get() == 0,
            move || filter.set(0),
        ))
        .child(chip(
            "运行中",
            move || filter.get() == 1,
            move || filter.set(1),
        ))
        .child(chip(
            "休眠",
            move || filter.get() == 2,
            move || filter.set(2),
        ))
        .child(chip(
            "高占用",
            move || filter.get() == 3,
            move || filter.set(3),
        ))
        .child(view().flex_1())
        .child(text("排序").text_size(px(11.0)).text_color(rgb(t::DIM)))
        .child(chip("CPU", move || sort.get() == 0, {
            let ui = ui.clone();
            move || sort_by(&ui, 0)
        }))
        .child(chip("内存", move || sort.get() == 1, {
            let ui = ui.clone();
            move || sort_by(&ui, 1)
        }))
        .child(chip("磁盘", move || sort.get() == 2, {
            let ui = ui.clone();
            move || sort_by(&ui, 2)
        }))
        .child(chip("私有", move || sort.get() == 7, {
            let ui = ui.clone();
            move || sort_by(&ui, 7)
        }))
        .child(chip("名称", move || sort.get() == 3, {
            let ui = ui.clone();
            move || sort_by(&ui, 3)
        }))
}

fn sort_by(ui: &Ui, sort: u8) {
    if ui.sort.get() == sort {
        ui.asc.update(|asc| *asc = !*asc);
    } else {
        ui.sort.set(sort);
        ui.asc.set(false);
    }
}

fn header_row() -> View {
    view()
        .h(px(28.0))
        .pl_3()
        .pr_5()
        .flex_row()
        .items_center()
        .gap_2()
        .bg(rgb(t::CARD_SOFT))
        .border_b_1()
        .border_color(rgb(t::BORDER_SOFT))
        .child(head("进程", None))
        .child(head("PID", Some(56.0)))
        .child(head("用户", Some(84.0)))
        .child(head("状态", Some(50.0)))
        .child(head("CPU", Some(72.0)))
        .child(head("占用条", Some(84.0)))
        .child(head(fmt::WORKING_SET_LABEL, Some(82.0)))
        .child(head(fmt::PRIVATE_MEMORY_LABEL, Some(82.0)))
        .child(head("磁盘", Some(86.0)))
}

fn head(label: &'static str, width: Option<f32>) -> impl IntoElement {
    let mut cell = text(label)
        .flex_shrink_0()
        .text_size(px(10.0))
        .text_color(rgb(t::DIM));
    cell = match width {
        Some(width) => cell.w(px(width)).text_right(),
        None => cell.flex_1(),
    };
    cell
}

fn proc_row(ui: Ui, index: usize) -> View {
    let pid = ui
        .rows
        .with(|rows| rows.get(index).map(|row| row.pid).unwrap_or(u32::MAX));
    let bg_ui = ui.clone();
    let name_ui = ui.clone();
    let pid_ui = ui.clone();
    let user_ui = ui.clone();
    let state_ui = ui.clone();
    let cpu_ui = ui.clone();
    let cpu_bar_ui = ui.clone();
    let mem_ui = ui.clone();
    let private_ui = ui.clone();
    let disk_ui = ui.clone();
    let press_ui = ui;
    view()
        .h(px(34.0))
        .pl_3()
        .pr_5()
        .flex_row()
        .items_center()
        .gap_2()
        .border_b_1()
        .border_color(rgba(t::alpha(t::BORDER, 0x66)))
        .cursor_pointer()
        .bg(move || {
            if bg_ui.selected.get() == pid {
                rgba(t::alpha(t::ACCENT, 0x1f))
            } else {
                rgba(0x00000000)
            }
        })
        .hover(|s| s.bg(rgba(0xffffff07)))
        .active(|s| s.opacity(0.75))
        .on_press(move || press_ui.press_process(pid))
        .child(
            text(move || {
                name_ui
                    .rows
                    .with(|rows| rows.get(index).map(|row| row.name.clone()).unwrap_or_default())
            })
            .flex_1()
            .min_w(px(90.0))
            .text_size(px(12.0))
            .truncate(),
        )
        .child(cell(
            pid_ui,
            index,
            |row| row.pid.to_string(),
            56.0,
            t::MUTED,
        ))
        .child(cell(user_ui, index, |row| row.user.clone(), 84.0, t::MUTED))
        .child(cell(
            state_ui,
            index,
            |row| row.state.clone(),
            50.0,
            t::MUTED,
        ))
        .child(cell(
            cpu_ui,
            index,
            |row| row.cpu_text.clone(),
            72.0,
            t::ACCENT,
        ))
        .child(
            view()
                .w(px(84.0))
                .flex_shrink_0()
                .child(bar(
                    move || {
                        cpu_bar_ui.rows.with(|rows| {
                            rows.get(index).map(|row| row.cpu / 100.0).unwrap_or(0.0)
                        })
                    },
                    t::ACCENT,
                )),
        )
        .child(cell(
            mem_ui,
            index,
            |row| row.mem_text.clone(),
            82.0,
            t::PURPLE,
        ))
        .child(cell(
            private_ui,
            index,
            |row| row.private_text.clone(),
            82.0,
            t::CYAN,
        ))
        .child(cell(
            disk_ui,
            index,
            |row| row.disk_text.clone(),
            86.0,
            t::ORANGE,
        ))
}

fn cell(
    ui: Ui,
    index: usize,
    pick: fn(&ProcRow) -> String,
    width: f32,
    color: u32,
) -> impl IntoElement {
    text(move || {
        ui.rows
            .with(|rows| rows.get(index).map(pick).unwrap_or_default())
    })
    .w(px(width))
    .flex_shrink_0()
    .text_size(px(11.0))
    .text_color(rgb(color))
    .text_right()
    .truncate()
}

fn details(ui: Ui) -> impl IntoElement {
    let cond_ui = ui.clone();
    let empty_ui = ui.clone();
    let name_ui = ui.clone();
    let meta_ui = ui.clone();
    let exe_ui = ui.clone();
    let cmd_ui = ui.clone();
    let kill_ui = ui.clone();
    let cmd_copy_ui = ui.clone();
    let exe_copy_ui = ui.clone();
    let open_ui = ui.clone();
    let close_ui = ui.clone();
    when(
        move || cond_ui.selected.get() != u32::MAX,
        move || {
            let name_ui = name_ui.clone();
            let meta_ui = meta_ui.clone();
            let exe_ui = exe_ui.clone();
            let cmd_ui = cmd_ui.clone();
            let kill_ui = kill_ui.clone();
            let cmd_copy_ui = cmd_copy_ui.clone();
            let exe_copy_ui = exe_copy_ui.clone();
            let open_ui = open_ui.clone();
            let close_ui = close_ui.clone();
            view()
                .px_5()
                .py_2()
                .flex_col()
                .gap_1()
                .bg(rgb(t::CARD_SOFT))
                .border_b_1()
                .border_color(rgb(t::BORDER_SOFT))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            text(move || selected(&name_ui, |row| row.name.clone()))
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            text(move || {
                                selected(&meta_ui, |row| {
                                    format!(
                                        "PID {} · {} · {} · 运行 {} · 父进程 {}",
                                        row.pid, row.user, row.state, row.run_time, row.parent
                                    )
                                })
                            })
                            .text_size(px(11.0))
                            .text_color(rgb(t::MUTED))
                            .max_w(px(360.0))
                            .truncate(),
                        )
                        .child(view().flex_1())
                        .child(action_button("结束进程", t::RED, move || {
                            kill_ui.kill_selected()
                        }))
                        .child(action_button("复制命令行", t::MUTED, move || {
                            cmd_copy_ui.copy_selected(true)
                        }))
                        .child(action_button("复制路径", t::MUTED, move || {
                            exe_copy_ui.copy_selected(false)
                        }))
                        .child(action_button("打开位置", t::CYAN, move || {
                            open_ui.open_selected_location()
                        }))
                        .child(chip("取消选择", || false, move || {
                            close_ui.selected.set(u32::MAX)
                        })),
                )
                .child(
                    text(move || selected(&exe_ui, |row| row.exe.clone()))
                        .text_size(px(10.0))
                        .text_color(rgb(t::DIM))
                        .truncate(),
                )
                .child(
                    text(move || selected(&cmd_ui, |row| row.cmd.clone()))
                        .text_size(px(10.0))
                        .text_color(rgb(t::DIM))
                        .truncate(),
                )
        },
    )
    .otherwise(move || {
        let empty_ui = empty_ui.clone();
        view()
            .px_5()
            .py_2()
            .text_size(px(11.0))
            .text_color(rgb(t::DIM))
            .child(text("选择一行查看详情、结束任务或复制路径与命令行。"))
            .child(
                text(move || {
                    if empty_ui.rows.with(|rows| rows.is_empty()) {
                        "  暂无匹配的进程".to_owned()
                    } else {
                        String::new()
                    }
                })
                .text_color(rgb(t::ORANGE)),
            )
    })
}

fn selected(ui: &Ui, pick: impl Fn(&ProcRow) -> String) -> String {
    let pid = ui.selected.get();
    ui.rows.with(|rows| {
        rows.iter()
            .find(|row| row.pid == pid)
            .map(&pick)
            .unwrap_or_default()
    })
}
