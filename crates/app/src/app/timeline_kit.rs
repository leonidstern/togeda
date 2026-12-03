//! Slice to MIDI Track › At Transients / On Grid and New Drum Kit from Clips (parity M7; web main.tsx makeKit,
//! sample cutting pick 5): the selection's pieces become pads of an AUSampler kit on a new MIDI track, played by a
//! MIDI clip where the audio was; the audio clips are muted. One Undo step. On a Mac only, as AUSampler is Apple's.
//! The pads are cut here (project::edit::kit) and kept through the app as 24-bit WAVs in Audio Files.
use super::timeline_cut::{At, CutPlan};
use super::Timeline;
use gpui::{AppContext, Context};
use project::edit::kit::{self, Mode, Piece};
use project::edit::{is_warped, src_to_ticks};
use std::collections::HashMap;

/// Where a kit's pads come from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KitFrom { Transients, Grid, Clips }

/// Kits play through Apple's AUSampler. `TOGEDA_KITS` makes them anywhere, for checks off a Mac.
pub(super) fn kits_here() -> bool { cfg!(target_os = "macos") || std::env::var_os("TOGEDA_KITS").is_some() }

impl Timeline {
    pub(super) fn make_kit(&mut self, from: KitFrom, cx: &mut Context<Self>) {
        let say = |t: &Self, m: &str| *t.shared.status.lock().unwrap() = m.to_string();
        if !kits_here() { return say(self, "Drum kits play through Apple's AUSampler: use Togeda for Mac"); }
        if from == KitFrom::Clips {
            let Some(doc) = self.doc.clone() else { return };
            let song = doc.read(cx).song.clone();
            let ids = self.picked_clips(cx);
            let pieces: Vec<Piece> = song.clips.iter()
                .filter(|c| ids.contains(&c.id) && c.lane.is_none() && c.blob.is_some() && c.notes.is_none() && !c.lock)
                .map(|c| Piece { clip: c.id.clone(), a: c.span.o, b: c.span.o + c.span.n }).collect();
            if pieces.is_empty() { return say(self, "Select the audio clips to make pads of: one pad a clip"); }
            return self.kit_from(pieces, Mode::Clips, "New Drum Kit", cx);
        }
        let (at, mode) = if from == KitFrom::Grid { (At::Grid, Mode::Chops) } else { (At::Transients, Mode::Drums) };
        self.cut_plan(at, "to slice", cx, move |t, p: CutPlan, cx| {
            // Each piece the cuts make (a clip with none is one), inside the selected time when there is one.
            let mut pieces = vec![];
            for c in &p.clips {
                let whole = vec![(c.span.o, c.span.o + c.span.n)];
                let list = p.pieces.iter().find(|x| x.0 == c.id).map_or(&whole, |x| &x.1);
                for &(a, b) in list {
                    let tick = c.span.s + src_to_ticks(&p.song, c, a - c.span.o, c.span.o);
                    if p.range.is_none_or(|r| tick >= r.0 - 1.0 && tick < r.1) { pieces.push(Piece { clip: c.id.clone(), a, b }); }
                }
            }
            t.kit_from(pieces, mode, "Slice to MIDI Track", cx);
        });
    }

