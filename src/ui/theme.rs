//! The palette, in RGBA hex, kept in one place.

pub const BG: u32 = 0x0a0d13;
pub const TITLE: u32 = 0x0b0f16;
pub const SIDEBAR: u32 = 0x0d1119;
pub const CARD: u32 = 0x121823;
pub const CARD_SOFT: u32 = 0x10151e;
pub const TRACK: u32 = 0x1a2130;
pub const BORDER: u32 = 0x1e2634;
pub const BORDER_SOFT: u32 = 0x171e2a;
pub const TEXT: u32 = 0xe6eaf2;
pub const MUTED: u32 = 0x8a94a8;
pub const DIM: u32 = 0x5c677c;
pub const ACCENT: u32 = 0x4f8cff;
pub const PURPLE: u32 = 0xa78bfa;
pub const GREEN: u32 = 0x30d158;
pub const ORANGE: u32 = 0xff9f0a;
pub const RED: u32 = 0xff453a;
pub const CYAN: u32 = 0x22d3ee;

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
