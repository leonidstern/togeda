//! `fold`, project links, `new`'s look-alike check and `--icon` (togeda.ts: "folding copies in", `runCommand`'s link
//! loop, `agentIcon`, `setIcon`; the file-level code is `togeda_project::alt`, `::alt_groups` and `::link`).
use crate::args::Args;
use crate::json::*;
use crate::project::{main_file_of, window_has, Open};
use crate::util::*;
use crate::view::Change;
use anyhow::{bail, Result};
use std::path::{Path, PathBuf};
use togeda_project::alt::*;

pub const FOLD_LINE: &str = "togeda fold <main project> <other project>… [--dry]   copies of a project folded in as groups of it, Inactive (sounds moved in once, old folders to the Trash); --dry says what it would do and moves nothing";

pub const FIND_AUDIO_LINE: &str = "togeda find-audio <project> <folder> [--dry]   the project's files missing from Audio Files, found under the folder by their bytes (SHA-256) whatever they're called now, and copied in; --dry lists what is missing and copies nothing";

type Wrap<'a> = &'a dyn Fn(J, Option<&Vec<Change>>) -> String;
/// A flag's truthiness in JavaScript: given with no value or a non-empty one.
fn truthy(a: &Args, k: &str) -> bool { a.flags.get(k).is_some_and(|v| v.as_ref().is_none_or(|s| !s.is_empty())) }

/// A project link (togeda://project/<id>/<name>, or the project's studio address) wherever a project folder goes:
/// the folder the Togeda app keeps for that project here.
pub fn take_links(argv: &mut [String]) -> Result<Vec<(String, String)>> {
    let mut linked: Vec<(String, String)> = vec![];
    for x in argv.iter_mut() {
        let Some(l) = togeda_project::link::parse_agent_link(x) else { continue };
        *x = togeda_project::link::folder_of_link(x)?.display().to_string();
        if let togeda_project::link::Link::Project(id) = l { linked.retain(|(d, _)| *d != *x); linked.push((x.clone(), id)); }
    }
    Ok(linked)
}

/// togeda fold <main project> <other project>… [--dry]
pub fn fold_cmd(rest: &[String], as_json: bool, wrap: Wrap) -> Result<String> {
    let a = Args::parse(rest);
    if a.pos.len() < 2 { bail!("usage: togeda fold <main project> <other project>… [--dry]"); }
    let dry = truthy(&a, "dry") || crate::frames::DRY.load(std::sync::atomic::Ordering::Relaxed);
    // A name that isn't there is not_found, never the project in the current folder.
    for p in &a.pos { if !resolve(p).exists() { return Err(crate::ops_project::CliError("not_found", format!("no project at {p}")).into()); } }
    let others: Vec<PathBuf> = a.pos[1..].iter().map(|p| resolve(p)).collect();
    let steps = fold(&resolve(&a.pos[0]), &others, dry, &|d| window_has(d))?;
    // The copies came in as alternatives; they become Inactive groups of the project at once.
    let grouped = if dry { None } else { togeda_project::alt_groups::to_groups(&main_file_of(&a.pos[0])?, "agent")? };
    if as_json {
        return Ok(wrap(arr(steps.iter().map(|x| obj(vec![("from", s(x.from.display().to_string())), ("name", s(x.name.clone())), ("project", x.project.clone().map_or(J::Null, J::Str)),
            ("audio", obj(vec![("moved", n(x.moved as f64)), ("same", n(x.same as f64))])), ("bounced", n(x.bounced as f64)), ("picture", n(x.picture as f64)), ("alts", n(x.alts as f64)), ("trash", s(x.trash.clone()))])).collect()), None));
    }
    let into = resolve(&a.pos[0]);
    let mut lines = vec![format!("{} into {}:", if dry { "Would fold" } else { "Folded" }, basename(&main_dir_of(&into)))];
    lines.extend(steps.iter().map(|x| format!("  {}", fold_line(x, dry))));
    if let Some(g) = &grouped { lines.push(togeda_project::alt_groups::line(g)); }
    if dry { lines.push("Nothing moved. Run again without --dry to fold.".into()); }
    Ok(lines.join("\n"))
}

