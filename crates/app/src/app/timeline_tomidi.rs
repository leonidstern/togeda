//! Clip › Convert to MIDI ▸ Melody, Drums, Beatbox to Drums, Chords (Leo 2026-12-11, "do recs" 1-6 of the audio and
//! voice to MIDI page): the selected audio clips, or the selected time on audio tracks, heard as notes on a new MIDI
//! track under each source track. The audio stays as it is and keeps playing. A floating panel (like Quantize Audio's)
//! sets how it's heard; Convert is one Undo step. The hearing is project::transcribe through edit::tomidi, the same
//! code as `togeda tomidi`.
use super::timeline_float::small;
use super::Timeline;
use crate::kit::{theme, Checkbox, FieldEvent, Push, Seg, Select, TextField, Tone};
use gpui::{AnyElement, AppContext, Context, Entity, Subscription, div, prelude::*, px};
use project::edit::tomidi::{self, Kind, Opts, Source};
use project::PPQ;
use std::collections::HashMap;
use std::sync::Arc;

const PANEL_W: f32 = crate::kit::theme::P_PANEL_LG;
const LABEL_W: f32 = crate::kit::theme::P_LABEL_LG;
const NUM_W: f32 = crate::kit::theme::P_NUM;
const SELECT_W: f32 = 180.0; // "1/16 Triplet"
const PREF: &str = "toMidi";
/// The source frames' rate (clips' offsets and lengths are in 48 kHz frames).
const RATE: u32 = 48000;
/// Snap to Grid's steps in ticks (0 Off) and their names.
const GRIDS: [(f64, &str); 7] = [(0.0, "Off"), (PPQ, "1/4"), (PPQ / 2.0, "1/8"), (PPQ / 4.0, "1/16"), (PPQ / 8.0, "1/32"), (PPQ / 3.0, "1/8 Triplet"), (PPQ / 6.0, "1/16 Triplet")];

/// The number fields, in this order.
#[derive(Clone, Copy, PartialEq)]
enum F { Sensitivity, Shortest, Amount }
const FIELDS: [F; 3] = [F::Sensitivity, F::Shortest, F::Amount];
fn get(o: &Opts, f: F) -> f64 { match f { F::Sensitivity => o.sensitivity * 100.0, F::Shortest => o.shortest_ms, F::Amount => o.amount * 100.0 } }
fn put(o: &mut Opts, f: F, x: f64) {
    match f {
        F::Sensitivity => o.sensitivity = (x / 100.0).clamp(0.0, 1.0),
        F::Shortest => o.shortest_ms = x.clamp(20.0, 1000.0),
        F::Amount => o.amount = (x / 100.0).clamp(0.0, 1.0),
    }
}
fn text(x: f64) -> String { format!("{:.0}", x.round()) }

/// The settings last used on this computer (the kind comes from the menu row).
fn last(kind: Kind) -> Opts {
    let mut o = Opts::new(kind);
    if let Some(j) = crate::prefs::get(PREF) {
        let n = |k: &str| j.get(k).and_then(|v| v.as_f64());
        if let Some(x) = n("sensitivity") { o.sensitivity = x.clamp(0.0, 1.0); }
        if let Some(x) = n("shortest") { o.shortest_ms = x.clamp(20.0, 1000.0); }
        if let Some(x) = n("amount") { o.amount = x.clamp(0.0, 1.0); }
        if let Some(x) = n("grid").filter(|g| GRIDS.iter().any(|(s, _)| s == g)) { o.grid = x; }
        if let Some(b) = j.get("bend").and_then(|v| v.as_bool()) { o.bend = b; }
        if let Some(b) = j.get("key").and_then(|v| v.as_bool()) { o.key = b; }
    }
    o
}
fn keep(o: &Opts) {
    crate::prefs::set(PREF, serde_json::json!({ "sensitivity": o.sensitivity, "shortest": o.shortest_ms, "amount": o.amount, "grid": o.grid, "bend": o.bend, "key": o.key }));
}

/// The open panel.
pub struct ToMidi {
    o: Opts,
    fields: Vec<(F, Entity<TextField>)>,
    error: Option<String>,
    /// Converting now (the panel stays, its button off).
    busy: bool,
    _subs: Vec<Subscription>,
}

