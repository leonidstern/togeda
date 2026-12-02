#![allow(dead_code, clippy::unnecessary_sort_by, clippy::manual_map, clippy::manual_is_multiple_of, clippy::manual_memcpy, clippy::unnecessary_unwrap)]
//! `togeda taste …` (togeda.ts `taste`, `tasteCheck`, `tasteDecide`, `learnDecisions`, `tasteRank`, `playQueue`):
//! profiles (add, list, show, remove, check), decisions (decide, learn), what the words learned (words) and rank.
//! Not ported: measuring an
//! edit's bars before and after (`learn`, which needs the edit's places), `rank` of takes on a MIDI clip.
use crate::args::Args;
use crate::json::*;
use crate::ops_midi::{fnum, home};
use crate::ops_taste::*;
use crate::taste::*;
use crate::taste_profile::*;
use crate::util::{basename, iso, js_round, now_ms, resolve, sha1_hex};
use anyhow::{anyhow, bail, Result};
use loro::ToJson;
use serde_json::Value;
use std::path::{Path, PathBuf};

fn say(w: &str) { eprintln!("{w}"); }
fn plural(n: usize) -> &'static str { if n == 1 { "" } else { "s" } }
fn strs(v: &[String]) -> J { arr(v.iter().map(|x| s(x.clone())).collect()) }

pub fn taste(a: &Args, as_json: bool, agent: &str) -> Result<String> {
    let sub = a.pos.first().cloned();
    let pos: Vec<String> = a.pos.iter().skip(1).cloned().collect();
    let out = |v: J, text: String| -> String { if as_json { obj(vec![("ok", J::Bool(true)), ("command", s(format!("taste {}", sub.clone().unwrap_or_else(|| "undefined".into())))), ("result", v)]).compact() } else { text } };
    let sub_s = sub.as_deref().unwrap_or("");
    if sub.is_none() || sub_s == "list" {
        let list = profiles();
        let text = if list.is_empty() { "no taste profiles yet: togeda taste add <name> <files, folders or links>".to_string() }
            else { list.iter().map(|p| format!("{}  {} song{}  (made {})", p.0, p.1, plural(p.1), p.2.chars().take(10).collect::<String>())).collect::<Vec<_>>().join("\n") };
        return Ok(out(arr(list.iter().map(|p| obj(vec![("name", s(p.0.clone())), ("songs", n(p.1 as f64)), ("made", s(p.2.clone()))])).collect()), text));
    }
    match sub_s {
        "add" => add(a, &pos, as_json, &out),
        "show" => {
            let name = pos.first().cloned().unwrap_or_default();
            let Some(p) = load_profile(&name)? else { bail!("no taste profile \"{name}\" (taste list)") };
            Ok(if as_json { obj(vec![("ok", J::Bool(true)), ("command", s("taste show")), ("result", p.to_j())]).compact() } else { show_profile(&p) })
        }
        "remove" => {
            let Some(name) = pos.first().cloned() else { bail!("no taste profile \"undefined\"") };
            let which = &pos[1..];
            if which.is_empty() {
                if !remove_profile(&name) { bail!("no taste profile \"{name}\""); }
                return Ok(out(obj(vec![("removed", s(name.clone()))]), format!("{name} removed")));
            }
            let Some(mut p) = load_profile(&name)? else { bail!("no taste profile \"{name}\"") };
            let before = p.songs.len();
            let rs: Vec<String> = which.iter().map(|w| resolve(w).to_string_lossy().to_string()).collect();
            p.songs.retain(|sg| !which.iter().zip(&rs).any(|(w, r)| sg.file == *r || sg.file == *w || sg.title == *w));
            save_profile(&p)?;
            let gone = before - p.songs.len();
            Ok(out(obj(vec![("profile", s(name.clone())), ("removed", n(gone as f64))]), format!("{gone} removed from {name}, {} left", p.songs.len())))
        }
        "check" => {
            let (Some(target), Some(name)) = (pos.first(), pos.get(1)) else { bail!("taste check <project | file> <profile>") };
            let (v, text) = taste_check(target, name)?;
            Ok(out(v, text))
        }
        "decide" => decide(&pos, as_json),
        "learn" => {
            let got = learn(&pos)?;
            let rows = decisions(false);
            let ws = words_learned(&rows);
            let learned = learned_text(&rows);
            let mut text: Vec<String> = vec![];
            if got > 0 { text.push(format!("{got} new decision{} measured", plural(got))); }
            text.extend(learned.iter().cloned());
            if !ws.is_empty() { text.push("by the words asked:".into()); text.extend(ws.iter().map(|w| format!("  {}", w.line))); }
            Ok(out(obj(vec![("measuredNow", n(got as f64)), ("decisions", n(rows.len() as f64)), ("enough", J::Bool(rows.len() >= ENOUGH)), ("words", strs(&learned)), ("asked", arr(ws.iter().map(WordLearned::to_j).collect()))]), text.join("\n")))
        }
        "words" => {
            let ws = words_learned(&decisions(false));
            let ex = word_examples();
            let mut names: Vec<String> = vec![];
            for e in &ex { if !names.contains(&e.word) { names.push(e.word.clone()); } }
            let count = |w: &str| ex.iter().filter(|e| e.word == w).count();
            let mut text: Vec<String> = vec![if ws.is_empty() { "no asks with words learned yet (taste learn after Keep or Revert on an ask)".into() } else { "by the words asked (Keep and Revert in the window, taste learn):".into() }];
            text.extend(ws.iter().map(|w| format!("  {}", w.line)));
            text.push(if names.is_empty() { "no words shown by example yet (togeda plan --means \"dark=1-8\", then togeda words)".into() } else { format!("words shown by example (togeda words): {}", names.iter().map(|w| format!("{w} ({})", count(w))).collect::<Vec<_>>().join(", ")) });
            Ok(out(obj(vec![("asked", arr(ws.iter().map(WordLearned::to_j).collect())), ("examples", arr(names.iter().map(|w| obj(vec![("word", s(w.clone())), ("examples", n(count(w) as f64))])).collect()))]), text.join("\n")))
        }
        "rank" => rank(a, &pos, as_json),
        _ => { let _ = agent; bail!("taste add <name> <files|folders|links…> | list | show <name> | remove <name> [<song>…] | check <project|file> <name> | decide <project> keep|revert [<edit>] | learn [<project>…] | words | rank <project> <comment id | #clip --a … --b … | other projects…>") }
    }
}

// ---------- add ----------

fn is_link(x: &str) -> bool { let l = x.to_lowercase(); l.starts_with("http://") || l.starts_with("https://") }

/// audioUnder(folders, /\.(wav|wave|aif|aiff|flac|mp3|m4a)$/i, 5000), the folder's files, sorted.
fn audio_in(root: &Path, max: usize) -> Vec<String> {
    fn walk(d: &Path, depth: usize, out: &mut Vec<String>, max: usize) {
        if out.len() >= max || depth > 8 { return; }
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            let l = n.to_lowercase();
            if n.starts_with('.') || [".app", ".photoslibrary", ".musiclibrary", ".logicx", ".band"].iter().any(|x| l.ends_with(x)) || n == "Backups" { continue; }
            let p = d.join(&n);
            if e.file_type().is_ok_and(|t| t.is_dir()) { walk(&p, depth + 1, out, max); }
            else if [".wav", ".wave", ".aif", ".aiff", ".flac", ".mp3", ".m4a"].iter().any(|x| l.ends_with(x)) { out.push(p.to_string_lossy().to_string()); }
            if out.len() >= max { return; }
        }
    }
    let mut out = vec![];
    walk(root, 0, &mut out, max);
    out
}

