//! Warping by the audio's own tempo (web main.tsx `autoWarp`, `setWarpOn`, `autoWarpSong`): loops up to 30 s come in
//! warped at the tempo of their name, ACID chunk or length (their own Undo step after the import, so one Cmd+Z turns
//! Warp off); a song stays as it is until asked. Warp turned on in the Clip View for a clip with no tempo of its own
//! warps a loop the same way and a song by its beats; Auto-Warp (the Clip View's button, the waveform's menu) finds
//! a song's beats and puts a marker on every bar. The plans are `editor_core::warp_plan`; this file reads the audio
//! and the beats through the app and writes each plan as one Undo step.
use super::*;
use editor_core::warp_plan::{self as wp, Guess};
use project::types::{Clip, Warp};

fn warp_on() -> Warp { Warp { on: true, mode: "complex".into(), transpose: 0.0, formants: false } }

/// "92" or "87.5" BPM as fields show tempos.
fn bpm_words(b: f64) -> String { crate::clipprops::bpm_text(b) }

impl Timeline {
    fn rate_of(song: &project::Song) -> f64 { if song.rate > 0.0 { song.rate } else { 48000.0 } }
    /// The file's length in the clips' frames, from Project Audio.
    fn file_len(song: &project::Song, c: &Clip) -> f64 {
        c.blob.as_ref().and_then(|h| song.files.iter().find(|f| &f.hash == h)).map_or(0.0, |f| f.frames)
    }

    /// A file's samples for the loop tempo guess (only a loop's: up to 30 s), read through the app.
    async fn loop_pcm(live: Option<Arc<Live>>, hash: String, rate: f64) -> Option<Vec<Vec<f32>>> {
        live?.pcm(hash, rate as u32).await.ok()
    }

    /// New clips just placed: the loops among them (up to 30 s, with a tempo of their own) warp to the project's
    /// tempo in a "Warp" step of their own; songs say they came in at their own speed (ENG-84).
    pub(super) fn warp_new_loops(&mut self, ids: Vec<String>, acid: HashMap<String, f64>, cx: &mut Context<Self>) {
        let Some(song) = self.song_now(cx) else { return };
        let rate = Self::rate_of(&song);
        let fresh: Vec<Clip> = song.clips.iter().filter(|c| ids.contains(&c.id) && c.blob.is_some() && c.warp.is_none() && !c.midi).map(|c| (**c).clone()).collect();
        if fresh.is_empty() { return; }
        let songs: Vec<String> = fresh.iter().filter(|c| Self::file_len(&song, c) / rate > wp::LOOP_SECONDS).map(|c| c.name.clone()).collect();
        let loops: Vec<Clip> = fresh.into_iter().filter(|c| { let n = Self::file_len(&song, c); n > 0.0 && n / rate <= wp::LOOP_SECONDS }).collect();
        let note = match songs.len() {
            0 => String::new(),
            1 => format!("{} came in at its own speed. Press Warp in the Clip View to find the beats and follow the tempo.", songs[0]),
            n => format!("{n} songs came in at their own speed. Press Warp in the Clip View to find the beats and follow the tempo."),
        };
        let live = self.live();
        cx.spawn(async move |this, cx| {
            let mut found: Vec<(Clip, Guess)> = vec![];
            for c in loops {
                let hash = c.blob.clone().unwrap_or_default();
                // The name and the ACID chunk need no audio; only then is the loop read for its length.
                let quick = wp::guess_tempo(&c.name, acid.get(&hash).copied(), None, rate);
                let g = match quick { Some(g) => Some(g), None => Self::loop_pcm(live.clone(), hash, rate).await.and_then(|p| wp::guess_tempo(&c.name, None, Some(&p), rate)) };
                if let Some(g) = g { found.push((c, g)); }
            }
            let _ = this.update(cx, |t, cx| {
                if found.is_empty() { if !note.is_empty() { t.status(note); } return; }
                // Clips moved or warped meanwhile (an Undo, another edit) are left alone.
                let Some(now) = t.song_now(cx) else { return };
                let found: Vec<(Clip, Guess)> = found.into_iter().filter(|(c, _)| now.clips.iter().any(|x| x.id == c.id && x.span == c.span && x.warp.is_none())).collect();
                if found.is_empty() { return; }
                let plans: Vec<(Clip, wp::LoopWarp)> = found.iter().map(|(c, g)| (c.clone(), wp::loop_warp(*g, &c.span, rate))).collect();
                t.write("Warp", cx, |e| for (c, p) in &plans { wp::apply_loop(e, &c.id, &c.span, p, &warp_on()); });
                let what = if plans.len() == 1 { format!("{} ({} BPM)", plans[0].0.name, bpm_words(plans[0].1.bpm)) } else { format!("{} loops", plans.len()) };
                t.status(format!("Warped {what} to the project tempo. Cmd+Z turns Warp off.{}", if note.is_empty() { String::new() } else { format!(" {note}") }));
                cx.notify();
            });
        }).detach();
    }

