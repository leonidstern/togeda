//! Track actions on the headers (web Headers.tsx, main.tsx `toggleInactive`, the track menu's
//! Rename Track, Timebase and Record Enable): a double-click on the name types a new one in place, the chips under
//! it say Inactive and Time, the round button arms the track, and the header's right-click menu has the
//! shared switches. Where the web acts on the selected tracks when the clicked one is among them, so do these.
use super::{Timeline, header_w};
use crate::header::{self, Head, Hit};
use crate::mixer;
use crate::kit::field::{FieldEvent, TextField};
use crate::kit::menu::MenuItem;
use crate::kit::access::{self, Kind, Nudge, Spot};
use gpui::{prelude::*, px, App, Context, Entity, WeakEntity, Window};

/// A track's name being typed in place, over its header.
pub struct HeadNaming { pub track: String, pub x: f32, pub field: Entity<TextField>, /** a clip's name bar instead: its id and the field's width */ pub clip: Option<(String, f32)> }

/// A volume or pan box being typed in place (web ScrubField): Return keeps a value it understands, Esc leaves it.
pub struct BoxTyping { pub track: String, pub pan: bool, pub field: Entity<TextField> }

/// What an accessible header control does (the same handlers a click on the painted one runs).
#[derive(Clone, Debug, PartialEq)]
pub enum Act { Select(String), Mute(String), Solo(String), Arm(String), Box { id: String, pan: bool } }

/// The accessible controls of one header whose top is `top` (canvas y) and height `h`: the name, Mute (the number),
/// Solo, Record Enable, and the volume and pan boxes where the header is tall enough to show them. Main has only its
/// volume. Ids are `header-<part>-<track id>`; the rectangles are the ones the painter draws and the hit test reads.
pub fn head_spots(id: &str, name: &str, head: &Head, vol: f64, pan: f64, top: f32, h: f32) -> Vec<(Spot, Act)> {
    let r = |p: (f32, f32, f32, f32)| (p.0, top + p.1, p.2, p.3);
    let main = id == mixer::MAIN_ID;
    let mut v = vec![];
    if main {
        v.push((Spot::new("header-name-main", "Main", Kind::Button, (header::BODY_X, top + header::NAME_DY.0, header::body_r() - header::BODY_X, header::NAME_DY.1)), Act::Select(id.into())));
    } else {
        v.push((Spot::new(format!("header-name-{id}"), name, Kind::Button, (header::BODY_X, top + header::NAME_DY.0, header::body_r() - header::BODY_X - if head.can_arm { 28.0 } else { 0.0 }, header::NAME_DY.1)), Act::Select(id.into())));
        v.push((Spot::new(format!("header-mute-{id}"), format!("Mute {name}"), Kind::Toggle(head.mute), r(header::mute())), Act::Mute(id.into())));
        v.push((Spot::new(format!("header-solo-{id}"), format!("Solo {name}"), Kind::Toggle(head.solo), r(header::solo())), Act::Solo(id.into())));
        if head.can_arm { v.push((Spot::new(format!("header-arm-{id}"), format!("Record Enable {name}"), Kind::Toggle(head.armed), r(header::arm())), Act::Arm(id.into()))); }
    }
    if h >= header::BOXES_MIN_H {
        let who = if main { "Main".to_string() } else { name.to_string() };
        let slider = |text: String, now: f64, min: f64, max: f64| Kind::Slider { text, now, min, max };
        v.push((Spot::new(format!("header-volume-{id}"), format!("{who} volume"), slider(access::vol_words(vol), vol, mixer::values::VOL_MIN, mixer::values::VOL_MAX), r(header::vol())), Act::Box { id: id.into(), pan: false }));
        if !main && !head.vca { v.push((Spot::new(format!("header-pan-{id}"), format!("{who} pan"), slider(access::pan_words(pan), pan, -1.0, 1.0), r(header::pan())), Act::Box { id: id.into(), pan: true })); }
    }
    v
}

/// The top (from the header's top) of a header's Output (`input` false) or Input row as last painted.
fn dy_of(p: &std::sync::Mutex<std::collections::HashMap<String, header::Painted>>, id: &str, input: bool) -> f32 {
    p.lock().unwrap().get(id).and_then(|p| if input { p.io.inp } else { p.io.out }).unwrap_or(header::NAME_DY.0 + header::ROW)
}

