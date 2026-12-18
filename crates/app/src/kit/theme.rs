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
        if self.id == 0 { return self; }
        theme().cols.get(self.id as usize - 1).map_or(self, |c| Col { id: self.id, ..*c })
    }
}

/// A theme (design/tokens.json `themes`): every color token in the same order as the consts, and the kept track
/// colors it moves (from, to). The consts are the web pages' colors; the app draws in a theme's `cols` (Paper, the only
/// one for now: Leo 2026-12-05, "keep only paper theme for now").
pub struct Theme {
    pub key: &'static str,
    pub name: &'static str,
    pub light: bool,
    pub cols: &'static [Col],
    pub tracks: &'static [(u32, u32)],
    /// The same track colors past sRGB, as Display P3 numbers, in a P3 window (`palette-p3`; empty: `tracks` as they are).
    pub tracks_p3: &'static [[f32; 3]],
    /// How far a waveform's ink goes from its track color toward the edge (design/tokens.json `track-use`).
    pub ink: f32,
    /// How far a selected clip's color goes toward white.
    pub picked: f32,
    /// How far a selected note goes from its track color at full strength toward white (0: the color itself).
    pub note: f32,
    /// How strongly a clip's name is drawn in the label color (`track-use` clip-name: 0.45 faint, 1 solid).
    pub clip_name: f32,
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
        self.text_size(px(t.size)).line_height(px(t.lead)).font_weight(gpui::FontWeight::NORMAL) // one weight: emphasis by color (Leo 2026-12-04)
    }
}
impl<T: gpui::Styled> TextStyled for T {}

