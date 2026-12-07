//! A plug-in's card, a folded strip and a rack, drawn as the old app drew them (web arrange/ui/TrackView.tsx Card,
//! Strip, Rack; guide images track-view.png, rack.png, rack-fold.png): Live's device look. Devices sit edge to edge
//! with 1 px between them; a card is as wide as its knobs (four across at most, 56 px each); its title bar is 20 px
//! with the switch, fold arrow, name (two lines), Off and approx. chips, swap and ···; then the sound line, the status
//! line, the picture or the knobs (name above, value below), in and out meters while it runs, and a foot with
//! Plug-in Window and its latency and CPU. A folded device is a strip with its name written bottom to top.
use crate::kit::glyph::Fit as _;
use super::*;
use crate::kit::glyph;
use crate::kit::icon::{self, Icon};
use crate::kit::toggle::text_w;
use editor_core::picture::{self as pic, Picture};

/// A knob's column on a card (TrackView.tsx: `cols * 56 + 12`).
/// Two-line words in 11 px (the web's leading-[13px]).
pub const LEAD_XS: f32 = theme::TS_LABEL.lead;
pub const COL_W: f32 = crate::kit::theme::P_KNOB_COL;
// A knob with its words, inside its column.
const KNOB_W: f32 = crate::kit::theme::P_KNOB_COL - 2.0 * crate::kit::theme::SPACE_INLINE;
const KNOB_BOX: f32 = crate::kit::theme::P_KNOB_BOX;
const METER_W: f32 = crate::kit::theme::P_METER;
pub const STRIP_W: f32 = crate::kit::theme::P_STRIP;
const STRIP_LEAD: f32 = theme::TS_BODY.lead; // a line of the strip's name
const STRIP_ROOM: f32 = 214.0; // ds-ok: room for the name down a strip under its switch and arrow

/// A card's columns of knobs (TrackView.tsx `cols`): a kit's pads 9, a picture, Configure or gear 4, else as many as it
/// shows, three to four.
pub fn cols(kit: bool, pic: bool, configuring: bool, gear: bool, shown: usize) -> usize {
    if kit && !configuring { 9 } else if pic || configuring || gear { 4 } else { shown.clamp(3, 4) }
}
pub fn card_w(cols: usize, metered: bool) -> f32 { cols as f32 * COL_W + if metered { 15.0 } else { 12.0 } }

/// 20 px square buttons around names (‹ › and the chevrons, web `arrow`).
pub fn arrow(id: impl Into<SharedString>, g: Icon, turn: f32, label: &str, disabled: bool) -> gpui::Stateful<gpui::Div> {
    crate::info::tip(div().id(gpui::ElementId::Name(id.into())), label).role(gpui::Role::Button).aria_label(SharedString::from(label.to_string()))
        .flex().flex_none().items_center().justify_center().size(theme::sp(5.))
        .when(disabled, |d| d.opacity(theme::O_DISABLED))
        .when(!disabled, |d| d.hover(|s| s.bg(theme::c(theme::HOVER))).active(|s| s.bg(theme::c(theme::PRESSED))))
        .child(icon::turned(g, 16, turn).flex_none().text_color(theme::c(theme::FG_2)))
}
/// The head's Show/Hide Plug-In Window button and the gap after it (Live's wrench, left in the title bar).
pub const WINDOW_W: f32 = 24.0; // ds-ok: sp(5) and its sp(1) gap
/// Show/Hide Plug-In Window (Live 12's name for it): a wrench, lit in the accent while the plug-in's window is open.
pub fn window_button(unit: &str, name: &str, running: bool, open: bool) -> gpui::Stateful<gpui::Div> {
    let tip = window_words(name, running, open);
    let said = format!("Plug-in Window {name}");
    crate::info::tip(crate::targets::mark(div().id(SharedString::from(format!("fx-window-{unit}"))), &said, "control"), &tip).role(gpui::Role::Button)
        .aria_label(SharedString::from(said))
        .flex().flex_none().items_center().justify_center().size(theme::sp(5.)).rounded(px(theme::R1))
        .map(|d| if open { d.bg(theme::c(theme::ACCENT)) } else { d })
        .when(!running, |d| d.opacity(theme::O_DISABLED))
        .when(running && !open, |d| d.hover(|s| s.bg(theme::c(theme::HOVER))).active(|s| s.bg(theme::c(theme::PRESSED))))
        .child(icon::glyph(Icon::Wrench, 16).flex_none().text_color(theme::c(if open { theme::ON_ACCENT } else { theme::FG_2 })))
}
/// What the info bar says over the window button.
pub fn window_words(name: &str, running: bool, open: bool) -> String {
    if !running { format!("Plug-in Window: {name}'s own window opens once it runs") }
    else if open { format!("Hide Plug-in Window: {name}'s own window is open, click to close it") }
    else { format!("Show Plug-in Window: open {name}'s own window") }
}
/// The web's `tiny` button: 18 px, words in 11 px, a 1 px corner.
pub fn tiny(id: impl Into<SharedString>, label: &str, lit: bool, disabled: bool) -> gpui::Stateful<gpui::Div> {
    tiny_said(id, label, lit, disabled, label)
}
/// `tiny` with its own words for the info bar.
pub fn tiny_said(id: impl Into<SharedString>, label: &str, lit: bool, disabled: bool, words: impl Into<String>) -> gpui::Stateful<gpui::Div> {
    crate::info::tip(div().id(gpui::ElementId::Name(id.into())), words).role(gpui::Role::Button).aria_label(SharedString::from(label.to_string()))
        .flex().flex_none().items_center().h(px(theme::H_CTL_XS)).px(theme::sp(1.5)).rounded(px(theme::R1))
        .text_size(px(theme::T_XS)).line_height(px(theme::T_XS))
        .bg(theme::c(if lit { theme::ACCENT } else { theme::FILL_3 })).text_color(theme::c(if lit { theme::ON_ACCENT } else { theme::FG }))
        .when(disabled, |d| d.opacity(theme::O_DISABLED))
        .child(label.to_string())
}
/// "Off", "approx." beside a name.
/// The head's fixed parts beside the name: switch, fold arrow, ···, the gaps between them and the right pad.
const HEAD_FIXED: f32 = 20.0 + 16.0 + 20.0 + 3.0 * 4.0 + 2.0; // ds-ok: sp(5) + sp(4) + sp(5), three sp(1) gaps, sp(0.5)

/// Which of the head's extras fit beside the whole name (Leo's no-cut-name rule): given in the order they give way
/// (Swap, Search, A|B, approx.), each its width with its gap and whether the card has it; an extra that doesn't fit
/// goes to the ··· menu, so the name keeps its room first.
pub fn head_extras(width: f32, name_w: f32, extras: &[(f32, bool)]) -> Vec<bool> {
    let mut room = width - HEAD_FIXED - name_w - extras.iter().filter(|e| e.1).map(|e| e.0).sum::<f32>();
    extras.iter().map(|&(w, want)| {
        if !want { return false; }
        if room >= 0.0 { true } else { room += w; false }
    }).collect()
}