fn vibe_of_heard(h: &Heard) -> Option<J> { h.vibe.as_ref().map(crate::vibe::vibe_json) }

fn add(a: &Args, pos: &[String], as_json: bool, out: &dyn Fn(J, String) -> String) -> Result<String> {
    let (Some(name), true) = (pos.first(), pos.len() > 1) else { bail!("taste add <name> <files | folders | links…>") };
    let inputs = &pos[1..];
    let mut p = load_profile(name)?.unwrap_or_else(|| Profile::new(name, &iso(now_ms())));
    let (mut files, mut links): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for x in inputs {
        if is_link(x) { links.push(x.clone()); continue; }
        let f = home(x);
        if !f.exists() { bail!("no file or folder {x}"); }
        if f.is_dir() { let mut l = audio_in(&f, 5000); l.sort(); files.extend(l); } else { files.push(f.to_string_lossy().to_string()); }
    }
    let (mut added, mut failed, mut how): (Vec<String>, Vec<String>, Vec<String>) = (vec![], vec![], vec![]);
    // Several files at once (TOGEDA_TASTE_JOBS, default 6), kept in order.
    let jobs = { let v = std::env::var("TOGEDA_TASTE_JOBS").ok().filter(|x| !x.is_empty()).map_or(6.0, |x| crate::util::js_number(&x)); if v.is_nan() { 1usize } else { v.max(1.0) as usize } };
    let measured: std::sync::Mutex<Vec<Option<std::result::Result<SongP, String>>>> = std::sync::Mutex::new((0..files.len()).map(|_| None).collect());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..jobs.min(files.len()) {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some(f) = files.get(i) else { break };
                let r: std::result::Result<SongP, String> = (|| -> Result<std::result::Result<SongP, String>> {
                    let path = PathBuf::from(f);
                    let mu = music_of(&path)?;
                    let h = heard_file(&strip_ext(&basename(&path)), &mu);
                    if mu.ear.bars.len() < 8 { return Ok(Err(format!("{}: under 8 bars, not a song", basename(&path)))); }
                    let bpc = if h.pitched { bars_per_chord(&mu.chords, mu.key.first().map(String::as_str)) } else { None };
                    Ok(Ok(SongP::make(f, &h.name, &measure(&h, bpc), vibe_of_heard(&h), &iso(now_ms()), "file")))
                })().unwrap_or_else(|e| Err(format!("{}: {e}", basename(Path::new(f)))));
                // (counted and said under one lock, so the lines come out in order)
                let mut m = measured.lock().unwrap();
                m[i] = Some(r);
                let d = done.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                say(&format!("taste add: {d} of {} files read", files.len()));
                drop(m);
            });
        }
    });
    let measured = measured.into_inner().unwrap();
    let put = |p: &mut Profile, added: &mut Vec<String>, sg: SongP| { p.songs.retain(|x| x.file != sg.file); added.push(sg.title.clone()); p.songs.push(sg); };
    for r in measured.into_iter().flatten() { match r { Err(m) => failed.push(m), Ok(sg) => put(&mut p, &mut added, sg) } }
    // Links: only ever played, and only when the person asked (--on-request).
    if !links.is_empty() && !a.flags.get("on-request").is_some_and(|v| v.as_deref() != Some("")) {
        bail!("links are played only when the person asks for them: add --on-request once they have ({} link{}; files and folders work without it)", links.len(), plural(links.len()));
    }
    if !links.is_empty() {
        let mut store = load_links();
        let cap = match a.flags.get("limit") { Some(v) if v.as_deref() != Some("") => fnum(a, "limit", "limit")?.unwrap_or(50.0), _ => 50.0 };
        let players = match a.flags.get("players") { Some(v) if v.as_deref() != Some("") => fnum(a, "players", "players")?.unwrap_or(5.0), _ => 5.0 };
        let max = match a.flags.get("max") { Some(v) if v.as_deref() != Some("") => fnum(a, "max", "max")?.unwrap_or(1800.0), _ => 1800.0 };
        let refresh = a.flags.get("refresh").is_some_and(|v| v.as_deref() != Some(""));
        let mut songs: Vec<SongP> = vec![];
        play_queue(&links, &mut store, players, cap, max, refresh, &mut songs, &mut how, &mut failed)?;
        for sg in songs { put(&mut p, &mut added, sg); }
    }
    // (A profile nothing was measured into isn't saved: an empty shape would read as a song.)
    if p.songs.is_empty() {
        let mut lines = vec![format!("{name}: nothing measured, so no profile was saved")];
        lines.extend(failed.iter().map(|f| format!("  not added: {f}")));
        bail!("{}", lines.join("\n"));
    }
    save_profile(&p)?;
    let mut text = vec![format!("{name}: {} added, {} song{} in all ({}/{name}.json; measurements only, no audio)", added.len(), p.songs.len(), plural(p.songs.len()), taste_dir_shown())];
    text.extend(how.iter().map(|h| format!("  {h}")));
    text.extend(failed.iter().map(|f| format!("  not added: {f}")));
    let _ = as_json;
    Ok(out(obj(vec![("profile", s(name.clone())), ("added", strs(&added)), ("links", strs(&how)), ("failed", strs(&failed)), ("songs", n(p.songs.len() as f64))]), text.join("\n")))
}

// ---------- links (links.ts and playQueue) ----------

