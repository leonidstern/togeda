//! Clip View for an audio clip (web ui/Bottom.tsx `ClipProps`, Live's Clip View): in the Detail View's place while an
//! audio clip is selected, in the web's columns: the clip (Start and End with Set, Length, Gain with Bitwig's
//! −6 −1 +1 +6 beside it, Fade In and Fade Out in ms with one shape; Mute is the bar's), Warp (Live's Warp button, its
//! mode and Seg. BPM with ÷2 ×2; while warped, its speed, Transpose (not in Re-Pitch, where the pitch follows the
//! speed), Formants (Complex), the markers with Remove All, and Auto-Warp, which timeline_warp.rs runs), Clip FX (web
//! ui/ProcessView.tsx: the Version played, Choose Plug-in, Plug-in Window, Preview, Handles and Render, run by the timeline's
//! Render with Plug-in, app/timeline_process.rs), then the clip's waveform over the rest.
//! Typed values go in on Return; Esc puts the clip's value back. Each change is one named Undo step. With several audio
//! clips selected (Live's multi-clip Clip View), Gain, fades, their shape and the warp settings go to all of them.

use super::state::Doc;
use crate::clipprops::{self as cp, Shape};
use crate::kit::{line, theme, FieldEvent, Push, Select, TextField, Tone};
use crate::mixer::Mix;
use gpui::{Context, Entity, Focusable, MouseButton, SharedString, Subscription, Window, div, prelude::*, px};
use project::edit::ClipFields;
use project::types::{Clip, Warp};
use std::sync::Arc;

const WARP_W: f32 = crate::kit::theme::P_PANEL_SM; // the warp column
const FX_W: f32 = crate::kit::theme::P_PANEL_SM;
const LABEL_W: f32 = crate::kit::theme::P_LABEL;
const NUM_W: f32 = crate::kit::theme::P_NUM;
/// The Clip row's value pills hug their words, as the loop fields (50) (Leo 2026-12-04, "smaller pills").
const ROW_W: f32 = 50.0; // ds-ok: the loop field's width
/// Clip Start while it reads the picture's timecode ("01:00:41:12"): a number keeps its digits, so the field makes
/// room for all eleven (the truncation rules, Leo 2026-12-07; it cut to "01:00:4").
const TC_W: f32 = 74.0; // ds-ok: eleven tabular characters at the field's size and its padding
const ROW_NUM_W: f32 = 40.0; // ds-ok: a 3-digit number in 11 pt
// Fades take P_NUM: a fade can run for minutes, and its ms keep every digit (bug hunt 2026-12-10, "61250" cut).

/// What the Clip FX column shows, from the timeline's Render with Plug-in (app/timeline_process.rs).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FxView {
    /// The Togeda app is connected (it runs the plug-in).
    pub app: bool,
    /// The picked plug-in's name.
    pub picked: Option<String>,
    /// Render can run now.
    pub ready: bool,
    pub busy: bool,
    pub error: Option<String>,
    /// The picked plug-in plays on the preview's copy, so its window can open and Preview can play it.
    pub window: bool,
    /// Preview loops the clip through it now.
    pub previewing: bool,
    /// Copies of the clip playing the same audio, and whether Render takes all of them.
    pub copies: usize,
    pub all: bool,
}
/// The Clip FX column's buttons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FxAct { Choose, Window, Preview, Render, Cancel, All(bool) }
/// The timeline's side of the Clip FX column (the shell wires it).
#[derive(Clone)]
pub struct FxLink { pub view: FxRead, pub act: FxDo }
pub type FxRead = std::rc::Rc<dyn Fn(&gpui::App) -> FxView>;
pub type FxDo = std::rc::Rc<dyn Fn(FxAct, &mut gpui::App)>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum F { Name, Start, End, Length, Gain, FadeIn, FadeOut, Bpm, Transpose }
const ALL: [F; 9] = [F::Name, F::Start, F::End, F::Length, F::Gain, F::FadeIn, F::FadeOut, F::Bpm, F::Transpose];

pub struct ClipPanel {
    doc: Entity<Doc>,
    mix: Entity<Mix>,
    clip: Option<String>,
    wave: Entity<super::clip_wave::WavePane>,
    fields: Vec<(F, Entity<TextField>)>,
    /// What the fields last showed, so a change elsewhere (a drag, Undo) refreshes them.
    shown: Option<(String, cp::Texts, String, String)>,
    /// Why a version couldn't play (shown under the Version pop-up).
    note: Option<String>,
    /// The Clip FX column's link to the timeline's Render with Plug-in.
    fx: Option<FxLink>,
    /// The task the row's right half shows (pick 9): picked by hand, or by grabbing a fade, the gain line or a marker.
    task: Task,
    /// The Detail View's bar, whose ends the row draws (pick 1).
    bar: Option<Entity<super::detail::DetailBar>>,
    /// The row's right-click menu (Set Start / End to Playhead), where it was opened.
    menu: Option<(f32, f32)>,
    /// Each selected clip's gain when a run of Gain steps began (a drag, or a pick's arrows): every step puts each at its
    /// own start plus the run's whole change, clamped, so a clip held at the limit keeps its offset (CodeRabbit on #737).
    gain_from: Option<std::collections::HashMap<String, f64>>,
    _subs: Vec<Subscription>,
}

/// The Clip View's three tasks (pick 9), one at a time in the row's right half; this person's, kept in prefs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task { Gain, Warp, Fx }
impl Task {
    pub fn code(self) -> &'static str { match self { Task::Gain => "gain", Task::Warp => "warp", Task::Fx => "fx" } }
    pub fn from_code(s: &str) -> Task { match s { "warp" => Task::Warp, "fx" => Task::Fx, _ => Task::Gain } }
}