impl Timeline {
    /// Convert to MIDI ▸ <kind>: opens the panel on that kind (again on the same kind: closes it).
    pub(super) fn to_midi(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if let Some(m) = self.to_midi.as_mut() {
            if m.o.kind == kind { return self.to_midi_close(cx); }
            m.o.kind = kind;
            m.error = None;
            return cx.notify();
        }
        if self.to_midi_sources(cx).is_empty() { *self.shared.status.lock().unwrap() = "Select audio clips, or time on audio tracks, to convert to MIDI".into(); return; }
        if self.strip.is_some() { self.strip_close(cx); }
        if self.quant.is_some() { self.quant_close(cx); }
        if self.fades.is_some() { self.fades_close(cx); }
        self.process_hide(cx); // one floating tool at a time
        let o = last(kind);
        let fields: Vec<(F, Entity<TextField>)> = FIELDS.iter().map(|&f| (f, cx.new(|cx| { let mut t = TextField::number(cx); t.set_text(text(get(&o, f)), cx); t }))).collect();
        let subs = fields.iter().map(|(f, e)| { let f = *f; cx.subscribe(e, move |t: &mut Self, e, ev: &FieldEvent, cx| {
            let Some(m) = t.to_midi.as_mut() else { return };
            match ev {
                FieldEvent::Changed(x) => if let Ok(x) = x.trim().trim_end_matches(['%', ' ', 'm', 's']).parse::<f64>() { put(&mut m.o, f, x) },
                FieldEvent::Submit(_) | FieldEvent::Cancel => { let s = text(get(&m.o, f)); e.update(cx, |e, cx| e.set_text(s, cx)); }
            }
            m.error = None;
            cx.notify();
        }) }).collect();
        self.to_midi = Some(ToMidi { o, fields, error: None, busy: false, _subs: subs });
        cx.notify();
    }
    pub(super) fn to_midi_close(&mut self, cx: &mut Context<Self>) { self.to_midi = None; cx.notify(); }

    /// What it works on: the selected time on its audio tracks, else the selected audio clips (takes left out).
    fn to_midi_sources(&self, cx: &gpui::App) -> Vec<Source> {
        let Some(doc) = self.doc.as_ref() else { return vec![] };
        let song = doc.read(cx).song.clone();
        let main = |c: &&Arc<project::types::Clip>| c.lane.as_deref().is_none_or(|l| l.is_empty()) && c.blob.is_some() && c.notes.is_none();
        if let Some(r) = self.range(cx).filter(|r| r.e > r.s && !r.tracks.is_empty()) {
            let cs: Vec<&Arc<project::types::Clip>> = song.clips.iter().filter(main).filter(|c| r.tracks.contains(&c.span.t) && c.end_tick > r.s && c.span.s < r.e).collect();
            return tomidi::sources_of(&song, cs.into_iter().map(|c| &**c), Some((r.s, r.e)));
        }
        let cs: Vec<&Arc<project::types::Clip>> = song.clips.iter().filter(main).filter(|c| self.sel.contains(&c.id)).collect();
        tomidi::sources_of(&song, cs.into_iter().map(|c| &**c), None)
    }

    fn to_midi_fail(&mut self, m: impl Into<String>, cx: &mut Context<Self>) {
        if let Some(t) = self.to_midi.as_mut() { t.error = Some(m.into()); t.busy = false; }
        cx.notify();
    }