    fn kit_from(&mut self, pieces: Vec<Piece>, mode: Mode, step: &'static str, cx: &mut Context<Self>) {
        let say = |t: &Self, m: &str| *t.shared.status.lock().unwrap() = m.to_string();
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let clip = |id: &str| song.clips.iter().find(|c| c.id == id).cloned();
        if let Some(w) = pieces.iter().filter_map(|p| clip(&p.clip)).find(|c| is_warped(c)) {
            return say(self, &format!("“{}” is warped: Commit it (or turn Warp off) before slicing it to a kit", w.name));
        }
        let plan = match kit::plan(&song, &pieces) { Ok(p) => p, Err(e) => return say(self, &e) };
        let Some(live) = self.live() else { return say(self, &crate::panels::audio::needs_engine("Making a kit")) };
        let first = clip(&plan.pieces[0].clip).expect("planned clip");
        let base = first.name.trim_end_matches(|c: char| c.is_ascii_digit());
        let base = base.strip_suffix(" Slice ").unwrap_or(&first.name).to_string();
        let name = format!("{base} Kit");
        let after = first.span.t.clone();
        let muted: Vec<String> = pieces.iter().map(|p| p.clip.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        let mut blobs: Vec<String> = plan.pieces.iter().filter_map(|p| clip(&p.clip)?.blob.clone()).collect();
        blobs.sort();
        blobs.dedup();
        let srcs: Vec<(f64, f64, Option<i64>, String)> = plan.pieces.iter().map(|p| {
            let c = clip(&p.clip).unwrap();
            (c.span.o, c.span.n, c.ch, c.blob.clone().unwrap_or_default())
        }).collect();
        let (rate, song_rate) = (song.rate as u32, song.rate);
        say(self, "Reading the audio…");
        let job = self.shared.job("Combine into Kit");
        cx.spawn(async move |this, cx| {
            let _job = job;
            let mut files = HashMap::new();
            for h in blobs {
                match live.clone().pcm(h.clone(), rate).await {
                    Ok(ch) if !ch.is_empty() => { files.insert(h, ch); }
                    Ok(_) => return fail(&this, cx, "A clip's audio isn't here yet. Try again in a moment".into()),
                    Err(e) => return fail(&this, cx, format!("Can't read the audio: {e}")),
                }
            }
            // The pads (and, for drums and clips, what each hit sounds like) off the window's thread.
            let made = cx.background_spawn(async move {
                let audio: Vec<(Vec<Vec<f32>>, Vec<Vec<f32>>)> = plan.pieces.iter().zip(&srcs).map(|(p, (o, n, ch, h))| {
                    let all = &files[h];
                    let src: Vec<Vec<f32>> = match ch { Some(c) => vec![all.get(*c as usize).unwrap_or(&all[0]).clone()], None => all.iter().take(2).cloned().collect() };
                    (kit::pad_slice(&src, *o, *n, p.a, p.b), kit::before_of(&src, p.a))
                }).collect();
                let sounds = (mode != Mode::Chops).then(|| audio.iter().map(|(c, b)| kit::hit_sound(c, rate as f64, Some(b))).collect::<Vec<_>>());
                let layout = kit::layout(&plan, mode, sounds.as_deref(), None)?;
                let wavs: Vec<Vec<u8>> = layout.pads.iter().map(|p| kit::pad_wav(&audio[p.piece].0, rate)).collect();
                Ok::<_, String>((layout, wavs))
            }).await;
            let (layout, wavs) = match made { Ok(m) => m, Err(e) => return fail(&this, cx, e) };
            let _ = this.update(cx, |t, cx| { say(t, &format!("Making {} pad{}…", layout.pads.len(), if layout.pads.len() == 1 { "" } else { "s" })); cx.notify(); });
            let short: String = base.chars().take(40).collect();
            let mut hashes = vec![];
            for (p, w) in layout.pads.iter().zip(wavs) {
                match live.clone().import(format!("{short} {}.wav", p.name), w, song_rate).await {
                    Ok((h, _, _)) => hashes.push(h),
                    Err(e) => return fail(&this, cx, format!("Can't keep the pads: {e}")),
                }
            }
            let _ = this.update(cx, |t, cx| {
                let done = t.write(step, cx, |ed| {
                    let made = ed.place_kit(&layout, &hashes, &name, Some(&after), true, None);
                    if made.is_ok() { ed.set_clip_look(&muted, Some(true), None, None); }
                    made
                });
                match done {
                    Some(Ok((_, _, clip))) => {
                        t.sel.replace(vec![clip]);
                        t.share_sel(cx);
                        let n = layout.pads.len();
                        let what = kit::pads_text(&layout).map_or(String::new(), |w| format!(" ({w})"));
                        say(t, &format!("{name}: {n} pad{}{what} {}, played where the audio was (now muted)", if n == 1 { "" } else { "s" }, kit::keys_text(&layout)));
                    }
                    Some(Err(e)) => say(t, &e),
                    None => {}
                }
                cx.notify();
            });
        }).detach();
    }
}

fn fail(this: &gpui::WeakEntity<Timeline>, cx: &mut gpui::AsyncApp, m: String) {
    let _ = this.update(cx, |t, cx| { *t.shared.status.lock().unwrap() = m; cx.notify(); });
}

/// Kits being updated (one update at a time per kit).
static KIT_BUSY: std::sync::Mutex<std::collections::BTreeSet<String>> = std::sync::Mutex::new(std::collections::BTreeSet::new());

impl Timeline {
    /// Update Kit on a kit made from tracks (the kit card; web main.tsx updateKit): each source track printed again by
    /// the app, its pads cut again at the same hits into new files, then one Undo step puts them in the kit.
    pub(crate) fn update_kit(&mut self, track: &str, cx: &mut Context<Self>) {
        let say = |t: &Self, m: String| *t.shared.status.lock().unwrap() = m;
        if !kits_here() { return say(self, "Kits play through Apple's AUSampler: use Togeda for Mac".into()); }
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let plan = match editor_core::kit_update::plan(&song, track) { Ok(p) => p, Err(e) => return say(self, e) };
        let Some(live) = self.live() else { return say(self, crate::panels::audio::needs_engine(&format!("Updating {}", plan.name))) };
        if !KIT_BUSY.lock().unwrap().insert(track.to_string()) { return; }
        // The sources (kept inactive in their group) print as if on: a copy of the song with them and their groups active.
        let mut on = (*song).clone();
        let mut wake: Vec<String> = plan.ids.clone();
        let mut i = 0;
        while i < wake.len() {
            if let Some(p) = on.tracks.iter().find(|t| t.id == wake[i]).and_then(|t| t.parent.clone()) && !wake.contains(&p) { wake.push(p); }
            i += 1;
        }
        for t in on.tracks.iter_mut().filter(|t| wake.contains(&t.id)) { t.off = false; }
        let tl = on.timeline();
        let built = crate::session::build_snapshot(&on, &tl, live.rate, &live.frames.lock().unwrap());
        let order = crate::session::snapshot_track_ids(&on, &tl);
        let song_rate = if song.rate > 0.0 { song.rate } else { 48000.0 };
        let n = plan.ids.len();
        say(self, format!("Printing {n} source{} of {}…", if n == 1 { "" } else { "s" }, plan.name));
        cx.notify();
        let key = track.to_string();
        let job = self.shared.job("Update Kit");
        cx.spawn(async move |this, cx| {
            let _job = job;
            let r = async {
                let at = crate::export_job::frames_at(&on, plan.s).round();
                let mut made: Vec<(i64, String)> = vec![];
                for id in &plan.ids {
                    let tname = on.tracks.iter().find(|t| &t.id == id).map_or("A source".to_string(), |t| t.name.clone());
                    let index = order.iter().position(|t| t == id).ok_or_else(|| format!("{tname} isn't in the project's sound yet. Try again in a moment."))?;
                    let print = super::timeline_render::print_copy(&live, &on, id, cx).await.map_err(|e| format!("{tname}: {e}"))?;
                    let body = crate::export_job::sound_body(&on, &live.project, &built.bytes, &built.sources, &editor_core::session::renders_of(&built), &|x| order.iter().position(|t| t == x),
                        &[(id.clone(), format!("{tname} Kit Source.wav"))], plan.s, plan.e, &[(index as i64, print.clone())], plan.tail);
                    let done = match body {
                        Err(e) => Err(e),
                        Ok(body) => { let l2 = live.clone(); live.handle.spawn(async move { l2.export(body, |_| {}, Default::default()).await }).await
                            .unwrap_or_else(|e| Err(format!("Update Kit stopped: {e}"))) }
                    };
                    live.unload_print(&print);
                    let done = done?;
                    let hash = done.files.iter().find_map(|f| f.hash.clone()).ok_or_else(|| format!("{tname} didn't print."))?;
                    let chs = live.clone().pcm(hash, 48000).await.map_err(|e| format!("Can't read {tname}'s print: {e}"))?;
                    if chs.is_empty() { return Err(format!("{tname} didn't print.")); }
                    let chs = vec![chs[0].clone(), chs.get(1).unwrap_or(&chs[0]).clone()];
                    for k in plan.from.iter().filter(|k| &k.track == id) {
                        let pad = editor_core::kit_update::pad_again(&chs, at, crate::export_job::frames_at(&on, k.tick), k.frames);
                        let wav = kit::pad_wav(&pad, 48000);
                        let short: String = plan.name.chars().take(40).collect();
                        let (h, _, _) = live.clone().import(format!("{short} {}.wav", k.name), wav, song_rate).await.map_err(|e| format!("Can't keep the pads: {e}"))?;
                        made.push((k.key, h));
                    }
                }
                Ok::<_, String>(made)
            }.await;
            let _ = this.update(cx, |t, cx| {
                KIT_BUSY.lock().unwrap().remove(&key);
                match r {
                    Err(e) => say(t, format!("Couldn't update {}: {e}", plan.name)),
                    Ok(made) => {
                        let res = t.write("Update Kit", cx, |ed| editor_core::kit_update::place(ed, &plan, &made));
                        match res {
                            Some(Err(e)) => say(t, e),
                            _ => say(t, editor_core::kit_update::done_text(&plan, made.len())),
                        }
                    }
                }
                cx.notify();
            });
        }).detach();
    }
}