impl ClipPanel {
    pub fn new(doc: Entity<Doc>, mix: Entity<Mix>, cx: &mut Context<Self>) -> Self {
        let mut subs = vec![cx.observe(&doc, |_, _, cx| cx.notify())];
        // A drag on a field is one Undo step (values drag as in Live, Leo 2026-12-05 option 3).
        let fields: Vec<_> = ALL.iter().map(|&f| {
            (f, cx.new(|cx| {
                let mut t = TextField::number(cx).light().sm();
                t.length = f == F::Length;
                // Option-click: 0 dB, no transpose.
                if matches!(f, F::Gain | F::Transpose) { t.default = Some("0".into()); }
                // Fades are whole ms whose step grows with them: 1318 drags by 50s, 12 by 1s (Leo 2026-12-07).
                if matches!(f, F::FadeIn | F::FadeOut) { t.scaled = Some(1.0); }
                crate::panels::state::Doc::drag_writes(&doc, &mut t);
                t
            }))
        }).collect();
        for (f, e) in &fields {
            let f = *f;
            subs.push(cx.subscribe(e, move |this: &mut Self, field, ev: &FieldEvent, cx| match ev {
                FieldEvent::Submit(s) => {
                    // A drag or the arrows on Gain step every selected clip by the same dB from its own gain (CLAUDE.md:
                    // "gain steps relative"; CodeRabbit on #737); a typed value sets them all.
                    if f == F::Gain && field.read(cx).stepping() { this.gain_by(s.trim(), cx); } else { this.apply(f, s.trim(), cx); }
                    this.shown = None;
                    cx.notify();
                }
                FieldEvent::Cancel => { this.shown = None; cx.notify(); }
                FieldEvent::Changed(_) => {}
            }));
            // The run of Gain steps ends with the drag or the pick: the next run starts from the gains then.
            if f == F::Gain { subs.push(cx.observe(e, |this: &mut Self, field, cx| if !field.read(cx).stepping() { this.gain_from = None; })); }
        }
        let wave = cx.new(|cx| super::clip_wave::WavePane::new(doc.clone(), mix.clone(), cx));
        subs.push(cx.subscribe(&wave, |this: &mut Self, _, ev: &super::clip_wave::WaveTook, cx| {
            this.set_task(match ev { super::clip_wave::WaveTook::Gain => Task::Gain, super::clip_wave::WaveTook::Warp => Task::Warp }, cx);
        }));
        let task = crate::prefs::get("clipTask").and_then(|v| v.as_str().map(Task::from_code)).unwrap_or(Task::Gain);
        ClipPanel { doc, mix, clip: None, wave, fields, shown: None, note: None, fx: None, task, bar: None, menu: None, gain_from: None, _subs: subs }
    }
    /// The Detail View's bar: the row draws its ends, and redraws when it changes.
    pub fn set_bar(&mut self, bar: Entity<super::detail::DetailBar>, cx: &mut Context<Self>) {
        self._subs.push(cx.observe(&bar, |_, _, cx| cx.notify()));
        self.bar = Some(bar);
    }
    pub fn task(&self) -> Task { self.task }
    pub fn set_task(&mut self, t: Task, cx: &mut Context<Self>) {
        if self.task == t { return; }
        self.task = t;
        crate::prefs::set("clipTask", t.code().into());
        cx.notify();
    }
    /// The clip Clip View shows (the shell's pick: the first selected audio clip).
    pub fn set_clip(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.clip != id { self.clip = id.clone(); self.shown = None; cx.notify(); }
        self.wave.update(cx, |w, cx| w.set_clip(id, cx));
    }
    /// The timeline's peaks, so the waveform shows the sound.
    pub fn set_peaks(&mut self, peaks: crate::PeakStore, cx: &mut Context<Self>) {
        self.wave.update(cx, |w, _| w.set_peaks(peaks));
    }
    /// The app, which finds the clip's hits for the waveform's ticks and snapping.
    pub fn set_live(&mut self, live: crate::panels::audio::LiveOf, cx: &mut Context<Self>) {
        self.wave.update(cx, |w, cx| w.set_live(live, cx));
    }
    /// The timeline's Render with Plug-in, for the Clip FX column.
    pub fn set_fx(&mut self, fx: FxLink) { self.fx = Some(fx); }
    fn field(&self, f: F) -> Entity<TextField> { self.fields.iter().find(|x| x.0 == f).unwrap().1.clone() }
    fn current(&self, cx: &gpui::App) -> Option<Arc<Clip>> {
        let id = self.clip.as_ref()?;
        self.doc.read(cx).song.clips.iter().find(|c| &c.id == id).cloned()
    }
    /// The clips an edit here goes to (Live's Clip View with several clips): every selected audio clip when the one shown
    /// is among them, else just that one.
    fn group(&self, cx: &gpui::App) -> Vec<Arc<Clip>> {
        let Some(c) = self.current(cx) else { return vec![] };
        let d = self.doc.read(cx);
        if !d.selected_clips.contains(&c.id) || d.selected_clips.ids().len() < 2 { return vec![c]; }
        let mut out: Vec<Arc<Clip>> = d.song.clips.iter().filter(|x| d.selected_clips.contains(&x.id) && !x.midi && x.id != c.id).cloned().collect();
        out.insert(0, c);
        out
    }
    /// One change for every clip of the group, as one Undo step; `f` gives a clip's new fields (None: it stays).
    fn each(&mut self, name: &str, cx: &mut Context<Self>, f: impl Fn(&Clip) -> Option<ClipFields>) {
        let all: Vec<(String, ClipFields)> = self.group(cx).iter().filter_map(|c| f(c).map(|x| (c.id.clone(), x))).collect();
        if all.is_empty() { return; }
        self.write(name, cx, move |e| for (id, x) in all { e.set_clip(&id, x); });
    }
    /// A warp change for every clip of the group, as one Undo step.
    fn each_warp(&mut self, name: &str, cx: &mut Context<Self>, f: impl Fn(&mut Warp)) {
        let all: Vec<(String, Warp)> = self.group(cx).iter().filter(|c| c.blob.is_some()).map(|c| {
            let mut w = c.warp.clone().unwrap_or_else(warp_off);
            f(&mut w);
            (c.id.clone(), w)
        }).collect();
        if all.is_empty() { return; }
        self.write(name, cx, move |e| for (id, w) in all { e.set_warp(&id, &w, None); });
    }
    fn playhead(&self, cx: &gpui::App) -> f64 {
        let song = self.doc.read(cx).song.clone();
        song.tempo.as_ref().map_or(0.0, |m| m.tick_at(self.mix.read(cx).transport.pos))
    }

