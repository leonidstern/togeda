//! The toolbar's values drag as in Live (Leo 2026-12-05, "recs" on the number drag options 1-5): a press on Tempo,
//! the signature, Position or the loop fields and a drag up makes it more, down less, Shift for fine; the part under
//! the press moves alone (a tempo's whole BPM or its hundredths, the signature's beats or unit, a bar, beat or
//! sixteenth). A single click picks it instead: an accent ring, ↑/↓ step it (Shift: 10 BPM, a bar) until Esc, a click
//! elsewhere or the focus going. The arithmetic is editor_core's `value_drag`, the press and the pointer the kit's.
use super::timeline_toolbar::Field;
use super::Timeline;
use crate::kit::ValueDrag;
use editor_core::value_drag::{self as vd, Part};
use gpui::{Context, Window};
use project::PPQ;

/// Which part of a toolbar value a press is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bit {
    /// A tempo's whole BPM, or its hundredths.
    Whole,
    Decimals,
    /// The signature's beats, or its unit.
    Num,
    Den,
    /// A bars.beats.sixteenths part.
    Part(Part),
}

/// The toolbar's values when a press or a key began (a drag goes from these, never from its own last step).
#[derive(Clone, Copy, Debug)]
pub struct Base {
    pub bpm: f64,
    pub sig: (u32, u32),
    /// Position, in ticks.
    pub pos: f64,
    /// The loop, in beats, and whether one was set (none: the fields read 1.1.1 and four bars).
    pub ls: f64,
    pub le: f64,
    pub has: bool,
    pub on: bool,
    /// The loop exactly as it was, "no loop" included: a canceled loop drag puts it back (CodeRabbit on #737).
    pub lp: crate::looping::Loop,
    /// The signature a drag edits, caught at the press: the bar of the change in force at the playhead, 0 for the
    /// opening one. An earlier write in the same drag can move bar lines past the playhead; the target stays (#737).
    pub sig_bar: f64,
}

/// A held toolbar value.
#[derive(Clone, Debug)]
pub struct TbDrag {
    pub f: Field,
    pub bit: Bit,
    pub vd: ValueDrag,
    pub base: Base,
    /// The project's writes are one Undo step (tempo, signature) while it is held.
    held: bool,
    /// The tempo shown and heard but not written yet (rec 7): the let-go writes it, once.
    tempo: Option<f64>,
}

/// How far a value goes: a drag of `dy` points up (Shift fine), or `n` arrow steps (Shift bigger).
#[derive(Clone, Copy, Debug)]
pub enum Steps { Drag { dy: f32, fine: bool }, Keys { n: i64, shift: bool } }

impl Timeline {
    pub(super) fn tb_base(&self, cx: &gpui::App) -> Option<Base> {
        let m = self.doc.as_ref()?.read(cx).song.tempo.clone()?;
        let pos = self.position() * PPQ;
        let has = self.looped.has();
        let (ls, le) = if has { (self.looped.s, self.looped.e) } else { (0.0, 4.0 * m.ticks_per_bar_at(0.0) / PPQ) };
        let bar = m.bar_at(pos) + 1e-6;
        let sig_bar = m.sigs.iter().filter(|x| x.bar <= bar).map(|x| x.bar).fold(0.0, f64::max);
        Some(Base { bpm: m.bpm_at(pos), sig: m.sig_at(pos), pos, ls, le, has, on: self.looped.on, lp: self.looped, sig_bar })
    }

    /// A press on a part of a toolbar value: held until it lets go (`tb_drag_up`); a drag moves it, a click picks it.
    pub(in crate::app) fn tb_press(&mut self, f: Field, bit: Bit, x: f32, y: f32, cx: &mut Context<Self>) {
        // A press left over from a drag whose let-go never came ends first: its Undo step closed, the pointer back.
        self.tb_drag_cancel(false, cx);
        let Some(base) = self.tb_base(cx) else { return };
        self.tb.vdrag = Some(TbDrag { f, bit, vd: ValueDrag::press_by(cx.entity_id().as_u64(), x, y), base, held: false, tempo: None });
        cx.notify();
    }

    pub(in crate::app) fn tb_drag_move(&mut self, x: f32, y: f32, fine: bool, cx: &mut Context<Self>) {
        let Some(d) = self.tb.vdrag.as_mut() else { return };
        let Some(dy) = d.vd.up(x, y) else { return };
        let (f, bit, base) = (d.f, d.bit, d.base);
        if !d.held && matches!(f, Field::Bpm | Field::Sig) {
            d.held = true;
            if let Some(doc) = self.doc.clone() { doc.update(cx, |d, _| d.hold_keys()); }
        }
        self.tb.picked = None;
        self.tb_set(f, bit, base, Steps::Drag { dy, fine }, cx);
        cx.notify();
    }