// ---------- find-audio ----------

/// togeda find-audio <project> <folder> [--dry] (deeper recs 10, the window's File › Find Missing Audio…).
pub fn find_audio_cmd(rest: &[String], as_json: bool, wrap: Wrap) -> Result<String> {
    use togeda_project::find_audio::{find, found_line, missing};
    let a = Args::parse(rest);
    let dry = truthy(&a, "dry");
    if a.pos.is_empty() || (a.pos.len() < 2 && !dry) { bail!("usage: togeda find-audio <project> <folder> [--dry]"); }
    let o = crate::project::open(&a.pos[0])?;
    let mut dirs = vec![o.own.join("Audio Files")];
    if o.dir != o.own { dirs.push(o.dir.join("Audio Files")); }
    let wants = missing(&o.ed.song(), &dirs);
    let names = |w: &[togeda_project::find_audio::Want]| arr(w.iter().map(|w| obj(vec![("hash", s(w.hash.clone())), ("name", s(w.name.clone()))])).collect());
    if dry || wants.is_empty() {
        if as_json { return Ok(wrap(obj(vec![("missing", names(&wants)), ("copied", arr(vec![]))]), None)); }
        if wants.is_empty() { return Ok("Nothing is missing: every file is in Audio Files.".into()); }
        let mut lines = vec![format!("{} missing from Audio Files:", if wants.len() == 1 { "1 file".to_string() } else { format!("{} files", wants.len()) })];
        lines.extend(wants.iter().map(|w| format!("  {} ({})", if w.name.is_empty() { "(no name)" } else { &w.name }, &w.hash[..12])));
        return Ok(lines.join("\n"));
    }
    let folder = resolve(&a.pos[1]);
    if !folder.is_dir() { return Err(crate::ops_project::CliError("not_found", format!("no folder at {}", a.pos[1])).into()); }
    let stop = std::sync::atomic::AtomicBool::new(false);
    let f = find(&wants, &folder, &o.dir, &stop, &|_, _| {})?;
    if as_json {
        return Ok(wrap(obj(vec![("copied", arr(f.copied.iter().map(|(h, from, to)| obj(vec![("hash", s(h.clone())), ("from", s(from.display().to_string())), ("to", s(to.display().to_string()))])).collect())),
            ("missing", names(&f.left)), ("looked", n(f.looked as f64)), ("hashed", n(f.hashed as f64))]), None));
    }
    let mut lines = vec![found_line(&f, &basename(&folder))];
    lines.extend(f.copied.iter().map(|(_, from, to)| format!("  {} → Audio Files/{}", from.display(), basename(to))));
    Ok(lines.join("\n"))
}

pub const COLLECT_LINE: &str = "togeda collect <project> [--dry]   Live's Collect All and Save: files the project uses from outside its folder (paths in plug-in settings such as an AUSampler's samples, sounds missing from Audio Files found in other projects' folders, a picture found in another project's Picture folder) copied in, the project pointed at the copies, then saved; --dry lists them by where they are and copies nothing";

