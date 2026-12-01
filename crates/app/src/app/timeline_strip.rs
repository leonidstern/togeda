//! Strip Silence (Cmd+U, Pro Tools' Strip Silence window; parity M7, web strip.ts, main.tsx stripPlan, ui/StripPanel.tsx):
//! a small panel over the timeline's right side, so the preview on the selected clips shows while the settings
//! change. The levels come from the app (`analyze` levels, once per file and channel). Strip cuts the quiet parts
//! out, Separate only cuts there; each is one Undo step and the pieces stay selected.
use super::Timeline;
use crate::kit::{theme, FieldEvent, Push, TextField, Tone};
use gpui::{AnyElement, Context, Entity, Subscription, div, prelude::*, px};
use project::edit::cutting::LEVEL_BLOCK;
use project::edit::strip::{self, Part, Settings};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

type Key = (String, Option<i32>);

/// The settings' fields: (label, unit, what it means), in `Settings` order.
const FIELDS: [(&str, &str, &str); 5] = [
    ("Threshold", "dB", "Audio quieter than this counts as silence"),
    ("Minimum Silence", "ms", "A quiet part shorter than this stays"),
    ("Minimum Clip", "ms", "A loud part shorter than this goes, such as a click"),
    ("Start Pad", "ms", "Kept before each loud part, so its attack stays"),
    ("End Pad", "ms", "Kept after it, so its tail rings out"),
];
const LIMITS: [(f64, f64); 5] = [(-96.0, 0.0), (0.0, 10_000.0), (0.0, 10_000.0), (0.0, 2_000.0), (0.0, 5_000.0)];
const PANEL_W: f32 = 300.0; // the web panel's width
const PANEL_H: f32 = 330.0; // about its height, for keeping it in view
const NUM_W: f32 = 64.0; // a setting's field
const UNIT_W: f32 = 22.0; // "dB", "ms"
const PREF: &str = "strip";

fn get(v: &Settings, i: usize) -> f64 { [v.db, v.silence, v.clip, v.pre, v.post][i] }
fn put(v: &mut Settings, i: usize, x: f64) {
    let x = x.clamp(LIMITS[i].0, LIMITS[i].1);
    match i { 0 => v.db = x, 1 => v.silence = x, 2 => v.clip = x, 3 => v.pre = x, _ => v.post = x }
}
fn text(x: f64) -> String { if x.fract() == 0.0 { format!("{x:.0}") } else { format!("{x:.1}") } }

/// The open panel: its settings, fields, and the levels found so far.
pub struct Strip {
    v: Settings,
    fields: Vec<Entity<TextField>>,
    levels: HashMap<Key, Arc<Vec<f32>>>,
    /// Files asked of the app and not back yet.
    asked: HashSet<Key>,
    /// Where it was dragged to, from its place at the right; the press that moves it (pointer and offset then).
    at: Option<(f32, f32)>,
    drag: Option<(f32, f32, (f32, f32))>,
    /// The window's size, so a drag keeps it whole on screen.
    room: (f32, f32),
    _subs: Vec<Subscription>,
}

impl Timeline {
    /// Cmd+U: opens the panel (again: closes it).
    pub(super) fn strip_silence(&mut self, cx: &mut Context<Self>) {
        if self.strip.is_some() { return self.strip_close(cx); }
        let v: Settings = crate::prefs::get(PREF).and_then(|j| serde_json::from_value(j).ok()).unwrap_or_default();
        let fields: Vec<Entity<TextField>> = (0..FIELDS.len()).map(|i| cx.new(|cx| { let mut f = TextField::new("", cx); f.set_text(text(get(&v, i)), cx); f })).collect();
        let subs = fields.iter().enumerate().map(|(i, f)| cx.subscribe(f, move |t: &mut Self, f, ev: &FieldEvent, cx| {
            let Some(s) = t.strip.as_mut() else { return };
            match ev {
                // Each edit previews at once; Return keeps it for next time, Esc puts the value back.
                FieldEvent::Changed(x) => if let Ok(x) = x.trim().parse::<f64>() { put(&mut s.v, i, x) },
                FieldEvent::Submit(_) => {
                    let shown = text(get(&s.v, i));
                    f.update(cx, |f, cx| f.set_text(shown, cx));
                    if let Ok(j) = serde_json::to_value(s.v) { crate::prefs::set(PREF, j); }
                }
                FieldEvent::Cancel => {
                    let v: Settings = crate::prefs::get(PREF).and_then(|j| serde_json::from_value(j).ok()).unwrap_or_default();
                    put(&mut s.v, i, get(&v, i));
                    f.update(cx, |f, cx| f.set_text(text(get(&v, i)), cx));
                }
            }
            cx.notify();
        })).collect();
        self.strip = Some(Strip { v, fields, levels: HashMap::new(), asked: HashSet::new(), at: None, drag: None, room: (0.0, 0.0), _subs: subs });
        cx.notify();
    }
    pub(super) fn strip_close(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.strip.take() { if let Ok(j) = serde_json::to_value(s.v) { crate::prefs::set(PREF, j); } }
        cx.notify();
    }