    /// A toolbar value being dragged now (its writes are one Undo step until it lets go). A press alone isn't: the
    /// window's inactive let-go still runs then (CodeRabbit on #737).
    pub(in crate::app) fn value_held(&self) -> bool { self.tb.vdrag.as_ref().is_some_and(|d| d.held || d.vd.moved) }
    /// The tempo being dragged now: its steps go to the engine spliced in past the playhead (rec 8).
    pub(in crate::app) fn tempo_held(&self) -> bool { self.tb.vdrag.as_ref().is_some_and(|d| d.held && d.f == Field::Bpm) }
    /// A drag's tempo shown but not written yet: written now, inside the drag's Undo step (before its let-go).
    fn tb_write_tempo(&mut self, d: &TbDrag, cx: &mut Context<Self>) {
        if let Some(v) = d.tempo { let at = d.base.pos; self.write("Tempo", cx, |e| e.set_tempo(v, at)); }
    }

    /// A toolbar drag ended without its let-go (Esc, the window let go of, a new press): with `restore` the values from
    /// before it, then its Undo step closed and the pointer back.
    pub(super) fn tb_drag_cancel(&mut self, restore: bool, cx: &mut Context<Self>) {
        let Some(mut d) = self.tb.vdrag.take() else { return };
        d.vd.end();
        match (restore && d.vd.moved, d.f) {
            // Tempo and signature: the drag's Undo step is taken back, out of Redo's reach: the exact inverse (a tempo
            // inside a ramp keeps its ramp; CodeRabbit on #737).
            // A tempo only shown (rec 7) has nothing to take back: the song is read again.
            (true, Field::Bpm | Field::Sig) => if let Some(doc) = self.doc.clone() {
                let shown = d.tempo.is_some();
                doc.update(cx, |d, cx| { if !d.cancel_held(cx) && shown { d.changed(cx); } });
            },
            // The loop and the playhead are this person's, not in the project's Undo: put back as they were.
            (true, Field::LoopStart | Field::LoopLen) => self.set_loop(d.base.lp, true, cx),
            (true, Field::Position) => self.relocate(d.base.pos / PPQ),
            (false, _) => if d.held {
                self.tb_write_tempo(&d, cx);
                if let Some(doc) = self.doc.clone() { doc.update(cx, |d, cx| d.let_go(cx)); }
            },
        }
        cx.notify();
    }