fn links_file() -> PathBuf { taste_dir().join("links").join("links.json") }
fn load_links() -> J {
    match std::fs::read_to_string(links_file()).ok().and_then(|t| crate::jsonparse::parse_ordered(&t)) { Some(j @ J::Obj(_)) => j, _ => obj(vec![("songs", obj(vec![])), ("sites", obj(vec![]))]) }
}
fn save_links(st: &J) { let _ = std::fs::create_dir_all(taste_dir().join("links")); let _ = std::fs::write(links_file(), st.pretty_n(1)); }
fn today() -> String { iso(now_ms()).chars().take(10).collect() }
fn obj_get<'a>(j: &'a mut J, k: &str) -> &'a mut Vec<(String, J)> {
    let J::Obj(e) = j else { unreachable!() };
    if !e.iter().any(|x| x.0 == k) { e.push((k.to_string(), J::Obj(vec![]))); }
    match &mut e.iter_mut().find(|x| x.0 == k).unwrap().1 { J::Obj(o) => o, other => { *other = J::Obj(vec![]); let J::Obj(o) = other else { unreachable!() }; o } }
}
/// siteGate: a site over today's cap says so (when it continues).
fn site_gate(store: &mut J, site: &str, cap: f64) -> Option<String> {
    let sites = obj_get(store, "sites");
    if !sites.iter().any(|x| x.0 == site) { sites.push((site.to_string(), obj(vec![("day", s(today())), ("count", n(0.0))]))); }
    let J::Obj(e) = &mut sites.iter_mut().find(|x| x.0 == site).unwrap().1 else { return None };
    let day = today();
    if !matches!(e.iter().find(|x| x.0 == "day"), Some((_, J::Str(d))) if *d == day) { set(e, "day", s(day)); set(e, "count", n(0.0)); }
    let count = match e.iter().find(|x| x.0 == "count") { Some((_, J::Num(c))) => *c, _ => 0.0 };
    if count >= cap { return Some(format!("{} tracks from {site} today (the day's cap; --limit changes it): it continues tomorrow", js(cap))); }
    None
}
fn set(e: &mut Vec<(String, J)>, k: &str, v: J) { match e.iter_mut().find(|x| x.0 == k) { Some(x) => x.1 = v, None => e.push((k.to_string(), v)) } }
fn site_count(store: &mut J, site: &str, by: f64) {
    if let Some(J::Obj(e)) = obj_get(store, "sites").iter_mut().find(|x| x.0 == site).map(|x| &mut x.1) {
        let c = match e.iter().find(|x| x.0 == "count") { Some((_, J::Num(c))) => *c, _ => 0.0 };
        set(e, "count", n(c + by));
    }
}
/// The site a track's address is on (www., m. and *.bandcamp.com folded).
fn site_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |x| x.1);
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = auth.rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("").to_lowercase();
    if host.is_empty() { return "other".into(); }
    let host = host.strip_prefix("www.").or_else(|| host.strip_prefix("m.")).unwrap_or(&host).to_string();
    if host.ends_with(".bandcamp.com") { "bandcamp.com".into() } else { host }
}
/// `played:<address without its scheme and query, but a ?v= id kept>`.
fn link_key(url: &str) -> String {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).or_else(|| { let l = url.to_lowercase(); if l.starts_with("https://") { Some(&url[8..]) } else if l.starts_with("http://") { Some(&url[7..]) } else { None } }).unwrap_or(url);
    let (head, q) = match rest.find(['?', '#']) { Some(i) => (&rest[..i], &rest[i..]), None => (rest, "") };
    let mut keep = String::new();
    let b = q.as_bytes();
    for i in 0..b.len() {
        if (b[i] == b'?' || b[i] == b'&') && q[i + 1..].starts_with("v=") {
            let id: String = q[i + 3..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
            if !id.is_empty() { keep = format!("{}v={id}", b[i] as char); break; }
        }
    }
    format!("played:{head}{keep}")
}
fn link_music_file(key: &str) -> PathBuf { taste_dir().join("links").join("music").join(format!("{}.json", &sha1_hex(key.as_bytes())[..20])) }
fn listen_bin() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("TOGEDA_LISTEN_BIN") { return if p.is_empty() { None } else { Some(PathBuf::from(p)) }; }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    [root.join("build-bridge/togeda-listen"), root.join("build/togeda-listen")].into_iter().find(|p| p.exists())
}
fn measures_of(j: Option<&J>) -> Measures {
    match j { Some(J::Obj(o)) => Measures(o.iter().map(|(k, v)| (k.clone(), if let J::Num(x) = v { Some(*x) } else { None })).collect()), _ => Measures::default() }
}
fn jstr(j: Option<&J>) -> String { match j { Some(J::Str(t)) => t.clone(), _ => String::new() } }

/// listTracks' pattern: bandcamp albums, soundcloud sets, playlists, envato music.
fn lists_tracks(u: &str) -> bool {
    u.contains("bandcamp.com/album/") || u.contains("?list=") || u.contains("&list=") || u.contains("youtube.com/playlist")
        || u.split("soundcloud.com/").skip(1).any(|r| { let mut it = r.split('/'); matches!((it.next(), it.next(), it.next()), (Some(a), Some("sets"), Some(_)) if !a.is_empty()) })
        || u.split("elements.envato.com/").skip(1).any(|r| r.split(['\n', '\r', '\u{2028}', '\u{2029}']).next().is_some_and(|l| l.contains("music")))
}

struct Pending { url: String, title: String, site: String, key: String }

// ---------- the player (togeda-listen) ----------

/// Runs a program to its end, killing it after `secs` (execFile's timeout); its stdout so far, else "".
fn run_for(exe: &Path, args: &[&str], secs: u64) -> String {
    use std::io::Read;
    let Ok(mut child) = std::process::Command::new(exe).args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn() else { return String::new() };
    let mut so = child.stdout.take();
    let reader = std::thread::spawn(move || { let mut b = vec![]; if let Some(s) = so.as_mut() { let _ = s.read_to_end(&mut b); } String::from_utf8_lossy(&b).to_string() });
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() { Ok(Some(_)) | Err(_) => break, Ok(None) => {} }
        if start.elapsed().as_secs() >= secs { let _ = child.kill(); let _ = child.wait(); break; }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    reader.join().unwrap_or_default()
}

/// An album's, set's or playlist's own track list, read from its page by a player that plays nothing.
fn list_tracks(url: &str) -> Vec<(String, String)> {
    let one = || vec![(url.to_string(), String::new())];
    if !lists_tracks(url) { return one(); }
    let Some(exe) = listen_bin() else { return one() };
    let r = run_for(&exe, &[url, "--list"], 60);
    let last = r.trim().split('\n').next_back().unwrap_or("{}").to_string();
    let Some(j) = crate::jsonparse::parse_ordered(&last) else { return one() };
    let t: Vec<(String, String)> = match j.get("tracks") {
        Some(J::Arr(a)) => a.iter().map(|x| (match x.get("url") { Some(J::Str(u)) => u.clone(), _ => "undefined".into() }, match x.get("title") { Some(J::Str(u)) => u.clone(), _ => "undefined".into() })).collect(),
        _ => vec![],
    };
    if t.is_empty() { one() } else { t }
}

/// A provisional reading of a track still playing: the growing file's sound (tempo, brightness, busyness).
fn early_reading(file: &Path) -> String {
    let Ok(bin) = crate::hits::render_bin() else { return "too little yet".into() };
    let r = run_for(&bin, &["features", &file.to_string_lossy()], 30);
    let Some(f) = crate::jsonparse::parse_ordered(r.trim()) else { return "too little yet".into() };
    let (Some(J::Num(bpm)), Some(J::Num(ops))) = (f.get("bpm"), f.get("onsetsPerSecond")) else { return "too little yet".into() };
    format!("about {} BPM, {} hits a second", js(js_round(*bpm)), crate::util::to_fixed(*ops, 1))
}

/// A page's title as the song's: Bandcamp's "▶︎ " while playing and " | Album | Artist" after it, YouTube's " - YouTube".
fn clean_title(raw: &str) -> String {
    let t = raw.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}' || matches!(c, '\u{25b6}' | '\u{fe0e}' | '\u{25ba}'));
    let t = t.strip_suffix(" - YouTube").unwrap_or(t);
    if t.contains(['\n', '\r', '\u{2028}', '\u{2029}']) { return t.to_string(); }
    // /^(.+?) \| (.+?) \| (.+)$/ → "$3 - $1"
    let seps: Vec<usize> = t.match_indices(" | ").map(|x| x.0).collect();
    for &p1 in &seps {
        if p1 == 0 { continue; }
        for &p2 in &seps {
            if p2 >= p1 + 3 + 1 && p2 + 3 < t.len() { return format!("{} - {}", &t[p2 + 3..], &t[..p1]); }
        }
    }
    t.to_string()
}

const STOPPED: &str = "stopped";
static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
extern "C" fn on_sigint(_: libc::c_int) { STOP.store(true, std::sync::atomic::Ordering::SeqCst); }

struct Played { title: String, music: Value, raw: J }

