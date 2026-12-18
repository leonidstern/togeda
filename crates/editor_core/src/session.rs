//! Open a project, hand it to the Togeda app, play it. No window in here (the GPUI view and the tests both use it).
//!
//! Open: the `project` crate's full reader (`open_song`, the whole `Song`); the timeline's own view of it is
//! `Song::timeline()`. Connect: the engine in this process, else `app-link.json` in the app's data folder (applink), the project's sounds from its
//! `Audio Files` folder go to the app's media store (peaks come back for drawing), the ESN1 snapshot is built by
//! crates/snapshot and handed over with `song`, Native is switched on for the project. Play and stop are messages;
//! the position arrives as `nativeState` about 20 times a second.
use anyhow::{anyhow, Context, Result};
use project::{Peaks, Project, Song};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use applink::client::Transport;
use applink::msg::ServerMsg;
use applink::{AppLink, Client, Media};
use crate::chains::Chains;

/// The plug-ins the app lists, and whether it is still looking for more. `count` counts the lists that came.
#[derive(Clone, Debug, Default)]
pub struct PluginList { pub list: Vec<applink::msg::PluginDesc>, pub hidden: Vec<String>, pub scanning: bool, pub count: u64 }

/// A take the app recorded and kept (`Live::record_stop`).
pub struct Recorded {
    /// The song's frame (engine rate) where it starts, and its length in the same frames.
    pub start: f64,
    pub frames: f64,
    pub hash: String,
    /// The file's name in the app.
    pub name: String,
    pub peaks: Option<Peaks>,
    pub lost: bool,
    /// The disk filled up: the take ended there (recs 17).
    pub full: bool,
}

pub struct Opened {
    pub song: Song,
    pub tl: Project,
    /// The .togeda file.
    pub path: PathBuf,
    /// Its project folder (Audio Files lives here).
    pub folder: PathBuf,
    /// The project's id (the app keeps its sounds and its song folder by it).
    pub id: String,
    /// Where each arrangement clip's audio starts inside its file, in beats of the project tempo.
    pub offsets: HashMap<String, f64>,
    /// The plug-in settings to start the chains with when they aren't the file's (the window's unsaved ones).
    pub plugins: Option<std::collections::BTreeMap<String, Vec<u8>>>,
}

/// A `.togeda` file, or a project folder holding one (the Backups folder is not looked at).
pub fn find_togeda(p: &Path) -> Result<PathBuf> {
    if p.is_file() {
        return Ok(p.to_path_buf());
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(p)
        .with_context(|| format!("open {}", p.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|f| f.is_file() && f.extension().is_some_and(|x| x == "togeda"))
        .collect();
    found.sort();
    found.into_iter().next().ok_or_else(|| anyhow!("no .togeda in {}", p.display()))
}

/// The Audio Files folders a project reads its sounds from: its own, and for an alternative its Main's.
pub fn sound_dirs(folder: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![folder.join("Audio Files")];
    let main = project::alt::main_dir_of(folder).join("Audio Files");
    if main != v[0] { v.push(main); }
    v.retain(|d| d.is_dir());
    v
}

/// Sounds the song plays that the engine wasn't given (`have`) and that weren't looked for yet (`tried`): files an
/// agent's edit brought into Audio Files after the window opened (Leo 2026-12-08, "audio from freesounds not loading":
/// its clips stayed "Loading audio…", because the window only read Audio Files when it connected). Sorted, each once.
pub fn new_sounds(song: &Song, have: impl Fn(&str) -> bool, tried: &std::collections::HashSet<String>) -> Vec<String> {
    let mut out: Vec<String> = song.clips.iter().filter_map(|c| c.blob.clone())
        .chain(song.session.clips.iter().filter_map(|c| c.blob.clone()))
        .chain(crate::offers::files_of(song))
        .filter(|h| h.len() == 64 && !have(h) && !tried.contains(h)).collect();
    out.sort();
    out.dedup();
    out
}

/// Where `hashes` are in the project's Audio Files (`sound_dirs`): the newest files are read first and the search
/// stops once every one is found, so a big folder isn't hashed whole for an agent's one new file.
pub fn find_sounds(folder: &Path, hashes: &[String]) -> Vec<(String, PathBuf)> {
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = sound_dirs(folder).iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten()
        .filter_map(|e| e.ok().map(|e| e.path())).filter(|p| is_sound(p))
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p)).collect();
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut left: std::collections::HashSet<&str> = hashes.iter().map(String::as_str).collect();
    let mut out = vec![];
    for (_, p) in files {
        if left.is_empty() { break; }
        let Ok((h, _)) = project::audio::sha256_file(&p) else { continue };
        if left.remove(h.as_str()) { out.push((h, p)); }
    }
    out
}

pub fn open(p: &Path) -> Result<Opened> {
    let path = find_togeda(p)?;
    let song = project::open_song(&path)?;
    let tl = song.timeline();
    let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "project".into());
    let id = song.project_id.clone().unwrap_or(stem);
    let offsets = offsets_of(&song);
    Ok(Opened { song, tl, path, folder, id, offsets, plugins: None })
}

/// The same for the project as the window holds it (unsaved edits included: the file changes only on Save), so the
/// engine plays what the person sees when a tab comes to the front or the engine starts again.
pub fn opened_from(path: &Path, song: Song, plugins: std::collections::BTreeMap<String, Vec<u8>>) -> Opened {
    let tl = song.timeline();
    let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "project".into());
    let id = song.project_id.clone().unwrap_or(stem);
    let offsets = offsets_of(&song);
    Opened { song, tl, path: path.to_path_buf(), folder, id, offsets, plugins: Some(plugins) }
}

/// Where each arrangement clip's audio starts inside its file, in beats of the project tempo.
/// Where `offsets_of` keeps a looping audio clip's loop start.
pub fn loop_key(id: &str) -> String { format!("{id}~loop") }
pub fn offsets_of(song: &Song) -> HashMap<String, f64> {
    let beat_frames = song.rate * 60.0 / song.bpm;
    let mut out: HashMap<String, f64> = song.clips.iter().filter(|c| c.span.o != 0.0).map(|c| (c.id.clone(), c.span.o / beat_frames)).collect();
    // A looping audio clip's loop start, in the same beats (draw.rs draws each pass from it).
    for c in song.clips.iter().filter(|c| !c.midi) {
        if let Some((a, _)) = c.ml { out.insert(loop_key(&c.id), a / beat_frames); }
    }
    // A comp piece plays its take from where the piece starts (drawn under its own key: project::comp_key).
    for t in song.tracks.iter().filter(|t| !t.lanes.is_empty()) {
        for (c, s, _) in project::edit::Editor::comp_pieces(song, t, None) {
            out.insert(project::comp_key(&c.id, s), (c.span.o + project::edit::ticks_to_src(song, c, s - c.span.s, c.span.o)) / beat_frames);
        }
    }
    out
}

/// The ESN1 snapshot of a project as it stands: the timeline view through the adapter, then what the full reader
/// knows and the adapter's small `Project` doesn't (fader, pan, switches; each clip's source offset and exact length,
/// gain and mute, so a split or a trimmed left edge plays the right part of its sound).
pub fn build_snapshot(song: &Song, tl: &Project, rate: u32, frames: &HashMap<String, f64>) -> snapshot::Built {
    build_snapshot_with(song, tl, rate, frames, |_| {})
}
/// The same, with `patch` writing into the input last (the mixer's solo and launches: `mixer::playback::Patch`).
pub fn build_snapshot_with(song: &Song, tl: &Project, rate: u32, frames: &HashMap<String, f64>, patch: impl FnOnce(&mut snapshot::SnapshotInput)) -> snapshot::Built {
    snapshot::build(&snapshot_input(song, tl, rate, frames, patch))
}

/// What the snapshot is built from (`build_snapshot_with` without the last step): `snapshot::song::input`, plus the
/// sounds an agent offered for clips (their lengths are known, so one can be heard without a rebuild).
pub fn snapshot_input(song: &Song, tl: &Project, rate: u32, frames: &HashMap<String, f64>, patch: impl FnOnce(&mut snapshot::SnapshotInput)) -> snapshot::SnapshotInput {
    snapshot::song::input(song, tl, rate, frames, |input| {
        for h in crate::offers::files_of(song) {
            if let Some(f) = frames.get(&h) { input.files.entry(h).or_insert(*f); }
        }
        patch(input);
    })
}

/// How the app makes each warped clip's render the snapshot names (it streams the clip until the render is made).
pub fn renders_of(built: &snapshot::Built) -> Vec<applink::msg::RenderSpec> {
    built.renders.iter().map(|r| applink::msg::RenderSpec {
        key: r.key.clone(), blob: r.blob.clone(), map: r.map.clone(), mode: r.mode, transpose: r.transpose, formants: r.formants,
    }).collect()
}

/// The snapshot's tracks in its order (the app's meters come in this order, then Main).
pub fn snapshot_track_ids(song: &Song, tl: &Project) -> Vec<String> {
    tl.tracks.iter().filter(|t| !t.group && !t.vca).map(|t| t.id.clone())
        .chain(song.tracks.iter().filter(|t| t.group || t.vca).map(|t| t.id.clone()))
        .chain(song.returns.iter().map(|r| r.id.clone()))
        .collect()
}

/// The app's data folder (on Linux ~/.local/share/togeda) unless `DAW_BRIDGE_DATA` says otherwise. A test binary (`is_test_binary`) never
/// gets the real one: it gets a folder of its own under the temp folder, so no test reads or writes this Mac's prefs
/// (a card-view test once left `cardView` in the real file, Leo 2026-12-04).
pub fn default_data_dir() -> PathBuf {
    if let Some(d) = AppLink::data_dir_from_env() {
        return d;
    }
    if is_test_binary() { return std::env::temp_dir().join(format!("togeda-test-data-{}", std::process::id())); }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    if cfg!(target_os = "macos") {
        return home.join("Library/Application Support/DAW Bridge");
    }
    // Linux: the XDG data folder (~/.local/share/togeda), as other Linux apps keep theirs.
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".local/share")).join("togeda")
}

pub use project::alt::is_test_binary;

/// For tools that drive the app offscreen (`shots`, `lab --shots`): their own data folder under the temp folder,
/// unless `DAW_BRIDGE_DATA` names one, so a run never changes this Mac's prefs or app state. Call before any thread
/// starts.
pub fn use_scratch_data(tool: &str) {
    if AppLink::data_dir_from_env().is_some() { return; }
    let dir = std::env::temp_dir().join(format!("togeda-{tool}-data-{}", std::process::id()));
    // Emptied first: the folders stay behind, and a later run that gets the same process id (the Mac's temp folder
    // held thousands) read that run's prefs: another Snap, the Chat open, the time display.
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    // SAFETY: called first thing in main, before other threads.
    unsafe { std::env::set_var("DAW_BRIDGE_DATA", &dir) };
}