    /// What Strip Silence would do now: per clip (the range's, else the selected), the stretch it looks at and what
    /// stays; and the first clip whose levels aren't here yet (asked of the app now).
    fn strip_plan(&mut self, cx: &mut Context<Self>) -> (Vec<Part>, Option<String>) {
        let (Some(doc), Some(s)) = (self.doc.clone(), self.strip.as_ref()) else { return (vec![], None) };
        let song = doc.read(cx).song.clone();
        let ids = self.picked_clips(cx);
        let range = self.range(cx).map(|r| (r.s, r.e));
        let clips: Vec<_> = song.clips.iter().filter(|c| ids.contains(&c.id) && c.lane.is_none() && c.blob.is_some() && c.notes.is_none() && !c.lock).cloned().collect();
        let key = |c: &project::types::Clip| (c.blob.clone().unwrap_or_default(), c.ch.map(|x| x as i32));
        let (parts, waiting) = strip::plan(&song, clips.iter().map(|c| &**c), range, &s.v, LEVEL_BLOCK, |c| s.levels.get(&key(c)).cloned());
        let want: Vec<Key> = clips.iter().map(|c| key(c)).filter(|k| !s.levels.contains_key(k) && !s.asked.contains(k)).collect::<HashSet<_>>().into_iter().collect();
        if !want.is_empty() {
            if let Some(live) = self.live() {
                if let Some(s) = self.strip.as_mut() { s.asked.extend(want.iter().cloned()); }
                cx.spawn(async move |this, cx| {
                    let got = live.levels(want.clone()).await;
                    let _ = this.update(cx, |t, cx| {
                        let Some(s) = t.strip.as_mut() else { return };
                        for k in &want { s.asked.remove(k); }
                        match got {
                            Ok(m) => s.levels.extend(m),
                            Err(e) => *t.shared.status.lock().unwrap() = format!("Can't read the audio's level: {e}"),
                        }
                        cx.notify();
                    });
                }).detach();
            }
        }
        (parts, waiting)
    }

    /// The preview on the timeline: (track row, start, end in beats, kept).
    pub(super) fn strip_ov(&mut self, cx: &mut Context<Self>) -> Vec<(usize, f64, f64, bool)> {
        let Some(doc) = self.doc.clone() else { return vec![] };
        if self.strip.is_none() { return vec![]; }
        let (parts, _) = self.strip_plan(cx);
        let song = doc.read(cx).song.clone();
        let rows: HashMap<&str, usize> = self.data.project.tracks.iter().enumerate().map(|(i, t)| (t.id.as_str(), i)).collect();
        strip::preview(&song, &parts).into_iter()
            .filter_map(|(t, s, e, keep)| rows.get(t.as_str()).map(|&r| (r, s / project::PPQ, e / project::PPQ, keep))).collect()
    }