/// One track played by a player (slot of of): the whole track, muted, at 1x; `early` gets the growing file after 30 s of it
/// (a first reading), `live` the process id (to stop it). Err("closed") when the person closed the player.
fn listen_to_link(url: &str, max_seconds: f64, slot: usize, of: usize, early: &dyn Fn(&Path), live: &dyn Fn(u32)) -> std::result::Result<Played, String> {
    use std::io::{BufRead, Read};
    if std::env::var("TOGEDA_LISTEN_OFF").is_ok_and(|v| !v.is_empty()) { return Err("silent playback is off (TOGEDA_LISTEN_OFF)".into()); }
    let Some(exe) = listen_bin() else { return Err("listening to links needs togeda-listen (Mac): cmake --build build-bridge --target togeda-listen".into()) };
    let dir = std::env::temp_dir().join(format!("togeda-listen-{}-{}", std::process::id(), crate::util::uuid()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join("heard.wav");
    let res = (|| -> std::result::Result<Played, String> {
        let (code, so) = match std::process::Command::new(&exe).args([url, "--out", &out.to_string_lossy(), "--max", &js(max_seconds), "--slot", &slot.to_string(), "--of", &of.to_string()])
            .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn() {
            Err(e) => (1, serde_json::json!({ "error": format!("the player didn't start (spawn {} {})", exe.display(), if e.kind() == std::io::ErrorKind::NotFound { "ENOENT".to_string() } else { e.to_string() }) }).to_string()),
            Ok(mut child) => {
                live(child.id());
                let mut stdout = child.stdout.take().unwrap();
                let stderr = child.stderr.take().unwrap();
                let (out2, verbose) = (out.clone(), std::env::var("TOGEDA_LISTEN_VERBOSE").is_ok_and(|v| !v.is_empty()));
                let (tx, rx) = std::sync::mpsc::channel::<String>();
                let rd = std::thread::spawn(move || { for l in std::io::BufReader::new(stderr).split(b'\n').map_while(|l| l.ok()) { let l = String::from_utf8_lossy(&l).to_string(); if !l.is_empty() { let _ = tx.send(l); } } });
                let so_t = std::thread::spawn(move || { let mut b = vec![]; let _ = stdout.read_to_end(&mut b); String::from_utf8_lossy(&b).to_string() });
                let status = loop {
                    while let Ok(l) = rx.try_recv() { if l.contains("togeda-listen: early") { early(&out2); } else if verbose { eprintln!("{l}"); } }
                    match child.try_wait() { Ok(Some(st)) => break st.code().unwrap_or(1), Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)), Err(_) => break 1 }
                };
                let _ = rd.join();
                while let Ok(l) = rx.try_recv() { if l.contains("togeda-listen: early") { early(&out2); } else if verbose { eprintln!("{l}"); } }
                (status, so_t.join().unwrap_or_default())
            }
        };
        let j = crate::jsonparse::parse_ordered(so.trim().split('\n').next_back().unwrap_or("{}")).unwrap_or_else(|| obj(vec![]));
        let jerr = match j.get("error") { Some(J::Str(e)) if !e.is_empty() => Some(e.clone()), _ => None };
        if jerr.as_deref() == Some("closed") { return Err("closed".into()); }
        if code == 4 || code == 143 { return Err(STOPPED.into()); }
        if code != 0 || jerr.is_some() || !out.exists() { return Err(format!("{url}: {}", jerr.unwrap_or_else(|| "nothing heard".into()))); }
        let bin = crate::hits::render_bin().map_err(|e| e.to_string())?;
        let o = std::process::Command::new(&bin).args(["music", &out.to_string_lossy()]).output().map_err(|e| format!("spawnSync {} ENOENT: {e}", bin.display()))?;
        if !o.status.success() { { let err = String::from_utf8_lossy(&o.stderr); return Err(format!("Command failed: {} music {}{}", bin.display(), out.display(), if err.trim().is_empty() { String::new() } else { format!("\n{}", err.trim_end()) })); } }
        let text = String::from_utf8_lossy(&o.stdout).to_string();
        let raw = crate::jsonparse::parse_ordered(&text).ok_or_else(|| "Unexpected end of JSON input".to_string())?;
        let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        // Nothing captured is never a ✓ (Leo 2026-11-29, Envato previews read as empty songs): too short or silent.
        let mut loudest = -200.0f64;
        for sec in v.get("sections").and_then(Value::as_array).into_iter().flatten() {
            loudest = match sec.get("levelDb") { Some(Value::Number(n)) => loudest.max(n.as_f64().unwrap_or(f64::NAN)), Some(Value::Null) => loudest.max(0.0), _ => f64::NAN };
            if loudest.is_nan() { break; }
        }
        let seconds = v.get("seconds").and_then(Value::as_f64).unwrap_or(0.0);
        if seconds < 15.0 { return Err(format!("no audio captured: only {} s played", js(js_round(seconds)))); }
        if loudest < -60.0 { return Err("no audio captured: it played silence (the page's player never made a sound)".into()); }
        let title = match j.get("title") { Some(J::Str(t)) if !t.is_empty() => t.clone(), _ => url.to_string() };
        Ok(Played { title: clean_title(&title), music: v, raw })
    })();
    let _ = std::fs::remove_dir_all(&dir);
    res
}

struct Q { tracks: Vec<Pending>, store: J, per_site: Vec<(String, i64)>, failed: Vec<String>, how: Vec<String>, put: Vec<SongP>, stopped: bool, running: Vec<u32> }

