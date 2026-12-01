//! Design tokens, one for one with web/src/theme.css (Leo's design audit 2026-10-28): nine greys, text colors, the
//! accent and status colors, six type sizes, control heights on the 4 px grid, 1 px and 2 px corners. Every panel and
//! control takes its numbers from here, never a literal.
use gpui::{Hsla, Pixels, px, rgb};

/// A color token as GPUI wants it.
pub fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}
/// The same with alpha 0..1.
pub fn ca(hex: u32, a: f32) -> Hsla {
    let mut h: Hsla = rgb(hex).into();
    h.a = a;
    h
}

// Nine greys, darkest first.
pub const LINE: u32 = 0x000000;
pub const WELL: u32 = 0x161617; // meters, the Main lane
pub const LANE: u32 = 0x1c1c1e; // lanes, fields, the page
pub const RAISED: u32 = 0x222224;
pub const SIDE: u32 = 0x262628; // the browser panel
pub const PANEL: u32 = 0x2c2c2e; // toolbar, headers, sheets
pub const SEG: u32 = 0x3a3a3c; // segmented controls, edges, a selected row
pub const CTL: u32 = 0x48484a; // buttons
pub const SEL: u32 = 0x636366; // a chosen segment, a lit toggle

pub const TEXT: u32 = 0xe5e5e7;
pub const TEXT2: u32 = 0xa1a1a6;
pub const TEXT3: u32 = 0x6e6e73;
pub const INK: u32 = LANE; // text on light fills
pub const WHITE: u32 = 0xffffff;

pub const ACCENT: u32 = 0x0a84ff; // selected / on, nothing else
pub const GREEN: u32 = 0x30d158;
pub const YELLOW: u32 = 0xffd60a;
pub const RED: u32 = 0xff453a;
pub const ORANGE: u32 = 0xff9f0a;

/// Presence colors by the relay's color index (CD-48).
pub const PERSON: [u32; 12] = [
    ACCENT, 0xff375f, GREEN, YELLOW, 0xbf5af2, ORANGE, 0x64d2ff, 0x5e5ce6, RED, 0xac8e68, 0x66d4cf, 0xff6482,
];
/// Track colors are `project::PALETTE` (Leo's palette); re-exported so panels need only the kit.
pub use project::PALETTE as TRACK;

// Type: six sizes.
pub const T_MICRO: f32 = 10.0;
pub const T_XS: f32 = 11.0;
pub const T_SM: f32 = 12.0;
pub const T_BASE: f32 = 13.0;
pub const T_TITLE: f32 = 15.0;
pub const T_DISPLAY: f32 = 22.0;

// Heights.
pub const H_CTL_XS: f32 = 18.0;
pub const H_CTL_SM: f32 = 22.0;
pub const H_CTL: f32 = 28.0;
pub const H_CTL_LG: f32 = 32.0;
pub const H_SEG: f32 = 24.0;
pub const H_BAR: f32 = 40.0;
pub const H_RULER: f32 = 56.0;
pub const H_ROW: f32 = H_CTL; // a one-line list row
pub const H_ROW2: f32 = 40.0; // a row with a second line

/// Corners: 1 px for parts 20 px tall and under, 2 px for controls, menus, sheets.
pub const R1: f32 = 1.0;
pub const R2: f32 = 2.0;

pub fn p(v: f32) -> Pixels {
    px(v)
}
