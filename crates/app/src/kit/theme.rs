//! Design tokens, one for one with web/src/theme.css (Leo's design audit 2026-10-28): nine greys, text colors, the
//! accent and status colors, six type sizes, control heights on the 4 px grid, 1 px and 2 px corners, shadows.
//! Every panel and control takes its numbers from here, never a literal: docs/dev/design-system.md has the rules and
//! `node .github/ds-check.mjs` (CI) fails a raw color, size, corner, weight or a value that left theme.css.
use gpui::{App, BoxShadow, Font, Hsla, Pixels, font, point, px, rgb};

/// A color token: a solid color (`a` 1), or a soft one: white (or black) at an opacity, laid over whatever the part
/// sits on (hard and soft surfaces, design/tokens.json).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Col {
    pub rgb: u32,
    pub a: f32,
}
impl Col {
    pub const fn solid(rgb: u32) -> Self { Col { rgb, a: 1.0 } }
    pub const fn white(a: f32) -> Self { Col { rgb: 0xffffff, a } }
    pub const fn black(a: f32) -> Self { Col { rgb: 0x000000, a } }
}
/// What `c()` takes: a token, or a plain `0xRRGGBB` (track colors, `project::PALETTE`).
pub trait Tok: Copy {
    fn hsla(self) -> Hsla;
}
impl Tok for u32 {
    fn hsla(self) -> Hsla { rgb(self).into() }
}
impl Tok for Col {
    fn hsla(self) -> Hsla { let mut h: Hsla = rgb(self.rgb).into(); h.a = self.a; h }
}
/// A color token as GPUI wants it.
pub fn c(t: impl Tok) -> Hsla {
    t.hsla()
}
/// The same with alpha 0..1.
pub fn ca(t: impl Tok, a: f32) -> Hsla {
    let mut h = t.hsla();
    h.a = a;
    h
}

// tokens.json: begin (made by design/tokens.mjs, don't edit by hand)
// Hard surfaces are solid: the page, what floats over it (menus, pop-ups, sheets) and the black edges. Everything
// in the flow is soft: white (or black) at an opacity over what it sits on, so a part one level deeper comes out a
// step lighter by itself (Leo 2026-12-01, hard and soft surfaces; four fill steps, 4 8 12 20 %).
pub const EDGE: Col = Col::solid(0x000000); // edges and lines between parts
pub const PAGE: Col = Col::solid(0x1c1c1e); // the page, lanes, fields; text on light fills (avatars, pins, a lit mute)
pub const FLOAT: Col = Col::solid(0x2c2c2e); // menus, pop-ups, sheets: hard surfaces over the flow
pub const WHITE: Col = Col::solid(0xffffff);
pub const SUNK: Col = Col::black(0.2); // meters, the Main lane, folder lanes
pub const FILL_1: Col = Col::white(0.04); // the browser panel, take lanes, the ruler, the selected lane
pub const FILL_2: Col = Col::white(0.08); // toolbar, track headers, a segmented control's track, a selected row, dividers
pub const FILL_3: Col = Col::white(0.12); // buttons
pub const FILL_4: Col = Col::white(0.2); // a chosen segment, a lit toggle
pub const FG: Col = Col::white(0.88);
pub const FG_2: Col = Col::white(0.6); // secondary text
pub const FG_3: Col = Col::white(0.36); // tertiary text, placeholders
pub const SUNK_SOLID: Col = Col::solid(0x161618);
pub const FILL_1_SOLID: Col = Col::solid(0x252527); // the soft fills made solid where they usually sit, for the canvas and parts drawn over content
pub const FILL_2_SOLID: Col = Col::solid(0x2e2e30);
pub const FILL_2_TWICE_SOLID: Col = Col::solid(0x3f3f41); // fill-2 on fill-2: a segment track on a panel, the ruler's play strip
pub const FILL_3_SOLID: Col = Col::solid(0x474749); // a button on a panel
pub const FILL_4_SOLID: Col = Col::solid(0x656567); // a chosen segment on its track
pub const ACCENT: Col = Col::solid(0x0a84ff); // on or selected, nothing else
pub const LEVEL: Col = Col::solid(0x30d158); // meters
pub const FADE_HANDLE: Col = Col::solid(0x8cff5a); // fade handles, Live's lime (Leo 2026-10-28; F5, 2026-12-02)
pub const WARNING: Col = Col::solid(0xffd60a); // problems, and a compressor's squash meter (Leo 2026-12-01: orange dropped)
pub const DANGER: Col = Col::solid(0xff453a); // problems; End, Leave, Delete
pub const RULER_TICK: Col = Col::solid(0x8e8e8f); // the ruler, lighter than the lanes as in Live (Leo 2026-10-28)
pub const RULER_TEXT: Col = Col::solid(0xd3d3d4);
pub const SEL_TIME: Col = Col::solid(0xa3d2e5); // selected time and clips, Live's light blue (Leo 2026-10-28)
pub const INSERT: Col = Col::solid(0x5cc8ee);
// Six sizes (design audit, Leo 2026-10-28), Regular and Medium only.
pub const T_MICRO: f32 = 10.0;
pub const T_XS: f32 = 11.0;
pub const T_SM: f32 = 12.0;
pub const T_BASE: f32 = 13.0;
pub const T_TITLE: f32 = 15.0;
pub const T_DISPLAY: f32 = 22.0;