pub struct Live {
    pub client: Client,
    pub rate: u32,
    pub peaks: HashMap<String, Peaks>,
    /// Sounds the app took from Audio Files, and the clips' files it doesn't have.
    pub imported: usize,
    pub unknown_files: Vec<String>,
    /// Files in Audio Files the app couldn't read ("<file>: <why>"), skipped so the project still opens.
    pub unreadable: Vec<String>,
    pub snapshot_bytes: usize,
    /// Frames of each sound by hash (at the device's rate), kept to rebuild the snapshot after an edit; files
    /// dropped in later are added (`import`).
    pub frames: Mutex<HashMap<String, f64>>,
    /// Newest peaks of the tracks, then Main (linear 0..1), and what the app said went wrong.
    pub meters: Arc<Mutex<Vec<f64>>>,
    /// Main's loudness while it plays: momentary, short-term and integrated LUFS, true peak dBTP (-inf before any).
    pub loud: Arc<Mutex<[f64; 4]>>,
    pub errors: Arc<Mutex<Vec<String>>>,
    /// Input pairs of the app's audio interface (`hwStatus`), for the Input menu.
    pub interface_pairs: Arc<std::sync::atomic::AtomicU32>,
    /// The app's plug-ins (its scan, asked for once connected; it sends the list again as a scan finds more).
    pub plugins: Arc<Mutex<PluginList>>,
    /// What the Audio menu and Settings show of the app (output, dropouts, plug-ins, MIDI, Hardware Interface).
    pub audio: Arc<Mutex<crate::audio::AudioStatus>>,
    /// The project's id as the app knows it (its folder).
    pub project: String,
    /// The app's media store and the runtime its connection lives on (files dropped in are imported through it).
    pub media: Arc<Media>,
    pub handle: tokio::runtime::Handle,
    /// The song's tempo map at the device's rate, as the last snapshot was built with (the playhead's beats).
    pub map: Mutex<project::tempo::TempoMap>,
    /// The plug-in chains the app runs and the links they play through (chains.rs).
    pub chains: Arc<Mutex<Chains>>,
    /// Each running plug-in's parameters and load as the app reports them (the cards' knobs and CPU).
    pub plug_params: Arc<Mutex<crate::plugparams::PlugParams>>,
    /// Plug-in windows that are open and the settings read back from them, waiting to go into the project.
    pub windows: Arc<Mutex<crate::window_settings::Windows>>,
    /// The project file's plug-in settings kept by hash (`plugins/<sha256>`).
    pub states: Mutex<Arc<BTreeMap<String, Vec<u8>>>>,
    chain_project: (String, String),
    /// Sounds (by sha256) the app has from this project's folder: a drum kit is sent again once its are all here.
    kit_files: Mutex<std::collections::HashSet<String>>,
    /// Output Device picks go to the app one at a time, and only the newest: what plays is what's saved.
    device_want: Mutex<String>,
    device_turn: tokio::sync::Mutex<()>,
    /// Safe mode's question: set when the project opened with its plug-ins off after two crashes in a row; Keep Off
    /// or Load Plug-ins takes it away (ui/SafeBar.tsx).
    pub safe_ask: Mutex<Option<crate::safe::LoadCrash>>,
    /// The last snapshot's input without links: a chain the app starts (or loses) sends it again with new links.
    last: Arc<Mutex<Option<snapshot::SnapshotInput>>>,
    /// Files' onsets, levels and length (frames) found in the app (`analysis`), by hash.
    found: Mutex<HashMap<String, Arc<(Vec<f64>, Vec<f32>, f64)>>>,
    /// This person's loop (beats): sent again in frames whenever the tempo map changes.
    looped: Mutex<crate::looping::Loop>,
    /// Files' levels of one channel (or all: None) found in the app (`levels`), for Strip Silence.
    levels: Mutex<HashMap<(String, Option<i32>), Arc<Vec<f32>>>>,
    /// What the MIDI controllers played lately and the take being recorded (midi.rs).
    pub midi: Arc<Mutex<crate::midi::MidiIn>>,
    /// Open Inside windows' taps of devices (inside_taps.rs), from the engine's levels.
    pub insides: Arc<Mutex<crate::inside_taps::Store>>,
}

/// Whether silent plug-ins sleep (the Audio panel; on unless turned off, `daw-plugin-sleep` in the web).
pub fn sleep_silent() -> bool { crate::prefs::get_bool("sleepSilent").unwrap_or(true) }
/// Silent plug-ins sleep, or always run (some make sound from silence, like noise or tape hiss).
pub fn set_sleep_silent(on: bool) { crate::prefs::set("sleepSilent", serde_json::Value::Bool(on)); }

/// The song's tempo map at `rate` frames a second (steady at its tempo when it has none).
/// The tempo and signature plug-ins hear at `beat` (the tempo map's, so steps, ramps and signature changes count).
pub fn host_tempo(map: &project::tempo::TempoMap, beat: f64) -> (f64, (u32, u32)) {
    let tick = beat.max(0.0) * project::PPQ;
    (map.bpm_at(tick), map.sig_at(tick))
}

/// The tempo map to the app (`nativeTempo`): plug-ins get their beat, tempo and bar from it block by block.
fn send_tempo(client: &Client, map: &project::tempo::TempoMap) {
    let (segs, sigs) = map.engine_map();
    let _ = client.send(&applink::msg::ClientMsg::NativeTempo { segs, sigs });
}

fn map_at(song: &Song, rate: u32) -> project::tempo::TempoMap {
    match &song.tempo { Some(m) => project::tempo::TempoMap::new(m.bpm0, &m.points, rate as f64, m.sig0, &m.sigs), None => project::tempo::TempoMap::new(song.bpm, &[], rate as f64, song.sig, &[]) }
}

/// The input with the links that play now (Main's as its own record), built and handed to the app.
/// engine.ts reroll: the next seed (a 32-bit linear congruence).
pub fn reroll(seed: i64) -> i64 { ((seed as u32 as u64 * 1664525 + 1013904223) & 0xffff_ffff) as i64 }
fn send_linked(client: &Client, chains: &Chains, mut input: snapshot::SnapshotInput) -> Result<usize> {
    let live = if chains.bypass { Default::default() } else { chains.live_links() };
    input.links = live.iter().filter(|(t, _)| Some(*t) != chains.main.as_ref()).map(|(t, k)| (t.clone(), *k as i32)).collect();
    input.main_link = chains.main.as_ref().map(|m| live.get(m).map_or(-1, |k| *k as i32));
    let built = snapshot::build(&input);
    client.song(&built.bytes, &built.sources, &live, &renders_of(&built))?;
    Ok(built.bytes.len())
}

