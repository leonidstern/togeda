//! The icon set (web `ui/Icon.tsx`: 1 px line drawings, or filled shapes for the transport), drawn from the old app's
//! own SVGs (icon_svgs.rs) so both apps look the same. `glyph` is one icon in the control's text color; `button` wraps
//! one in a square tool button (lit grey when on, red while recording); `seg` and `seg_button` are the web's `Seg` of
//! icons (the transport, the loop and the toolbar's strip): a fill-2 track, 2 px inside it 36 × 24 buttons. A name for
//! the info bar goes on with `info::tip`; nothing depends on it.
use super::theme;
use gpui::{AssetSource, Div, Role, SharedString, Stateful, Svg, Toggled, div, prelude::*, px, svg};
use std::borrow::Cow;

#[path = "icon_svgs.rs"]
mod svgs;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play, Stop, Record, Loop, Comment, History, Share, Export, Import, Bug, Sidebar, Gauge, Midi, Keyboard,
    ViewArrange, ViewSession, UpDown, Chevron, Headphones,
    // The browser's sections and the side panels' heads (web Browser.tsx SECTION_ICONS, Collab.tsx).
    Projects, Wave, Mic, Plug, Section, Library, Folder, Close, Dots, Pin, Search, PlaySm, StopSm,
    // The agents' mark: the Chat's way in on the info bar (Leo 2026-12-02, "icon maybe like magic icon using for agents").
    Sparkle,
    // Small ones for cards and rows (the old Glyph set; Chevron and Dots are the same drawings).
    Swap, Info, Save, Plus,
    // A device's on/off (Track View pick 7, Leo 2026-12-05) and its Look menu in its head (Bitwig's device toggles).
    Power, Look,
    // Live's Show/Hide Plug-In Window on a card's head (Leo 2026-12-07).
    Wrench, Send,
    // Linux's window buttons beside Close (app/linux_bar.rs).
    Minimize, Maximize,
    // Solo Safe (#919; S's own lock is the 10 px drawing, kit::toggle::solo_face).
    Lock,
}

impl Icon {
    /// The old app's name for it (GLYPHS' key).
    pub fn name(self) -> &'static str {
        match self {
            Icon::Play => "play", Icon::Stop => "stop", Icon::Record => "record", Icon::Loop => "loop",
            Icon::Comment => "comment", Icon::History => "history", Icon::Share => "share", Icon::Export => "export",
            Icon::Import => "import", Icon::Bug => "bug", Icon::Sidebar => "sidebar", Icon::Gauge => "gauge",
            Icon::Midi => "midi", Icon::Keyboard => "keyboard", Icon::ViewArrange => "viewArrange",
            Icon::ViewSession => "viewSession", Icon::UpDown => "updown", Icon::Chevron => "chevron", Icon::Headphones => "headphones",
            Icon::Projects => "projects", Icon::Wave => "wave", Icon::Mic => "mic", Icon::Plug => "plug", Icon::Section => "section",
            Icon::Library => "library", Icon::Folder => "folder", Icon::Close => "close", Icon::Dots => "dots", Icon::Pin => "pin",
            Icon::Search => "search", Icon::PlaySm => "playSm", Icon::StopSm => "stopSm", Icon::Sparkle => "sparkle", Icon::Swap => "swap", Icon::Info => "info", Icon::Save => "save", Icon::Plus => "plus", Icon::Power => "power", Icon::Look => "look", Icon::Wrench => "wrench", Icon::Send => "send", Icon::Minimize => "minimize", Icon::Maximize => "maximize", Icon::Lock => "lock",
        }
    }
}

/// Serves `icons/<name>-<size>.svg` to GPUI's `svg()` (Application::with_assets), and Inter to GPUI's SVG text.
pub struct Assets;

/// GPUI's SVG renderer adds the fonts it finds at these two paths (Zed's own fonts) to the system's; fontdb names a
/// face from its own data, so serving Inter Regular and Medium there gives SVG text (glyph::paint_vertical) Inter on a
/// Mac too, where Inter isn't installed, with no change to GPUI.
const SVG_FONTS: [(&str, &[u8]); 2] = [
    ("fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf", include_bytes!("../../fonts/Inter-Regular.ttf")),
    ("fonts/lilex/Lilex-Regular.ttf", include_bytes!("../../fonts/Inter-Medium.otf")),
];

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, data)) = SVG_FONTS.iter().find(|(p, _)| *p == path) { return Ok(Some(Cow::Borrowed(data))); }
        let name = path.strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg"));
        Ok(name.and_then(|n| svgs::SVGS.iter().find(|(k, _)| *k == n)).map(|(_, s)| Cow::Borrowed(s.as_bytes())))
    }
    fn list(&self, _: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(svgs::SVGS.iter().map(|(k, _)| SharedString::from(format!("icons/{k}.svg"))).collect())
    }
}

/// One icon, `size` 16 or 20 px, in the color given with `.text_color`.
pub fn glyph(icon: Icon, size: u8) -> Svg {
    let size = if size >= 20 { 20 } else { 16 };
    svg().path(format!("icons/{}-{size}.svg", icon.name())).flex_none().size(px(size as f32))
}

/// An icon turned `turn` degrees clockwise about its middle (a Chevron at -90 points right).
pub fn turned(icon: Icon, size: u8, turn: f32) -> Svg {
    glyph(icon, size).with_transformation(gpui::Transformation::rotate(gpui::radians(turn.to_radians())))
}