// On the 4 px grid. Controls h-ctl-xs to h-ctl; a segmented control is h-ctl outside with items 2 px in (24); bars
// are the panel tops; the ruler and the bars level with it; the timeline's rows. Main's row is a track row, a take
// lane is ctl, a list row with a second line is bar (Leo 2026-12-01: same values, one name; sizes used in one place
// live there).
pub const H_CTL_XS: f32 = 18.0;
pub const H_CTL_SM: f32 = 22.0;
pub const H_CTL: f32 = 28.0;
pub const H_BAR: f32 = 40.0;
pub const H_TOOLBAR: f32 = 52.0;
pub const H_RULER: f32 = 56.0;
pub const H_TRACK: f32 = 64.0;

// 1 px for small parts (20 px tall and under), 2 px for controls, menus, sheets and clips; round only for avatars,
// dots and radios.
pub const R1: f32 = 1.0;
pub const R2: f32 = 2.0;

// A menu or pop-up, a sheet with a tight shadow near it under its wide one (two layers, so its edge reads), a
// chosen segment has none: it is lighter (Leo 2026-12-01). GPUI draws the light inset edge as the owner's border.
pub const SHADOW_POP: (f32, f32, f32) = (10.0, 30.0, 0.55); // y, blur, alpha
pub const SHADOW_SHEET: (f32, f32, f32) = (20.0, 60.0, 0.6); // y, blur, alpha
pub const SHADOW_SHEET_NEAR: (f32, f32, f32) = (2.0, 6.0, 0.35); // y, blur, alpha
// tokens.json: end

/// Track colors are `project::PALETTE` (Leo's palette); re-exported so panels need only the kit.
pub use project::PALETTE as TRACK;
/// People's avatars, cursors and pins take the track colors by their color index (Leo 2026-12-01).
pub use project::PALETTE as PERSON;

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
/// Inter's tabular digits (`tnum`): every digit the same width, so a changing number (the counter, dB, pan, BPM)
/// doesn't shake. Shared, so asking for it each frame allocates nothing.
pub fn tnum() -> gpui::FontFeatures {
    static T: std::sync::LazyLock<gpui::FontFeatures> = std::sync::LazyLock::new(|| gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])));
    T.clone()
}
/// The UI font with tabular digits, for painted numbers.
pub fn ui_font_tnum() -> Font {
    let mut f = ui_font();
    f.features = tnum();
    f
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
    BoxShadow { color: ca(EDGE, a), offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(0.), inset: false }
}
/// --shadow-pop: a menu or pop-up (its 1 px light edge is the owner's border).
pub fn shadow_pop() -> Vec<BoxShadow> {
    vec![shadow(SHADOW_POP)]
}
/// --shadow-sheet plus --shadow-sheet-near: a sheet, its wide soft shadow and a tight one at its edge.
pub fn shadow_sheet() -> Vec<BoxShadow> {
    vec![shadow(SHADOW_SHEET_NEAR), shadow(SHADOW_SHEET)]
}
