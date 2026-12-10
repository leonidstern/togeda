//! Alternatives and look-alikes (web/scripts/headless/alternatives.ts (deleted with the web editor), web/src/arrange/lookAlikes.ts (deleted with the web editor)): a variant of a
//! project lives inside its folder, `<Project>/Alternatives/<Name>/<Name>.togeda` with a `.togeda-alt.json` note and its
//! own Backups, sharing the project's Audio Files, Bounced Files and Picture (the app's layout, SongFolders.h).
use crate::file::{read_parts, write_parts, Parts};
use anyhow::{anyhow, bail, Result};
use std::{collections::HashSet, fs, path::{Path, PathBuf}};

fn base(p: &Path) -> String { p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() }
fn is_dir(p: &Path) -> bool { fs::metadata(p).is_ok_and(|m| m.is_dir()) }
/// `readdirSync`: libuv sorts the names (byte order).
pub fn ls(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir).map(|r| r.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
    v.sort();
    v
}
fn js_space(c: char) -> bool { c.is_whitespace() || c == '\u{feff}' }

#[derive(Clone, Debug)]
pub struct AltNote { pub project: String, pub alt_of: String, pub name: String }

/// A file or folder name, as the app makes them (SongFolders safeName): no / \ : or control characters, trimmed, 100 bytes at most.
pub fn safe_name(name: &str, fallback: &str) -> String {
    let s: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '\0'..='\u{1f}' | '\u{7f}') { ' ' } else { c }).collect();
    let mut s: String = s.trim_matches(|c: char| js_space(c) || c == '.').to_string();
    while s.len() > 100 { s.pop(); }
    let s = s.trim_end_matches(|c: char| js_space(c) || c == '.');
    if s.is_empty() { fallback.to_string() } else { s.to_string() }
}

pub fn note_of(dir: &Path) -> Option<AltNote> {
    let f = dir.join(".togeda-alt.json");
    let m = fs::symlink_metadata(&f).ok()?;
    if m.file_type().is_symlink() || fs::metadata(&f).ok()?.len() > 4096 { return None; }
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&f).ok()?).ok()?;
    let g = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
    Some(AltNote { project: g("project")?, alt_of: g("altOf")?, name: g("name")? })
}
pub fn write_note(dir: &Path, n: &AltNote) -> Result<()> {
    let q = |s: &str| serde_json::to_string(s).unwrap_or_default();
    fs::write(dir.join(".togeda-alt.json"), format!("{{\n  \"project\": {},\n  \"altOf\": {},\n  \"name\": {}\n}}", q(&n.project), q(&n.alt_of), q(&n.name)))?;
    Ok(())
}

/// The project folder an alternative's folder is in, else the folder itself.
pub fn main_dir_of(dir: &Path) -> PathBuf {
    // (an alternative kept in Backups/Alternatives once it became a group opens as a project of its own)
    match dir.parent() { Some(p) if base(p) == "Alternatives" && p.parent().is_some_and(|m| base(m) != "Backups") => p.parent().map(Path::to_path_buf).unwrap_or_else(|| dir.to_path_buf()), _ => dir.to_path_buf() }
}

pub struct Alt { pub name: String, pub dir: PathBuf, pub file: PathBuf, pub note: Option<AltNote>, pub at: f64 }

/// A project's alternatives: name, folder, file and ids, oldest first.
pub fn alternatives_in(main: &Path) -> Vec<Alt> {
    let root = main.join("Alternatives");
    if !root.exists() { return vec![]; }
    let mut out: Vec<Alt> = vec![];
    for n in ls(&root) {
        let dir = root.join(&n);
        if n.starts_with('.') || !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) { continue; }
        let note = note_of(&dir);
        let files: Vec<String> = ls(&dir).into_iter().filter(|f| f.ends_with(".togeda") && !f.starts_with('.')).collect();
        let own = format!("{n}.togeda");
        let file = dir.join(files.iter().find(|f| **f == own).or(files.first()).cloned().unwrap_or(own));
        if !file.exists() { continue; }
        let at = fs::metadata(&file).ok().and_then(|m| m.created().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_nanos() as f64 / 1e6);
        out.push(Alt { name: note.as_ref().map_or(n.clone(), |x| x.name.clone()), dir, file, note, at });
    }
    out.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
    out
}