/// togeda collect <project> [--dry] (#834, the window's File › Collect All and Save; editor_core::collect).
pub fn collect_cmd(rest: &[String], as_json: bool, wrap: Wrap) -> Result<String> {
    use editor_core::collect::{collect, survey};
    let a = Args::parse(rest);
    let Some(p) = a.pos.first() else { bail!("usage: togeda collect <project> [--dry]") };
    let dry = truthy(&a, "dry") || crate::frames::DRY.load(std::sync::atomic::Ordering::Relaxed);
    let mut o = if dry { crate::project::Writing::read(p)? } else { crate::project::Writing::unnamed(p)? };
    if let (false, Some(why)) = (dry, togeda_project::file::read_only(&o.file)) {
        bail!("{} is read-only ({why}): Save As first (File › Save As… in the app), then collect there", o.name);
    }
    let root = crate::library::home_dir().join("Music").join("Togeda");
    let mut sv = survey(&o.ed.song(), &o.plugins, &o.dir, Some(&root));
    // A run asked from a comment reads only from the places its guard lets it.
    if crate::guard::guard_of().is_some() {
        let roots = crate::guard::read_roots();
        sv.items.retain(|i| roots.iter().any(|r| i.from.starts_with(r)));
    }
    let item_j = |i: &editor_core::collect::Item| obj(vec![("source", s(i.source.code().to_string())), ("what", s(i.what.clone())), ("from", s(i.from.display().to_string())), ("bytes", n(i.bytes as f64))]);
    let missing_j = arr(sv.missing.iter().map(|w| obj(vec![("hash", s(w.hash.clone())), ("name", s(w.name.clone()))])).collect());
    let left_j = arr(sv.left.iter().cloned().map(s).collect());
    let mut done = editor_core::collect::Collected::default();
    if !dry {
        crate::project::writable(&o.file, &o.name)?;
        let dir = o.dir.clone();
        let plugins = o.plugins.clone();
        let (d, parts) = collect(&mut o.ed, &plugins, &dir, &sv.items)?;
        if !parts.is_empty() { for (h, b) in parts { o.plugins.entry(h).or_insert(b); } o.parts_changed = true; }
        o.what = "Collect All and Save".into();
        o.save(false)?;
        done = d;
    }
    if as_json {
        return Ok(wrap(obj(vec![("items", arr(sv.items.iter().map(item_j).collect())), ("missing", missing_j), ("left", left_j),
            ("copied", n(done.files as f64)), ("bytes", n(done.bytes as f64)), ("settings", n(done.settings as f64)), ("saved", J::Bool(!dry))]), None));
    }
    let mut lines = vec![];
    if sv.items.is_empty() { lines.push(if dry { "Nothing to collect: everything the project uses is in its folder.".to_string() } else { done.line() }); }
    else {
        lines.push(if dry { format!("{} to collect into {}:", togeda_project::util::plural(sv.items.len(), "file"), basename(&o.dir)) } else { done.line() });
        for (src, k, b) in sv.groups() {
            lines.push(format!("  {} ({}, {}):", src.words(), togeda_project::util::plural(k, "file"), editor_core::save_as::size_words(b)));
            lines.extend(sv.items.iter().filter(|i| i.source == src).map(|i| format!("    {} ← {}", i.what, i.from.display())));
        }
        if dry { lines.push("Nothing copied. Run without --dry to collect and save.".into()); }
    }
    if !sv.missing.is_empty() { lines.push(format!("Not found on this Mac: {} (togeda find-audio <project> <folder>).", sv.missing.iter().map(|w| if w.name.is_empty() { w.hash[..12].to_string() } else { w.name.clone() }).collect::<Vec<_>>().join(", "))); }
    if !sv.left.is_empty() { lines.push(format!("Left as they are (settings that aren't text): {}.", sv.left.join(", "))); }
    Ok(lines.join("\n"))
}

pub const CLEAN_LINE: &str = "togeda clean <project> [--trash] [--bounces]   what the project's folder holds that nothing needs, with sizes (Clean Up Project): old caches, unused audio, plug-in settings nothing uses, and bounces; --trash moves the ticked ones to the Trash and drops the settings (--bounces: the bounces too). Agents: list only, and show the person";