fn is_sound(p: &Path) -> bool {
    p.is_file() && crate::import::is_sound(p)
        && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

/// Connects as the window, keeps the sounds, builds and sends the snapshot (the app is left stopped at the start).
pub async fn connect(op: &Opened, data_dir: &Path, buffer: u32) -> Result<Live> { connect_counting(op, data_dir, buffer, &|_, _| {}).await }

/// `connect`, telling `loading` how many of the project's sound files the app has read so far, of how many (the info
/// bar's "Loading audio: 3 of 12 files").
pub async fn connect_counting(op: &Opened, data_dir: &Path, buffer: u32, loading: &(dyn Fn(usize, usize) + Send + Sync)) -> Result<Live> {
    // The engine in this process (direct calls), else a Togeda running beside the editor (its app-link.json).
    let client = Client::open(data_dir, Duration::from_secs(15))
        .await
        .map_err(|e| anyhow!("no engine to connect to ({e}); is the Togeda app running?"))?;
    let media = Media::connect_via(&client).await?;
    media.set_project(&op.id);

    // The sounds of the project folder, by the hash the app gives them (the clips name them by it).
    let mut frames: HashMap<String, f64> = HashMap::new();
    let mut peaks = HashMap::new();
    let mut imported = 0;
    let mut unreadable: Vec<String> = vec![];
    let mut here: std::collections::HashSet<String> = Default::default();
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let cache = std::env::temp_dir().join(format!("togeda-gpui-peaks-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(cache.join("cache"))?;
    // The arrangement's sounds and the Session View's (launched clips play from the same frames, and draw peaks).
    let offered = crate::offers::files_of(&op.song);
    let wanted: std::collections::HashSet<&str> = op.tl.tracks.iter().flat_map(|t| t.clips.iter().filter_map(|c| c.hash.as_deref()))
        .chain(op.song.session.clips.iter().filter_map(|c| c.blob.as_deref()))
        .chain(offered.iter().map(String::as_str)).collect();
    // An alternative's sounds are in its Main's Audio Files (alternatives share them; agents and Combine into Kit
    // write there), its own folder's too when it has one.
    let dirs = sound_dirs(&op.folder);
    if !dirs.is_empty() {
        let mut files: Vec<PathBuf> = dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten()
            .filter_map(|e| e.ok().map(|e| e.path())).filter(|p| is_sound(p)).collect();
        files.sort();
        let total = files.len();
        for (i, f) in files.into_iter().enumerate() {
            loading(i, total);
            // A file that can't be read (empty, damaged, over 2 GB, a format nothing here decodes) is skipped and named:
            // its clips show as missing, and the project still opens and plays the rest.
            let name = f.file_name().unwrap_or_default().to_string_lossy().to_string();
            let bytes = match crate::import::read_sound(&f) { Ok(b) => b, Err(e) => { unreadable.push(format!("{e:#}")); continue; } };
            let got = match media.import(&name, 48000, &bytes, None, false).await {
                Ok(g) => g,
                Err(applink::Error::App { message, .. }) => { unreadable.push(format!("{name}: {message}")); continue; }
                Err(e @ (applink::Error::Closed | applink::Error::Timeout(_) | applink::Error::Ws(_))) => return Err(anyhow!("keep {name}: {e}")),
                Err(e) => { unreadable.push(format!("{name}: {e}")); continue; }
            };
            drop(bytes);
            imported += 1;
            let h = got.meta.hash.clone();
            here.insert(h.clone());
            if !wanted.contains(h.as_str()) {
                continue;
            }
            // Meta frames are in the file's own rate; the snapshot counts in the engine's (set once it answers).
            frames.insert(h.clone(), got.meta.frames as f64 / got.meta.rate.max(1) as f64);
            if let Ok(pk) = media.peaks(&h).await {
                if std::fs::write(cache.join("cache").join(format!("{h}.peaks-v1")), pk).is_err() { continue; }
                if let Some(p) = project::peaks(&cache, &h) {
                    peaks.insert(h, p);
                }
            }
        }
    }
    loading(1, 1);
    let _ = std::fs::remove_dir_all(&cache);
    let unknown_files: Vec<String> = wanted.iter().filter(|h| !frames.contains_key(**h)).map(|h| h.to_string()).collect();

    // The folder the file was opened from is the project's (exports, commits and sounds go there, not a copy in
    // ~/Music/Togeda).
    client.song_open_in(&op.id, &op.song.name, &op.folder).await?;
    let (rate, out) = client.native_on_with(&op.id, Some(buffer), false, Some(crate::audio::saved_rate()), crate::audio::saved_device()).await?;
    // Cue Out as this Mac keeps it (Leo 2026-12-04, G1 + G3): its answer is the output's newest numbers.
    let out = if crate::audio::cue_pair() > 0 {
        client.native_cue(crate::audio::cue_pair(), crate::audio::preview_to_cue(), crate::audio::click_to_cue()).await.ok().or(out)
    } else { out };
    let rate = rate as u32;
    for f in frames.values_mut() { *f *= rate as f64; }  // seconds until now: the engine's frames

    let states = Arc::new(match &op.plugins { Some(p) => p.clone(), None => project::read_parts(&op.path).map(|p| p.plugins).unwrap_or_default() });
    let chains = Arc::new(Mutex::new(Chains::default()));
    // Safe mode (safe.rs): the app ended twice in a row while this project's plug-ins loaded.
    let safe_ask = crate::safe::on_open(&op.id);
    chains.lock().unwrap().safe = safe_ask.is_some();
    if safe_ask.is_none() && op.song.tracks.iter().chain(op.song.returns.iter()).chain(op.song.main.iter()).any(|t| !t.fx.is_empty()) {
        crate::safe::mark_loading(&op.id, None, None);
    }
    let _ = client.send(&applink::msg::ClientMsg::Sleep { on: sleep_silent() });
    for m in chains.lock().unwrap().plan(&op.song, &states, &|h| here.contains(h), &op.id, &op.song.name, rate as f64) { client.send(&m)?; }
    let input = snapshot_input(&op.song, &op.tl, rate, &frames, |_| {});
    let built = snapshot::build(&input);
    let last = Arc::new(Mutex::new(Some(input)));

    let meters = Arc::new(Mutex::new(vec![]));
    let loud = Arc::new(Mutex::new([f64::NEG_INFINITY; 4]));
    let lo2 = loud.clone();
    let errors = Arc::new(Mutex::new(vec![]));
    let mut rx = client.events();
    let interface_pairs = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let audio = Arc::new(Mutex::new(crate::audio::AudioStatus::default()));
    {
        // `nativeOn`'s answer came before this reader: its output starts the menu.
        let mut a = audio.lock().unwrap();
        if let Some(out) = &out { a.take(&ServerMsg::NativeOut { out: out.clone() }); }
        // Clips whose files the app doesn't have play silent: said once after connecting.
        a.note_missing(&unknown_files);
        // What opening repaired in the file, or found missing (repair.rs).
        a.notes.extend(crate::repair::take_notes(&op.path));
        if !unreadable.is_empty() { a.notes.push(format!("Togeda couldn't read {} in Audio Files, so {} clips play silent: {}.", if unreadable.len() == 1 { "1 file".to_string() } else { format!("{} files", unreadable.len()) }, if unreadable.len() == 1 { "its" } else { "their" }, unreadable.join("; "))); }
    }
    let plugins = Arc::new(Mutex::new(PluginList::default()));
    let midi = Arc::new(Mutex::new(crate::midi::MidiIn::default()));
    let (mi2, rate2) = (midi.clone(), rate as f64);
    let (m2, e2, p2, a2, pl2) = (meters.clone(), errors.clone(), interface_pairs.clone(), audio.clone(), plugins.clone());
    let (c2, l2, cl2) = (chains.clone(), last.clone(), client.clone());
    let pid = op.id.clone();
    let plug_params = Arc::new(Mutex::new(crate::plugparams::PlugParams::default()));
    let pp2 = plug_params.clone();
    let windows = Arc::new(Mutex::new(crate::window_settings::Windows::default()));
    let w2 = windows.clone();
    let insides = Arc::new(Mutex::new(crate::inside_taps::Store::default()));
    let in2 = insides.clone();
    tokio::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            a2.lock().unwrap().take(&msg);
            pp2.lock().unwrap().take(&msg);
            let asks = w2.lock().unwrap().take(&msg);
            for m in asks { let _ = cl2.send(&m); }
            // What a plug-in holds is never sent back to it; a `setState` answered means reads count again.
            match &msg {
                ServerMsg::State { track, key, data, req: None, .. } => c2.lock().unwrap().on_state(track, key, data),
                ServerMsg::StateSet { track, key, .. } => c2.lock().unwrap().on_state_set(track, key),
                ServerMsg::Error { for_: Some(f), track: Some(track), key: Some(key), .. } if f == "setState" => c2.lock().unwrap().on_state_set(track, key),
                _ => {}
            }
            match msg {
                ServerMsg::Levels { track, slots } => in2.lock().unwrap().take(&track, &slots),
                ServerMsg::NativeState { peaks, loud, .. } => {
                    *m2.lock().unwrap() = peaks;
                    if let Some(l) = loud { let mut g = lo2.lock().unwrap(); for (i, v) in l.iter().take(4).enumerate() { g[i] = v.unwrap_or(f64::NEG_INFINITY); } }
                }
                // A controller played: kept where it was heard (the playhead less how long ago the app got it).
                ServerMsg::Midi { ev, age, pos: heard } => {
                    let (now, t) = (crate::midi::now_ms(), cl2.transport());
                    let mut m = mi2.lock().unwrap();
                    for (i, (port, d)) in ev.into_iter().enumerate() {
                        let a = age.get(i).copied().unwrap_or(0.0).max(0.0);
                        // The app says where each was heard; an older one only how long ago: then the heard place
                        // now (the last state's, moved on by the clock) less that.
                        let pos = if heard.is_empty() {
                            t.playing.then(|| (t.heard_at(std::time::Instant::now(), rate2) - a / 1000.0 * rate2).max(0.0))
                        } else {
                            heard.get(i).copied().flatten().map(|f| f.max(0.0))
                        };
                        m.add_from(&port, crate::midi::Played { at: now - a, pos, d });
                    }
                }
                // An app with no hardware hub (the headless one) answers hwStatus with "unsupported": no interface, not an error.
                ServerMsg::Error { for_: Some(f), code: Some(c), .. } if f.starts_with("hw") && c == "unsupported" => {}
                ServerMsg::Error { code, message, .. } => e2.lock().unwrap().push(format!("{code:?}: {message:?}")),
                ref hw @ ServerMsg::HwStatus { .. } => p2.store(hw.input_pairs().unwrap_or(0), std::sync::atomic::Ordering::Relaxed),
                ServerMsg::Plugins { list, hidden, scanning } => {
                    let mut p = pl2.lock().unwrap();
                    p.list = list.into_iter().filter(|x| !hidden.contains(&x.id)).collect();
                    p.hidden = hidden;
                    p.scanning = scanning.unwrap_or(false);
                    p.count += 1;
                }
                ServerMsg::Chain { track, slots, .. } => {
                    let mut c = c2.lock().unwrap();
                    let changed = c.on_status(&track, slots);
                    // Values that waited for a plug-in to load (an Undo while it loaded, a reload's copy) go now.
                    for m in c.take_ready() { let _ = cl2.send(&m); }
                    if !c.safe {
                        if c.all_loaded() { crate::safe::loaded(&pid); }
                        else if let Some((t, p)) = c.loading() { crate::safe::mark_loading(&pid, Some(t), Some(p)); }
                    } else if !c.safe_on.is_empty() {
                        // Brought back one at a time: a crash now names this one; done, only the marker goes.
                        if c.all_loaded() { crate::safe::step_done(&pid); }
                        else if let Some((t, p)) = c.loading() { crate::safe::mark_loading(&pid, Some(t), Some(p)); }
                    }
                    if changed && let Some(input) = l2.lock().unwrap().clone()
                        && let Err(e) = send_linked(&cl2, &c, input) { e2.lock().unwrap().push(format!("snapshot: {e}")); }
                }
                _ => {}
            }
        }
    });
    // Every few seconds the settings of each open plug-in window are asked for (a patch loaded there moves no knob).
    {
        let (weak, c) = (Arc::downgrade(&windows), client.clone());
        tokio::spawn(async move {
            let mut every = tokio::time::interval(std::time::Duration::from_secs(crate::window_settings::POLL_SECS));
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                every.tick().await;
                let Some(w) = weak.upgrade() else { return };
                let asks = w.lock().unwrap().poll();
                for m in asks { if c.send(&m).is_err() { return; } }
            }
        });
    }
    client.song(&built.bytes, &built.sources, &BTreeMap::new(), &renders_of(&built))?;
    let map = map_at(&op.song, rate);
    send_tempo(&client, &map);
    let _ = client.send(&applink::msg::ClientMsg::HwStatus); // an older app without hardware just doesn't answer
    // The plug-ins found and the MIDI controllers, for the Audio menu and Settings.
    let _ = client.send(&applink::msg::ClientMsg::Plugins);
    let _ = client.send(&applink::msg::ClientMsg::MidiOn);
    let _ = client.send(&applink::msg::ClientMsg::MidiFocus); // this window plays and records them
    let _ = client.send(&applink::msg::ClientMsg::Settings); // an older app doesn't answer: Settings shows less
    // The upload queue (the info bar's "Uploading 2 files, 40%"); the app sends it again whenever an upload moves.
    let _ = client.send(&applink::msg::ClientMsg::SongUploads { req: client.req_id() });
    Ok(Live {
        client,
        rate,
        map: Mutex::new(map),
        looped: Mutex::new(Default::default()),
        peaks,
        imported,
        unknown_files,
        unreadable,
        snapshot_bytes: built.bytes.len(),
        frames: Mutex::new(frames),
        meters,
        loud,
        errors,
        interface_pairs,
        plugins,
        audio,
        project: op.id.clone(),
        media: Arc::new(media),
        handle: tokio::runtime::Handle::current(),
        chains,
        plug_params,
        windows,
        states: Mutex::new(states),
        chain_project: (op.id.clone(), op.song.name.clone()),
        kit_files: Mutex::new(here),
        device_want: Mutex::new(String::new()),
        device_turn: tokio::sync::Mutex::new(()),
        safe_ask: Mutex::new(safe_ask),
        last,
        found: Mutex::new(HashMap::new()),
        levels: Mutex::new(HashMap::new()),
        midi,
        insides,
    })
}

