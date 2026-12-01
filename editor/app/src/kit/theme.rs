//! Design tokens, one for one with web/src/theme.css (Leo's design audit 2026-10-28): nine greys, text colors, the
//! accent and status colors, six type sizes, control heights on the 4 px grid, 1 px and 2 px corners, shadows.
//! Every panel and control takes its numbers from here, never a literal: docs/dev/design-system.md has the rules and
//! `node .github/ds-check.mjs` (CI) fails a raw color, size, corner, weight or a value that left theme.css.
use gpui::{App, BoxShadow, Font, Hsla, Pixels, font, point, px, rgb};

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

// tokens.json: begin (made by design/tokens.mjs, don't edit by hand)
// Nine greys, darkest first; every surface is one of them (design audit, Leo 2026-10-28). The timeline (palette.ts)
// and GPUI read the same ones.
pub const LINE: u32 = 0x000000;
pub const WELL: u32 = 0x161617; // meters, the Main lane, folder lanes
pub const LANE: u32 = 0x1c1c1e; // lanes, fields, the page
pub const RAISED: u32 = 0x222224; // beat lines, the selected lane, the markers strip
pub const SIDE: u32 = 0x262628; // the browser panel, take lanes, the ruler
pub const PANEL: u32 = 0x2c2c2e; // toolbar, track headers, sheets, bar lines
pub const SEG: u32 = 0x3a3a3c; // segmented controls, edges, a selected header
pub const CTL: u32 = 0x48484a; // buttons, ticks
pub const SEL: u32 = 0x636366; // a chosen segment, bar ticks
pub const TEXT: u32 = 0xe5e5e7;
pub const TEXT2: u32 = 0xa1a1a6;
pub const TEXT3: u32 = 0x6e6e73;
pub const INK: u32 = LANE; // text on light fills: avatars, pins, mute
pub const WHITE: u32 = 0xffffff;
pub const ACCENT: u32 = 0x0a84ff; // on or selected, nothing else
pub const GREEN: u32 = 0x30d158;
pub const YELLOW: u32 = 0xffd60a;
pub const RED: u32 = 0xff453a;
pub const ORANGE: u32 = 0xff9f0a; // a compressor's squash meter, as in Live
pub const RULER_PLAY: u32 = 0x424244; // the ruler, lighter than the lanes as in Live (Leo 2026-10-28)
pub const RULER_TICK: u32 = 0x8e8e93;
pub const RULER_TEXT: u32 = 0xd1d1d6;
pub const SEL_TIME: u32 = 0xa3d2e5; // selected time and clips, Live's light blue (Leo 2026-10-28)
pub const INSERT: u32 = 0x5cc8ee;
/// Presence colors by the relay's color index (CD-48).
pub const PERSON: [u32; 12] = [
    ACCENT, 0xff375f, GREEN, YELLOW, 0xbf5af2, ORANGE, 0x64d2ff, 0x5e5ce6, RED, 0xac8e68, 0x66d4cf, 0xff6482,
];

// Six sizes (design audit, Leo 2026-10-28), Regular and Medium only.
pub const T_MICRO: f32 = 10.0;
pub const T_XS: f32 = 11.0;
pub const T_SM: f32 = 12.0;
pub const T_BASE: f32 = 13.0;
pub const T_TITLE: f32 = 15.0;
pub const T_DISPLAY: f32 = 22.0;

// On the 4 px grid. Controls h-ctl-xs to h-ctl-lg; a segmented control is h-ctl outside with h-seg items; bars are
// the panel tops; the ruler and the bars level with it; the timeline's rows.
pub const H_CTL_XS: f32 = 18.0;
pub const H_CTL_SM: f32 = 22.0;
pub const H_CTL: f32 = 28.0;
pub const H_CTL_LG: f32 = 32.0;
pub const H_SEG: f32 = 24.0;
pub const H_BAR: f32 = 40.0;
pub const H_TOOLBAR: f32 = 52.0;
pub const H_RULER: f32 = 56.0;
pub const H_TRACK: f32 = 64.0;
pub const H_TAKE: f32 = 32.0;
pub const H_MAIN: f32 = 64.0;
pub const H_PICTURE: f32 = 104.0;
pub const H_REVIEW_MIX: f32 = 144.0;

// 1 px for small parts (20 px tall and under), 2 px for controls, menus, sheets and clips; round only for avatars,
// dots and radios.
pub const R1: f32 = 1.0;
pub const R2: f32 = 2.0;