    fn strip_apply(&mut self, separate: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (parts, waiting) = self.strip_plan(cx);
        let say = |t: &Self, m: String| *t.shared.status.lock().unwrap() = m;
        if let Some(w) = waiting {
            return say(self, if self.live().is_some() { format!("The level of “{w}” is still being read. Try again in a moment.") } else { "Strip Silence reads the audio's level in the Togeda app".into() });
        }
        if parts.is_empty() { return say(self, "Select clips, or a range of time, to strip the silence from.".into()); }
        let song = doc.read(cx).song.clone();
        let pieces = strip::pieces(&song, &parts, separate);
        let cut: f64 = parts.iter().map(|p| {
            let n = song.clips.iter().find(|c| c.id == p.clip).map_or(0.0, |c| c.span.n);
            n - pieces.iter().find(|x| x.0 == p.clip).map_or(0.0, |x| x.1.iter().map(|(a, e)| e - a).sum())
        }).sum();
        let db = self.strip.as_ref().map_or(0.0, |s| s.v.db);
        if !separate && cut <= 0.0 { return say(self, format!("Nothing under {} dB to strip.", text(db))); }
        let before = parts.len();
        let ids = self.write(if separate { "Separate" } else { "Strip Silence" }, cx, |e| e.cut_into(&pieces)).unwrap_or_default();
        self.sel.replace(ids.clone());
        self.share_sel(cx);
        let n = |k: usize, one: &str| format!("{k} {one}{}", if k == 1 { "" } else { "s" });
        let rate = if song.rate > 0.0 { song.rate } else { 48000.0 };
        say(self, if separate { format!("Separated {} into {}", n(before, "clip"), n(ids.len(), "clip")) }
            else { format!("Stripped {:.1} s of silence: {} left", cut / rate, n(ids.len(), "clip")) });
    }