    /// It let go: a drag ends (one Undo step, the pointer back where the press was); a click picks the value.
    pub(super) fn tb_drag_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut d) = self.tb.vdrag.take() else { return };
        d.vd.end();
        if d.held {
            self.tb_write_tempo(&d, cx);
            if let Some(doc) = self.doc.clone() { doc.update(cx, |d, cx| d.let_go(cx)); }
        }
        if !d.vd.moved { self.tb_pick(d.f, d.bit, window, cx); }
        cx.notify();
    }

    /// A let-go with no window (tests): the drag ends, one Undo step.
    #[cfg(test)]
    pub(in crate::app) fn tb_drag_up_for_test(&mut self, cx: &mut Context<Self>) {
        let Some(mut d) = self.tb.vdrag.take() else { return };
        d.vd.end();
        if d.held {
            self.tb_write_tempo(&d, cx);
            if let Some(doc) = self.doc.clone() { doc.update(cx, |d, cx| d.let_go(cx)); }
        }
    }
    /// A single click on a value: it takes the arrows (the ring shows), the timeline gets them back on Esc, a click
    /// elsewhere or the focus going.
    pub(super) fn tb_pick(&mut self, f: Field, bit: Bit, window: &mut Window, cx: &mut Context<Self>) {
        let h = self.tb.pick_focus.get_or_insert_with(|| cx.focus_handle()).clone();
        self.tb.picked = Some((f, bit));
        window.focus(&h, cx);
        if !self.tb.pick_sub {
            self.tb.pick_sub = true;
            self._subs.push(cx.on_blur(&h, window, |this, _, cx| { this.tb.picked = None; cx.notify(); }));
        }
        cx.notify();
    }

    /// ↑/↓ on the picked value (`n` steps, Shift bigger).
    pub(super) fn tb_pick_step(&mut self, n: i64, shift: bool, cx: &mut Context<Self>) {
        let (Some((f, bit)), Some(base)) = (self.tb.picked, self.tb_base(cx)) else { return };
        self.tb_set(f, bit, base, Steps::Keys { n, shift }, cx);
        cx.notify();
    }

    /// Esc on a picked value: the arrows go back to the timeline.
    pub(super) fn tb_pick_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tb.picked = None;
        let h = self.focus.clone();
        window.focus(&h, cx);
        cx.notify();
    }

    /// The value `f` from `base` moved by `steps` on its part `bit`.
    pub(super) fn tb_set(&mut self, f: Field, bit: Bit, base: Base, steps: Steps, cx: &mut Context<Self>) {
        let Some(m) = self.doc.as_ref().and_then(|d| d.read(cx).song.tempo.clone()) else { return };
        // Whole steps of a by-part value or the signature: a drag's, or the keys' (Shift on a part: a bar).
        let n = match steps { Steps::Drag { dy, fine } => vd::steps(dy, fine), Steps::Keys { n, .. } => n };
        let part = |p: Part| match steps { Steps::Keys { shift, .. } => vd::arrow_part(p, shift), Steps::Drag { .. } => p };
        match (f, bit) {
            (Field::Bpm, b) => {
                let dec = b == Bit::Decimals;
                let step = vd::tempo_step(dec);
                let v = match steps {
                    Steps::Drag { dy, fine } => vd::number_after(base.bpm, dy, fine, step, project::tempo::MIN_BPM, project::tempo::MAX_BPM),
                    Steps::Keys { n, shift } => vd::number_stepped(base.bpm, n, shift, step, if dec { 1.0 } else { 10.0 }, project::tempo::MIN_BPM, project::tempo::MAX_BPM),
                };
                if (v - m.bpm_at(base.pos)).abs() > 1e-9 {
                    // A held drag shows and plays each step without writing it (rec 7: each write read the whole song
                    // again, 14-18 ms a step on a real project); the let-go writes the last one.
                    let held = self.tb.vdrag.as_ref().is_some_and(|d| d.held && d.f == Field::Bpm);
                    let shown = held && self.doc.clone().is_some_and(|doc| doc.update(cx, |d, cx| d.preview_tempo(v, base.pos, cx)));
                    if shown { if let Some(d) = self.tb.vdrag.as_mut() { d.tempo = Some(v); } }
                    else { self.write("Tempo", cx, |e| e.set_tempo(v, base.pos)); }
                }
            }
            (Field::Sig, b) => {
                let (n0, d0) = base.sig;
                let (nn, dd) = if b == Bit::Den { (n0, vd::sig_den_after(d0, n)) } else { (vd::sig_num_after(n0, n), d0) };
                // The change in force at the press (CodeRabbit on #737), edited alone for the whole drag.
                let target = if base.sig_bar > 0.0 { m.sigs.iter().find(|x| x.bar == base.sig_bar) } else { None };
                if base.sig_bar > 0.0 && target.is_none() { return; }
                let now = target.map_or_else(|| m.sig_at(0.0), |x| (x.n, x.d));
                if (nn, dd) != now {
                    match target {
                        Some(x) => { let (id, b) = (x.id.clone(), x.bar); self.write("Time Signature Change", cx, |e| e.edit_sigs(&[(Some(id), b, nn as f64, dd)], &[])); }
                        None => { self.write("Time Signature", cx, |e| e.set_sig(nn, dd)); }
                    }
                }
            }
            (Field::Position, b) => {
                // Moves the playhead while stopped (playing, the position is the music's).
                if self.want_playing { return; }
                let p = part(if let Bit::Part(p) = b { p } else { Part::Beat });
                let t = vd::part_after(base.pos, p, n, m.ticks_per_bar_at(base.pos), m.beat_ticks_at(base.pos), 0.0);
                self.relocate(t / PPQ);
            }
            (Field::LoopStart, b) => {
                let p = part(if let Bit::Part(p) = b { p } else { Part::Bar });
                let s0 = base.ls * PPQ;
                let s = vd::part_after(s0, p, n, m.ticks_per_bar_at(s0), m.beat_ticks_at(s0), 0.0) / PPQ;
                let l = crate::looping::Loop { on: base.on, s, e: s + (base.le - base.ls) };
                self.set_loop(l, true, cx);
            }
            (Field::LoopLen, b) => {
                let p = part(if let Bit::Part(p) = b { p } else { Part::Bar });
                let s0 = base.ls * PPQ;
                let (bar, beat) = (m.ticks_per_bar_at(s0), m.beat_ticks_at(s0));
                let len = vd::part_after((base.le - base.ls) * PPQ, p, n, bar, beat, beat / 4.0) / PPQ;
                let l = crate::looping::Loop { on: base.on || !base.has, s: base.ls, e: base.ls + len };
                self.set_loop(l, true, cx);
            }
        }
    }

    /// What the toolbar's values read, for scripts: "Position Tempo Signature | Loop Start Loop Length", and the
    /// picked value.
    pub(in crate::app) fn toolbar_glance(&self, cx: &gpui::App) -> (String, String) {
        let t = |f| self.tb_text(f, cx);
        let vals = format!("{} {} {} | {} {}", t(Field::Position), t(Field::Bpm).trim_end_matches(" BPM"), t(Field::Sig), t(Field::LoopStart), t(Field::LoopLen));
        let picked = self.tb.picked.map_or(String::new(), |(f, b)| format!("{f:?} {b:?}"));
        (vals, picked)
    }
}