/// Links played silently, whole tracks, by up to 5 muted players at once (5 per site at most): an album's, set's or
/// playlist's tracks from its page, each track once ever and 50 a day per site; a first reading after 30 s of each,
/// the final one when it has played to its end. Closing a player's window stops the run; what finished is kept.
#[allow(clippy::too_many_arguments)]
fn play_queue(links: &[String], store: &mut J, players: f64, cap: f64, max: f64, refresh: bool, put: &mut Vec<SongP>, how: &mut Vec<String>, failed: &mut Vec<String>) -> Result<()> {
    let mut tracks: Vec<Pending> = vec![];
    for link in links {
        for (turl, ttitle) in list_tracks(link) {
            let site = site_of(&turl);
            let key = link_key(&turl);
            if tracks.iter().any(|x| x.key == key) { continue; }
            let kept = obj_get(store, "songs").iter().find(|x| x.0 == key).map(|(_, j)| j.clone());
            let ear_file = link_music_file(&key);
            // Its numbers kept from when it played (music's ear, no audio): measured again from them, never played again.
            if let (Some(k), false, true) = (&kept, refresh, ear_file.exists()) {
                let text = std::fs::read_to_string(&ear_file)?;
                let mu = Music::from_value(&serde_json::from_str::<Value>(&text).map_err(|e| anyhow!("{e}"))?);
                let title = jstr(k.get("title"));
                let h = heard_file(&title, &mu);
                let bpc = if h.pitched { bars_per_chord(&mu.chords, mu.key.first().map(String::as_str)) } else { None };
                let ms = measure(&h, bpc);
                // store.songs[key] = { ...kept, ...again }: title, url, measures and vibe replaced (no vibe read: none)
                let J::Obj(mut e) = k.clone() else { bail!("links.json: a kept song isn't an object") };
                let vj = vibe_of_heard(&h);
                set(&mut e, "title", s(title.clone())); set(&mut e, "url", s(turl.clone())); set(&mut e, "measures", ms.to_j());
                match &vj { Some(v) => set(&mut e, "vibe", v.clone()), None => e.retain(|x| x.0 != "vibe") }
                set(obj_get(store, "songs"), &key, J::Obj(e));
                put.push(SongP::make(&turl, &title, &ms, vj, &iso(now_ms()), "link"));
                how.push(format!("{title}: measured again from its kept numbers (played {})", jstr(k.get("at")).chars().take(10).collect::<String>()));
                continue;
            }
            if let (Some(k), false) = (&kept, refresh) {
                let title = jstr(k.get("title"));
                put.push(SongP::make(&turl, &title, &measures_of(k.get("measures")), k.get("vibe").cloned().filter(|v| !matches!(v, J::Null)), &iso(now_ms()), "link"));
                how.push(format!("{title}: measured before ({}), not played again", jstr(k.get("at")).chars().take(10).collect::<String>()));
                continue;
            }
            tracks.push(Pending { url: turl.clone(), title: if ttitle.is_empty() { turl.clone() } else { ttitle }, site, key });
        }
    }
    if tracks.is_empty() { return Ok(()); }
    let players = js_round(players).clamp(1.0, 5.0) as usize;
    say(&format!("playing {} track{} silently, whole, {} at a time (muted players at 1x; Ctrl+C stops)", tracks.len(), plural(tracks.len()), players.min(tracks.len())));
    let reason = if std::env::var("TOGEDA_LISTEN_OFF").is_ok_and(|v| !v.is_empty()) { Some("silent playback is off (TOGEDA_LISTEN_OFF)".to_string()) }
        else if listen_bin().is_none() { Some("listening to links needs togeda-listen (Mac): cmake --build build-bridge --target togeda-listen".to_string()) }
        else { None };
    let n_workers = players.min(tracks.len());
    let q = std::sync::Mutex::new(Q { tracks, store: std::mem::replace(store, J::Null), per_site: vec![], failed: std::mem::take(failed), how: std::mem::take(how), put: std::mem::take(put), stopped: false, running: vec![] });
    // one worker's turn: takes tracks until one passes the gate (it then waits on its player)
    let step = |q: &mut Q| -> Option<Pending> {
        loop {
            let pc = |q: &Q, site: &str| q.per_site.iter().find(|x| x.0 == site).map_or(0, |x| x.1);
            let i = { let qq: &Q = q; qq.tracks.iter().position(|t| pc(qq, &t.site) < 5)? };
            let t = q.tracks.remove(i);
            let cap_msg = site_gate(&mut q.store, &t.site, cap);
            if let Some(g) = cap_msg { q.failed.push(format!("{}: {g}", t.title)); continue; }
            site_count(&mut q.store, &t.site, 1.0);
            match q.per_site.iter_mut().find(|x| x.0 == t.site) { Some(x) => x.1 += 1, None => q.per_site.push((t.site.clone(), 1)) }
            return Some(t);
        }
    };
    let bump = |q: &mut Q, site: &str, by: i64| match q.per_site.iter_mut().find(|x| x.0 == site) { Some(x) => x.1 += by, None => q.per_site.push((site.to_string(), by)) };
    if let Some(reason) = reason {
        // No player: each track fails the way listenToLink does. The workers take tracks in turn (each one's failure comes
        // after the others have taken theirs), so the day's cap shows as it does with a few players at once.
        let mut qq = q.lock().unwrap();
        let mut pending: std::collections::VecDeque<Pending> = Default::default();
        for _ in 0..n_workers { if let Some(t) = step(&mut qq) { pending.push_back(t); } }
        while let Some(t) = pending.pop_front() {
            site_count(&mut qq.store, &t.site, -1.0);
            qq.failed.push(format!("{}: {reason}", t.title));
            bump(&mut qq, &t.site, -1);
            save_links(&qq.store);
            if let Some(nt) = step(&mut qq) { pending.push_back(nt); }
        }
        drop(qq);
        let g = q.into_inner().unwrap();
        *store = g.store; *failed = g.failed; *how = g.how; *put = g.put;
        return Ok(());
    }
    STOP.store(false, std::sync::atomic::Ordering::SeqCst);
    let old = unsafe { libc::signal(libc::SIGINT, on_sigint as *const () as libc::sighandler_t) };
    let on_int = |q: &mut Q| { q.stopped = true; for p in &q.running { unsafe { libc::kill(*p as libc::pid_t, libc::SIGTERM); } } };
    let done = std::sync::atomic::AtomicBool::new(false);
    let work = |slot: usize, first: Option<Pending>| {
            if first.is_none() { return; }
            let mut next = first;
            loop {
                let t = match next.take() { Some(t) => t, None => { let mut g = q.lock().unwrap(); if g.stopped { return; } match step(&mut g) { Some(t) => t, None => return } } };
                let pid_cell = std::sync::Mutex::new(None::<u32>);
                let r = listen_to_link(&t.url, max, slot, players,
                    &|f| { say(&format!("{}: sound (early): {}", t.title, early_reading(f))); },
                    &|pid| { *pid_cell.lock().unwrap() = Some(pid); q.lock().unwrap().running.push(pid); });
                let mut g = q.lock().unwrap();
                match r {
                    Ok(h) => {
                        let mu = Music::from_value(&h.music);
                        let res: Result<_> = Ok({
                            let hf = heard_file(&h.title, &mu);
                            let bpc = if hf.pitched { bars_per_chord(&mu.chords, mu.key.first().map(String::as_str)) } else { None };
                            (measure(&hf, bpc), vibe_of_heard(&hf))
                        });
                        match res {
                            Ok((measures, vj)) => {
                                let at = iso(now_ms());
                                let mut row = vec![("title", s(h.title.clone())), ("url", s(t.url.clone())), ("measures", measures.to_j())];
                                if let Some(v) = &vj { row.push(("vibe", v.clone())); }
                                row.extend([("at", s(at)), ("via", s("played"))]);
                                set(obj_get(&mut g.store, "songs"), &t.key, obj(row));
                                // Music's numbers (beats, chords, the ear: no audio) kept, so a new measure needs no second play.
                                let f = link_music_file(&t.key);
                                if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
                                let _ = std::fs::write(&f, h.raw.compact());
                                save_links(&g.store);
                                g.put.push(SongP::make(&t.url, &h.title, &measures, vj, &iso(now_ms()), "link"));
                                g.how.push(format!("{}: played silently, whole", h.title));
                                say(&format!("{}: sound ✓ form ✓", h.title));
                            }
                            Err(e) => { site_count(&mut g.store, &t.site, -1.0); g.failed.push(format!("{}: {e}", t.title)); }
                        }
                    }
                    Err(m) => {
                        site_count(&mut g.store, &t.site, -1.0);
                        if m == "closed" { if !g.stopped { say("a player was closed: stopping; finished tracks are kept"); } on_int(&mut g); }
                        else if m != STOPPED { g.failed.push(format!("{}: {m}", t.title)); }
                    }
                }
                if let Some(pid) = *pid_cell.lock().unwrap() { g.running.retain(|x| *x != pid); }
                bump(&mut g, &t.site, -1);
                save_links(&g.store);
            }
        };
    std::thread::scope(|sc| {
        // the Ctrl+C watcher: the signal handler only raises a flag
        sc.spawn(|| { while !done.load(std::sync::atomic::Ordering::SeqCst) { if STOP.swap(false, std::sync::atomic::Ordering::SeqCst) { on_int(&mut q.lock().unwrap()); } std::thread::sleep(std::time::Duration::from_millis(50)); } });
        let mut handles = vec![];
        {
            // the first track of each worker is taken in turn, before any player finishes
            let mut firsts = vec![];
            { let mut g = q.lock().unwrap(); for _ in 0..n_workers { firsts.push(step(&mut g)); } }
            for (slot, first) in firsts.into_iter().enumerate() { let w = &work; handles.push(sc.spawn(move || w(slot, first))); }
        }
        for h in handles { let _ = h.join(); }
        done.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    unsafe { libc::signal(libc::SIGINT, old); }
    let mut g = q.into_inner().unwrap();
    if g.stopped && !g.tracks.is_empty() { let k = g.tracks.len(); g.failed.push(format!("{k} track{} not played (stopped)", plural(k))); }
    *store = g.store; *failed = g.failed; *how = g.how; *put = g.put;
    Ok(())
}

// ---------- check ----------

/// A profile's vibe words: the ones at least half its songs have (or the one song's), most shared first.
pub fn profile_words(p: &Profile) -> Option<J> {
    let vs: Vec<&J> = p.songs.iter().filter_map(|x| x.vibe.as_ref().and_then(|v| v.get("words"))).filter(|w| !matches!(w, J::Null)).collect();
    if vs.is_empty() { return None; }
    let pick = |k: &str| -> J {
        let mut c: Vec<(String, usize)> = vec![];
        for w in &vs { if let Some(J::Arr(l)) = w.get(k) { for x in l { let t = jstr(Some(x)); match c.iter_mut().find(|e| e.0 == t) { Some(e) => e.1 += 1, None => c.push((t, 1)) } } } }
        let mut keep: Vec<(String, usize)> = c.into_iter().filter(|e| e.1 as f64 >= vs.len() as f64 / 2.0).collect();
        keep.sort_by(|a, b| b.1.cmp(&a.1));
        arr(keep.into_iter().map(|e| s(e.0)).collect())
    };
    Some(obj(vec![("mood", pick("mood")), ("timbre", pick("timbre")), ("genre", pick("genre"))]))
}

/// taste check, and compare --taste: the project's measures against a profile.
pub fn taste_check(target: &str, name: &str) -> Result<(J, String)> {
    let Some(p) = load_profile(name)? else { bail!("no taste profile \"{name}\" (taste list; taste add {name} <files>)") };
    if p.songs.is_empty() { bail!("{name} has no songs yet"); }
    let h = hear_any(target, true)?;
    let heard = &h.heard;
    let ms = measure(heard, h.bars_per_chord);
    let tr = transitions(heard);
    let mono = monotony(heard);
    let r = check(&ms, &p, &CheckOpts { project: heard.project.as_deref(), transitions_of: Some(&tr), monotony_of: Some(&mono), drum_track: heard.drum_track.as_deref() });
    let theirs = profile_words(&p);
    let mut j = r.to_j();
    let mine = heard.vibe.as_ref().map(|v| &v.words);
    j.push(("vibe".into(), mine.map_or(J::Null, crate::vibe::words_j)));
    j.push(("theirVibe".into(), theirs.clone().unwrap_or(J::Null)));
    let mut text = vec![format!("{} against {} ({} song{}):", heard.name, p.name, p.songs.len(), plural(p.songs.len()))];
    if let Some(note) = &r.note { text.push(format!("  ({note})")); }
    // The story: yours and theirs in a line, and the gaps between the curves' shapes; the vibe in the browser's words.
    let their_story = p.songs.iter().filter_map(|x| x.vibe.as_ref().and_then(|v| v.get("story"))).find(|x| !matches!(x, J::Null));
    let my_story = heard.vibe.as_ref().and_then(|v| v.story.as_ref());
    let story_lines: Vec<String> = match (my_story, their_story) {
        (Some(ms_), Some(ts)) => {
            let mut l = vec![format!("  story: yours {}", ms_.line), format!("         {}: {}", p.name, jstr(ts.get("line")))];
            if let Some(tv) = crate::vibe::StoryView::from_j(ts) { l.extend(crate::vibe::story_gaps(&crate::vibe::StoryView::of(ms_), &tv).into_iter().map(|g| format!("  story: {g}"))); }
            l
        }
        _ => vec![],
    };
    if let (Some(mw), Some(tw)) = (mine, &theirs) {
        text.extend(story_lines);
        let tw = crate::vibe::words_from_j(tw);
        text.push(format!("  vibe: yours {}; {} {}", crate::vibe::vibe_line(mw), p.name, crate::vibe::vibe_line(&tw)));
        let have: Vec<&String> = mw.mood.iter().chain(&mw.timbre).chain(&mw.genre).collect();
        let miss: Vec<&String> = tw.mood.iter().chain(&tw.timbre).chain(&tw.genre).filter(|w| !have.contains(w)).collect();
        if !miss.is_empty() { text.push(format!("  missing from yours: {}", miss.iter().map(|x| x.as_str()).collect::<Vec<_>>().join(", "))); }
    }
    text.extend(r.outside.iter().map(|l| format!("  {l}")));
    if !r.suggested.is_empty() { text.push(String::new()); text.push("to try (not run):".into()); text.extend(r.suggested.iter().map(|l| format!("  {l}"))); }
    Ok((J::Obj(j), text.join("\n")))
}

// ---------- decide ----------

fn decide(pos: &[String], as_json: bool) -> Result<String> {
    let (path, kind, rf) = (pos.first(), pos.get(1), pos.get(2));
    let (Some(path), Some(kind)) = (path, kind.filter(|k| *k == "keep" || *k == "revert")) else { bail!("taste decide <project> keep|revert [<edit id> | last]") };
    let mut o = crate::project::open(path)?;
    let sg = o.ed.song();
    let done: Vec<String> = sg.agent_decisions.iter().filter_map(|d| d.get("edit").and_then(Value::as_str).map(str::to_string)).collect();
    drop(sg);
    let edits = togeda_project::edit::agent_edits::agent_edits(&o.ed.doc);
    let e = match rf.map(String::as_str) { None | Some("") | Some("last") => edits.iter().find(|x| !done.contains(&x.id)), Some(r) => edits.iter().find(|x| x.id == r) };
    let Some(e) = e.cloned() else { bail!("{}", match rf.map(String::as_str) { Some(r) if !r.is_empty() && r != "last" => format!("no agent edit {r} (togeda history)"), _ => "no agent edit left to decide on".to_string() }) };
    let mut said = String::new();
    if kind == "revert" { let r = o.ed.revert_agent_edit(&e)?; said = format!(" ({} put back{})", r.put, if r.kept > 0 { format!(", {} newer kept", r.kept) } else { String::new() }); }
    let d = obj(vec![("kind", s(kind.clone())), ("edit", s(e.id.clone())), ("by", s(e.by.clone())), ("what", s(e.what.clone())), ("at", n(now_ms()))]);
    o.ed.doc.get_list("agentDecisions").push(crate::plan::j_loro(&d)).map_err(|x| anyhow!("{x}"))?;
    o.ed.commit();
    crate::project::save(&mut o)?;
    Ok(if as_json { obj(vec![("ok", J::Bool(true)), ("command", s("taste decide")), ("result", obj(vec![("kind", s(kind.clone())), ("edit", s(e.id.clone())), ("by", s(e.by.clone())), ("what", s(e.what.clone()))]))]).compact() }
        else { format!("{} {}: {}{said}", if kind == "keep" { "kept" } else { "reverted" }, e.by, e.what) })
}

// ---------- learn ----------

/// `forkOpen`: the project as another document (a fork of the doc), its folder and sounds the same.
fn fork_open(o: &crate::project::Open, doc: loro::LoroDoc) -> crate::project::Open {
    crate::project::Open {
        file: o.file.clone(), dir: o.dir.clone(), own: o.own.clone(), ed: togeda_project::edit::Editor::new(doc, None, "agent", togeda_project::edit::Env::real()),
        project: o.project.clone(), name: o.name.clone(), plugins: o.plugins.clone(), versions: o.versions.clone(), read: o.read, agent: o.agent.clone(), what: o.what.clone(),
        read_only: true, comments_changed: false, parts_changed: false,
    }
}

/// The words each edit was asked with: its thread's comment (the comments doc may be missing).
fn asked_words(o: &crate::project::Open) -> Vec<(String, String)> {
    let Some(doc) = &o.ed.comments else { return vec![] };
    let v = doc.get_map("comments").get_deep_value().to_json_value();
    let Some(m) = v.as_object() else { return vec![] };
    m.iter().filter(|(_, r)| r.is_object() && r.get("deleted").is_none_or(|d| d.is_null() || d == &Value::Bool(false) || d == &Value::from(0))).filter_map(|(id, r)| {
        let body = r.get("body").and_then(Value::as_str).filter(|b| !b.is_empty())?;
        Some((id.clone(), ask_words(body)))
    }).collect()
}

/// taste learn: every decision kept in the projects not measured yet is measured (the edit's bars before and after,
/// bounced dry and heard) and logged. Returns how many were new.
fn learn(paths: &[String]) -> Result<usize> {
    let dirs: Vec<String> = if !paths.is_empty() { paths.to_vec() } else {
        let root = PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Music").join("Togeda");
        let mut v: Vec<String> = std::fs::read_dir(&root).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).map(|p| p.to_string_lossy().to_string()).collect()).unwrap_or_default();
        v.sort();
        v
    };
    let mut seen: Vec<String> = decisions(true).into_iter().map(|d| d.key).collect();
    let mut count = 0;
    for d in &dirs {
        let Ok(o) = crate::project::open(d) else { continue };
        let sg = o.ed.song();
        if sg.agent_decisions.is_empty() { continue; }
        let map = sg.tempo.as_ref().expect("tempo map");
        let bar_of = |t: f64| (map.bar_at(t) + 1e-9).floor() + 1.0;
        let asked = asked_words(&o);
        for k in &sg.agent_decisions {
            let kind = k.get("kind").and_then(Value::as_str).unwrap_or("");
            let edit = k.get("edit").and_then(Value::as_str);
            let id = edit.map(str::to_string).or_else(|| k.get("reply").and_then(Value::as_str).map(str::to_string)).unwrap_or_else(|| "undefined".into());
            let key = format!("{}|{kind}|{id}", o.project);
            if seen.contains(&key) { continue; }
            let r = (|| -> Result<Option<usize>> {
                if kind == "take" { return Ok(None); }
                let edits = togeda_project::edit::agent_edits::agent_edits(&o.ed.doc);
                let Some(e) = edit.and_then(|id| edits.iter().find(|x| x.id == id)) else { return Ok(None) };
                let mut ps = e.pieces.clone();
                ps.sort_by_key(|p| p.counter);
                let (first, last) = (ps.first().ok_or_else(|| anyhow!("Cannot read properties of undefined (reading 'deps')"))?, ps.last().unwrap());
                let b_doc = o.ed.doc.fork_at(&first.deps).map_err(|x| anyhow!("fork: {x}"))?;
                let a_doc = o.ed.doc.fork_at(&loro::Frontiers::from(loro::ID::new(last.peer, last.counter + last.len - 1))).map_err(|x| anyhow!("fork: {x}"))?;
                let (before, after) = (fork_open(&o, b_doc), fork_open(&o, a_doc));
                let places = crate::edit_places::edit_places(&o.ed.doc, &sg, e);
                let za = if places.is_empty() { 1.0 } else { bar_of(places.iter().map(|x| x.s).fold(f64::INFINITY, f64::min)) };
                let zz = if places.is_empty() { 8.0 } else { bar_of(places.iter().map(|x| x.e).fold(f64::NEG_INFINITY, f64::max) - 1.0) };
                say(&format!("taste learn: {}: {kind} {}: {} (bars {}-{})", basename(Path::new(d)), e.by, e.what, js(za), js(zz)));
                let (bs, as_) = (before.ed.song(), after.ed.song());
                let fa = features_at(&after, (za - 1.0).max(1.0), zz + 1.0, notes_changed(&bs, &as_))?;
                let fb = features_at(&before, (za - 1.0).max(1.0), zz + 1.0, 0.0)?;
                let thread = k.get("comment").and_then(Value::as_str).filter(|c| !c.is_empty()).or(e.thread.as_deref());
                let words = asked.iter().find(|w| Some(w.0.as_str()) == thread).map(|w| w.1.clone()).filter(|w| !w.is_empty());
                log_decision(&Decision { key: key.clone(), project: o.project.clone(), kind: kind.to_string(), at: k.get("at").and_then(Value::as_f64).unwrap_or(f64::NAN), by: e.by.clone(), what: e.what.clone(), x: sub_feat(&fa, &fb), y: if kind == "keep" { 1.0 } else { 0.0 }, words })?;
                Ok(Some(1))
            })();
            match r {
                Ok(Some(c)) => count += c,
                Ok(None) => {}
                // (the vibe read is another port: a refusal for it isn't a decision to skip)
                Err(e) if e.to_string().contains("isn't ported") => return Err(e),
                Err(e) => say(&format!("taste learn: {}: {e}", basename(Path::new(d)))),
            }
            seen.push(key);
        }
    }
    Ok(count)
}

