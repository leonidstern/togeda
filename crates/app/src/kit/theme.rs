//! Design tokens, one for one with web/src/theme.css (Leo's design audit 2026-10-28): nine greys, text colors, the
//! accent and status colors, six type sizes, control heights on the 4 px grid, 1 px and 2 px corners, shadows.
//! Every panel and control takes its numbers from here, never a literal: docs/dev/design-system.md has the rules and
//! `node .github/ds-check.mjs` (CI) fails a raw color, size, corner, weight or a value that left theme.css.
use gpui::{App, BoxShadow, Font, Hsla, Pixels, font, point, px};

/// A color token: a solid color (`a` 1), or a soft one: white (or black) at an opacity, laid over whatever the part
/// sits on (hard and soft surfaces, design/tokens.json). `rgb` is always sRGB; `wide` is a wider Display P3 version
/// (0..1) that only a P3 window shows (meters, problems, fade handles: Leo 2026-12-03, OKLCH and P3 page).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Col {
    pub rgb: u32,
    pub a: f32,
    pub wide: Option<[f32; 3]>,
}
impl Col {
    pub const fn solid(rgb: u32) -> Self { Col { rgb, a: 1.0, wide: None } }
    pub const fn white(a: f32) -> Self { Col { rgb: 0xffffff, a, wide: None } }
    pub const fn black(a: f32) -> Self { Col { rgb: 0x000000, a, wide: None } }
    pub const fn wide(self, p3: [f32; 3]) -> Self { Col { wide: Some(p3), ..self } }
}