/// The theme in use's waveform ink amount (`track-use` ink).
pub fn track_ink() -> f32 { theme().ink }
/// What a clip's drawings (waveform, notes) take on toward their track color: the edge black, or the theme's words on
/// track colors where those are light (a deep palette with white names, Leo 2026-12-04 contrast options), so they stay
/// readable on it.
pub fn track_ink_to() -> u32 { if c(LABEL).l > 0.5 { LABEL.now().rgb } else { EDGE.rgb } }
/// The theme in use's selected-clip step toward white (`track-use` picked).
pub fn track_picked() -> f32 { theme().picked }
/// The theme in use's selected-note step toward white (`track-use` note).
pub fn track_note() -> f32 { theme().note }
/// The theme in use's clip-name strength (`track-use` clip-name).
pub fn track_clip_name() -> f32 { theme().clip_name }
/// The theme in use, an index into THEMES.
static THEME: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Uses the theme named `key` (unknown keys, a removed theme's among them: the first, Paper; "live": the live theme file, kit::theme_live). The next frame
/// draws in it.
pub fn set_theme(key: &str) {
    if key == super::theme_live::KEY {
        if LIVE.load(std::sync::atomic::Ordering::Relaxed).is_null() && let Err(e) = super::theme_live::reload() { eprintln!("live theme: {e}"); }
        THEME.store(LIVE_IX, std::sync::atomic::Ordering::Relaxed);
        return;
    }
    let i = THEMES.iter().position(|t| t.key == key).unwrap_or(0);
    THEME.store(i, std::sync::atomic::Ordering::Relaxed);
}
/// The live theme file's theme, once read (leaked: one a save, kept for the run).
static LIVE: std::sync::atomic::AtomicPtr<Theme> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
/// THEME's value while the live file is the theme.
const LIVE_IX: usize = usize::MAX;
/// Puts a live theme in place (kit::theme_live reads the file).
pub fn set_live(t: &'static Theme) { LIVE.store(t as *const Theme as *mut Theme, std::sync::atomic::Ordering::Relaxed); }
/// The live theme file's theme, if it has been read.
pub fn live() -> Option<&'static Theme> {
    // SAFETY: only `set_live` stores here, always a leaked `&'static Theme`.
    unsafe { LIVE.load(std::sync::atomic::Ordering::Relaxed).as_ref() }
}
/// The theme in use.
pub fn theme() -> &'static Theme {
    match THEME.load(std::sync::atomic::Ordering::Relaxed) {
        LIVE_IX => live().unwrap_or(&THEMES[0]),
        i => &THEMES[i],
    }
}
/// The key of the theme in use ("live" for the live file).
pub fn theme_key() -> &'static str {
    if THEME.load(std::sync::atomic::Ordering::Relaxed) == LIVE_IX { super::theme_live::KEY } else { theme().key }
}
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
/// A track color most of the way to the page's light end (toward white on a light theme, black on a dark one): a
/// person's messages in the Chat (Leo 2026-12-08, "light track colors"), dark words on it.
pub fn track_light(rgb: u32) -> Hsla {
    let c = track_now(rgb);
    let (to, t) = if theme().light { (255.0, 0.72) } else { (0.0, 0.6) };
    let ch = |s: u32| { let v = ((c >> s) & 255) as f32; (v + (to - v) * t).round() as u32 };
    to_hsla((ch(16) << 16) | (ch(8) << 8) | ch(0), None, 1.0)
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
    fn hsla(self) -> Hsla {
        let th = theme();
        let wide = if p3_on() { th.tracks.iter().position(|t| t.0 == self || t.1 == self).and_then(|i| th.tracks_p3.get(i).copied()) } else { None };
        to_hsla(track_now(self), wide, 1.0)
    }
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
// 2026-12-01, hard and soft surfaces). Three fill steps, 8 12 20 %, and two greys: the frame (fill-2: browser,
// toolbar, headers, mixer) and the work (well: slots, lanes, the clip editor) (Leo 2026-12-04, grey option 7;
// fill-1 merged into fill-2).
pub const EDGE: Col = Col::solid(0x000000).at(1); // edges and lines between parts
pub const PAGE: Col = Col::solid(0x1c1c1e).at(2); // the page, lanes, fields; text on light fills (avatars, pins, a lit mute)
pub const FLOAT: Col = Col::solid(0x2c2c2e).at(3); // menus, pop-ups, sheets: hard surfaces over the flow
pub const WHITE: Col = Col::solid(0xffffff).at(4);
pub const LABEL: Col = Col::solid(0x1c1c1e).at(5); // words on light fills: track colors, avatars, pins, a lit mute (the page's dark in every theme)
pub const ON_ACCENT: Col = Col::solid(0xffffff).at(6); // words on the accent
pub const WELL: Col = Col::solid(0x3f3f41).at(7); // the work grey: slots, the waveform well, plug-in pictures and the open clip name bar; fill-2 on fill-2, one step from the frame grey (Leo 2026-12-04, grey option 7, "two greys: frame and work"; was one step below the page)
pub const SUNK: Col = Col::black(0.2).at(8); // meters, the Main lane, folder lanes
pub const FILL_2: Col = Col::white(0.08).at(9); // the frame grey: the browser, toolbar, track headers, the mixer, the ruler, take lanes, a selected row, dividers (Leo 2026-12-04, grey option 7: fill-1 merged into it)
pub const FILL_3: Col = Col::white(0.12).at(10); // buttons
pub const FILL_4: Col = Col::white(0.2).at(11); // a chosen segment, a lit toggle
pub const FG: Col = Col::white(0.88).at(12);
pub const FG_2: Col = Col::white(0.6).at(13); // secondary text
pub const FG_3: Col = Col::white(0.36).at(14); // tertiary text, placeholders
pub const SUNK_SOLID: Col = Col::solid(0x161618).at(15);
pub const FILL_2_SOLID: Col = Col::solid(0x2e2e30).at(16);
pub const FILL_2_TWICE_SOLID: Col = Col::solid(0x3f3f41).at(17); // fill-2 on fill-2: a segment track on a panel, the ruler's play strip
pub const FILL_3_SOLID: Col = Col::solid(0x474749).at(18); // a button on a panel
pub const FILL_4_SOLID: Col = Col::solid(0x656567).at(19); // a chosen segment on its track
pub const ACCENT: Col = Col::solid(0x0a84ff).at(20); // on or selected, nothing else
pub const LEVEL: Col = Col::solid(0x30d158).wide([0.2645, 0.8362, 0.2886]).at(21); // meters
pub const FADE_HANDLE: Col = Col::solid(0x8cff5a).wide([0.6342, 0.9992, 0.3901]).at(22); // fade handles, Live's lime (Leo 2026-10-28; F5, 2026-12-02)
pub const WARNING: Col = Col::solid(0xffd60a).at(23); // problems, and a compressor's squash meter (Leo 2026-12-01: orange dropped)
pub const DANGER: Col = Col::solid(0xff453a).wide([0.9707, 0.2519, 0.2008]).at(24); // problems; End, Leave, Delete
pub const RULER_TICK: Col = Col::solid(0x929293).at(25); // the ruler, lighter than the lanes as in Live (Leo 2026-10-28)
pub const RULER_TEXT: Col = Col::solid(0xd5d5d6).at(26);
pub const SEL_TIME: Col = Col::solid(0xa3d2e5).at(27); // selected time and clips, Live's light blue (Leo 2026-10-28)
pub const INSERT: Col = Col::solid(0x5cc8ee).at(28);
pub const LINE_EDGE: Col = EDGE; // a line between regions: the toolbar's foot, the browser's edge, the Detail View's top (Leo 2026-12-04, line system L1)
pub const LINE_DARK: Col = Col::black(0.45).at(30); // a debossed line's dark half, and a line down
pub const LINE_LIGHT: Col = Col::white(0.06).at(31); // a debossed line's light half (lines across only); white at a medium opacity in a light theme (sasa's bold themes review, 2026-12-07)
pub const LINE_GRID: Col = Col::black(0.08).at(32); // beat and row lines in the timeline and the roll
pub const LINE_GRID_BAR: Col = Col::black(0.3).at(33); // bar lines in the timeline and the roll
pub const LINE_OUTLINE: Col = Col::white(0.12).at(34); // the rare control that needs an edge (a field on a well)
pub const LINE_GRID_WELL: Col = Col::white(0.06).at(35); // beat lines inside a well (the Clip View's waveform)
pub const HOVER: Col = Col::white(0.06).at(36); // a control or row under the pointer (S1 state roles, Leo 2026-12-04)
pub const PRESSED: Col = Col::white(0.12).at(37); // a control being pressed
pub const ROW_HOVER: Col = Col::white(0.04).at(38); // a list row under the pointer
pub const LIT: Col = Col::white(0.2).at(39); // a control that is on: a lit toggle, a chosen segment or tab (state contract, Leo 2026-12-04 "do recs" 6)
pub const ROW_PICKED: Col = Col::white(0.12).at(40); // a selected list or menu row (the browser's step; state contract)
pub const MIXED: Col = Col::white(0.36).at(41); // a value that differs across a multi-selection: its dash or its word (state contract)
pub const ZEBRA: Col = Col::white(0.03).at(42); // every other bar of the timeline and the roll (Bitwig)
pub const ACCENT_WASH: Col = Col::solid(0x0a84ff).alpha(0.15).at(43); // a selected row or cell's background (S3 accent washes)
pub const ACCENT_PICK: Col = Col::solid(0x0a84ff).alpha(0.35).at(44); // something that can be picked or mapped (MIDI Map Mode, a look's free cell), a selected key or chip
pub const ACCENT_STRONG: Col = Col::solid(0x0a84ff).alpha(0.55).at(45); // picked and held
pub const WARNING_WASH: Col = Col::solid(0xffd60a).alpha(0.2).at(46); // behind a warning's words
pub const WARNING_MARK: Col = Col::solid(0xffd60a).alpha(0.35).at(47); // a warning's mark over the timeline (dropped frames)
pub const SEL_WASH: Col = Col::solid(0xa3d2e5).alpha(0.22).at(48); // selected time over an automation lane
pub const SEL_EDGE: Col = Col::solid(0xa3d2e5).alpha(0.5).at(49); // its edge
pub const VEIL: Col = Col::solid(0x1c1c1e).alpha(0.6).at(50); // over a muted clip or an inactive header (track color uses, S8)
pub const SCRIM: Col = Col::black(0.45).at(51); // behind a sheet, and outside what is seen or looped (the overview, the roll's loop) (S4 scrims)
pub const ON_PICTURE: Col = Col::black(0.7).at(52); // a box under words over the picture
pub const HALO: Col = Col::black(0.5).at(53); // under a mark or curve so it reads on any clip
pub const METER: Col = LEVEL; // a level meter's bar (S13 meter zones)
pub const METER_CLIP: Col = DANGER; // a level meter above 0 dB
/// How many color tokens there are (each theme's `cols`).
pub const COLOR_TOKENS: usize = 55;
/// Themes (Leo 2026-12-04, "just build a theme thing"; A1 + A3 of the themes page): a theme is a few seeds, and
/// design/tokens.mjs derives every color token and the kept track colors from them in OKLCH. Paper is the app's
/// only theme for now (Leo 2026-12-05, "keep only paper theme for now"; the others' seeds are in git history); the
/// tokens above stay the web pages' colors. A setting of this Mac (prefs `theme`, Togeda Settings › General;
/// `TOGEDA_THEME` first; a removed theme's key reads as Paper). `fg` is text at three strengths; `steps` scales the
/// soft fills; `track` moves the kept colors' lightness and chroma (hue kept). A theme may carry its own track
/// colors: `palette` lists the kept slots' colors in order (retired slots still show as their `as` slot), each
/// eased into sRGB, the theme's `label` at 4.5:1 or better on every one (Leo 2026-12-04, "bold super contrast
/// options with new track colors"; Paper).
pub const THEMES: &[Theme] = &[
    Theme { key: "paper", name: "Paper", light: true, cols: &[
        Col::solid(0xa4a4a4),
        Col::solid(0xf8f8f8),
        Col::solid(0xffffff),
        Col::solid(0x0d0d0d),
        Col::solid(0x030303),
        Col::solid(0xffffff),
        Col::solid(0xc7c7c7),
        Col::black(0.078),
        Col::black(0.104),
        Col::black(0.156),
        Col::black(0.26),
        Col::black(1.0),
        Col::black(0.75),
        Col::black(0.55),
        Col::solid(0xe5e5e5),
        Col::solid(0xdedede),
        Col::solid(0xc7c7c7),
        Col::solid(0xbcbcbc),
        Col::solid(0x939393),
        Col::solid(0x0162d4),
        Col::solid(0x019b37),
        Col::solid(0x469e00),
        Col::solid(0xdea80b),
        Col::solid(0xd81617),
        Col::solid(0x747474),
        Col::solid(0x2c2c2c),
        Col::solid(0x80d1f0),
        Col::solid(0x0993c1),
        Col::solid(0xa4a4a4),
        Col::black(0.14),
        Col::white(0.5),
        Col::black(0.05),
        Col::black(0.14),
        Col::black(0.14),
        Col::black(0.06),
        Col::black(0.078),
        Col::black(0.156),
        Col::black(0.052),
        Col::black(0.26),
        Col::black(0.156),
        Col::black(0.468),
        Col::black(0.039),
        Col::solid(0x0162d4).alpha(0.15),
        Col::solid(0x0162d4).alpha(0.35),
        Col::solid(0x0162d4).alpha(0.55),
        Col::solid(0xdea80b).alpha(0.2),
        Col::solid(0xdea80b).alpha(0.35),
        Col::solid(0x80d1f0).alpha(0.22),
        Col::solid(0x80d1f0).alpha(0.5),
        Col::solid(0xf8f8f8).alpha(0.6),
        Col::black(0.3),
        Col::black(0.7),
        Col::white(0.7),
        Col::solid(0x019b37),
        Col::solid(0xd81617),
    ], tracks: &[(0xd9a066, 0xb96f00), (0xc97b63, 0xd4552b), (0xc8b04a, 0x9a8206), (0x9fbe7a, 0x669402), (0x7ab8aa, 0x0b9884), (0x7fafd0, 0x078ccb), (0xaa9cd4, 0x8e69dc), (0xd49bc0, 0xc353a2), (0xe4c493, 0xcf910a), (0xb3b3b3, 0x868686)], tracks_p3: &[], ink: 0.75, picked: 0.25, note: 0.0, clip_name: 0.85 },
];
/// Each color token written in OKLCH, by its name in tokens.json: (name, oklch, wide oklch or "").
pub const OKLCH: &[(&str, &str, &str)] = &[
    ("edge", "oklch(0.00% 0 0.0)", ""),
    ("page", "oklch(22.73% 0.0038 286.1)", ""),
    ("float", "oklch(29.39% 0.0036 286.2)", ""),
    ("white", "oklch(100.00% 0 0.0)", ""),
    ("label", "oklch(22.73% 0.0038 286.1)", ""),
    ("on-accent", "oklch(100.00% 0 0.0)", ""),
    ("accent", "oklch(62.43% 0.2056 255.5)", ""),
    ("level", "oklch(75.56% 0.2082 147.0)", "oklch(75.56% 0.2700 147.0)"),
    ("fade-handle", "oklch(89.95% 0.2265 137.7)", "oklch(89.95% 0.2500 137.7)"),
    ("warning", "oklch(88.49% 0.1805 94.8)", ""),
    ("danger", "oklch(66.33% 0.2236 28.3)", "oklch(66.33% 0.2600 28.3)"),
    ("sel-time", "oklch(83.70% 0.0557 224.6)", ""),
    ("insert", "oklch(78.43% 0.1122 224.2)", ""),
];
// The app uses four sizes (Leo 2026-12-04, "text size a)"): 8 for a name inside a drawn piano-roll note, the
// strips' In/Out (Leo 2026-12-04, board pin 140, "go t2"; the browser's lists went back to 10 the same day: "way to
// small", and to 11 on 2026-12-08, "1pt bigger"), 10 small words, 11 everything else, 13 titles and the big
// displays; Regular only (Leo 2026-12-04, "no bold": emphasis is a color step). sm, title and display stay only for
// the web pages (listen, review, waitlist); the app never reads them (ds-check).
pub const T_NANO: f32 = 8.0;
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
pub const H_TOOLBAR: f32 = 40.0;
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
// quiet words, a picture under the pointer; flash: where an agent's run just changed things, at its start (Leo
// 2026-12-05, motion rec 3); lift: a playing Session clip's body up to the playhead, toward the page (motion rec
// 16); hush: the veil over a strip that solo silences (motion rec 22, lighter on Leo's pin "maybe less dim"). GPUI:
// theme::O_*.
pub const O_DISABLED: f32 = 0.4;
pub const O_DIM: f32 = 0.55;
pub const O_QUIET: f32 = 0.7;
pub const O_HOVER: f32 = 0.9;
pub const O_FLASH: f32 = 0.45;
pub const O_LIFT: f32 = 0.3;
pub const O_HUSH: f32 = 0.15;

// Named text styles (S5, Leo 2026-12-04): size from the type scale, weight, line height in px. GPUI: theme::TS_*
// with `.text_style()` (kit::TextStyled); screens never set their own leading or weight.
pub const TS_LABEL: TextStyle = TextStyle { size: T_XS, medium: false, lead: 13.0 };
pub const TS_CAPTION: TextStyle = TextStyle { size: T_MICRO, medium: false, lead: 13.0 };
pub const TS_BODY: TextStyle = TextStyle { size: T_XS, medium: false, lead: 16.0 };

// Spacing by purpose (S6, Leo 2026-12-04), px on the 2 px grid. GPUI: theme::SPACE_*.
pub const SPACE_INLINE: f32 = 2.0;
pub const SPACE_TIGHT: f32 = 4.0;
pub const SPACE_GAP: f32 = 8.0;
pub const SPACE_SECTION: f32 = 16.0;
pub const SPACE_ROW_Y: f32 = 2.0;
pub const SPACE_PAD_PANEL: f32 = 10.0;

// Leo 2026-12-04, margin system: one inset per kind of box, set in the kit container, screens never pad a box
// themselves. sheet: kit::sheet and the Togeda Settings window; panel: floating panels and side panels (head, Chat
// list, Chat box); pop: the Audio/MIDI menus, the plug-in picker, the pin card; card: plug-in cards. px on the 2 px
// grid. GPUI: theme::INSET_*; ds-check fails other padding on those containers.
pub const INSET_SHEET: f32 = 16.0;
pub const INSET_PANEL: f32 = 10.0;
pub const INSET_POP: f32 = 8.0;
pub const INSET_CARD: f32 = 6.0;

// One control's own sizes (S7, S9, S12, Leo 2026-12-04), px. GPUI: theme::P_*. Panels on four steps, smaller (Leo
// 2026-12-04, "panels can be smaller", "do recs"): 240, 280, 340, 440; the browser and side panels are panel.
// Sheets on three widths (Leo 2026-12-04, "do recs"): a confirmation is panel-lg 340, a sheet 440, a big one
// (Export, Keyboard Shortcuts) sheet-lg 780. hit: the smallest clickable size (Leo 2026-12-04, "do recs" 5): every
// mark keeps its drawn size, its hit zone grows to at least this, centered on it, the nearest mark winning
// (editor_core::hit::HIT). thumb: a picture waiting in the Chat's box, square; thumb-lg: a picture on a Chat
// message, its height (Leo 2026-12-11, pictures in the Chat).
pub const P_KNOB: f32 = 26.0;
pub const P_KNOB_LG: f32 = 32.0;
pub const P_KNOB_BOX: f32 = 28.0;
pub const P_KNOB_COL: f32 = 56.0;
pub const P_ICON: f32 = 16.0;
pub const P_ICON_LG: f32 = 20.0;
pub const P_PANEL_SM: f32 = 240.0;
pub const P_PANEL: f32 = 280.0;
pub const P_PANEL_LG: f32 = 340.0;
pub const P_SHEET: f32 = 440.0;
pub const P_SHEET_LG: f32 = 780.0;
pub const P_LABEL: f32 = 64.0;
pub const P_LABEL_LG: f32 = 112.0;
pub const P_FIELD: f32 = 84.0;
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
pub const P_HIT: f32 = 16.0;
pub const P_SYNC_CHIP: f32 = 180.0;
pub const P_THUMB: f32 = 40.0;
pub const P_THUMB_LG: f32 = 120.0;

// Durations in ms (S10, Leo 2026-12-04; trimmed to four the same day): waits show after fast and stay slow, a
// launching clip blinks at base, an agent's edit and a wait's sweep at pulse. GPUI: theme::M_*.
pub const M_FAST: std::time::Duration = std::time::Duration::from_millis(150);
pub const M_BASE: std::time::Duration = std::time::Duration::from_millis(250);
pub const M_SLOW: std::time::Duration = std::time::Duration::from_millis(400);
pub const M_PULSE: std::time::Duration = std::time::Duration::from_millis(1200);

// What draws over what (S11, Leo 2026-12-04): GPUI's deferred priority, float (the picture window, plug-in pickers)
// under pop (menus, inline fields) under sheet. GPUI: theme::Z_*.
pub const Z_FLOAT: usize = 0;
pub const Z_POP: usize = 1;
pub const Z_SHEET: usize = 2;
// tokens.json: end

/// The one clock every blink and pulse reads (Leo 2026-12-05, motion rec 1): the Session View, the Clip Launcher and
/// the record button blink together, and every window's insert line pulses together.
pub fn motion_clock() -> std::time::Instant {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    *START.get_or_init(std::time::Instant::now)
}

/// A recording thing's breath now (motion rec 28: the arm dot of the track a take records on): from 1 down to 0.35 and
/// back over pulse, eased, from the one clock. With Reduce Motion it stands at half.
pub fn breathe(still: bool) -> f32 {
    if still { return 0.5; }
    let t = motion_clock().elapsed().as_secs_f32() % M_PULSE.as_secs_f32() / M_PULSE.as_secs_f32();
    1.0 - 0.65 * (0.5 - 0.5 * (t * std::f32::consts::TAU).cos())
}

/// A waiting thing's blink now (a clip waiting to launch or stop, the record button counting off): 1, then 0, each for
/// base, from the one clock. With Reduce Motion it stands at half (motion rec 2), so waiting still reads unlike on.
pub fn blink(still: bool) -> f32 {
    if still { return 0.5; }
    if motion_clock().elapsed().as_millis() / M_BASE.as_millis() % 2 == 0 { 1.0 } else { 0.0 }
}

/// How long a one-time wash lasts: a soft start over fast, then the fade over pulse.
pub const WASH_LEN: std::time::Duration = std::time::Duration::from_millis(M_FAST.as_millis() as u64 + M_PULSE.as_millis() as u64);

/// A one-time wash's strength `age` after it started (an agent's or a person's edit, motion recs 3 and 4): up to
/// `peak` over fast, eased out (no one-frame jump on), then down to nothing over pulse, eased out. None once it has
/// faded. With Reduce Motion the wash holds at `peak` for the same time, then goes.
pub fn wash(age: std::time::Duration, peak: f32, still: bool) -> Option<f32> {
    if age >= WASH_LEN { return None; }
    if still { return Some(peak); }
    if age < M_FAST {
        let u = age.as_secs_f32() / M_FAST.as_secs_f32();
        return Some(peak * (1.0 - (1.0 - u) * (1.0 - u)));
    }
    let t = (age - M_FAST).as_secs_f32() / M_PULSE.as_secs_f32();
    Some(peak * (1.0 - t) * (1.0 - t))
}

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

// Widths of the window's columns: the browser and side panels on one panel step (Leo 2026-12-04, "do recs").
pub const W_BROWSER: f32 = P_PANEL;
pub const W_SIDE: f32 = P_PANEL;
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
/// A soft shadow cast upward, Apple style: the Detail View over the tracks (Leo 2026-12-04, "maybe shadow here").
pub fn shadow_up() -> Vec<BoxShadow> {
    vec![shadow((-1.0, 10.0, 0.18))]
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
        assert!((h.g - (LEVEL.now().rgb >> 8 & 255) as f32 / 255.0).abs() < 0.002, "the theme's own sRGB level, not its P3 numbers");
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
        for t in THEMES { assert_eq!(t.cols.len(), COLOR_TOKENS, "{}", t.key); }
    }

    #[test]
    fn every_theme_keeps_track_labels_readable() {
        for t in THEMES {
            let label = t.cols[LABEL.id as usize - 1];
            for &(_, to) in t.tracks { assert!(ratio(label.rgb, to) >= 4.5, "{}: {to:06x} under 4.5:1 with its label", t.key); }
        }
    }

    /// Paper is the only theme for now (Leo 2026-12-05, "keep only paper theme for now"): a Mac that kept a removed
    /// theme in its prefs, or a TOGEDA_THEME naming one, opens in Paper.
    #[test]
    fn a_removed_theme_reads_as_paper() {
        assert_eq!(THEMES.iter().map(|t| t.key).collect::<Vec<_>>(), ["paper"]);
        for gone in ["graphite", "mid-grey", "daylight", "high-contrast", "paper-live", "dark-neon", ""] {
            set_theme(gone);
            assert_eq!(theme_key(), "paper", "{gone:?}");
            assert!(theme().light);
        }
    }

    /// Clip names read on every track color (Leo 2026-12-18, "build recs": at 0.45 "Synth" on its light color and
    /// "Kick" on its dark one nearly vanished): the label color at the theme's clip-name strength holds 4:1 on each.
    #[test]
    fn clip_names_read_on_every_track_color() {
        for t in THEMES {
            let label = t.cols[LABEL.id as usize - 1].rgb;
            for &(a, b) in t.tracks {
                for c in [a, b] {
                    let mix = |s: u32| { let (w, l) = ((c >> s & 255) as f32, (label >> s & 255) as f32); ((w + (l - w) * t.clip_name).round() as u32).min(255) };
                    let name = (mix(16) << 16) | (mix(8) << 8) | mix(0);
                    assert!(ratio(name, c) >= 4.0, "{}: a name on {c:06x} at {:.1}:1", t.key, ratio(name, c));
                }
            }
        }
    }

    #[test]
    fn every_theme_keeps_words_readable_on_its_page() {
        for t in THEMES {
            let page = t.cols[PAGE.id as usize - 1].rgb;
            let fg = t.cols[FG.id as usize - 1];
            let ink = if fg.rgb == 0 { 0 } else { 255 };
            let mix = |c: u32| (((c as f32) + (ink as f32 - c as f32) * fg.a).round() as u32).min(255);
            let words = (mix(page >> 16 & 255) << 16) | (mix(page >> 8 & 255) << 8) | mix(page & 255);
            assert!(ratio(words, page) >= 7.0, "{}: words at {:.1}:1", t.key, ratio(words, page));
        }
    }
}

