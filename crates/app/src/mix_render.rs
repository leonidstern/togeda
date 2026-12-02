//! The app renders a project's mix into its Bounced Files (File › Export…, Measure Loudness, Send for Review).
use crate::session::Live;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The app renders `job` of `song` into the project's Bounced Files (or only measures it): with plug-ins printed,
/// each chain's print copy loads first, one after another, and unloads at the end. `progress` hears 0..1.
/// `Err` is the sentence, or "cancel…" after a Cancel (nativeExport.ts renderInApp).
pub async fn render_in_app(live: Arc<Live>, song: Rc<project::Song>, job: crate::export_job::Job, printed: bool, measure: bool,
    cancel: Arc<std::sync::atomic::AtomicBool>, progress: Rc<dyn Fn(f64)>, cx: &mut gpui::AsyncApp) -> Result<crate::export_job::Done, String> {
    render_with(live, song, job, printed, measure, None, cancel, progress, cx).await
}

/// What Export Video makes besides the mix (editor_core to_share).
pub enum Video {
    /// To Share of a picture file: the app writes the picture with the mix as its sound into one .mp4. The picture is
    /// the file in the project folder's Picture; the app offers it as a token first.
    Share(editor_core::to_share::Pic, editor_core::to_share::Opts),
    /// To Share of a cut list: the app places and draws it into a .mov.
    Cut(editor_core::to_share::CutPic),
    /// For the Editor: only the mix, the picture's whole length, in PCM; the editor writes the .mov after.
    Editor(editor_core::to_share::Pic),
}

/// Export Video: the same render, with what `video` asks for.
pub async fn render_video_in_app(live: Arc<Live>, song: Rc<project::Song>, job: crate::export_job::Job, printed: bool,
    video: Video, cancel: Arc<std::sync::atomic::AtomicBool>, progress: Rc<dyn Fn(f64)>,
    cx: &mut gpui::AsyncApp) -> Result<crate::export_job::Done, String> {
    render_with(live, song, job, printed, false, Some(video), cancel, progress, cx).await
}

async fn render_with(live: Arc<Live>, song: Rc<project::Song>, mut job: crate::export_job::Job, printed: bool, measure: bool,
    video: Option<Video>,
    cancel: Arc<std::sync::atomic::AtomicBool>, progress: Rc<dyn Fn(f64)>, cx: &mut gpui::AsyncApp) -> Result<crate::export_job::Done, String> {
    // The picture's token first: without the file in Picture there is nothing to make.
    let token = match &video {
        Some(Video::Share(pic, _)) => Some(live.clone().song_picture(&pic.name).await?
            .ok_or_else(|| format!("{} isn't in the project's Picture folder.", pic.name))?),
        _ => None,
    };
    let tl = song.timeline();
    // A range export with printed plug-ins stops the clips at the range's end, so the tail rings out only what the
    // plug-ins print, not the bars after (engine.ts `until`).
    let until = editor_core::export::until_frames(&song, &job, printed, live.rate);
    let built = crate::session::build_snapshot_with(&song, &tl, live.rate, &live.frames.lock().unwrap(), |i| i.until = until);
    let renders = editor_core::session::renders_of(&built);
    let ids = crate::session::snapshot_track_ids(&song, &tl);
    let stems: Vec<(String, String)> = crate::panels::export::stem_tracks(&song);
    let end = song.clips.iter().map(|c| c.end_tick).fold(0.0, f64::max);
    let main = song.main.as_ref().map(|m| m.id.clone());
    let to_print: Vec<(i64, String)> = if printed {
        editor_core::chains::print_tracks(&song).into_iter().filter_map(|t| {
            if main.as_ref() == Some(&t) { return Some((-1, t)); }
            ids.iter().position(|x| x == &t).map(|i| (i as i64, t))
        }).collect()
    } else { vec![] };
    let canceled = |c: &std::sync::atomic::AtomicBool| c.load(std::sync::atomic::Ordering::Relaxed);
    let base = if to_print.is_empty() { 0.0 } else { 0.1 };
    // Outboard gear prints in real time: a late block leaves a gap, so such a print runs once more (client.ts render).
    let gear: Vec<(i64, String)> = to_print.iter().filter(|(_, t)| {
        song.main.iter().chain(song.returns.iter()).chain(song.tracks.iter()).any(|x| &x.id == t && editor_core::hardware::track_prints_gear(x))
    }).cloned().collect();
    let mut done;
    let mut attempt = 0;
    loop {
        job.prints.clear();
        // The print copies, one after another: two copies of a plug-in starting at once can clash.
        let mut loaded: Vec<String> = vec![];
        let mut failed: Option<String> = None;
        for (n, (index, track)) in to_print.iter().enumerate() {
            let id = match live.load_print(&song, track).await { Ok(id) => id, Err(e) => { failed = Some(e); break } };
            loaded.push(id.clone());
            let waited = std::time::Instant::now();
            let ready = loop {
                if canceled(&cancel) { break Err("cancel".to_string()); }
                if let Some(r) = live.print_ready(&id) { break r; }
                if waited.elapsed() > Duration::from_secs(120) { break Err("The Togeda app took too long to load the plug-ins.".into()); }
                cx.background_executor().timer(Duration::from_millis(50)).await;
            };
            if let Err(e) = ready { failed = Some(e); break; }
            job.prints.push((*index, id));
            progress(base * (n + 1) as f64 / to_print.len() as f64);
        }
        let body = match failed {
            Some(e) => Err(e),
            None => {
                let index_of = |id: &str| ids.iter().position(|t| t == id);
                match (&video, &token) {
                    (Some(Video::Share(pic, o)), Some(token)) => editor_core::to_share::body(&song, &job, &live.project, &built.bytes, &built.sources, &renders,
                        &index_of, pic, o, token),
                    (Some(Video::Cut(c)), _) => editor_core::to_share::cut_body(&song, &job, &live.project, &built.bytes, &built.sources, &renders, &index_of, c),
                    (Some(Video::Editor(pic)), _) => editor_core::to_share::editor_body(&song, &job, &live.project, &built.bytes, &built.sources, &renders, &index_of, pic),
                    _ => crate::export_job::run_body(&song, &job, &live.project, &built.bytes, &built.sources, &renders, &index_of, &stems, end),
                }
            }
        };
        done = match body {
            Err(e) => Err(e),
            Ok(mut body) => {
                if measure { body["to"] = "measure".into(); }
                let prog = Arc::new(Mutex::new(0.0f64));
                let result: Arc<Mutex<Option<Result<crate::export_job::Done, String>>>> = Arc::default();
                let (p2, r2, l2, c2) = (prog.clone(), result.clone(), live.clone(), cancel.clone());
                live.handle.spawn(async move {
                    let r = l2.export(body, move |p| *p2.lock().unwrap() = p, c2).await;
                    *r2.lock().unwrap() = Some(r);
                });
                // Progress a few times a second until the app says it's done.
                loop {
                    cx.background_executor().timer(Duration::from_millis(150)).await;
                    if let Some(r) = result.lock().unwrap().take() { break r; }
                    progress(base + (1.0 - base) * *prog.lock().unwrap());
                }
            }
        };
        let mut late = 0;
        if done.is_ok() {
            for (index, _) in &gear {
                if let Some((_, id)) = job.prints.iter().find(|(i, _)| i == index) { late += live.clone().print_late(id.clone()).await; }
            }
        }
        for id in &loaded { live.unload_print(id); }
        match editor_core::hardware::gear_print_outcome(late, attempt > 0) {
            Ok(true) => attempt += 1,
            Ok(false) => break,
            Err(e) => { done = Err(e); break }
        }
    }
    done
}