    /// Hear option `id` of the clip's offered sounds (only this person does), or put its own back.
    fn try_option(&mut self, clip: &str, id: Option<&str>, cx: &mut Context<Self>) {
        self.mix.update(cx, |m, cx| m.set_try(clip, id, cx));
        cx.notify();
    }
    /// ‹ ›: the next or previous option from the one that plays, as a try.
    fn step_option(&mut self, c: &Clip, dir: i32, cx: &mut Context<Self>) {
        let song = self.doc.read(cx).song.clone();
        let place = crate::offers::Place::Clip(c.id.clone());
        let list = crate::offers::offers_at(&song, &place);
        let on = self.mix.read(cx).trying(&c.id).map(str::to_string).or_else(|| crate::offers::on_at(&song, &place));
        let at = list.iter().position(|x| Some(&x.id) == on.as_ref()).unwrap_or(0);
        if let Some(x) = list.get(crate::offers::step_index(list.len(), at, dir)) { self.try_option(&c.id, Some(&x.id.clone()), cx); }
    }
    /// Keep: the option that plays goes into the project as one Undo step (its level, its length and place as they are).
    fn keep_option(&mut self, c: &Clip, cx: &mut Context<Self>) {
        let Some(id) = self.mix.read(cx).trying(&c.id).map(str::to_string) else { return };
        let song = self.doc.read(cx).song.clone();
        let place = crate::offers::Place::Clip(c.id.clone());
        let Some(name) = crate::offers::offers_at(&song, &place).into_iter().find(|o| o.id == id).map(|o| o.name) else { return };
        self.write(&format!("Keep Sound “{name}”"), cx, move |e| { crate::offers::use_offer(e, &song, &place, &id); });
        self.try_option(&c.id, None, cx);
    }
    /// The sound line: ‹ name ▾ › with "2 of 4", and Keep and Back while another sound than the clip's plays.
    fn sound_line(&self, c: &Clip, me: &gpui::WeakEntity<Self>, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let song = self.doc.read(cx).song.clone();
        let place = crate::offers::Place::Clip(c.id.clone());
        let list = crate::offers::offers_at(&song, &place);
        if list.len() < 2 { return None; }
        let trying = self.mix.read(cx).trying(&c.id).map(str::to_string);
        let on = trying.clone().or_else(|| crate::offers::on_at(&song, &place)).unwrap_or_else(|| list[0].id.clone());
        let at = list.iter().position(|x| x.id == on).unwrap_or(0);
        let (m1, m2, m3, m4, m5) = (me.clone(), me.clone(), me.clone(), me.clone(), me.clone());
        let mut sel = Select::new("clip-sound", SharedString::from(on.clone())).width(WARP_W - 100.0);
        for x in &list { sel = sel.option(SharedString::from(x.id.clone()), SharedString::from(x.name.clone())); }
        let sel = sel.on_change(move |v, _, cx| { let id = v.to_string(); m1.update(cx, |p, cx| if let Some(c) = p.current(cx) { p.try_option(&c.id, Some(&id), cx) }).ok(); });
        let why = list[at].why.clone().filter(|w| !w.is_empty());
        let step = |id: &'static str, glyph: &'static str, dir: i32, me: gpui::WeakEntity<Self>| Push::new(id, glyph).small()
            .on_click(move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| { me.update(cx, |p, cx| if let Some(c) = p.current(cx) { p.step_option(&c, dir, cx) }).ok(); });
        Some(div().flex().flex_col().gap(theme::sp(1.))
            .child(row().child(label("Sound"))
                .child(step("sound-prev", "‹", -1, m2).info("Previous sound offered for this clip")).child(sel).child(step("sound-next", "›", 1, m3).info("Next sound offered for this clip")))
            .child(row().child(label("")).child(unit(&format!("{} of {}", at + 1, list.len()))).when_some(why, |d, w| d.child(unit(&format!("· {w}")))))
            .when(trying.is_some(), |d| d.child(row().child(label(""))
                .child(Push::new("sound-keep", "Keep").small().info("Keep: this sound goes into the project, for everyone, as one Undo step").tone(Tone::Main).on_click(move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                    m4.update(cx, |p, cx| if let Some(c) = p.current(cx) { p.keep_option(&c, cx) }).ok();
                }))
                .child(Push::new("sound-back", "Back").small().info("Back: what was there plays again; the project didn't change").on_click(move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                    m5.update(cx, |p, cx| if let Some(c) = p.current(cx) { p.try_option(&c.id, None, cx) }).ok();
                }))))
            .into_any_element())
    }

    /// A typed value goes in as one Undo step; nothing changes when it can't be read or is the same.
    /// Gain stepped to `s` on the shown clip: each selected clip moves by the same dB from its own gain.
    fn gain_by(&mut self, s: &str, cx: &mut Context<Self>) {
        let (Some(c), Some(db)) = (self.current(cx), cp::parse_num(s)) else { return };
        if self.gain_from.is_none() {
            let mut from: std::collections::HashMap<String, f64> = self.group(cx).iter().map(|k| (k.id.clone(), k.gain_db)).collect();
            from.insert(c.id.clone(), c.gain_db);
            self.gain_from = Some(from);
        }
        let from = self.gain_from.clone().unwrap_or_default();
        let lead = from.get(&c.id).copied().unwrap_or(c.gain_db);
        let delta = db.clamp(cp::GAIN_MIN, cp::GAIN_MAX) - lead;
        self.each("Clip Gain", cx, |c| {
            let start = from.get(&c.id).copied().unwrap_or(c.gain_db);
            let to = (((start + delta) * 100.0).round() / 100.0).clamp(cp::GAIN_MIN, cp::GAIN_MAX);  // no float dust
            (to != c.gain_db).then(|| ClipFields { gain_db: Some(to), ..Default::default() })
        });
    }
    fn apply(&mut self, f: F, s: &str, cx: &mut Context<Self>) {
        let Some(c) = self.current(cx) else { return };
        let song = self.doc.read(cx).song.clone();
        let Some(map) = song.tempo.as_ref() else { return };
        match f {
            F::Name => if !s.is_empty() && s != c.name {
                let n = s.to_string();
                self.write("Rename Clip", cx, move |e| e.set_clip(&c.id, ClipFields { name: Some(n), ..Default::default() }));
            },
            F::Start => if let Some(t) = editor_core::comment_export::tc_tick(&song, s).or_else(|| crate::timefmt::parse_pos(map, s)) { self.trim_start(&c, t, cx) },
            F::End => if let Some(t) = crate::timefmt::parse_pos(map, s) { self.trim_end(&c, t - c.span.s, cx) },
            F::Length => {
                let (tpb, beat) = (map.ticks_per_bar_at(c.span.s), map.beat_ticks_at(c.span.s));
                if let Some(len) = crate::timefmt::parse_bars(s, tpb, beat, true) { self.trim_end(&c, len, cx) }
            }
            F::Gain => if let Some(db) = cp::parse_num(s) {
                let db = db.clamp(cp::GAIN_MIN, cp::GAIN_MAX);
                self.each("Clip Gain", cx, |c| (c.gain_db != db).then(|| ClipFields { gain_db: Some(db), ..Default::default() }));
            },
            F::FadeIn | F::FadeOut => if let Some(ms) = cp::parse_num(s) {
                self.each("Change Fades", cx, |c| {
                    let now = cp::fades_of(c, cp::frames_of(&song, c));
                    let next = cp::with_fade(&song, c, &now, f == F::FadeIn, ms);
                    (next != now).then(|| ClipFields { fades: Some(next.value()), ..Default::default() })
                });
            },
            F::Bpm => if let Some(b) = cp::parse_num(s) { self.seg_bpm(&c, b, cx) },
            F::Transpose => if let Some(st) = cp::parse_num(s) {
                let st = st.round().clamp(-48.0, 48.0);
                // Only when some clip of the group changes (an Option-click reset is sent even when the shown one is 0).
                if self.group(cx).iter().any(|k| k.warp.as_ref().map_or(0.0, |w| w.transpose) != st) { self.each_warp("Transpose", cx, move |w| w.transpose = st); }
            },
        }
    }
    fn write(&mut self, name: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut project::edit::Editor)) {
        self.doc.update(cx, |d, cx| d.write(name, cx, f));
    }
    /// Plays version `n` of the clip's renders (0: the original); a clip that would reach past it says so in the status.
    fn play_version(&mut self, n: usize, cx: &mut Context<Self>) {
        let Some(c) = self.current(cx) else { return };
        let song = self.doc.read(cx).song.clone();
        let frames = |_: &str| None; // the original always covers the clip
        let res = std::cell::RefCell::new(Ok(()));
        let id = c.id.clone();
        self.write(if n == 0 { "Play Original" } else { "Play Version" }, cx, |e| *res.borrow_mut() = editor_core::process::play_version(e, &song, &id, n, &frames));
        self.note = res.into_inner().err();
        cx.notify();
    }
    /// Delete Unused Versions: the versions above the one playing go, on every copy (one Undo step).
    fn remove_unused(&mut self, c: &Clip, cx: &mut Context<Self>) {
        let song = self.doc.read(cx).song.clone();
        let res = std::cell::RefCell::new(Ok(()));
        let id = c.id.clone();
        self.write("Remove Later Versions", cx, |e| *res.borrow_mut() = editor_core::process::remove_unused(e, &song, &id));
        self.note = res.into_inner().err();
        cx.notify();
    }
    fn trim_start(&mut self, c: &Clip, to: f64, cx: &mut Context<Self>) {
        let song = self.doc.read(cx).song.clone();
        if c.lock { return; } // Lock Clip: no trimming
        if let Some(span) = cp::trim_start(&song, c, to) { let id = c.id.clone(); self.write("Trim Clip Start", cx, move |e| e.set_span(&id, span, true)); }
    }
    fn trim_end(&mut self, c: &Clip, ticks: f64, cx: &mut Context<Self>) {
        let song = self.doc.read(cx).song.clone();
        if c.lock { return; } // Lock Clip: no trimming
        if let Some(span) = cp::trim_to(&song, c, ticks, cp::frames_of(&song, c)) { let id = c.id.clone(); self.write("Trim Clip End", cx, move |e| e.set_span(&id, span, true)); }
    }
    /// Loop (Live's Loop on an audio clip, pick 28): on, the clip as it is now repeats when its end is dragged further;
    /// off, it plays straight through again, cut at the file's end. Every clip of the group, one Undo step.
    fn toggle_loop(&mut self, c: &Clip, cx: &mut Context<Self>) {
        let on = c.ml.is_none();
        let song = self.doc.read(cx).song.clone();
        let all: Vec<(String, Option<(f64, f64)>, Option<project::types::Span>)> = self.group(cx).iter().filter(|c| c.blob.is_some() && !c.lock).map(|c| {
            if on { return (c.id.clone(), c.ml.or(Some((c.span.o, c.span.n))), None); }
            let cut = cp::frames_of(&song, c).filter(|f| c.span.o + c.span.n > *f + 0.5)
                .map(|f| project::types::Span { n: (f - c.span.o).max(1.0).round(), ..c.span.clone() });
            (c.id.clone(), None, cut)
        }).collect();
        if all.is_empty() { return; }
        self.write(if on { "Loop Clip" } else { "Unloop Clip" }, cx, move |e| for (id, lp, cut) in all {
            e.set_audio_loop(&id, lp, false);
            if let Some(sp) = cut { e.set_span(&id, sp, false); }
        });
    }
    fn seg_bpm(&mut self, c: &Clip, b: f64, cx: &mut Context<Self>) {
        let w = c.warp.clone().unwrap_or_else(warp_off);
        let id = c.id.clone();
        self.write("Seg. BPM", cx, move |e| e.set_warp(&id, &w, Some(b)));
    }

    /// A warped clip's rows (web Bottom.tsx): Speed, Transpose, Formants, Markers with Remove All, Beats' Auto-Warp.
    fn warp_rows(&self, c: &Clip, song: &project::Song, me: &gpui::WeakEntity<Self>) -> Vec<gpui::AnyElement> {
        let w = c.warp.clone().unwrap_or_else(warp_off);
        let speed = cp::speed(song, c);
        let mut out = vec![row().child(label("Speed")).child(unit(&if c.wm.is_empty() { format!("{speed:.2}×") } else { "Along its markers".to_string() })).into_any_element()];
        out.push(if w.mode == "repitch" {
            row().child(label("Transpose")).child(unit("Follows the speed")).into_any_element()
        } else {
            row().child(label("Transpose")).child(boxed(self.field(F::Transpose), NUM_W)).child(unit("st")).into_any_element()
        });
        if w.mode == "complex" {
            let m = me.clone();
            out.push(row().child(label("Formants"))
                .child(Push::new("warp-formants", if w.formants { "Kept" } else { "Off" }).small().tone(if w.formants { Tone::Lit } else { Tone::Plain })
                    .on_click(move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                        m.update(cx, |p, cx| if let Some(c) = p.current(cx) {
                            let on = !c.warp.as_ref().is_some_and(|w| w.formants);
                            p.each_warp(if on { "Keep Formants" } else { "Formants Off" }, cx, move |w| w.formants = on);
                        }).ok();
                    }))
                .into_any_element());
        }
        let (m1, m2) = (me.clone(), me.clone());
        let n = c.wm.len();
        out.push(row().child(label("Markers")).child(unit(&if n == 0 { "None".to_string() } else { n.to_string() }))
            .when(n > 0, |d| d.child(Push::new("warp-straighten", "Remove All").small().on_click(move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                m1.update(cx, |p, cx| if let Some(c) = p.current(cx) {
                    let song = p.doc.read(cx).song.clone();
                    let src = c.blob.as_ref().and_then(|h| song.files.iter().find(|f| &f.hash == h)).map(|f| f.frames);
                    let id = c.id.clone();
                    p.write("Clear Warp Markers", cx, move |e| e.set_warp_markers(&id, &[], src));
                }).ok();
            })))
            .into_any_element());
        out.push(row().child(label("Beats"))
            .child(Push::new("warp-auto", "Auto-Warp").small().disabled(c.blob.is_none()).on_click(move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                m2.update(cx, |p, cx| if let Some(c) = p.current(cx) {
                    let clip = c.id.clone();
                    p.doc.update(cx, |_, cx| cx.emit(crate::panels::state::DocEvent::Warp { clip, auto: true }));
                }).ok();
            }))
            .into_any_element());
        out
    }

    /// Puts the clip's values in the fields when they changed elsewhere; a field being typed in keeps its text.
    fn refresh(&mut self, c: &Clip, window: &Window, cx: &mut Context<Self>) {
        let song = self.doc.read(cx).song.clone();
        let t = cp::texts(&song, c, cp::frames_of(&song, c));
        let tr = transpose_text(c);
        // Clip Start reads the picture's timecode when there is one: its drag moves the part under the press, at the
        // picture's rate, set on every refresh (a new rate can leave the text as it was; CodeRabbit on #737).
        let tc = editor_core::comment_export::tick_tc(&song, c.span.s).is_some()
            .then(|| editor_core::picture_edit::picture_rate(&song.picture).fps.round() as u32);
        if let Some((_, e)) = self.fields.iter().find(|(f, _)| *f == F::Start) { e.update(cx, |x, _| x.tc_fps = tc); }
        if self.shown.as_ref().is_some_and(|(id, x, n, st)| id == &c.id && x == &t && n == &c.name && st == &tr) { return; }
        let first = self.shown.as_ref().is_none_or(|(id, ..)| id != &c.id);
        for (f, e) in self.fields.clone() {
            if !first && e.read(cx).focus_handle(cx).is_focused(window) && self.shown.is_some() { continue; }
            let s = match f {
                F::Name => c.name.clone(), F::Start => editor_core::comment_export::tick_tc(&song, c.span.s).unwrap_or_else(|| t.start.clone()), // pick 16
                F::End => t.end.clone(), F::Length => t.length.clone(),
                F::Gain => t.gain.clone(), F::FadeIn => t.fin.clone(), F::FadeOut => t.fout.clone(), F::Bpm => t.bpm.clone(),
                F::Transpose => tr.clone(),
            };
            e.update(cx, |x, cx| x.set_text(s, cx));
        }
        self.shown = Some((c.id.clone(), t, c.name.clone(), tr));
    }
}