#[cfg(test)]
mod motion_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn reduce_motion_stills_the_blink_at_half() {
        assert_eq!(blink(true), 0.5);
        assert!([0.0, 1.0].contains(&blink(false)));
    }

    #[test]
    fn a_recording_breath_stays_between_its_ends_and_stands_at_half_with_reduce_motion() {
        assert_eq!(breathe(true), 0.5);
        let b = breathe(false);
        assert!((0.35..=1.0).contains(&b), "{b}");
    }

    #[test]
    fn a_wash_rises_softly_then_fades_out_and_holds_with_reduce_motion() {
        assert_eq!(wash(Duration::ZERO, 0.4, false), Some(0.0), "no jump on");
        let up = wash(M_FAST / 2, 0.4, false).unwrap();
        assert!(up > 0.2 && up < 0.4, "eased in: {up}");
        assert_eq!(wash(M_FAST, 0.4, false), Some(0.4));
        let mid = wash(M_FAST + M_PULSE / 2, 0.4, false).unwrap();
        assert!(mid > 0.0 && mid < 0.2, "eased out: {mid}");
        assert_eq!(wash(Duration::ZERO, 0.4, true), Some(0.4));
        assert_eq!(wash(M_PULSE, 0.4, true), Some(0.4));
        assert_eq!(wash(WASH_LEN, 0.4, false), None);
        assert_eq!(wash(WASH_LEN, 0.4, true), None);
    }
}