/// A square tool button with an icon. `on` lights it grey (a toggle that is on); `danger` makes it red (Record while
/// a take records). `name` is what VoiceOver reads.
pub fn button(id: impl Into<gpui::ElementId>, icon: Icon, name: &'static str, on: bool, danger: bool) -> Stateful<Div> {
    button_said(id, icon, name, on, danger, name)
}
/// `button` with its own words for the info bar (else its name). An element takes one hover listener, so words go
/// in here rather than through a second `info::tip`.
pub fn button_said(id: impl Into<gpui::ElementId>, icon: Icon, name: &'static str, on: bool, danger: bool, words: impl Into<String>) -> Stateful<Div> {
    let color = if danger || on { theme::c(theme::WHITE) } else { theme::c(theme::FG_2) };
    crate::info::tip(crate::targets::mark(div().id(id), name, "button"), words)
        .role(Role::Button)
        .aria_label(name)
        .aria_toggled(if on || danger { Toggled::True } else { Toggled::False })
        .flex().flex_none().items_center().justify_center()
        .w(px(theme::H_CTL_SM + 6.0)).h(px(theme::H_CTL_SM))
        .rounded(px(theme::R2))
        .when(on, |d| d.bg(theme::c(theme::FILL_4)))
        .when(danger, |d| d.bg(theme::c(theme::DANGER)))
        .hover(|s| s.bg(theme::c(theme::HOVER)))
        .child(glyph(icon, crate::kit::theme::ICON).text_color(color))
}

/// The web's `Seg`: a fill-2 track with its items 2 px apart and 2 px inside (h-ctl outside with 24 px items).
/// A button's height inside a `seg`, which is the box's: as tall as the BPM and position boxes beside it (Leo
/// 2026-12-04, "this same size as bpm").
pub const SEG_IN: f32 = theme::H_CTL_SM;
pub fn seg(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    div().id(id).flex_none().flex().items_center().px(px(theme::SPACE_INLINE)).gap(px(theme::SPACE_INLINE)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_2))
}

/// A `seg` split into its buttons by a 1 pt gap the full height, in the color of what the pill sits on (sasa's bold
/// themes review, comment 7, the toolbar's Play, Stop and Record: "1px full height divider with color of bg?"). Each
/// button goes in with `split_part`, which gives it the pill's grey and the pill's outer corners.
pub fn seg_split(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    div().id(id).flex_none().flex().items_center().gap(px(theme::LINE_W))
}
/// One button of a `seg_split`, `i` of `n`: the pill's grey behind it, round only at the pill's two ends.
pub fn split_part(button: impl IntoElement, i: usize, n: usize) -> Div {
    let d = div().flex_none().flex().items_center().px(px(theme::SPACE_INLINE / 2.0)).bg(theme::c(theme::FILL_2));
    let d = if i == 0 { d.rounded_l(px(theme::R2)).pl(px(theme::SPACE_INLINE)) } else { d };
    let d = if i + 1 == n { d.rounded_r(px(theme::R2)).pr(px(theme::SPACE_INLINE)) } else { d };
    d.child(button)
}

/// A pill hugging one icon, as the browser's source icons wrap theirs: square, no side padding (Leo 2026-12-04, pin
/// 119: "wrap it same as in browser (smaller wrap)"). No fill at rest: the icon button inside takes its fill only on
/// hover, pressed or while on, as the other toggles do (sasa's bold themes review, comment 2).
pub fn seg_tight(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    div().id(id).flex_none().flex().items_center().rounded(px(theme::R2))
}
/// `seg_button_said` square, for a `seg_tight` pill.
pub fn seg_icon_said(id: impl Into<gpui::ElementId>, icon: Icon, name: &'static str, on: Option<theme::Col>, color: theme::Col, words: impl Into<String>) -> Stateful<Div> {
    seg_button_said(id, icon, name, on, color, words).w(px(theme::H_CTL)).h(px(theme::H_CTL)).rounded(px(theme::R2))
}

/// One icon button in a `seg` (web `segBtn`: w-9 h-6, 1 px corners, text color fg): `bg` is its fill while on
/// (fill-4 for a lit toggle, the accent for Loop, red while recording).
pub fn seg_button(id: impl Into<gpui::ElementId>, icon: Icon, name: &'static str, on: Option<theme::Col>, color: theme::Col) -> Stateful<Div> {
    seg_button_said(id, icon, name, on, color, name)
}
/// `seg_button` with its own words for the info bar.
pub fn seg_button_said(id: impl Into<gpui::ElementId>, icon: Icon, name: &'static str, on: Option<theme::Col>, color: theme::Col, words: impl Into<String>) -> Stateful<Div> {
    crate::info::tip(crate::targets::mark(div().id(id), name, "button"), words)
        .role(Role::Button)
        .aria_label(name)
        .aria_toggled(if on.is_some() { Toggled::True } else { Toggled::False })
        .relative()
        .flex().flex_none().items_center().justify_center()
        .w(theme::sp(9.)).h(px(SEG_IN))
        .rounded(px(theme::R1))
        .when_some(on, |d, bg| d.bg(theme::c(bg)))
        .when(on.is_none(), |d| d.hover(|s| s.bg(theme::c(theme::HOVER))))
        .child(glyph(icon, crate::kit::theme::ICON).text_color(theme::c(color)))
}