    /// Convert: the audio read (and its hits found) through the app, heard off the window's thread, then the new
    /// tracks placed in one Undo step.
    fn to_midi_apply(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.to_midi.as_ref() else { return };
        if m.busy { return; }
        let o = m.o;
        let sources = self.to_midi_sources(cx);
        if sources.is_empty() { return self.to_midi_fail("Select audio clips, or time on audio tracks, to convert.", cx); }
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let Some(live) = self.live() else { return self.to_midi_fail(crate::panels::audio::needs_engine("Convert to MIDI"), cx) };
        let mut blobs: Vec<String> = sources.iter().filter_map(|s| song.clips.iter().find(|c| c.id == s.clip)?.blob.clone()).collect();
        blobs.sort();
        blobs.dedup();
        let owned = (*song).clone(); // the hearing runs off this thread
        keep(&o);
        if let Some(m) = self.to_midi.as_mut() { m.busy = true; m.error = None; }
        *self.shared.status.lock().unwrap() = "Listening…".into();
        let job = self.shared.job("Convert to MIDI");
        cx.spawn(async move |this, cx| {
            let _job = job;
            let mut files: HashMap<String, Vec<Vec<f32>>> = HashMap::new();
            for h in &blobs {
                match live.clone().pcm(h.clone(), RATE).await {
                    Ok(ch) if !ch.is_empty() => { files.insert(h.clone(), ch); }
                    Ok(_) => return fail(&this, cx, "A clip's audio isn't here yet. Try again in a moment.".into()),
                    Err(e) => return fail(&this, cx, format!("Can't read the audio: {e}")),
                }
            }
            let hits: HashMap<String, Vec<f64>> = if o.kind.needs_hits() {
                match live.clone().analysis(blobs.clone()).await {
                    Ok(m) => m.into_iter().map(|(h, a)| (h, a.0.clone())).collect(),
                    Err(e) => return fail(&this, cx, format!("Can't find the hits: {e}")),
                }
            } else { HashMap::new() };
            let heard = cx.background_spawn(async move {
                tomidi::hear(&owned, &sources, RATE as f64, |h| files.get(h).map(|v| v.as_slice()), |h| hits.get(h).map(|v| v.as_slice()), &o)
            }).await;
            let _ = this.update(cx, |t, cx| {
                let heard = match heard { Ok(h) => h, Err(e) => return t.to_midi_fail(e, cx) };
                if heard.iter().all(|h| h.notes.is_empty()) {
                    let what = if o.kind == Kind::Melody { "No notes heard. Turn up Sensitivity, or pick a clip with one voice or instrument." } else if o.kind == Kind::Chords { "No chords heard here." } else { "No hits heard. Pick a clip with drums or beatbox." };
                    return t.to_midi_fail(what, cx);
                }
                let done = t.write(&format!("Convert to MIDI ({})", o.kind.label()), cx, |ed| {
                    let mut made = vec![];
                    for h in heard.iter().filter(|h| !h.notes.is_empty()) { made.push((h.clone(), ed.place_heard(h)?)); }
                    Ok::<_, String>(made)
                });
                match done {
                    Some(Ok(made)) => {
                        t.to_midi = None;
                        t.sel.replace(made.iter().map(|m| m.1 .1.clone()).collect());
                        t.share_sel(cx);
                        let lines: Vec<String> = made.iter().map(|(h, _)| {
                            let unsure = h.notes.iter().filter(|n| n.sure < 0.5).count();
                            let mut s = format!("{}: {} note{}", h.name, h.notes.len(), if h.notes.len() == 1 { "" } else { "s" });
                            if !h.said.is_empty() { s += &format!(", {}", h.said); }
                            if unsure > 0 { s += &format!(" ({unsure} unsure)"); }
                            s
                        }).collect();
                        *t.shared.status.lock().unwrap() = lines.join("; ");
                    }
                    Some(Err(e)) => t.to_midi_fail(e, cx),
                    None => { if let Some(m) = t.to_midi.as_mut() { m.busy = false; } }
                }
                cx.notify();
            });
        }).detach();
    }