/// A menu item's action; the menu closes after it.
fn act(me: &WeakEntity<Timeline>, f: impl Fn(&mut Timeline, &mut Context<Timeline>) + 'static) -> impl Fn(&mut Window, &mut App) + 'static {
    let me = me.clone();
    move |_, cx| { me.update(cx, |t, cx| { t.ctx_menu = None; f(t, cx); cx.notify(); }).ok(); }
}

impl Timeline {
    /// The clicked track, or the selected tracks when it is one of them.
    pub(super) fn picked(&self, id: &str, cx: &App) -> Vec<String> {
        let sel = self.doc.as_ref().map(|d| d.read(cx).selected_tracks()).unwrap_or_default();
        if sel.len() > 1 && sel.iter().any(|s| s == id) { sel } else { vec![id.to_string()] }
    }
    pub(super) fn track_name(&self, id: &str, cx: &App) -> String {
        self.doc.as_ref().and_then(|d| d.read(cx).song.tracks.iter().find(|t| t.id == id).map(|t| t.name.clone())).unwrap_or_else(|| "The track".into())
    }
    /// What the header of track `id` shows besides its name.
    /// The tracks whose header and lane are lit: the picked tracks and, as in Live, every track holding a selected clip
    /// (a selected clip keeps its own colors, so Select All or Shift-clicks across tracks show on their lanes).
    pub(in crate::app) fn lit_tracks(&self, cx: &App) -> Vec<String> {
        let mut lit = self.doc.as_ref().map_or(Vec::new(), |d| d.read(cx).selected_tracks());
        for t in &self.data.project.tracks {
            if !lit.contains(&t.id) && self.holds_selected_clip(t) { lit.push(t.id.clone()); }
        }
        lit
    }

    pub(in crate::app) fn holds_selected_clip(&self, t: &project::Track) -> bool { t.clips.iter().any(|c| self.sel.contains(&c.id)) }

    pub(in crate::app) fn head_of(&self, id: &str, cx: &App) -> Head {
        let Some(doc) = &self.doc else { return Head::default() };
        let song = &doc.read(cx).song;
        let Some(t) = song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == id) else { return Head::default() };
        // The groups it sits in, outermost first.
        let mut groups = vec![];
        let mut up = t.parent.clone();
        while let Some(p) = up {
            let Some(g) = song.tracks.iter().find(|x| x.id == p) else { break };
            groups.insert(0, project::PALETTE[g.color.rem_euclid(12) as usize]); // the doc keeps an index, the header paints RGB
            up = g.parent.clone();
            if groups.len() > 16 { break; }
        }
        let members = if t.vca { Some((true, song.tracks.iter().filter(|x| x.vca_of.as_deref() == Some(id)).count())) }
            else if t.group { Some((false, song.tracks.iter().filter(|x| x.parent.as_deref() == Some(id)).count())) } else { None };
        Head {
            midi: t.midi, takes: t.lanes.len(), take: header::take_word(song, t), members, vca: t.vca, groups, safe: t.safe,
            safe_how: None, // the info bar's words add the key set's (timeline.rs)
            time: t.timebase == "time",
            off: t.off,
            armed: self.mix.read(cx).armed.as_deref() == Some(id),
            taking: (self.rec.as_ref().is_some_and(|r| r.track == id) && !self.rec_waiting())
                || self.shot_rec.as_ref().is_some_and(|(ti, ..)| self.data.project.tracks.get(*ti).is_some_and(|x| x.id == id)),
            can_arm: header::can_arm(t),
            // A return's number is its letter (Live's A, B).
            label: match song.returns.iter().position(|x| x.id == id) {
                Some(k) => editor_core::mixer::values::return_letter(k),
                None => (song.tracks.iter().position(|x| x.id == id).unwrap_or(0) + 1).to_string(),
            },
            mute: t.mute,
            solo: self.mix.read(cx).solo.contains(id),
            cue: { let m = self.mix.read(cx); m.cue_mode.then(|| m.cue.contains(id)) },
            sel: false,
            at_work: None, // set once for all headers (timeline.rs), from the agent state
            // Its plug-ins still loading after the project showed (rec 4): "Loading…" until they answer.
            status: header::status(doc.read(cx).agent.held.tracks.get(id).map(String::as_str),
                self.live().is_some_and(|l| editor_core::loader::track_loading(t, &l.chains.lock().unwrap()))),
            // The header's Output and Input choosers, as the right-click menu offers them (none on a VCA; no Input on
            // a MIDI track, a group or a return).
            output: (!t.vca && t.kind != "return").then(|| mixer::io_word(song, id, false)),
            input: (!t.midi && !t.vca && !t.group && t.kind != "return").then(|| mixer::io_word(song, id, true)),
        }
    }
    /// What a header hit at (x, dy) is, from what its paint last laid out (name and chips).
    pub(super) fn head_hit(&self, head: &Head, id: &str, x: f32, dy: f32, h: f32) -> Option<Hit> {
        let p = self.data.painted.lock().unwrap();
        let (name, chips, io) = p.get(id).map_or(((header::BODY_X, 0.0, header::NAME_DY.1), vec![], header::Io::default()), |p| (p.name, p.chips.clone(), p.io));
        header::hit(head, x, dy, h, name, &chips, io)
    }
    /// How far each header's name pushed its automation picker down (a two-line name, chips on their own line).
    /// With a group member's indent, which moves it right.
    pub(super) fn name_dys(&self) -> std::collections::HashMap<String, (f32, f32)> {
        self.data.painted.lock().unwrap().iter().map(|(k, p)| (k.clone(), (p.indent, (p.name.2 - header::NAME_DY.1).max(0.0)))).collect()
    }
    /// The accessible controls over the visible headers and Main's (see `head_spots`), invisible, in the canvas's place.
    pub(super) fn head_a11y_elements(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let Some(doc) = self.doc.clone() else { return vec![] };
        let song = doc.read(cx).song.clone();
        let (top0, bottom) = (self.view.top(), self.area.get().3);
        let mut spots = vec![];
        for (i, t) in self.data.project.tracks.iter().enumerate() {
            let (top, h) = (self.row_top(i), self.data.rows.track_h_of(i));
            if top + h < top0 || top > bottom { continue; }
            let m = self.mix.read(cx);
            // Only what shows: a row under Main's header (it stays at the bottom when the tracks don't all fit) has no
            // controls to find (VoiceOver read them, and `shots`'s `looks` found them under Main's).
            let main_y = if self.avail_h() > 0.0 { self.main_top() + top0 } else { f32::MAX };
            spots.extend(head_spots(&t.id, &t.name, &self.head_of(&t.id, cx), m.volume(&song, &t.id), m.pan(&song, &t.id), top, h)
                .into_iter().filter(|(s, _)| s.r.1 + s.r.3 <= main_y + 0.5));
        }
        if self.avail_h() > 0.0 {
            let (top, h) = (self.main_top() + top0, self.data.rows.main_h());
            spots.extend(head_spots(mixer::MAIN_ID, "Main", &Head::default(), self.mix.read(cx).volume(&song, mixer::MAIN_ID), 0.0, top, h));
        }
        // Nor what runs past the arrangement's bottom: a short window clips Main's row as it paints (monkey 2026-12-04:
        // its volume, half under Detail View, read as overlapping Warp).
        spots.retain(|(s, _)| s.r.1 + s.r.3 <= bottom + 0.5);
        spots.into_iter().map(|(s, act)| {
            let el = s.element();
            let me = cx.entity().downgrade();
            let held_doc = self.doc.as_ref().map(|d| d.downgrade());
            let el = match act {
                Act::Select(id) => access::on_click(el, move |_, cx| { me.update(cx, |t, cx| if let Some(d) = t.doc.clone() { t.head_picked = true; d.update(cx, |d, cx| d.select_track(Some(id.clone()), cx)) }).ok(); }),
                Act::Mute(id) => access::on_click(el, move |_, cx| { me.update(cx, |t, cx| { t.mute_track(&id, false, cx); cx.notify(); }).ok(); }),
                Act::Solo(id) => access::on_click(el, move |_, cx| { me.update(cx, |t, cx| { t.solo_track(&id, false, false, cx); cx.notify(); }).ok(); }),
                Act::Arm(id) => access::on_click(el, move |_, cx| { me.update(cx, |t, cx| { t.arm_track(&id, cx); cx.notify(); }).ok(); }),
                Act::Box { id, pan } => {
                    let (m2, id2) = (me.clone(), id.clone());
                    crate::panels::state::held_steps(access::on_step(el, move |n, _, cx| { m2.update(cx, |t, cx| t.box_step(&id2, pan, n, false, cx)).ok(); }), held_doc)
                        .on_key_down(move |ev, _, cx| {
                            if let Some((n, fine)) = access::nudge(ev) { cx.stop_propagation(); me.update(cx, |t, cx| t.box_step(&id, pan, n, fine, cx)).ok(); }
                        })
                }
            };
            el.into_any_element()
        }).collect()
    }
    /// A key or VoiceOver's up and down on a volume or pan box: a step (Shift finer), Home back to 0 dB or center.
    pub(super) fn box_step(&mut self, id: &str, pan: bool, n: Nudge, fine: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let m = self.mix.read(cx);
        let v0 = if pan { m.pan(&song, id) } else { m.volume(&song, id) };
        let ten = |up: bool| (0..10).fold(v0, |v, _| mixer::values::notch(pan, v, up, fine));
        let v = match n { Nudge::Up => mixer::values::notch(pan, v0, true, fine), Nudge::Down => mixer::values::notch(pan, v0, false, fine),
            Nudge::PageUp => ten(true), Nudge::PageDown => ten(false), Nudge::Home => 0.0, Nudge::End => return };
        if pan { mixer::write_pan(&doc, id, v, cx) } else { mixer::write_volume(&doc, id, v, cx) }
        cx.notify();
    }

    /// A press on a header's name (double-click renames) or Record Enable button. True when it was one of them.
    pub(super) fn head_press(&mut self, x: f32, y: f32, dbl: bool, alt: bool, cmd: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(row) = self.track_row(y) else { return false };
        let t = &self.data.project.tracks[row];
        let id = t.id.clone();
        let top = self.row_top(row);
        let h = self.data.rows.track_h_of(row);
        let hit = self.head_hit(&self.head_of(&id, cx), &id, x, y - top, h);
        // MIDI Map Mode: the number, S, volume and pan pick themselves for a controller instead of working.
        let key = match hit { Some(Hit::Vol) => Some("vol"), Some(Hit::Pan) => Some("pan"), Some(Hit::Mute) => Some("mute"), Some(Hit::Solo) => Some("solo"), _ => None };
        if let Some(k) = key.filter(|_| self.midimap.map.on) { return self.midi_map_pick(&format!("{k}:{id}"), cx); }
        match hit {
            Some(Hit::Vol) => { self.box_down(&id, false, x, y, dbl, alt, cx); true }
            Some(Hit::Pan) => { self.box_down(&id, true, x, y, dbl, alt, cx); true }
            Some(Hit::Arm) => { self.arm_track(&id, cx); true }
            Some(Hit::Chat) => { self.chat_for(&id, cx); true }
            Some(Hit::Mute) => { self.mute_track(&id, alt, cx); true }
            Some(Hit::Solo) => { self.solo_track(&id, alt, cmd, cx); true }
            Some(Hit::Name) if dbl => { self.rename_track(&id, window, cx); true }
            Some(Hit::Output) => { self.io_menu_at(&id, false, x, top + dy_of(&self.data.painted, &id, false), window, cx); true }
            Some(Hit::Input) => { self.io_menu_at(&id, true, x, top + dy_of(&self.data.painted, &id, true), window, cx); true }
            Some(Hit::Take) => {
                let dy = self.data.painted.lock().unwrap().get(&id).and_then(|p| p.io.take).unwrap_or(header::NAME_DY.0 + 2.0 * header::ROW);
                self.take_menu_at(&id, top + dy, window, cx);
                true
            }
            _ => false,
        }
    }

    /// A header's take chooser (Leo 2026-12-04, "put takes same as out, with selector"): its menu under it, as Output's.
    fn take_menu_at(&mut self, id: &str, row_y: f32, window: &mut Window, cx: &mut Context<Self>) {
        let indent = self.data.painted.lock().unwrap().get(id).map_or(0.0, |p| p.indent);
        let r = header::io_rect(indent, 0.0);
        let (ox, oy, _, _) = self.area.get();
        let at = gpui::point(px(ox + r.0), px(oy + row_y + r.3 + 2.0));
        self.open_ctx(super::timeline_menu::Ctx::Takes { track: id.to_string() }, at, r.2, window, cx);
    }

    /// A header's Output or Input chooser: its menu under it (the right-click menu's Output ▸ / Input ▸ rows).
    fn io_menu_at(&mut self, id: &str, input: bool, _x: f32, row_y: f32, window: &mut Window, cx: &mut Context<Self>) {
        let indent = self.data.painted.lock().unwrap().get(id).map_or(0.0, |p| p.indent);
        let r = header::io_rect(indent, 0.0);
        let (ox, oy, _, _) = self.area.get();
        let at = gpui::point(px(ox + r.0), px(oy + row_y + r.3 + 2.0));
        let what = super::timeline_menu::Ctx::Io { track: id.to_string(), input };
        self.open_ctx(what, at, r.2, window, cx);
    }

    /// A header's chat button or Show Chat for …: the Chat opens narrowed to the track (rec 1, 3, 4, 6).
    pub(crate) fn chat_for(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let name = doc.read(cx).song.tracks.iter().find(|t| t.id == id).map(|t| t.name.clone()).unwrap_or_default();
        let id = id.to_string();
        doc.update(cx, |d, cx| d.show_chat_for(id, name, cx));
    }

    /// The track's number (Live's activator): mutes or unmutes it for everyone, with the selected tracks and the mix
    /// group it is linked to; Option-click does every track.
    pub(super) fn mute_track(&mut self, id: &str, alt: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let Some(t) = song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == id) else { return };
        let (mute, name) = (!t.mute, t.name.clone());
        let ids: Vec<String> = if alt { song.tracks.iter().map(|t| t.id.clone()).collect() } else { mixer::targets(&song, id, &doc.read(cx).selected_tracks(), true) };
        mixer::write_mute(&doc, &ids, mute, cx);
        self.status(format!("{name} is {}.", if mute { "off (muted)" } else { "on" }));
    }
    /// S: solo for me only (Option-click: every track); the key set's Solo Safe click (Pro Tools' Cmd-click; Logic's
    /// Control-click comes as a right press, `solo_safe_right`) toggles Solo Safe for everyone instead (#919).
    pub(super) fn solo_track(&mut self, id: &str, alt: bool, cmd: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let Some(t) = song.tracks.iter().find(|t| t.id == id) else { return };
        // Cue mode (G1 of the cue options): S cues it on Cue Out; Cmd-click cues it alone, Option-click every track.
        if self.mix.read(cx).cue_mode {
            let all: Vec<String> = song.tracks.iter().map(|t| t.id.clone()).collect();
            self.mix.update(cx, |m, cx| m.toggle_cue(id, cmd, alt.then_some(all.as_slice()), cx));
            let cued = self.mix.read(cx).cue.contains(id);
            return self.status(if cued { format!("{} is cued: you hear it on Cue Out, before its fader.", t.name) } else { format!("{} is no longer cued.", t.name) });
        }
        if crate::commands::KeySet::saved().solo_safe_click(cmd, false) { return self.toggle_solo_safe(id, cx); }
        let all: Vec<String> = song.tracks.iter().map(|t| t.id.clone()).collect();
        let linked = mixer::targets(&song, id, &doc.read(cx).selected_tracks(), true);
        let set = if alt { Some(all) } else if linked.len() > 1 { Some(linked) } else { None };
        self.mix.update(cx, |m, cx| m.solo_tracks(id, set.as_deref(), alt, cx));
        self.status(format!("Solo {}: for you only.", t.name));
    }

    /// Solo Safe on `id` or off, for everyone (the header's menu, Track › Solo Safe, the set's Solo Safe click).
    pub(super) fn toggle_solo_safe(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let Some((safe, name)) = doc.read(cx).song.tracks.iter().find(|t| t.id == id && !t.vca).map(|t| (t.safe, t.name.clone())) else { return };
        mixer::write_solo_safe(&doc, id, !safe, cx);
        self.status(if safe { format!("{name} is no longer Solo Safe.") } else { format!("{name} is Solo Safe: it plays through other tracks' solo.") });
    }
    /// A right press on a header's S: in Logic's set (whose Control-click is a right press on a Mac) it toggles Solo
    /// Safe and opens no menu. True when it did.
    pub(super) fn solo_safe_right(&mut self, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        if !crate::commands::KeySet::saved().solo_safe_click(false, true) || y < self.view.top() || x >= header_w() { return false; }
        if self.mix.read(cx).cue_mode || self.in_main(y) || self.ret_at(y).is_some() || self.in_picture(y) { return false; }
        let Some(row) = self.track_row(y) else { return false };
        let id = self.data.project.tracks[row].id.clone();
        let (top, h) = (self.row_top(row), self.data.rows.track_h_of(row));
        if self.head_hit(&self.head_of(&id, cx), &id, x, y - top, h) != Some(Hit::Solo) { return false; }
        self.toggle_solo_safe(&id, cx);
        cx.notify();
        true
    }

    /// Record Enable: this person's, one track at a time; not while a take records.
    /// Record Enable Track (Live's C, Logic's Control+R): the selected track's Record Enable on or off.
    pub(super) fn arm_selected(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.doc.as_ref().and_then(|d| d.read(cx).selected_track.clone()) else { return self.status("Record Enable: select a track first") };
        self.arm_track(&id, cx);
    }
    pub(super) fn arm_track(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.rec.is_some() { return self.status("Record Enable: stop the recording first"); }
        let to = (self.mix.read(cx).armed.as_deref() != Some(id)).then(|| id.to_string());
        self.mix.update(cx, |m, cx| m.set_armed(to, cx));
    }

    /// Rename Track…: the name in a field over the header. Return keeps it, Esc leaves it.
    pub(super) fn rename_track(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.data.project.tracks.iter().position(|t| t.id == id) else { return };
        // Tab from the last row in view goes to one below it: that row comes into view, so its field shows.
        self.reveal_row(row);
        let name = self.track_name(id, cx);
        let f = cx.new(|cx| { let mut f = TextField::new("Track name", cx); f.inline(crate::kit::theme::T_XS, header::NAME_DY.1); f.tab_out = true; f.set_text(name, cx); f.select_whole(cx); f });
        // Tab keeps the name and renames the next track, Shift+Tab the one before (Logic); none there: it just keeps it.
        let from = id.to_string();
        self._subs.push(cx.subscribe_in(&f, window, move |this: &mut Self, _, ev: &crate::kit::field::TabOut, window, cx| {
            this.keep_track_name(&from, &ev.text, cx);
            this.head_naming = None;
            let rows = &this.data.project.tracks;
            let next = rows.iter().position(|t| t.id == from).and_then(|i| if ev.back { i.checked_sub(1) } else { Some(i + 1) }).and_then(|i| rows.get(i)).map(|t| t.id.clone());
            match next { Some(n) => this.rename_track(&n, window, cx), None => cx.notify() }
        }));
        let key = id.to_string();
        self._subs.push(cx.subscribe(&f, move |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => {
                    this.keep_track_name(&key, s, cx);
                    this.head_naming = None;
                }
                FieldEvent::Cancel => this.head_naming = None,
                FieldEvent::Changed(_) => return,
            }
            cx.notify();
        }));
        let x = self.data.painted.lock().unwrap().get(id).map_or(header::BODY_X, |p| p.name.0) - 3.0;
        let h = gpui::Focusable::focus_handle(f.read(cx), cx);
        window.focus(&h, cx);
        self.head_naming = Some(HeadNaming { track: id.to_string(), x, field: f, clip: None });
        cx.notify();
    }
    /// A typed track name, trimmed; empty or unchanged writes nothing.
    fn keep_track_name(&mut self, id: &str, typed: &str, cx: &mut Context<Self>) {
        let s = typed.trim().to_string();
        if s.is_empty() || s == self.track_name(id, cx) { return; }
        let k = id.to_string();
        self.write("Rename Track", cx, |e| e.set_track(&k, project::edit::TrackFields { name: Some(s), ..Default::default() }));
    }
    /// The name field in the name's own place (None when the track scrolled out of view): the same words in the same
    /// size, a box just round them up to Record Enable, as Finder and Logic rename in place.
    pub(super) fn head_naming_element(&self) -> Option<gpui::AnyElement> {
        let n = self.head_naming.as_ref()?;
        let row = self.data.project.tracks.iter().position(|t| t.id == n.track)?;
        let top = self.row_top(row);
        if top < self.view.top() || top > self.area.get().3 { return None; }
        let (ox, oy, _, _) = self.area.get();
        // A clip's name bar (Rename Clip…): the field on the bar, over the name's own words, following the bar when the
        // view scrolls sideways.
        let (x, dy, w) = match &n.clip {
            Some((id, w)) => {
                let c = self.data.project.tracks[row].clips.iter().find(|c| &c.id == id)?;
                let ax = self.view.lanes_x();
                ((ax + ((c.start_beats - self.view.x_beats) * self.view.ppb) as f32 + 1.0).max(ax) + 1.0, 1.0, *w)
            }
            None => (n.x, header::NAME_DY.0, (header::arm().0 - 2.0 - n.x).max(header_w() * 0.4)),
        };
        Some(gpui::deferred(gpui::anchored().position(gpui::point(px(ox + x), px(oy + top + dy))).child(
            gpui::div().occlude().w(px(w)).child(n.field.clone()),
        )).with_priority(crate::kit::theme::Z_POP).into_any_element())
    }

    /// Make Inactive / Make Active: no playback and no plug-ins.
    pub(super) fn make_inactive(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let ids: Vec<String> = self.picked(id, cx).into_iter().filter(|x| song.tracks.iter().chain(song.returns.iter()).any(|t| &t.id == x && (t.kind == "audio" || t.kind == "return"))).collect();
        if ids.is_empty() { return; }
        let off = !song.tracks.iter().find(|t| t.id == id).is_some_and(|t| t.off);
        let names: Vec<String> = ids.iter().map(|i| self.track_name(i, cx)).collect();
        self.write(if off { "Make Inactive" } else { "Make Active" }, cx, |e| e.set_inactive(&ids, off));
        self.status(header::inactive_said(&names, off));
    }
    /// Timebase: Bars follow the tempo, Time stays at its time. `all` sets every track.
    pub(super) fn set_timebase(&mut self, id: &str, tb: &'static str, all: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let ids: Vec<String> = if all { song.tracks.iter().map(|t| t.id.clone()).collect() } else { self.picked(id, cx) };
        let ids: Vec<String> = ids.into_iter().filter(|x| song.tracks.iter().any(|t| &t.id == x && t.kind != "return" && !t.vca)).collect();
        self.write("Timebase", cx, |e| e.set_timebase(&ids, tb));
    }

    /// Role: the picked tracks' part (None, Drums, Bass, Chords, Lead, Pad), one "Role" Undo step.
    pub(super) fn set_role(&mut self, id: &str, role: Option<&'static str>, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let ids: Vec<String> = self.picked(id, cx).into_iter().filter(|x| song.tracks.iter().any(|t| &t.id == x && t.kind == "audio" && !t.vca && !t.group)).collect();
        if ids.is_empty() { return; }
        self.write("Role", cx, |e| for x in &ids { e.set_track_role(x, role); });
    }

    /// The header menu's items for this track (Rename Track…, Timebase ▸, Make Inactive), after Track Color.
    pub(super) fn head_menu(&self, id: &str, me: &WeakEntity<Timeline>, cx: &App) -> (Vec<MenuItem>, Vec<MenuItem>) {
        let Some(t) = self.doc.as_ref().and_then(|d| d.read(cx).song.tracks.iter().find(|t| t.id == id).cloned()) else { return (vec![], vec![]) };
        let (i1, i2, i3, i4) = (t.id.clone(), t.id.clone(), t.id.clone(), t.id.clone());
        let timed = t.kind != "return" && !t.vca;
        let before = vec![MenuItem::new("Rename Track…", {
            let me = me.clone();
            move |window: &mut Window, cx: &mut App| {
                let id = i1.clone();
                me.update(cx, |tl, cx| { tl.ctx_menu = None; tl.rename_track(&id, window, cx); cx.notify(); }).ok();
            }
        })];
        let mut after = vec![];
        if timed {
            after.push(MenuItem::sub("Timebase", vec![
                MenuItem::new("Bars: Follows the Tempo", act(me, move |tl, cx| tl.set_timebase(&i2, "bars", false, cx))).checked(t.timebase == "bars"),
                MenuItem::new("Time: Stays at Its Time", act(me, move |tl, cx| tl.set_timebase(&i3, "time", false, cx))).checked(t.timebase == "time"),
                MenuItem::Divider,
                MenuItem::new("Set All Tracks to Bars", act(me, |tl, cx| tl.set_timebase("", "bars", true, cx))),
                MenuItem::new("Set All Tracks to Time", act(me, |tl, cx| tl.set_timebase("", "time", true, cx))),
            ]));
        }
        // Input (not on a MIDI track) and Output (Pro Tools' words): None by default, interface pairs as "In 1-2".
        if let Some(doc) = self.doc.as_ref().filter(|_| t.kind != "return" && !t.group) {
            let song = doc.read(cx).song.clone();
            let pairs = self.mix.read(cx).interface_pairs;
            if !t.midi && !t.vca { after.push(MenuItem::sub("Input", crate::mixer::io_menu(&song, &t.id, true, pairs, doc))); }
            if !t.vca { after.push(MenuItem::sub("Output", crate::mixer::io_menu(&song, &t.id, false, pairs, doc))); }
        }
        // Role (Leo 2026-11-28, pick 60): what the part does, for agents, the harmony check and drum names.
        if t.kind == "audio" && !t.vca && !t.group {
            after.push(MenuItem::sub("Role", header::ROLES.iter().map(|&(word, role)| {
                let id = t.id.clone();
                MenuItem::new(word, act(me, move |tl, cx| tl.set_role(&id, role, cx))).checked(t.role.as_deref() == role)
            }).collect()));
        }
        if !t.vca {
            // Solo Safe in every key set (#919: Live has no click for it, so this row is its way in).
            let i5 = t.id.clone();
            after.push(MenuItem::new("Solo Safe", act(me, move |tl, cx| tl.toggle_solo_safe(&i5, cx))).checked(t.safe));
            after.push(MenuItem::new(if t.off { "Make Active" } else { "Make Inactive" }, act(me, move |tl, cx| tl.make_inactive(&i4, cx))));
        }
        // Safe mode, one track at a time (REAPER's FX online): this track's plug-ins load, the rest stay off.
        if !t.fx.is_empty() && self.live().is_some_and(|l| l.safe_off(&t.id)) {
            let id = t.id.clone();
            after.push(MenuItem::new("Load Plug-ins on This Track", act(me, move |tl, cx| tl.safe_load(Some(id.clone()), cx))));
        }
        (before, after)
    }

    /// A double-click on a volume or pan box: its value in a field over it, selected, to type a new one ("-6", "L25", "C").
    pub(super) fn type_box(&mut self, id: &str, pan: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let m = self.mix.read(cx);
        let now = if pan { mixer::values::fmt_pan(m.pan(&song, id)) } else { mixer::values::fmt_vol(m.volume(&song, id)) };
        // In the box's own rect, its words centered as the box shows them (inputs audit 11a, Leo 2026-12-05: it grew
        // 4 pt each side and taller, and 0.0 jumped to the left).
        let r = if pan { header::pan() } else { header::vol() };
        let f = cx.new(|cx| { let mut f = TextField::new(if pan { "Pan" } else { "Volume" }, cx); f.inline(crate::kit::theme::T_XS, r.3); f.center = true; f.digits = true; f.set_text(now, cx); f.select_whole(cx); f });
        let key = id.to_string();
        self._subs.push(cx.subscribe(&f, move |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => {
                    if let Some(doc) = this.doc.clone() {
                        if pan {
                            if let Some(v) = mixer::values::parse_pan(s) { mixer::write_pan(&doc, &key, v, cx) }
                        } else if let Some(v) = mixer::values::parse_vol(s) { mixer::write_volume(&doc, &key, v, cx) }
                    }
                    this.box_typing = None;
                }
                FieldEvent::Cancel => this.box_typing = None,
                FieldEvent::Changed(_) => return,
            }
            cx.notify();
        }));
        let h = gpui::Focusable::focus_handle(f.read(cx), cx);
        window.focus(&h, cx);
        self.box_typing = Some(BoxTyping { track: id.to_string(), pan, field: f });
        cx.notify();
    }
    /// A single click on a volume or pan box picks it: the ring shows and ↑/↓ step it (Shift bigger) until Esc, a
    /// click elsewhere or the focus going, as the toolbar's tempo and the Clip View's Gain (inputs audit 13a, Leo
    /// 2026-12-05: a click picked nothing and ↑ moved the track selection instead).
    pub(super) fn box_pick(&mut self, id: &str, pan: bool, window: &mut Window, cx: &mut Context<Self>) {
        let h = match self.box_pick_focus.clone() {
            Some(h) => h,
            None => {
                let h = cx.focus_handle();
                self._subs.push(cx.on_blur(&h, window, |this, _, cx| { this.box_picked = None; cx.notify(); }));
                self.box_pick_focus = Some(h.clone());
                h
            }
        };
        self.box_picked = Some((id.to_string(), pan));
        window.focus(&h, cx);
        cx.notify();
    }
    /// ↑/↓ on the picked box: `n` steps (volume 0.1 dB, Shift 1 dB; pan 1, Shift 10).
    pub(super) fn box_pick_step(&mut self, n: i64, shift: bool, cx: &mut Context<Self>) {
        let (Some((id, pan)), Some(doc)) = (self.box_picked.clone(), self.doc.clone()) else { return };
        let song = doc.read(cx).song.clone();
        let m = self.mix.read(cx);
        let now = if pan { m.pan(&song, &id) } else { m.volume(&song, &id) };
        let next = box_stepped(now, pan, n, shift);
        if next == now { return; }
        if pan { mixer::write_pan(&doc, &id, next, cx) } else { mixer::write_volume(&doc, &id, next, cx) }
        cx.notify();
    }
    /// Esc on the picked box: the arrows go back to the timeline.
    pub(super) fn box_pick_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.box_picked = None;
        let h = self.focus.clone();
        window.focus(&h, cx);
        cx.notify();
    }
    /// The picked box's keys: a still element holding its focus, in the "ValuePick" context the toolbar's use.
    pub(super) fn box_pick_element(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        use crate::kit::value::{PickDone, PickDown, PickDownBig, PickUp, PickUpBig};
        let h = self.box_pick_focus.clone()?;
        self.box_picked.as_ref()?;
        let d = gpui::div().id("box-pick").absolute().size_0().track_focus(&h).key_context("ValuePick")
            .on_action(cx.listener(|this, _: &PickUp, _, cx| this.box_pick_step(1, false, cx)))
            .on_action(cx.listener(|this, _: &PickDown, _, cx| this.box_pick_step(-1, false, cx)))
            .on_action(cx.listener(|this, _: &PickUpBig, _, cx| this.box_pick_step(1, true, cx)))
            .on_action(cx.listener(|this, _: &PickDownBig, _, cx| this.box_pick_step(-1, true, cx)))
            .on_action(cx.listener(|this, _: &PickDone, window, cx| this.box_pick_done(window, cx)));
        Some(crate::panels::state::held_steps(d, self.doc.as_ref().map(|d| d.downgrade())).into_any_element())
    }
    /// The typed box's field over its box (None when its row scrolled out of view).
    pub(super) fn box_typing_element(&self, _cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let b = self.box_typing.as_ref()?;
        let top = if b.track == mixer::MAIN_ID { self.main_top() + self.view.top() } else {
            let row = self.data.project.tracks.iter().position(|t| t.id == b.track)?;
            self.row_top(row)
        };
        if top < self.view.top() || top > self.area.get().3 { return None; }
        let (ox, oy, _, _) = self.area.get();
        let r = if b.pan { header::pan() } else { header::vol() };
        Some(gpui::deferred(gpui::anchored().position(gpui::point(px(ox + r.0), px(oy + top + r.1))).child(
            gpui::div().occlude().w(px(r.2)).child(b.field.clone()),
        )).with_priority(crate::kit::theme::Z_POP).into_any_element())
    }
}