// ---------- rank ----------

fn sub_feat(x: &Feat, y: &Feat) -> Feat { let mut o = [0.0; 10]; for k in 0..10 { o[k] = js_round((x[k] - y[k]) * 1000.0) / 1000.0; } o }
fn feat_j(x: &Feat) -> J { J::Obj(FEATURES.iter().enumerate().map(|(i, f)| (f.to_string(), n(x[i]))).collect()) }
/// A state of the project in the learned features over bars a..z (dry bounce, the ear on its bars).
fn features_at(o: &crate::project::Open, a: f64, z: f64, notes: f64) -> Result<Feat> {
    let sg = o.ed.song();
    if crate::render::song_end(&sg) <= 0.0 { return Ok(region_features(&Ear::default(), a, z, -70.0, notes, &[])); }
    let h = hear_project(o, &sg, false, None, false)?;
    Ok(region_features(&h.heard.ear, a, z, h.lufs.unwrap_or(-70.0), notes, &transitions(&h.heard)))
}
/// How many notes differ between two states, over all MIDI clips.
fn notes_changed(x: &togeda_project::types::Song, y: &togeda_project::types::Song) -> f64 {
    let set = |m: &togeda_project::types::Song| -> Vec<String> { m.clips.iter().flat_map(|c| c.notes.iter().flatten().map(|nt| format!("{}:{}:{}:{}:{}", c.id, nt.p, js(nt.t), js(nt.d), nt.v)).collect::<Vec<_>>()).collect() };
    let (a, b) = (set(x), set(y));
    let (sa, sb): (std::collections::HashSet<&String>, std::collections::HashSet<&String>) = (a.iter().collect(), b.iter().collect());
    (sa.iter().filter(|k| !sb.contains(**k)).count() + sb.iter().filter(|k| !sa.contains(**k)).count()) as f64
}

