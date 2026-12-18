//! Pro Tools' clip verbs on the timeline (web main.tsx `crossfade`, `trimToRange`, `heal`, `repeatSel`, `normalize`,
//! `reverse`, `muteClips`, `lockClips`, `renameClip`): Crossfade (F) and Remove Crossfade, Trim Clip ▸, Heal, Repeat…,
//! Normalize…, Reverse, Mute Clip, Lock Clip, Rename Clip…, Reset Clip Gain. The plans are editor_core::clipverbs; each
//! verb here writes its plan as one named Undo step and says what it did in the status line. Repeat, Normalize and Rename
//! ask one value in a small floating panel (`Ask`). Reverse and Normalize read the clip's audio through the app.
use project::util::plural;
use super::timeline_float::small;
use super::Timeline;
use crate::kit::{theme, FieldEvent, Push, TextField, Tone};
use editor_core::clipverbs as cv;
use gpui::{AnyElement, Context, Entity, Subscription, Window, div, prelude::*};
use project::edit::ClipFields;
use project::types::Clip;

/// What a panel asks.
#[derive(Clone, Debug, PartialEq)]
pub enum AskKind { Repeat, Normalize, RenameClip(String), FindTrack, Spot }

/// The open panel: one text field, Return or the main button goes.
pub struct Ask {
    kind: AskKind,
    field: Entity<TextField>,
    /// Normalize on several clips: every clip to the peak, or the loudest one with the rest keeping their balance.
    each: bool,
    error: Option<String>,
    _sub: Subscription,
}

/// A file and the channel a clip plays; what Reverse writes: (new file, its name, frames, each clip's place in it).
type Key = (String, Option<i64>);
type Reversed = (String, String, f64, Vec<(Clip, f64, cv::Points, cv::Points)>);

const PANEL_W: f32 = crate::kit::theme::P_PANEL;
const PREF_PEAK: &str = "normalizePeak";


impl Timeline {
    pub(crate) fn tell(&self, m: impl Into<String>) { *self.shared.status.lock().unwrap() = m.into(); }
    pub(super) fn song_now(&self, cx: &gpui::App) -> Option<std::rc::Rc<project::Song>> { self.doc.as_ref().map(|d| d.read(cx).song.clone()) }
    /// The selected time as the plans take it: (start, end, tracks).
    pub(super) fn range_tuple(&self, cx: &gpui::App) -> Option<(f64, f64, Vec<String>)> { self.range(cx).filter(|r| r.e > r.s).map(|r| (r.s, r.e, r.tracks)) }
    /// The clips `verb_clips` gives, shared rather than copied: for what only reads them (the menus' checks and
    /// marks, which run on each selection change; copying every clip made Select All in a big session slow).
    pub(super) fn verb_clips_shared(&self, cx: &gpui::App) -> Vec<std::sync::Arc<Clip>> {
        let Some(song) = self.song_now(cx) else { return vec![] };
        project::clips_of(&song, &self.picked_clips(cx)).into_iter().cloned().collect()
    }
    /// The clips a verb acts on (the selected time's, else the selected ones), audio or MIDI, in the main lane or a take lane.
    pub(super) fn verb_clips(&self, cx: &gpui::App) -> Vec<Clip> {
        self.verb_clips_shared(cx).iter().map(|c| (**c).clone()).collect()
    }
    /// Locked clips set aside (with the line that says so); what is left may change.
    pub(super) fn unlocked(&self, clips: Vec<Clip>) -> Vec<Clip> {
        let n = clips.iter().filter(|c| c.lock).count();
        if n > 0 { self.tell(cv::locked_words(n)); }
        clips.into_iter().filter(|c| !c.lock).collect()
    }

    // ---------- Crossfade ----------