/// Pick 13: the keyboard strip's keys, C2 to C5 (48..84, three octaves so a key stays wide enough to read on a narrow
/// card), widened by whole octaves to take in any held note.
pub fn strip_keys(held: &std::collections::BTreeSet<i64>) -> (i64, i64) {
    let lo = held.first().map_or(48, |&p| 48.min(p.div_euclid(12) * 12));
    let hi = held.last().map_or(84, |&p| 84.max(p.div_euclid(12) * 12 + 12));
    (lo.max(0), hi.min(128))
}
/// The keyboard strip (picks 13 and 14): C2..C5 widened by octaves for the held notes, held keys in `tcol`.
pub fn key_strip(held: std::collections::BTreeSet<i64>, tcol: gpui::Hsla) -> impl IntoElement {
    let (lo, hi) = strip_keys(&held);
    gpui::canvas(|_, _, _| (), move |b, _, window, _| {
        window.paint_quad(gpui::fill(b, theme::c(theme::PAGE)));
        let whites: Vec<i64> = (lo..hi).filter(|p| !is_black(*p)).collect();
        let n = whites.len().max(1) as f32;
        let (x0, y0, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
        let kw = w / n;
        for (i, p) in whites.iter().enumerate() {
            let r = gpui::Bounds::new(gpui::point(px(x0 + i as f32 * kw), px(y0)), gpui::size(px(kw - theme::LINE_W), px(h)));
            window.paint_quad(gpui::fill(r, if held.contains(p) { tcol } else { theme::c(theme::FG_3) }));
        }
        for p in (lo..hi).filter(|p| is_black(*p)) {
            let i = whites.iter().position(|w| *w > p).unwrap_or(whites.len()) as f32;
            let r = gpui::Bounds::new(gpui::point(px(x0 + i * kw - kw * 0.3), px(y0)), gpui::size(px(kw * 0.6), px(h * 0.6)));
            window.paint_quad(gpui::fill(r, if held.contains(&p) { tcol } else { theme::c(theme::PAGE) }));
        }
    }).size_full()
}
/// A key's place on a piano strip: black keys are C#, D#, F#, G#, A# (the roll's own rule).
pub use editor_core::roll::layout::is_black;

pub fn chip(s: &str) -> impl IntoElement {
    div().flex_none().px(theme::sp(1.)).border_1().border_color(crate::kit::line::clear()).bg(theme::c(theme::FILL_3)).text_size(px(theme::T_MICRO))
        .line_height(px(theme::TS_LABEL.lead)).font_weight(FontWeight::NORMAL).text_color(theme::c(theme::FG_2)).child(s.to_string())
}

/// The device switch (Track View pick 7, Leo 2026-12-05): a power glyph, lit in the accent while on and grey while off
/// (a blue square read as a color tag); dimmed while the plug-in doesn't run here.
pub fn dev_switch(id: String, on: bool, name: &str, dim: bool) -> gpui::Stateful<gpui::Div> {
    let words = if on { format!("{name} is on. Click to turn it off (bypass it).") } else { format!("{name} is off (bypassed). Click to turn it on.") };
    crate::info::tip(div().id(SharedString::from(id)), words).role(gpui::Role::Switch)
        .aria_label(SharedString::from(if on { format!("Turn off {name}") } else { format!("Turn on {name}") }))
        .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
        .flex().flex_none().items_center().justify_center().size(theme::sp(5.))
        .child(icon::glyph(Icon::Power, crate::kit::theme::ICON).text_color(theme::c(if on { theme::ACCENT } else { theme::FG_3 })).when(on && dim, |d| d.opacity(theme::O_DIM)))
}

/// A knob's name over a picture device: Live-short ("Band 2 Frequency" is "Freq").
fn label_of(k: &KnobView, short: bool) -> String { if short { pic::short_name(&k.name) } else { k.name.clone() } }

fn to_param(k: &KnobView) -> applink::msg::Param {
    applink::msg::Param { i: k.i, id: k.id.clone(), name: k.name.clone(), unit: String::new(), v: k.v as f64, text: k.text.clone(), steps: k.steps, def: k.def.map(|d| d as f64) }
}

/// How a knob cell sits: in a row of knobs (Configure's gear, today's cells), in a look's 1 x 1 slot, or in a 2 x 2
/// slot drawn large; with the name a look gives and whether it is pinned.
#[derive(Clone, Debug)]
pub enum Fit { Row, Unit(Option<String>, bool), Large(Option<String>, bool) }

/// A pin's mark (CF): the accent dot at a slot's top right.
pub fn pin_dot() -> gpui::Div {
    div().absolute().top(theme::sp(0.5)).right(theme::sp(1.)).size(theme::sp(1.5)).rounded(theme::round(f32::from(theme::sp(1.5)))).bg(theme::c(theme::ACCENT))
}

/// What a card shows: its picture (if any), the knobs in their order, how many columns, and an EQ's picked band.
pub struct Look { pub pic: Option<Picture>, pub knobs: Vec<KnobView>, pub cols: usize, pub band: Option<usize> }

impl DevicePanel {
    /// The picture and knobs of a slot (TrackView.tsx Card): Configure's knobs first; else the picture's four (an EQ's
    /// picked band and its output); else the first eight.
    pub(super) fn look_of(&self, t: &Track, s: &FxSlot, all: &[KnobView], running: bool, cx: &gpui::App) -> Look {
        let gear = editor_core::hardware::is_hardware(&s.plugin);
        let configuring = self.configuring.as_deref() == Some(s.key.as_str());
        let tags = self.lib.as_ref().and_then(|l| l.read(cx).plugins.iter().find(|p| p.id == s.plugin).and_then(|p| p.tags.clone())).unwrap_or_default();
        let bpm = self.doc.read(cx).song.bpm;
        let ps: Vec<applink::msg::Param> = all.iter().map(to_param).collect();
        let picture = if gear || s.kit { None } else { pic::for_card(s.look.kind.as_deref(), &tags, &shown_name(s), &ps, running, bpm) };
        let band = match &picture { Some(Picture::Eq { bands, .. }) if !bands.is_empty() =>
            Some(self.bands.get(&(t.id.clone(), s.key.clone())).and_then(|l| bands.iter().position(|b| &b.label == l))
                .unwrap_or_else(|| pic::loudest(bands)).min(bands.len() - 1)), _ => None };
        let by_id = |p: &applink::msg::Param| all.iter().find(|k| k.i == p.i && k.id == p.id).cloned();
        let mine: Vec<KnobView> = s.look.knobs.iter().flatten().filter_map(|id| all.iter().find(|k| &k.id == id).cloned()).collect();
        let knobs = if !mine.is_empty() { mine } else {
            match (&picture, band) {
                (None, _) => all.iter().take(8).cloned().collect(),
                (Some(Picture::Eq { bands, out, .. }), Some(b)) => bands[b].knobs.iter().chain(out.iter()).filter_map(by_id).take(4).collect(),
                (Some(Picture::Eq { .. }), None) => all.iter().take(4).cloned().collect(),
                (Some(p), _) => p.knobs().iter().filter_map(by_id).take(4).collect(),
            }
        };
        let shown = if s.look.knobs.is_some() { knobs.len() } else { all.len() };
        Look { cols: cols(s.kit, picture.is_some(), configuring, gear, shown), pic: picture, knobs, band }
    }

    /// An instrument track's held notes (picks 13 and 14): what plays at the playhead, or a picture's; while playing
    /// the card redraws as the kit card does.
    pub(super) fn held_of(&mut self, t: &Track, cx: &mut Context<Self>) -> std::collections::BTreeSet<i64> {
        if let Some(h) = &self.held_shown { return h.clone(); }
        match self.mix.as_ref().map(|m| m.read(cx).transport.clone()) {
            Some(tr) if tr.playing => {
                if !std::mem::replace(&mut self.kit.ticking, true) {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(60)).await;
                        let _ = this.update(cx, |p, cx| { p.kit.ticking = false; cx.notify(); });
                    }).detach();
                }
                editor_core::kitpads::lit_pads(&self.doc.read(cx).song, &t.id, tr.pos)
            }
            _ => Default::default(),
        }
    }

    /// The picture: our drawing of the plug-in in its 64 px box; on an EQ a click picks the nearest band.
    pub(super) fn picture_el(&self, t: &Track, s: &FxSlot, p: &Picture, band: Option<usize>, h: f32, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (p2, sel) = (p.clone(), band.unwrap_or(0));
        // C9 (Leo 2026-12-04, "show when charts or seqs are layered with colors like our track colors"): the picture
        // draws in its track's color; the controls around it stay neutral.
        let lit = theme::c(project::PALETTE[t.color.rem_euclid(project::PALETTE.len() as i64) as usize]);
        let bounds = std::rc::Rc::new(std::cell::Cell::new((0.0f32, 1.0f32)));
        let b2 = bounds.clone();
        let canvas = gpui::canvas(|_, _, _| (), move |b, _, window, cx| {
            let (ox, oy, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
            b2.set((ox, w.max(1.0)));
            paint_marks(window, cx, ox, oy, &pic::draw(&p2, sel, w, h), lit);
        }).size_full();
        let eq = matches!(p, Picture::Eq { bands, .. } if bands.len() > 1);
        let (tid, key) = (t.id.clone(), s.key.clone());
        let bands = match p { Picture::Eq { bands, .. } => bands.clone(), _ => vec![] };
        let words = if eq { "The picture is a sketch from the plug-in's settings: click a band to show its knobs" } else { "The picture is a sketch from the plug-in's settings" };
        crate::info::tip(div().id(SharedString::from(format!("fx-picture-{}", s.key))), words).role(gpui::Role::Image).aria_label(SharedString::from(pic::describe(p, sel)))
            .w_full().h(px(h)).flex_none().bg(theme::c(theme::PAGE)).overflow_hidden()
            .child(canvas)
            .when(eq, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let (ox, w) = bounds.get();
                let i = pic::band_at(&bands, (f32::from(ev.position.x) - ox) / w);
                if let Some(b) = bands.get(i) { this.bands.insert((tid.clone(), key.clone()), b.label.clone()); }
                cx.notify();
            })))
            .into_any_element()
    }

    /// One knob cell (Knob.tsx): its name above (two lines at most), the knob, its value below. A two-step parameter is
    /// an on/off button instead. In a rack's Map mode the cell maps the knob to the chosen macro.
    pub(super) fn knob_cell(&self, t: &Track, slot: &FxSlot, k: &KnobView, short: bool, running: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        self.knob_fit(t, slot, k, short, running, Fit::Row, cx)
    }
    /// A knob cell in a look's slot: one unit (one-line words, the name a look or a group gives), or two units large.
    pub(super) fn knob_fit(&self, t: &Track, slot: &FxSlot, k: &KnobView, short: bool, running: bool, fit: Fit, cx: &mut Context<Self>) -> gpui::AnyElement {
        let held_doc = self.doc.downgrade();
        let key = &slot.key;
        let turning = self.knob.as_ref().filter(|d| d.track == t.id && d.key == *key && d.i == k.i).map(|d| d.v);
        let v = turning.unwrap_or(k.v);
        let macro_ = self.macro_of(t, key, &k.id);
        let mod_out = self.mod_map.as_ref().filter(|(mt, from, _)| *mt == t.id && *from != slot.key).map(|m| m.2.clone());
        let mapping = self.presets.map.as_ref().is_some_and(|(r, _)| slot.rack.as_deref() == Some(r.as_str())) || mod_out.is_some();
        // Moved by a device (DEV-13): its name goes in the knob's words.
        let moved_by = t.fx.iter().find(|d| project::edit::mod_maps(d).iter().any(|m| m.slot == slot.key && m.param == k.id)).map(shown_name);
        let text = match turning { Some(_) => self.knob_text(t, key, k.i, cx).unwrap_or(k.text.clone()), None => k.text.clone() };
        let can = running && macro_.is_none() && !mapping;
        let ink = self.ink_of(t, slot, k, cx);
        // A device moves it (pick 18): its ring in the track's color, as the modulator names it.
        let ring = ink.filter(|_| moved_by.is_some());
        let (tid, slot2, k2) = (t.id.clone(), slot.clone(), k.clone());
        // Claude's white corner and where the value was (card system pick 5), as on rows: the corner on the cell, the
        // "was" a tick outside the ring.
        let claude = self.claude.get(&(slot.key.clone(), k.id.clone())).copied();
        let was = self.surf.surfs.get(&t.id, key).and_then(|sf| sf.start.p.get(&k.id).copied()).or(claude.flatten())
            .map(|w| w as f32).filter(|w| turning.is_none() && k.steps != 2 && (w - v).abs() > 0.004);
        let row = matches!(fit, Fit::Row);
        let large = matches!(fit, Fit::Large(..));
        let label = match &fit { Fit::Unit(Some(l), _) | Fit::Large(Some(l), _) => l.clone(), Fit::Row => label_of(k, short), _ => label_of(k, true) };
        // A unit holds one line of name and one of value (56 pt: 13 + 1 + 28 + 1 + 13); a row's cell wraps to two.
        // A long name in a unit is a size smaller (a 56 pt cell holds about 10 letters at 10 pt).
        let small = !row && !large && label.chars().count() > 8;
        let name = div().w_full().text_size(px(if small { theme::T_MICRO } else { theme::T_XS })).line_height(px(crate::panels::devices::LEAD_XS)).text_color(theme::c(theme::FG_2)).text_center()
            .map(|d| if row { d.name_lines(2) } else { d.name_line() }).child(label);
        // Pick 14: a large knob at the token size, not twice the small one.
        let (kbox, kface) = if large { (theme::P_KNOB_LG + KNOB_BOX - KNOB_SIZE, theme::P_KNOB_LG) } else { (KNOB_BOX, KNOB_SIZE) };
        let cell = div().relative().flex().flex_col().items_center().map(|d| if row { d.gap(theme::sp(0.5)).w(px(KNOB_W)) } else { d.gap(px(theme::LINE_W)).w_full() }).child(name);
        let cell = if k.steps == 2 {
            let on = v >= 0.5;
            cell.child(crate::info::tip(div().id(SharedString::from(format!("fx-knob-{}-{}", key, k.i))), format!("{}: {}. Click to switch it.", k.name, if on { "on" } else { "off" })).role(gpui::Role::Switch)
                .aria_label(SharedString::from(k.name.clone())).aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
                .min_h(theme::sp(4.)).max_w_full().px(theme::sp(1.5)).py(theme::sp(0.5)).border_1().text_size(px(theme::T_MICRO)).line_height(px(theme::TS_CAPTION.lead)).text_center()
                .map(|d| if on { d.bg(theme::c(theme::ACCENT)).border_color(theme::c(theme::ACCENT)).text_color(theme::c(theme::ON_ACCENT)) } else { d.bg(theme::c(theme::FILL_3)).border_color(crate::kit::line::clear()).text_color(theme::c(theme::FG)) }).rounded(px(theme::R1)) // P-b: off on fill-3, no frame
                .when(!running, |d| d.opacity(theme::O_DIM))
                .child(if text.is_empty() { if on { "On".to_string() } else { "Off".to_string() } } else { text.clone() })
                .when(running || mapping, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    // A switch: down sets it to the other end at once (the drag's end writes it).
                    p.knob_down(&tid, &slot2, &k2, f32::from(ev.position.y), false, cx);
                    if p.knob.is_some() { p.knob_to(if k2.v >= 0.5 { 0.0 } else { 1.0 }, cx); p.knob_end(cx); }
                }))))
        } else {
            cell.child(crate::info::tip(div().id(SharedString::from(format!("fx-knob-{}-{}", key, k.i))),
                    if let Some(o) = &mod_out { format!("{}: click to let {o} move it, or click again to stop", k.name) } else if mapping { format!("{}: click to map it to the macro", k.name) } else if let Some(by) = &moved_by { format!("{} {text}: {by} moves it from here · drag to set where it moves from", k.name) } else if macro_.is_some() { format!("{} {text}: a macro turns it", k.name) } else { format!("{} {text}: drag up or down (Shift: fine) · Option-click: its default", k.name) }).role(gpui::Role::Slider)
                    .aria_label(SharedString::from(format!("{} {}", k.name, text)))
                    .aria_value(SharedString::from(text.clone())).aria_numeric_value(v as f64).aria_min_numeric_value(0.0).aria_max_numeric_value(1.0)
                    // The keyboard: arrows step, Shift finer (what the old sliders did); VoiceOver's up and down too.
                    .when(running, |d| crate::panels::state::held_steps(d.focusable(), Some(held_doc.clone()))
                        .on_key_down(cx.listener({ let (t, s, k) = (t.id.clone(), slot.clone(), k.clone()); move |p, ev: &gpui::KeyDownEvent, _, cx| {
                            if let Some((n, fine)) = crate::kit::access::nudge(ev) { cx.stop_propagation(); p.knob_key(&t, &s, &k, n, fine, cx); }
                        } }))
                        .on_a11y_action(gpui::AccessibleAction::Increment, { let (me, t, s, k) = (cx.entity().downgrade(), t.id.clone(), slot.clone(), k.clone()); move |_: Option<&gpui::accesskit::ActionData>, _: &mut Window, cx: &mut gpui::App| { me.update(cx, |p, cx| p.knob_key(&t, &s, &k, crate::kit::access::Nudge::Up, false, cx)).ok(); } })
                        .on_a11y_action(gpui::AccessibleAction::Decrement, { let (me, t, s, k) = (cx.entity().downgrade(), t.id.clone(), slot.clone(), k.clone()); move |_: Option<&gpui::accesskit::ActionData>, _: &mut Window, cx: &mut gpui::App| { me.update(cx, |p, cx| p.knob_key(&t, &s, &k, crate::kit::access::Nudge::Down, false, cx)).ok(); } }))
                    .size(px(kbox)).flex().items_center().justify_center().flex_none()
                    .when(running || mapping, |d| d.cursor(gpui::CursorStyle::ResizeUpDown)) // drag up or down
                    .child(gpui::canvas(|_, _, _| (), move |b, _, window, _| {
                        knob::paint_lit(window, b, v, 0.0, !can && ink.is_none(), if turning.is_some() { theme::c(theme::ACCENT) } else { ink.unwrap_or(theme::c(theme::FG_2)) });
                        if let Some(w) = was { knob::paint_was(window, b, w); }
                        if let Some(c) = ring { knob::paint_ring(window, b, c); }
                    }).size(px(kface)))
                    .when(running || mapping, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        p.knob_down(&tid, &slot2, &k2, f32::from(ev.position.y), crate::kit::value_press(ev.click_count, ev.modifiers.alt) == crate::kit::ValuePress::Reset, cx)
                    }))))
                // Values white, blue only while held (C3, Leo 2026-12-04).
                // The truncation rules: a choice's name ends in "…" ("Sounds From…", never cut at both sides), a number
                // keeps its digits (its unit goes first), in a row's two lines too.
                .child({
                    let ink = if turning.is_some() { theme::c(theme::ACCENT) } else { ink.unwrap_or(theme::c(theme::WHITE)) };
                    let size = if large { theme::T_BASE } else { theme::T_XS };
                    if crate::kit::glyph::is_number(&text) || (!row && crate::kit::glyph::is_file(&text)) { crate::kit::glyph::line(text, size, crate::panels::devices::LEAD_XS, ink, true) }
                    else { div().w_full().text_size(px(size)).line_height(px(crate::panels::devices::LEAD_XS)).text_color(ink).text_center()
                        .map(|d| if row { d.name_lines(2) } else { d.name_line() }).child(text).into_any_element() }
                })
        };
        let cell = cell.when(claude.is_some(), |d| d
            .child(div().absolute().top_0().right_0().w(px(super::looks::CORNER)).h(px(theme::LINE_W)).bg(theme::c(theme::WHITE)))
            .child(div().absolute().top_0().right_0().w(px(theme::LINE_W)).h(px(super::looks::CORNER)).bg(theme::c(theme::WHITE))));
        // Which macro turns it, as Live's badge.
        let cell = cell.children(macro_.map(|(n, lit)| div().absolute().top(px(15.0)).right(px(-4.0)).px(theme::sp(0.5)).text_size(px(theme::T_MICRO)).line_height(px(theme::TS_CAPTION.lead)) // ds-ok: the macro badge's offsets over the knob
            .bg(theme::c(if lit { theme::ACCENT } else { theme::FILL_3 })).text_color(theme::c(if lit { theme::ON_ACCENT } else { theme::FG_2 })).child(format!("M{}", n + 1))));
        // MIDI Map Mode (Live's): a running plug-in's knobs tinted, the picked one outlined, a mapped one's words over its value.
        let midi = (running && !k.id.is_empty()).then(|| crate::midimap_link::marks(cx).and_then(|m| { let pk = editor_core::midimap_targets::param_key(&t.id, key, &k.id); m.of(&pk).map(|(p, w)| (p || m.lit(&pk), p, w.map(str::to_string))) })).flatten();
        let cell = match midi {
            Some((strong, picked, words)) => cell.rounded(px(theme::R1)).bg(theme::c(if strong { theme::ACCENT_STRONG } else { theme::ACCENT_PICK }))
                .when(picked, |d| d.border_1().border_color(theme::c(theme::ACCENT)))
                .when_some(words, |d, w| d.child(div().absolute().bottom_0().left_0().right_0().rounded(px(theme::R1)).bg(theme::c(theme::FILL_3_SOLID))
                    .child(div().rounded(px(theme::R1)).bg(theme::c(if strong { theme::ACCENT_STRONG } else { theme::ACCENT_PICK })).text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG)).text_center().child(w)))),
            None => cell,
        };
        // Map mode: every knob of the rack's plug-ins is a target with a dashed edge; the chosen macro's are lit.
        let cell = if mapping && !k.id.is_empty() {
            let lit = macro_.is_some_and(|(_, l)| l);
            cell.border_1().map(|d| if lit { d.border_color(theme::c(theme::ACCENT)).bg(theme::c(theme::ACCENT_WASH)) } else { d.border_dashed().border_color(theme::c(theme::FILL_4)) }) // ds-ok: a free cell in the look grid, dashed
        } else { cell };
        match fit {
            Fit::Row => div().w(px(COL_W)).flex().justify_center().child(cell).into_any_element(),
            // Pick 6 (Leo 2026-12-05): knobs start at the top of their unit, so rows line up across cards.
            Fit::Unit(_, pinned) | Fit::Large(_, pinned) => div().relative().size_full().flex().items_start().justify_center().px(px(theme::LINE_W)).child(cell)
                .when(pinned, |d| d.child(pin_dot()))
                .into_any_element(),
        }
    }

    /// A plug-in's card (TrackView.tsx Card; the body from its look since Leo 2026-12-03, devices_looks.rs).
    pub(super) fn slot_card(&mut self, t: &Track, s: &FxSlot, picked: bool, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (all, running, total) = self.knobs_of_all(&t.id, s, cx);
        let gear = editor_core::hardware::is_hardware(&s.plugin);
        let configuring = self.configuring.as_deref() == Some(s.key.as_str());
        let look = self.look_of(t, s, &all, running, cx);
        // The look system's card: anything but outboard gear and a kit (its pads are its own body).
        let looked = !gear && !s.kit && !configuring;
        let units = looks::body_units(self.room.borrow().get(&s.key).copied().unwrap_or(0.0));
        let mut cl = looked.then(|| self.card_look_h(t, s, &all, running, units, cx));
        // The meters stand in the chain between the cards (chain_meter), so the card keeps no room for them.
        let metered = false;
        // A name longer than a two-unit title bar holds keeps the card three units wide (names wrap between words).
        // A user device is three units at least: its version line, Change with Claude and what its outputs move.
        // Auto's columns stretch to that width.
        let min = if all.is_empty() || shown_name(s).chars().count() > 8 || s.plugin == editor_core::devices::PLUGIN_ID { 3.0 } else { 1.0 };
        if cl.as_ref().is_some_and(|c| c.r.source == editor_core::look::Source::Auto) { self.auto_cards.insert(s.key.clone()); } else { self.auto_cards.remove(&s.key); }
        let auto = cl.as_ref().is_some_and(|c| c.r.source == editor_core::look::Source::Auto);
        let regular = matches!(self.view, editor_core::look::View::Graphic | editor_core::look::View::Detailed);
        if let Some(cl) = cl.as_mut() {
            self.apply_view(s, cl, units);
            // Pick 9: what narrowing would save (an Auto card in Regular only: never a look the person made).
            let save = if auto && regular && !self.fit.contains(&s.key) {
                let mut n = looks::CardLook { params: cl.params.clone(), r: cl.r.clone(), pic: None, band: None };
                self.narrow(s, &mut n, units);
                editor_core::look::widen(&mut n.r, min);
                let mut w = cl.r.clone();
                editor_core::look::widen(&mut w, min);
                card_w((w.w.ceil() as usize).max(min as usize), metered) - card_w((n.r.w.ceil() as usize).max(min as usize), metered)
            } else { 0.0 };
            self.widths.push((s.key.clone(), save, auto && regular));
            if auto && regular && self.fit.contains(&s.key) { self.narrow(s, cl, units); }
            editor_core::look::widen(&mut cl.r, min);
        }
        let width = match &cl {
            Some(cl) => card_w((cl.r.w.ceil() as usize).max(min as usize), metered),
            None if s.kit && !configuring => crate::panels::kit::card_width(s).unwrap_or(card_w(9, false)),
            None => card_w(look.cols, metered),
        };
        self.row_w += width;
        let card = Card::Slot { key: s.key.clone(), name: shown_name(s), maker: String::new(), kind: String::new(), preset: preset_name(s), on: !s.bypass, folded: false };
        let (mut text, mut bad, stopped) = self.badge(&t.id, &s.key, cx).unwrap_or_default();
        // The chain's banner says what holds every card; the card itself keeps quiet (pick 1).
        if self.chain_note(cx).is_some_and(|n| n == text) { text.clear(); bad = false; }
        let swapping = self.pick == Some(Pick::Swap(s.key.clone()));
        let search = cl.as_ref().is_some_and(|c| c.r.search && !all.is_empty());
        let searching = self.looks.search.as_ref().is_some_and(|q| q.track == t.id && q.key == s.key);
        let device = s.plugin == editor_core::devices::PLUGIN_ID;
        // The preset sits in the title bar under the name (Leo's pin); surfing or a warning opens the whole sound line.
        let in_title = text.is_empty() && !device && !gear && !s.kit && !self.sound_line_open(t, s);
        // Slim cards (Track View pick 1, Leo 2026-12-05): every head is one line, so the rows under it line up across the
        // chain (pick 6); the preset is in the ··· and right-click menus, as a narrow card's was.
        let thin = cl.as_ref().is_some_and(|c| c.r.w <= 2.0);
        // A narrow card's preset is in its ··· and right-click menus, so its title stays one line (Leo 2026-12-04).
        if in_title { self.thin.insert(s.key.clone()); } else { self.thin.remove(&s.key); }
        let sub: Option<gpui::AnyElement> = None;
        // Pick 13, notes in, sound out: an instrument's held notes (what plays at the playhead, or a picture's).
        let inst = s.inst && !s.kit;
        // Pick 16: a MIDI device (notes in, notes out) shows note activity on its edge, not audio meters.
        let midi_dev = self.device_kind(s, cx).as_deref() == Some("midi");
        let held = if inst || midi_dev { self.held_of(t, cx) } else { Default::default() };
        let tcol = theme::c(project::PALETTE[t.color.rem_euclid(project::PALETTE.len() as i64) as usize]);
        let midi_mark = inst.then(|| {
            let lit = !held.is_empty();
            crate::info::tip(div().id(SharedString::from(format!("fx-midi-{}", s.key))), if lit { format!("MIDI in: {} notes now", held.len()) } else { "MIDI in: the dot lights with each note".to_string() })
                .flex_none().flex().items_center().gap(px(3.0)) // ds-ok: the dot's gap, as the mockup
                .text_size(px(theme::T_MICRO)).text_color(theme::c(theme::FG_2))
                .child(div().size(theme::sp(1.)).rounded(px(theme::R1)).bg(if lit { tcol } else { theme::c(theme::FG_3) }))
                .child("MIDI").into_any_element()
        });
        let midi_w = if inst { crate::kit::toggle::text_w(window, "MIDI", theme::T_MICRO) + 11.0 } else { 0.0 }; // ds-ok: the dot, its gap and the head's gap
        // The name gets the head's room first: extras that would cut it go to ··· (Swap, then Search, then A|B, then approx.).
        let approx = !inst && look.pic.as_ref().is_some_and(|p| p.approx()); // an instrument draws no effect picture
        // A|B in every card's head that has room (pick 8); the rest have it in ···.
        let wants_ab = !device && !gear && !s.kit && !all.is_empty();
        // The preset under the name counts too (its words with ‹ ▾ ›), so neither line is cut while an extra could move.
        let name_w = crate::kit::toggle::text_w(window, &shown_name(s), theme::T_XS);
        let approx_w = crate::kit::toggle::text_w(window, "approx.", theme::T_MICRO) + 12.0; // ds-ok: the chip's padding and its gap
        // An off card is grey whole (pick 7), so "Off" is the last extra: the name keeps its room before it.
        let off_w = crate::kit::toggle::text_w(window, "Off", theme::T_MICRO) + 12.0; // ds-ok: the chip's padding and its gap
        // The Look menu sits in the head (Bitwig's device toggles; the foot is gone, pick 1). The plug-in's window is
        // Live's Show/Hide Plug-In Window: always in the head, left beside the fold arrow, never moved to ··· (Leo
        // 2026-12-07), so its room comes off before the extras share what is left.
        let looked_head = cl.is_some() || s.kit;
        let window_w = if gear { 0.0 } else { WINDOW_W };
        let fits = head_extras(width - midi_w - window_w, name_w, &[(24.0, looked_head), (32.0, wants_ab), (24.0, !thin), (24.0, search && !thin), (approx_w, approx), (off_w, s.bypass)]); // ds-ok: an icon and its gap, A|B and its gap
        let (look_fits, ab_fits, swap_fits, search_fits, approx_fits, off_fits) = (fits[0], fits[1], fits[2], fits[3], fits[4], fits[5]);
        let win = (!gear).then(|| (running, self.window_open(&t.id, &s.key, cx)));
        if wants_ab && !ab_fits { self.ab_menu.insert(s.key.clone()); } else { self.ab_menu.remove(&s.key); }
        let title = self.title_bar(&t.id, &card, picked, running, approx && approx_fits, swapping, sub, thin, !swap_fits, off_fits, midi_mark, win, cx);
        // The Look menu (Auto, yours, Edit Look…) as the head's toggle, its name in the info bar.
        let look_label = match &cl { Some(c) => match self.foot_look(t, s, c) { looks::FootLook::Says(l) => Some(l), _ => None }, None if s.kit => Some("Look: Kit".to_string()), None => None };
        let title = match look_label.filter(|_| look_fits && !s.kit) {
            Some(l) => {
                let (tid, key) = (t.id.clone(), s.key.clone());
                title.child(arrow(format!("look-menu-{}", s.key), Icon::Look, 0.0, &format!("{l}: click for the Look menu (Auto, yours, Edit Look, Ask Agent for a Look…, Save Look…)"), false)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        p.open_look_menu(&tid, &key, (f32::from(ev.position.x), f32::from(ev.position.y)), cx);
                    })))
            }
            None => title,
        };
        // A/B in the head (pick 10): wide cards; a narrow card's is in its ··· menu.
        let title = if wants_ab && ab_fits {
            let on_b = self.ab.get(&s.key).is_some_and(|x| x.0);
            let (tt, ss) = (t.clone(), s.clone());
            title.child(crate::info::tip(ab_switch(format!("fx-ab-{}", s.key), on_b, false), if on_b { "Compare: B plays. Click for A (both are kept until you close the project)".to_string() } else { "Compare: A plays. Click to try B, a copy you can change".to_string() })
                .on_mouse_down(MouseButton::Left, cx.listener(move |p, _: &MouseDownEvent, _, cx| { cx.stop_propagation(); p.ab_press(&tt, &ss, cx) })))
        } else { title };
        if search && !search_fits { self.thin_search.insert(s.key.clone()); } else { self.thin_search.remove(&s.key); }
        let title = if search && search_fits {
            let (tid, key) = (t.id.clone(), s.key.clone());
            // CF: big plug-ins have search in the title bar (find any parameter, pin it).
            title.child(arrow(format!("fx-search-{}", s.key), Icon::Search, 0.0, &format!("Search every parameter of {}", shown_name(s)), false)
                .when(searching, |d| d.bg(theme::c(theme::ACCENT)))
                .on_click(cx.listener(move |p, _, w, cx| { cx.stop_propagation(); p.open_search(&tid, &key, w, cx) })))
        } else { title };
        // A status (Loading, Stopped working, Not on this Mac) takes the sound line's place, so no card grows (pick 1).
        let sound = if !text.is_empty() || in_title { None } else if device { Some(self.device_line(t, s, cx)) } else { (!gear && !s.kit).then(|| self.sound_line(t, s, cx)) };
        let (t2, k2) = (t.id.clone(), s.key.clone());
        let stopped_words = format!("{} stopped working ({text}). The track plays without it, in time. Reload makes it again from the project's settings.", shown_name(s));
        let quiet = text.is_empty();
        let badge = (!text.is_empty()).then(|| crate::info::tip(div().id(SharedString::from(format!("fx-badge-{}", s.key))), if stopped && text.starts_with("Stopped") { stopped_words } else { text.clone() }).flex().flex_none().items_center().gap(theme::sp(1.)).px(theme::sp(1.5)).py(theme::sp(0.5))
            .text_size(px(theme::T_XS)).line_height(px(crate::kit::theme::TS_LABEL.lead))
            .map(|d| if bad { d.bg(theme::c(theme::WARNING_WASH)).text_color(theme::c(theme::WARNING)) } else { d.bg(theme::c(theme::HOVER)).text_color(theme::c(theme::FG_2)) })
            .child(icon::glyph(Icon::Info, crate::kit::theme::ICON).text_color(theme::c(if bad { theme::WARNING } else { theme::FG_2 })))
            .child(div().flex_1().min_w_0().child(text))
            .children(stopped.then(|| crate::info::tip(div().id(SharedString::from(format!("fx-reload-{}", s.key))), format!("Reload: the app makes {} again from the project's settings", shown_name(s))).role(gpui::Role::Button).aria_label(SharedString::from(format!("Reload {}", shown_name(s))))
                .flex_none().underline().text_color(theme::c(theme::WARNING)).child("Reload")
                .on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.reload(&t2, &k2, cx) })))));
        let said = self.looks.said.get(&(t.id.clone(), s.key.clone())).cloned().filter(|_| self.looks.edit.as_ref().is_none_or(|e| e.key != s.key));
        // The body: gear's controls, a kit's pads, Configure, or the look's slots on the unit grid.
        // A look's body keeps 2 pt over its 3 units (the title and sound lines and the foot take the rest; the Look menu sits in the foot, Leo 2026-12-03).
        let mut body = div().id(SharedString::from(format!("fx-body-{}", s.key))).flex().flex_col().flex_1().min_w_0().px(theme::sp(1.5)).map(|d| if cl.is_some() { d.pt(theme::sp(0.5)) } else { d.py(theme::sp(1.5)) })
            // No card scrolls (Leo 2026-12-02): knobs, picture and pads are sized to fit; only Configure's list of every
            // parameter can be longer than the card.
            .map(|d| if configuring { d.overflow_y_scroll() } else { d.overflow_hidden() });
        if configuring {
            body = body.child(self.configure_body(t, s, &look, cx));
        } else if gear {
            body = body.child(self.hardware_body(t, s, cx));
            body = body.child(self.knob_rows(t, s, &look, running, false, cx));
        } else if s.kit {
            body = body.child(self.kit_body(t, s, cx));
        } else if let Some(cl) = &cl {
            // A MIDI device of no knobs still has its notes to show (pick 16).
            if all.is_empty() && !midi_dev && self.looks.ask.as_ref().is_none_or(|a| a.key != s.key) && !self.looks.running.contains_key(&(t.id.clone(), s.key.clone())) {
                let has_state = s.state.is_some() || s.state_hash.is_some();
                let word = if running { "Loading parameters…".to_string() } else if has_state { "Settings saved in the project.".to_string() } else { "No saved settings yet.".into() };
                body = body.child(div().text_size(px(theme::T_XS)).line_height(px(theme::TS_LABEL.lead)).text_color(theme::c(theme::FG_2)).child(word));
            } else {
                body = body.child(self.look_body(t, s, &all, cl, running, cx));
            }
        }
        // Measures the body's room once drawn, so Auto fills it on the next frame (a taller Detail View, more rows).
        let (room, key) = (self.room.clone(), s.key.clone());
        let measure = gpui::canvas(move |b, window, _| {
            let h = (f32::from(b.size.height) - f32::from(theme::sp(0.5))).max(0.0);
            let was = room.borrow().get(&key).copied().unwrap_or(0.0);
            if (was - h).abs() >= 1.0 { room.borrow_mut().insert(key.clone(), h); window.refresh(); }
        }, |_, _, _, _| ()).absolute().top_0().left_0().w(px(theme::LINE_W)).h_full();
        let dots = midi_dev.then(|| {
            const DOTS: usize = 8;
            let lit = held.len().min(DOTS);
            let mut col = div().w(px(METER_W)).flex_none().flex().flex_col().items_center().justify_end().gap(theme::sp(1.)).py(theme::sp(1.5)).pr(theme::sp(0.5));
            for k in 0..DOTS { col = col.child(div().size(theme::sp(1.)).rounded_full().bg(if DOTS - k <= lit { tcol } else { theme::c(theme::FILL_3) })); }
            crate::info::tip(div().id(SharedString::from(format!("fx-notes-{}", s.key))), if held.is_empty() { "Notes: a dot lights for each note it plays".to_string() } else { format!("Notes: {} now", held.len()) })
                .role(gpui::Role::Image).aria_label("Notes now").flex_none().flex().child(col)
        });
        let inner = div().relative().flex().flex_1().min_h_0().child(measure).child(body).children(dots);
        // The keyboard strip (pick 13): the notes held now in the track's color, at the body's foot.
        // A big synth's keyboard is its Macros tab's display (pick 14), so its foot keeps none.
        let synth = cl.as_ref().is_some_and(|c| c.r.pages.iter().flat_map(|p| &p.slots).any(|p| p.picture.as_deref() == Some("keys")));
        let keys = (inst && !synth).then(|| {
            let words = if held.is_empty() { "Keyboard: the notes it plays light here".to_string() } else { format!("Keyboard: {} held", held.iter().map(|p| editor_core::roll::layout::note_name(*p)).collect::<Vec<_>>().join(", ")) };
            crate::info::tip(div().id(SharedString::from(format!("fx-keys-{}", s.key))), words).role(gpui::Role::Image).aria_label("Notes held now")
                .flex_none().h(px(theme::H_CTL_XS)).mx(theme::sp(1.5)).mb(theme::sp(1.))
                .child(key_strip(held.clone(), tcol))
        });
        // A device's Ask row (pick 12): "Change with Claude…" as a field at the body's foot; a click opens the chat.
        let ask = (device && quiet).then(|| {
            let (tid, key) = (t.id.clone(), s.key.clone());
            div().flex_none().px(theme::sp(1.5)).pb(theme::sp(1.)).child(crate::info::tip(div().id(SharedString::from(format!("dev-change-{}", s.key))), format!("Change {} with Claude: a chat beside it, Claude writes its next version", shown_name(s)))
                .role(gpui::Role::Button).aria_label(SharedString::from(format!("Change {} with Claude", shown_name(s))))
                .w_full().h(px(theme::H_CTL_SM)).flex().items_center().px(theme::sp(1.)).rounded(px(theme::R2)).bg(theme::c(theme::FILL_3))
                .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("Change with Claude…")
                .on_click(cx.listener(move |p, _, _, cx| {
                    cx.stop_propagation();
                    if let Err(why) = p.change_device(&tid, &key, cx) { p.doc.update(cx, |d, _| d.last_step = Some(why)); cx.notify(); }
                })))
        });
        let foot_look = match &cl { Some(c) => Some(self.foot_look(t, s, c)), None if s.kit => Some(looks::FootLook::Says("Look: Kit".into())), None => None };
        let narrow = cl.as_ref().is_some_and(|c| c.r.w < 4.0);
        // No foot (pick 1): the Look menu and the window are in the head, latency and CPU in the Inserts list. A foot
        // shows only while a look is tried, named or edited (Back, Keep, Revert, Done).
        let busy = !matches!(foot_look, Some(looks::FootLook::Says(_)) | None);
        self.chain.feet += busy as usize;
        let foot = busy.then(|| self.foot_bar(t, s, running, total, gear, foot_look, narrow, cx));
        let _ = window;
        // Three steps (C1, Leo 2026-12-04): a card a step lighter than the panel, its blocks a step darker, their wells black.
        div().id(SharedString::from(format!("fx-card-{}", s.key))).flex().flex_col().flex_none().w(px(width)).h_full().overflow_hidden()
            .bg(theme::c(if cl.is_some() { theme::FILL_2_TWICE_SOLID } else { theme::FILL_2 }))
            .when(bad, |d| d.border_1().border_color(theme::c(theme::WARNING)))
            // Off (pick 7): the whole card grey, as Pro Tools and Live show a bypassed insert; its body dims too.
            .when(s.bypass, |d| d.opacity(theme::O_DIM))
            .child(title)
            .children(sound)
            .children(badge)
            .children(said.map(|w| div().px(px(theme::INSET_CARD)).py(theme::sp(0.5)).text_size(px(theme::T_XS)).text_color(theme::c(theme::WARNING)).child(w)))
            .child(inner)
            .children(keys)
            .children(ask)
            .children(foot)
            .into_any_element()
    }

    /// What a user device is (from its program, read once per settings: DEV-8): its version and who made it, and Change
    /// with Claude, which opens the Chat's box on it with Ask Agent its main button.
    pub(super) fn device_info(&mut self, s: &FxSlot, cx: &gpui::App) -> Option<std::rc::Rc<editor_core::devices::SlotInfo>> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&s.state_hash, &s.state).hash(&mut h);
        let print = h.finish();
        if let Some((p, i)) = self.dev_info.get(&s.key) { if *p == print { return i.clone(); } }
        let state = editor_core::chains::Chains::slot_state(s, self.doc.read(cx).edit.plugin_states());
        let info = state.and_then(|st| editor_core::devices::info_of_state(&st)).map(std::rc::Rc::new);
        self.dev_info.insert(s.key.clone(), (print, info.clone()));
        info
    }

    fn device_line(&mut self, t: &Track, s: &FxSlot, cx: &mut Context<Self>) -> gpui::AnyElement {
        let info = self.device_info(s, cx);
        let words = match &info {
            Some(i) if i.by.is_empty() => format!("v{}", i.version),
            Some(i) => format!("v{} · by {}", i.version, i.by),
            None => "Device · its file isn't saved here".into(),
        };
        let about = info.as_ref().map(|i| i.about.clone()).filter(|a| !a.is_empty());
        let name = shown_name(s);
        // A device that reads `sidechain`: the track it hears, a button that opens the same list as its menu.
        let side = info.as_ref().filter(|i| i.side).map(|_| {
            let from = project::edit::fx_side(s).map(str::to_string);
            let song = self.doc.read(cx).edit.song();
            let named = from.as_deref().and_then(|f| song.tracks.iter().chain(song.returns.iter()).find(|o| o.id == f)).map(|o| o.name.clone());
            let label = format!("Sidechain: {}", named.as_deref().unwrap_or("None"));
            let k = s.key.clone();
            tiny_said(format!("dev-side-{}", s.key), &label, named.is_some(), false,
                    format!("The track {name} hears as its sidechain, before that track's plug-ins, fader and mute: click to pick one"))
                .on_click(cx.listener(move |p, e: &gpui::ClickEvent, _, cx| {
                    cx.stop_propagation();
                    let at = e.position();
                    p.menu = Some((format!("{}{k}", crate::panels::devices::SIDE_MENU), (f32::from(at.x), f32::from(at.y))));
                    cx.notify();
                }))
        });
        let (map_buttons, map_lines) = self.mod_rows(t, s, info.as_ref().map(|i| i.outputs.clone()).unwrap_or_default(), cx);
        // One sound-row line (pick 12): Claude's dot, the version and who made it, then Sidechain and Map on the right
        // (pick 10). What it does is in the info bar; Change with Claude is the Ask row at the body's foot.
        let tip = about.unwrap_or_else(|| format!("{name}: {words}"));
        div().flex().flex_col().flex_none().border_b_1().border_color(crate::kit::line::edge_color()).bg(theme::c(theme::FILL_2))
            .child(div().flex().flex_wrap().items_center().gap(theme::sp(1.)).px(theme::sp(1.5)).min_h(theme::sp(5.))
                .child(crate::info::tip(div().id(SharedString::from(format!("dev-version-{}", s.key))), tip)
                    .flex().flex_1().min_w_0().items_center().gap(theme::sp(1.))
                    // Pick 14: grey, not blue (blue reads as a colour tag or as on), the "by Claude" line kept.
                    .child(div().flex_none().size(theme::sp(1.5)).rounded(px(theme::R1)).bg(theme::c(theme::FG_3)))
                    .child(div().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().text_size(px(theme::T_XS)).line_height(px(crate::panels::devices::LEAD_XS)).text_color(theme::c(theme::FG_2)).child(words)))
                .children(side)
                .children(map_buttons))
            .children(map_lines)
            .into_any_element()
    }

    /// A device's modulation outputs (DEV-13): a Map button for each (lit while its Map mode is on: a click on another
    /// plug-in's knob maps it), for the version line's row; then a line for every knob it moves, with its depth (− and +
    /// by 10 %) and Remove.
    fn mod_rows(&mut self, t: &Track, s: &FxSlot, outputs: Vec<String>, cx: &mut Context<Self>) -> (Vec<gpui::AnyElement>, Option<gpui::AnyElement>) {
        if outputs.is_empty() { return (Vec::new(), None); }
        let maps = project::edit::mod_maps(s);
        let small = |d: gpui::Div| d.text_size(px(theme::T_XS)).line_height(px(crate::kit::theme::TS_LABEL.lead));
        let mut col = div().flex().flex_col().gap(theme::sp(0.5)).px(theme::sp(1.5)).pb(theme::sp(1.));
        let mut buttons = Vec::new();
        for o in outputs {
            let lit = self.mod_map.as_ref().is_some_and(|(mt, k, x)| *mt == t.id && *k == s.key && *x == o);
            let (tid, key, out) = (t.id.clone(), s.key.clone(), o.clone());
            buttons.push(tiny_said(format!("dev-map-{}-{o}", s.key), &format!("Map {o}"), lit, false,
                    if lit { format!("Map mode: click a knob of another plug-in on {} for {o} to move it; click here to stop", t.name) } else { format!("Map {o}: then click the knobs it should move") })
                .on_click(cx.listener(move |p, _, _, cx| {
                    cx.stop_propagation();
                    p.mod_map = if lit { None } else { Some((tid.clone(), key.clone(), out.clone())) };
                    cx.notify();
                })).into_any_element());
        }
        for (i, m) in maps.iter().enumerate() {
            let Some(to) = t.fx.iter().find(|x| x.key == m.slot) else { continue };
            let pname = to.info.as_ref().and_then(|v| v.as_array()).and_then(|a| a.iter().find(|p| p["id"].as_str() == Some(m.param.as_str()))).and_then(|p| p["name"].as_str()).unwrap_or(&m.param).to_string();
            let words = format!("{} moves {} {pname} by {} %", m.output, shown_name(to), editor_core::typo::signed(m.depth * 100.0, 0));
            let step = |d: f64, label: &'static str, m: &project::edit::ModMap, cx: &mut Context<Self>| {
                let (key, m2) = (s.key.clone(), m.clone());
                let to = (m.depth + d).clamp(-1.0, 1.0);
                tiny_said(format!("dev-mod-{label}-{}-{i}", s.key), label, false, (to - m.depth).abs() < 1e-9, format!("{label}10 % of the knob's range"))
                    .on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); let (k, m) = (key.clone(), m2.clone()); p.write("Modulation Depth", cx, |e, tid| { e.set_fx_mod(tid, &k, &m.output, &m.slot, &m.param, Some(to), true); }); }))
            };
            let (key, m2) = (s.key.clone(), m.clone());
            col = col.child(div().flex().items_center().gap(theme::sp(1.))
                .child(small(div().flex_1().min_w_0().text_color(theme::c(theme::FG_2))).child(words))
                .child(step(-0.1, "−", m, cx)).child(step(0.1, "+", m, cx))
                .child(tiny_said(format!("dev-mod-rm-{}-{i}", s.key), "Remove", false, false, format!("{} stops moving {pname}", m.output))
                    .on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); let (k, m) = (key.clone(), m2.clone()); p.write("Unmap", cx, |e, tid| { e.set_fx_mod(tid, &k, &m.output, &m.slot, &m.param, None, true); }); }))));
        }
        (buttons, (!maps.is_empty()).then(|| col.into_any_element()))
    }

    /// The knobs in rows of `look.cols` (6 px between rows; a picture's 4 px under it).
    fn knob_rows(&self, t: &Track, s: &FxSlot, look: &Look, running: bool, short: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let cells: Vec<gpui::AnyElement> = look.knobs.iter().map(|k| self.knob_cell(t, s, k, short, running, cx)).collect();
        div().flex().flex_wrap().w(px(look.cols as f32 * COL_W)).gap_y(theme::sp(1.)).when(short, |d| d.mt(theme::sp(1.))).children(cells).into_any_element()
    }

    /// Whether a slot gets meters in the chain: a running plug-in, not a kit's pads or a MIDI device (notes, no level).
    /// A meter stands by the card whether it runs or not (Leo 2026-12-07, "show meters maybe as well"): an empty well
    /// until sound comes.
    pub(super) fn metered(&mut self, _t: &Track, s: &FxSlot, cx: &gpui::App) -> bool {
        !s.kit && self.device_kind(s, cx).as_deref() != Some("midi")
    }
    /// A meter in the chain between two cards: `key`'s input (`input`) or output, one bar as tall as the cards.
    pub(super) fn chain_meter(&self, track: &str, key: &str, input: bool, cx: &gpui::App) -> gpui::AnyElement {
        let name = format!("fx-meter-{}-{}", if input { "in" } else { "out" }, key);
        div().id(SharedString::from(name.clone())).debug_selector(move || name.clone())
            .flex_none().flex().justify_center().w(px(METER_W)).py(theme::sp(1.5))
            .role(gpui::Role::Image).aria_label(if input { "Level in" } else { "Level out" })
            .child(self.meter_bar(track, key, input, cx)).into_any_element()
    }
    /// One meter bar (in or out): the page's dark while nothing comes, green to −10 dB, amber to 0, red over.
    fn meter_bar(&self, track: &str, key: &str, input: bool, cx: &gpui::App) -> impl IntoElement {
        let db = self.level_of(track, key, input, cx);
        gpui::canvas(|_, _, _| (), move |b, _, window, _| {
            // A well darker than the page, so the meter shows while nothing plays.
            window.paint_quad(gpui::fill(b, theme::c(theme::FILL_3_SOLID)));
            let Some(db) = db else { return };
            let (x, y0, w, h) = (b.origin.x, f32::from(b.origin.y), b.size.width, f32::from(b.size.height));
            let y = |d: f32| y0 + h - ((d.min(3.0) + 60.0) / 63.0) * h;
            for (from, to, col) in [(-60.0, -10.0, theme::LEVEL), (-10.0, 0.0, theme::WARNING), (0.0, 3.0, theme::DANGER)] {
                if db <= from { continue; }
                let top = y(db.min(to));
                window.paint_quad(gpui::fill(gpui::Bounds::new(gpui::point(x, px(top)), gpui::size(w, px(y(from) - top))), theme::c(col)));
            }
        }).w(px(3.0)).h_full() // ds-ok: the web's own leading and offsets here
    }

    /// The foot: Plug-in Window (a glyph on a card under 4 units), then where the card's look comes from and its latency
    /// and CPU while it plays, else the parameter count; Back and Keep while a look is tried, Revert and Done in Edit Look.
    #[allow(clippy::too_many_arguments)]
    fn foot_bar(&self, t: &Track, s: &FxSlot, running: bool, total: usize, gear: bool, look: Option<looks::FootLook>, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let text = self.foot(&t.id, &s.key, total, !s.bypass, cx);
        let text = if !text.is_empty() || running { text } else if s.info.is_some() || s.state.is_some() || s.state_hash.is_some() { "Saved settings".into() } else { String::new() };
        let says = match &look { Some(looks::FootLook::Says(l)) => Some(l.clone()), _ => None };
        // "Look: …" is a button that opens the Look menu (a kit's has none); latency and CPU follow it while it plays.
        let (button, text) = match says {
            // A narrow card's foot keeps the Look button whole: its latency and CPU are the wide card's.
            Some(l) if !s.kit => (Some(self.look_button(t, s, &l, false, narrow, cx)), if narrow || text.is_empty() || !running { String::new() } else { format!("· {text}") }),
            Some(l) if text.is_empty() || !running => (None, l),
            Some(l) => (None, format!("{l} · {text}")),
            None => (None, text),
        };
        let (tid, k2) = (t.id.clone(), s.key.clone());
        let busy = look.as_ref().and_then(|l| self.foot_look_el(t, s, l.clone(), narrow, cx));
        let window_button = if narrow {
            arrow(format!("fx-window-{}", s.key), Icon::Plug, 0.0, "Plug-in Window: open the plug-in's own window", !running).h(px(theme::H_CTL_XS)).w(px(theme::H_CTL_XS)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_3))
        } else { tiny(format!("fx-window-{}", s.key), "Plug-in Window", false, !running) };
        // Lighter panels P-b (Leo 2026-12-03): the line over the foot debossed, not black.
        div().relative().flex().flex_none().items_center().gap(theme::sp(1.)).h(px(theme::H_CTL_SM)).px(px(theme::INSET_CARD)).border_t_1().border_color(crate::kit::line::clear())
            .child(crate::kit::line::edge(crate::kit::line::Side::Top))
            .when(!gear && busy.is_none(), |d| d.child(window_button
                .when(running, |d| d.on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.open_window(&tid, &k2, cx) })))))
            .map(|d| match busy {
                Some(b) => d.child(b),
                None => d.child(div().flex_1()).children(button)
                    .when(!text.is_empty(), |d| d.child(div().min_w_0().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(text))),
            })
    }

    /// A card's or rack's title bar: switch, fold arrow, name (two lines), Off and approx. chips, swap and ···.
    pub(super) fn title_bar(&self, track: &str, card: &Card, picked: bool, running: bool, approx: bool, swapping: bool, sub: Option<gpui::AnyElement>, narrow: bool, no_swap: bool, show_off: bool, mark: Option<gpui::AnyElement>, window: Option<(bool, bool)>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let unit = card.unit();
        let on = card.on();
        let name = card.name().to_string();
        let drag = FxDrag { track: track.to_string(), unit: unit.clone(), name: name.clone() };
        let (c1, c2, c3, c4) = (card.clone(), card.clone(), unit.clone(), card.clone());
        let rack = matches!(card, Card::Rack { .. });
        // A narrow card leaves Swap… to its ··· menu, so its name keeps the room (Swap… is there too).
        let swap = (!rack && !narrow && !no_swap).then(|| {
            let u = unit.clone();
            arrow(format!("fx-swap-{unit}"), Icon::Swap, 0.0, &format!("Swap {name} for another plug-in"), false)
                .when(swapping, |d| d.bg(theme::c(theme::ACCENT)))
                .on_click(cx.listener(move |p, _, w, cx| {
                    cx.stop_propagation();
                    if p.pick == Some(Pick::Swap(u.clone())) { p.pick = None; cx.notify(); } else { p.configuring = None; p.open_picker(Pick::Swap(u.clone()), w, cx) }
                }))
        });
        let words = if rack { format!("Rack {name}: drag to move it · double-click to fold it · ··· for more") }
            else { format!("{name}: drag to move it (Option: copy) · double-click to fold it · ··· for more") };
        crate::info::tip(div().id(SharedString::from(format!("fx-title-{unit}"))), words)
            .flex().flex_none().items_center().gap(theme::sp(1.)).min_h(theme::sp(5.)).pr(theme::sp(0.5))
            .bg(if picked { theme::c(theme::ACCENT_PICK) } else if rack { theme::c(theme::FILL_3) } else { theme::c(theme::FILL_2) })
            .on_drag(drag, |d: &FxDrag, _, _, cx| cx.new(|_| DragGhost(d.name.clone())))
            .on_click(cx.listener(move |p, ev: &gpui::ClickEvent, _, cx| if ev.click_count() == 2 { p.fold(&c4, cx) }))
            .child(dev_switch(format!("fx-on-{unit}"), on, &name, !running && !rack).on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.toggle(&c1, cx) })))
            .child(arrow(format!("fx-fold-{unit}"), Icon::Chevron, 0.0, &format!("Fold {name}"), false).w(theme::sp(4.))
                .on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.fold(&c2, cx) })))
            // Live's Show/Hide Plug-In Window (the wrench by the fold arrow): lit while the window is open, the next
            // click hides it (Pro Tools' toggle, Leo 2026-12-03); grey until the plug-in runs.
            .children(window.map(|(running, open)| {
                let (tid, k) = (track.to_string(), unit.clone());
                window_button(&unit, &name, running, open)
                    .when(running, |d| d.on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.open_window(&tid, &k, cx) })))
            }))
            // The name keeps one line ending in "…" (design-system rule 7), so the head is one row (pick 1) and stays
            // that tall when "Off" or "approx." comes into it.
            .map(|d| match sub {
                Some(sub) => d.child(div().flex_1().min_w_0().flex().flex_col().py(px(theme::LINE_W))
                    .child(div().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().text_size(px(theme::T_XS)).line_height(px(crate::panels::devices::LEAD_XS)).font_weight(FontWeight::NORMAL).child(name.clone()))
                    .child(div().ml(-theme::sp(1.)).child(sub))),
                None => d.child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().text_size(px(theme::T_XS)).line_height(px(crate::panels::devices::LEAD_XS)).font_weight(FontWeight::NORMAL).py(theme::sp(0.5)).child(name.clone())),
            })
            .children(mark)
            // "Off" only where it fits beside the whole name: a narrow off card says it by its grey and its power glyph.
            .when(!on && show_off, |d| d.child(chip("Off")))
            .when(approx, |d| d.child(chip("approx.")))
            .children(swap)
            .child(arrow(format!("fx-more-{unit}"), Icon::Dots, 0.0, &format!("More for {name}"), false).on_mouse_down(MouseButton::Left, cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                p.menu = Some((c3.clone(), (f32::from(ev.position.x), f32::from(ev.position.y))));
                cx.notify();
            })))
    }

    /// A folded device or rack (TrackView.tsx Strip): its switch, an arrow that opens it, and its name (and preset)
    /// written bottom to top, wrapping to a second line. A double-click opens it too.
    pub(super) fn strip(&self, card: &Card, preset: Option<String>, picked: bool, window: &mut Window, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let unit = card.unit();
        let rack = matches!(card, Card::Rack { .. });
        let (c1, c2, c3) = (card.clone(), card.clone(), card.clone());
        let name = card.name().to_string();
        let lines = glyph::wrap(&name, STRIP_ROOM, usize::MAX, false, |s| text_w(window, s, theme::T_XS));
        let more = preset.as_ref().map(|p| glyph::wrap(&format!("· {p}"), STRIP_ROOM, usize::MAX, false, |s| text_w(window, s, theme::T_XS))).unwrap_or_default();
        let n = (lines.len() + more.len()).max(1) as f32;
        let w = (STRIP_LEAD * n + 6.0).max(STRIP_W);
        let on = card.on();
        let (nl, ml) = (lines.clone(), more.clone());
        let words = format!("{name}{}: folded. Double-click or click the arrow to open it.", preset.as_ref().map_or(String::new(), |p| format!(" · {p}")));
        crate::info::tip(div().id(SharedString::from(format!("fx-strip-{unit}"))), words).role(gpui::Role::Group).aria_label(SharedString::from(format!("{name}, folded")))
            .flex().flex_col().items_center().gap(theme::sp(0.5)).flex_none().w(px(w)).h_full().py(theme::sp(0.5))
            .bg(if picked { theme::c(theme::ACCENT_PICK) } else if rack { theme::c(theme::FILL_3) } else { theme::c(theme::FILL_2) })
            .on_click(cx.listener(move |p, ev: &gpui::ClickEvent, _, cx| if ev.click_count() == 2 { p.fold(&c3, cx) }))
            .child(dev_switch(format!("fx-on-{unit}"), on, &name, false).on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.toggle(&c1, cx) })))
            .child(arrow(format!("fx-open-{unit}"), Icon::Chevron, -90.0, &format!("Open {name}"), false).h(theme::sp(4.))
                .on_click(cx.listener(move |p, _, _, cx| { cx.stop_propagation(); p.fold(&c2, cx) })))
            .child(gpui::canvas(|_, _, _| (), move |b, _, window, cx| {
                let left = gpui::Bounds::new(b.origin, gpui::size(px(STRIP_LEAD * nl.len() as f32), b.size.height));
                glyph::paint_vertical(window, cx, left, &nl, theme::T_XS, STRIP_LEAD, theme::c(if on { theme::FG } else { theme::FG_2 }));
                let right = gpui::Bounds::new(gpui::point(b.origin.x + px(STRIP_LEAD * nl.len() as f32), b.origin.y), gpui::size(px(STRIP_LEAD * ml.len() as f32), b.size.height));
                glyph::paint_vertical(window, cx, right, &ml, theme::T_XS, STRIP_LEAD, theme::c(theme::FG_2));
            }).w(px(STRIP_LEAD * n)).flex_1().min_h_0())
    }

    /// Pick 17: where notes become sound, a 22 pt column between the last MIDI device and the instrument, "notes →
    /// sound" written bottom to top between two lines.
    pub(crate) fn notes_mark(&self, window: &mut Window) -> gpui::AnyElement {
        const WORDS: &str = "notes → sound";
        let h = text_w(window, WORDS, theme::T_XS) + 4.0; // ds-ok: the words' room
        let lines = vec![WORDS.to_string()];
        let line = || div().w(px(theme::LINE_W)).flex_1().bg(theme::c(theme::LINE_OUTLINE));
        crate::info::tip(div().id("fx-notes-to-sound"), "Notes become sound here: MIDI devices play into the instrument, effects take its sound")
            .role(gpui::Role::Image).aria_label("Notes become sound here")
            .flex_none().w(px(22.0)).h_full().py(theme::sp(2.)).flex().flex_col().items_center().gap(theme::sp(1.)) // ds-ok: the mark's 22 pt, as the mockup
            .child(line())
            .child(gpui::canvas(|_, _, _| (), move |b, _, window, cx| {
                glyph::paint_vertical(window, cx, b, &lines, theme::T_XS, 16.0, theme::c(theme::FG_2)); // ds-ok: one line's room
            }).flex_none().w(px(16.0)).h(px(h))) // ds-ok: one line's room
            .child(line())
            .into_any_element()
    }

}