// A menu or pop-up, a sheet, a chosen segment. GPUI draws the light inset edge as the owner's border.
pub const SHADOW_POP: (f32, f32, f32) = (10.0, 30.0, 0.55); // y, blur, alpha
pub const SHADOW_SHEET: (f32, f32, f32) = (20.0, 60.0, 0.6); // y, blur, alpha
pub const SHADOW_SEG: (f32, f32, f32) = (1.0, 1.0, 0.3); // y, blur, alpha
// tokens.json: end

/// Track colors are `project::PALETTE` (Leo's palette); re-exported so panels need only the kit.
pub use project::PALETTE as TRACK;

// Type: one font, six sizes, two weights (Regular and Medium), the web's line height.
/// The UI font (Leo 2026-12-01, "i like display more"): SF Pro Display at every size on a Mac, as the web's
/// `--font-sans`. Where SF Pro Display isn't installed, the Mac's system font (SF Pro, Text at small sizes); off a Mac,
/// Inter (bundled, fonts/; the web ships the same Inter). `load_fonts` picks it once at start.
pub const FONT_DISPLAY: &str = "SF Pro Display";
#[cfg(target_os = "macos")]
const FONT_FALLBACK: &str = ".SystemUIFont";
#[cfg(not(target_os = "macos"))]
const FONT_FALLBACK: &str = "Inter";
static FONT_FAMILY: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
/// The family every text uses: the root's `font_family(theme::font_family())` and `ui_font()` for painted text.
pub fn font_family() -> &'static str {
    FONT_FAMILY.get().copied().unwrap_or(FONT_FALLBACK)
}
/// Body line height, as theme.css `body { font: 13px/1.35 }` (GPUI's own default is 1.618).
pub const LEADING: f32 = 1.35;
/// The UI font for painted text (canvas, toggles).
pub fn ui_font() -> Font {
    font(font_family())
}
/// Loads the bundled Inter off a Mac and picks the family. kit::init calls it.
pub fn load_fonts(cx: &mut App) {
    #[cfg(not(target_os = "macos"))]
    cx.text_system()
        .add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("../../fonts/Inter-Regular.ttf").as_slice()),
            std::borrow::Cow::Borrowed(include_bytes!("../../fonts/Inter-Medium.otf").as_slice()),
        ])
        .expect("bundled Inter");
    let has_display = cx.text_system().all_font_names().iter().any(|n| n == FONT_DISPLAY);
    let _ = FONT_FAMILY.set(if has_display { FONT_DISPLAY } else { FONT_FALLBACK });
}

pub const H_ROW: f32 = H_CTL; // a one-line list row
pub const H_ROW2: f32 = 40.0; // a row with a second line

// Widths of the window's columns (the web's defaults).
pub const W_BROWSER: f32 = 280.0;
pub const W_SIDE: f32 = 300.0;
pub const W_HEADER: f32 = 260.0; // track headers

// Corners: R1 and R2 above.

/// Lines: edges, icons and drop marks are 1 px (Leo 2026-10-28).
pub const LINE_W: f32 = 1.0;
/// The accent outline round a selected or playing slot, as the web's 1.5 px outline.
pub const RING_W: f32 = 1.5;

/// The corner that makes a dot or an avatar of `d` px round: the only round shapes (with radios).
pub fn round(d: f32) -> Pixels {
    px(d / 2.0)
}

pub fn p(v: f32) -> Pixels {
    px(v)
}

/// Spacing on Tailwind's scale (4 px a step), as the web's p-2, gap-1.5: `sp(2.)` is 8 px. Only the scale's steps
/// pass the check: 0, 0.25, 0.5, 0.75, 1, 1.5, 2, 2.5, 3, 3.5, 4, 5, 6, 8, 10, 12, 16.
pub fn sp(steps: f32) -> Pixels {
    px(steps * 4.0)
}

fn shadow((y, blur, a): (f32, f32, f32)) -> BoxShadow {
    BoxShadow { color: ca(LINE, a), offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(0.), inset: false }
}
/// --shadow-pop: a menu or pop-up (its 1 px light edge is the owner's border).
pub fn shadow_pop() -> Vec<BoxShadow> {
    vec![shadow(SHADOW_POP)]
}
/// --shadow-sheet: a sheet.
pub fn shadow_sheet() -> Vec<BoxShadow> {
    vec![shadow(SHADOW_SHEET)]
}
/// --shadow-seg: a chosen segment.
pub fn shadow_seg() -> Vec<BoxShadow> {
    vec![shadow(SHADOW_SEG)]
}
