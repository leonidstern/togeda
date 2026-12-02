//! Opening a project: reading it, handing it to the engine, fetching samples, and the windowless check.
use super::*;

/// Reads chunks of the files' samples from the app's media store (at each file's own rate, its first channel) and
/// redraws the timeline as each arrives. A chunk that fails is asked again 2 s later, at most 3 times.
pub(super) fn fetch_samples(l: &Arc<Live>, data: &Data, want: Vec<(String, u64)>, me: &gpui::WeakEntity<Timeline>, cx: &mut App) {
    use crate::samples::CHUNK;
    for (hash, chunk) in want {
        let Some(rate) = data.peaks.lock().unwrap().get(&hash).map(|p| p.rate) else { continue };
        let (media, samples, me) = (l.media.clone(), data.samples.clone(), me.clone());
        let h = hash.clone();
        let job = l.handle.spawn(async move { media.pcm(&h, rate, chunk * CHUNK, CHUNK).await });
        cx.spawn(async move |cx| {
            match job.await {
                Ok(Ok(got)) => samples.lock().unwrap().put(&hash, chunk, got.channels.into_iter().next().unwrap_or_default()),
                _ => {
                    cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
                    if !samples.lock().unwrap().retry(&hash, chunk) { return; }
                }
            }
            let _ = me.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
}

/// `takes`: the tracks whose take lanes show (per person).
/// `closed`: the groups folded on this screen (their members take no room; their clips show on the group's row).
/// `mine`: the tracks this person hid in the browser's Tracks list (they and their members take no room).
#[allow(clippy::too_many_arguments)]
pub(super) fn data_of(project: Project, offsets: HashMap<String, f64>, synth: bool, peaks: Arc<Mutex<HashMap<String, Peaks>>>, takes: &HashSet<String>, closed: &HashSet<String>, mine: &std::collections::BTreeSet<String>, autos: &[usize], fx: &HashMap<String, usize>) -> Data {
    let max_len = project
        .tracks
        .iter()
        .map(|t| t.clips.iter().map(|c| c.len_beats).fold(0.0, f64::max))
        .collect();
    let end_beats = project
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(|c| c.start_beats + c.len_beats))
        .fold(16.0, f64::max);
    let rows = Arc::new(rows_of(&project, takes, autos, fx).with_hidden(&hidden_of(&project, closed, mine)));
    Data { project, peaks, samples: Arc::default(), offsets, synth, max_len, end_beats, heads: Mutex::new(HashMap::new()), painted: Mutex::default(), rows, autos: autos.to_vec(), fx: fx.clone(), tags: HashMap::new() }
}

/// Which tracks take no room: inside a closed group (web main.tsx `inClosedGroup`), or hidden by this person in the
/// Tracks list (`st.hidden`), a hidden group's members with it.
pub(super) fn hidden_of(project: &Project, closed: &HashSet<String>, mine: &std::collections::BTreeSet<String>) -> Vec<bool> {
    project.tracks.iter().map(|t| mine.contains(&t.id) || t.parents.iter().any(|p| closed.contains(p) || mine.contains(p))).collect()
}
/// The groups made closed (tidy, Combine into Kit): folded when a screen first sees them.
pub(super) fn made_closed(project: &Project) -> HashSet<String> { project.tracks.iter().filter(|t| t.group && t.closed).map(|t| t.id.clone()).collect() }

/// The rows of `project` with the take lanes of the tracks in `takes` showing and `autos` automation lanes in their own
/// rows under each track, then Main's (`Lanes::own_counts`); `fx` is each track's number of inserts (`inserts::counts`, Main's under
/// `MAIN_ID`), which sets how tall its header is (`inserts::height`).
pub(super) fn rows_of(project: &Project, takes: &HashSet<String>, autos: &[usize], fx: &HashMap<String, usize>) -> crate::rows::Rows {
    let lanes = project.tracks.iter().map(|t| if takes.contains(&t.id) { t.lanes.len() } else { 0 });
    let heights = project.tracks.iter().map(|t| editor_core::track_layout::height_of(&t.id).unwrap_or_else(|| crate::inserts::height(TRACK_H, fx.get(&t.id).copied().unwrap_or(1), false)));
    let main = crate::inserts::height(TRACK_H, fx.get(crate::mixer::MAIN_ID).copied().unwrap_or(1), true);
    let n = project.tracks.len(); // `autos` is each track's count, then Main's last (`Lanes::own_counts`)
    crate::rows::Rows::with_heights(TRACK_H, heights, crate::rows::LANE_H, lanes, crate::rows::AUTO_H, autos.iter().take(n).copied()).with_main(main).with_main_autos(autos.get(n).copied().unwrap_or(0))
}

/// The project the window shows: a made-up one, or a real one through the full reader. `opened` is kept for the app.
pub(super) fn load(spec: &str, media: Option<PathBuf>) -> anyhow::Result<(Data, Option<Opened>, Duration, Duration)> {
    let t0 = Instant::now();
    if let Some(dims) = spec.strip_prefix("synthetic:") {
        let (t, c) = dims
            .split_once('x')
            .and_then(|(t, c)| Some((t.parse().ok()?, c.parse().ok()?)))
            .ok_or_else(|| anyhow::anyhow!("synthetic:TRACKSxCLIPS, e.g. synthetic:100x50"))?;
        let project = project::synthetic(t, c);
        let t_open = t0.elapsed();
        let mut peaks = HashMap::new();
        if let Some(root) = media.as_deref() {
            for t in &project.tracks {
                for c in &t.clips {
                    if let Some(h) = &c.hash {
                        if !peaks.contains_key(h) {
                            if let Some(pk) = project::peaks(root, h) {
                                peaks.insert(h.clone(), pk);
                            }
                        }
                    }
                }
            }
        }
        return Ok((data_of(project, HashMap::new(), true, Arc::new(Mutex::new(peaks)), &HashSet::new(), &HashSet::new(), &Default::default(), &[], &HashMap::new()), None, t_open, t0.elapsed() - t_open));
    }
    let p = Path::new(spec);
    // A damaged file is repaired (its original kept in Backups) and an older format copied before it converts.
    // After a launch that didn't quit cleanly: newer edits in its recovery copy are offered (Recover).
    if let Ok(f) = session::find_togeda(p) { editor_core::repair::on_open(&f); editor_core::crash::at_open(&f); }
    // The old window's working copy of it comes in first, so the engine and the editor read the same project.
    if let Some(line) = session::find_togeda(p).ok().and_then(|f| editor_core::migrate::on_open(&f)) { eprintln!("{line}"); }
    let opened = session::open(p)?;
    let t_open = t0.elapsed();
    // Peaks from a media folder (a spike's cache) when asked; the app's own arrive after connecting.
    let mut peaks = HashMap::new();
    if let Some(root) = media.as_deref() {
        for t in &opened.tl.tracks {
            for c in &t.clips {
                if let Some(h) = &c.hash {
                    if let Some(pk) = project::peaks(root, h) {
                        peaks.insert(h.clone(), pk);
                    }
                }
            }
        }
    }
    let mut data = data_of(opened.tl.clone(), opened.offsets.clone(), false, Arc::new(Mutex::new(peaks)), &HashSet::new(), &made_closed(&opened.tl), &Default::default(), &[], &crate::inserts::counts(&opened.song));
    data.tags = crate::offers::tags(&opened.song);
    Ok((data, Some(opened), t_open, t0.elapsed() - t_open))
}

/// How long to wait before each new try to reach the app (ms; the last repeats).
const RETRY_WAITS: [u64; 4] = [500, 2_000, 5_000, 10_000];

/// The Audio menu's line for a failed connect: the app's own words, or what a refused connection means.
pub(super) fn why_words(e: &str) -> String {
    let e = e.trim();
    if e.is_empty() { "the Togeda app didn't answer".into() } else { e.to_string() }
}

/// The app thread: connects, keeps the sounds, sends the snapshot; the window picks the result up from `shared`. The
/// link ends when `Shared::unlink` is called (a tab sent behind: only the front tab is connected to the engine).
pub(super) fn start_app(opened: Opened, data: Arc<Data>, shared: Arc<Shared>, app_data: PathBuf) {
    *shared.status.lock().unwrap() = "Connecting to the Togeda app...".into();
    *shared.linked.lock().unwrap() = Some((opened.path.clone(), app_data.clone()));
    let (end_tx, mut end_rx) = tokio::sync::oneshot::channel::<()>();
    *shared.link.lock().unwrap() = Some(end_tx);
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
        rt.block_on(async move {
            let counts = shared.clone();
            let counting = move |here: usize, total: usize| *counts.loading.lock().unwrap() = (here, total);
            // The app may not be ready yet (the old window tried every 500 ms): try again, a little slower each time,
            // until it answers or the tab lets go.
            let mut waits = RETRY_WAITS.iter().copied().chain(std::iter::repeat(*RETRY_WAITS.last().unwrap_or(&10_000)));
            loop {
                let connecting = session::connect_counting(&opened, &app_data, crate::audio::saved_buffer(), &counting);
                let got = tokio::select! { _ = &mut end_rx => return, got = connecting => got };
                match got {
                    Ok(live) => {
                        let msg = format!("Connected: {} sounds, snapshot {} bytes", live.imported, live.snapshot_bytes);
                        *data.peaks.lock().unwrap() = live.peaks.clone();
                        let l = *shared.looped.lock().unwrap();
                        if l.has() { let _ = live.set_loop(l); }
                        // Who the person is (their account id), so later opens write as them.
                        let _ = editor_core::share::session(&live.client, &editor_core::share::Site::from_env()).await;
                        *shared.live.lock().unwrap() = Some(Arc::new(live));
                        *shared.why.lock().unwrap() = None;
                        *shared.status.lock().unwrap() = msg;
                        break;
                    }
                    Err(e) => {
                        *shared.status.lock().unwrap() = format!("No app: {e}");
                        *shared.why.lock().unwrap() = Some(why_words(&e.to_string()));
                        let wait = std::time::Duration::from_millis(waits.next().unwrap_or(10_000));
                        tokio::select! {
                            _ = &mut end_rx => return,
                            _ = tokio::time::sleep(wait) => {}
                            _ = shared.retry.notified() => {}
                        }
                    }
                }
            }
            let _ = end_rx.await;
            *shared.live.lock().unwrap() = None;
        });
    });
}

/// `--check`: no window. Connect, play, print the position and meters, stop. Exit 1 when nothing moved.
pub(super) fn check(path: &str, app_data: &Path, seconds: f64) -> anyhow::Result<()> {
    let opened = session::open(Path::new(path))?;
    println!("opened {}: {} tracks, {} clips", opened.song.name, opened.tl.tracks.len(), opened.tl.clip_count());
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    rt.block_on(async {
        let live = session::connect(&opened, app_data, 256).await?;
        println!("connected: {} sounds, {} with peaks, snapshot {} bytes, gaps: {}", live.imported, live.peaks.len(), live.snapshot_bytes, live.gaps.len());
        live.play_from(0.0)?;
        tokio::time::sleep(Duration::from_secs_f64(seconds)).await;
        let (t, m) = (live.transport(), live.meters.lock().unwrap().clone());
        live.stop()?;
        println!("position {:.2} beats (frame {}), playing {}, peaks {:?}", live.beat_of_frame(t.pos), t.pos, t.playing, m);
        if t.pos <= 0.0 || m.iter().all(|&p| p <= 0.0) {
            anyhow::bail!("nothing moved or nothing sounded");
        }
        anyhow::Ok(())
    })
}

