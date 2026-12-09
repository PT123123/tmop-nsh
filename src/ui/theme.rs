//! The palette, in RGBA hex, kept in one place.

//! Muted palette: only the two warning levels (ORANGE / RED) stay saturated;
//! every other hue is a low-contrast slate so charts and cards do not shout.

pub const BG: u32 = 0x0b0e14;
pub const TITLE: u32 = 0x0d1118;
pub const SIDEBAR: u32 = 0x0f131b;
pub const CARD: u32 = 0x141922;
pub const CARD_SOFT: u32 = 0x11161e;
pub const TRACK: u32 = 0x1b212c;
pub const BORDER: u32 = 0x202734;
pub const BORDER_SOFT: u32 = 0x181e29;
pub const TEXT: u32 = 0xdfe4ec;
pub const MUTED: u32 = 0x8791a2;
pub const DIM: u32 = 0x5a6475;
pub const ACCENT: u32 = 0x7186a3;
pub const PURPLE: u32 = 0x8a839c;
pub const GREEN: u32 = 0x6e9580;
pub const ORANGE: u32 = 0xd98b32;
pub const RED: u32 = 0xd6554c;
pub const CYAN: u32 = 0x6d929c;

/// Gradient stops. They stay in the dark range: the hue drifts, the value does
/// not, so the depth reads without the background turning into a colour.
pub const BG_FROM: u32 = 0x1a2333;
pub const BG_VIA: u32 = 0x111825;
pub const BG_TO: u32 = 0x080b11;
pub const CARD_FROM: u32 = 0x181f2b;
pub const CARD_TO: u32 = 0x11151d;
pub const SIDEBAR_FROM: u32 = 0x18202d;
pub const SIDEBAR_TO: u32 = 0x0a0e15;
pub const TITLE_FROM: u32 = 0x121824;
pub const TITLE_TO: u32 = 0x0a0d13;
/// The soft light that sits behind the content, in the accent hue.
pub const GLOW: u32 = 0x4c6d99;

/// A translucent variant of a palette color (alpha in the low byte).
pub const fn alpha(color: u32, alpha: u32) -> u32 {
    (color & 0xffff_ff00) | (alpha & 0xff)
}

pub fn level_color(level: u8) -> u32 {
    match level {
        2 => RED,
        1 => ORANGE,
        _ => GREEN,
    }
}