/// togeda clean <project> [--trash] [--bounces] (lean folders recs 7 and 12, the app's File › Clean Up Project…).
pub fn clean_cmd(rest: &[String], as_json: bool, wrap: Wrap) -> Result<String> {
    use togeda_project::clean::{size_words, survey, trash, unused_settings, Kind};
    let a = Args::parse(rest);
    let Some(p) = a.pos.first() else { bail!("usage: togeda clean <project> [--trash] [--bounces]") };
    // (`--dry-run` lists and moves nothing, as everywhere)
    let go = truthy(&a, "trash") && !crate::frames::DRY.load(std::sync::atomic::Ordering::Relaxed);
    let mut o = if go { crate::project::Writing::unnamed(p)? } else { crate::project::Writing::read(p)? };
    // An alternative's folder is <Main>/Alternatives/<name>: Clean Up looks at the Main's whole folder.
    let main = match o.dir.parent() { Some(alts) if alts.file_name().is_some_and(|n| n == "Alternatives") => alts.parent().unwrap_or(&o.dir).to_path_buf(), _ => o.dir.clone() };
    let mut items = survey(&main)?;
    if truthy(&a, "bounces") { for i in items.iter_mut().filter(|i| i.kind == Kind::Bounce) { i.ticked = true; } }
    let mut said = vec![];
    if go {
        crate::project::writable(&o.file, &o.name)?;
        // A run asked from a comment writes only where its guard lets it: every ticked item is checked before anything moves.
        if let Some(g) = crate::guard::guard_of() {
            let linked = crate::guard::linked();
            for i in items.iter().filter(|i| i.ticked && i.kind != Kind::UnusedSettings) {
                if !crate::guard::can_write(&g, &i.path, &linked) { anyhow::bail!("{} is outside what this run may change", i.path.display()); }
            }
        }
        for g in trash(&items)? { said.push(format!("to the Trash: {}", g.strip_prefix(&main).unwrap_or(&g).display())); }
        if items.iter().any(|i| i.kind == Kind::UnusedSettings && i.path == o.file) {
            let parts = togeda_project::read_parts(&o.file)?;
            let drop = unused_settings(&parts)?;
            o.plugins.retain(|h, _| !drop.contains(h));
            o.parts_changed = true;
            o.what = "Clean Up Project".into();
            o.save(false)?;
            said.push(format!("dropped {} plug-in settings nothing used", drop.len()));
        }
        for i in items.iter().filter(|i| i.kind == Kind::UnusedSettings && i.path != o.file) {
            said.push(format!("{}: run clean on that file itself", i.what));
        }
    }
    if as_json {
        return Ok(wrap(obj(vec![("items", arr(items.iter().map(|i| obj(vec![("what", s(i.what.clone())), ("bytes", n(i.bytes as f64)), ("ticked", J::Bool(i.ticked)), ("path", s(i.path.display().to_string()))])).collect())), ("done", arr(said.iter().cloned().map(s).collect()))]), None));
    }
    if items.is_empty() { return Ok("Nothing to clean up: everything in the folder is used.".into()); }
    let total: u64 = items.iter().filter(|i| i.ticked).map(|i| i.bytes).sum();
    let mut lines = vec![format!("{} to clean up ({} ticked):", basename(&main), size_words(total))];
    lines.extend(items.iter().map(|i| format!("  [{}] {} ({})", if i.ticked { "x" } else { " " }, i.what, size_words(i.bytes))));
    if go { lines.extend(said); } else { lines.push("Nothing moved. --trash moves the ticked ones to the Trash.".into()); }
    Ok(lines.join("\n"))
}

// ---------- new ----------