impl Live {
    /// A click on a plug-in (its card's window button, its header line): its window opens, or closes when it is open
    /// already (Leo 2026-12-03, "plugin window one click open second should close").
    pub fn toggle_editor(&self, track: &str, key: &str) {
        let close = self.windows.lock().unwrap().is_open(track, key);
        let _ = self.client.send(&applink::msg::ClientMsg::Editor { track: track.into(), key: key.into(), close });
    }
    /// A device's Inside window asks the engine to hear one block, bypass one, tap the picked one (`open`), or puts the
    /// slot back as written (`open` false: the window closed; its taps go).
    pub fn set_inside(&self, track: &str, key: &str, ask: &crate::inside_taps::Ask, open: bool) {
        if !open { self.insides.lock().unwrap().forget(track, key); }
        let _ = self.client.send(&ask.msg(track, key, open));
    }
    /// The slot's taps while its Inside window is open (a copy: the window draws from it).
    pub fn inside_taps(&self, track: &str, key: &str) -> Option<crate::inside_taps::Taps> {
        self.insides.lock().unwrap().get(track, key).cloned()
    }
    /// Run `f` on the connection's runtime (the editor's executor is not tokio; applink's futures need it).
    pub async fn on_runtime<T: Send + 'static>(&self, f: impl std::future::Future<Output = T> + Send + 'static) -> Result<T> {
        self.handle.spawn(f).await.map_err(|e| anyhow!("stopped: {e}"))
    }
    /// A dropped file through the app (hashed, kept, decoded, peaks made), on the connection's runtime: its hash,
    /// frames at `song_rate` and peaks. The snapshot learns its length from here on.
    /// An error says the file and the app's reason ("Pad.m4a: unsupported format"); `imp::needs_apple` tells the
    /// formats `convert_audio` turns into FLAC.
    pub async fn import(self: Arc<Self>, name: String, bytes: impl Into<Arc<Vec<u8>>>, song_rate: f64) -> Result<(String, f64, Option<project::Peaks>)> {
        let me = self.clone();
        let bytes: Arc<Vec<u8>> = bytes.into();
        self.handle.clone().spawn(async move {
            let got = me.media.import(&name, 48000, &bytes, None, false).await.map_err(|e| match e {
                applink::Error::App { message, .. } => anyhow!("{name}: {message}"),
                e => anyhow!("{name}: {e}"),
            })?;
            let h = got.meta.hash.clone();
            let r = got.meta.rate.max(1) as f64;
            me.kit_files.lock().unwrap().insert(h.clone());
            me.frames.lock().unwrap().insert(h.clone(), got.meta.frames as f64 * me.rate as f64 / r);
            let peaks = me.media.peaks(&h).await.ok().and_then(|pk| project::peaks_from(&pk));
            Ok((h, got.meta.frames as f64 * song_rate / r, peaks))
        }).await.map_err(|e| anyhow!("import stopped: {e}"))?
    }
    /// A file only Apple's decoders read (M4A, AAC, ALAC, CAF…) turned into 24-bit FLAC by the app (Bridge.cpp
    /// audioConvert; web client.ts convertAudio): sent a piece at a time, the FLAC read back, the app's copy discarded.
    /// `file` is the file's name with its extension.
    pub async fn convert_audio(self: Arc<Self>, file: String, bytes: Arc<Vec<u8>>) -> Result<Vec<u8>> {
        use base64::Engine as _;
        use applink::msg::ClientMsg;
        const PIECE: usize = 4 << 20;
        if bytes.len() as u64 > crate::import::MAX_BYTES { return Err(anyhow!("{file} is larger than 2 GB")); }
        let (me, project) = (self.clone(), self.project.clone());
        let b64 = base64::engine::general_purpose::STANDARD;
        self.handle.clone().spawn(async move {
            let name: String = file.chars().take(200).collect();
            let size = bytes.len();
            let (mut job, mut offset) = (0i64, 0usize);
            let token = loop {
                let piece = &bytes[offset..(offset + PIECE).min(size)];
                let mut m = serde_json::Map::new();
                m.insert("project".into(), project.clone().into());
                m.insert("job".into(), job.into());
                m.insert("name".into(), name.clone().into());
                m.insert("offset".into(), offset.into());
                m.insert("size".into(), size.into());
                m.insert("data".into(), b64.encode(piece).into());
                let v = match me.client.request_within(Duration::from_secs(300), move |req| { m.insert("req".into(), req.into()); ClientMsg::AudioConvert(m) }).await {
                    Ok(ServerMsg::Unknown(v)) if v.get("t").and_then(|t| t.as_str()) == Some("audioConverted") => v,
                    Ok(other) => return Err(anyhow!("{file}: the app answered {other:?}")),
                    Err(applink::Error::App { message, .. }) => return Err(anyhow!("{file}: {message}")),
                    Err(e) => return Err(anyhow!("{file}: {e}")),
                };
                job = v.get("job").and_then(|j| j.as_i64()).unwrap_or(0);
                offset += piece.len();
                if let Some(t) = v.get("token").and_then(|t| t.as_str()) { break t.to_string(); }
                if offset >= size { return Err(anyhow!("{file}: the app didn't convert it")); }
            };
            let mut out: Vec<u8> = vec![];
            let mut total = 1u64;
            let read = async {
                while (out.len() as u64) < total {
                    let at = out.len() as f64;
                    let t = token.clone();
                    let v = match me.client.request_within(Duration::from_secs(30), |req| ClientMsg::OpenRead { req, token: t, offset: at }).await? {
                        ServerMsg::Unknown(v) if v.get("t").and_then(|t| t.as_str()) == Some("openFile") => v,
                        other => return Err(anyhow!("expected a file, got {other:?}")),
                    };
                    if v.get("offset").and_then(|o| o.as_f64()) != Some(at) { return Err(anyhow!("the app sent the wrong part of the file")); }
                    total = v.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
                    let data = b64.decode(v.get("data").and_then(|d| d.as_str()).unwrap_or("")).map_err(|e| anyhow!("{e}"))?;
                    if data.is_empty() && (out.len() as u64) < total { return Err(anyhow!("the app stopped reading the file")); }
                    out.extend_from_slice(&data);
                }
                anyhow::Ok(())
            }.await;
            let _ = me.client.send(&ClientMsg::ExportDiscard { tokens: vec![token] });
            read.with_context(|| format!("{file}: reading its FLAC"))?;
            Ok(out)
        }).await.map_err(|e| anyhow!("converting stopped: {e}"))?
    }
    /// A file's samples at `rate` (the song's: clips count source frames at it), the whole file, a Vec a channel.
    pub async fn pcm(self: Arc<Self>, hash: String, rate: u32) -> Result<Vec<Vec<f32>>> {
        let me = self.clone();
        self.handle.clone().spawn(async move {
            let got = me.media.pcm(&hash, rate, 0, u32::MAX as u64).await.with_context(|| format!("samples of {hash}"))?;
            Ok(got.channels)
        }).await.map_err(|e| anyhow!("reading samples stopped: {e}"))?
    }
    /// A warped clip's render for Export > AAF: the app renders the file `source` along `map` (render frame, source frame
    /// pairs, flat; web warp.ts mapPoints) and the samples of that render come back, a Vec a channel.
    /// `settings`: the clip's warp mode, transpose and formants, so the render sounds as it plays.
    pub async fn warp_pcm(self: Arc<Self>, source: String, name: String, rate: u32, map: Vec<f64>, settings: (u8, f64, bool)) -> Result<Vec<Vec<f32>>> {
        let me = self.clone();
        self.handle.clone().spawn(async move {
            let bytes = me.media.original(&source).await.with_context(|| format!("read {source}"))?;
            let made = me.media.warp(&name, rate, &map, Some(settings), &bytes).await.with_context(|| format!("warp {name}"))?;
            let got = me.media.pcm(&made.meta.hash, rate, 0, u32::MAX as u64).await.with_context(|| format!("samples of the warp of {name}"))?;
            Ok(got.channels)
        }).await.map_err(|e| anyhow!("warping stopped: {e}"))?
    }
    /// The onsets and levels of each file in `hashes`, found in the app once each (Analyze.cpp), by hash.
    pub async fn analysis(self: Arc<Self>, hashes: Vec<String>) -> Result<HashMap<String, Arc<(Vec<f64>, Vec<f32>, f64)>>> {
        let me = self.clone();
        self.handle.clone().spawn(async move {
            let mut out = HashMap::new();
            for h in hashes {
                let kept = me.found.lock().unwrap().get(&h).cloned();
                let a = match kept {
                    Some(a) => a,
                    None => {
                        let hits = me.client.analyze(&me.project, &h, "hits", None).await.with_context(|| format!("hits of {h}"))?;
                        let levels = me.client.analyze(&me.project, &h, "levels", None).await.with_context(|| format!("levels of {h}"))?;
                        let a = Arc::new((hits.at, levels.levels, levels.frames));
                        me.found.lock().unwrap().insert(h.clone(), a.clone());
                        a
                    }
                };
                out.insert(h, a);
            }
            Ok(out)
        }).await.map_err(|e| anyhow!("analysis stopped: {e}"))?
    }
    /// A file's beats as the app's tracker finds them in the whole file (Auto-Warp; Analyze.cpp findBeats): frames at
    /// 48 kHz, the tempo, the beat that starts the first bar, and how sure it is.
    pub async fn beats(self: Arc<Self>, hash: String) -> Result<(crate::warp_plan::Beats, f64)> {
        let me = self.clone();
        self.handle.clone().spawn(async move {
            let a = me.client.analyze(&me.project, &hash, "beats", None).await.with_context(|| format!("beats of {hash}"))?;
            Ok((crate::warp_plan::Beats { beats: a.at, bpm: a.bpm, downbeat: a.downbeat }, a.confidence))
        }).await.map_err(|e| anyhow!("finding the beats stopped: {e}"))?
    }
    /// The level of every `cutting::LEVEL_BLOCK` frames of these files (one channel, or all), found in the app once.
    pub async fn levels(self: Arc<Self>, files: Vec<(String, Option<i32>)>) -> Result<HashMap<(String, Option<i32>), Arc<Vec<f32>>>> {
        let me = self.clone();
        self.handle.clone().spawn(async move {
            let mut out = HashMap::new();
            for k in files {
                let kept = me.levels.lock().unwrap().get(&k).cloned()
                    .or_else(|| if k.1.is_none() { me.found.lock().unwrap().get(&k.0).map(|a| Arc::new(a.1.clone())) } else { None });
                let lv = match kept {
                    Some(lv) => lv,
                    None => {
                        let a = me.client.analyze(&me.project, &k.0, "levels", k.1).await.with_context(|| format!("levels of {}", k.0))?;
                        let lv = Arc::new(a.levels);
                        me.levels.lock().unwrap().insert(k.clone(), lv.clone());
                        lv
                    }
                };
                out.insert(k, lv);
            }
            Ok(out)
        }).await.map_err(|e| anyhow!("levels stopped: {e}"))?
    }
    /// Starts a take from `from` (`track_index`: a track's place in the snapshot, for a take from its output).
    pub async fn record_start(self: Arc<Self>, from: crate::record::Source, track_index: Option<i32>) -> Result<()> {
        use crate::record::Source;
        let f = match from {
            Source::Mic => applink::RecFrom::Mic,
            Source::Pair(p) => applink::RecFrom::Pair(p),
            Source::Track(_) => applink::RecFrom::Track(track_index.ok_or_else(|| anyhow!("that track isn't playing yet: try again in a moment"))?),
        };
        let me = self.clone();
        self.handle.clone().spawn(async move { me.client.record_start(f).await.map_err(Into::into) }).await.map_err(|e| anyhow!("record stopped: {e}"))?
    }
    /// Stops the take, reads it back and keeps it as a FLAC in the app (`name`): where it starts (engine frames),
    /// its hash, frames, peaks, and whether the Mac lost some of it. `mic`: kept mono. The file goes into the
    /// project's Audio Files too (`folder`), where the project reads its sounds when it opens.
    pub async fn record_stop(self: Arc<Self>, name: String, mic: bool, folder: PathBuf) -> Result<Recorded> {
        let me = self.clone();
        self.handle.clone().spawn(async move {
            let take = me.client.record_stop().await?;
            if take.pcm.is_empty() || take.start < 0 { return Err(anyhow!("nothing was recorded")); }
            let frames = (take.pcm.len() / 2) as f64;
            let (pcm, ch) = crate::record::channels(take.pcm, mic);
            // A take that can't be kept (a full disk) is still on disk as it recorded: say where (recs 17).
            let file = take.file.clone();
            let kept = async {
                let got = me.media.take(&name, me.rate, ch, &pcm).await.with_context(|| format!("keep {name}"))?;
                let h = got.meta.hash.clone();
                let ext = if got.meta.format.is_empty() { "flac".to_string() } else { got.meta.format.to_lowercase() };
                let bytes = me.media.original(&h).await.context("read the take back")?;
                crate::import::keep(&folder, Path::new(&format!("{name}.{ext}")), &bytes)?;
                Ok::<_, anyhow::Error>(got)
            }.await;
            let got = match kept {
                Ok(g) => g,
                Err(e) => return Err(anyhow!(crate::record::not_kept(&format!("{e:#}"), &file, frames / me.rate as f64))),
            };
            if !file.is_empty() { let _ = std::fs::remove_file(&file); }  // in Audio Files now
            let h = got.meta.hash.clone();
            me.frames.lock().unwrap().insert(h.clone(), frames);
            let mut peaks = None;
            if let Ok(pk) = me.media.peaks(&h).await {
                let cache = std::env::temp_dir().join(format!("togeda-gpui-take-{}", std::process::id()));
                let _ = std::fs::create_dir_all(cache.join("cache"));
                if std::fs::write(cache.join("cache").join(format!("{h}.peaks-v1")), pk).is_ok() { peaks = project::peaks(&cache, &h); }
                let _ = std::fs::remove_file(cache.join("cache").join(format!("{h}.peaks-v1")));
            }
            Ok(Recorded { start: take.start as f64, frames, hash: h, name: got.meta.name.clone(), peaks, lost: take.lost, full: take.full })
        }).await.map_err(|e| anyhow!("record stopped: {e}"))?
    }
    /// Loads a print copy of `track`'s plug-ins for an export the app makes (client.ts loadPrint); its id. Wait for it
    /// with `print_ready`, let it go with `unload_print`.
    pub async fn load_print(self: &Arc<Self>, song: &Song, track: &str) -> std::result::Result<String, String> {
        // The copy takes what each running plug-in holds now (a patch loaded in its own window a moment ago isn't in the
        // project yet), the project's saved settings for one that isn't playing (client.ts `printSlots`).
        let keys: Vec<String> = {
            let c = self.chains.lock().unwrap();
            song.main.iter().chain(song.returns.iter()).chain(song.tracks.iter()).find(|t| t.id == track)
                .map(|t| t.fx.iter().filter(|s| c.slot(track, &s.key).is_some_and(|x| x.status == "ok")).map(|s| s.key.clone()).collect()).unwrap_or_default()
        };
        let mut live = BTreeMap::new();
        for key in keys {
            if let Ok((data, _)) = self.clone().read_state(track.to_string(), key.clone()).await && !data.is_empty() { live.insert(key, data); }
        }
        let states = self.states.lock().unwrap().clone();
        let (id, msg) = self.chains.lock().unwrap().print(song, &states, &live, track, &self.chain_project.0, &self.chain_project.1, self.rate as f64)
            .ok_or_else(|| "That track has no plug-ins.".to_string())?;
        self.client.send(&msg).map_err(|e| format!("The audio engine isn't answering: {e}"))?;
        Ok(id)
    }
    /// Loads a print copy of one plug-in with its settings (Render with Plug-in); its id. Wait for it with `print_ready`,
    /// let it go with `unload_print`.
    pub fn load_print_plugin(&self, name: &str, plugin: &str, state: Option<String>, params: std::collections::BTreeMap<String, f64>) -> std::result::Result<String, String> {
        let (id, msg) = self.chains.lock().unwrap().print_plugin(name, plugin, state, params, &self.chain_project.0, &self.chain_project.1, self.rate as f64);
        self.client.send(&msg).map_err(|e| format!("The audio engine isn't answering: {e}"))?;
        Ok(id)
    }
    /// Settings read back from a plug-in's window, kept by hash like the file's own (a chain sent again carries them).
    pub fn keep_state(&self, hash: String, bytes: Vec<u8>) {
        let mut g = self.states.lock().unwrap();
        Arc::make_mut(&mut g).entry(hash).or_insert(bytes);
    }
    /// The project's plug-in settings kept by hash that this session doesn't have yet (an agent's `fx … patch` brought
    /// in, a device's, a pasted rack's): kept, so the next plan sends them to the plug-ins. Without them a new slot's
    /// chain went with no settings and an Omnisphere an agent set up played its default patch (Leo 2026-12-07).
    pub fn take_states(&self, from: &BTreeMap<String, Vec<u8>>) -> bool {
        crate::chains::add_missing_states(&mut self.states.lock().unwrap(), from)
    }
    /// Asks every open plug-in window and every changed slot for its settings once more and waits (at most `wait`) for
    /// the answers, so `Windows::drain` has them before the project lets go of the engine. Blocks the caller: the
    /// answers come on the connection's runtime. False when some didn't answer in time.
    pub fn last_reads(&self, wait: Duration) -> bool {
        let (asks, keys) = self.windows.lock().unwrap().ask_last();
        if keys.is_empty() { return true; }
        for m in &asks { if self.client.send(m).is_err() { return false; } }
        let until = std::time::Instant::now() + wait;
        loop {
            if self.windows.lock().unwrap().has_reads(&keys) { return true; }
            if std::time::Instant::now() >= until { return false; }
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    /// The settings of a track insert, kept by hash in the project file or in the slot.
    pub fn slot_state(&self, s: &project::types::FxSlot) -> Option<String> {
        crate::chains::Chains::slot_state(s, &self.states.lock().unwrap())
    }
    /// A loaded slot's settings as its plug-in reports them now (base64, and each parameter's value): what was set in
    /// its own window (Render with Plug-in reads its preview's this way).
    pub async fn read_state(self: Arc<Self>, track: String, key: String) -> std::result::Result<(String, std::collections::BTreeMap<String, f64>), String> {
        let me = self.clone();
        let r = self.on_runtime(async move {
            me.client.request_within(std::time::Duration::from_secs(5), |req| applink::msg::ClientMsg::State { track, key, req: Some(req) }).await
        }).await.map_err(|e| e.to_string())?;
        match r.map_err(|e| e.to_string())? {
            applink::msg::ServerMsg::State { data, params, .. } => Ok((data, params.into_iter().filter(|p| !p.id.is_empty()).map(|p| (p.id, p.v)).collect())),
            _ => Err("The Togeda app didn't say the plug-in's settings.".into()),
        }
    }
    pub fn print_ready(&self, id: &str) -> Option<std::result::Result<(), String>> { self.chains.lock().unwrap().print_ready(id) }
    pub fn unload_print(&self, id: &str) {
        self.chains.lock().unwrap().prints.remove(id);
        let _ = self.client.send(&applink::msg::ClientMsg::Unchain { track: id.to_string() });
    }
    /// Sends the snapshot of the project as it is now (after an edit); the app swaps it in, playing or not.
    pub fn resend(&self, song: &Song, tl: &Project) -> Result<usize> {
        self.resend_with(song, tl, |_| {})
    }
    /// Sends only the plug-in chains that changed (a held knob's lane let go or came back), not the snapshot.
    pub fn resend_chains(&self, song: &Song) -> Result<()> {
        let states = self.states.lock().unwrap().clone();
        let mut chains = self.chains.lock().unwrap();
        self.send_plan(&mut chains, song, &states)
    }
    /// `Chains::plan` sent to the app; a slot that gets new settings drops the window reads waiting for it.
    fn send_plan(&self, chains: &mut Chains, song: &Song, states: &BTreeMap<String, Vec<u8>>) -> Result<()> {
        let here = self.kit_files.lock().unwrap().clone();
        let f = self.heard_frame();
        chains.at = self.map.lock().unwrap().tick_at(f).max(0.0);
        for m in chains.plan(song, states, &|h| here.contains(h), &self.chain_project.0, &self.chain_project.1, self.rate as f64) {
            if let applink::msg::ClientMsg::SetState { track, key, .. } | applink::msg::ClientMsg::Reload { track, key } = &m {
                self.windows.lock().unwrap().forget(track, key);
            }
            if let applink::msg::ClientMsg::Set { track, key, id: Some(id), v, .. } = &m { self.plug_params.lock().unwrap().set_id(track, key, id, *v); }
            self.client.send(&m)?;
        }
        Ok(())
    }
    pub fn resend_with(&self, song: &Song, tl: &Project, patch: impl FnOnce(&mut snapshot::SnapshotInput)) -> Result<usize> {
        self.resend_how(song, tl, false, patch)
    }
    /// `resend_with` for a step of a held tempo drag (rec 8, Leo 2026-12-05): while playing (no loop on), the new tempo
    /// is spliced in a moment past the playhead (`TempoMap::spliced`), so the engine plays on with no relocate. Each
    /// relocate re-cued the streams: ~20 ms of silence per step. The let-go's send is a plain one (one relocate), so
    /// the engine ends on the project's own map.
    pub fn resend_spliced(&self, song: &Song, tl: &Project, patch: impl FnOnce(&mut snapshot::SnapshotInput)) -> Result<usize> {
        self.resend_how(song, tl, true, patch)
    }
    fn resend_how(&self, song: &Song, tl: &Project, splice: bool, patch: impl FnOnce(&mut snapshot::SnapshotInput)) -> Result<usize> {
        let seed = self.last.lock().unwrap().as_ref().map_or(1, |i| i.note_seed); // the roll of this play stays across edits
        let mut map = map_at(song, self.rate);
        let (old_segs, old_sigs) = self.map.lock().unwrap().engine_map();
        let (segs, sigs) = map.engine_map();
        // A signature change alone moves no frame: the engine takes the new map without a relocate.
        let (moved, changed) = (segs != old_segs, segs != old_segs || sigs != old_sigs);
        let playing = self.client.transport().playing;
        let lp = *self.looped.lock().unwrap();
        let mut spliced = None;
        if splice && moved && playing && !lp.heard() {
            // Past what the output has queued and what this send takes to arrive.
            const AHEAD_S: f64 = 0.05;
            let old = self.map.lock().unwrap().clone();
            let at = old.tick_at(self.heard_frame() + AHEAD_S * self.rate as f64);
            map = old.spliced(&map, at);
            spliced = Some(Song { bpm: map.bpm0, tempo_points: map.points.clone(), tempo: Some(map.clone()), ..song.clone() });
        }
        let song = spliced.as_ref().unwrap_or(song);
        let mut input = snapshot_input(song, tl, self.rate, &self.frames.lock().unwrap(), patch);
        input.note_seed = seed;
        let states = self.states.lock().unwrap().clone();
        let mut chains = self.chains.lock().unwrap();
        self.send_plan(&mut chains, song, &states)?;
        // While playing, a tempo change keeps the playhead on its beat (Logic, Live; main.tsx setTempo's locate):
        // the tick heard now under the old map, at its frame under the new one.
        // The heard frame and its tick under one lock of the old map: `map.lock().tick_at(self.heard_frame())` locked
        // it twice while a loop played (heard_frame folds into the loop through the map), and froze the app (Leo
        // 2026-12-02, "changed bpm and it crushed project").
        let relocate = (moved && playing && spliced.is_none()).then(|| self.heard_tick_now());
        if changed { send_tempo(&self.client, &map); }
        *self.map.lock().unwrap() = map;
        *self.last.lock().unwrap() = Some(input.clone());
        let n = send_linked(&self.client, &chains, input)?;
        if let Some(tick) = relocate {
            let (frame, (bpm, (num, den))) = { let m = self.map.lock().unwrap(); (m.frame_at(tick).round() as i64, host_tempo(&m, tick / project::PPQ)) };
            self.client.play(frame.max(0), bpm, num, den)?;
        }
        let l = *self.looped.lock().unwrap();
        if l.has() { self.send_loop(l)?; } // its frames follow a tempo change
        Ok(n)
    }
    /// Whether plug-ins are in safe mode (off for this project).
    pub fn safe(&self) -> bool { self.chains.lock().unwrap().safe }
    /// Safe mode on (plug-ins off for this project) or off (they load again and the crash count starts over). The
    /// chains and the snapshot go to the app again, with this person's part (`patch`: solo, launches, cue…), as every
    /// other send has it (a plain `resend` dropped the solo until the next edit).
    pub fn set_safe(&self, on: bool, song: &Song, tl: &Project, patch: impl Fn(&mut snapshot::SnapshotInput)) -> Result<()> {
        *self.safe_ask.lock().unwrap() = None;
        {
            let mut c = self.chains.lock().unwrap();
            if c.safe == on { return Ok(()); }
            c.safe = on;
            c.safe_on.clear();
            c.safe_quiet = false;
        }
        if on { crate::safe::loaded(&self.project); } else { crate::safe::reset(&self.project); }
        self.resend_with(song, tl, patch)?;
        Ok(())
    }
    /// In safe mode, the next track whose plug-ins are off and how many are off counting it (Load Next's words).
    pub fn safe_next(&self, song: &Song) -> Option<(String, String, usize)> {
        self.chains.lock().unwrap().safe_next(song).map(|(t, n)| (t.id.clone(), t.name.clone(), n))
    }
    /// Load Next (safe mode): the next track's plug-ins load, the rest stay off. With none left, safe mode ends as
    /// Load Plug-ins does. Returns the track's name.
    pub fn safe_load_next(&self, song: &Song, tl: &Project, patch: impl Fn(&mut snapshot::SnapshotInput)) -> Result<Option<String>> {
        let Some((id, name, _)) = self.safe_next(song) else { return Ok(None) };
        self.safe_load_track(&id, song, tl, patch)?;
        Ok(Some(name))
    }
    /// A track's Load Plug-ins in safe mode: its chain loads, the rest stay off; the last one ends safe mode.
    pub fn safe_load_track(&self, id: &str, song: &Song, tl: &Project, patch: impl Fn(&mut snapshot::SnapshotInput)) -> Result<()> {
        let all_back = {
            let mut c = self.chains.lock().unwrap();
            if !c.safe { return Ok(()); }
            c.safe_on.insert(id.to_string());
            c.safe_next(song).is_none()
        };
        if all_back { return self.set_safe(false, song, tl, patch); }
        self.resend_with(song, tl, patch)?;
        Ok(())
    }
    /// Tracks brought back so far in safe mode (the bar stays while there are any).
    pub fn safe_stepping(&self) -> bool { let c = self.chains.lock().unwrap(); c.safe && !c.safe_quiet && !c.safe_on.is_empty() }
    /// Whether a track's plug-ins are off in safe mode (its header's Load Plug-ins shows).
    pub fn safe_off(&self, id: &str) -> bool { let c = self.chains.lock().unwrap(); c.safe && !c.safe_on.contains(id) }
    /// The bar's Keep Off: plug-ins stay off, the question goes away.
    pub fn keep_safe(&self) { *self.safe_ask.lock().unwrap() = None; self.chains.lock().unwrap().safe_quiet = true; }
    /// Mono (bridge `nativeMono`): the engine folds Main to mono; only this person hears it.
    /// Input Monitoring (main.tsx `syncMonitor`): the armed track's interface pair into Main at its fader (track -1: off).
    pub fn set_sleep(&self, on: bool) { set_sleep_silent(on); let _ = self.client.send(&applink::msg::ClientMsg::Sleep { on }); }
    pub fn set_monitor(&self, track: i64, pair: i64) -> Result<()> { self.client.send(&applink::msg::ClientMsg::NativeMonitor { track, pair })?; Ok(()) }
    /// Click (recs 1, bridge `nativeClick`): the metronome on the output, as this Mac's settings say.
    pub fn set_click(&self, c: &crate::record::ClickPrefs) -> Result<()> {
        self.client.send(&applink::msg::ClientMsg::NativeClick { on: c.on, only_rec: c.only_rec, gain: c.gain(), sound: c.sound })?;
        Ok(())
    }
    /// Low Latency Monitoring (recs 4, bridge `nativeLowLatency`): while a take records with it on, the armed track's
    /// and Main's plug-ins over the limit go off (`tracks` empty: all back on).
    pub fn set_low_latency(&self, c: &crate::record::ClickPrefs, tracks: Vec<String>) -> Result<()> {
        let on = c.low_latency && !tracks.is_empty();
        self.client.send(&applink::msg::ClientMsg::NativeLowLatency { on, max: c.low_frames(self.rate as f64), tracks })?;
        Ok(())
    }
    pub fn set_mono(&self, on: bool) -> Result<()> { self.client.send(&applink::msg::ClientMsg::NativeMono { on })?; Ok(()) }
    /// Bypass All Plug-ins (main.tsx `linkFor`): the snapshot goes out again with no plug-in links, or with them.
    pub fn set_bypass(&self, on: bool) -> Result<()> {
        let mut chains = self.chains.lock().unwrap();
        if chains.bypass == on { return Ok(()); }
        chains.bypass = on;
        if let Some(input) = self.last.lock().unwrap().clone() { send_linked(&self.client, &chains, input)?; }
        Ok(())
    }
    /// Loop Playback (bridge `nativeLoop`): the engine loops `l` while it is on; kept for later snapshots.
    pub fn set_loop(&self, l: crate::looping::Loop) -> Result<()> {
        *self.looped.lock().unwrap() = l;
        self.send_loop(l)
    }
    fn send_loop(&self, l: crate::looping::Loop) -> Result<()> {
        Ok(self.client.set_loop(l.heard(), self.frame_of_beat(l.s), self.frame_of_beat(l.e))?)
    }
    /// A fader (what 0), pan (1) or send (2 + return) of snapshot track `i` (-1 Main) while it's dragged, linear.
    pub fn live(&self, i: i32, what: u32, v: f64) -> Result<()> { self.client.live(i, what, v).map_err(Into::into) }
    pub fn frame_of_beat(&self, beat: f64) -> i64 {
        self.map.lock().unwrap().frame_at(beat.max(0.0) * project::PPQ).round() as i64
    }
    pub fn beat_of_frame(&self, frame: f64) -> f64 {
        self.map.lock().unwrap().tick_at(frame) / project::PPQ
    }
    pub fn transport(&self) -> Transport {
        self.client.transport()
    }
    /// The frame heard now while playing (the playhead): the app's heard frame moved on by the clock since its
    /// last state, inside the loop; stopped, where play starts (web native.ts `position`, main.tsx `heardTick`).
    pub fn heard_frame(&self) -> f64 {
        let (t, l) = (self.client.transport(), *self.looped.lock().unwrap());
        heard_in(&t, std::time::Instant::now(), self.rate as f64, l, &self.map.lock().unwrap())
    }
    /// The tick heard now (`heard_frame` read through the map it was heard with), taking the map's lock once.
    fn heard_tick_now(&self) -> f64 {
        let (t, l) = (self.client.transport(), *self.looped.lock().unwrap());
        let map = self.map.lock().unwrap();
        map.tick_at(heard_in(&t, std::time::Instant::now(), self.rate as f64, l, &map))
    }
    /// Starts playing at `beat`; plug-ins hear the project's tempo and signature there (engine.ts `tempoHere`).
    pub fn play_from(&self, beat: f64) -> Result<()> { self.play_counted(beat, 0) }
    /// Play from `beat` after `count` bars of Countoff (recs 2), counted at the tempo and signature there.
    pub fn play_counted(&self, beat: f64, count: u32) -> Result<()> {
        self.reroll_notes()?;
        let (bpm, (n, d)) = host_tempo(&self.map.lock().unwrap(), beat);
        crate::crash::set_playing(&self.project, true); // a crash from here opens it with plug-ins off (safe.rs)
        Ok(self.client.play_counted(self.frame_of_beat(beat), bpm, n, d, count)?)
    }
    /// Chance and velocity range roll again on each play (Engine.reroll): a new seed goes out with the snapshot, but
    /// only when a note has either (else nothing would sound different).
    fn reroll_notes(&self) -> Result<()> {
        let mut last = self.last.lock().unwrap();
        let Some(input) = last.as_mut() else { return Ok(()) };
        if !input.clips.iter().any(|c| c.notes.iter().any(|n| n.c.is_some() || n.r.is_some())) { return Ok(()); }
        input.note_seed = reroll(input.note_seed);
        let input = input.clone();
        drop(last);
        let chains = self.chains.lock().unwrap();
        send_linked(&self.client, &chains, input)?;
        Ok(())
    }
    pub fn stop(&self) -> Result<()> {
        crate::crash::set_playing(&self.project, false);
        Ok(self.client.stop()?)
    }
    /// Buffer Size in Native (64 to 2048): the app reopens the output; its answer (or a refusal) lands in `audio`.
    pub fn set_buffer(self: &Arc<Self>, frames: u32) {
        crate::audio::save_buffer(frames);
        let me = self.clone();
        self.handle.spawn(async move {
            match me.client.native_buffer(frames).await {
                Ok(out) => { me.audio.lock().unwrap().take(&ServerMsg::NativeOut { out }); }
                Err(e) => {
                    me.errors.lock().unwrap().push(format!("Buffer Size {frames}: {e}"));
                    me.audio.lock().unwrap().note_error(&format!("Buffer Size {frames}: {e}"));
                }
            }
        });
    }
    /// Output Device: an output's UID, "" to follow System Settings; kept for this Mac, the app moves the output.
    pub fn set_device(self: &Arc<Self>, uid: &str, name: &str) {
        crate::audio::save_device(uid, name);
        *self.device_want.lock().unwrap() = uid.to_string();
        let me = self.clone();
        let uid = uid.to_string();
        self.handle.spawn(async move {
            let _turn = me.device_turn.lock().await;
            if *me.device_want.lock().unwrap() != uid { return; } // a newer pick follows
            match me.client.native_device(&uid).await {
                Ok(out) => { me.audio.lock().unwrap().take(&ServerMsg::NativeOut { out }); }
                Err(e) => { me.audio.lock().unwrap().note_error(&format!("Output Device: {e}")); }
            }
        });
    }
    /// Cue Out and its ticks as this Mac keeps them (audio::cue_pair, preview_to_cue, click_to_cue), to the app: it
    /// opens the pair on the output (or says it can't) and its answer lands in `audio`.
    pub fn send_cue(self: &Arc<Self>) {
        let me = self.clone();
        self.handle.spawn(async move {
            let _turn = me.device_turn.lock().await; // after an Output Device move: the pair is the new device's
            match me.client.native_cue(crate::audio::cue_pair(), crate::audio::preview_to_cue(), crate::audio::click_to_cue()).await {
                Ok(out) => { me.audio.lock().unwrap().take(&ServerMsg::NativeOut { out }); }
                Err(e) => { me.audio.lock().unwrap().note_error(&format!("Cue Out: {e}")); }
            }
        });
    }
    /// Try Native again after an error (the Audio menu's Try Again): the output starts, or the why says what's wrong.
    pub fn try_native(self: &Arc<Self>) {
        let me = self.clone();
        self.handle.spawn(async move {
            match me.client.native_on_with(&me.project, Some(crate::audio::saved_buffer()), false, Some(me.rate), crate::audio::saved_device()).await {
                Ok((_, Some(out))) => {
                    me.audio.lock().unwrap().take(&ServerMsg::NativeOut { out });
                    if crate::audio::cue_pair() > 0 { me.send_cue(); }
                }
                Ok(_) => {}
                Err(e) => { me.audio.lock().unwrap().note_error(&e.to_string()); }
            }
        });
    }
    /// The info bar's lines the app's errors and missing files made since the last call.
    pub fn take_notes(&self) -> Vec<String> { self.audio.lock().unwrap().take_notes() }
    /// Plug-ins: look for new ones (the list follows as each format is done).
    /// Main's loudness now: [momentary, short-term, integrated, true peak].
    pub fn loudness(&self) -> [f64; 4] { *self.loud.lock().unwrap() }
    /// Starts integrated loudness and the true peak again (a click on the readout).
    pub fn loud_reset(&self) { let _ = self.client.send(&applink::msg::ClientMsg::NativeLoudReset); }
    /// Panic (recs 28; Pro Tools' All MIDI Notes Off): every instrument lets go of every note, every plug-in's tail
    /// is cut. False when the app isn't connected.
    pub fn panic(&self) -> bool { self.client.send(&applink::msg::ClientMsg::Panic).is_ok() }
    pub fn rescan(&self) { let _ = self.client.send(&applink::msg::ClientMsg::Scan); }
    /// A MIDI controller used (`input`) or given feedback, or not.
    pub fn midi_set(&self, port: &str, input: bool, on: bool) {
        let _ = self.client.send(&applink::msg::ClientMsg::MidiSet { port: port.into(), dir: if input { "in" } else { "out" }.into(), on });
    }
    /// Settings › Plug-ins: a format listed in the picker or not, plug-in windows in front or not.
    pub fn set_format(&self, format: &str, on: bool) {
        let _ = self.client.send(&applink::msg::ClientMsg::SetFormat { format: format.into(), on });
        let _ = self.client.send(&applink::msg::ClientMsg::Plugins);
    }
    pub fn set_in_front(&self, on: bool) { let _ = self.client.send(&applink::msg::ClientMsg::SetInFront { on }); }
    /// The app's version (its `hello`).
    pub fn version(&self) -> String { self.client.hello().version.clone() }
    /// The Hardware Interface outboard gear plays through ("" automatic); the app answers with its state.
    pub fn hw_pick(&self, id: &str) {
        let _ = self.client.send(&applink::msg::ClientMsg::HwPick { id: id.into() });
        let _ = self.client.send(&applink::msg::ClientMsg::HwStatus);
    }
    /// Calibrate plays a click or beep and listens, so it waits while the song plays or a take (audio or MIDI)
    /// records (the web disables it while recording).
    pub fn calibrate_blocked(&self) -> bool {
        self.transport().playing || self.audio.lock().unwrap().recording || self.midi.lock().unwrap().recording()
    }
    /// Calibrate (Audio menu › Recording; web main.tsx calibrateLatency, Bridge `hwCalibrate`, `nativeMicCalibrate`):
    /// a click out of the interface into its input through a cable (when an interface with inputs is open), else a
    /// beep out of the Mac's speakers into its microphone. The app keeps the round trip per interface and buffer
    /// and moves every take back by it (`record_stop`'s start is already corrected); the status shows the number
    /// once the app's `hwStatus` follows. Runs in the background; the outcome lands in the audio status.
    pub fn calibrate(self: &Arc<Self>) {
        if self.calibrate_blocked() { return; }
        if !self.audio.lock().unwrap().calibrate_begin() { return; }
        let interface = self.audio.lock().unwrap().calibrates_interface();
        let me = self.clone();
        self.handle.spawn(async move {
            let r: std::result::Result<(), String> = async {
                if interface {
                    use applink::msg::ClientMsg;
                    let mut rx = me.client.events();
                    me.client.send(&ClientMsg::HwCalibrate { out: 0, inp: 0 }).map_err(|e| e.to_string())?;
                    let (ok, err) = applink::Client::wait_for(&mut rx, "hwCalibrate", Duration::from_secs(20), |m| match m {
                        ServerMsg::HwCalibrated { ok, error, .. } => Some((*ok, error.clone())),
                        _ => None,
                    }).await.map_err(|e| e.to_string())?;
                    if ok { Ok(()) } else { Err(err.unwrap_or_else(|| "no sound came back".into())) }
                } else {
                    match me.client.request_within(Duration::from_secs(15), |req| applink::msg::ClientMsg::NativeMicCalibrate { req }).await.map_err(|e| e.to_string())? {
                        ServerMsg::NativeMicCalibrated { ok: true, .. } => Ok(()),
                        ServerMsg::NativeMicCalibrated { error, .. } => Err(error.unwrap_or_else(|| "the microphone didn't hear the beep".into())),
                        other => Err(format!("Togeda sent something else: {other:?}")),
                    }
                }
            }.await;
            let _ = me.client.send(&applink::msg::ClientMsg::HwStatus);
            me.audio.lock().unwrap().calibrate_end(r);
        });
    }
    /// An export made by the app into the project's Bounced Files (`body` from `export::run_body`); `progress`
    /// hears 0..1. `cancel` set to true stops it ("cancelled").
    pub async fn export(self: Arc<Self>, body: serde_json::Value, progress: impl Fn(f64) + Send + 'static,
        cancel: Arc<std::sync::atomic::AtomicBool>) -> std::result::Result<crate::export::Done, String> {
        // The rate the snapshot in it was built at (the app would otherwise take its engine's rate now, which an
        // Engine Rate change since may have moved).
        let mut body = body;
        if let Some(m) = body.as_object_mut() { m.entry("engineRate").or_insert(self.rate.into()); }
        self.run_job(body, applink::msg::ClientMsg::ExportRun, progress, cancel).await
    }
    /// Render with Plug-in made by the app (`processRun`): answered like an export, the file in Audio Files.
    pub async fn process(self: Arc<Self>, body: serde_json::Value, progress: impl Fn(f64) + Send + 'static,
        cancel: Arc<std::sync::atomic::AtomicBool>) -> std::result::Result<crate::export::Done, String> {
        self.run_job(body, applink::msg::ClientMsg::ProcessRun, progress, cancel).await
    }
    /// The picture read in the app (`pictureRead`, Bridge.cpp): Share Copy's 720p copy is `read: "copy"`, answered
    /// like an export with the file's path.
    pub async fn picture_read(self: Arc<Self>, body: serde_json::Value, progress: impl Fn(f64) + Send + 'static,
        cancel: Arc<std::sync::atomic::AtomicBool>) -> std::result::Result<crate::export::Done, String> {
        self.run_job(body, applink::msg::ClientMsg::PictureRead, progress, cancel).await
    }
    async fn run_job(self: Arc<Self>, body: serde_json::Value, make: fn(serde_json::Map<String, serde_json::Value>) -> applink::msg::ClientMsg, progress: impl Fn(f64) + Send + 'static,
        cancel: Arc<std::sync::atomic::AtomicBool>) -> std::result::Result<crate::export::Done, String> {
        let me = self.clone();
        self.handle.clone().spawn(async move {
            use applink::msg::ClientMsg;
            let serde_json::Value::Object(map) = body else { return Err("bad export".to_string()) };
            // Listen first: a short export can end before the answer to the request is read.
            let mut rx = me.client.events();
            let first = me.client.request(move |req| { let mut m = map; m.insert("req".into(), req.into()); make(m) }).await
                .map_err(|e| crate::export::refusal(&e))?;
            let raw = match first { ServerMsg::Unknown(v) => v, other => return Err(format!("Togeda sent something else: {other:?}")) };
            if raw.get("t").and_then(|t| t.as_str()) == Some("exportDone") { return crate::export::read_done(&raw); }
            let job = raw.get("job").and_then(|j| j.as_i64()).ok_or("Togeda didn't start the export.")?;
            let mut asked = false;
            loop {
                if !asked && cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    asked = true;
                    let _ = me.client.send(&ClientMsg::ExportCancel { job });
                }
                let msg = match tokio::time::timeout(Duration::from_millis(200), rx.recv()).await {
                    Err(_) => continue,
                    Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
                    Ok(Err(_)) | Ok(Ok(ServerMsg::Closed)) => return Err("Togeda closed the connection.".into()),
                    Ok(Ok(m)) => m,
                };
                let ServerMsg::Unknown(v) = msg else { continue };
                if v.get("job").and_then(|j| j.as_i64()) != Some(job) { continue; }
                match v.get("t").and_then(|t| t.as_str()) {
                    Some("exportProgress") => progress(v.get("p").and_then(|p| p.as_f64()).unwrap_or(0.0)),
                    Some("exportDone") => return crate::export::read_done(&v),
                    _ => {}
                }
            }
        }).await.map_err(|e| format!("The export stopped: {e}"))?
    }
    /// The app can make To Share (Export Video): it has an encoder for it (the Mac's AVFoundation, ffmpeg on Linux).
    pub fn can_share_video(&self) -> bool { self.can("exportVideo") }
    /// The app does `what` (its hello's `can`: "exportCutList", "songDownload"...).
    pub fn can(&self, what: &str) -> bool { self.client.hello().can.iter().any(|c| c == what) }
    /// The picture file `name` in the project folder's Picture, offered by the app as a token To Share reads
    /// (`songPicture`); None when it isn't there.
    pub async fn song_picture(self: Arc<Self>, name: &str) -> std::result::Result<Option<String>, String> {
        let (project, name) = (self.project.clone(), name.to_string());
        let me = self.clone();
        self.handle.clone().spawn(async move {
            match me.client.request(move |req| applink::msg::ClientMsg::SongPicture { req, project, name }).await.map_err(|e| format!("Togeda couldn't find the picture: {e}."))? {
                ServerMsg::Unknown(v) => Ok(v.get("token").and_then(|t| t.as_str()).map(str::to_string)),
                other => Err(format!("Togeda sent something else: {other:?}")),
            }
        }).await.map_err(|e| format!("The picture lookup stopped: {e}"))?
    }
    /// Video from Link…: the app downloads the https file `url` into the project folder's Picture as `name` (a name
    /// not there yet); Ok once the whole file is there, however long that takes.
    pub async fn song_download(self: Arc<Self>, url: &str, name: &str) -> std::result::Result<(), String> {
        let (project, url, name) = (self.project.clone(), url.to_string(), name.to_string());
        let me = self.clone();
        self.handle.clone().spawn(async move {
            let within = Duration::from_secs(6 * 3600);
            match me.client.request_within(within, move |req| applink::msg::ClientMsg::SongDownload { req, project, url, name }).await {
                Ok(ServerMsg::Unknown(v)) => match v.get("error").and_then(|e| e.as_str()) {
                    Some(e) => Err(e.to_string()),
                    None => Ok(()),
                },
                Ok(other) => Err(format!("Togeda sent something else: {other:?}")),
                Err(e) => Err(e.to_string()),
            }
        }).await.map_err(|e| format!("the download stopped: {e}"))?
    }
    /// Writes a text file into the export's folder in Bounced Files (Session info.txt, beside stems).
    pub async fn export_note(self: Arc<Self>, folder: &str, name: &str, text: &str) -> std::result::Result<(), String> {
        let (project, folder, name, text) = (self.project.clone(), folder.to_string(), name.to_string(), text.to_string());
        let me = self.clone();
        self.handle.clone().spawn(async move {
            let mut map = serde_json::Map::new();
            for (k, v) in [("project", project), ("folder", folder), ("name", name), ("text", text)] { map.insert(k.into(), v.into()); }
            me.client.request(move |req| { let mut m = map; m.insert("req".into(), req.into()); applink::msg::ClientMsg::ExportNote(m) }).await
                .map(|_| ()).map_err(|e| format!("Session info.txt couldn't be written: {e}."))
        }).await.map_err(|e| format!("Session info.txt couldn't be written: {e}"))?
    }
    /// Show in Finder: the file an export wrote, or its folder.
    pub fn reveal(&self, token: &str, folder: bool) {
        let _ = self.client.send(&applink::msg::ClientMsg::ExportReveal { token: token.into(), folder });
    }
    /// Files an export wrote that weren't kept (Turn Down and Export, 32-bit Float makes them again).
    pub fn discard(&self, tokens: Vec<String>) {
        if !tokens.is_empty() { let _ = self.client.send(&applink::msg::ClientMsg::ExportDiscard { tokens }); }
    }
    /// A copy of what the Audio menu shows.
    pub fn audio(&self) -> crate::audio::AudioStatus { self.audio.lock().unwrap().clone() }
}

