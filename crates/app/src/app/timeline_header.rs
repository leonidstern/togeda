//! Track actions on the headers (web Headers.tsx, main.tsx `protectTracks`, `toggleInactive`, the track menu's
//! Rename Track, Timebase and Record Enable): a double-click on the name types a new one in place, the chips under
//! it say Protected by, Inactive and Time, the round button arms the track, and the header's right-click menu has the
//! shared switches. Where the web acts on the selected tracks when the clicked one is among them, so do these.
use super::{Timeline, HEADER_W};
use crate::header::{self, Head, Hit};
use crate::mixer;
use crate::kit::field::{FieldEvent, TextField};
use crate::kit::menu::MenuItem;
use gpui::{prelude::*, px, App, Context, Entity, WeakEntity, Window};
use project::edit::Editor;

/// A track's name being typed in place, over its header.
pub struct HeadNaming { pub track: String, pub x: f32, pub field: Entity<TextField> }

/// A volume or pan box being typed in place (web ScrubField): Return keeps a value it understands, Esc leaves it.
pub struct BoxTyping { pub track: String, pub pan: bool, pub field: Entity<TextField> }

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
    pub(super) fn head_of(&self, id: &str, cx: &App) -> Head {
        let Some(doc) = &self.doc else { return Head::default() };
        let song = &doc.read(cx).song;
        let Some(t) = song.tracks.iter().find(|t| t.id == id) else { return Head::default() };
        // The groups it sits in, outermost first.
        let mut groups = vec![];
        let mut up = t.parent.clone();
        while let Some(p) = up {
            let Some(g) = song.tracks.iter().find(|x| x.id == p) else { break };
            groups.insert(0, g.color as u32);
            up = g.parent.clone();
            if groups.len() > 16 { break; }
        }
        let members = if t.vca { Some((true, song.tracks.iter().filter(|x| x.vca_of.as_deref() == Some(id)).count())) }
            else if t.group { Some((false, song.tracks.iter().filter(|x| x.parent.as_deref() == Some(id)).count())) } else { None };
        Head {
            midi: t.midi, takes: t.lanes.len(), members, vca: t.vca, groups, safe: t.safe,
            time: t.timebase == "time",
            off: t.off,
            protect: t.protect.as_ref().and_then(|p| p["name"].as_str()).map(str::to_string),
            armed: self.mix.read(cx).armed.as_deref() == Some(id),
            can_arm: header::can_arm(t),
            label: (doc.read(cx).song.tracks.iter().position(|x| x.id == id).unwrap_or(0) + 1).to_string(),
            mute: t.mute,
            solo: self.mix.read(cx).solo.contains(id),
        }
    }
    /// What a header hit at (x, dy) is, from what its paint last laid out (name and chips).
    pub(super) fn head_hit(&self, head: &Head, id: &str, x: f32, dy: f32, h: f32) -> Option<Hit> {
        let p = self.data.painted.lock().unwrap();
        let (name, chips) = p.get(id).map_or(((header::BODY_X, 0.0, header::NAME_DY.1), vec![]), |p| (p.name, p.chips.clone()));
        header::hit(head, x, dy, h, name, &chips)
    }
    /// How far each header's name pushed its automation picker down (a two-line name, chips on their own line).
    /// With a group member's indent, which moves it right.
    pub(super) fn name_dys(&self) -> std::collections::HashMap<String, (f32, f32)> {
        self.data.painted.lock().unwrap().iter().map(|(k, p)| (k.clone(), (p.indent, (p.name.2 - header::NAME_DY.1).max(0.0)))).collect()
    }
    /// A write whose protected-track refusal is said in the info bar, as the web's toast.
    pub(super) fn write_say(&mut self, name: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut Editor)) {
        if let Some(Some(r)) = self.write(name, cx, |e| { f(e); e.refused.take() }) { self.status(header::refused_said(&r.track, &r.by)); }
    }

    /// A press on a header's name (double-click renames) or Record Enable button. True when it was one of them.
    pub(super) fn head_press(&mut self, x: f32, y: f32, dbl: bool, alt: bool, cmd: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(row) = self.track_row(y) else { return false };
        let t = &self.data.project.tracks[row];
        let id = t.id.clone();
        let top = self.row_top(row);
        let h = self.data.rows.track_h_of(row);
        match self.head_hit(&self.head_of(&id, cx), &id, x, y - top, h) {
            Some(Hit::Vol) => { self.box_down(&id, false, y, dbl, alt, cx); true }
            Some(Hit::Pan) => { self.box_down(&id, true, y, dbl, alt, cx); true }
            Some(Hit::Arm) => { self.arm_track(&id, cx); true }
            Some(Hit::Mute) => { self.mute_track(&id, alt, cx); true }
            Some(Hit::Solo) => { self.solo_track(&id, alt, cmd, cx); true }
            Some(Hit::Name) if dbl => { self.rename_track(&id, window, cx); true }
            _ => false,
        }
    }

    /// The track's number (Live's activator): mutes or unmutes it for everyone, with the selected tracks and the mix
    /// group it is linked to; Option-click does every track.
    pub(super) fn mute_track(&mut self, id: &str, alt: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let Some(t) = song.tracks.iter().find(|t| t.id == id) else { return };
        let (mute, name) = (!t.mute, t.name.clone());
        let ids: Vec<String> = if alt { song.tracks.iter().map(|t| t.id.clone()).collect() } else { mixer::targets(&song, id, &doc.read(cx).selected_tracks(), true) };
        mixer::write_mute(&doc, &ids, mute, cx);
        self.status(format!("{name} is {}.", if mute { "off (muted)" } else { "on" }));
    }
    /// S: solo for me only (Option-click: every track), Cmd-click Solo Safe for everyone.
    pub(super) fn solo_track(&mut self, id: &str, alt: bool, cmd: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let Some(t) = song.tracks.iter().find(|t| t.id == id) else { return };
        if cmd {
            mixer::write_solo_safe(&doc, id, !t.safe, cx);
            return self.status(format!("Solo safe {} for {}.", if t.safe { "off" } else { "on" }, t.name));
        }
        let all: Vec<String> = song.tracks.iter().map(|t| t.id.clone()).collect();
        let linked = mixer::targets(&song, id, &doc.read(cx).selected_tracks(), true);
        let set = if alt { Some(all) } else if linked.len() > 1 { Some(linked) } else { None };
        self.mix.update(cx, |m, cx| m.solo_tracks(id, set.as_deref(), alt, cx));
        self.status(format!("Solo {}: for you only.", t.name));
    }

    /// Record Enable: this person's, one track at a time; not while a take records.
    pub(super) fn arm_track(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.rec.is_some() { return self.status("Record Enable: stop the recording first"); }
        let to = (self.mix.read(cx).armed.as_deref() != Some(id)).then(|| id.to_string());
        self.mix.update(cx, |m, cx| m.set_armed(to, cx));
    }

    /// Rename Track…: the name in a field over the header. Return keeps it, Esc leaves it.
    pub(super) fn rename_track(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.data.project.tracks.iter().any(|t| t.id == id) { return; }
        let name = self.track_name(id, cx);
        let f = cx.new(|cx| { let mut f = TextField::new("Track name", cx); f.set_text(name, cx); f.select_whole(cx); f });
        let key = id.to_string();
        self._subs.push(cx.subscribe(&f, move |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => {
                    let s = s.trim().to_string();
                    if !s.is_empty() {
                        let k = key.clone();
                        this.write_say("Rename Track", cx, |e| e.set_track(&k, project::edit::TrackFields { name: Some(s), ..Default::default() }));
                    }
                    this.head_naming = None;
                }
                FieldEvent::Cancel => this.head_naming = None,
                FieldEvent::Changed(_) => return,
            }
            cx.notify();
        }));
        let x = self.data.painted.lock().unwrap().get(id).map_or(header::BODY_X, |p| p.name.0) - 4.0;
        let h = gpui::Focusable::focus_handle(f.read(cx), cx);
        window.focus(&h, cx);
        self.head_naming = Some(HeadNaming { track: id.to_string(), x, field: f });
        cx.notify();
    }
    /// The name field over its header (None when the track scrolled out of view).
    pub(super) fn head_naming_element(&self) -> Option<gpui::AnyElement> {
        let n = self.head_naming.as_ref()?;
        let row = self.data.project.tracks.iter().position(|t| t.id == n.track)?;
        let top = self.row_top(row);
        if top < self.view.top() || top > self.area.get().3 { return None; }
        let (ox, oy, _, _) = self.area.get();
        Some(gpui::deferred(gpui::anchored().position(gpui::point(px(ox + n.x), px(oy + top + 3.0))).child(
            gpui::div().occlude().w(px(HEADER_W * 0.5)).child(n.field.clone()),
        )).with_priority(1).into_any_element())
    }

    /// Protect Track / Unprotect Track on the track or the selected tracks with it: shared, one Undo step.
    pub(super) fn protect_tracks(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let ids: Vec<String> = self.picked(id, cx).into_iter().filter(|x| song.tracks.iter().any(|t| &t.id == x && !t.group && !t.vca)).collect();
        if ids.is_empty() { return; }
        let was = song.tracks.iter().find(|t| t.id == id).and_then(|t| t.protect.clone());
        let on = was.is_none();
        let who = doc.read(cx).editor().user.clone();
        let names: Vec<String> = ids.iter().map(|i| self.track_name(i, cx)).collect();
        self.write(if on { "Protect Track" } else { "Unprotect Track" }, cx, |e| e.set_protected(&ids, on, &who));
        let by = was.as_ref().and_then(|p| p["name"].as_str()).map(str::to_string);
        self.status(header::protect_said(&names, on, by.as_deref(), &who));
    }
    /// Make Inactive / Make Active: no playback and no plug-ins, for everyone.
    pub(super) fn make_inactive(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let ids: Vec<String> = self.picked(id, cx).into_iter().filter(|x| song.tracks.iter().chain(song.returns.iter()).any(|t| &t.id == x && (t.kind == "audio" || t.kind == "return"))).collect();
        if ids.is_empty() { return; }
        let off = !song.tracks.iter().find(|t| t.id == id).is_some_and(|t| t.off);
        let names: Vec<String> = ids.iter().map(|i| self.track_name(i, cx)).collect();
        self.write_say(if off { "Make Inactive" } else { "Make Active" }, cx, |e| e.set_inactive(&ids, off));
        self.status(header::inactive_said(&names, off));
    }
    /// Timebase: Bars follow the tempo, Time stays at its time. `all` sets every track.
    pub(super) fn set_timebase(&mut self, id: &str, tb: &'static str, all: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let ids: Vec<String> = if all { song.tracks.iter().map(|t| t.id.clone()).collect() } else { self.picked(id, cx) };
        let ids: Vec<String> = ids.into_iter().filter(|x| song.tracks.iter().any(|t| &t.id == x && t.kind != "return" && !t.vca)).collect();
        self.write_say("Timebase", cx, |e| e.set_timebase(&ids, tb));
    }

    /// Role: the picked tracks' part (None, Drums, Bass, Chords, Lead, Pad), one "Role" Undo step.
    pub(super) fn set_role(&mut self, id: &str, role: Option<&'static str>, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let ids: Vec<String> = self.picked(id, cx).into_iter().filter(|x| song.tracks.iter().any(|t| &t.id == x && t.kind == "audio" && !t.vca && !t.group)).collect();
        if ids.is_empty() { return; }
        self.write_say("Role", cx, |e| for x in &ids { e.set_track_role(x, role); });
    }

    /// The header menu's items for this track (Rename Track…, Timebase ▸, Make Inactive, Protect Track), after Track Color.
    pub(super) fn head_menu(&self, id: &str, me: &WeakEntity<Timeline>, cx: &App) -> (Vec<MenuItem>, Vec<MenuItem>) {
        let Some(t) = self.doc.as_ref().and_then(|d| d.read(cx).song.tracks.iter().find(|t| t.id == id).cloned()) else { return (vec![], vec![]) };
        let (i1, i2, i3, i4, i5) = (t.id.clone(), t.id.clone(), t.id.clone(), t.id.clone(), t.id.clone());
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
            after.push(MenuItem::new(if t.off { "Make Active" } else { "Make Inactive" }, act(me, move |tl, cx| tl.make_inactive(&i4, cx))));
        }
        if !t.group && !t.vca {
            after.push(MenuItem::new("Protect Track", act(me, move |tl, cx| tl.protect_tracks(&i5, cx))).checked(t.protect.is_some()));
        }
        (before, after)
    }

    /// A click on a volume or pan box: its value in a field over it, selected, to type a new one ("-6", "L25", "C").
    pub(super) fn type_box(&mut self, id: &str, pan: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let m = self.mix.read(cx);
        let now = if pan { mixer::values::fmt_pan(m.pan(&song, id)) } else { mixer::values::fmt_vol(m.volume(&song, id)) };
        let f = cx.new(|cx| { let mut f = TextField::new(if pan { "Pan" } else { "Volume" }, cx); f.set_text(now, cx); f.select_whole(cx); f });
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
    /// The typed box's field over its box (None when its row scrolled out of view).
    pub(super) fn box_typing_element(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let b = self.box_typing.as_ref()?;
        let top = if b.track == mixer::MAIN_ID { self.main_top() + self.view.top() } else {
            let row = self.data.project.tracks.iter().position(|t| t.id == b.track)?;
            self.row_top(row)
        };
        if top < self.view.top() || top > self.area.get().3 { return None; }
        let (ox, oy, _, _) = self.area.get();
        let r = if b.pan { header::PAN } else { header::VOL };
        Some(gpui::deferred(gpui::anchored().position(gpui::point(px(ox + r.0 - 4.0), px(oy + top + r.1 - 3.0))).child(
            // The first click of a double-click opened this field: the second still resets (0 dB, center).
            gpui::div().occlude().w(px(r.2 + 8.0)).child(b.field.clone())
                .capture_any_mouse_down(cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                    if ev.click_count < 2 { return; }
                    let Some(b) = this.box_typing.take() else { return };
                    this.box_down(&b.track, b.pan, 0.0, true, false, cx);
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    cx.notify();
                })),
        )).with_priority(1).into_any_element())
    }
}