    /// F: crossfades where clips meet, inside the selected time or between the selected clips.
    pub(super) fn crossfade(&mut self, cx: &mut Context<Self>) {
        let Some(song) = self.song_now(cx) else { return };
        let range = self.range_tuple(cx);
        let r = range.as_ref().map(|(s, e, t)| (*s, *e, t.as_slice()));
        let sel = self.sel.ids().to_vec();
        let made = cv::crossfade(&song, r, &sel);
        if made.is_empty() {
            // A range with no edit in it: clips that start in it fade in to its end, those that end in it fade out.
            if let Some((s, e, t)) = r {
                let f = cv::fade_range(&song, s, e, t);
                if !f.is_empty() {
                    let n = f.len();
                    let edits: Vec<_> = f.into_iter().map(|(id, v, xf)| (id, v, xf, None)).collect();
                    self.write("Crossfade", cx, |e| e.set_fades(&edits));
                    return self.tell(format!("Faded {} in the range", plural(n, "clip")));
                }
            }
            return self.tell(if range.is_some() { "No clips meet in the selection: a crossfade goes where one clip ends and the next starts" }
                else { "Select clips that sit end to end, or time across the edit, to crossfade them" });
        }
        let n = made.iter().filter(|r| r.2.is_some()).count();
        let edits: Vec<_> = made.into_iter().map(|(id, f, xf)| (id, f, xf, None)).collect();
        self.write("Crossfade", cx, |e| e.set_fades(&edits));
        self.tell(format!("Crossfaded {}{}", plural(n, "edit"), if range.is_some() { String::new() } else { format!(", {} ms up to each", cv::XFADE_MS) }));
    }
    /// Remove Crossfade: the crossfades at these edits (the selected time's, or next to the selected clips) go.
    pub(super) fn remove_crossfade(&mut self, cx: &mut Context<Self>) {
        let Some(song) = self.song_now(cx) else { return };
        let range = self.range_tuple(cx);
        let r = range.as_ref().map(|(s, e, t)| (*s, *e, t.as_slice()));
        let out = cv::remove_crossfades(&song, r, self.sel.ids());
        if out.is_empty() { return self.tell("No crossfades here"); }
        let n = out.len() / 2; // each edit gives its two clips
        let edits: Vec<_> = out.into_iter().map(|(id, f, xf)| (id, f, xf, None)).collect();
        self.write("Remove Crossfade", cx, |e| e.set_fades(&edits));
        self.tell(format!("Removed {}", plural(n, "crossfade")));
    }

    // ---------- Trim Clip ▸ ----------

    fn write_spans(&mut self, name: &str, list: Vec<(String, project::types::Span)>, cx: &mut Context<Self>) {
        self.write(name, cx, |e| for (id, span) in &list { e.set_span(id, span.clone(), true); });
    }
    /// Trim to Selection (Option+Shift+T): the clips the selected time touches lose what lies outside it.
    pub(super) fn trim_to_selection(&mut self, cx: &mut Context<Self>) {
        let Some((s, e, tracks)) = self.range_tuple(cx) else { return self.tell("Select time first: Trim to Selection cuts the clips to it") };
        let Some(song) = self.song_now(cx) else { return };
        let clips: Vec<Clip> = song.clips.iter().filter(|c| c.lane.is_none() && tracks.contains(&c.span.t) && c.span.s < e && c.span.s + project::edit::length_ticks(&song, c) > s).map(|c| (**c).clone()).collect();
        let clips = self.unlocked(clips);
        let list = cv::trim_to_range(&song, &clips.iter().collect::<Vec<_>>(), s, e);
        if list.is_empty() { return self.tell("The clips already end at the selection's edges"); }
        let n = list.len();
        self.write_spans("Trim to Selection", list, cx);
        self.tell(format!("Trimmed {} to the selection", plural(n, "clip")));
    }
    /// Trim Start / End to Insert Line (Option+Shift+[ and ]): the selected clips, or the clips under the insert line.
    pub(super) fn trim_to_insert(&mut self, start: bool, cx: &mut Context<Self>) {
        let Some(song) = self.song_now(cx) else { return };
        let at = self.insert(cx).map(|i| i.tick).unwrap_or(self.position() * project::PPQ);
        let ids = self.sel.ids().to_vec();
        let track = self.insert(cx).map(|i| i.track).or_else(|| self.doc.as_ref().and_then(|d| d.read(cx).selected_track.clone()));
        let clips: Vec<Clip> = song.clips.iter().filter(|c| c.lane.is_none() && c.notes.is_none()
            && if ids.is_empty() { Some(&c.span.t) == track.as_ref() && at > c.span.s && at < c.span.s + project::edit::length_ticks(&song, c) } else { ids.contains(&c.id) })
            .map(|c| (**c).clone()).collect();
        let clips = self.unlocked(clips);
        let list = cv::trim_to_edge(&song, &clips.iter().collect::<Vec<_>>(), at, start);
        if list.is_empty() { return self.tell(format!("Click inside a clip first: its {} moves to the insert line", if start { "start" } else { "end" })); }
        let n = list.len();
        self.write_spans(if start { "Trim Start to Insert Line" } else { "Trim End to Insert Line" }, list, cx);
        self.tell(format!("Trimmed {}", plural(n, "clip")));
    }
    /// Trim End to Next Clip / Trim Start to Previous Clip: each selected clip meets its neighbor in its lane.
    pub(super) fn trim_to_neighbor(&mut self, next: bool, cx: &mut Context<Self>) {
        let Some(song) = self.song_now(cx) else { return };
        let clips = self.unlocked(self.verb_clips(cx).into_iter().filter(|c| c.notes.is_none()).collect());
        if clips.is_empty() { return self.tell(format!("Select clips first: each one's {} the {}", if next { "end meets" } else { "start meets" }, if next { "next clip" } else { "clip before it" })); }
        let (list, short) = cv::trim_to_neighbor(&song, &clips.iter().collect::<Vec<_>>(), next);
        if list.is_empty() { return self.tell(format!("No {} clip to meet, or the clips already touch it", if next { "next" } else { "earlier" })); }
        let n = list.len();
        self.write_spans(if next { "Trim to Next Clip" } else { "Trim to Previous Clip" }, list, cx);
        self.tell(format!("Trimmed {} to {}{}", plural(n, "clip"), if next { "the next clip" } else { "the clip before" },
            if short > 0 { format!("; {short} ran out of audio first") } else { String::new() }));
    }