/// The frame heard at `now` (the app's heard frame moved on by the clock), folded into the loop when the engine loops
/// it; stopped, where play starts. Takes the map, not its lock: callers hold it already.
fn heard_in(t: &Transport, now: std::time::Instant, rate: f64, l: crate::looping::Loop, map: &project::tempo::TempoMap) -> f64 {
    if !t.playing { return t.pos; }
    let f = t.heard_at(now, rate);
    if !l.heard() { return f; }
    let frame = |beat: f64| map.frame_at(beat.max(0.0) * project::PPQ).round();
    let (s, e) = (frame(l.s), frame(l.e));
    let base = t.heard.unwrap_or(t.pos);
    if e > s && base >= s && base < e && f >= e { s + (f - e) % (e - s) } else { f }
}

#[cfg(test)]
mod heard_tests {
    use applink::client::Transport;
    use project::tempo::TempoMap;
    use std::time::Instant;
    /// Past the loop's end the heard frame comes round to its start; with the loop off it runs on.
    #[test]
    fn the_heard_frame_folds_into_the_loop() {
        let map = TempoMap::new(120.0, &[], 48000.0, (4, 4), &[]);
        let now = Instant::now();
        // A 2-beat loop at 120 BPM is 48,000 frames; heard 60,000 frames in: 12,000 into the second time round.
        let t = Transport { playing: true, pos: 70_000.0, heard: Some(30_000.0), at: Some(now) };
        let on = crate::looping::Loop { on: true, s: 0.0, e: 2.0 };
        let mut later = t;
        later.heard = Some(60_000.0);
        assert_eq!(super::heard_in(&t, now, 48000.0, on, &map), 30_000.0);
        assert_eq!(super::heard_in(&later, now, 48000.0, on, &map), 60_000.0, "heard from outside the loop: runs on");
        let inside = Transport { heard: Some(40_000.0), at: Some(now - std::time::Duration::from_millis(250)), ..t };
        assert_eq!(super::heard_in(&inside, now, 48000.0, on, &map), 4_000.0);
        assert_eq!(super::heard_in(&inside, now, 48000.0, crate::looping::Loop { on: false, ..on }, &map), 52_000.0);
        let stopped = Transport { playing: false, ..t };
        assert_eq!(super::heard_in(&stopped, now, 48000.0, on, &map), 70_000.0);
    }
}

