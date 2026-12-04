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
    /// Which token this is (1-based, tokens.json's order), so the theme in use can stand in for it; 0 for a color
    /// that no theme changes.
    pub id: u8,
}
impl Col {
    pub const fn solid(rgb: u32) -> Self { Col { rgb, a: 1.0, wide: None, id: 0 } }
    pub const fn white(a: f32) -> Self { Col { rgb: 0xffffff, a, wide: None, id: 0 } }
    pub const fn black(a: f32) -> Self { Col { rgb: 0x000000, a, wide: None, id: 0 } }
    pub const fn wide(self, p3: [f32; 3]) -> Self { Col { wide: Some(p3), ..self } }
    pub const fn at(self, id: u8) -> Self { Col { id, ..self } }
    /// This color at alpha `a` (a tint token: the accent's wash, a scrim).
    pub const fn alpha(self, a: f32) -> Self { Col { a, ..self } }
    /// This token as the theme in use has it (`set_theme`).
    pub fn now(self) -> Col {
        let t = THEME.load(std::sync::atomic::Ordering::Relaxed);
        if self.id == 0 || t == 0 { return self; }
        THEMES[t].cols.get(self.id as usize - 1).map_or(self, |c| Col { id: self.id, ..*c })
    }
}

/// A theme (design/tokens.json `themes`): every color token in the same order as the consts, and the kept track
/// colors it moves (from, to). The first theme is the consts themselves (`cols` empty).
pub struct Theme {
    pub key: &'static str,
    pub name: &'static str,
    pub light: bool,
    pub cols: &'static [Col],
    pub tracks: &'static [(u32, u32)],
    /// How far a waveform's ink goes from its track color toward the edge (design/tokens.json `track-use`).
    pub ink: f32,
    /// How far a selected clip's color goes toward white.
    pub picked: f32,
}

/// A named text style (design/tokens.json `text-style`): a type size, Medium or Regular, a line height in px. Applied
/// with `kit::TextStyled::text_style`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub medium: bool,
    pub lead: f32,
}

/// Icon sizes as `icon::glyph` takes them (design/tokens.json `part` icon, icon-lg).
pub const ICON: u8 = P_ICON as u8;
pub const ICON_LG: u8 = P_ICON_LG as u8;

/// Sets a named text style: its size, weight and line height (design/tokens.json `text-style`).
pub trait TextStyled: gpui::Styled + Sized {
    fn text_style(self, t: TextStyle) -> Self {
        self.text_size(px(t.size)).line_height(px(t.lead)).font_weight(if t.medium { gpui::FontWeight::MEDIUM } else { gpui::FontWeight::NORMAL })
    }
}
impl<T: gpui::Styled> TextStyled for T {}