    // ---------- Heal, Repeat ----------

    /// Cmd+J: joins pieces of one recording that sit end to end again (Pro Tools' Heal Separation).
    pub(super) fn heal(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.verb_clips(cx).into_iter().map(|c| c.id).collect();
        if ids.is_empty() { return self.tell("Select clips first: Heal joins pieces of one clip that sit end to end"); }
        let left = self.write("Heal", cx, |e| e.heal(&ids)).unwrap_or_default();
        if left.is_empty() { return self.tell("Nothing to heal: Heal joins pieces of one clip that sit end to end with the same gain"); }
        self.tell(format!("Healed {} into {}", plural(ids.len(), "clip"), plural(left.len(), "clip")));
        self.sel.replace(left);
        self.share_sel(cx);
    }
    /// Repeat: the selection (clips or time) `n` more times, end to end, one Undo step.
    fn repeat_now(&mut self, n: usize, cx: &mut Context<Self>) {
        let rows = self.rows();
        let range = self.range(cx);
        let ids = self.sel.ids().to_vec();
        if range.is_none() && ids.is_empty() { return self.tell("Select clips or time first: Repeat places copies of it end to end"); }
        let last = self.write("Repeat", cx, |e| {
            let (mut r, mut made, mut clips) = (range.clone(), vec![], ids.clone());
            for _ in 0..n {
                if let Some(cur) = r.clone() {
                    match editor_core::ranges::duplicate_range(e, &rows, &cur) { Some((next, m)) => { r = Some(next); made = m; } None => break }
                } else { clips = e.duplicate(&clips); made = clips.clone(); }
            }
            (r, made)
        });
        if let Some((r, made)) = last {
            self.sel.replace(made);
            self.share_sel(cx);
            if let Some(r) = r { self.play_from = Some(r.s / project::PPQ); self.set_marks(Some(r), None, cx); }
        }
        self.tell(if n == 1 { "Repeated once".to_string() } else { format!("Repeated {n} times") });
    }

    // ---------- Mute, Lock, Rename, Reset gain ----------

    /// Mute Clip (Control+M): the picked clips mute, or unmute when they all are.
    pub(super) fn mute_clips(&mut self, cx: &mut Context<Self>) {
        let clips = self.verb_clips(cx);
        if clips.is_empty() {
            // Live's 0 deactivates what is selected: with no clips, the selected track.
            if crate::commands::KeySet::saved() == crate::commands::KeySet::Live && self.doc.as_ref().is_some_and(|d| d.read(cx).selected_track.is_some()) {
                return self.mute_menu_track(cx);
            }
            return self.tell("Select clips first: Mute Clip silences them");
        }
        let on = !clips.iter().all(|c| c.mute);
        let ids: Vec<String> = clips.iter().map(|c| c.id.clone()).collect();
        self.write(if on { "Mute Clip" } else { "Unmute Clip" }, cx, |e| e.set_clip_look(&ids, Some(on), None, None));
    }
    /// Lock Clip: the picked clips lock, or unlock when they all are.
    pub(super) fn lock_clips(&mut self, cx: &mut Context<Self>) {
        let clips = self.verb_clips(cx);
        if clips.is_empty() { return self.tell("Select clips first: Lock Clip keeps them where they are"); }
        let on = !clips.iter().all(|c| c.lock);
        let ids: Vec<String> = clips.iter().map(|c| c.id.clone()).collect();
        self.write(if on { "Lock Clip" } else { "Unlock Clip" }, cx, |e| e.set_clip_look(&ids, None, None, Some(on)));
        self.tell(if on { format!("Locked {}: {} stay where {} {} until unlocked", plural(ids.len(), "clip"), if ids.len() == 1 { "it" } else { "they" }, if ids.len() == 1 { "it" } else { "they" }, if ids.len() == 1 { "is" } else { "are" }) }
            else { format!("Unlocked {}", plural(ids.len(), "clip")) });
    }
    /// Clip Color: palette index `i`, None for the track's own. With a time selection, splits at its edges and colors the parts inside.
    pub(super) fn clip_color(&mut self, i: Option<i64>, cx: &mut Context<Self>) {
        if let Some(r) = self.range(cx) {
            self.write("Clip Color", cx, |e| e.color_range(&r.tracks, r.s, r.e, i));
            return;
        }
        let ids: Vec<String> = self.verb_clips(cx).into_iter().map(|c| c.id).collect();
        if ids.is_empty() { return self.tell("Select clips first: Clip Color paints them"); }
        self.write("Clip Color", cx, |e| e.set_clip_look(&ids, None, Some(i), None));
    }
    /// Clip Gain › Reset Clip Gain: the picked clips back to 0 dB.
    pub(super) fn reset_gain(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.verb_clips(cx).into_iter().map(|c| c.id).collect();
        if ids.is_empty() { return self.tell("Select clips first: Reset Clip Gain sets them back to 0 dB"); }
        self.write("Reset Clip Gain", cx, |e| for id in &ids { e.set_clip(id, ClipFields { gain_db: Some(0.0), ..Default::default() }); });
    }