fn warp_off() -> Warp { Warp { on: false, mode: "complex".into(), transpose: 0.0, formants: false } }
/// Transpose as its field shows it: whole semitones.
fn transpose_text(c: &Clip) -> String { format!("{}", c.warp.as_ref().map_or(0.0, |w| w.transpose).round()) }

fn label(s: &str) -> impl IntoElement {
    div().w(px(LABEL_W)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(s.to_string())
}
fn row() -> gpui::Div { div().flex().items_center().gap(theme::sp(1.5)).min_h(px(theme::H_CTL_SM)) }
fn unit(s: &str) -> impl IntoElement { div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(s.to_string()) }
/// A short help line under a column (the web's text-xs fg-2 lines).
fn help(s: impl Into<SharedString>, tone: theme::Col) -> gpui::Div {
    div().text_size(px(theme::T_XS)).line_height(gpui::relative(theme::LEADING)).text_color(theme::c(tone)).child(s.into())
}
/// A pop-up button that opens something else than a list (Choose Plug-in opens the picker): the Select's look.
fn popup(id: &'static str, text: String, placeholder: bool, disabled: bool, on: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static) -> gpui::Stateful<gpui::Div> {
    div().id(id).role(gpui::Role::Button).aria_label(SharedString::from(text.clone()))
        .flex().items_center().gap(theme::sp(1.5)).w_full().h(px(theme::H_CTL)).px(theme::sp(2.)).rounded(px(theme::R2))
        .bg(theme::c(theme::FILL_3)).text_size(px(theme::T_XS))
        .when(disabled, |d| d.opacity(theme::O_DISABLED))
        .child(div().flex_1().min_w_0().text_color(theme::c(if placeholder { theme::FG_2 } else { theme::FG })).child(text))
        .child(div().text_color(theme::c(theme::FG_2)).child("⌄"))
        .when(!disabled, |d| d.hover(|s| s.opacity(theme::O_HOVER)).on_click(on))
}
fn boxed(e: Entity<TextField>, w: f32) -> impl IntoElement { div().w(px(w)).flex_none().child(e) }

impl Render for ClipPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let base = div()
            .id("clip-view")
            .overflow_x_scroll().child(crate::targets::scroll_area())
            .flex()
            .h_full()
            .w_full()
            .bg(theme::c(theme::PAGE))
            .text_color(theme::c(theme::FG))
            .text_size(px(theme::T_XS));
        let Some(c) = self.current(cx) else { return base.into_any_element() };
        self.refresh(&c, window, cx);
        let song = self.doc.read(cx).song.clone();
        let frames = cp::frames_of(&song, &c);
        let fades = cp::fades_of(&c, frames);
        let me = cx.entity().downgrade();
        let playhead = self.playhead(cx);
        let on = |me: &gpui::WeakEntity<Self>, f: Box<dyn Fn(&mut ClipPanel, &Clip, &mut Context<ClipPanel>)>| {
            let me = me.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                me.update(cx, |p, cx| if let Some(c) = p.current(cx) { f(p, &c, cx) }).ok();
            }
        };
        // Bitwig's −6 −1 +1 +6, one joined group after "dB" on the Gain row (the web's).
        let steps = div().flex().flex_none().ml_auto().gap(px(theme::LINE_W)).children([-6.0, -1.0, 1.0, 6.0].map(|n: f64| {
            let label = if n > 0.0 { format!("+{n}") } else { format!("−{}", -n) };
            Push::new(SharedString::from(format!("gain{n}")), label).small()
                .disabled(cp::gain_step(c.gain_db, n).is_none())
                .on_click(on(&me, Box::new(move |p, _, cx| {
                    // Each clip moves from its own gain (Live's relative change with several clips).
                    p.each(if n > 0.0 { "Raise Clip Gain" } else { "Lower Clip Gain" }, cx, |c| cp::gain_step(c.gain_db, n).map(|db| ClipFields { gain_db: Some(db), ..Default::default() }));
                })))
        }));
        let shape = match (&fades.sin, &fades.sout) { (Shape::Lin, Shape::Lin) => "lin", (Shape::Eqp, Shape::Eqp) => "eqp", _ => "curve" };
        let me2 = me.clone();
        let shape_sel = Select::new("fade-shape", shape).width(NUM_W * 2.0).small()
            .option("eqp", "Equal Power").option("lin", "Linear").when(shape == "curve", |s| s.option("curve", "Curved"))
            .on_change(move |v, _, cx| {
                let sh = match v.as_ref() { "eqp" => Shape::Eqp, "lin" => Shape::Lin, _ => return };
                me2.update(cx, |p, cx| {
                    let song = p.doc.read(cx).song.clone();
                    p.each("Fade Shape", cx, |c| {
                        let mut f = cp::fades_of(c, cp::frames_of(&song, c));
                        f.sin = sh.clone(); f.sout = sh.clone();
                        Some(ClipFields { fades: Some(f.value()), ..Default::default() })
                    });
                }).ok();
            });
        let warp_on = c.warp.as_ref().is_some_and(|w| w.on);
        let has_audio = c.blob.is_some();
        let mode = c.warp.as_ref().map(|w| w.mode.clone()).unwrap_or_else(|| "complex".into());
        let me4 = me.clone();
        let mode_sel = Select::new("warp-mode", SharedString::from(mode)).width(NUM_W * 2.0).small().disabled(!has_audio)
            .option("beats", "Beats").option("repitch", "Re-Pitch").option("complex", "Complex")
            .on_change(move |v, _, cx| {
                let m = v.to_string();
                me4.update(cx, |p, cx| p.each_warp("Warp Mode", cx, |w| w.mode = m.clone())).ok();
            });
        let sound = self.sound_line(&c, &me, cx);
        let bpm = c.wb.unwrap_or_else(|| song.tempo.as_ref().map_or(120.0, |m| m.bpm_at(c.span.s)));
        let many = self.group(cx).len();
        let sep = || div().flex_none().w(px(theme::LINE_W)).h(px(theme::H_CTL_XS)).bg(theme::c(theme::FILL_3));
        let slot = |s: &'static str, e: Entity<TextField>, w: f32| div().flex().flex_none().items_center().gap(theme::sp(1.))
            .child(div().whitespace_nowrap().text_color(theme::c(theme::FG_3)).child(s.to_string()))
            .child(crate::targets::mark(div().id(s).w(px(w)).flex_none().child(e), &format!("Clip {s}"), "field"));
        // A value with its unit after the box, as the Strip Silence panel's ("dB", "ms": a bare 1318 didn't say what it was).
        let slot_u = |s: &'static str, e: Entity<TextField>, w: f32, u: &str| slot(s, e, w).child(unit(u));
        // The clip's half (pick 9): Start and Length, then Warp's state, always in sight (a folded Warp hid it).
        let warp_btn = Push::new("clip-warp", "Warp").small().tone(if warp_on { Tone::Lit } else { Tone::Plain }).disabled(!has_audio)
            .on_click(on(&me, Box::new(move |p, c, cx| {
                let on = !c.warp.as_ref().is_some_and(|w| w.on);
                // No tempo of its own yet: the timeline guesses a loop's or finds a song's beats, clip by clip.
                let (fresh, known): (Vec<Arc<Clip>>, Vec<Arc<Clip>>) = p.group(cx).into_iter().filter(|c| c.blob.is_some()).partition(|c| on && c.wb.is_none());
                // One press is one Undo step, however many clips find their tempo first (the timeline lets go once the
                // last is done).
                if fresh.len() + usize::from(!known.is_empty()) > 1 && !fresh.is_empty() {
                    let n = fresh.len();
                    p.doc.update(cx, |d, cx| { d.hold_keys(); cx.emit(crate::panels::state::DocEvent::WarpBatch(n)) });
                }
                for c in fresh {
                    let clip = c.id.clone();
                    p.doc.update(cx, |_, cx| cx.emit(crate::panels::state::DocEvent::Warp { clip, auto: false }));
                }
                let all: Vec<(String, Warp)> = known.iter().map(|c| (c.id.clone(), Warp { on, ..c.warp.clone().unwrap_or_else(warp_off) })).collect();
                if !all.is_empty() { p.write(if on { "Warp On" } else { "Warp Off" }, cx, move |e| for (id, w) in all { e.set_warp(&id, &w, None); }); }
            })));
        let clip_half = div().flex().flex_none().items_center().gap(theme::sp(2.))
            .child(slot("Start", self.field(F::Start), if editor_core::comment_export::tick_tc(&song, c.span.s).is_some() { TC_W } else { ROW_W }))
            .child(slot("Length", self.field(F::Length), ROW_W))
            .child(sep())
            .child(warp_btn).child(mode_sel)
            .child(slot("Seg. BPM", self.field(F::Bpm), ROW_NUM_W))
            .child(Push::new("bpm-half", "÷2").small().disabled(!has_audio || bpm / 2.0 < 20.0).on_click(on(&me, Box::new(move |p, c, cx| p.seg_bpm(c, bpm / 2.0, cx)))))
            .child(Push::new("bpm-double", "×2").small().disabled(!has_audio || bpm * 2.0 > 999.0).on_click(on(&me, Box::new(move |p, c, cx| p.seg_bpm(c, bpm * 2.0, cx)))));
        let task = self.task;
        let me_t = me.clone();
        let choice = crate::kit::Seg::new("clip-task", task.code()).small()
            .item("gain", "Gain and Fades").item("warp", "Warp").item("fx", "Clip FX")
            .on_change(move |v, _, cx| { let t = Task::from_code(v); me_t.update(cx, |p, cx| p.set_task(t, cx)).ok(); });
        // The task's half: one task's controls on the row, the rest of the room for the waveform.
        let long = c.wb.is_none() && song.files.iter().find(|f| Some(&f.hash) == c.blob.as_ref()).is_some_and(|f| f.frames / song.rate.max(1.0) > editor_core::warp_plan::LOOP_SECONDS);
        let task_half: gpui::AnyElement = match task {
            Task::Gain => div().flex().flex_none().flex_wrap().items_center().gap(theme::sp(2.))
                .child(slot_u("Gain", self.field(F::Gain), ROW_NUM_W, "dB")).child(steps)
                .child(slot_u("Fade In", self.field(F::FadeIn), theme::P_NUM, "ms")).child(slot_u("Fade Out", self.field(F::FadeOut), theme::P_NUM, "ms")).child(shape_sel)
                .child(Push::new("clip-loop", "Loop").small().tone(if c.ml.is_some() { Tone::Lit } else { Tone::Plain })
                    .disabled(!has_audio || c.lock).info("Loop: drag the clip's end and its audio plays again and again")
                    .on_click(on(&me, Box::new(move |p, c, cx| p.toggle_loop(c, cx)))))
                .into_any_element(),
            Task::Warp => div().flex().flex_none().flex_wrap().items_center().gap(theme::sp(2.))
                .when(warp_on, |d| d.children(self.warp_rows(&c, &song, &me)))
                .when(!warp_on && long, |d| d.child(unit("Plays at its own speed. Press Warp to find its beats and follow the project tempo.")))
                .when(!warp_on && !long, |d| d.child(unit("Press Warp to follow the project tempo.")))
                .into_any_element(),
            Task::Fx => self.fx_row(&c, &me, cx).into_any_element(),
        };
        let ends = self.bar.clone().map(|b| b.update(cx, |b, cx| b.ends(window, cx)));
        let (left_end, right_end) = match ends { Some(e) => (Some(e.left), Some(e.right)), None => (None, None) };
        let color = c.color.or_else(|| song.tracks.iter().find(|t| t.id == c.span.t).map(|t| t.color)).unwrap_or(0);
        let row = div().id("clip-row").relative().flex().flex_wrap().flex_none().items_center().gap(theme::sp(2.)).min_h(px(theme::H_BAR)).pl(theme::sp(3.)).pr(theme::sp(2.)).py(theme::sp(0.5))
            .border_b_1().border_color(line::clear()).child(line::edge(line::Side::Bottom))
            .bg(theme::c(theme::FILL_2_SOLID))
            // The thread (pick 11): the track's color down the row's left edge.
            .child(div().absolute().left_0().top_0().bottom_0().w(theme::sp(0.5)).bg(theme::c(project::PALETTE[color.rem_euclid(12) as usize])))
            .on_mouse_down(MouseButton::Right, cx.listener(|p, ev: &gpui::MouseDownEvent, _, cx| { p.menu = Some((f32::from(ev.position.x), f32::from(ev.position.y))); cx.notify(); }))
            .children(left_end)
            .when(many > 1, |d| d.child(unit(&format!("{many} clips"))))
            .child(sep()).child(clip_half).child(sep()).child(choice).child(task_half)
            .children(sound)
            .child(div().flex_1())
            .children(right_end);
        let menu = self.row_menu(&c, playhead, window, cx);
        base.flex_col()
            .child(row)
            // The waveform gets the width (pick 9), every overlay on: fades, the gain line, warp markers, S and E.
            .child(div().flex_1().min_h_0().w_full().child(self.wave.clone()))
            .children(menu)
            .into_any_element()
    }
}