#[cfg(test)]
mod host_tempo_tests {
    use project::tempo::{SigChange, TempoMap, TempoPoint};
    /// Plug-ins hear the tempo and signature at the playing bar, not the opening ones.
    #[test]
    fn host_tempo_follows_the_map() {
        let pts = [TempoPoint { id: "t".into(), tick: project::PPQ * 8.0, bpm: 140.0, ramp: false }];
        let sigs = [SigChange { id: "s".into(), bar: 4.0, n: 7, d: 8 }];
        let m = TempoMap::new(120.0, &pts, 48000.0, (4, 4), &sigs);
        assert_eq!(super::host_tempo(&m, 0.0), (120.0, (4, 4)));
        assert_eq!(super::host_tempo(&m, 20.0), (140.0, (7, 8)));
        let m2 = TempoMap::new(100.0, &[], 48000.0, (4, 4), &[]);
        assert_eq!(super::host_tempo(&m2, 20.0).0, 100.0);
    }
}

#[cfg(test)]
mod sound_dir_tests {
    /// An alternative reads its Main's Audio Files (a kit Combine into Kit made there was "not on this computer").
    #[test]
    fn an_alternative_reads_its_mains_sounds() {
        let d = tempfile::tempdir().unwrap();
        let main = d.path().join("Spot");
        let alt = main.join("Alternatives").join("Jungle");
        std::fs::create_dir_all(main.join("Audio Files")).unwrap();
        std::fs::create_dir_all(&alt).unwrap();
        assert_eq!(super::sound_dirs(&alt), vec![main.join("Audio Files")]);
        assert_eq!(super::sound_dirs(&main), vec![main.join("Audio Files")]);
        std::fs::create_dir_all(alt.join("Audio Files")).unwrap();
        assert_eq!(super::sound_dirs(&alt), vec![alt.join("Audio Files"), main.join("Audio Files")]);
    }
}