pub fn main_file_in(dir: &Path) -> Result<PathBuf> {
    // `readdirSync` throws its own error for a folder that isn't there (the Node CLI's message, kept as it is).
    if let Err(e) = fs::read_dir(dir) {
        match e.kind() {
            std::io::ErrorKind::NotFound => bail!("ENOENT: no such file or directory, scandir '{}'", dir.display()),
            _ if !is_dir(dir) && dir.exists() => bail!("ENOTDIR: not a directory, scandir '{}'", dir.display()),
            _ => {}
        }
    }
    let f: Vec<String> = ls(dir).into_iter().filter(|n| n.ends_with(".togeda") && !n.starts_with('.')).collect();
    let own = format!("{}.togeda", base(dir));
    match f.iter().find(|n| **n == own).or(f.first()) { Some(n) => Ok(dir.join(n)), None => bail!("no project in {}", dir.display()) }
}

/// A name no alternative of the project has ("Claude cut 2"), "Main" never.
pub fn free_name(main: &Path, want: &str) -> String {
    let mut taken: HashSet<String> = alternatives_in(main).iter().flat_map(|a| [a.name.to_lowercase(), base(&a.dir).to_lowercase()]).collect();
    taken.insert("main".into());
    let b = safe_name(want, "Alternative");
    let mut name = b.clone();
    let mut n = 2;
    while taken.contains(&name.to_lowercase()) || main.join("Alternatives").join(&name).exists() { name = format!("{b} {n}"); n += 1; }
    name
}

fn project_id_of(file: &Path) -> Option<String> { read_parts(file).ok().and_then(|p| p.project) }
fn no_id(main: &Path) -> anyhow::Error { anyhow!("{} has no project id (an old .togeda): open it in Togeda once, then try again", base(main)) }

/// An alternative as projects made before 2026-12-07 had them (`<Main>/Alternatives/<name>`): the project as it is
/// now with its history and comments, versions empty. Only tests make one now, to check they become groups.
pub fn new_alternative(from_file: &Path, want: &str) -> Result<(String, PathBuf)> {
    let from_dir = from_file.parent().unwrap_or(Path::new("")).to_path_buf();
    let main = main_dir_of(&from_dir);
    let main_id = match note_of(&from_dir) { Some(n) => Some(n.alt_of), None => project_id_of(&main_file_in(&main)?) };
    let Some(main_id) = main_id.filter(|s| !s.is_empty()) else { return Err(no_id(&main)) };
    let parts = read_parts(from_file)?;
    let name = free_name(&main, want);
    let dir = main.join("Alternatives").join(&name);
    fs::create_dir_all(dir.join("Backups"))?;
    let id = crate::util::uuid_v4();
    let doc = loro::LoroDoc::new();
    doc.import(&parts.song).map_err(|e| anyhow!("song.loro: {e}"))?;
    let file = dir.join(format!("{name}.togeda"));
    let song = doc.export(loro::ExportMode::Snapshot).map_err(|e| anyhow!("export: {e}"))?;
    let part = PathBuf::from(format!("{}.part", file.display()));
    write_parts(&part, &Parts { project: Some(id.clone()), name: Some(name.clone()), song, comments: parts.comments, plugins: parts.plugins, versions: parts.versions }, crate::util::now_ms())?;
    fs::rename(&part, &file)?;
    write_note(&dir, &AltNote { project: id, alt_of: main_id, name: name.clone() })?;
    Ok((name, file))
}


pub fn hash_file(p: &Path) -> Result<String> { Ok(crate::audio::sha256_hex(&fs::read(p)?)) }