/// A picked box's value `n` steps on: volume by 0.1 dB (Shift 1 dB) in the fader's range, pan by 1 (Shift 10) of 50
/// each side (13a).
pub(super) fn box_stepped(v: f64, pan: bool, n: i64, shift: bool) -> f64 {
    use editor_core::mixer::values::{VOL_MAX, VOL_MIN};
    if pan { let step = if shift { 0.2 } else { 0.02 }; ((v + step * n as f64) * 50.0).round().clamp(-50.0, 50.0) / 50.0 }
    else { let step = if shift { 1.0 } else { 0.1 }; (((v + step * n as f64) * 10.0).round() / 10.0).clamp(VOL_MIN, VOL_MAX) }
}

#[cfg(test)]
mod box_pick_tests {
    /// 13a: ↑/↓ step a picked volume by 0.1 dB (Shift 1 dB) and a pan by one of 50 (Shift 10), within their ranges.
    #[test]
    fn a_picked_box_steps() {
        use super::box_stepped;
        assert_eq!(box_stepped(0.0, false, 1, false), 0.1);
        assert_eq!(box_stepped(-6.0, false, -1, true), -7.0);
        assert_eq!(box_stepped(0.0, true, 1, false), 0.02);
        assert_eq!(box_stepped(0.0, true, -1, true), -0.2);
        assert_eq!(box_stepped(1.0, true, 1, true), 1.0, "pan stops at R50");
    }
}