    /// The panel, over the timeline's right side.
    /// Where the panel is, in the window: where it was dragged, else over the lanes' top right.
    fn strip_at(&self) -> Option<(f32, f32)> {
        let s = self.strip.as_ref()?;
        let (ox, oy, w, _) = self.area.get();
        let (x, y) = s.at.unwrap_or((ox + w - PANEL_W - f32::from(theme::sp(6.)), oy + theme::H_RULER + f32::from(theme::sp(2.))));
        Some((x.clamp(0.0, (s.room.0 - PANEL_W).max(0.0)), y.clamp(0.0, (s.room.1 - PANEL_H).max(0.0))))
    }
    /// The panel, floating over the window (it may cover the Clip View, never the menus).
    pub(super) fn strip_panel(&mut self, room: (f32, f32), cx: &mut Context<Self>) -> Option<AnyElement> {
        self.strip.as_mut()?.room = room;
        self.strip.as_ref()?;
        let (parts, waiting) = self.strip_plan(cx);
        let song = self.doc.as_ref()?.read(cx).song.clone();
        let s = self.strip.as_ref()?;
        let pieces = strip::pieces(&song, &parts, false);
        let (mut cut, mut kept) = (0.0, 0);
        for p in &parts {
            let ps = pieces.iter().find(|x| x.0 == p.clip).map(|x| x.1.as_slice()).unwrap_or(&[]);
            kept += ps.len();
            cut += song.clips.iter().find(|c| c.id == p.clip).map_or(0.0, |c| c.span.n) - ps.iter().map(|(a, e)| e - a).sum::<f64>();
        }
        let rate = if song.rate > 0.0 { song.rate } else { 48000.0 };
        let tracks = parts.iter().map(|p| p.track.as_str()).collect::<HashSet<_>>().len();
        let n = |k: usize, one: &str| format!("{k} {one}{}", if k == 1 { "" } else { "s" });
        let range = self.range(cx).is_some();
        let what = format!("{}{}{}", n(parts.len(), "clip"), if tracks > 1 { format!(" on {tracks} tracks") } else { String::new() }, if range { " in the selection" } else { "" });
        let ready = !parts.is_empty() && waiting.is_none();
        let result = if let Some(w) = &waiting {
            if self.live().is_some() { format!("Reading the level of “{w}”…") } else { "Strip Silence reads the audio's level in the Togeda app.".into() }
        } else if parts.is_empty() { "Select clips, or a range of time.".into() }
        else if cut / rate > 0.0005 { format!("Strip takes out {:.1} s and leaves {}.", cut / rate, n(kept, "clip")) }
        else { format!("Nothing is quieter than {} dB for {} ms here.", text(s.v.db), text(s.v.silence)) };
        let me = cx.entity().downgrade();
        let (m1, m2, m3, m4, m5) = (me.clone(), me.clone(), me.clone(), me.clone(), me);
        let (at, dragging) = (self.strip_at()?, s.drag.is_some());
        // While its title is held, the pointer anywhere moves the panel (it covers the clips it previews otherwise).
        let follow = gpui::canvas(|_, _, _| (), move |_, _, window, _| {
            if !dragging { return; }
            let m = m5.clone();
            window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, _, _, cx| {
                m.update(cx, |t, cx| if let Some(s) = t.strip.as_mut() { if let Some((x0, y0, o)) = s.drag {
                    s.at = Some((o.0 + f32::from(ev.position.x) - x0, o.1 + f32::from(ev.position.y) - y0));
                    let kept = t.strip_at();
                    if let Some(s) = t.strip.as_mut() { s.at = kept; }
                    cx.notify();
                } }).ok();
            });
            let m = m5.clone();
            window.on_mouse_event(move |_: &gpui::MouseUpEvent, _, _, cx| {
                m.update(cx, |t, cx| if let Some(s) = t.strip.as_mut() { if s.drag.take().is_some() { cx.notify(); } }).ok();
            });
        }).absolute().size_0();
        let small = |t: String, c: theme::Col| div().text_size(px(theme::T_XS)).text_color(theme::c(c)).child(t);
        let rows = FIELDS.iter().zip(&s.fields).map(|((label, unit, _), f)| {
            div().flex().items_center().gap(theme::sp(2.)).min_h(px(theme::H_CTL_SM))
                .child(div().flex_1().child(label.to_string()))
                .child(div().w(px(NUM_W)).flex_none().child(f.clone()))
                .child(div().w(px(UNIT_W)).flex_none().text_color(theme::c(theme::FG_2)).child(unit.to_string()))
        });
        let panel = div()
            .id("strip-panel")
            .role(gpui::Role::Dialog)
            .aria_label("Strip Silence")
            .occlude()
            .w(px(PANEL_W))
            .flex()
            .flex_col()
            .gap(theme::sp(1.5))
            .px(theme::sp(2.5))
            .pb(theme::sp(2.5))
            .rounded(px(theme::R2))
            .bg(theme::c(theme::FLOAT))
            .border_1()
            .border_color(theme::ca(theme::WHITE, 0.08))
            .shadow(theme::shadow_pop())
            .text_color(theme::c(theme::FG))
            .text_size(px(theme::T_BASE))
            .child(follow)
            .child(div().id("strip-title").flex().items_center().h(px(theme::H_CTL)).gap(theme::sp(2.)).cursor_grab()
                .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
                    m4.update(cx, |t, cx| if let Some(s) = t.strip.as_mut() { s.drag = Some((f32::from(ev.position.x), f32::from(ev.position.y), at)); cx.notify(); }).ok();
                })
                .child(div().flex_1().font_weight(gpui::FontWeight::MEDIUM).child("Strip Silence"))
                .child(Push::new("strip-close", "Close").small().on_click(move |_, _, cx| { m1.update(cx, |t, cx| t.strip_close(cx)).ok(); })))
            .child(small(format!("{what}. The dark parts go, the outlined parts stay."), theme::FG_2))
            .children(rows)
            .child(small(result, theme::FG_2))
            .child(div().flex().justify_end().gap(theme::sp(2.))
                .child(Push::new("strip-separate", "Separate").disabled(!ready).on_click(move |_, _, cx| { m2.update(cx, |t, cx| t.strip_apply(true, cx)).ok(); }))
                .child(Push::new("strip-go", "Strip").tone(Tone::Main).disabled(!ready).on_click(move |_, _, cx| { m3.update(cx, |t, cx| t.strip_apply(false, cx)).ok(); })))
            .child(small("Separate cuts at the same places and keeps everything.".into(), theme::FG_3));
        Some(gpui::deferred(gpui::anchored().position(gpui::point(px(at.0), px(at.1))).child(panel)).into_any_element())
    }
}