/// A path no file has: "<name> 2.wav" when "<name>.wav" is there.
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rfind('.') { Some(d) if d > 0 => (&name[..d], &name[d..]), _ => (name, "") };
    let mut p = dir.join(name);
    let mut n = 2;
    while p.exists() { p = dir.join(format!("{stem} {n}{ext}")); n += 1; }
    p
}
/// Into the Trash (the Mac's, else a .Trash beside the projects), never deleted.
pub fn to_trash(path: &Path) -> Result<PathBuf> {
    // A test run never fills this Mac's Trash: its folders go to a .Trash beside them, as on Linux.
    let home = (cfg!(target_os = "macos") && !is_test_binary()).then(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".Trash"));
    trash_in(path, home)
}
/// Into `bin`, or a .Trash beside it when there is none or `bin` is on another disk (a project on an external drive).
fn trash_in(path: &Path, bin: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(bin) = bin {
        fs::create_dir_all(&bin)?;
        match move_into(&bin, path, &free_path) {
            Ok(to) => return Ok(to),
            Err(e) if e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::CrossesDevices) => {}
            Err(e) => return Err(e),
        }
    }
    let bin = path.parent().unwrap_or(Path::new("")).join(".Trash");
    fs::create_dir_all(&bin)?;
    move_into(&bin, path, &free_path)
}
/// Whether this process is a cargo test binary: its file is named `<crate>-<16 hex digits>` (cargo's hash, in
/// `deps/` or the build folder's `out/`); the app, the CLI and the shots tools never are.
pub fn is_test_binary() -> bool {
    let Some(name) = std::env::current_exe().ok().and_then(|e| e.file_name().map(|n| n.to_string_lossy().into_owned())) else { return false };
    name.rsplit_once('-').is_some_and(|(_, h)| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Moves `path` into `bin` under a free name. Another process (a second fold, a parallel test run sharing the Mac's
/// Trash) can take the picked name between the pick and the rename: a folder then fails ENOTEMPTY, so pick again.
fn move_into(bin: &Path, path: &Path, pick: &dyn Fn(&Path, &str) -> PathBuf) -> Result<PathBuf> {
    let mut tries = 0;
    loop {
        let to = pick(bin, &base(path));
        match fs::rename(path, &to) {
            Ok(()) => return Ok(to),
            Err(_) if tries < 50 && to.exists() && path.exists() => tries += 1,
            Err(e) => return Err(e.into()),
        }
    }
}

pub struct FoldStep { pub from: PathBuf, pub name: String, pub project: Option<String>, pub moved: usize, pub same: usize, pub bounced: usize, pub picture: usize, pub alts: usize, pub trash: String }

fn files_in(dir: &Path) -> Vec<String> { if !dir.exists() { return vec![]; } ls(dir).into_iter().filter(|n| !n.starts_with('.') && dir.join(n).is_file()).collect() }
fn visible(dir: &Path) -> Vec<String> { if !dir.exists() { return vec![]; } ls(dir).into_iter().filter(|n| !n.starts_with('.')).collect() }

/// togeda fold <main> <other>… [--dry]: each other project becomes an alternative of the main, as the app's Combine
/// into One Project does (SongFolders::fold): its song file and Backups into Alternatives/<name>/, its sounds into the
/// main's Audio Files (the same sound once), Bounced Files into Bounced Files/<name>/, Picture into Picture, its own
/// alternatives along; what's left of its folder goes to the Trash. `dry` reads and says, moves nothing.
pub fn fold(main_path: &Path, others: &[PathBuf], dry: bool, open: &dyn Fn(&Path) -> bool) -> Result<Vec<FoldStep>> {
    let from = if is_dir(main_path) { main_path.to_path_buf() } else { main_path.parent().unwrap_or(Path::new("")).to_path_buf() };
    let main_file = main_file_in(&main_dir_of(&from))?;
    let main = main_file.parent().unwrap_or(Path::new("")).to_path_buf();
    let main_parts = read_parts(&main_file)?;
    let Some(main_id) = main_parts.project.clone() else { return Err(no_id(&main)) };
    if open(&main) { bail!("Togeda has {} open: close it there (or open another project), then fold", base(&main)); }
    let dirs: Vec<PathBuf> = others.iter().map(|p| { let d = if is_dir(p) { p.clone() } else { p.parent().unwrap_or(Path::new("")).to_path_buf() }; if main_dir_of(&d) == d { d } else { PathBuf::new() } }).collect();
    for (i, d) in dirs.iter().enumerate() {
        if d.as_os_str().is_empty() { bail!("{} is an alternative already: fold takes projects with folders of their own", others[i].display()); }
        if *d == main { bail!("{} is the main project itself", others[i].display()); }
        if open(d) { bail!("Togeda has {} open: open another project there, then fold", base(d)); }
    }
    // Names: what follows the main's name ("labit kinetic v4 plain" → "v4 plain"), else the whole name.
    let main_name = main_parts.name.clone().unwrap_or_else(|| base(&main));
    let mut items = vec![Item { id: main.display().to_string(), name: main_name.clone(), at: 0.0 }];
    items.extend(dirs.iter().enumerate().map(|(i, d)| Item { id: d.display().to_string(), name: base(d), at: (i + 1) as f64 }));
    let fam = look_alikes(&items).into_iter().find(|f| f.main == 0 || f.others.contains(&0)).map(|f| f.family).unwrap_or_default();
    let mut main_hashes: std::collections::HashMap<String, String> = Default::default();
    let audio_dir = main.join("Audio Files");
    for n in files_in(&audio_dir) { main_hashes.insert(hash_file(&audio_dir.join(&n))?, n); }
    let mut steps = vec![];
    let mut planned: HashSet<String> = HashSet::new();
    for d in &dirs {
        let file = main_file_in(d)?;
        let parts = read_parts(&file)?;
        let pname = parts.name.clone();
        let suffix = suffix_name(pname.as_deref().unwrap_or(&base(d)), &main_name, &fam);
        let mut name = free_name(&main, &if !suffix.is_empty() { suffix } else { pname.clone().filter(|x| !x.is_empty()).unwrap_or_else(|| base(d)) });
        let mut n = 2;
        while planned.contains(&name.to_lowercase()) { name = format!("{} {n}", strip_num(&name)); n += 1; }
        planned.insert(name.to_lowercase());
        let mut step = FoldStep { from: d.clone(), name: name.clone(), project: parts.project.clone(), moved: 0, same: 0, bounced: 0, picture: 0, alts: alternatives_in(d).len(), trash: String::new() };
        let audio = d.join("Audio Files");
        let sounds = files_in(&audio);
        let (bounced, picture) = (d.join("Bounced Files"), d.join("Picture"));
        step.bounced = visible(&bounced).len();
        step.picture = visible(&picture).len();
        if dry {
            for n in &sounds { let h = hash_file(&audio.join(n))?; if let std::collections::hash_map::Entry::Vacant(e) = main_hashes.entry(h) { step.moved += 1; e.insert(n.clone()); } else { step.same += 1 } }
            steps.push(step);
            continue;
        }
        let Some(pid) = parts.project.clone() else { bail!("{} has no project id (an old .togeda): open it in Togeda once, then fold", base(d)) };
        let alt = main.join("Alternatives").join(&name);
        fs::create_dir_all(&alt)?;
        fs::rename(&file, alt.join(format!("{name}.togeda")))?;
        if d.join("Backups").exists() { fs::rename(d.join("Backups"), alt.join("Backups"))?; } else { fs::create_dir(alt.join("Backups"))?; }
        // Its backups' plug-in settings were in its own store: they join the Main's, which an alternative's backups read.
        let old_store = alt.join("Backups").join("plugins");
        if old_store.is_dir() {
            let store = main.join("Backups").join("plugins");
            fs::create_dir_all(&store)?;
            for e in fs::read_dir(&old_store)?.flatten() {
                let to = store.join(e.file_name());
                if to.exists() { fs::remove_file(e.path())?; } else { fs::rename(e.path(), &to)?; }
            }
            fs::remove_dir(&old_store)?;
        }
        write_note(&alt, &AltNote { project: pid, alt_of: main_id.clone(), name: name.clone() })?;
        fs::create_dir_all(&audio_dir)?;
        for n in &sounds {
            let p = audio.join(n);
            let h = hash_file(&p)?;
            if main_hashes.contains_key(&h) { step.same += 1; continue; }
            let to = free_path(&audio_dir, n);
            fs::rename(&p, &to)?;
            main_hashes.insert(h, base(&to));
            step.moved += 1;
        }
        if step.bounced > 0 {
            let to = main.join("Bounced Files").join(&name);
            fs::create_dir_all(&to)?;
            for n in visible(&bounced) { fs::rename(bounced.join(&n), free_path(&to, &n))?; }
        }
        if step.picture > 0 {
            fs::create_dir_all(main.join("Picture"))?;
            for n in visible(&picture) { fs::rename(picture.join(&n), free_path(&main.join("Picture"), &n))?; }
        }
        // Its own alternatives: the main's now.
        for a in alternatives_in(d) {
            let an = free_name(&main, &a.name);
            let to = main.join("Alternatives").join(&an);
            fs::rename(&a.dir, &to)?;
            if base(&a.file) != format!("{an}.togeda") { fs::rename(to.join(base(&a.file)), to.join(format!("{an}.togeda")))?; }
            let project = a.note.as_ref().map(|x| x.project.clone()).or_else(|| project_id_of(&to.join(format!("{an}.togeda")))).unwrap_or_else(crate::util::uuid_v4);
            write_note(&to, &AltNote { project, alt_of: main_id.clone(), name: an })?;
        }
        step.trash = to_trash(d)?.display().to_string();
        steps.push(step);
    }
    Ok(steps)
}
/// `name.replace(/ \d+$/, "")`.
fn strip_num(name: &str) -> String {
    let t = name.trim_end_matches(|c: char| c.is_ascii_digit());
    if t.len() < name.len() && t.ends_with(' ') { t[..t.len() - 1].to_string() } else { name.to_string() }
}

/// One line a project folded, for the CLI.
pub fn fold_line(s: &FoldStep, dry: bool) -> String {
    let pl = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    let mut bits = vec![format!("{} {}", pl(s.moved, "sound"), if dry { "to move" } else { "moved" })];
    if s.same > 0 { bits.push(format!("{} already there", s.same)); }
    if s.bounced > 0 { bits.push(pl(s.bounced, "bounce")); }
    if s.picture > 0 { bits.push(pl(s.picture, "picture file")); }
    if s.alts > 0 { bits.push(format!("{} along", pl(s.alts, "alternative"))); }
    format!("{} → group \"{}\" ({}){}", base(&s.from), s.name, bits.join(", "), if dry { "" } else { "; the rest of its folder is in the Trash" })
}

/// togeda new: a name that starts like an existing project's ("labit kinetic v4") is a variant, not a new project.
pub fn look_alike_of(dir: &Path, name: &str) -> Option<String> {
    let parent = dir.parent()?;
    if !parent.exists() { return None; }
    let mut list: Vec<Item> = vec![];
    for n in ls(parent) {
        let p = parent.join(&n);
        if n.starts_with('.') || !fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir()) || p == dir { continue; }
        if !ls(&p).iter().any(|f| f.ends_with(".togeda")) { continue; }
        list.push(Item { id: n.clone(), name: n, at: list.len() as f64 });
    }
    let k = list.len();
    list.push(Item { id: "\0new".into(), name: name.to_string(), at: k as f64 });
    let fam = look_alikes(&list).into_iter().find(|f| f.main == k || f.others.contains(&k))?;
    if fam.main == k { fam.others.first().map(|i| list[*i].name.clone()) } else { Some(list[fam.main].name.clone()) }
}

// ---------- look-alikes (lookAlikes.ts) ----------

pub struct Item { pub id: String, pub name: String, pub at: f64 }
pub struct Family { pub main: usize, pub others: Vec<usize>, pub family: String }

fn u16len(s: &str) -> usize { s.encode_utf16().count() }
fn u16slice(s: &str, a: usize, b: Option<usize>) -> String { let u: Vec<u16> = s.encode_utf16().collect(); let b = b.unwrap_or(u.len()).min(u.len()); String::from_utf16_lossy(&u[a.min(b)..b]) }

/// An alternative's name from a copy's: what follows the Main's name ("07 Heart Coherence (Claude cut)" → "Claude cut"),
/// else what follows the family's shared start, else the whole name.
pub fn suffix_name(name: &str, main: &str, family: &str) -> String {
    let n = name.trim_matches(js_space);
    let after = |start: &str| -> String {
        let m = start.trim_matches(js_space);
        let ml = u16len(m);
        if m.is_empty() || u16len(n) <= ml || u16slice(&n.to_lowercase(), 0, Some(ml)) != m.to_lowercase() { return String::new(); }
        if !u16slice(n, ml, Some(ml + 1)).chars().next().is_some_and(|c| js_space(c) || c == '(') { return String::new(); }
        let mut t = u16slice(n, ml, None).trim_matches(js_space).to_string();
        if let Some(c) = t.chars().next() { if matches!(c, '-' | '–' | '·' | ':') { t = t[c.len_utf8()..].trim_start_matches(js_space).to_string(); } }
        if t.len() >= 2 && t.starts_with('(') && t.ends_with(')') { t = t[1..t.len() - 1].to_string(); }
        t.trim_matches(js_space).to_string()
    };
    let a = after(main);
    if !a.is_empty() { return a; }
    let b = after(family);
    if !b.is_empty() { b } else { n.to_string() }
}

fn key(n: &str) -> String { n.to_lowercase().split(js_space).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ") }
/// `/\s+(v?\d+[a-z]?|[a-z]?\d+|copy|plain|test)$/i`: where the whitespace run before a trailing token starts.
fn tail_token(k: &str) -> Option<usize> {
    let ts = k.char_indices().rev().find(|(_, c)| js_space(*c)).map(|(i, c)| i + c.len_utf8())?;
    let tok = &k[ts..];
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let dl = |s: &str| digits(s) || (s.len() > 1 && s.as_bytes()[s.len() - 1].is_ascii_alphabetic() && digits(&s[..s.len() - 1]));
    let ok = dl(tok) || tok.strip_prefix(['v', 'V']).is_some_and(dl) || (tok.len() > 1 && tok.as_bytes()[0].is_ascii_alphabetic() && digits(&tok[1..]))
        || ["copy", "plain", "test"].iter().any(|w| tok.eq_ignore_ascii_case(w));
    if !ok { return None; }
    Some(k[..ts].trim_end_matches(js_space).len())
}
fn stem(n: &str) -> String {
    let (mut k, mut was) = (key(n), String::new());
    while k != was {
        was = k.clone();
        // `\s*\([^)]*\)$` off
        if k.ends_with(')') {
            let inner = &k[..k.len() - 1];
            let from = inner.rfind(')').map_or(0, |i| i + 1);
            if let Some(p) = inner[from..].find('(') { k = k[..from + p].trim_end_matches(js_space).to_string(); }
        }
        if let Some(p) = tail_token(&k) { k = k[..p].to_string(); }
        k = k.trim_matches(js_space).to_string();
    }
    if k.is_empty() { key(n) } else { k }
}

/// Projects whose names say they are copies of one another ("Windhover v4c", "Windhover v5b", "Windhover test 2"): a
/// project whose name starts with another's whole name is in that one's family; the rest group by the name without its
/// trailing numbers, versions, "(…)", "copy", "plain" or "test". The Main is the one named as the family, else the
/// shortest name, else the newest.
pub fn look_alikes(list: &[Item]) -> Vec<Family> {
    let owner_of = |p: usize| -> Option<usize> {
        let kp = key(&list[p].name);
        let mut c: Vec<usize> = (0..list.len()).filter(|&q| { let kq = key(&list[q].name); q != p && kq != kp && (kp.starts_with(&format!("{kq} ")) || kp.starts_with(&format!("{kq} ("))) }).collect();
        c.sort_by_key(|&q| u16len(&list[q].name));
        c.first().copied()
    };
    fn fam_key(p: usize, list: &[Item], owner_of: &dyn Fn(usize) -> Option<usize>, memo: &mut Vec<Option<String>>) -> String {
        if let Some(k) = &memo[p] { return k.clone(); }
        let k = match owner_of(p) { Some(o) => fam_key(o, list, owner_of, memo), None => stem(&list[p].name) };
        memo[p] = Some(k.clone());
        k
    }
    let mut memo = vec![None; list.len()];
    let mut groups: Vec<(String, Vec<usize>)> = vec![];
    for p in 0..list.len() {
        let k = fam_key(p, list, &owner_of, &mut memo);
        match groups.iter_mut().find(|g| g.0 == k) { Some(g) => g.1.push(p), None => groups.push((k, vec![p])) }
    }
    let mut out: Vec<Family> = vec![];
    for (k, ps) in groups {
        if ps.len() < 2 { continue; }
        let main = ps.iter().copied().find(|&p| key(&list[p].name) == k).unwrap_or_else(|| {
            let mut s = ps.clone();
            s.sort_by(|&a, &b| u16len(&list[a].name).cmp(&u16len(&list[b].name)).then(list[b].at.partial_cmp(&list[a].at).unwrap_or(std::cmp::Ordering::Equal)));
            s[0]
        });
        let family = u16slice(list[ps[0]].name.trim_matches(js_space), 0, Some(u16len(&k)));
        out.push(Family { main, others: ps.iter().copied().filter(|&p| p != main).collect(), family });
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.others.len()));
    out
}

#[cfg(test)]
mod fold_tests {
    #[cfg(not(target_os = "macos"))]
    use super::*;
    #[cfg(not(target_os = "macos"))]
    use crate::file::{write_parts, Parts};

    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn a_file_on_another_disk_than_the_trash_goes_to_a_trash_beside_it() {
        let shm = Path::new("/dev/shm");
        use std::os::unix::fs::MetadataExt;
        let dev = |p: &Path| fs::metadata(p).map(|m| m.dev()).ok();
        // Needs a second file system (tmpfs) beside the temp dir's.
        if dev(shm).is_none() || dev(shm) == dev(&std::env::temp_dir()) { return; }
        let d = std::env::temp_dir().join(format!("togeda-trash-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let f = d.join("x.wav");
        fs::write(&f, b"x").unwrap();
        let bin = shm.join(format!("togeda-bin-{}", std::process::id()));
        if fs::create_dir_all(&bin).is_err() { let _ = fs::remove_dir_all(&d); return; } // read-only
        let to = trash_in(&f, Some(bin.clone())).unwrap();
        assert_eq!(to, d.join(".Trash/x.wav"));
        assert!(!f.exists() && to.is_file());
        let _ = fs::remove_dir_all(&bin);
        fs::remove_dir_all(&d).unwrap();
    }

    /// A folded project's backups read their plug-in settings from the Main's store afterwards.
    #[test]
    #[cfg(not(target_os = "macos"))] // (the Trash is a sibling folder here, ~/.Trash on a Mac)
    fn a_folded_projects_backup_keeps_its_plug_in_settings() {
        let d = std::env::temp_dir().join(format!("togeda-fold-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let one = |dir: &str, id: &str, state: &[u8]| {
            let f = d.join(dir).join(format!("{dir}.togeda"));
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            let plugins: std::collections::BTreeMap<String, Vec<u8>> = [(crate::audio::sha256_hex(state), state.to_vec())].into();
            write_parts(&f, &Parts { song: { let doc = loro::LoroDoc::new(); doc.get_map("meta").insert("name", dir).unwrap(); doc.commit(); doc.export(loro::ExportMode::Snapshot).unwrap() }, project: Some(id.into()), name: Some(dir.into()), plugins: plugins.clone(), ..Default::default() }, 0.0).unwrap();
            (f, plugins)
        };
        let (main, _) = one("Song", "11111111-1111-4111-8111-111111111111", b"main setting");
        let (other, plugins) = one("Song v2", "22222222-2222-4222-8222-222222222222", b"other setting");
        let backup = d.join("Song v2/Backups/Song v2 old.togeda");
        crate::backup::write(&other, &backup).unwrap();
        fold(&main, &[other.parent().unwrap().to_path_buf()], false, &|_| false).unwrap();
        let moved = d.join("Song/Alternatives/v2/Backups/Song v2 old.togeda");
        assert!(moved.exists(), "{:?}", fs::read_dir(d.join("Song/Alternatives")).unwrap().map(|e| e.unwrap().path()).collect::<Vec<_>>());
        assert_eq!(read_parts(&moved).unwrap().plugins, plugins);
        assert!(!d.join("Song/Alternatives/v2/Backups/plugins").exists());
        let _ = fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod trash_tests {
    use super::*;

    #[test]
    fn a_trash_name_taken_between_pick_and_move_is_picked_again() {
        let root = std::env::temp_dir().join(format!("togeda-trash-race-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let bin = root.join(".Trash");
        fs::create_dir_all(&bin).unwrap();
        let p = root.join("Night Drive v2");
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("a.togeda"), b"x").unwrap();
        // Another run takes the free name right after it was picked.
        let first = std::cell::Cell::new(true);
        let racing = |b: &Path, n: &str| {
            let to = free_path(b, n);
            if first.replace(false) { fs::create_dir_all(&to).unwrap(); fs::write(to.join("theirs"), b"y").unwrap(); }
            to
        };
        let to = move_into(&bin, &p, &racing).unwrap();
        assert_eq!(to, bin.join("Night Drive v2 2"));
        assert!(to.join("a.togeda").is_file() && bin.join("Night Drive v2/theirs").is_file() && !p.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_test_run_trashes_beside_the_folder_not_in_the_macs_trash() {
        assert!(is_test_binary());
        let root = std::env::temp_dir().join(format!("togeda-trash-beside-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let p = root.join("Bravo");
        fs::create_dir_all(&p).unwrap();
        assert_eq!(to_trash(&p).unwrap(), root.join(".Trash/Bravo"));
        let _ = fs::remove_dir_all(&root);
    }
}
