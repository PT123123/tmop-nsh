//! Small shared widgets: cards, chips, bars and sparklines.

use super::state::{Ui, UiData};
use super::theme as t;
use crate::core::model::HistoryPoint;
use nsh_base::plot::{Curve, Scale, area, line, plot};
use nsh_core::element::{RowAccessor, Rows};
use nsh_core::prelude::*;

pub fn card() -> View {
    view()
        .bg(rgb(t::CARD))
        .bg_linear_to_b()
        .gradient_from(rgb(t::CARD_FROM))
        .gradient_to(rgb(t::CARD_TO))
        .rounded(px(12.0))
        .border_1()
        .border_color(rgb(t::BORDER))
}

pub fn section(title: &'static str, hint: &'static str) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            view()
                .w(px(3.0))
                .h(px(13.0))
                .rounded(px(2.0))
                .bg(rgb(t::ACCENT)),
        )
        .child(text(title).text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD))
        .child(text(hint).text_size(px(11.0)).text_color(rgb(t::DIM)))
}

pub fn stat(
    ui: Ui,
    label: &'static str,
    color: u32,
    value: impl Fn(&UiData) -> String + 'static,
    hint: impl Fn(&UiData) -> String + 'static,
) -> View {
    let value_ui = ui.clone();
    let hint_ui = ui;
    view()
        .w(px(126.0))
        .min_w(px(118.0))
        .flex_grow(1.0)
        .h(px(64.0))
        .px_3()
        .py_2()
        .rounded(px(10.0))
        .bg(rgb(t::CARD))
        .border_1()
        .border_color(rgb(t::BORDER_SOFT))
        .flex_col()
        .justify_center()
        .gap_1()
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
                .child(text(label).text_size(px(11.0)).text_color(rgb(t::MUTED))),
        )
        .child(
            text(move || value_ui.data.with(|data| value(data)))
                .text_size(px(18.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(move || hint_ui.data.with(|data| hint(data)))
                .text_size(px(10.0))
                .text_color(rgb(t::DIM)),
        )
}

pub fn chip(
    label: &'static str,
    active: impl Fn() -> bool + Copy + 'static,
    action: impl Fn() + 'static,
) -> View {
    view()
        .px_3()
        .py_1()
        .rounded(px(7.0))
        .cursor_pointer()
        .bg(move || {
            if active() {
                rgba(t::alpha(t::ACCENT, 0x26))
            } else {
                rgba(0xffffff08)
            }
        })
        .text_color(move || {
            if active() {
                rgb(t::ACCENT)
            } else {
                rgb(t::MUTED)
            }
        })
        .active(|s| s.opacity(0.65))
        .on_press(move || action())
        .child(text(label).text_size(px(12.0)))
}

pub fn action_button(label: &'static str, color: u32, action: impl Fn() + 'static) -> View {
    view()
        .px_3()
        .py_1()
        .rounded(px(7.0))
        .cursor_pointer()
        .bg(rgba(t::alpha(color, 0x1c)))
        .border_1()
        .border_color(rgba(t::alpha(color, 0x66)))
        .text_color(rgb(color))
        .active(|s| s.opacity(0.65))
        .on_press(move || action())
        .child(text(label).text_size(px(12.0)))
}

pub fn bar(ratio: impl Fn() -> f32 + 'static, color: u32) -> View {
    view()
        .w_full()
        .h(px(5.0))
        .rounded(px(3.0))
        .bg(rgb(t::TRACK))
        .overflow_hidden()
        .child(
            view()
                .h_full()
                .rounded(px(3.0))
                .bg(rgb(color))
                .w(move || relative(ratio().clamp(0.0, 1.0))),
        )
}

pub fn spark(
    ui: Ui,
    pick: fn(&HistoryPoint) -> f64,
    color: u32,
    domain: Option<[f64; 2]>,
) -> impl IntoElement {
    let mut chart = plot()
        .overflow_hidden()
        .data(move || {
            let values = ui.data.with(|data| {
                let start = data.history.len().saturating_sub(60);
                data.history[start..].iter().map(pick).collect::<Vec<f64>>()
            });
            let values = if values.is_empty() {
                vec![0.0]
            } else {
                values
            };
            let count = values.len();
            Rows::from_columns(count, [("v".into(), values)])
        })
        .y(RowAccessor::key("v"))
        .interactive(false)
        .w_full()
        .h(px(44.0))
        .stroke_width(px(1.5))
        .child(
            area()
                .curve(Curve::Linear)
                .fill_color(rgba(t::alpha(color, 0x24))),
        )
        .child(line().curve(Curve::Linear).stroke_color(rgb(color)));
    if let Some(domain) = domain {
        chart = chart.y_scale(Scale::Linear {
            domain: Some(domain),
            reverse: false,
        });
    }
    // Plot draws its own canvas; clip it as well as laying it out so a steep sample can never
    // paint over the neighbouring card.
    view()
        .w_full()
        .h(px(44.0))
        .overflow_hidden()
        .child(chart)
}

/// A sparkline of one fast-diagnostics metric, read straight from the sampler's sample ring.
///
/// The cell grows with the space its row leaves over, so a table can hand the
/// slack to the chart instead of to an empty gap. The plot draws its own
/// canvas, so the cell clips it.
pub fn fast_spark(
    ui: Ui,
    metric: crate::core::fast_diag::Metric,
    color: u32,
) -> impl IntoElement {
    view()
        .w(px(60.0))
        .min_w(px(60.0))
        .flex_grow(1.0)
        .flex_shrink(1.0)
        .h(px(26.0))
        .overflow_hidden()
        .child(
            plot()
        .data(move || {
            let values: Vec<f64> = ui.fast.with(|view| {
                let start = view.spark.len().saturating_sub(120);
                view.spark[start..]
                    .iter()
                    .filter_map(|sample| sample.get(metric).map(f64::from))
                    .collect()
            });
            let values = if values.is_empty() { vec![0.0] } else { values };
            let count = values.len();
            Rows::from_columns(count, [("v".into(), values)])
        })
        .y(RowAccessor::key("v"))
        .interactive(false)
        .w_full()
        .h(px(26.0))
        .stroke_width(px(1.2))
        .child(line().curve(Curve::Linear).stroke_color(rgb(color)))
        )
}