    // ---------- Normalize, Reverse (read the clip's audio through the app) ----------

    fn normalize_now(&mut self, target: f64, each: bool, cx: &mut Context<Self>) {
        let Some(live) = self.live() else { return self.tell(crate::panels::audio::needs_engine("Normalize")) };
        let clips: Vec<Clip> = self.verb_clips(cx).into_iter().filter(|c| c.blob.is_some() && c.notes.is_none()).collect();
        if clips.is_empty() { return self.tell("Select clips first: Normalize sets their clip gain so they peak at a level you type"); }
        let keys: Vec<(String, Option<i32>)> = clips.iter().map(|c| (c.blob.clone().unwrap_or_default(), c.ch.map(|x| x as i32))).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        self.tell("Reading the audio's level…");
        cx.spawn(async move |this, cx| {
            let got = live.levels(keys).await;
            let _ = this.update(cx, |t, cx| {
                let levels = match got { Ok(l) => l, Err(e) => return t.tell(format!("Can't read the audio's level: {e}")) };
                let peaks: Vec<f64> = clips.iter().map(|c| levels.get(&(c.blob.clone().unwrap_or_default(), c.ch.map(|x| x as i32))).map_or(f64::NEG_INFINITY, |l| cv::peak_db(l, project::edit::cutting::LEVEL_BLOCK, c))).collect();
                if !peaks.iter().any(|p| p.is_finite()) { return t.tell("Those clips are silent: there's nothing to normalize"); }
                let gains = cv::normal_gains(&clips.iter().map(|c| c.gain_db).collect::<Vec<_>>(), &peaks, target, each);
                t.write("Normalize", cx, |e| for (c, g) in clips.iter().zip(&gains) { if *g != c.gain_db { e.set_clip(&c.id, ClipFields { gain_db: Some(*g), ..Default::default() }); } });
                t.tell(if clips.len() == 1 { format!("Clip gain {} dB: the clip peaks at {} dBFS", editor_core::typo::signed(gains[0], 1), editor_core::typo::minus(&target.to_string())) }
                    else { format!("Normalized {} to {} dBFS{}", plural(clips.len(), "clip"), editor_core::typo::minus(&target.to_string()), if each { " each" } else { " at the loudest" }) });
                cx.notify();
            });
        }).detach();
    }