/// Compare's A|B switch, the same on every card and a rack (pick 8): the side playing lit.
pub(crate) fn ab_switch(id: String, on_b: bool, off: bool) -> gpui::Stateful<gpui::Div> {
    div().id(SharedString::from(id)).role(gpui::Role::Button).aria_label(SharedString::from(format!("Compare {}", if on_b { "B" } else { "A" })))
        .flex_none().h(px(theme::H_CTL_XS)).flex().items_center().gap(px(theme::LINE_W)).p(px(theme::LINE_W)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_2))
        .text_size(px(theme::T_MICRO)).when(off, |d| d.opacity(theme::O_DISABLED))
        .child(div().px(theme::sp(0.5)).rounded(px(theme::R1)).when(!on_b, |d| d.bg(theme::c(theme::FILL_4))).text_color(theme::c(if on_b { theme::FG_2 } else { theme::WHITE })).child("A"))
        .child(div().px(theme::sp(0.5)).rounded(px(theme::R1)).when(on_b, |d| d.bg(theme::c(theme::FILL_4))).text_color(theme::c(if on_b { theme::WHITE } else { theme::FG_2 })).child("B"))
}

/// Paints a picture's marks at (ox, oy) in the tokens' colors.
fn paint_marks(window: &mut Window, cx: &mut gpui::App, ox: f32, oy: f32, marks: &[pic::Mark], lit: gpui::Hsla) {
    use gpui::{PathBuilder, point};
    let ink = |i: pic::Ink, a: f32| {
        let mut c = match i {
            pic::Ink::Curve => lit, pic::Ink::Grid => theme::c(theme::LINE_GRID_WELL), pic::Ink::Text => theme::c(theme::FG_2),
            pic::Ink::Dot => theme::c(theme::FG), pic::Ink::Disp => theme::c(theme::PAGE), pic::Ink::Mark => theme::c(theme::WARNING),
        };
        c.a *= a;
        c
    };
    let at = |(x, y): (f32, f32)| point(px(ox + x), px(oy + y));
    let stroke = |window: &mut Window, pts: &[(f32, f32)], w: f32, col: gpui::Hsla| {
        if pts.len() < 2 { return; }
        let mut pb = PathBuilder::stroke(px(w));
        pb.move_to(at(pts[0]));
        for p in &pts[1..] { pb.line_to(at(*p)); }
        if let Ok(p) = pb.build() { window.paint_path(p, col); }
    };
    for m in marks {
        match m {
            pic::Mark::Line { pts, w, ink: i, alpha, dash } => {
                if *dash {
                    // 2 on, 3 off along each segment
                    for s in pts.windows(2) {
                        let (dx, dy) = (s[1].0 - s[0].0, s[1].1 - s[0].1);
                        let len = (dx * dx + dy * dy).sqrt();
                        let mut d = 0.0;
                        while d < len {
                            let e = (d + 2.0).min(len);
                            stroke(window, &[(s[0].0 + dx * d / len, s[0].1 + dy * d / len), (s[0].0 + dx * e / len, s[0].1 + dy * e / len)], *w, ink(*i, *alpha));
                            d += 5.0;
                        }
                    }
                } else { stroke(window, pts, *w, ink(*i, *alpha)); }
            }
            pic::Mark::Fill { pts, ink: i, alpha } => {
                if pts.len() < 3 { continue; }
                let mut pb = PathBuilder::fill();
                pb.move_to(at(pts[0]));
                for p in &pts[1..] { pb.line_to(at(*p)); }
                pb.close();
                if let Ok(p) = pb.build() { window.paint_path(p, ink(*i, *alpha)); }
            }
            pic::Mark::Dot { x, y, r, ink: i, ring } => {
                let circle: Vec<(f32, f32)> = (0..20).map(|k| { let a = k as f32 / 20.0 * std::f32::consts::TAU; (x + r * a.cos(), y + r * a.sin()) }).collect();
                let mut pb = PathBuilder::fill();
                pb.move_to(at(circle[0]));
                for p in &circle[1..] { pb.line_to(at(*p)); }
                pb.close();
                if let Ok(p) = pb.build() { window.paint_path(p, ink(*i, 1.0)); }
                if let Some(rg) = ring { let mut c = circle.clone(); c.push(c[0]); stroke(window, &c, 1.5, ink(*rg, 1.0)); }
            }
            pic::Mark::Text { x, y, s, size, ink: i, right } => {
                // `y` is the baseline: the line's top sits about a size above it.
                crate::kit::toggle::text(window, cx, s, ox + x, oy + y - size * 0.95, *size, ink(*i, 1.0), if *right { gpui::TextAlign::Right } else { gpui::TextAlign::Left });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pick 7 on a narrow card (coordinator, from the built shots: Pro-L 2 off read "Pr…"): the extras go, "Off" first,
    /// before the name is cut.
    #[test]
    fn a_narrow_off_card_keeps_its_whole_name() {
        let name_w = 38.0; // "Pro-L 2" at T_XS
        let width = 132.0; // ds-ok: a narrow card in a test
        // look, A|B, swap, search, approx, Off (the window button is no extra: its room comes off first)
        let fits = head_extras(width - WINDOW_W, name_w, &[(24.0, true), (32.0, true), (24.0, true), (24.0, false), (0.0, false), (30.0, true)]);
        assert!(!fits[5], "no Off chip on a card this narrow");
        let kept: f32 = [24.0, 32.0, 24.0, 24.0, 0.0, 30.0].iter().zip(&fits).filter(|(_, k)| **k).map(|(w, _)| w).sum();
        assert!(HEAD_FIXED + WINDOW_W + name_w + kept <= width, "the name keeps its room beside the window button: {fits:?}");
        // A wide card has room for all of it.
        assert!(head_extras(400.0 - WINDOW_W, name_w, &[(24.0, true), (32.0, true), (24.0, true), (24.0, false), (0.0, false), (30.0, true)])[5]);
    }
    #[test]
    fn a_long_name_keeps_the_head_and_extras_go_to_the_menu_in_order() {
        let ex = [(24.0, true), (24.0, true), (32.0, true), (40.0, false)];
        // A wide card: everything fits beside the name.
        assert_eq!(head_extras(400.0, 80.0, &ex), vec![true, true, true, false]);
        // Three units (183 pt) and "ValhallaRoom" (~75 pt): Swap and Search give way, A|B stays.
        assert_eq!(head_extras(183.0, 75.0, &ex), vec![false, false, true, false]);
        // No room at all: every extra goes to ···, the name keeps what is left.
        assert_eq!(head_extras(120.0, 75.0, &ex), vec![false, false, false, false]);
    }

    /// Leo 2026-12-07 ("where is open plugin window icon"): Live's Show/Hide Plug-In Window is always in the head; the
    /// info bar says what a click does now, and that it opens only once the plug-in runs.
    #[test]
    fn the_window_button_says_show_hide_or_waits_for_the_plug_in() {
        assert_eq!(window_words("H-Delay", true, false), "Show Plug-in Window: open H-Delay's own window");
        assert!(window_words("H-Delay", true, true).starts_with("Hide Plug-in Window"));
        assert!(window_words("H-Delay", false, false).contains("once it runs"));
        // Its room is kept before the extras share the rest: a card too narrow for any extra still has it.
        let name_w = 75.0;
        assert_eq!(head_extras(183.0 - WINDOW_W, name_w, &[(24.0, true), (32.0, true)]), vec![false, false], "Look and A|B go to ···");
        assert!(HEAD_FIXED + WINDOW_W + name_w <= 183.0);
    }

    #[test]
    fn the_keyboard_strip_spans_c2_to_c5_and_widens_by_octaves_for_held_notes() {
        let set = |v: &[i64]| v.iter().copied().collect::<std::collections::BTreeSet<i64>>();
        assert_eq!(strip_keys(&set(&[])), (48, 84));
        assert_eq!(strip_keys(&set(&[60, 64, 67])), (48, 84));
        assert_eq!(strip_keys(&set(&[28, 100])), (24, 108));
        assert!(is_black(61) && !is_black(60) && is_black(70) && !is_black(71));
    }

    #[test]
    fn cards_are_as_wide_as_their_knobs() {
        assert_eq!(cols(false, false, false, false, 1), 3);
        assert_eq!(cols(false, false, false, false, 9), 4);
        assert_eq!(cols(false, true, false, false, 1), 4);
        assert_eq!(cols(true, false, false, false, 1), 9);
        assert_eq!(card_w(3, false), 180.0);
        assert_eq!(card_w(4, true), 239.0);
    }
}