/// `new`'s checks after "already has a project": a name like an existing project's, and a folder the Togeda app keeps
/// one of its projects in.
pub fn new_checks(dir: &Path, a: &Args) -> Result<()> {
    let like = if truthy(a, "force") { None } else { look_alike_of(dir, &basename(dir)) };
    if let Some(like) = like {
        let suffix = suffix_name(&basename(dir), &like, "");
        let alt_name = if suffix.is_empty() { basename(dir) } else { suffix };
        bail!("\"{}\" looks like a variant of \"{like}\": make it a group inside that project (togeda group \"{}\" \"{alt_name}\" <tracks>), or save a version first (togeda version). --force makes a separate project anyway", basename(dir), dir.parent().unwrap_or(Path::new("")).join(&like).display());
    }
    // A folder the Togeda app keeps one of its projects in (its song-folders.json), even if empty now: the app writes there.
    if let Some(Ok(sf)) = std::fs::read_to_string(app_data().join("song-folders.json")).ok().map(|t| serde_json::from_str::<serde_json::Value>(&t)) {
        let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
        if let Some(m) = sf.as_object() {
            for x in m.values() {
                let Some(folder) = x.get("folder").and_then(|f| f.as_str()).filter(|f| !f.is_empty()) else { continue };
                if resolve(&home.join("Music").join("Togeda").join(folder).display().to_string()) == dir {
                    bail!("{} is where the Togeda app keeps its copy of \"{}\": pick another folder", dir.display(), x.get("name").and_then(|f| f.as_str()).unwrap_or(folder));
                }
            }
        }
    }
    Ok(())
}

/// The Togeda app's data folder (TOGEDA_APP_DATA to point elsewhere).
pub(crate) fn app_data() -> PathBuf {
    if let Some(d) = std::env::var("TOGEDA_APP_DATA").ok().filter(|d| !d.is_empty()) { return PathBuf::from(d); }
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    if cfg!(target_os = "windows") { return std::env::var("LOCALAPPDATA").map_or_else(|_| home.join("AppData").join("Local"), PathBuf::from).join("Togeda Bridge"); }
    if cfg!(target_os = "macos") { return home.join("Library").join("Application Support").join("DAW Bridge"); }
    std::env::var("XDG_DATA_HOME").ok().filter(|d| !d.is_empty()).map_or_else(|| home.join(".local").join("share"), PathBuf::from).join("daw-bridge")
}

// ---------- --icon ----------

/// `--icon <file>` or TOGEDA_AGENT_ICON: an agent's icon file as a data: URL for the window's toolbar (SVG, PNG, JPEG or WebP, up to 16 KB).
pub fn take_icon(argv: &mut Vec<String>) -> Result<Option<String>> {
    let file = match argv.iter().position(|x| x == "--icon") {
        Some(i) => { let v = argv.get(i + 1).cloned(); argv.drain(i..(i + 2).min(argv.len())); v }
        None => std::env::var("TOGEDA_AGENT_ICON").ok(),
    };
    let Some(file) = file.filter(|f| !f.is_empty()) else { return Ok(None) };
    let home = std::env::var("HOME").unwrap_or_default();
    let p = resolve(&match file.strip_prefix('~') { Some(r) if r.is_empty() || r.starts_with('/') => format!("{home}{r}"), _ => file.clone() });
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
    let Some(kind) = [(".svg", "image/svg+xml"), (".png", "image/png"), (".jpg", "image/jpeg"), (".jpeg", "image/jpeg"), (".webp", "image/webp")].iter().find(|(e, _)| *e == ext).map(|x| x.1) else { bail!("--icon: an .svg, .png, .jpg or .webp file") };
    let bytes = std::fs::read(&p).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { anyhow::anyhow!("ENOENT: no such file or directory, open '{}'", p.display()) } else { e.into() })?;
    if bytes.len() > 16 * 1024 { bail!("--icon: {} KB; keep it under 16 KB (it travels in the project)", (bytes.len() as f64 / 1024.0).round()); }
    Ok(Some(format!("data:{kind};base64,{}", togeda_project::util::b64_encode(&bytes))))
}

/// Puts the agent's icon in the project when it's new or changed (part of the run's own edits).
pub fn set_icon(o: &mut Open, agent: &str, icon: &Option<String>) {
    let Some(icon) = icon else { return };
    let (meta, key) = (o.ed.doc.get_map("meta"), format!("agentIcon:{agent}"));
    if matches!(meta.get(&key), Some(loro::ValueOrContainer::Value(loro::LoroValue::String(s))) if s.as_str() == icon) { return; }
    let _ = meta.insert(&key, icon.as_str());
    o.ed.doc.commit();
}