    /// Reverse (Option+Shift+R): each clip plays its audio backwards from a new file, with two seconds of handles either
    /// side so it can still be trimmed. Clips on the same file share one reversed copy.
    pub(crate) fn reverse_clips(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live() else { return self.tell(crate::panels::audio::needs_engine("Reverse")) };
        let Some(song) = self.song_now(cx) else { return };
        let clips: Vec<Clip> = self.verb_clips(cx).into_iter().filter(|c| c.blob.is_some() && c.notes.is_none() && c.lane.is_none()).collect();
        if clips.is_empty() { return self.tell("Select a clip to reverse"); }
        let mut groups: Vec<(Key, Vec<Clip>)> = vec![];
        for c in clips {
            let k = (c.blob.clone().unwrap_or_default(), c.ch);
            match groups.iter_mut().find(|g| g.0 == k) { Some(g) => g.1.push(c), None => groups.push((k, vec![c])) }
        }
        let (rate, song_rate) = (song.rate as u32, song.rate);
        let peaks = self.data.peaks.clone();
        self.tell("Reversing…");
        cx.spawn(async move |this, cx| {
            let mut made: Vec<Reversed> = vec![];
            for ((hash, ch), list) in groups {
                let all = match live.clone().pcm(hash.clone(), rate).await {
                    Ok(a) if !a.is_empty() => a,
                    Ok(_) => { let _ = this.update(cx, |t, _| t.tell("A clip's audio isn't here yet. Try again in a moment")); return; }
                    Err(e) => { let _ = this.update(cx, |t, _| t.tell(format!("Can't read the audio: {e}"))); return; }
                };
                let src: Vec<Vec<f32>> = match ch { Some(c) => vec![all.get(c as usize).unwrap_or(&all[0]).clone()], None => all.iter().take(2).cloned().collect() };
                let frames = src[0].len() as f64;
                let (mut lo, mut hi) = (f64::INFINITY, 0.0f64);
                for c in &list { lo = lo.min(c.span.o); hi = hi.max(c.span.o + c.span.n); }
                let (lo, hi) = ((lo - cv::HANDLE).max(0.0), (hi + cv::HANDLE).min(frames));
                let (a, b) = (lo as usize, hi as usize);
                let rev: Vec<Vec<f32>> = src.iter().map(|c| c[a..b.min(c.len())].iter().rev().copied().collect()).collect();
                let name: String = format!("{} Reversed.wav", list[0].name.chars().take(50).collect::<String>());
                let wav = project::edit::kit::pad_wav(&rev, rate);
                match live.clone().import(name.clone(), wav, song_rate).await {
                    Ok((h, n, pk)) => {
                        if let Some(pk) = pk { peaks.lock().unwrap().insert(h.clone(), pk); }
                        made.push((h, name, n, list.iter().map(|c| { let (o, gp, wm) = cv::reversed_place(c, lo, hi); (c.clone(), o, gp, wm) }).collect()));
                    }
                    Err(e) => { let _ = this.update(cx, |t, _| t.tell(format!("Can't keep the reversed audio: {e}"))); return; }
                }
            }
            let _ = this.update(cx, |t, cx| {
                let n: usize = made.iter().map(|m| m.3.len()).sum();
                t.write("Reverse", cx, |e| for (h, name, frames, list) in &made {
                    e.add_file(h, name, *frames, None, false);
                    for (c, o, gp, wm) in list { let wm: Vec<project::tempo::WarpMarker> = wm.iter().map(|&(f, b)| project::tempo::WarpMarker { f, b }).collect(); e.reverse_clip(&c.id, h, *o, gp, &wm); }
                });
                t.tell(format!("Reversed {}. Cmd+Z plays {} forwards again", plural(n, "clip"), if n == 1 { "it" } else { "them" }));
                cx.notify();
            });
        }).detach();
    }

    // ---------- The panel ----------