/// JavaScript's Math.max(a, b) / Math.min(a, b): NaN wins.
fn jmax(a: f64, b: f64) -> f64 { if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) } }
fn jmin(a: f64, b: f64) -> f64 { if a.is_nan() || b.is_nan() { f64::NAN } else { a.min(b) } }

/// takesFromNotes + fromTakes: versions of some bars of a MIDI clip, each as the project with that version kept.
/// Returns the bars they cover and (label, project) per version.
fn takes_of(o: &crate::project::Open, clip_ref: &str, a: &Args) -> Result<((f64, f64), Vec<(String, crate::project::Open)>)> {
    let sg = o.ed.song();
    let c = crate::view::find_clip(&sg, clip_ref)?.clone();
    let mut list: Vec<Vec<Value>> = vec![];
    for k in ["a", "b", "c", "d", "e", "f"] { if !a.flags.contains_key(k) { break; } list.push(crate::ops_mix::notes_arg(a, k)?); }
    if c.notes.is_none() { bail!("rank: takes go on a MIDI clip"); }
    if list.len() < 2 { bail!("rank: 2 takes or more (--a, --b …)"); }
    let fpt = (60.0 / 120.0 / togeda_project::PPQ) * sg.rate;
    let o0 = c.span.o / fpt;
    let (n, d) = sg.sig;
    let bar = togeda_project::PPQ * 4.0 * n as f64 / d as f64;
    let jn = |v: &Value, k: &str| -> f64 { v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN) };
    let takes: Vec<(String, Vec<[f64; 4]>)> = list.iter().enumerate().map(|(i, ns)| (((65 + i as u8) as char).to_string(), ns.iter().map(|x| {
        let p = x.get("pitch").and_then(crate::ops_mix::pitch_of).unwrap_or(60) as f64;
        let v = match x.get("velocity") { None | Some(Value::Null) => 100.0, Some(y) => y.as_f64().unwrap_or(f64::NAN) };
        [p, js_round(o0 + jn(x, "at") * togeda_project::PPQ), jmax(1.0, js_round(jn(x, "length") * togeda_project::PPQ)), jmax(1.0, jmin(127.0, js_round(v)))]
    }).collect())).collect();
    let all: Vec<&[f64; 4]> = takes.iter().flat_map(|t| t.1.iter()).collect();
    let lo = all.iter().fold(f64::INFINITY, |m, x| jmin(m, x[1]));
    let hi = all.iter().fold(f64::NEG_INFINITY, |m, x| jmax(m, x[1] + x[2]));
    let (ts, te) = (((lo - o0) / bar).floor() * bar + o0, ((hi - o0) / bar).ceil() * bar + o0);
    let map = sg.tempo.as_ref().expect("tempo map");
    let bar_of = |t: f64| (map.bar_at(t) + 1e-9).floor() + 1.0;
    let region = (bar_of(crate::midi::on_timeline(&sg, &c, ts)), bar_of(crate::midi::on_timeline(&sg, &c, te) - 1.0));
    let mut out = vec![];
    for (i, (label, ns)) in takes.iter().enumerate() {
        let doc = o.ed.doc.fork();
        let mut f = fork_open(o, doc);
        // keepTake: the clip's notes that start in [s, e) give way to the take's.
        let was: Vec<String> = c.notes.iter().flatten().filter(|x| x.t >= ts && x.t < te && !x.lk).map(|x| x.id.clone()).collect();
        let put: Vec<togeda_project::edit::notes2::NoteEdit> = ns.iter().enumerate().filter_map(|(k, x)| togeda_project::read::read_note(&format!("take{i}-{k}"), &serde_json::json!([x[0], x[1], x[2], x[3]])))
            .map(|x| togeda_project::edit::notes2::NoteEdit { id: None, p: x.p as f64, t: x.t, d: x.d, v: x.v as f64, lk: None, c: None, r: None, off: None, op: None }).collect();
        let _ = f.ed.edit_notes_full(&c.id, &put, &was, false, false);
        f.ed.doc.commit();
        out.push((label.clone(), f));
    }
    Ok((region, out))
}

