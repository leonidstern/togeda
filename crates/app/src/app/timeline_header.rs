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
        let Some(t) = doc.read(cx).song.tracks.iter().find(|t| t.id == id) else { return Head::default() };
        Head {
            time: t.timebase == "time",
            off: t.off,
            protect: t.protect.as_ref().and_then(|p| p["name"].as_str()).map(str::to_string),
            armed: self.mix.read(cx).armed.as_deref() == Some(id),
            can_arm: project::edit::holds_clips(Some(t)) && !t.midi,
            label: (doc.read(cx).song.tracks.iter().position(|x| x.id == id).unwrap_or(0) + 1).to_string(),
            mute: t.mute,
            solo: self.mix.read(cx).solo.contains(id),
        }
    }
    /// Where a header's chips start, as last painted (none before the first paint).
    pub(super) fn chips_x(&self, id: &str) -> f32 { self.data.chips_x.lock().unwrap().get(id).copied().unwrap_or(HEADER_W) }
    /// A write whose protected-track refusal is said in the info bar, as the web's toast.
    pub(super) fn write_say(&mut self, name: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut Editor)) {
        if let Some(Some(r)) = self.write(name, cx, |e| { f(e); e.refused.take() }) { self.status(header::refused_said(&r.track, &r.by)); }
    }

    /// A press on a header's name (double-click renames) or Record Enable button. True when it was one of them.
    pub(super) fn head_press(&mut self, x: f32, y: f32, dbl: bool, alt: bool, cmd: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(row) = self.track_row(y) else { return false };
        let t = &self.data.project.tracks[row];
        let (id, folded) = (t.id.clone(), !t.lanes.is_empty());
        let top = self.row_top(row);
        match header::hit(&self.head_of(&id, cx), x, y - top, if folded { 22.0 } else { 12.0 }, self.chips_x(&id)) {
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
        let Some(row) = self.data.project.tracks.iter().position(|t| t.id == id) else { return };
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
        let x = if self.data.project.tracks[row].lanes.is_empty() { 8.0 } else { 18.0 };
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
        if !t.vca {
            after.push(MenuItem::new(if t.off { "Make Active" } else { "Make Inactive" }, act(me, move |tl, cx| tl.make_inactive(&i4, cx))));
        }
        if !t.group && !t.vca {
            after.push(MenuItem::new("Protect Track", act(me, move |tl, cx| tl.protect_tracks(&i5, cx))).checked(t.protect.is_some()));
        }
        (before, after)
    }
}