    pub(super) fn ask_open(&mut self, kind: AskKind, window: &mut Window, cx: &mut Context<Self>) {
        let (text, empty) = match &kind {
            AskKind::Repeat => ("2".to_string(), "Number of repeats"),
            AskKind::Normalize => (crate::prefs::get(PREF_PEAK).and_then(|v| v.as_str().map(String::from)).unwrap_or_else(|| "-1".into()), "Peak level in dBFS"),
            AskKind::RenameClip(id) => (self.song_now(cx).and_then(|s| s.clips.iter().find(|c| &c.id == id).map(|c| c.name.clone())).unwrap_or_default(), "Clip name"),
            AskKind::FindTrack => (String::new(), "Track name"),
            AskKind::Spot => (self.spot_clip_default(cx), "Start"),
        };
        if self.ask.is_some() { self.ask_close(cx); }
        if self.strip.is_some() { self.strip_close(cx); }
        if self.quant.is_some() { self.quant_close(cx); }
        if self.to_midi.is_some() { self.to_midi_close(cx); }
        if self.process_shown() { self.process_hide(cx); }
        let field = cx.new(|cx| { let mut f = TextField::new(empty, cx); f.set_text(text, cx); f.select_whole(cx); f });
        let sub = cx.subscribe(&field, |t: &mut Self, _, ev: &FieldEvent, cx| match ev {
            FieldEvent::Submit(_) => t.ask_go(cx),
            FieldEvent::Cancel => t.ask_close(cx),
            FieldEvent::Changed(_) => if let Some(a) = t.ask.as_mut() { a.error = None; cx.notify(); },
        });
        let h = gpui::Focusable::focus_handle(field.read(cx), cx);
        window.focus(&h, cx);
        self.ask = Some(Ask { kind, field, each: true, error: None, _sub: sub });
        cx.notify();
    }
    pub(super) fn ask_close(&mut self, cx: &mut Context<Self>) { self.ask = None; cx.notify(); }
    fn ask_go(&mut self, cx: &mut Context<Self>) {
        let Some(a) = self.ask.as_ref() else { return };
        let (kind, text, each) = (a.kind.clone(), a.field.read(cx).text().trim().to_string(), a.each);
        let fail = |t: &mut Self, m: &str, cx: &mut Context<Self>| {
            if let Some(a) = t.ask.as_mut() { a.error = Some(m.into()); let m = m.to_string(); a.field.update(cx, |f, cx| f.set_error(Some(m), cx)); }
            cx.notify();
        };
        match kind {
            AskKind::Repeat => match text.parse::<f64>() {
                Ok(n) if n >= 1.0 => { self.ask_close(cx); self.repeat_now(n.floor().min(99.0) as usize, cx); }
                _ => fail(self, "Type how many copies, from 1 to 99", cx),
            },
            AskKind::Normalize => match editor_core::clipprops::parse_num(&text) {
                Some(v) if (-60.0..=0.0).contains(&v) => { crate::prefs::set(PREF_PEAK, text.clone().into()); self.ask_close(cx); self.normalize_now(v, each, cx); }
                _ => fail(self, "Type a peak level from -60 to 0 dBFS, such as -1", cx),
            },
            AskKind::FindTrack => {
                if text.is_empty() { return fail(self, "Type part of a track's name", cx); }
                if self.find_track_go(&text, cx) { cx.notify(); } else { fail(self, "No track has that in its name", cx); }
            }
            AskKind::Spot => match self.spot_go(&text, cx) {
                Ok(()) => self.ask_close(cx),
                Err(m) => fail(self, &m, cx),
            },
            AskKind::RenameClip(id) => {
                if text.is_empty() { return fail(self, "Type a name", cx); }
                self.ask_close(cx);
                self.write("Rename Clip", cx, |e| e.set_clip(&id, ClipFields { name: Some(text), ..Default::default() }));
            }
        }
    }
    /// Repeat… (Option+R): asks how many copies.
    pub(super) fn repeat_clips(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.range(cx).is_none() && self.sel.is_empty() { return self.tell("Select clips or time first: Repeat places copies of it end to end"); }
        self.ask_open(AskKind::Repeat, window, cx);
    }
    /// Normalize…: asks the peak level.
    pub(super) fn normalize_clips(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.verb_clips(cx).iter().all(|c| c.blob.is_none()) { return self.tell("Select clips first: Normalize sets their clip gain so they peak at a level you type"); }
        self.ask_open(AskKind::Normalize, window, cx);
    }
    /// Rename Clip… (Option+Shift+N): the first picked clip's name. With no clip and a track picked by its header,
    /// the track's (Live's Cmd+R renames whatever is selected, Leo 2026-12-07 shortcut recs).
    pub(crate) fn rename_clip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sel.ids().is_empty() && self.head_picked { return self.track_menu_cmd(TrackCmd::Rename, window, cx); }
        let Some(c) = self.verb_clips(cx).into_iter().next() else { return self.tell("Select a clip first") };
        if !self.rename_clip_in_place(&c.id, &c.name, window, cx) { self.ask_open(AskKind::RenameClip(c.id), window, cx); }
    }
    /// A double-click on a clip's name bar renames it there (inputs audit 15a, Leo 2026-12-05, as Live and Pro Tools:
    /// it only selected, and renaming was the menu's alone). `x`, `y` in the canvas. False when not on a name bar.
    pub(super) fn name_bar_double_click(&mut self, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (ax, ay) = (x - self.view.lanes_x(), y - self.view.top());
        let heads = self.data.heads.lock().unwrap().clone();
        let Some(h) = crate::edit::hit_with(&self.data.project, ax, ay, self.view.x_beats, self.view.y_px, self.view.ppb, &self.data.rows, &|id| heads.get(id).copied().unwrap_or(crate::edit::NAME_H)) else { return false };
        if h.zone != crate::edit::Zone::Name { return false; }
        let name = self.data.project.tracks[h.track].clips[h.clip].name.clone();
        self.sel.replace(vec![h.id.clone()]);
        self.share_sel(cx);
        if !self.rename_clip_in_place(&h.id, &name, window, cx) { self.ask_open(AskKind::RenameClip(h.id), window, cx); }
        true
    }
    /// Rename Clip… on the clip's own name bar (Live's Cmd+R, Finder): the name's words in a field just round them.
    /// False when the clip isn't on its track's row in view (a take lane, scrolled away): the panel asks instead.
    fn rename_clip_in_place(&mut self, id: &str, name: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((row, c)) = self.data.project.tracks.iter().enumerate().find_map(|(i, t)| t.clips.iter().find(|c| c.id == id).map(|c| (i, c))) else { return false };
        let (_, _, aw, ah) = self.area.get();
        let top = self.row_top(row);
        if top < self.view.top() || top + editor_core::edit::NAME_H > ah { return false; }
        let ax = self.view.lanes_x();
        let ex = |b: f64| ax + ((b - self.view.x_beats) * self.view.ppb) as f32;
        let (vx0, vx1) = ((ex(c.start_beats) + 1.0).max(ax), ex(c.start_beats + c.len_beats).min(aw));
        if vx1 - vx0 < 28.0 { return false; }
        // The words are at the bar's left + 4 (draw.rs paint_clip); the field's edge and padding are 3.
        let w = (vx1 - vx0 - 2.0).max(120.0).min(aw - vx0 - 1.0);
        let f = cx.new(|cx| { let mut f = TextField::new("Clip name", cx); f.inline(theme::T_XS, editor_core::edit::NAME_H - 2.0); f.set_text(name.to_string(), cx); f.select_whole(cx); f });
        let key = id.to_string();
        self._subs.push(cx.subscribe(&f, move |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => {
                    let s = s.trim().to_string();
                    this.head_naming = None;
                    let now = this.data.project.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| c.id == key).map(|c| c.name.clone());
                    if !s.is_empty() && now.as_deref() != Some(s.as_str()) {
                        let k = key.clone();
                        this.write("Rename Clip", cx, move |e| e.set_clip(&k, ClipFields { name: Some(s), ..Default::default() }));
                    }
                }
                FieldEvent::Cancel => this.head_naming = None,
                FieldEvent::Changed(_) => return,
            }
            cx.notify();
        }));
        let track = self.data.project.tracks[row].id.clone();
        let h = gpui::Focusable::focus_handle(f.read(cx), cx);
        window.focus(&h, cx);
        self.head_naming = Some(super::timeline_header::HeadNaming { track, x: vx0 + 1.0, field: f, clip: Some((id.to_string(), w)) });
        cx.notify();
        true
    }

    /// The panel (timeline_float.rs).
    pub(super) fn ask_panel(&mut self, room: (f32, f32), cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = self.ask.as_ref()?;
        let (kind, field, error, each) = (a.kind.clone(), a.field.clone(), a.error.clone(), a.each);
        let many = self.verb_clips(cx).len() > 1;
        let (title, label, go): (&'static str, &str, &str) = match kind {
            AskKind::Repeat => ("Repeat", "Number of repeats", "Repeat"),
            AskKind::Normalize => ("Normalize", "Peak level (dBFS)", "Normalize"),
            AskKind::RenameClip(_) => ("Rename Clip", "Name", "Rename"),
            AskKind::FindTrack => ("Find Track", "Track name (Return again finds the next)", "Find"),
            AskKind::Spot => ("Spot Clip", "Start (a bar position, a time, or the picture's timecode)", "Spot"),
        };
        let me = cx.entity().downgrade();
        let (m1, m2, m3) = (me.clone(), me.clone(), me);
        let mut body = div().flex().flex_col().gap(theme::sp(1.5))
            .child(small(label.to_string(), theme::FG_2))
            .child(field);
        if kind == AskKind::Normalize && many {
            body = body.child(Push::new("ask-each", if each { "Each clip to this peak" } else { "Loudest clip to this peak" })
                .on_click(move |_, _, cx| { m3.update(cx, |t, cx| { if let Some(a) = t.ask.as_mut() { a.each = !a.each; } cx.notify(); }).ok(); }));
        }
        if kind == AskKind::Normalize { body = body.child(small("Sets clip gain; the audio file stays as it is.", theme::FG_3)); }
        if let Some(e) = error { body = body.child(small(e, theme::DANGER)); }
        let body = body.child(div().flex().justify_end().gap(theme::sp(2.))
            .child(Push::new("ask-cancel", "Cancel").on_click(move |_, _, cx| { m1.update(cx, |t, cx| t.ask_close(cx)).ok(); }))
            .child(Push::new("ask-go", go.to_string()).tone(Tone::Main).on_click(move |_, _, cx| { m2.update(cx, |t, cx| t.ask_go(cx)).ok(); })));
        Some(self.float_panel("ask-panel", title, PANEL_W, room, |t, cx| t.ask_close(cx), body, cx))
    }

    // ---------- The menu bar follows the project ----------

    /// Undo and Redo named with the step ("Undo Split"), check marks on Mute Clip, Lock Clip and the
    /// track's Timebase, Make Inactive/Active: rebuilds the bar when one of them changed.
    pub(crate) fn sync_menus(&self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let (undos, redos) = doc.read(cx).editor().undo_steps();
        let clips = self.verb_clips_shared(cx);
        let mut st = crate::commands::MenuState { undo: undos.last().map(|s| s.name.clone()), redo: redos.first().map(|s| s.name.clone()), key_set: crate::commands::KeySet::saved(), ..Default::default() };
        if editor_core::follow::on() { st.checked.push("Automation Follows Edit"); }
        if self.tb.nav.stop_returns { st.checked.push("Stop Returns to Play Start"); }
        if self.click.on { st.checked.push("Click"); }
        if self.qwerty.is_some() { st.checked.push("Computer MIDI Keyboard"); }
        if self.click.count_in { st.checked.push("Countoff"); }
        if self.punch_on { st.checked.push("Punch In/Out"); }
        if self.click.low_latency { st.checked.push("Low Latency Monitoring"); }
        if doc.read(cx).song.picture.locked { st.checked.push("Lock Picture"); }
        if self.picture.as_ref().map_or_else(|| editor_core::picture_edit::Person::load().overlay.on, |p| p.read(cx).person().overlay.on) { st.checked.push("Timecode Overlay"); }
        if self.picture_top.is_some() { st.checked.push("Keep Picture on Top"); }
        if !clips.is_empty() {
            if clips.iter().all(|c| c.mute) { st.checked.push("Mute Clip"); }
            if clips.iter().all(|c| c.lock) { st.checked.push("Lock Clip"); }
            let first = clips[0].color;
            if clips.iter().all(|c| c.color == first) { st.clip_color = Some(first); }
        }
        if let Some(t) = self.menu_track(cx).and_then(|id| doc.read(cx).song.tracks.iter().find(|t| t.id == id).cloned()) {
            st.checked.push(if t.timebase == "time" { "Timebase: Time" } else { "Timebase: Bars" });
            st.inactive = t.off;
            st.track_color = Some(t.color.rem_euclid(12));
            if t.mute { st.checked.push("Mute"); }
            if t.safe { st.checked.push("Solo Safe"); }
            if self.mix.read(cx).solo.contains(&t.id) { st.checked.push("Solo"); }
        }
        st.disabled = self.menu_disabled(cx);
        if !self.audio_missing(cx) { st.hidden.push("Find Missing Audio…"); }
        let changed = crate::commands::set_menu_state(st);
        #[cfg(feature = "native")]
        if changed { crate::app::native_menus::refresh(cx); }
        #[cfg(not(feature = "native"))]
        let _ = changed;
    }

    // ---------- The Track menu of the bar (the header's right-click items, on the selected track) ----------

    /// Duplicate Track on `id`, or on the selected tracks when it is one of them (Track menu, header menu).
    pub(in crate::app) fn duplicate_tracks(&mut self, id: &str, cx: &mut Context<Self>) {
        let ids = self.picked(id, cx);
        let made = self.write("Duplicate Track", cx, |e| e.duplicate_tracks(&ids)).unwrap_or_default();
        match made.first() {
            Some(n) => {
                let n = n.clone();
                if let Some(doc) = self.doc.clone() { doc.update(cx, |d, cx| d.select_track(Some(n), cx)); }
                self.tell(format!("Duplicated {}", plural(made.len(), "track")));
            }
            None => self.tell("That track can't be duplicated: groups, VCAs and returns hold no clips"),
        }
    }
    /// Delete Track on `id`, or on the selected tracks when it is one of them (Track menu, header menu).
    pub(super) fn delete_tracks(&mut self, id: &str, cx: &mut Context<Self>) {
        let ids = self.picked(id, cx);
        // One track always stays (Leo 2026-12-07, as Live): the last one asked for is kept, and says so.
        let kept = self.write("Delete Track", cx, |e| ids.iter().filter(|t| !e.delete_track(t)).count()).unwrap_or(0);
        if kept > 0 { self.tell("A project always keeps one track, so the last one stays"); }
        if kept < ids.len() { if let Some(doc) = self.doc.clone() { doc.update(cx, |d, cx| d.select_track(None, cx)); } }
    }
    /// The track the Track menu acts on: the selected one (a header click or a clip's).
    fn menu_track(&self, cx: &gpui::App) -> Option<String> {
        self.doc.as_ref()?.read(cx).selected_track.clone().filter(|id| self.data.project.tracks.iter().any(|t| &t.id == id))
    }
    pub(super) fn track_menu_cmd(&mut self, cmd: TrackCmd, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.menu_track(cx) else { return self.tell("Select a track first: click its header") };
        match cmd {
            TrackCmd::Rename => self.rename_track(&id, window, cx),
            TrackCmd::Color(i) => {
                let ids = self.picked(&id, cx);
                self.write("Track Color", cx, |e| for t in &ids { e.set_track(t, project::edit::TrackFields { color: Some(i), ..Default::default() }); });
            }
            TrackCmd::Timebase(tb) => self.set_timebase(&id, tb, false, cx),
            TrackCmd::Inactive => self.make_inactive(&id, cx),
            TrackCmd::Duplicate => self.duplicate_tracks(&id, cx),
            TrackCmd::Delete => self.delete_tracks(&id, cx),
            TrackCmd::Commit => {
                let sel = self.doc.as_ref().map(|d| d.read(cx).selected_tracks()).unwrap_or_default();
                let ids = if sel.len() > 1 && sel.contains(&id) { sel } else { vec![id] };
                self.commit_tracks(ids, cx);
            }
        }
    }
    /// Edit › Revert Last Agent Edit: the newest agent run not yet kept comes back out, one Undo step.
    pub(super) fn revert_last_agent_edit(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let line = doc.update(cx, |d, cx| { d.agents_on(cx); let id = d.open_agent_edits().first().map(|e| e.id.clone())?; d.revert_edit(&id, cx) });
        self.tell(line.unwrap_or_else(|| "No agent edit to revert".into()));
    }
}

/// The Track menu's items that act on the selected track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrackCmd { Rename, Color(i64), Timebase(&'static str), Inactive, Duplicate, Delete, Commit }