fn rank(a: &Args, pos: &[String], as_json: bool) -> Result<String> {
    let (path, refs) = (pos.first(), pos.get(1..).unwrap_or(&[]));
    let Some(path) = path.filter(|_| !refs.is_empty() || a.flags.contains_key("a")) else { bail!("taste rank <project> <#clip> --a <notes> --b <notes> … | <other .togeda…>") };
    let o = crate::project::open(path)?;
    let rows = decisions(false);
    let sg = o.ed.song();
    let region: (f64, f64);
    let cands: Vec<(String, crate::project::Open)>;
    if let Some(r0) = refs.first().filter(|r| r.starts_with('#')) {
        (region, cands) = takes_of(&o, &r0[1..], a)?;
    } else {
        let end = crate::render::song_end(&sg);
        region = (1.0, bar_lines(&sg, end).len() as f64 - 1.0);
        let mut v = vec![];
        for r in refs { v.push((basename(Path::new(r)), crate::project::open(r)?)); }
        cands = v;
    }
    let now = features_at(&o, (region.0 - 1.0).max(1.0), region.1 + 1.0, 0.0)?;
    struct Scored { label: String, score: Option<f64>, change: String, x: Feat }
    let mut scored: Vec<Scored> = vec![];
    for (label, co) in &cands {
        let csg = co.ed.song();
        let x = sub_feat(&features_at(co, (region.0 - 1.0).max(1.0), region.1 + 1.0, notes_changed(&sg, &csg))?, &now);
        scored.push(Scored { label: label.clone(), score: score(&rows, &x), change: delta_text(&x), x });
    }
    let enough = rows.len() >= ENOUGH;
    if enough { scored.sort_by(|x, y| y.score.unwrap_or(0.0).partial_cmp(&x.score.unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal)); }
    let head = if enough { format!("ranked by {} decisions (taste learn): most likely kept first", rows.len()) }
        else { format!("{} decision{} learned: too few to rank ({ENOUGH} first); in the order given, with what each changes", rows.len(), plural(rows.len())) };
    if as_json {
        return Ok(obj(vec![("ok", J::Bool(true)), ("command", s("taste rank")), ("result", obj(vec![("decisions", n(rows.len() as f64)), ("ranked", J::Bool(enough)),
            ("list", arr(scored.iter().map(|c| obj(vec![("label", s(c.label.clone())), ("score", c.score.map_or(J::Null, n)), ("change", s(c.change.clone())), ("x", feat_j(&c.x))])).collect()))]))]).compact());
    }
    let mut lines = vec![head];
    for (i, c) in scored.iter().enumerate() { lines.push(format!("{}. {}{}  {}", i + 1, c.label, c.score.map_or(String::new(), |sc| format!("  {}{}", if sc > 0.0 { "+" } else { "" }, js(sc))), c.change)); }
    Ok(lines.join("\n"))
}