#[cfg(test)]
mod new_sound_tests {
    use loro::LoroDoc;
    use project::edit::{Editor, Env, NewClip};
    /// A clip an agent placed after the window opened names a file the engine wasn't given: it is found in Audio Files
    /// by its hash, once, and a file nothing plays is left alone.
    #[test]
    fn an_agents_new_file_is_found_in_audio_files() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("Audio Files");
        std::fs::create_dir_all(&dir).unwrap();
        let (old, new, unused) = (b"RIFF old".to_vec(), b"RIFF new click".to_vec(), b"RIFF nothing plays it".to_vec());
        for (n, b) in [("Old.wav", &old), ("UI Click.wav", &new), ("Spare.wav", &unused)] { std::fs::write(dir.join(n), b).unwrap(); }
        let (h_old, h_new) = (project::audio::sha256_hex(&old), project::audio::sha256_hex(&new));
        let doc = LoroDoc::new();
        doc.get_map("meta").insert("bpm", 120).unwrap();
        doc.get_map("meta").insert("rate", 48000).unwrap();
        doc.commit();
        let mut ed = Editor::new(doc, None, "agent:claude", Env::fixed(0.0));
        let t = ed.add_track("UI Sounds", None, None);
        ed.add_clip(NewClip::audio(&t, 0.0, &h_old, 48000.0, "Old"), true);
        ed.add_clip(NewClip::audio(&t, 3840.0, &h_new, 48000.0, "UI Click"), true);
        let song = ed.song();
        let have: std::collections::HashSet<String> = [h_old.clone()].into();
        let mut tried = std::collections::HashSet::new();
        let want = super::new_sounds(&song, |h| have.contains(h), &tried);
        assert_eq!(want, vec![h_new.clone()], "only the file the engine wasn't given");
        assert_eq!(super::find_sounds(d.path(), &want), vec![(h_new.clone(), dir.join("UI Click.wav"))]);
        tried.extend(want);
        assert!(super::new_sounds(&song, |h| have.contains(h), &tried).is_empty(), "looked for once, not after every edit");
    }
}