/// Whether the windows are color-managed in Display P3 (the Mac app: `p3_window`). Then every color is handed to GPUI
/// as its Display P3 numbers, so it looks as designed (sRGB) and the wide ones go past sRGB. Off for the offscreen
/// shots and on Linux, where GPUI draws sRGB.
static P3: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Opens a window color-managed in Display P3 on a Mac (GPUI's `use_display_p3`: the Metal layer is tagged, so its
/// numbers are no longer sent to the screen unmatched) and turns the P3 colors on. Every window takes it, so they agree.
pub fn p3_window(opts: gpui::WindowOptions) -> gpui::WindowOptions {
    #[cfg(target_os = "macos")]
    {
        P3.store(true, std::sync::atomic::Ordering::Relaxed);
        // The picture's frames too (files, cut lists, .svg/.html pages), else they'd show as sRGB numbers read as P3.
        togeda_video::av::display_p3(true);
        #[cfg(feature = "native")]
        {
            togeda_engine::cut::display_p3(true);
            macshell::mac::CodePage::display_p3(true);
        }
        gpui::WindowOptions { use_display_p3: true, ..opts }
    }
    #[cfg(not(target_os = "macos"))]
    opts
}
/// Whether colors are handed over as Display P3 (`p3_window`).
pub fn p3_on() -> bool { P3.load(std::sync::atomic::Ordering::Relaxed) }

/// sRGB (8 bits a channel) as Display P3 (0..1, the same sRGB curve): the same color in the wider space.
pub fn srgb_to_p3(rgb: u32) -> [f32; 3] {
    // Linear sRGB → linear Display P3, both D65 (design/oklch.mjs has the same matrix).
    const M: [[f32; 3]; 3] = [[0.822_462_1, 0.177_537_9, 0.0], [0.033_194_2, 0.966_805_8, 0.0], [0.017_082_6, 0.072_397_4, 0.910_519_9]];
    let lin = |c: u32| { let c = (c & 255) as f32 / 255.0; if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } };
    let enc = |c: f32| { let c = c.clamp(0.0, 1.0); if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 } };
    let v = [lin(rgb >> 16), lin(rgb >> 8), lin(rgb)];
    M.map(|r| enc(r[0] * v[0] + r[1] * v[1] + r[2] * v[2]))
}
fn to_hsla(rgb: u32, wide: Option<[f32; 3]>, a: f32) -> Hsla {
    if !p3_on() {
        let mut h: Hsla = gpui::rgb(rgb).into();
        h.a = a;
        return h;
    }
    let [r, g, b] = wide.unwrap_or_else(|| srgb_to_p3(rgb));
    gpui::Rgba { r, g, b, a }.into()
}
/// What `c()` takes: a token, or a plain `0xRRGGBB` (track colors, `project::PALETTE`).
pub trait Tok: Copy {
    fn hsla(self) -> Hsla;
}
impl Tok for u32 {
    fn hsla(self) -> Hsla { to_hsla(self, None, 1.0) }
}
impl Tok for Col {
    fn hsla(self) -> Hsla { to_hsla(self.rgb, self.wide, self.a) }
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
// Every color is oklch(L% C H) (Leo 2026-12-03, OKLCH and P3 page): design/oklch.mjs turns it into the sRGB hex the
// web uses and into Display P3 numbers for the Mac app, whose windows are color-managed in Display P3; a color with
// "p3" also has a wider version only P3 screens show (meters, problems, fade handles). Hard surfaces are solid: the
// page, what floats over it (menus, pop-ups, sheets) and the black edges. Everything in the flow is soft: white (or
// black) at an opacity over what it sits on, so a part one level deeper comes out a step lighter by itself (Leo
// 2026-12-01, hard and soft surfaces; four fill steps, 4 8 12 20 %).
pub const EDGE: Col = Col::solid(0x000000); // edges and lines between parts
pub const PAGE: Col = Col::solid(0x1c1c1e); // the page, lanes, fields; text on light fills (avatars, pins, a lit mute)
pub const FLOAT: Col = Col::solid(0x2c2c2e); // menus, pop-ups, sheets: hard surfaces over the flow
pub const WHITE: Col = Col::solid(0xffffff);
pub const WELL: Col = Col::solid(0x09090b); // the near-black well under notes, waveforms and plug-in pictures, the track's color the ink in it (Leo 2026-12-04, roll pick 3)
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
pub const LEVEL: Col = Col::solid(0x30d158).wide([0.2645, 0.8362, 0.2886]); // meters
pub const FADE_HANDLE: Col = Col::solid(0x8cff5a).wide([0.6342, 0.9992, 0.3901]); // fade handles, Live's lime (Leo 2026-10-28; F5, 2026-12-02)
pub const WARNING: Col = Col::solid(0xffd60a); // problems, and a compressor's squash meter (Leo 2026-12-01: orange dropped)
pub const DANGER: Col = Col::solid(0xff453a).wide([0.9707, 0.2519, 0.2008]); // problems; End, Leave, Delete
pub const RULER_TICK: Col = Col::solid(0x8e8e8f); // the ruler, lighter than the lanes as in Live (Leo 2026-10-28)
pub const RULER_TEXT: Col = Col::solid(0xd3d3d4);
pub const SEL_TIME: Col = Col::solid(0xa3d2e5); // selected time and clips, Live's light blue (Leo 2026-10-28)
pub const INSERT: Col = Col::solid(0x5cc8ee);
/// Each color token written in OKLCH, by its name in tokens.json: (name, oklch, wide oklch or "").
pub const OKLCH: &[(&str, &str, &str)] = &[
    ("edge", "oklch(0.00% 0 0.0)", ""),
    ("page", "oklch(22.73% 0.0038 286.1)", ""),
    ("float", "oklch(29.39% 0.0036 286.2)", ""),
    ("white", "oklch(100.00% 0 0.0)", ""),
    ("well", "oklch(14.00% 0.0040 286.0)", ""),
    ("accent", "oklch(62.43% 0.2056 255.5)", ""),
    ("level", "oklch(75.56% 0.2082 147.0)", "oklch(75.56% 0.2700 147.0)"),
    ("fade-handle", "oklch(89.95% 0.2265 137.7)", "oklch(89.95% 0.2500 137.7)"),
    ("warning", "oklch(88.49% 0.1805 94.8)", ""),
    ("danger", "oklch(66.33% 0.2236 28.3)", "oklch(66.33% 0.2600 28.3)"),
    ("sel-time", "oklch(83.70% 0.0557 224.6)", ""),
    ("insert", "oklch(78.43% 0.1122 224.2)", ""),
];
// Six sizes (design audit, Leo 2026-10-28), Regular and Medium only, and nano only for a name inside a drawn
// piano-roll note (Leo 2026-12-03, "i dont see notes").
pub const T_NANO: f32 = 7.0;
pub const T_MICRO: f32 = 10.0;
pub const T_XS: f32 = 11.0;
pub const T_SM: f32 = 12.0;
pub const T_BASE: f32 = 13.0;
pub const T_TITLE: f32 = 15.0;
pub const T_DISPLAY: f32 = 22.0;

// On the 2 px grid. Controls h-ctl-xs to h-ctl, compact as in Live (Leo 2026-12-03, "shrink inputs like live": 20
// px, their words 11 px, small ones 10); a segmented control is h-ctl outside with items 2 px in (16); bars are the
// panel tops; the ruler and the bars level with it; the timeline's rows. Main's row is a track row, a take lane is
// ctl, a list row with a second line is bar (Leo 2026-12-01: same values, one name; sizes used in one place live
// there).
pub const H_CTL_XS: f32 = 14.0;
pub const H_CTL_SM: f32 = 16.0;
pub const H_CTL: f32 = 20.0;
pub const H_BAR: f32 = 40.0;
pub const H_TOOLBAR: f32 = 52.0;
pub const H_RULER: f32 = 36.0;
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
/// The UI font (Leo 2026-12-02, "i like chromium inter best", over SF Pro Display): Inter on every system, bundled
/// (fonts/; the web ships the same Inter). `load_fonts` loads it once at start. Its family is "Togeda Inter" (fonts/
/// tabular-digits.py: its tnum only touches digits and signs), so an Inter installed on the computer never stands in.
pub const FONT_INTER: &str = "Togeda Inter";
const FONT_FALLBACK: &str = FONT_INTER;
static FONT_FAMILY: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
/// The family every text uses: the root's `font_family(theme::font_family())` and `ui_font()` for painted text.
pub fn font_family() -> &'static str {
    FONT_FAMILY.get().copied().unwrap_or(FONT_FALLBACK)
}
/// Body line height, as theme.css `body { font: 13px/1.35 }` (GPUI's own default is 1.618).
pub const LEADING: f32 = 1.35;
/// The UI font for painted text (canvas, toggles), with the app's number features (`features()`).
pub fn ui_font() -> Font {
    let mut f = font(font_family());
    f.features = features();
    f
}
/// The app's OpenType features, on every text (Leo 2026-12-03, "use tabular numbers, do apple tricks for fonts and
/// numbers"): Inter's tabular digits (`tnum`), so every digit is the same width and a changing or stacked number (the
/// counter, dB, pan, BPM, track numbers, counts, times) keeps its place, as Apple's SF does for changing numbers.
/// Inter's own contextual alternates stay on (`calt`: a colon between digits sits at their middle, "1:02"). Shared,
/// so asking for it each frame allocates nothing. Numbers' signs are true minus signs (`editor_core::typo::minus`).
pub fn features() -> gpui::FontFeatures {
    static T: std::sync::LazyLock<gpui::FontFeatures> = std::sync::LazyLock::new(|| gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])));
    T.clone()
}
/// A window's root text: Inter and the app's number features (`features()`). Every window root sets it (the check
/// fails a `font_family(` anywhere else), so a text inherits them wherever it is.
pub trait UiType: gpui::Styled + Sized {
    fn ui_type(self) -> Self {
        self.font_family(font_family()).font_features(features())
    }
}
impl<E: gpui::Styled> UiType for E {}
/// Loads the bundled Inter and picks the family. kit::init calls it.
pub fn load_fonts(cx: &mut App) {
    cx.text_system()
        .add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("../../fonts/Inter-Regular.ttf").as_slice()),
            std::borrow::Cow::Borrowed(include_bytes!("../../fonts/Inter-Medium.otf").as_slice()),
        ])
        .expect("bundled Inter");
    let _ = FONT_FAMILY.set(FONT_INTER);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_srgb_color_becomes_the_same_color_in_display_p3() {
        // design/oklch.mjs's numbers for the meters' green and the page.
        for (rgb, want) in [(0x30d158, [0.4065, 0.8080, 0.4041]), (0x1c1c1e, [0.1098, 0.1098, 0.1169]), (0xffffff, [1.0, 1.0, 1.0])] {
            let got = srgb_to_p3(rgb);
            for k in 0..3 { assert!((got[k] - want[k]).abs() < 0.001, "{rgb:06x}: {got:?} not {want:?}"); }
        }
    }

    #[test]
    fn a_wide_token_is_more_colorful_than_its_srgb_self() {
        for t in [LEVEL, DANGER, FADE_HANDLE] {
            let (w, s) = (t.wide.expect("a wide token"), srgb_to_p3(t.rgb));
            let spread = |v: [f32; 3]| v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min);
            assert!(spread(w) > spread(s) + 0.05, "{:06x}: wide {w:?} vs {s:?}", t.rgb);
        }
    }

    #[test]
    fn colors_stay_srgb_until_a_p3_window_opens() {
        // The offscreen shots and Linux never open one: their pictures are sRGB.
        assert!(!p3_on());
        let h: gpui::Rgba = c(LEVEL).into();
        assert!((h.g - 0xd1 as f32 / 255.0).abs() < 0.002);
    }
}
