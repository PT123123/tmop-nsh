//! The window backdrop: one canvas, drawn once.
//!
//! A CSS gradient on a view makes the renderer keep a layer for it. The old
//! layout had one per card, and the private memory grew by tens of megabytes
//! (the integrated GPU paid for those layers too). The backdrop is therefore a
//! single canvas: its drawing is computed once, when the window is laid out,
//! and the platform replays the same command list from then on. The window,
//! the title bar and the sidebar are all painted in that one drawing.

use super::theme as t;
use nsh_core::canvas::CanvasGradient;
use nsh_core::prelude::*;

/// The title bar's height and the sidebar's width, in points. They match the
/// shell, which draws both on top of the backdrop.
const TITLE_BAR_H: f32 = 44.0;
const SIDEBAR_W: f32 = 68.0;

/// The backdrop, behind everything: the window's gradient, the title bar's
/// band, the sidebar's column and the accent light in the top left corner.
pub fn backdrop() -> View {
    let size = signal(Size::<Points>::default());
    let draw_size = size.clone();
    view()
        .w_full()
        .h_full()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .on_layout(move |bounds: &Bounds<Points>| size.set(bounds.size))
        .child(canvas(move || paint(draw_size.get())).w_full().h_full())
}

/// Paints the whole window once. The coordinates are the window's own, so the
/// bands land where the shell puts its bars.
fn paint(size: Size<Points>) -> Painter {
    let (width, height) = (size.width.0, size.height.0);
    if width <= 0.0 || height <= 0.0 {
        return Painter::new();
    }
    let content_h = (height - TITLE_BAR_H).max(0.0);

    // The base: a slate blue drifting to near black towards the bottom right.
    let base = CanvasGradient::linear(point(px(0.0), px(0.0)), point(px(width), px(height)))
        .add_color_stop(percentage(0.0), rgba(t::BG_FROM))
        .add_color_stop(percentage(0.55), rgba(t::BG_VIA))
        .add_color_stop(percentage(1.0), rgba(t::BG_TO));

    // The title bar's band, a touch lighter than the window.
    let title = CanvasGradient::linear(point(px(0.0), px(0.0)), point(px(width), px(TITLE_BAR_H)))
        .add_color_stop(percentage(0.0), rgba(t::TITLE_FROM))
        .add_color_stop(percentage(1.0), rgba(t::TITLE_TO));

    // The sidebar's column, from under the title bar down.
    let sidebar = CanvasGradient::linear(
        point(px(0.0), px(TITLE_BAR_H)),
        point(px(SIDEBAR_W), px(height)),
    )
    .add_color_stop(percentage(0.0), rgba(t::SIDEBAR_FROM))
    .add_color_stop(percentage(1.0), rgba(t::SIDEBAR_TO));

    // The accent light: a soft glow in the top left corner of the content.
    let radius = width.min(content_h) * 0.85;
    let glow = CanvasGradient::radial(
        point(px(0.0), px(TITLE_BAR_H)),
        px(0.0),
        point(px(0.0), px(TITLE_BAR_H)),
        px(radius),
    )
    .add_color_stop(percentage(0.0), rgba(t::alpha(t::GLOW, 0x30)))
    .add_color_stop(percentage(1.0), rgba(0x00000000));

    Painter::new()
        .fill_style(base)
        .fill_rect(px(0.0), px(0.0), px(width), px(height))
        .fill_style(title)
        .fill_rect(px(0.0), px(0.0), px(width), px(TITLE_BAR_H))
        .fill_style(sidebar)
        .fill_rect(px(0.0), px(TITLE_BAR_H), px(SIDEBAR_W), px(content_h))
        .fill_style(glow)
        .fill_rect(px(0.0), px(TITLE_BAR_H), px(width), px(content_h))
}