impl ClipPanel {
    /// The row's right-click menu (pick 2: Set left the row): Start and End to the playhead.
    fn row_menu(&mut self, c: &Clip, playhead: f64, _window: &mut Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let pos = self.menu?;
        let me = cx.entity().downgrade();
        let go = |f: Box<dyn Fn(&mut ClipPanel, &Clip, &mut Context<ClipPanel>)>| {
            let me = me.clone();
            move |_: &mut Window, cx: &mut gpui::App| { me.update(cx, |p, cx| { p.menu = None; if let Some(c) = p.current(cx) { f(p, &c, cx) } cx.notify(); }).ok(); }
        };
        let items = vec![
            crate::kit::MenuItem::new("Set Clip Start to Playhead", go(Box::new(move |p, c, cx| p.trim_start(c, playhead, cx)))),
            crate::kit::MenuItem::new("Set Clip End to Playhead", go(Box::new(move |p, c, cx| p.trim_end(c, playhead - c.span.s, cx)))).disabled(playhead <= c.span.s),
        ];
        let close = move |_: &mut Window, cx: &mut gpui::App| { me.update(cx, |p, cx| { p.menu = None; cx.notify(); }).ok(); };
        Some(gpui::deferred(gpui::anchored().position(gpui::point(px(pos.0), px(pos.1))).child(div().occlude().child(crate::kit::Menu::new("clip-row-menu", items).right_click().min_w(200.).on_close(close)))).into_any_element())
    }