    /// The panel (timeline_float.rs).
    pub(super) fn to_midi_panel(&mut self, room: (f32, f32), cx: &mut Context<Self>) -> Option<AnyElement> {
        self.to_midi.as_ref()?;
        let sources = self.to_midi_sources(cx);
        let song = self.doc.as_ref()?.read(cx).song.clone();
        let m = self.to_midi.as_ref()?;
        let o = m.o;
        let mut tracks: Vec<String> = vec![];
        for s in &sources {
            if let Some(c) = song.clips.iter().find(|c| c.id == s.clip) {
                let n = song.tracks.iter().find(|t| t.id == c.span.t).map_or("Audio".to_string(), |t| t.name.clone());
                if !tracks.contains(&n) { tracks.push(n); }
            }
        }
        let what = match (sources.len(), tracks.len()) {
            (0, _) => "Select audio clips, or time on audio tracks.".to_string(),
            (n, 1) => format!("{} on {}: a new MIDI track under it.", if n == 1 { "1 clip".into() } else { format!("{n} clips") }, tracks[0]),
            (n, k) => format!("{n} clips on {k} tracks: a new MIDI track under each."),
        };
        let field = |f: F| m.fields.iter().find(|x| x.0 == f).map(|x| x.1.clone()).unwrap();
        let label = |s: &str| div().w(px(LABEL_W)).flex_none().text_color(theme::c(theme::FG_2)).child(s.to_string());
        let row = || div().flex().items_center().gap(theme::sp(2.)).min_h(px(theme::H_CTL_SM));
        let num = |f: F, unit: &'static str, on: bool| div().flex().items_center().gap(theme::sp(1.5)).when(!on, |d| d.opacity(theme::O_DISABLED))
            .child(div().w(px(NUM_W)).flex_none().child(field(f))).child(unit);
        let melody = o.kind == Kind::Melody;
        let me1 = cx.entity().downgrade();
        let mut kind = Seg::new("tomidi-kind", o.kind.word()).small();
        for k in Kind::ALL { kind = kind.item(k.word(), match k { Kind::Beatbox => "Beatbox", _ => k.label() }); }
        let kind = kind.on_change(move |id, _, cx| { let k = Kind::from_word(id.as_ref()).unwrap_or(Kind::Melody); me1.update(cx, |t, cx| if let Some(m) = t.to_midi.as_mut() { m.o.kind = k; m.error = None; cx.notify(); }).ok(); });
        let me2 = cx.entity().downgrade();
        let mut grid = Select::new("tomidi-grid", text(o.grid)).width(SELECT_W);
        for (g, n) in GRIDS { grid = grid.option(text(g), n); }
        let grid = grid.on_change(move |id, _, cx| { let g: f64 = id.parse().unwrap_or(0.0); me2.update(cx, |t, cx| if let Some(m) = t.to_midi.as_mut() { m.o.grid = g; cx.notify(); }).ok(); });
        let me3 = cx.entity().downgrade();
        let bend = Checkbox::new("tomidi-bend", "Pitch Bend", melody && o.bend).disabled(!melody)
            .on_toggle(move |on, _, cx| { me3.update(cx, |t, cx| if let Some(m) = t.to_midi.as_mut() { m.o.bend = on; cx.notify(); }).ok(); });
        let me4 = cx.entity().downgrade();
        let key = Checkbox::new("tomidi-key", "Snap to Key", melody && o.key).disabled(!melody)
            .on_toggle(move |on, _, cx| { me4.update(cx, |t, cx| if let Some(m) = t.to_midi.as_mut() { m.o.key = on; cx.notify(); }).ok(); });
        let how = match o.kind {
            Kind::Melody => "One voice or instrument as notes. Pitch Bend keeps its slides and vibrato. Snap to Key moves notes a little off the project's scale (or the key the notes say) onto it.",
            Kind::Drums => "Each hit as a note on its General MIDI key: Kick, Snare, Hat, Open Hat, Cymbal, Toms, Perc.",
            Kind::Beatbox => "Mouth sounds as drums: low thumps a Kick, hisses a Hat, the rest a Snare.",
            Kind::Chords => "A chord a beat, held as bass and triad, named as it plays.",
        };
        let ready = !sources.is_empty() && !m.busy;
        let (c1, c2) = (cx.entity().downgrade(), cx.entity().downgrade());
        let body = div().flex().flex_col().gap(theme::sp(2.))
            .child(small(what, theme::FG_2))
            .child(row().child(label("Convert")).child(kind))
            .child(row().child(label("Sensitivity")).child(num(F::Sensitivity, "%", melody)))
            .child(row().child(label("Shortest Note")).child(num(F::Shortest, "ms", melody)))
            .child(row().child(label("Snap to Grid")).child(grid))
            .child(row().child(label("Amount")).child(num(F::Amount, "%", o.grid > 0.0)))
            .child(row().child(div().w(px(LABEL_W)).flex_none()).child(bend).child(key))
            .child(small(format!("{how} The audio stays and keeps playing."), theme::FG_2))
            .when_some(m.error.clone(), |d, e| d.child(div().text_color(theme::c(theme::DANGER)).child(e)))
            .child(div().flex().justify_end().gap(theme::sp(2.))
                .child(Push::new("tomidi-cancel", "Cancel").on_click(move |_, _, cx| { c1.update(cx, |t, cx| t.to_midi_close(cx)).ok(); }))
                .child(Push::new("tomidi-ok", if m.busy { "Listening…" } else { "Convert" }).tone(Tone::Main).disabled(!ready)
                    .on_click(move |_, _, cx| { c2.update(cx, |t, cx| t.to_midi_apply(cx)).ok(); })));
        Some(self.float_panel("tomidi-panel", "Convert to MIDI", PANEL_W, room, |t, cx| t.to_midi_close(cx), body, cx))
    }
}

fn fail(this: &gpui::WeakEntity<Timeline>, cx: &mut gpui::AsyncApp, m: String) {
    let _ = this.update(cx, |t, cx| { *t.shared.status.lock().unwrap() = m.clone(); t.to_midi_fail(m, cx); });
}