/// The theme in use's waveform ink amount (`track-use` ink).
pub fn track_ink() -> f32 { theme().ink }
/// The theme in use's selected-clip step toward white (`track-use` picked).
pub fn track_picked() -> f32 { theme().picked }
/// The theme in use, an index into THEMES.
static THEME: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Uses the theme named `key` (unknown keys: the first). The next frame draws in it.
pub fn set_theme(key: &str) {
    let i = THEMES.iter().position(|t| t.key == key).unwrap_or(0);
    THEME.store(i, std::sync::atomic::Ordering::Relaxed);
}
/// The theme in use.
pub fn theme() -> &'static Theme { &THEMES[THEME.load(std::sync::atomic::Ordering::Relaxed)] }
/// The theme this Mac keeps (`TOGEDA_THEME` first, then prefs `theme`), put in use; the app calls it at start.
pub fn load_theme() {
    let key = std::env::var("TOGEDA_THEME").ok().or_else(|| editor_core::prefs::get("theme").and_then(|v| v.as_str().map(str::to_string)));
    set_theme(key.as_deref().unwrap_or(""));
}
/// Picks a theme for this Mac and uses it.
pub fn save_theme(key: &str) {
    set_theme(key);
    editor_core::prefs::set("theme", key.into());
}
/// A track color (`project::PALETTE`) as the theme in use draws it.
pub fn track_now(rgb: u32) -> u32 {
    theme().tracks.iter().find(|t| t.0 == rgb).map_or(rgb, |t| t.1)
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
    fn hsla(self) -> Hsla { to_hsla(track_now(self), None, 1.0) }
}
impl Tok for Col {
    fn hsla(self) -> Hsla { let c = self.now(); to_hsla(c.rgb, c.wide, c.a) }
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
pub const EDGE: Col = Col::solid(0x000000).at(1); // edges and lines between parts
pub const PAGE: Col = Col::solid(0x1c1c1e).at(2); // the page, lanes, fields; text on light fills (avatars, pins, a lit mute)
pub const FLOAT: Col = Col::solid(0x2c2c2e).at(3); // menus, pop-ups, sheets: hard surfaces over the flow
pub const WHITE: Col = Col::solid(0xffffff).at(4);
pub const LABEL: Col = Col::solid(0x1c1c1e).at(5); // words on light fills: track colors, avatars, pins, a lit mute (the page's dark in every theme)
pub const ON_ACCENT: Col = Col::solid(0xffffff).at(6); // words on the accent
pub const WELL: Col = Col::solid(0x111113).at(7); // the well under waveforms, plug-in pictures and the open clip's name bar: one step (5 % L) below the page in every theme, the track's color the ink in it (Leo 2026-12-04, line system L6; was near-black, roll pick 3)
pub const SUNK: Col = Col::black(0.2).at(8); // meters, the Main lane, folder lanes
pub const FILL_1: Col = Col::white(0.04).at(9); // the browser panel, take lanes, the ruler, the selected lane
pub const FILL_2: Col = Col::white(0.08).at(10); // toolbar, track headers, a segmented control's track, a selected row, dividers
pub const FILL_3: Col = Col::white(0.12).at(11); // buttons
pub const FILL_4: Col = Col::white(0.2).at(12); // a chosen segment, a lit toggle
pub const FG: Col = Col::white(0.88).at(13);
pub const FG_2: Col = Col::white(0.6).at(14); // secondary text
pub const FG_3: Col = Col::white(0.36).at(15); // tertiary text, placeholders
pub const SUNK_SOLID: Col = Col::solid(0x161618).at(16);
pub const FILL_1_SOLID: Col = Col::solid(0x252527).at(17); // the soft fills made solid where they usually sit, for the canvas and parts drawn over content
pub const FILL_2_SOLID: Col = Col::solid(0x2e2e30).at(18);
pub const FILL_2_TWICE_SOLID: Col = Col::solid(0x3f3f41).at(19); // fill-2 on fill-2: a segment track on a panel, the ruler's play strip
pub const FILL_3_SOLID: Col = Col::solid(0x474749).at(20); // a button on a panel
pub const FILL_4_SOLID: Col = Col::solid(0x656567).at(21); // a chosen segment on its track
pub const ACCENT: Col = Col::solid(0x0a84ff).at(22); // on or selected, nothing else
pub const LEVEL: Col = Col::solid(0x30d158).wide([0.2645, 0.8362, 0.2886]).at(23); // meters
pub const FADE_HANDLE: Col = Col::solid(0x8cff5a).wide([0.6342, 0.9992, 0.3901]).at(24); // fade handles, Live's lime (Leo 2026-10-28; F5, 2026-12-02)
pub const WARNING: Col = Col::solid(0xffd60a).at(25); // problems, and a compressor's squash meter (Leo 2026-12-01: orange dropped)
pub const DANGER: Col = Col::solid(0xff453a).wide([0.9707, 0.2519, 0.2008]).at(26); // problems; End, Leave, Delete
pub const RULER_TICK: Col = Col::solid(0x8e8e8f).at(27); // the ruler, lighter than the lanes as in Live (Leo 2026-10-28)
pub const RULER_TEXT: Col = Col::solid(0xd3d3d4).at(28);
pub const SEL_TIME: Col = Col::solid(0xa3d2e5).at(29); // selected time and clips, Live's light blue (Leo 2026-10-28)
pub const INSERT: Col = Col::solid(0x5cc8ee).at(30);
pub const LINE_EDGE: Col = EDGE; // a line between regions: the toolbar's foot, the browser's edge, the Detail View's top (Leo 2026-12-04, line system L1)
pub const LINE_DARK: Col = Col::black(0.45).at(32); // a debossed line's dark half, and a line down
pub const LINE_LIGHT: Col = Col::white(0.06).at(33); // a debossed line's light half (lines across only)
pub const LINE_GRID: Col = Col::black(0.08).at(34); // beat and row lines in the timeline and the roll
pub const LINE_GRID_BAR: Col = Col::black(0.3).at(35); // bar lines in the timeline and the roll
pub const LINE_OUTLINE: Col = Col::white(0.12).at(36); // the rare control that needs an edge (a field on a well)
pub const LINE_GRID_WELL: Col = Col::white(0.06).at(37); // beat lines inside a well (the Clip View's waveform)
pub const HOVER: Col = Col::white(0.06).at(38); // a control or row under the pointer (S1 state roles, Leo 2026-12-04)
pub const PRESSED: Col = Col::white(0.12).at(39); // a control being pressed
pub const ROW_HOVER: Col = Col::white(0.04).at(40); // a list row under the pointer
pub const PUSH_HOVER: Col = Col::white(0.08).at(41); // a Push button's face under the pointer
pub const PUSH_PRESSED: Col = Col::white(0.16).at(42); // a Push button's face being pressed
pub const ZEBRA: Col = Col::white(0.03).at(43); // every other bar of the timeline and the roll (Bitwig)
pub const ACCENT_WASH: Col = Col::solid(0x0a84ff).alpha(0.15).at(44); // a selected row or cell's background (S3 accent washes)
pub const ACCENT_MAP: Col = Col::solid(0x0a84ff).alpha(0.25).at(45); // something that can be picked or mapped (MIDI Map Mode, a look's free cell)
pub const ACCENT_PICK: Col = Col::solid(0x0a84ff).alpha(0.35).at(46); // the picked one among them, a selected key or chip
pub const ACCENT_STRONG: Col = Col::solid(0x0a84ff).alpha(0.55).at(47); // picked and held
pub const WARNING_WASH: Col = Col::solid(0xffd60a).alpha(0.2).at(48); // behind a warning's words
pub const WARNING_MARK: Col = Col::solid(0xffd60a).alpha(0.35).at(49); // a warning's mark over the timeline (dropped frames)
pub const SEL_WASH: Col = Col::solid(0xa3d2e5).alpha(0.22).at(50); // selected time over an automation lane
pub const SEL_EDGE: Col = Col::solid(0xa3d2e5).alpha(0.5).at(51); // its edge
pub const VEIL: Col = Col::solid(0x1c1c1e).alpha(0.6).at(52); // over a muted clip or an inactive header (track color uses, S8)
pub const SCRIM: Col = Col::black(0.45).at(53); // behind a sheet (S4 scrims)
pub const SHADE: Col = Col::black(0.4).at(54); // outside what is seen or looped (the overview, the roll's loop)
pub const ON_PICTURE: Col = Col::black(0.7).at(55); // a box under words over the picture
pub const HALO: Col = Col::black(0.5).at(56); // under a mark or curve so it reads on any clip
pub const METER: Col = LEVEL; // a level meter's bar (S13 meter zones)
pub const METER_CLIP: Col = DANGER; // a level meter above 0 dB
/// How many color tokens there are (each theme's `cols`).
pub const COLOR_TOKENS: usize = 58;
/// Themes (Leo 2026-12-04, "just build a theme thing"; A1 + A3 of the themes page): a theme is a few seeds, and
/// design/tokens.mjs derives every color token and the kept track colors from them in OKLCH. The first is the
/// tokens above, unchanged. A setting of this Mac (prefs `theme`, Togeda Settings › General; `TOGEDA_THEME` first);
/// the web pages keep the first. `fg` is text at three strengths; `steps` scales the soft fills; `track` moves the
/// kept colors' lightness and chroma (hue kept).
pub const THEMES: &[Theme] = &[
    Theme { key: "graphite", name: "Graphite", light: false, cols: &[], tracks: &[], ink: 0.75, picked: 0.25 },
    Theme { key: "deep", name: "Deep", light: false, cols: &[
        Col::solid(0x000000),
        Col::solid(0x0d0d0e),
        Col::solid(0x1e1e1f),
        Col::solid(0xffffff),
        Col::solid(0x0b0b0c),
        Col::solid(0xffffff),
        Col::solid(0x040405),
        Col::black(0.2),
        Col::white(0.046),
        Col::white(0.092),
        Col::white(0.138),
        Col::white(0.23),
        Col::white(0.86),
        Col::white(0.58),
        Col::white(0.34),
        Col::solid(0x0a0a0b),
        Col::solid(0x181819),
        Col::solid(0x232324),
        Col::solid(0x373738),
        Col::solid(0x424242),
        Col::solid(0x656566),
        Col::solid(0x0a84ff),
        Col::solid(0x30d158).wide([0.2645, 0.8362, 0.2886]),
        Col::solid(0x8cff5a).wide([0.6342, 0.9992, 0.3901]),
        Col::solid(0xffd60a),
        Col::solid(0xff453a).wide([0.9707, 0.2519, 0.2008]),
        Col::solid(0x878787),
        Col::solid(0xd1d1d1),
        Col::solid(0x8ec0d4),
        Col::solid(0x5cc8ee),
        Col::solid(0x000000),
        Col::black(0.45),
        Col::white(0.06),
        Col::black(0.08),
        Col::black(0.3),
        Col::white(0.12),
        Col::white(0.06),
        Col::white(0.069),
        Col::white(0.138),
        Col::white(0.046),
        Col::white(0.092),
        Col::white(0.184),
        Col::white(0.034),
        Col::solid(0x0a84ff).alpha(0.15),
        Col::solid(0x0a84ff).alpha(0.25),
        Col::solid(0x0a84ff).alpha(0.35),
        Col::solid(0x0a84ff).alpha(0.55),
        Col::solid(0xffd60a).alpha(0.2),
        Col::solid(0xffd60a).alpha(0.35),
        Col::solid(0x8ec0d4).alpha(0.22),
        Col::solid(0x8ec0d4).alpha(0.5),
        Col::solid(0x0d0d0e).alpha(0.6),
        Col::black(0.45),
        Col::black(0.4),
        Col::black(0.7),
        Col::black(0.5),
        Col::solid(0x30d158),
        Col::solid(0xff453a),
    ], tracks: &[(0xd9a066, 0xc28f5b), (0xc97b63, 0xb16b56), (0xc8b04a, 0xb39d41), (0x9fbe7a, 0x8eaa6d), (0x7ab8aa, 0x6ca497), (0x7fafd0, 0x719cba), (0xaa9cd4, 0x978bbd), (0xd49bc0, 0xbe8aac), (0xe4c493, 0xceb185), (0xb3b3b3, 0xa0a0a0)], ink: 0.75, picked: 0.25 },
    Theme { key: "mid-grey", name: "Mid Grey", light: false, cols: &[
        Col::solid(0x191a1b),
        Col::solid(0x3c3d3f),
        Col::solid(0x4b4d4f),
        Col::solid(0xffffff),
        Col::solid(0x191b1c),
        Col::solid(0xffffff),
        Col::solid(0x2f3032),
        Col::black(0.2),
        Col::white(0.04),
        Col::white(0.08),
        Col::white(0.12),
        Col::white(0.2),
        Col::white(0.92),
        Col::white(0.66),
        Col::white(0.42),
        Col::solid(0x303132),
        Col::solid(0x444547),
        Col::solid(0x4c4d4e),
        Col::solid(0x5a5b5c),
        Col::solid(0x616264),
        Col::solid(0x7b7c7d),
        Col::solid(0x1d84f5),
        Col::solid(0x30d158).wide([0.2645, 0.8362, 0.2886]),
        Col::solid(0x8cff5a).wide([0.6342, 0.9992, 0.3901]),
        Col::solid(0xffd60a),
        Col::solid(0xff453a).wide([0.9707, 0.2519, 0.2008]),
        Col::solid(0x9e9e9f),
        Col::solid(0xdadada),
        Col::solid(0xafd9ea),
        Col::solid(0x5cc8ee),
        Col::solid(0x191a1b),
        Col::black(0.45),
        Col::white(0.06),
        Col::black(0.08),
        Col::black(0.3),
        Col::white(0.12),
        Col::white(0.06),
        Col::white(0.06),
        Col::white(0.12),
        Col::white(0.04),
        Col::white(0.08),
        Col::white(0.16),
        Col::white(0.03),
        Col::solid(0x1d84f5).alpha(0.15),
        Col::solid(0x1d84f5).alpha(0.25),
        Col::solid(0x1d84f5).alpha(0.35),
        Col::solid(0x1d84f5).alpha(0.55),
        Col::solid(0xffd60a).alpha(0.2),
        Col::solid(0xffd60a).alpha(0.35),
        Col::solid(0xafd9ea).alpha(0.22),
        Col::solid(0xafd9ea).alpha(0.5),
        Col::solid(0x3c3d3f).alpha(0.6),
        Col::black(0.45),
        Col::black(0.4),
        Col::black(0.7),
        Col::black(0.5),
        Col::solid(0x30d158),
        Col::solid(0xff453a),
    ], tracks: &[(0xd9a066, 0xe3a96f), (0xc97b63, 0xd3846c), (0xc8b04a, 0xd2ba54), (0x9fbe7a, 0xa8c883), (0x7ab8aa, 0x83c2b3), (0x7fafd0, 0x88b8da), (0xaa9cd4, 0xb3a5de), (0xd49bc0, 0xdea4ca), (0xe4c493, 0xeece9c), (0xb3b3b3, 0xbdbdbd)], ink: 0.75, picked: 0.25 },
    Theme { key: "daylight", name: "Daylight", light: true, cols: &[
        Col::solid(0x96989b),
        Col::solid(0xe9ebee),
        Col::solid(0xf8fafd),
        Col::solid(0x0c0d0f),
        Col::solid(0x151618),
        Col::solid(0xffffff),
        Col::solid(0xf5f7f9),
        Col::black(0.054),
        Col::black(0.036),
        Col::black(0.072),
        Col::black(0.108),
        Col::black(0.18),
        Col::black(0.86),
        Col::black(0.56),
        Col::black(0.38),
        Col::solid(0xdcdee1),
        Col::solid(0xe1e3e5),
        Col::solid(0xd8dadd),
        Col::solid(0xc9cacd),
        Col::solid(0xc1c3c5),
        Col::solid(0xa5a6a8),
        Col::solid(0x0475e1),
        Col::solid(0x01a93d),
        Col::solid(0x4dac00),
        Col::solid(0xdea80b),
        Col::solid(0xe62d26),
        Col::solid(0x757677),
        Col::solid(0x2d2d2e),
        Col::solid(0x8cc8e0),
        Col::solid(0x0993c1),
        Col::solid(0x96989b),
        Col::black(0.14),
        Col::white(0.7),
        Col::black(0.05),
        Col::black(0.14),
        Col::black(0.14),
        Col::black(0.06),
        Col::black(0.054),
        Col::black(0.108),
        Col::black(0.036),
        Col::black(0.072),
        Col::black(0.144),
        Col::black(0.027),
        Col::solid(0x0475e1).alpha(0.15),
        Col::solid(0x0475e1).alpha(0.25),
        Col::solid(0x0475e1).alpha(0.35),
        Col::solid(0x0475e1).alpha(0.55),
        Col::solid(0xdea80b).alpha(0.2),
        Col::solid(0xdea80b).alpha(0.35),
        Col::solid(0x8cc8e0).alpha(0.22),
        Col::solid(0x8cc8e0).alpha(0.5),
        Col::solid(0xe9ebee).alpha(0.6),
        Col::black(0.3),
        Col::black(0.12),
        Col::black(0.7),
        Col::white(0.7),
        Col::solid(0x01a93d),
        Col::solid(0xe62d26),
    ], tracks: &[(0xd9a066, 0xe2a568), (0xc97b63, 0xd28066), (0xc8b04a, 0xd0b649), (0x9fbe7a, 0xa4c57d), (0x7ab8aa, 0x7dbfb0), (0x7fafd0, 0x83b6d8), (0xaa9cd4, 0xb1a2dd), (0xd49bc0, 0xdca0c7), (0xe4c493, 0xecca96), (0xb3b3b3, 0xb9b9b9)], ink: 0.75, picked: 0.25 },
    Theme { key: "ink-blue", name: "Ink Blue", light: false, cols: &[
        Col::solid(0x000000),
        Col::solid(0x111922),
        Col::solid(0x222a34),
        Col::solid(0xffffff),
        Col::solid(0x0e141d),
        Col::solid(0xffffff),
        Col::solid(0x070e17),
        Col::black(0.2),
        Col::white(0.04),
        Col::white(0.08),
        Col::white(0.12),
        Col::white(0.2),
        Col::white(0.88),
        Col::white(0.6),
        Col::white(0.36),
        Col::solid(0x0e141b),
        Col::solid(0x1b222b),
        Col::solid(0x242b34),
        Col::solid(0x363c44),
        Col::solid(0x3e454c),
        Col::solid(0x5e6369),
        Col::solid(0x0bade3),
        Col::solid(0x30d158).wide([0.2645, 0.8362, 0.2886]),
        Col::solid(0x8cff5a).wide([0.6342, 0.9992, 0.3901]),
        Col::solid(0xffd60a),
        Col::solid(0xff453a).wide([0.9707, 0.2519, 0.2008]),
        Col::solid(0x888c91),
        Col::solid(0xd1d3d5),
        Col::solid(0x99cedf),
        Col::solid(0x5cc8ee),
        Col::solid(0x000000),
        Col::black(0.45),
        Col::white(0.06),
        Col::black(0.08),
        Col::black(0.3),
        Col::white(0.12),
        Col::white(0.06),
        Col::white(0.06),
        Col::white(0.12),
        Col::white(0.04),
        Col::white(0.08),
        Col::white(0.16),
        Col::white(0.03),
        Col::solid(0x0bade3).alpha(0.15),
        Col::solid(0x0bade3).alpha(0.25),
        Col::solid(0x0bade3).alpha(0.35),
        Col::solid(0x0bade3).alpha(0.55),
        Col::solid(0xffd60a).alpha(0.2),
        Col::solid(0xffd60a).alpha(0.35),
        Col::solid(0x99cedf).alpha(0.22),
        Col::solid(0x99cedf).alpha(0.5),
        Col::solid(0x111922).alpha(0.6),
        Col::black(0.45),
        Col::black(0.4),
        Col::black(0.7),
        Col::black(0.5),
        Col::solid(0x30d158),
        Col::solid(0xff453a),
    ], tracks: &[(0xd9a066, 0xd7a16a), (0xc97b63, 0xc77c66), (0xc8b04a, 0xc7b051), (0x9fbe7a, 0xa0bd7d), (0x7ab8aa, 0x7db7aa), (0x7fafd0, 0x81afce), (0xaa9cd4, 0xaa9dd2), (0xd49bc0, 0xd29cbf), (0xe4c493, 0xe3c496), (0xb3b3b3, 0xb3b3b3)], ink: 0.75, picked: 0.25 },
    Theme { key: "high-contrast", name: "High Contrast", light: false, cols: &[
        Col::solid(0x000000),
        Col::solid(0x020202),
        Col::solid(0x121212),
        Col::solid(0xffffff),
        Col::solid(0x010101),
        Col::solid(0xffffff),
        Col::solid(0x000000),
        Col::black(0.2),
        Col::white(0.076),
        Col::white(0.152),
        Col::white(0.228),
        Col::white(0.38),
        Col::white(1.0),
        Col::white(0.82),
        Col::white(0.6),
        Col::solid(0x020202),
        Col::solid(0x151515),
        Col::solid(0x282828),
        Col::solid(0x494949),
        Col::solid(0x595959),
        Col::solid(0x8e8e8e),
        Col::solid(0x53a0ff),
        Col::solid(0x30d158).wide([0.2645, 0.8362, 0.2886]),
        Col::solid(0x8cff5a).wide([0.6342, 0.9992, 0.3901]),
        Col::solid(0xffd60a),
        Col::solid(0xff453a).wide([0.9707, 0.2519, 0.2008]),
        Col::solid(0x858585),
        Col::solid(0xd0d0d0),
        Col::solid(0xafe8ff),
        Col::solid(0x5cc8ee),
        Col::solid(0x000000),
        Col::black(0.45),
        Col::white(0.06),
        Col::black(0.08),
        Col::black(0.3),
        Col::white(0.12),
        Col::white(0.06),
        Col::white(0.114),
        Col::white(0.228),
        Col::white(0.076),
        Col::white(0.152),
        Col::white(0.304),
        Col::white(0.057),
        Col::solid(0x53a0ff).alpha(0.15),
        Col::solid(0x53a0ff).alpha(0.25),
        Col::solid(0x53a0ff).alpha(0.35),
        Col::solid(0x53a0ff).alpha(0.55),
        Col::solid(0xffd60a).alpha(0.2),
        Col::solid(0xffd60a).alpha(0.35),
        Col::solid(0xafe8ff).alpha(0.22),
        Col::solid(0xafe8ff).alpha(0.5),
        Col::solid(0x020202).alpha(0.6),
        Col::black(0.45),
        Col::black(0.4),
        Col::black(0.7),
        Col::black(0.5),
        Col::solid(0x30d158),
        Col::solid(0xff453a),
    ], tracks: &[(0xd9a066, 0xfab772), (0xc97b63, 0xeb8f73), (0xc8b04a, 0xe6c94e), (0x9fbe7a, 0xb5da89), (0x7ab8aa, 0x8ad4c3), (0x7fafd0, 0x91c9f0), (0xaa9cd4, 0xc4b3f5), (0xd49bc0, 0xf4b1dc), (0xe4c493, 0xffdeab), (0xb3b3b3, 0xcdcdcd)], ink: 0.75, picked: 0.25 },
    Theme { key: "night", name: "Night Session", light: false, cols: &[
        Col::solid(0x000000),
        Col::solid(0x070708),
        Col::solid(0x141415),
        Col::solid(0xffffff),
        Col::solid(0x010101),
        Col::solid(0xffffff),
        Col::solid(0x020202),
        Col::black(0.2),
        Col::white(0.036),
        Col::white(0.072),
        Col::white(0.108),
        Col::white(0.18),
        Col::white(0.72),
        Col::white(0.48),
        Col::white(0.3),
        Col::solid(0x060606),
        Col::solid(0x101011),
        Col::solid(0x19191a),
        Col::solid(0x29292a),
        Col::solid(0x323233),
        Col::solid(0x505051),
        Col::solid(0x2171cc),
        Col::solid(0x30d158).wide([0.2645, 0.8362, 0.2886]),
        Col::solid(0x8cff5a).wide([0.6342, 0.9992, 0.3901]),
        Col::solid(0xffd60a),
        Col::solid(0xff453a).wide([0.9707, 0.2519, 0.2008]),
        Col::solid(0x838383),
        Col::solid(0xcfcfcf),
        Col::solid(0x658d9d),
        Col::solid(0x5cc8ee),
        Col::solid(0x000000),
        Col::black(0.45),
        Col::white(0.06),
        Col::black(0.08),
        Col::black(0.3),
        Col::white(0.12),
        Col::white(0.06),
        Col::white(0.054),
        Col::white(0.108),
        Col::white(0.036),
        Col::white(0.072),
        Col::white(0.144),
        Col::white(0.027),
        Col::solid(0x2171cc).alpha(0.15),
        Col::solid(0x2171cc).alpha(0.25),
        Col::solid(0x2171cc).alpha(0.35),
        Col::solid(0x2171cc).alpha(0.55),
        Col::solid(0xffd60a).alpha(0.2),
        Col::solid(0xffd60a).alpha(0.35),
        Col::solid(0x658d9d).alpha(0.22),
        Col::solid(0x658d9d).alpha(0.5),
        Col::solid(0x070708).alpha(0.6),
        Col::black(0.45),
        Col::black(0.4),
        Col::black(0.7),
        Col::black(0.5),
        Col::solid(0x30d158),
        Col::solid(0xff453a),
    ], tracks: &[(0xd9a066, 0xb9926c), (0xc97b63, 0xa77161), (0xc8b04a, 0xae9e5d), (0x9fbe7a, 0x92a87a), (0x7ab8aa, 0x78a197), (0x7fafd0, 0x7a9bb1), (0xaa9cd4, 0x968db3), (0xd49bc0, 0xb68fa8), (0xe4c493, 0xc9b392), (0xb3b3b3, 0xa0a0a0)], ink: 0.75, picked: 0.25 },
    Theme { key: "mint", name: "Graphite Mint", light: false, cols: &[
        Col::solid(0x000000),
        Col::solid(0x1c1c1e),
        Col::solid(0x2c2c2e),
        Col::solid(0xffffff),
        Col::solid(0x1c1c1e),
        Col::solid(0x081511),
        Col::solid(0x111113),
        Col::black(0.2),
        Col::white(0.04),
        Col::white(0.08),
        Col::white(0.12),
        Col::white(0.2),
        Col::white(0.88),
        Col::white(0.6),
        Col::white(0.36),
        Col::solid(0x161618),
        Col::solid(0x252527),
        Col::solid(0x2e2e30),
        Col::solid(0x3f3f41),
        Col::solid(0x474749),
        Col::solid(0x656567),
        Col::solid(0x28d4b2),
        Col::solid(0x30d158).wide([0.2645, 0.8362, 0.2886]),
        Col::solid(0x8cff5a).wide([0.6342, 0.9992, 0.3901]),
        Col::solid(0xffd60a),
        Col::solid(0xff453a).wide([0.9707, 0.2519, 0.2008]),
        Col::solid(0x8e8e8f),
        Col::solid(0xd3d3d4),
        Col::solid(0xa2d8c8),
        Col::solid(0x5cc8ee),
        Col::solid(0x000000),
        Col::black(0.45),
        Col::white(0.06),
        Col::black(0.08),
        Col::black(0.3),
        Col::white(0.12),
        Col::white(0.06),
        Col::white(0.06),
        Col::white(0.12),
        Col::white(0.04),
        Col::white(0.08),
        Col::white(0.16),
        Col::white(0.03),
        Col::solid(0x28d4b2).alpha(0.15),
        Col::solid(0x28d4b2).alpha(0.25),
        Col::solid(0x28d4b2).alpha(0.35),
        Col::solid(0x28d4b2).alpha(0.55),
        Col::solid(0xffd60a).alpha(0.2),
        Col::solid(0xffd60a).alpha(0.35),
        Col::solid(0xa2d8c8).alpha(0.22),
        Col::solid(0xa2d8c8).alpha(0.5),
        Col::solid(0x1c1c1e).alpha(0.6),
        Col::black(0.45),
        Col::black(0.4),
        Col::black(0.7),
        Col::black(0.5),
        Col::solid(0x30d158),
        Col::solid(0xff453a),
    ], tracks: &[(0xd9a066, 0xd9a066), (0xc97b63, 0xc97b63), (0xc8b04a, 0xc8b04a), (0x9fbe7a, 0x9fbe7a), (0x7ab8aa, 0x7ab8aa), (0x7fafd0, 0x7fafd0), (0xaa9cd4, 0xaa9cd4), (0xd49bc0, 0xd49bc0), (0xe4c493, 0xe4c493), (0xb3b3b3, 0xb3b3b3)], ink: 0.75, picked: 0.25 },
];
/// Each color token written in OKLCH, by its name in tokens.json: (name, oklch, wide oklch or "").
pub const OKLCH: &[(&str, &str, &str)] = &[
    ("edge", "oklch(0.00% 0 0.0)", ""),
    ("page", "oklch(22.73% 0.0038 286.1)", ""),
    ("float", "oklch(29.39% 0.0036 286.2)", ""),
    ("white", "oklch(100.00% 0 0.0)", ""),
    ("label", "oklch(22.73% 0.0038 286.1)", ""),
    ("on-accent", "oklch(100.00% 0 0.0)", ""),
    ("well", "oklch(17.73% 0.0040 286.0)", ""),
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

// How strong a dimmed whole is (S1 state roles, Leo 2026-12-04): disabled controls, a bypassed or stopped part,
// quiet words, a picture under the pointer. GPUI: theme::O_*.
pub const O_DISABLED: f32 = 0.4;
pub const O_DIM: f32 = 0.55;
pub const O_QUIET: f32 = 0.7;
pub const O_HOVER: f32 = 0.9;

// Named text styles (S5, Leo 2026-12-04): size from the type scale, weight, line height in px. GPUI: theme::TS_*
// with `.text_style()` (kit::TextStyled); screens never set their own leading or weight.
pub const TS_NAME: TextStyle = TextStyle { size: T_XS, medium: true, lead: 13.0 };
pub const TS_LABEL: TextStyle = TextStyle { size: T_XS, medium: false, lead: 13.0 };
pub const TS_VALUE: TextStyle = TextStyle { size: T_XS, medium: false, lead: 13.0 };
pub const TS_CAPTION: TextStyle = TextStyle { size: T_MICRO, medium: false, lead: 13.0 };
pub const TS_BODY: TextStyle = TextStyle { size: T_SM, medium: false, lead: 16.0 };
pub const TS_TITLE: TextStyle = TextStyle { size: T_TITLE, medium: true, lead: 20.0 };
pub const TS_DISPLAY: TextStyle = TextStyle { size: T_DISPLAY, medium: true, lead: 28.0 };

// Spacing by purpose (S6, Leo 2026-12-04), px on the 2 px grid. GPUI: theme::SPACE_*.
pub const SPACE_INLINE: f32 = 2.0;
pub const SPACE_TIGHT: f32 = 4.0;
pub const SPACE_GAP: f32 = 8.0;
pub const SPACE_GROUP: f32 = 12.0;
pub const SPACE_SECTION: f32 = 16.0;
pub const SPACE_ROW_Y: f32 = 2.0;
pub const SPACE_PAD_X: f32 = 8.0;
pub const SPACE_PAD_PANEL: f32 = 10.0;

// One control's own sizes (S7, S9, S12, Leo 2026-12-04), px. GPUI: theme::P_*.
pub const P_KNOB_SM: f32 = 22.0;
pub const P_KNOB: f32 = 26.0;
pub const P_KNOB_LG: f32 = 32.0;
pub const P_KNOB_BOX: f32 = 28.0;
pub const P_KNOB_CELL: f32 = 52.0;
pub const P_KNOB_COL: f32 = 56.0;
pub const P_ICON: f32 = 16.0;
pub const P_ICON_LG: f32 = 20.0;
pub const P_PANEL_SM: f32 = 260.0;
pub const P_PANEL: f32 = 300.0;
pub const P_PANEL_LG: f32 = 380.0;
pub const P_SHEET: f32 = 480.0;
pub const P_LABEL: f32 = 64.0;
pub const P_LABEL_LG: f32 = 112.0;
pub const P_FIELD: f32 = 84.0;
pub const P_FIELD_LG: f32 = 96.0;
pub const P_NUM: f32 = 56.0;
pub const P_MARK: f32 = 3.5;
pub const P_MARK_HOT: f32 = 4.5;
pub const P_PIN: f32 = 5.0;
pub const P_GRAB: f32 = 6.0;
pub const P_FLAG_W: f32 = 8.0;
pub const P_FLAG_H: f32 = 10.0;
pub const P_LOOP_STRIP: f32 = 4.0;
pub const P_SCROLLBAR: f32 = 4.0;
pub const P_METER: f32 = 9.0;
pub const P_STRIP: f32 = 22.0;

// Durations in ms (S10, Leo 2026-12-04): Togeda moves little; waits show after wait-show and stay wait-stay. GPUI:
// theme::M_*.
pub const M_FAST: std::time::Duration = std::time::Duration::from_millis(150);
pub const M_BASE: std::time::Duration = std::time::Duration::from_millis(250);
pub const M_SLOW: std::time::Duration = std::time::Duration::from_millis(400);
pub const M_WAIT_SHOW: std::time::Duration = std::time::Duration::from_millis(150);
pub const M_WAIT_STAY: std::time::Duration = std::time::Duration::from_millis(400);
pub const M_BLINK: std::time::Duration = std::time::Duration::from_millis(250);
pub const M_PULSE: std::time::Duration = std::time::Duration::from_millis(1200);
pub const M_SWEEP: std::time::Duration = std::time::Duration::from_millis(900);

// What draws over what (S11, Leo 2026-12-04): GPUI's deferred priority, float (the picture window, plug-in pickers)
// under pop (menus, inline fields) under sheet under toast. GPUI: theme::Z_*.
pub const Z_FLOAT: usize = 0;
pub const Z_POP: usize = 1;
pub const Z_SHEET: usize = 2;
pub const Z_TOAST: usize = 3;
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

#[cfg(test)]
mod theme_tests {
    use super::*;
    fn lum(rgb: u32) -> f32 {
        let ch = |c: u32| { let c = (c & 255) as f32 / 255.0; if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } };
        0.2126 * ch(rgb >> 16) + 0.7152 * ch(rgb >> 8) + 0.0722 * ch(rgb)
    }
    fn ratio(a: u32, b: u32) -> f32 { let (x, y) = (lum(a), lum(b)); (x.max(y) + 0.05) / (x.min(y) + 0.05) }

    #[test]
    fn every_theme_has_every_color_token() {
        for t in &THEMES[1..] { assert_eq!(t.cols.len(), COLOR_TOKENS, "{}", t.key); }
    }

    #[test]
    fn every_theme_keeps_track_labels_readable() {
        for (i, t) in THEMES.iter().enumerate() {
            let label = if i == 0 { LABEL } else { t.cols[LABEL.id as usize - 1] };
            for &(_, to) in t.tracks { assert!(ratio(label.rgb, to) >= 4.5, "{}: {to:06x} under 4.5:1 with its label", t.key); }
        }
    }

    #[test]
    fn every_theme_keeps_words_readable_on_its_page() {
        for t in &THEMES[1..] {
            let page = t.cols[PAGE.id as usize - 1].rgb;
            let fg = t.cols[FG.id as usize - 1];
            let ink = if fg.rgb == 0 { 0 } else { 255 };
            let mix = |c: u32| (((c as f32) + (ink as f32 - c as f32) * fg.a).round() as u32).min(255);
            let words = (mix(page >> 16 & 255) << 16) | (mix(page >> 8 & 255) << 8) | mix(page & 255);
            assert!(ratio(words, page) >= 7.0, "{}: words at {:.1}:1", t.key, ratio(words, page));
        }
    }
}