    /// Clip FX (web ui/ProcessView.tsx, Pro Tools' AudioSuite): the Version that plays (with Edit Settings…, Delete Version
    /// and Delete Unused Versions in its list), Choose Plug-in (the Render with Plug-in picker), Plug-in Window, Preview,
    /// the handles, Render and This Clip / All Copies; one line says what's going on.
    fn fx_row(&self, c: &Clip, me: &gpui::WeakEntity<Self>, cx: &mut Context<Self>) -> impl IntoElement {
        let v = self.fx.as_ref().map(|f| (f.view)(cx)).unwrap_or_default();
        let act = |a: FxAct| {
            let me = me.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                let Some(f) = me.upgrade().and_then(|p| p.read(cx).fx.clone()) else { return };
                (f.act)(a, cx);
            }
        };
        // The Version list: Original and each render (picking one plays it, one Undo step), then what acts on it.
        let (names, on_v) = editor_core::process::versions(c).unwrap_or_else(|| (vec!["Original".to_string()], 0));
        let unused = editor_core::process::unused(c);
        let mut sel = Select::new("clip-version", SharedString::from(on_v.to_string())).width(FX_W - 20.0 - LABEL_W - 6.0).small();
        for (i, n) in names.iter().enumerate() { sel = sel.option(i.to_string(), n.clone()); }
        if on_v > 0 { sel = sel.option("edit", "Edit Settings…").option("delete", "Delete Version"); }
        if unused > 0 { sel = sel.option("unused", "Delete Unused Versions"); }
        let m5 = me.clone();
        let sel = sel.disabled(v.busy).on_change(move |x, _, cx| {
            let x = x.to_string();
            m5.update(cx, |p, cx| {
                let Some(c) = p.current(cx) else { return };
                let on = editor_core::process::versions(&c).map_or(0, |(_, on)| on);
                match x.as_str() {
                    "edit" | "delete" => { let edit = x == "edit"; p.doc.update(cx, |_, cx| cx.emit(crate::panels::state::DocEvent::Version { clip: c.id.clone(), k: on, edit })); }
                    "unused" => p.remove_unused(&c, cx),
                    n => if let Ok(n) = n.parse::<usize>() && n != on { p.play_version(n, cx) },
                }
            }).ok();
        });
        let handles = format!("Handles {} s", editor_core::process::HANDLE / editor_core::process::RATE);
        let (line, tone) = match (&v.error, &self.note) {
            (Some(e), _) => (Some(e.clone()), theme::DANGER),
            (None, Some(n)) => (Some(n.clone()), theme::WARNING),
            _ if v.busy => (Some("Rendering… The info bar shows how far.".to_string()), theme::FG_2),
            _ if !v.app => (Some(super::audio::ENGINE_DOWN.to_string()), theme::FG_2),
            _ if v.picked.is_none() => (Some("Pick a plug-in to render onto this clip.".to_string()), theme::FG_2),
            _ => (None, theme::FG_2),
        };
        let which = (v.copies > 1 && !v.busy).then(|| {
            let m = me.clone();
            crate::kit::Seg::new("clip-fx-which", if v.all { "all" } else { "one" }).small()
                .item("all", format!("All {} Copies", v.copies)).item("one", "This Clip")
                .on_change(move |x, _, cx| {
                    let on = x.as_ref() == "all";
                    if let Some(f) = m.upgrade().and_then(|p| p.read(cx).fx.clone()) { (f.act)(FxAct::All(on), cx); }
                })
        });
        // One line in the row (pick 9): Version, the plug-in, its window, Preview, Render, which clips, what's going on.
        div().flex().flex_none().flex_wrap().items_center().gap(theme::sp(2.))
            .when(!v.app, |d| d.child(unit("Clip FX needs the audio engine")))
            .child(div().whitespace_nowrap().text_color(theme::c(theme::FG_3)).child("Version")).child(sel)
            .child(div().w(theme::sp(40.)).flex_none().child(popup("clip-fx-pick", v.picked.clone().unwrap_or_else(|| "Choose Plug-in".into()), v.picked.is_none(), !v.app || v.busy, act(FxAct::Choose))))
            .child(Push::new("clip-fx-window", "Plug-in Window").small().disabled(!v.window || v.busy).on_click(act(FxAct::Window)))
            .child(Push::new("clip-fx-preview", "Preview").small().tone(if v.previewing { Tone::Lit } else { Tone::Plain }).disabled(!v.window || v.busy).on_click(act(FxAct::Preview)))
            .when(v.busy, |d| d.child(Push::new("clip-fx-cancel", "Cancel").small().on_click(act(FxAct::Cancel))))
            .when(!v.busy, |d| d.child(Push::new("clip-fx-render", "Render").small().tone(if v.ready { Tone::Main } else { Tone::Plain }).disabled(!v.ready).on_click(act(FxAct::Render))))
            .children(which)
            .child(div().whitespace_nowrap().text_color(theme::c(theme::FG_3)).child(handles))
            .children(line.map(|l| help(l, tone)))
    }
}

/// The audio clip Clip View shows: the first selected clip that isn't MIDI.
pub fn first_audio_clip(song: &project::Song, ids: &[String]) -> Option<String> {
    project::first_of(song, ids, |c| !c.midi && c.notes.is_none())
}