    /// The Clip View's Warp turned on for a clip with no tempo of its own yet: a song (over 30 s) by its beats
    /// (Auto-Warp), a loop at its guessed tempo, else at the project's tempo where it sits, whole.
    pub(crate) fn warp_turn_on(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(song) = self.song_now(cx) else { return self.warp_one_done(cx) };
        let Some(c) = song.clips.iter().find(|c| c.id == id).map(|c| (**c).clone()) else { return self.warp_one_done(cx) };
        let rate = Self::rate_of(&song);
        let len = Self::file_len(&song, &c);
        if c.wb.is_none() && c.wm.is_empty() && len / rate > wp::LOOP_SECONDS { return self.auto_warp(id, true, cx); }
        let base = Warp { on: true, ..c.warp.clone().unwrap_or_else(warp_on) };
        if c.wb.is_some() || c.blob.is_none() {
            let id = c.id.clone();
            self.write("Warp On", cx, move |e| e.set_warp(&id, &base, None));
            self.warp_one_done(cx);
            return cx.notify();
        }
        let whole = song.tempo.as_ref().map_or(120.0, |m| m.bpm_at(c.span.s)).round();
        let live = self.live();
        let hash = c.blob.clone().unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let g = match wp::guess_tempo(&c.name, None, None, rate) {
                Some(g) => Some(g),
                None if len > 0.0 && len / rate <= wp::LOOP_SECONDS => Self::loop_pcm(live, hash, rate).await.and_then(|p| wp::guess_tempo(&c.name, None, Some(&p), rate)),
                None => None,
            };
            let _ = this.update(cx, |t, cx| {
                'w: {
                    let Some(now) = t.song_now(cx) else { break 'w };
                    let Some(c) = now.clips.iter().find(|x| x.id == c.id).map(|c| (**c).clone()) else { break 'w };
                    if c.warp.as_ref().is_some_and(|w| w.on) { break 'w; }
                    match g {
                        Some(g) => { let p = wp::loop_warp(g, &c.span, rate); t.write("Warp", cx, |e| wp::apply_loop(e, &c.id, &c.span, &p, &base)); }
                        None => { t.write("Warp On", cx, |e| e.set_warp(&c.id, &base, Some(whole))); }
                    }
                }
                t.warp_one_done(cx);
                cx.notify();
            });
        }).detach();
    }

    /// Auto-Warp (Live's Auto-Warp Long Samples): the clip's beats in its whole file, then Warp on at that tempo with a
    /// marker on every bar, one Undo step. `turning_on`: when the beat is unclear Warp still comes on at the file's
    /// guessed tempo (else the project's).
    pub(crate) fn auto_warp(&mut self, id: &str, turning_on: bool, cx: &mut Context<Self>) {
        let Some(song) = self.song_now(cx) else { return self.warp_one_done(cx) };
        let Some(c) = song.clips.iter().find(|c| c.id == id).map(|c| (**c).clone()) else { return self.warp_one_done(cx) };
        let Some(hash) = c.blob.clone() else { self.warp_one_done(cx); return self.status("Auto-Warp: this clip has no audio.") };
        let Some(live) = self.live() else { self.warp_one_done(cx); return self.status(crate::panels::audio::needs_engine("Auto-Warp")) };
        self.status(format!("Finding the beats of {}…", c.name));
        let rate = Self::rate_of(&song);
        cx.spawn(async move |this, cx| {
            let got = live.beats(hash.clone()).await;
            let _ = this.update(cx, |t, cx| {
                t.auto_warp_found(&c.id, &hash, got, turning_on, rate, cx);
                t.warp_one_done(cx);
            });
        }).detach();
    }
    fn auto_warp_found(&mut self, id: &str, hash: &str, got: anyhow::Result<(wp::Beats, f64)>, turning_on: bool, rate: f64, cx: &mut Context<Self>) {
        let t = self;
        {
            {
                let Some(now) = t.song_now(cx) else { return };
                let Some(c) = now.clips.iter().find(|x| x.id == id && x.blob.as_deref() == Some(hash)).map(|c| (**c).clone()) else { return };
                let map = project::edit::map_of(&now);
                // The app finds beats at 48 kHz; spans and markers count the project's frames.
                let plan = got.as_ref().ok().and_then(|(b, conf)| {
                    let k = rate / project::edit::cutting::RATE;
                    let b = wp::Beats { beats: b.beats.iter().map(|f| (f * k).round()).collect(), ..b.clone() };
                    wp::auto_warp(&b, *conf, &c.span, map, rate)
                });
                let warp = c.warp.clone().unwrap_or_else(warp_on);
                match plan {
                    Some(p) => {
                        t.write("Auto-Warp", cx, |e| wp::apply_auto(e, &c.id, &c.span, &warp, &p));
                        t.status(format!("Warped {} at {} BPM with a marker on each of its {} bars. Cmd+Z undoes it.", c.name, bpm_words(p.bpm), p.markers.len()));
                    }
                    None => {
                        if turning_on {
                            let bpm = c.wb.unwrap_or_else(|| wp::guess_tempo(&c.name, None, None, rate).map_or_else(|| map.bpm_at(c.span.s).round(), |g| g.bpm));
                            t.write("Warp On", cx, |e| e.set_warp(&c.id, &Warp { on: true, ..warp }, Some(bpm)));
                        }
                        t.status(match &got {
                            Err(e) => format!("Couldn't find the beats of {}: {e}", c.name),
                            Ok(_) => format!("Couldn't find a steady beat in {}. Set its Seg. BPM, or double-click the waveform to add markers.", c.name),
                        });
                    }
                }
                cx.notify();
            }
        }
    }

    /// One clip of a Warp press is done: the press's Undo step closes after its last.
    pub(super) fn warp_one_done(&mut self, cx: &mut Context<Self>) {
        let n = self.warp_batch.get();
        if n == 0 { return; }
        self.warp_batch.set(n - 1);
        if n == 1 && let Some(d) = self.doc.clone() { d.update(cx, |d, cx| d.let_go(cx)); }
    }
}
