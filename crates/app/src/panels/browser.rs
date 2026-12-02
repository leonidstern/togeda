//! The browser panel left of the arrangement (web arrange/ui/Browser.tsx, Live's browser): search on top, the
//! sections as a list (icon, name, count), a head bar naming what the list shows with that section's buttons, then
//! the list. Sections here: Projects (this Mac's, alternatives folded under their Main), Project Audio (the project's
//! files by folder, Unused filter), Tracks (show or hide each for me), Sections, Plug-ins (the app's scan) and Places
//! (the app's pinned folders). Typing in search shows every section's matches with counts.
//! Recordings (jams from the Session app and takes recorded here) and the five plug-in Collections sit with them.
//! A Project Audio file drags onto the timeline (a track at the drop time, timeline_import.rs); a section drags above
//! or below another in the Sections list to move its time there, Option-drag to copy it (timeline_sections.rs).
//! My Library lists the account's files (`GET /v1/library`, signed in); Places open folder by folder through the app
//! (Bridge.cpp `list`). A click on a file of Project Audio, a Place or My Library previews it to this person only
//! (the preview bar at the foot: Preview on Click, play or stop, what plays); a double-click adds it to the selected
//! track at the playhead, and it drags onto the timeline (timeline_import.rs fetches a Place's or the library's file
//! first). The rows' logic is editor_core::browse.
use super::state::{Doc, Library, ProjectEntry};
use crate::kit::{theme, FieldEvent, GroupRow, ListRow, Push, Seg, TextField};
use gpui::{
    App, Context, Entity, FontWeight, SharedString, Subscription, Window, div, prelude::*, px, uniform_list,
};
use project::Song;
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section { Projects, Project, Tracks, Sections, Recordings, Library, Plugins, Places }

pub const SECTIONS: [Section; 8] =
    [Section::Projects, Section::Project, Section::Tracks, Section::Sections, Section::Recordings, Section::Library, Section::Plugins, Section::Places];

impl Section {
    pub fn name(self) -> &'static str {
        match self {
            Section::Projects => "Projects",
            Section::Project => "Project Audio",
            Section::Tracks => "Tracks",
            Section::Sections => "Sections",
            Section::Recordings => "Recordings",
            Section::Library => "My Library",
            Section::Plugins => "Plug-ins",
            Section::Places => "Places",
        }
    }
    /// Its 1 px line icon (web Browser.tsx SECTION_ICONS).
    fn icon(self) -> crate::kit::icon::Icon {
        use crate::kit::icon::Icon;
        match self {
            Section::Projects => Icon::Projects,
            Section::Project => Icon::Wave,
            Section::Tracks => Icon::ViewArrange,
            Section::Sections => Icon::Section,
            Section::Recordings => Icon::Mic,
            Section::Library => Icon::Library,
            Section::Plugins => Icon::Plug,
            Section::Places => Icon::Folder,
        }
    }
}

/// One line of the list, built from the song and the library (plain data, so it can be tested without a window).
/// What the open kit menu (Linux, tests) is for.
#[derive(Clone)]
enum MenuOn { Project(std::path::PathBuf), Track(String) }

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: String,
    pub group: Option<String>,
    pub title: String,
    pub sub: Option<String>,
    pub right: Option<String>,
    pub color: Option<u32>,
    pub indent: u8,
    pub dim: bool,
    pub what: What,
}

impl Item {
    /// What a click, double-click or drag does with this row, for the info bar (web Browser.tsx row data-info).
    pub fn info(&self) -> String {
        let head = [Some(self.title.clone()), self.sub.clone(), self.right.clone()].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        let tail = match &self.what {
            What::Project(_) => ". Click to open this project.",
            What::Section(_) => ". Click to go there; drag it above or below another section to move it in the project, Option-drag to copy it.",
            What::Folder { .. } | What::Header => ". Click the arrow to open or close it.",
            What::File(_) | What::PlaceFile { .. } | What::LibFile(_) => ". Drag it onto a track, or double-click to add it to the selected track.",
            What::Plugin(_) | What::Preset(_) => ". Drag it onto a track, or double-click to add it to the selected track.",
            What::Track(_) => ". Click to select the track.",
            What::Clips(_) => ". Click to select its clips.",
            What::EmptyTrash => ": deletes every project in the Trash for good.",
            What::Note => "",
        };
        format!("{head}{tail}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Header,
    Project(std::path::PathBuf),
    File(String),
    Track(String),
    Section(f64),
    /// A jam or take: its clips, picked on a click.
    Clips(Vec<String>),
    Plugin(String),
    /// A saved rack or plug-in preset (editor_core::presets), by id.
    Preset(String),
    /// A line that only says something (no rack presets yet).
    Note,
    /// A Place's folder (its top when `path` is empty): a click opens or closes it.
    Folder { place: String, path: String },
    /// An audio file in a Place.
    PlaceFile { place: String, path: String, name: String },
    /// A file of My Library.
    LibFile(editor_core::browse::LibraryFile),
    /// Projects' "Empty Trash…" line.
    EmptyTrash,
}

/// The Plug-ins section (web Browser.tsx pluginItems, rackItems): the saved racks on top (Live's browser keeps racks
/// with their devices), then the plug-ins by maker, each with the person's presets for it under it. A preset whose
/// plug-ins aren't all here is dimmed and says so.
pub fn plugin_rows(plugins: &[applink::msg::PluginDesc], presets: &[editor_core::presets::Entry]) -> Vec<Item> {
    use editor_core::presets::plugin_key;
    let here = |n: &str, vendor: &str, format: &str| plugins.iter().any(|p| p.format.eq_ignore_ascii_case(format) && plugin_key(&p.vendor, &p.name) == plugin_key(vendor, n));
    let preset = |e: &editor_core::presets::Entry, indent: u8| {
        let missing = e.plugins.iter().filter(|(n, v, f)| !here(n, v, f)).count();
        let mut it = item(format!("pr:{}", e.id), &e.name, What::Preset(e.id.clone()));
        it.indent = indent;
        it.dim = missing > 0;
        let names = e.plugins.iter().map(|p| p.0.as_str()).collect::<Vec<_>>().join(" · ");
        it.sub = match (e.is_rack(), missing) {
            (true, 0) => Some(names),
            (true, n) => Some(format!("{names} · {n} not installed")),
            (false, 0) => None,
            (false, _) => Some("Not installed".into()),
        };
        it
    };
    let racks: Vec<&editor_core::presets::Entry> = presets.iter().filter(|e| e.is_rack()).collect();
    let mut v = vec![header("rk", "Racks", racks.len())];
    if racks.is_empty() {
        let mut it = item("rk:none", "No rack presets yet. Group plug-ins into a rack (Cmd+G), then save it from its preset line.", What::Note);
        it.indent = 1;
        it.dim = true;
        v.push(it);
    }
    v.extend(racks.iter().map(|e| preset(e, 1)));
    let mut by_vendor: std::collections::BTreeMap<String, Vec<&applink::msg::PluginDesc>> = Default::default();
    for p in plugins {
        by_vendor.entry(if p.vendor.is_empty() { "Other".into() } else { p.vendor.clone() }).or_default().push(p);
    }
    for (vendor, list) in by_vendor {
        v.push(header(format!("v:{vendor}"), &vendor, list.len()));
        for p in list {
            let mut it = item(format!("pl:{}", p.id), &p.name, What::Plugin(p.id.clone()));
            it.right = Some(p.format.to_uppercase());
            it.indent = 1;
            v.push(it);
            // Plug-in presets load only in their own format.
            let k = plugin_key(&p.vendor, &p.name);
            v.extend(presets.iter()
                .filter(|e| !e.is_rack() && e.plugin.as_deref() == Some(k.as_str()) && e.plugins.first().is_some_and(|x| x.2.eq_ignore_ascii_case(&p.format)))
                .map(|e| preset(e, 2)));
        }
    }
    v
}

fn item(key: impl Into<String>, title: impl Into<String>, what: What) -> Item {
    Item { key: key.into(), group: None, title: title.into(), sub: None, right: None, color: None, indent: 0, dim: false, what }
}
fn header(key: impl Into<String>, title: impl Into<String>, count: usize) -> Item {
    Item { group: Some(title.into()), right: Some(count.to_string()), ..item(key, "", What::Header) }
}

/// "1:05" or "0:04.2" for a file of `frames` at `rate`.
pub fn fmt_length(frames: f64, rate: f64) -> String {
    let s = frames / rate.max(1.0);
    if s < 10.0 {
        format!("0:{:04.1}", s)
    } else {
        format!("{}:{:02}", (s / 60.0) as i64, (s % 60.0) as i64)
    }
}

/// Every word of the query is in the text (case-free), as the web's `matches`.
pub fn matches(text: &str, q: &str) -> bool {
    let t = text.to_lowercase();
    q.split_whitespace().all(|w| t.contains(&w.to_lowercase()))
}

/// Which recordings the list shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Rec { #[default] All, Jams, Takes }

pub fn items(section: Section, song: &Song, open_name: &str, lib: &Library, hidden: &BTreeSet<String>, unused_only: bool, now: f64) -> Vec<Item> {
    items_of(section, song, open_name, lib, hidden, unused_only, Rec::All, now)
}

#[allow(clippy::too_many_arguments)]
pub fn items_of(section: Section, song: &Song, open_name: &str, lib: &Library, hidden: &BTreeSet<String>, unused_only: bool, rec: Rec, now: f64) -> Vec<Item> {
    match section {
        Section::Projects => {
            let mut v = vec![];
            let (trash, live): (Vec<&ProjectEntry>, Vec<&ProjectEntry>) = lib.projects.iter().partition(|p| lib.marks.in_trash(&p.file));
            // In groups as the web's: Pinned (in the order they were pinned), then My Projects.
            let pinned: Vec<&ProjectEntry> = lib.marks.pins.iter().filter_map(|f| live.iter().copied().find(|p| &p.file == f)).collect();
            let mine: Vec<&ProjectEntry> = live.iter().copied().filter(|p| !lib.marks.pinned(&p.file)).collect();
            for (name, list) in [("Pinned", pinned), ("My Projects", mine)] {
                if list.is_empty() { continue; }
                v.push(header(format!("g:{name}"), name, list.len()));
                for p in list {
                    let mut it = item(format!("p:{}", p.file.display()), &p.name, What::Project(p.file.clone()));
                    // The web's second line: "Open now", else when it was last edited.
                    it.sub = Some(if p.name == open_name { "Open now".to_string() } else { format!("Edited {}", super::ago(p.at, now)) });
                    v.push(it);
                    for a in &p.alternatives {
                        let mut it = item(format!("p:{}", a.file.display()), &a.name, What::Project(a.file.clone()));
                        it.indent = 1;
                        it.sub = Some(format!("Alternative · edited {}", super::ago(a.at, now)));
                        v.push(it);
                    }
                }
            }
            if !trash.is_empty() {
                v.push(header("g:trash", "Trash", trash.len()));
                for p in trash {
                    let mut it = item(format!("t:{}", p.file.display()), &p.name, What::Project(p.file.clone()));
                    it.sub = Some(format!("Trashed {}", super::ago(lib.marks.trashed.get(&p.file).copied().unwrap_or(p.at), now)));
                    it.dim = true;
                    v.push(it);
                }
                let mut it = item("t:empty", "Empty Trash…", What::EmptyTrash);
                it.dim = true;
                v.push(it);
            }
            v
        }
        Section::Project => {
            let used: BTreeSet<&str> = song.clips.iter().filter_map(|c| c.blob.as_deref()).collect();
            let files: Vec<_> = song.files.iter().filter(|f| !f.deleted && (!unused_only || !used.contains(f.hash.as_str()))).collect();
            let mut v = vec![];
            let mut folders = song.folders.clone();
            folders.sort_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap_or(std::cmp::Ordering::Equal));
            let file_item = |f: &project::types::ProjectFile, indent: u8| {
                let mut it = item(format!("f:{}", f.hash), &f.name, What::File(f.hash.clone()));
                it.right = Some(fmt_length(f.frames, song.rate));
                // The web's second line (how many clips play it) and its first track's color on the glyph.
                let mut on = song.clips.iter().filter(|c| c.blob.as_deref() == Some(f.hash.as_str()));
                let first = on.clone().next().and_then(|c| song.tracks.iter().find(|t| t.id == c.span.t));
                let n = on.by_ref().count();
                it.sub = Some(if n == 1 { "1 clip".into() } else { format!("{n} clips") });
                it.color = first.map(|t| project::PALETTE[t.color.rem_euclid(12) as usize]);
                it.indent = indent;
                it.dim = !used.contains(f.hash.as_str());
                it
            };
            for fo in &folders {
                let inside: Vec<_> = files.iter().filter(|f| f.folder.as_deref() == Some(fo.id.as_str())).collect();
                v.push(header(format!("fo:{}", fo.id), &fo.name, inside.len()));
                v.extend(inside.into_iter().map(|f| file_item(f, 1)));
            }
            let known: BTreeSet<&str> = folders.iter().map(|f| f.id.as_str()).collect();
            v.extend(files.iter().filter(|f| f.folder.as_deref().is_none_or(|x| !known.contains(x))).map(|f| file_item(f, 0)));
            v
        }
        Section::Tracks => song
            .tracks
            .iter()
            .map(|t| {
                let mut it = item(format!("t:{}", t.id), &t.name, What::Track(t.id.clone()));
                it.color = Some(project::PALETTE[t.color.rem_euclid(12) as usize]);
                it.indent = t.depth.min(4) as u8;
                it.dim = hidden.contains(&t.id);
                it.right = Some(if hidden.contains(&t.id) { "Hidden".into() } else if t.midi { "MIDI".into() } else if t.group { "Group".into() } else { String::new() });
                it
            })
            .collect(),
        Section::Sections => {
            let mut s = song.sections.clone();
            s.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
            let (num, _) = song.sig;
            s.iter()
                .map(|x| {
                    let bar = (x.start / project::PPQ / num.max(1) as f64).floor() as i64 + 1;
                    let mut it = item(format!("s:{}", x.key), if x.name.is_empty() { "Section" } else { &x.name }, What::Section(x.start));
                    it.right = Some(format!("Bar {bar}"));
                    // Its note for agents ("Verse @…") and a lock from Claude, in full under the name.
                    let m = song.markers.iter().find(|m| m.id == x.key);
                    let note = crate::sections::note_text(m.and_then(|m| m.about.as_deref()), m.is_some_and(|m| m.no_agent));
                    if !note.is_empty() { it.sub = Some(note); }
                    it
                })
                .collect()
        }
        Section::Recordings => {
            let (jams, takes) = editor_core::recordings::recordings(song);
            let mut v = vec![];
            if rec != Rec::Takes && !jams.is_empty() {
                v.push(header("g:jams", "Jams", jams.len()));
                for j in &jams {
                    let mut it = item(format!("j:{}", j.key), format!("Jam {}", super::ago(j.started, now)), What::Clips(j.players.iter().map(|p| p.clip.clone()).collect()));
                    it.sub = Some(format!("{} player{} · {}", j.players.len(), if j.players.len() == 1 { "" } else { "s" }, fmt_length(j.frames, song.rate)));
                    v.push(it);
                    for p in &j.players {
                        let mut it = item(format!("jp:{}", p.clip), &p.name, What::Clips(vec![p.clip.clone()]));
                        it.right = Some(fmt_length(p.frames, song.rate));
                        it.indent = 1;
                        v.push(it);
                    }
                }
            }
            if rec != Rec::Jams && !takes.is_empty() {
                v.push(header("g:takes", "Takes", takes.len()));
                for t in &takes {
                    let mut it = item(format!("tk:{}", t.key), &t.name, What::Clips(t.clips.clone()));
                    it.sub = Some([t.by.clone(), super::ago(t.at, now)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · "));
                    it.right = Some(fmt_length(t.frames, song.rate));
                    v.push(it);
                }
            }
            v
        }
        Section::Plugins => plugin_rows(&lib.plugins, &editor_core::presets::Store::load().entries),
        Section::Library => match &lib.my_library {
            super::state::MyLibrary::Got(files) => files.iter().map(|f| {
                let (title, sub, len) = editor_core::browse::library_row(f, |ms| super::ago(ms, now));
                let mut it = item(format!("l:{}", f.hash), title, What::LibFile(f.clone()));
                it.sub = Some(sub);
                it.right = len;
                it
            }).collect(),
            _ => vec![],
        },
        Section::Places => {
            use editor_core::browse::{PlaceKind, place_rows};
            let places: Vec<(String, String)> = lib.places.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
            place_rows(&places, &lib.place_open, &lib.place_lists).into_iter().map(|r| {
                let what = match r.kind {
                    PlaceKind::Folder { place, path, .. } => What::Folder { place, path },
                    PlaceKind::File { place, path, name } => What::PlaceFile { place, path, name },
                    PlaceKind::Note => What::Note,
                };
                let note = what == What::Note;
                let mut it = item(r.key, r.title, what);
                it.sub = r.sub;
                it.indent = r.depth;
                it.dim = note;
                it
            }).collect()
        }
    }
}

/// The collections' colors, as the Save sheet shows them.
pub(crate) const COLLECTION_COLORS: [u32; 5] = [theme::DANGER.rgb, theme::TRACK[0], theme::WARNING.rgb, theme::LEVEL.rgb, theme::ACCENT.rgb];

/// The number beside a section (web Browser.tsx sectionCount): Project Audio always, Tracks with the returns (or
/// how many are hidden), Plug-ins once the app has listed them, the others only when there are some.
pub fn count_text(section: Section, n: usize, hidden: usize, returns: usize, app: bool) -> String {
    match section {
        Section::Project => n.to_string(),
        Section::Tracks if hidden > 0 => format!("{hidden} hidden"),
        Section::Tracks => (n + returns).to_string(),
        Section::Plugins if !app => String::new(),
        Section::Plugins => n.to_string(),
        _ if n == 0 => String::new(),
        _ => n.to_string(),
    }
}

fn count(section: Section, song: &Song, lib: &Library) -> usize {
    match section {
        Section::Projects => lib.projects.iter().filter(|p| !lib.marks.in_trash(&p.file)).count(),
        Section::Project => song.files.iter().filter(|f| !f.deleted).count(),
        Section::Tracks => song.tracks.len(),
        Section::Sections => song.sections.len(),
        Section::Recordings => { let (j, t) = editor_core::recordings::recordings(song); j.iter().map(|j| j.players.len()).sum::<usize>() + t.len() }
        Section::Library => match &lib.my_library { super::state::MyLibrary::Got(f) => f.len(), _ => 0 },
        Section::Plugins => lib.plugins.len(),
        Section::Places => lib.places.len(),
    }
}

/// A file being dragged onto the timeline: one of Project Audio (`hash`), or one fetched first (`from`).
#[derive(Clone, Debug)]
pub struct FileDrag { pub hash: String, pub name: String, pub from: FileFrom }
/// Where a dragged or added file comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum FileFrom {
    Project,
    /// A file in Places, read through the app.
    Place { place: String, path: String },
    /// A file of My Library, downloaded from its project.
    Library(editor_core::browse::LibraryFile),
}
/// A section being dragged in the Sections list (its marker's id).
#[derive(Clone, Debug)]
pub struct SectionDrag { pub key: String, pub name: String }

/// What a menu row does to the panel.
type Act = Box<dyn Fn(&mut BrowserPanel, &mut Context<BrowserPanel>)>;

/// What a double-click (or Return) on a row asks the root view to do.
#[derive(Clone, Debug, PartialEq)]
pub enum BrowserEvent {
    OpenProject(std::path::PathBuf),
    AddFile(String),
    /// A Place's or My Library's file: on the selected track at the playhead, else a new track (fetched first).
    AddFetched { name: String, from: FileFrom },
    AddPlugin(String),
    /// A saved rack or plug-in preset: onto the selected track's chain, at the end.
    AddPreset(String),
    /// A line for the status bar (a preview or a folder that didn't work).
    Say(String),
    /// Projects' New Project button.
    NewProject,
    /// Project Audio's Load Demo Song (an empty project only, web Browser.tsx): the Demo Song's tracks, sections and
    /// stems into this project, one Undo step.
    LoadDemo,
    /// Rename Project…, Show in Finder (one project's .togeda).
    RenameProject(std::path::PathBuf),
    RevealProject(std::path::PathBuf),
    /// Move to Trash for one or several (the open one too), and Delete Immediately / Empty Trash…, asked first.
    TrashProjects(Vec<std::path::PathBuf>),
    DeleteProjects(Vec<std::path::PathBuf>),
    /// Copy Link for Agent, Lock to This Mac (true) or Unlock from This Mac (false), Import Tracks… from it, and
    /// Combine into One Project… (several picked), each on the project's .togeda.
    CopyAgentLink(std::path::PathBuf),
    LockProject(std::path::PathBuf, bool),
    ImportTracksFrom(std::path::PathBuf),
    Combine(Vec<std::path::PathBuf>),
    /// Section `key` dropped above (`after` false) or below section `onto` in the Sections list; `copy`: Option held.
    MoveSection { key: String, onto: String, after: bool, copy: bool },
}

impl gpui::EventEmitter<BrowserEvent> for BrowserPanel {}

pub struct BrowserPanel {
    doc: Entity<Doc>,
    lib: Entity<Library>,
    search: Entity<TextField>,
    query: String,
    section: Section,
    selected: Option<String>,
    unused_only: bool,
    rec: Rec,
    /// A collection on show instead of the section (Live's Collections under the sections).
    coll: Option<usize>,
    colls: editor_core::collections::Collections,
    /// Projects Cmd or Shift-clicked, for Move to Trash on several; a plain click clears them.
    picked: Vec<std::path::PathBuf>,
    /// The open right-click menu where the kit draws it (not the Mac's own): where, and on which project.
    menu: Option<(gpui::Point<gpui::Pixels>, MenuOn)>,
    /// A section dragged over another in the list: that one's id and whether the drop goes below it.
    sec_over: Option<(String, bool)>,
    /// The app (previews, Places' folders, the account for My Library), when connected.
    live: Option<super::audio::LiveOf>,
    /// The preview that plays, and Preview on Click.
    playing: Option<editor_core::browse::Playing>,
    preview_on: bool,
    /// Collections folded away (web: folded while none holds anything, else as the person left it).
    colls_folded: Option<bool>,
    /// Signed in to the account (Projects' Sign Out), once the app has said.
    signed_in: bool,
    _subs: Vec<Subscription>,
}

impl BrowserPanel {
    pub fn new(doc: Entity<Doc>, lib: Entity<Library>, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| { let mut f = TextField::new("Search", cx); f.lead_icon = Some(crate::kit::icon::Icon::Search); f });
        let subs = vec![
            cx.observe(&doc, |_, _, cx| cx.notify()),
            cx.observe(&lib, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |this: &mut Self, _, ev: &FieldEvent, cx| {
                match ev {
                    FieldEvent::Changed(q) => this.query = q.clone(),
                    FieldEvent::Cancel => {
                        this.query.clear();
                        this.search.update(cx, |f, cx| f.set_text("", cx));
                    }
                    FieldEvent::Submit(_) => {}
                }
                cx.notify();
            }),
        ];
        BrowserPanel { doc, lib, search, query: String::new(), section: Section::Project, selected: None, unused_only: false, rec: Rec::All, coll: None, colls: editor_core::collections::Collections::load(), picked: vec![], menu: None, sec_over: None,
            live: None, playing: None, preview_on: editor_core::browse::preview_on(), colls_folded: crate::prefs::get_bool("browserCollectionsFolded"), signed_in: false, _subs: subs }
    }
    /// The app link, for previews, Places' folders and My Library.
    pub fn with_live(mut self, live: super::audio::LiveOf) -> Self { self.live = Some(live); self }
    pub fn library(&self) -> Entity<Library> { self.lib.clone() }
    pub fn section(&self) -> Section { self.section }
    pub fn set_section(&mut self, s: Section, cx: &mut Context<Self>) {
        self.section = s;
        self.coll = None;
        self.selected = None;
        if s == Section::Library && self.lib.read(cx).my_library == super::state::MyLibrary::NotLoaded { self.load_library(cx); }
        if s == Section::Projects { self.check_signed_in(cx); }
        cx.notify();
    }

    /// Whether the app keeps a sign-in (Projects shows Sign Out then).
    fn check_signed_in(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_ref().and_then(|l| l(cx)) else { return };
        let site = editor_core::share::Site::from_env();
        let handle = live.handle.clone();
        let job = handle.spawn(async move { editor_core::share::session(&live.client, &site).await.is_some() });
        cx.spawn(async move |this, cx| {
            if let Ok(on) = job.await { let _ = this.update(cx, |b, cx| { if b.signed_in != on { b.signed_in = on; cx.notify(); } }); }
        }).detach();
    }
    /// Projects' Sign Out: the app forgets the account's session (sharing and My Library ask to sign in again).
    fn sign_out(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_ref().and_then(|l| l(cx)) else { return };
        let site = editor_core::share::Site::from_env();
        let handle = live.handle.clone();
        let job = handle.spawn(async move { editor_core::share::sign_out(&live.client, &site).await });
        cx.spawn(async move |this, cx| {
            let r = job.await.unwrap_or_else(|_| Err("Couldn't sign out.".into()));
            let _ = this.update(cx, |b, cx| {
                match r {
                    Ok(()) => {
                        b.signed_in = false;
                        b.lib.update(cx, |l, cx| { l.my_library = super::state::MyLibrary::NotLoaded; cx.notify() });
                        b.say("Signed out. Projects on this Mac stay here.", cx);
                    }
                    Err(e) => b.say(&e, cx),
                }
                cx.notify();
            });
        }).detach();
    }

    // ---------- My Library ----------

    /// Asks the api for the account's files (Reload Library asks again).
    fn load_library(&mut self, cx: &mut Context<Self>) {
        use super::state::MyLibrary;
        let Some(live) = self.live.as_ref().and_then(|l| l(cx)) else {
            self.lib.update(cx, |l, cx| { l.my_library = MyLibrary::Failed("My Library needs the Togeda app, which isn't connected.".into()); cx.notify() });
            return;
        };
        if self.lib.read(cx).my_library == MyLibrary::Loading { return; }
        self.lib.update(cx, |l, cx| { l.my_library = MyLibrary::Loading; cx.notify() });
        let site = editor_core::share::Site::from_env();
        let handle = live.handle.clone();
        let job = handle.spawn(async move { sync::Api::new(site.api.clone(), editor_core::share::credentials(&live.client, &site)).library().await });
        let lib = self.lib.downgrade();
        cx.spawn(async move |_, cx| {
            let got = match job.await {
                Ok(Ok(files)) => MyLibrary::Got(files),
                Ok(Err(sync::Error::Http { status, .. })) => MyLibrary::Failed(editor_core::browse::library_error(Some(status)).into()),
                _ => MyLibrary::Failed(editor_core::browse::library_error(None).into()),
            };
            let _ = lib.update(cx, |l, cx| { l.my_library = got; cx.notify() });
        }).detach();
    }

    // ---------- Places ----------

    /// A click on a Place's folder: opens it (asking the app for what is in it the first time) or closes it.
    fn toggle_folder(&mut self, place: &str, path: &str, cx: &mut Context<Self>) {
        let key = editor_core::browse::folder_key(place, path);
        let (open, known) = { let l = self.lib.read(cx); (l.place_open.contains(&key), matches!(l.place_lists.get(&key), Some(editor_core::browse::Listing::Got(_)))) };
        self.lib.update(cx, |l, cx| { if open { l.place_open.remove(&key); } else { l.place_open.insert(key.clone()); } cx.notify() });
        if !open && !known { self.list_folder(place, path, cx); }
    }
    fn list_folder(&mut self, place: &str, path: &str, cx: &mut Context<Self>) {
        use editor_core::browse::Listing;
        let key = editor_core::browse::folder_key(place, path);
        let Some(live) = self.live.as_ref().and_then(|l| l(cx)) else {
            self.lib.update(cx, |l, cx| { l.place_lists.insert(key, Listing::Failed("Places work once the Togeda app is running.".into())); cx.notify() });
            return;
        };
        self.lib.update(cx, |l, cx| { l.place_lists.insert(key.clone(), Listing::Loading); cx.notify() });
        let (place, path) = (place.to_string(), path.to_string());
        let lib = self.lib.downgrade();
        cx.spawn(async move |_, cx| {
            let got = match live.list_place(place, path).await {
                Ok(list) => Listing::Got(list),
                Err(e) => Listing::Failed(app_words(&e.to_string(), "The Togeda app can't open that folder.")),
            };
            let _ = lib.update(cx, |l, cx| { l.place_lists.insert(key, got); cx.notify() });
        }).detach();
    }

    // ---------- Preview ----------

    /// What a row previews, if it is a sound.
    fn sound_of(what: &What) -> Option<editor_core::browse::Sound> {
        use editor_core::browse::Sound;
        match what {
            What::File(h) => Some(Sound::Hash(h.clone())),
            What::PlaceFile { place, path, .. } => Some(Sound::Place { place: place.clone(), path: path.clone() }),
            What::LibFile(f) => Some(Sound::Hash(f.hash.clone())),
            _ => None,
        }
    }
    /// Plays a row to this person only (a second click on the one playing stops it), on the next beat while the
    /// project plays. A library file is fetched and kept by the app first.
    pub fn preview(&mut self, it: &Item, cx: &mut Context<Self>) {
        use editor_core::browse::{Playing, Sound};
        if self.playing.as_ref().is_some_and(|p| p.key == it.key) { return self.stop_preview(cx); }
        let Some(mut sound) = Self::sound_of(&it.what) else { return };
        let Some(live) = self.live.as_ref().and_then(|l| l(cx)) else { return self.say("Preview needs the Togeda app, which isn't connected.", cx) };
        let (key, title, lib_file) = (it.key.clone(), it.title.clone(), if let What::LibFile(f) = &it.what { Some(f.clone()) } else { None });
        self.playing = Some(Playing { key: key.clone(), title: title.clone(), at_ms: super::now_ms(), delay_s: 0.0, secs: 0.0 });
        cx.notify();
        cx.spawn(async move |this, cx| {
            // A library file the app doesn't have yet: downloaded and kept by the app (as the web's adopt), then played.
            if let Some(f) = lib_file {
                let l = live.clone();
                let have = l.handle.clone().spawn({ let (l, h) = (l.clone(), f.hash.clone()); async move { l.media.meta(&h).await.ok().flatten().is_some() } }).await.unwrap_or(false);
                if !have {
                    let site = editor_core::share::Site::from_env();
                    let dir = scratch_dir();
                    let (l2, f2) = (l.clone(), f.clone());
                    let got = l.handle.clone().spawn(async move {
                        let api = sync::Api::new(site.api.clone(), editor_core::share::credentials(&l2.client, &site));
                        let path = editor_core::browse::fetch_library_file(&api, &sync::Edge::new(site.media.clone()), &f2, &dir).await?;
                        let bytes = std::fs::read(&path)?;
                        l2.media.import(&f2.name, 48000, &bytes, Some(&f2.hash), true).await?;
                        anyhow::Ok(())
                    }).await;
                    if !matches!(got, Ok(Ok(()))) {
                        let _ = this.update(cx, |this, cx| { if this.playing.as_ref().is_some_and(|p| p.key == key) { this.playing = None; } this.say(&format!("Couldn't load {}", f.name), cx); });
                        return;
                    }
                }
                sound = Sound::Hash(f.hash.clone());
            }
            let got = live.clone().preview(sound).await;
            let _ = this.update(cx, |this, cx| {
                if !this.playing.as_ref().is_some_and(|p| p.key == key) { return; } // another one or Stop since
                match got {
                    Ok((secs, delay_s)) => {
                        this.playing = Some(Playing { key, title, at_ms: super::now_ms(), delay_s, secs });
                        this.tick(cx);
                    }
                    Err(e) => { this.playing = None; this.say(&app_words(&e.to_string(), "The Togeda app can't play that file."), cx); }
                }
                cx.notify();
            });
        }).detach();
    }
    pub fn stop_preview(&mut self, cx: &mut Context<Self>) {
        if self.playing.take().is_some() && let Some(l) = self.live.as_ref().and_then(|l| l(cx)) { l.preview_stop(); }
        cx.notify();
    }
    /// Redraws the bar's progress while a preview plays, and lets it go when it's over.
    fn tick(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
            let go_on = this.update(cx, |this, cx| {
                let now = super::now_ms();
                match &this.playing { Some(p) if p.secs > 0.0 => { if p.over(now) { this.playing = None; } cx.notify(); this.playing.is_some() } _ => false }
            }).unwrap_or(false);
            if !go_on { return; }
        }).detach();
    }
    /// A line for the person (the timeline's status line).
    fn say(&mut self, line: &str, cx: &mut Context<Self>) { cx.emit(BrowserEvent::Say(line.to_string())); }

    fn rows(&self, cx: &App) -> Vec<Item> {
        let doc = self.doc.read(cx);
        let lib = self.lib.read(cx);
        let now = super::now_ms();
        if self.query.trim().is_empty() {
            if let Some(i) = self.coll { return self.collection_rows(i, lib); }
            return items_of(self.section, &doc.song, doc.name(), lib, &doc.hidden, self.unused_only, self.rec, now);
        }
        let mut v = vec![];
        for s in SECTIONS {
            let found: Vec<Item> = items(s, &doc.song, doc.name(), lib, &doc.hidden, false, now)
                .into_iter()
                .filter(|i| i.what != What::Header && matches(&i.title, &self.query))
                .map(|mut i| { i.indent = 0; i })
                .collect();
            if !found.is_empty() {
                v.push(header(format!("r:{}", s.name()), s.name(), found.len()));
                v.extend(found);
            }
        }
        v
    }

    /// What collection `i` holds: its plug-ins (those the app has found) and the presets saved into it.
    fn collection_rows(&self, i: usize, lib: &Library) -> Vec<Item> {
        let mut v = vec![];
        for p in lib.plugins.iter().filter(|p| self.colls.has(&p.vendor, &p.name, i)) {
            let mut it = item(format!("pl:{}", p.id), &p.name, What::Plugin(p.id.clone()));
            it.sub = Some(if p.vendor.is_empty() { "Other".into() } else { p.vendor.clone() });
            it.right = Some(p.format.to_uppercase());
            v.push(it);
        }
        for e in editor_core::presets::Store::load().entries.iter().filter(|e| e.colors & (1 << i) != 0) {
            let mut it = item(format!("pr:{}", e.id), &e.name, What::Preset(e.id.clone()));
            it.sub = Some(if e.is_rack() { "Rack preset".to_string() } else { "Preset".to_string() });
            v.push(it);
        }
        v
    }
    /// Right-click on a plug-in: which collections it is in, each a click to toggle, and Remove from Collections.
    fn collections_menu(&mut self, id: &str, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use crate::kit::menu::{self, MenuItem};
        if !menu::native(cx) { return; }
        let Some(p) = self.lib.read(cx).plugins.iter().find(|p| p.id == id).cloned() else { return };
        let me = cx.entity().downgrade();
        let mut items: Vec<MenuItem> = (0..editor_core::presets::COLLECTIONS.len()).map(|i| {
            let (me, q) = (me.clone(), p.clone());
            MenuItem::new(format!("{}  {}", i + 1, self.colls.name(i)), move |_, cx| { me.update(cx, |b, cx| b.toggle_collection(&q.vendor, &q.name, Some(i), cx)).ok(); })
                .checked(self.colls.has(&p.vendor, &p.name, i))
        }).collect();
        items.push(MenuItem::Divider);
        let any = (0..editor_core::presets::COLLECTIONS.len()).any(|i| self.colls.has(&p.vendor, &p.name, i));
        items.push(MenuItem::new("Remove from Collections", move |_, cx| { me.update(cx, |b, cx| b.toggle_collection(&p.vendor, &p.name, None, cx)).ok(); }).disabled(!any));
        menu::pop(items, at, window, cx, |_, _| {});
    }
    fn toggle_collection(&mut self, vendor: &str, name: &str, i: Option<usize>, cx: &mut Context<Self>) {
        if !self.colls.toggle(vendor, name, i) { return; }
        self.colls.save();
        cx.notify();
    }

    fn activate(&mut self, it: &Item, cx: &mut Context<Self>) {
        match &it.what {
            What::Project(p) => cx.emit(BrowserEvent::OpenProject(p.clone())),
            What::File(h) => cx.emit(BrowserEvent::AddFile(h.clone())),
            What::Plugin(id) => cx.emit(BrowserEvent::AddPlugin(id.clone())),
            What::Preset(id) => cx.emit(BrowserEvent::AddPreset(id.clone())),
            What::Folder { place, path } => { let (p, q) = (place.clone(), path.clone()); self.toggle_folder(&p, &q, cx) }
            What::PlaceFile { place, path, name } => cx.emit(BrowserEvent::AddFetched { name: name.clone(), from: FileFrom::Place { place: place.clone(), path: path.clone() } }),
            What::LibFile(f) => cx.emit(BrowserEvent::AddFetched { name: f.name.clone(), from: FileFrom::Library(f.clone()) }),
            What::Section(tick) => self.doc.update(cx, |_, cx| cx.emit(super::DocEvent::Go { tick: *tick })),
            What::Track(id) => {
                let id = id.clone();
                self.doc.update(cx, |d, cx| { d.select_track(Some(id.clone()), cx); cx.emit(super::DocEvent::RevealTrack(id)); });
            }
            What::Clips(ids) => {
                let ids = ids.clone();
                self.doc.update(cx, |d, cx| { let mut sel = d.selected_clips.clone(); sel.replace(ids); d.select_clips(sel, cx); });
            }
            What::EmptyTrash => self.empty_trash(cx),
            What::Header | What::Note => {}
        }
    }

    /// Changes this person's marks (pins, Trash) and shows the list again.
    fn mark(&mut self, f: impl FnOnce(&mut editor_core::projects::Marks), cx: &mut Context<Self>) {
        self.lib.update(cx, |l, cx| { f(&mut l.marks); l.marks.save(); cx.notify(); });
    }

    fn empty_trash(&mut self, cx: &mut Context<Self>) {
        let gone: Vec<std::path::PathBuf> = { let l = self.lib.read(cx); l.projects.iter().filter(|p| l.marks.in_trash(&p.file)).map(|p| p.file.clone()).collect() };
        if !gone.is_empty() { cx.emit(BrowserEvent::DeleteProjects(gone)); }
    }

    /// A click on any other row: a Place's folder opens or closes, a sound previews (Preview on Click).
    fn click_row(&mut self, it: &Item, cx: &mut Context<Self>) {
        match &it.what {
            What::Folder { place, path } => { let (p, q) = (place.clone(), path.clone()); self.toggle_folder(&p, &q, cx) }
            // A track or section row acts on one click, as the old browser's: show the track, go to the section.
            What::Track(_) | What::Section(_) => self.activate(it, cx),
            w if self.preview_on && Self::sound_of(w).is_some() => self.preview(it, cx),
            _ => {}
        }
    }

    /// A click on a project row: Cmd or Shift picks it (for Move to Trash on several), a plain click opens it.
    fn click_project(&mut self, it: &Item, ev: &gpui::ClickEvent, cx: &mut Context<Self>) {
        if it.what == What::EmptyTrash { return self.empty_trash(cx); }
        let What::Project(f) = &it.what else { return };
        let m = ev.modifiers();
        if m.platform || m.shift {
            if let Some(i) = self.picked.iter().position(|p| p == f) { self.picked.remove(i); } else { self.picked.push(f.clone()); }
            return cx.notify();
        }
        self.picked.clear();
        if !it.key.starts_with("t:") { self.activate(it, cx); }
    }

    /// The right-click menu of a project row (web Browser.tsx `manage` and `trashed`).
    fn project_menu(&mut self, it: &Item, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let What::Project(f) = &it.what else { return };
        if crate::kit::menu::native(cx) {
            let items = self.project_menu_items(f, cx);
            crate::kit::menu::pop(items, at, window, cx, |_, _| {});
        } else {
            // Linux and the tests draw the kit's own menu (`menu_layer`).
            self.menu = Some((at, MenuOn::Project(f.clone())));
        }
    }

    fn project_menu_items(&mut self, f: &std::path::Path, cx: &mut Context<Self>) -> Vec<crate::kit::menu::MenuItem> {
        use crate::kit::menu::MenuItem;
        let f = f.to_path_buf();
        let view = cx.entity().downgrade();
        let act = |view: gpui::WeakEntity<Self>, f: Act| move |_: &mut Window, cx: &mut App| { view.update(cx, |this, cx| f(this, cx)).ok(); };
        let (pinned, trashed) = { let l = self.lib.read(cx); (l.marks.pinned(&f), l.marks.in_trash(&f)) };
        let mut items = vec![];
        if trashed {
            let g = f.clone();
            items.push(MenuItem::new("Restore", act(view.clone(), Box::new(move |t, cx| t.mark(|m| m.trash(&g, false, 0.0), cx)))));
            let g = f.clone();
            items.push(MenuItem::new("Delete Immediately…", act(view.clone(), Box::new(move |_, cx| cx.emit(BrowserEvent::DeleteProjects(vec![g.clone()]))))));
        } else {
            let g = f.clone();
            items.push(MenuItem::new("Open", act(view.clone(), Box::new(move |_, cx| cx.emit(BrowserEvent::OpenProject(g.clone()))))));
            items.push(MenuItem::Divider);
            let g = f.clone();
            items.push(if pinned {
                MenuItem::new("Unpin", act(view.clone(), Box::new(move |t, cx| t.mark(|m| m.pin(&g, false), cx))))
            } else {
                MenuItem::new("Pin to Top", act(view.clone(), Box::new(move |t, cx| t.mark(|m| m.pin(&g, true), cx))))
            });
            let g = f.clone();
            items.push(MenuItem::new("Show in Finder", act(view.clone(), Box::new(move |_, cx| cx.emit(BrowserEvent::RevealProject(g.clone()))))));
            let g = f.clone();
            items.push(MenuItem::new("Rename Project…", act(view.clone(), Box::new(move |_, cx| cx.emit(BrowserEvent::RenameProject(g.clone()))))));
            items.push(MenuItem::Divider);
            let g = f.clone();
            items.push(MenuItem::new("Import Tracks…", act(view.clone(), Box::new(move |_, cx| cx.emit(BrowserEvent::ImportTracksFrom(g.clone()))))));
            let g = f.clone();
            items.push(MenuItem::new("Copy Link for Agent", act(view.clone(), Box::new(move |_, cx| cx.emit(BrowserEvent::CopyAgentLink(g.clone()))))));
            // Lock to This Mac: the app keeps the flag by the project's id.
            let locked = project::read_parts(&f).ok().and_then(|p| p.project)
                .is_some_and(|id| editor_core::mac_lock::is_locked(&editor_core::session::default_data_dir(), &id));
            let g = f.clone();
            items.push(MenuItem::new(if locked { "Unlock from This Mac" } else { "Lock to This Mac" }, act(view.clone(), Box::new(move |_, cx| cx.emit(BrowserEvent::LockProject(g.clone(), !locked))))));
            if self.picked.len() > 1 && self.picked.contains(&f) {
                let list = self.picked.clone();
                items.push(MenuItem::new(format!("Combine {} into One Project…", list.len()), act(view.clone(), Box::new(move |t, cx| { t.picked.clear(); cx.emit(BrowserEvent::Combine(list.clone())) }))));
            }
            items.push(MenuItem::Divider);
            // Several picked (Cmd or Shift-click): all of them.
            let many = self.picked.len() > 1 && self.picked.contains(&f);
            let (label, list) = if many { (format!("Move {} Projects to Trash", self.picked.len()), self.picked.clone()) } else { ("Move to Trash".to_string(), vec![f.clone()]) };
            items.push(MenuItem::new(label, act(view.clone(), Box::new(move |t, cx| { t.picked.clear(); cx.emit(BrowserEvent::TrashProjects(list.clone())) }))));
        }
        items
    }

    /// The open right-click menu as an element (None when closed).
    /// A track row's menu (Browser.tsx trackItems `menu`): the Mac's own in the Mac app, the kit's elsewhere.
    fn track_menu(&mut self, id: &str, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if crate::kit::menu::native(cx) {
            let items = self.track_menu_items(id, cx);
            crate::kit::menu::pop(items, at, window, cx, |_, _| {});
        } else {
            self.menu = Some((at, MenuOn::Track(id.to_string())));
            cx.notify();
        }
    }
    fn track_menu_items(&mut self, id: &str, cx: &mut Context<Self>) -> Vec<crate::kit::menu::MenuItem> {
        use crate::kit::menu::MenuItem;
        let (hidden, any) = { let d = self.doc.read(cx); (d.hidden.contains(id), !d.hidden.is_empty()) };
        let doc = self.doc.clone();
        let run = |f: Box<dyn Fn(&mut Doc, &mut Context<Doc>)>| { let doc = doc.clone(); move |_: &mut Window, cx: &mut App| doc.update(cx, |d, cx| f(d, cx)) };
        let (a, b) = (id.to_string(), id.to_string());
        vec![
            MenuItem::new(if hidden { "Show Track" } else { "Hide Track" }, run(Box::new(move |d, cx| d.hide_tracks(std::slice::from_ref(&a), !hidden, cx)))),
            MenuItem::new("Show Only This Track", run(Box::new(move |d, cx| d.show_only(std::slice::from_ref(&b), cx)))),
            MenuItem::new("Show All Tracks", run(Box::new(|d, cx| { let all: Vec<String> = d.hidden.iter().cloned().collect(); d.hide_tracks(&all, false, cx); }))).disabled(!any),
        ]
    }

    fn menu_layer(&mut self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        use gpui::{anchored, deferred};
        let (at, on) = self.menu.clone()?;
        let items = match &on { MenuOn::Project(f) => self.project_menu_items(f, cx), MenuOn::Track(id) => self.track_menu_items(id, cx) };
        let me = cx.entity().downgrade();
        let close = move |_: &mut Window, cx: &mut App| { me.update(cx, |t, cx| { t.menu = None; cx.notify(); }).ok(); };
        Some(deferred(anchored().position(at).child(div().occlude().child(crate::kit::menu::Menu::new("projects-menu", items).min_w(200.).on_close(close)))).with_priority(1).into_any_element())
    }

    fn head_buttons(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let row = div().flex().gap(theme::sp(1.));
        match self.section {
            Section::Project => {
                let (unused, no_clips, no_files) = {
                    let s = &self.doc.read(cx).song;
                    let used: BTreeSet<&str> = s.clips.iter().filter_map(|c| c.blob.as_deref()).collect();
                    (s.files.iter().filter(|f| !f.deleted && !used.contains(f.hash.as_str())).count(), s.clips.is_empty(), s.files.iter().all(|f| f.deleted))
                };
                // With files but no clips yet; an empty list has its own wide button.
                row.when(no_clips && !no_files, |r| r.child(Push::new("demo-head", "Load Demo Song").small().on_click(cx.listener(|_, _, _, cx| cx.emit(BrowserEvent::LoadDemo)))))
                .child(
                    Seg::new("unused", if self.unused_only { "unused" } else { "all" })
                        .small()
                        .item("all", "All")
                        .item("unused", format!("Unused {unused}"))
                        .on_change(cx.listener_fn(|this: &mut Self, v: &SharedString, cx| {
                            this.unused_only = v.as_ref() == "unused";
                            cx.notify();
                        })),
                )
                .into_any_element()
            }
            Section::Library => {
                let loading = self.lib.read(cx).my_library == super::state::MyLibrary::Loading;
                row.child(Push::new("library-reload", "Reload Library").small().disabled(loading).on_click(cx.listener(|this, _, _, cx| this.load_library(cx)))).into_any_element()
            }
            Section::Places => {
                let can = self.live.as_ref().is_some_and(|l| l(cx).is_some());
                let live = self.live.clone();
                row.child(Push::new("place-add", "Add Folder…").small().disabled(!can).on_click(move |_, _, cx| {
                    if let Some(l) = live.as_ref().and_then(|l| l(cx)) { l.add_place(); }
                })).into_any_element()
            }
            Section::Projects => row.child(Push::new("project-new", "New Project").small().on_click(cx.listener(|_, _, _, cx| cx.emit(BrowserEvent::NewProject))))
                .when(self.signed_in, |r| r.child(Push::new("sign-out", "Sign Out").small().on_click(cx.listener(|this, _, _, cx| this.sign_out(cx)))))
                .into_any_element(),
            Section::Tracks => {
                let (any_hidden, any_sel) = { let d = self.doc.read(cx); (!d.hidden.is_empty(), !d.selected_tracks().is_empty()) };
                let (doc, doc2) = (self.doc.clone(), self.doc.clone());
                row.child(
                    Push::new("tracks-show-all", "Show All").small().disabled(!any_hidden).on_click(move |_, _, cx| {
                        doc.update(cx, |d, cx| { let all: Vec<String> = d.hidden.iter().cloned().collect(); d.hide_tracks(&all, false, cx); });
                    }),
                )
                // Every track but the selected ones (and the groups they sit in) hides, for this person.
                .child(Push::new("tracks-show-sel", "Only Selected").small().disabled(!any_sel).on_click(move |_, _, cx| {
                    doc2.update(cx, |d, cx| { let keep = d.selected_tracks(); d.show_only(&keep, cx); });
                }))
                .into_any_element()
            }
            Section::Recordings => row.child(
                Seg::new("rec-filter", match self.rec { Rec::All => "all", Rec::Jams => "jams", Rec::Takes => "takes" }).small()
                    .item("all", "All").item("jams", "Jams").item("takes", "Takes")
                    .on_change(cx.listener_fn(|this: &mut Self, v: &SharedString, cx| {
                        this.rec = match v.as_ref() { "jams" => Rec::Jams, "takes" => Rec::Takes, _ => Rec::All };
                        cx.notify();
                    })),
            ).into_any_element(),
            _ => row.into_any_element(),
        }
    }
}

/// `cx.listener` for kit callbacks that take a value and no event.
trait ListenerFn<V> {
    fn listener_fn<T: 'static>(&self, f: impl Fn(&mut V, &T, &mut Context<V>) + 'static) -> impl Fn(&T, &mut Window, &mut App) + 'static;
}
impl<V: 'static> ListenerFn<V> for Context<'_, V> {
    fn listener_fn<T: 'static>(&self, f: impl Fn(&mut V, &T, &mut Context<V>) + 'static) -> impl Fn(&T, &mut Window, &mut App) + 'static {
        let view = self.entity().downgrade();
        move |v: &T, _: &mut Window, cx: &mut App| {
            view.update(cx, |this, cx| f(this, v, cx)).ok();
        }
    }
}

impl Render for BrowserPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let searching = !self.query.trim().is_empty();
        let rows = self.rows(cx);
        let (song_counts, head): (Vec<(Section, usize, String)>, String) = {
            let doc = self.doc.read(cx);
            let lib = self.lib.read(cx);
            let (hidden, returns) = (doc.hidden.len(), doc.song.returns.len());
            (
                SECTIONS.iter().map(|&s| { let n = count(s, &doc.song, lib); (s, n, count_text(s, n, hidden, returns, lib.app)) }).collect(),
                if searching { format!("Results for “{}”", self.query.trim()) } else if let Some(i) = self.coll { self.colls.name(i) } else { self.section.name().to_string() },
            )
        };
        let coll_counts: Vec<(usize, usize, String)> = {
            let store = editor_core::presets::Store::load();
            (0..editor_core::presets::COLLECTIONS.len())
                .map(|i| (i, self.colls.count(i) + store.entries.iter().filter(|e| e.colors & (1 << i) != 0).count(), self.colls.name(i)))
                .collect()
        };
        let colls_folded = self.colls_folded.unwrap_or_else(|| coll_counts.iter().all(|c| c.1 == 0));
        let app = self.lib.read(cx).app;
        let scanning = self.lib.read(cx).scanning;
        let n_plugins = self.lib.read(cx).plugins.len();
        let selected = self.selected.clone();
        let picked = self.picked.clone();
        let sec_over = self.sec_over.clone();
        let view = cx.entity().downgrade();
        let empty = rows.is_empty();
        let empty_line = self.empty_line(cx);
        let demo_here = self.section == Section::Project && self.coll.is_none() && self.doc.read(cx).song.clips.is_empty();
        let bar = self.preview_bar(&rows, cx);
        let menu = self.menu_layer(cx);
        // uniform_list draws every row at one height: with second lines, headers take that height too.
        let tall = rows.iter().any(|r| r.sub.is_some());
        let open_keys = self.lib.read(cx).place_open.clone();

        div()
            .id("browser")
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::c(theme::FILL_1))
            .border_r_1()
            .border_color(theme::c(theme::EDGE))
            .text_color(theme::c(theme::FG))
            .text_size(px(theme::T_BASE))
            .children(menu)
            // Search, level with the ruler.
            .child(div().flex().items_center().h(px(theme::H_RULER)).px(theme::sp(2.)).flex_none().child(self.search.clone()))
            // Sections.
            .child(
                // Two columns, as the web's: Projects and Project Audio, Tracks and Sections, Plug-ins and Places.
                div().flex().flex_wrap().gap_y(theme::sp(0.25)).px(theme::sp(2.)).py(theme::sp(1.5)).flex_none().children(song_counts.into_iter().map(|(s, n, shown)| {
                    let on = !searching && self.coll.is_none() && s == self.section;
                    // Searching, a section with nothing found greys its icon.
                    let none = searching && n == 0;
                    div()
                        .id(s.name())
                        .w(gpui::relative(0.5))
                        .flex()
                        .items_center()
                        .gap(theme::sp(2.))
                        .h(px(theme::H_CTL))
                        .px(theme::sp(2.))
                        .rounded(px(theme::R2))
                        .when(on, |d| d.bg(theme::c(theme::FILL_3)).text_color(theme::c(theme::WHITE)).font_weight(FontWeight::MEDIUM))
                        .when(!on, |d| d.hover(|st| st.bg(theme::ca(theme::WHITE, 0.06))))
                        .text_size(px(theme::T_SM))
                        .child(crate::kit::icon::glyph(s.icon(), 16).text_color(theme::c(if none { theme::FILL_4 } else { theme::ACCENT })))
                        .child(div().flex_1().child(s.name()))
                        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(if on { theme::FG_2 } else { theme::FG_3 })).child(shown))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_section(s, cx)))
                })),
            )
                        // Collections, as Live's: five colors, a click shows what is in one.
            // Folds away so a short window keeps room for the list (folded while no collection holds anything).
            .child(div().flex().flex_col().gap_y(theme::sp(0.25)).px(theme::sp(2.)).pb(theme::sp(1.5)).flex_none()
                .child(div().id("collections-fold").h(theme::sp(6.)).px(theme::sp(1.)).flex().items_center().gap(theme::sp(1.)).cursor_pointer()
                    .text_size(px(theme::T_XS)).font_weight(FontWeight::MEDIUM).text_color(theme::c(theme::FG_3)).hover(|s| s.text_color(theme::c(theme::FG)))
                    .child(crate::kit::icon::glyph(crate::kit::icon::Icon::Chevron, 16).text_color(theme::c(theme::FG_3))
                        .when(colls_folded, |g| g.with_transformation(gpui::Transformation::rotate(gpui::radians(-std::f32::consts::FRAC_PI_2)))))
                    .child("Collections")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.colls_folded = Some(!colls_folded);
                        crate::prefs::set("browserCollectionsFolded", (!colls_folded).into());
                        cx.notify();
                    })))
                .children(coll_counts.into_iter().filter(|_| !colls_folded).map(|(i, n, name)| {
                    let on = !searching && self.coll == Some(i);
                    div()
                        .id(("collection", i))
                        .flex().items_center().gap(theme::sp(2.)).h(px(theme::H_CTL)).px(theme::sp(2.)).rounded(px(theme::R2)).text_size(px(theme::T_SM))
                        .when(on, |d| d.bg(theme::c(theme::FILL_3)).text_color(theme::c(theme::WHITE)).font_weight(FontWeight::MEDIUM))
                        .when(!on, |d| d.hover(|st| st.bg(theme::ca(theme::WHITE, 0.06))))
                        .child(div().w(theme::sp(4.)).flex().justify_center().child(div().size(theme::sp(2.)).rounded(px(theme::R1)).bg(theme::c(COLLECTION_COLORS[i]))))
                        .child(div().flex_1().child(name))
                        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(if on { theme::FG_2 } else { theme::FG_3 })).child(if n > 0 { n.to_string() } else { String::new() }))
                        .on_click(cx.listener(move |this, _, _, cx| { this.coll = Some(i); this.selected = None; cx.notify(); }))
                })))
            .child(div().h(px(theme::LINE_W)).flex_none().bg(theme::c(theme::EDGE)))
            // What the list shows, and its buttons.
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::sp(2.))
                    .min_h(theme::sp(9.))
                    .px(theme::sp(3.))
                    .flex_none()
                    .child(div().flex_1().text_size(px(theme::T_XS)).font_weight(FontWeight::MEDIUM).text_color(theme::c(theme::FG_2)).child(head))
                    .when(!searching && self.coll.is_none(), |d| d.child(self.head_buttons(cx))),
            )
            .when(!searching && self.coll.is_none() && self.section == Section::Sections && !empty, |d| {
                d.child(div().px(theme::sp(3.)).pb(theme::sp(1.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                    .child("Click a section to go there. Drag one above or below another to move it with every track's clips and automation; Option-drag to copy it."))
            })
            .when_some((!searching && self.coll.is_none()).then(|| hint(self.section)).flatten(), |d, h| {
                d.child(div().px(theme::sp(3.)).pb(theme::sp(1.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(h))
            })
            .when(!searching && self.coll.is_none() && self.section == Section::Plugins, |d| {
                d.child(
                    div().flex().items_center().gap(theme::sp(2.)).px(theme::sp(3.)).pb(theme::sp(1.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                        .child(div().size(theme::sp(2.)).rounded_full().bg(theme::c(if app { theme::LEVEL } else { theme::FILL_4 })))
                        .child(if app {
                            format!("Plug-ins ready · {n_plugins} plug-ins{}", if scanning { ", looking for more…" } else { "" })
                        } else {
                            "The Togeda app isn't connected".to_string()
                        }),
                )
            })
            .child(if empty {
                div()
                    .flex_1()
                    .px(theme::sp(4.))
                    .py(theme::sp(2.))
                    .text_size(px(theme::T_XS))
                    .text_color(theme::c(theme::FG_3))
                    .child(if searching { "Nothing found.".to_string() } else if self.coll.is_some() { "Nothing in this collection yet. Right-click a plug-in to add it.".to_string() } else { empty_line })
                    .when(demo_here && !searching, |d| d.child(div().pt(theme::sp(2.)).child(Push::new("demo", "Load Demo Song").on_click(cx.listener(|_, _, _, cx| cx.emit(BrowserEvent::LoadDemo))))))
                    .into_any_element()
            } else {
                uniform_list("browser-list", rows.len(), move |range, _, _| {
                    range
                        .map(|i| {
                            let it = rows[i].clone();
                            if let Some(g) = &it.group {
                                return div().px(theme::sp(2.)).when(tall, |d| d.h(px(theme::H_BAR)).flex().flex_col().justify_end()).child(GroupRow::new(i, g.clone(), true).count(it.right.clone().unwrap_or_default())).into_any_element();
                            }
                            let is_project = matches!(it.what, What::Project(_));
                            let is_picked = matches!(&it.what, What::Project(f) if picked.contains(f));
                            let mut r = ListRow::new(i, it.title.clone()).indent(it.indent).dim(it.dim).selected(is_picked || selected.as_deref() == Some(it.key.as_str()));
                            if let Some(s) = &it.sub { r = r.sub(s.clone()); }
                            if let Some(s) = &it.right { if !s.is_empty() { r = r.right(s.clone()); } }
                            if let Some(c) = it.color { r = r.color(c); }
                            // Places' folders show whether they are open, and files read as sounds.
                            match &it.what {
                                What::Folder { .. } => r = r.glyph(if open_keys.contains(&it.key) { "▾" } else { "▸" }),
                                What::PlaceFile { .. } | What::LibFile(_) => r = r.glyph("∿"),
                                _ => {}
                            }
                            // A track's tickbox: shown or hidden, for this person only (Browser.tsx `shown`).
                            if let What::Track(id) = &it.what {
                                let (v7, id, on) = (view.clone(), id.clone(), !it.dim);
                                r = r.leading(div().flex_none().on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                    .child(crate::kit::Checkbox::new(SharedString::from(format!("show-{id}")), "", on)
                                        .name(format!("Show {}", it.title))
                                        .info(format!("{}: untick to hide it, for you only", it.title))
                                        .on_toggle(move |on, _, cx| { let id = id.clone(); v7.update(cx, |this, cx| this.doc.update(cx, |d, cx| d.hide_tracks(&[id], !on, cx))).ok(); })));
                            }
                            let track_id = if let What::Track(id) = &it.what { Some(id.clone()) } else { None };
                            let v8 = view.clone();
                            let short = tall && it.sub.is_none();
                            let (v1, v2, v3, a, b, c) = (view.clone(), view.clone(), view.clone(), it.clone(), it.clone(), it.clone());
                            // A plug-in drags onto the device chain (Add Plug-in at the drop).
                            let drag = match &it.what { What::Plugin(id) => Some(super::devices::PluginDrag { id: id.clone(), name: it.title.to_string() }), _ => None };
                            // A Project Audio file drags onto the timeline.
                            let file = match &it.what {
                                What::File(h) => Some(FileDrag { hash: h.clone(), name: it.title.to_string(), from: FileFrom::Project }),
                                What::PlaceFile { place, path, name } => Some(FileDrag { hash: String::new(), name: name.clone(), from: FileFrom::Place { place: place.clone(), path: path.clone() } }),
                                What::LibFile(f) => Some(FileDrag { hash: f.hash.clone(), name: f.name.clone(), from: FileFrom::Library(f.clone()) }),
                                _ => None,
                            };
                            // A section drags above or below another (its key is the marker's id).
                            let sec = match &it.what { What::Section(_) => it.key.strip_prefix("s:").map(|k| SectionDrag { key: k.to_string(), name: it.title.to_string() }), _ => None };
                            let mark = sec.as_ref().and_then(|s| sec_over.as_ref().filter(|o| o.0 == s.key).map(|o| o.1));
                            let (v5, v6) = (view.clone(), view.clone());
                            let plugin_id = if let What::Plugin(id) = &it.what { Some(id.clone()) } else { None };
                            let v4 = view.clone();
                            crate::info::tip(div().id(i), it.info())
                                .px(theme::sp(2.))
                                // uniform_list measures one row for all: a one-line row keeps a two-line row's height.
                                .when(short, |d| d.h(px(theme::H_BAR)).pt(theme::sp(1.5)))
                                .when_some(plugin_id, |d, id| d.on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
                                    let (id, at) = (id.clone(), ev.position);
                                    v4.update(cx, |this, cx| this.collections_menu(&id, at, window, cx)).ok();
                                }))
                                .when_some(drag, |d, p| d.on_drag(p, |p: &super::devices::PluginDrag, _, _, cx| cx.new(|_| super::devices::DragGhost(p.name.clone()))))
                                .when_some(file, |d, f| d.on_drag(f, |f: &FileDrag, _, _, cx| cx.new(|_| super::devices::DragGhost(f.name.clone()))))
                                .when_some(sec, |d, s| {
                                    let key = s.key.clone();
                                    let k2 = key.clone();
                                    d.on_drag(s, |s: &SectionDrag, _, _, cx| cx.new(|_| super::devices::DragGhost(s.name.clone())))
                                        // Over a row: the drop goes above it in its top half, below it in its bottom half.
                                        .on_drag_move::<SectionDrag>(move |ev, _, cx| {
                                            let (b, at) = (ev.bounds, ev.event.position);
                                            let over = b.contains(&at).then(|| (key.clone(), at.y > b.origin.y + b.size.height / 2.0));
                                            v5.update(cx, |this, cx| {
                                                let was_ours = this.sec_over.as_ref().is_some_and(|o| o.0 == key);
                                                if (over.is_some() || was_ours) && this.sec_over != over { this.sec_over = over; cx.notify(); }
                                            }).ok();
                                        })
                                        .on_drop(move |d: &SectionDrag, window, cx| {
                                            let copy = window.modifiers().alt;
                                            let (onto, from) = (k2.clone(), d.key.clone());
                                            v6.update(cx, |this, cx| {
                                                let after = this.sec_over.take().filter(|o| o.0 == onto).is_some_and(|o| o.1);
                                                cx.emit(BrowserEvent::MoveSection { key: from, onto, after, copy });
                                                cx.notify();
                                            }).ok();
                                        })
                                })
                                // The drop mark: 1 px of the accent above or below the row.
                                .when_some(mark, |d, after| d.relative().child(div().absolute().left_0().right_0().h(px(theme::LINE_W)).bg(theme::c(theme::ACCENT))
                                    .when(after, |m| m.bottom_0()).when(!after, |m| m.top_0())))
                                // A track's menu: Hide or Show Track, Show Only This Track, Show All Tracks.
                                .when_some(track_id, |d, id| d.on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
                                    let (id, at) = (id.clone(), ev.position);
                                    v8.update(cx, |this, cx| this.track_menu(&id, at, window, cx)).ok();
                                }))
                                // A project's own menu (right-click), Mac menu in the Mac app.
                                .when(is_project, |d| d.on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
                                    v3.update(cx, |this, cx| { this.selected = Some(c.key.clone()); this.project_menu(&c, ev.position, window, cx); cx.notify(); }).ok();
                                }))
                                .child(
                                    r.on_click(move |ev, _, cx| {
                                        v1.update(cx, |this, cx| {
                                            this.selected = Some(a.key.clone());
                                            // A click opens a project (Cmd or Shift picks it); the Trash's rows only select.
                                            this.click_project(&a, ev, cx);
                                            this.click_row(&a, cx);
                                            cx.notify();
                                        }).ok();
                                    })
                                    .on_double(move |_, _, cx| {
                                        // A project and the Trash's last line already acted on the click.
                                        if !matches!(b.what, What::Project(_) | What::EmptyTrash | What::Folder { .. }) { v2.update(cx, |this, cx| this.activate(&b, cx)).ok(); }
                                    }),
                                )
                                .into_any_element()
                        })
                        .collect()
                })
                .flex_1()
                .into_any_element()
            })
            .child(bar)
    }
}

impl BrowserPanel {
    /// What the list says with no rows: My Library's state, Places without the app, else the section's line.
    fn empty_line(&self, cx: &App) -> String {
        use super::state::MyLibrary;
        let lib = self.lib.read(cx);
        match self.section {
            Section::Library => match &lib.my_library {
                MyLibrary::Failed(why) => why.clone(),
                MyLibrary::Loading | MyLibrary::NotLoaded => "Loading…".into(),
                MyLibrary::Got(_) => editor_core::browse::LIBRARY_EMPTY.into(),
            },
            Section::Places if self.live.as_ref().is_none_or(|l| l(cx).is_none()) => "Places work once the Togeda app is running.".into(),
            s => empty_text(s).into(),
        }
    }

    /// The preview bar at the panel's foot (web Browser.tsx PreviewBar): play or stop, what plays (or what a click
    /// would play), how far it is, and Preview on Click.
    fn preview_bar(&self, rows: &[Item], cx: &mut Context<Self>) -> gpui::AnyElement {
        use crate::kit::icon;
        let target = self.selected.as_ref().and_then(|k| rows.iter().find(|r| &r.key == k)).filter(|r| Self::sound_of(&r.what).is_some()).cloned();
        let now = super::now_ms();
        let line = editor_core::browse::bar_line(self.playing.as_ref(), target.as_ref().map(|t| t.title.as_str()), self.preview_on);
        let progress = self.playing.as_ref().map_or(0.0, |p| p.progress(now)) as f32;
        let playing = self.playing.is_some();
        let has_target = target.is_some();
        let on = self.preview_on;
        let (v1, v2) = (cx.entity().downgrade(), cx.entity().downgrade());
        let square = |id: &'static str, name: &'static str| div().id(id).role(gpui::Role::Button).aria_label(name).size(px(theme::H_CTL)).flex_none().flex().items_center().justify_center().rounded(px(theme::R2)).cursor_pointer();
        // Preview on Click: the headphones, lit blue while on (web PreviewBar).
        let phones = crate::info::tip(square("preview-on-click", "Preview on Click"), if on { "Preview on click is on" } else { "Preview on click is off" })
            .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
            .when(on, |d| d.bg(theme::ca(theme::ACCENT, 0.15)))
            .when(!on, |d| d.hover(|s| s.bg(theme::ca(theme::WHITE, 0.06))))
            .child(icon::glyph(icon::Icon::Headphones, 16).text_color(theme::c(if on { theme::ACCENT } else { theme::FG_2 })))
            .on_click(move |_, _, cx| {
                v1.update(cx, |this, cx| {
                    this.preview_on = !this.preview_on;
                    editor_core::browse::set_preview_on(this.preview_on);
                    if !this.preview_on { this.stop_preview(cx); }
                    cx.notify();
                }).ok();
            });
        let play = crate::info::tip(square("preview-play", if playing { "Stop Preview" } else { "Play Preview" }), if playing { "Stop Preview" } else { "Play Preview: plays the picked file or clip, for you only" }).bg(theme::c(theme::FILL_2))
            .child(icon::glyph(if playing { icon::Icon::StopSm } else { icon::Icon::PlaySm }, 16).text_color(theme::c(theme::FG)))
            .when(!playing && !has_target, |b| b.opacity(0.4))
            .when(playing || has_target, |b| b.on_click(move |_, _, cx| {
                v2.update(cx, |this, cx| { if this.playing.is_some() { this.stop_preview(cx); } else if let Some(t) = target.clone() { this.preview(&t, cx); } }).ok();
            }));
        div()
            .id("preview-bar")
            .flex_none()
            .flex()
            .items_center()
            .gap(theme::sp(2.))
            .px(theme::sp(2.5))
            .py(theme::sp(2.))
            .bg(theme::c(theme::FILL_2))
            .border_t_1()
            .border_color(theme::c(theme::EDGE))
            .child(phones)
            .child(play)
            .child(div().flex_1().min_w_0().flex().flex_col().gap(theme::sp(1.))
                .child(div().text_size(px(theme::T_XS)).text_color(theme::c(if playing || has_target { theme::FG } else { theme::FG_2 })).child(line))
                .child(div().h(theme::sp(0.5)).w_full().rounded(px(theme::R1)).bg(theme::c(theme::FILL_2))
                    .child(div().h_full().w(gpui::relative(progress)).bg(theme::c(theme::FG)))))
            .into_any_element()
    }
}

/// The line under a section's name that says what it holds and how to use it (web Browser.tsx `hint`).
fn hint(s: Section) -> Option<&'static str> {
    match s {
        Section::Library => Some(editor_core::browse::LIBRARY_HINT),
        Section::Places => Some("Folders on this computer. Only you see them. Files you drag into the project are uploaded and shared with everyone in it."),
        Section::Project => Some("Click a file to hear it. Drag it onto a track, or onto empty space for a new track."),
        _ => None,
    }
}

/// The app's own sentence from its error ("the app said <code>: The Togeda app can't …"), else `fallback`.
fn app_words(e: &str, fallback: &str) -> String {
    e.split_once("the app said ").and_then(|(_, r)| r.split_once(": ")).map(|(_, m)| m.trim().to_string()).filter(|m| !m.is_empty()).unwrap_or_else(|| fallback.to_string())
}

/// Where files fetched for the timeline or a preview wait before going into Audio Files (or the app's store).
pub fn scratch_dir() -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    std::env::temp_dir().join(format!("togeda-browser-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)))
}

fn empty_text(s: Section) -> &'static str {
    match s {
        Section::Projects => "No projects in Music › Togeda yet.",
        Section::Project => "No audio in this project yet. Drop files on the timeline to add them.",
        Section::Tracks => "No tracks.",
        Section::Sections => "No sections. Add one from the ruler's menu.",
        Section::Recordings => "No recordings yet. Jams from the Session app and takes you record land here.",
        Section::Plugins => "No plug-ins found yet.",
        Section::Library => editor_core::browse::LIBRARY_EMPTY,
        Section::Places => "Pin a folder of samples or stems to drag from it.",
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    /// A Sections or Tracks row acts on one click (the old browser): the playhead goes to the section, the timeline
    /// shows the track.
    #[gpui::test]
    fn a_click_on_a_section_or_track_row_goes_there(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        let lib = cx.new(|_| Library::default());
        let seen = std::rc::Rc::new(std::cell::RefCell::new(vec![]));
        let s = seen.clone();
        let _sub = cx.update(|cx| cx.subscribe(&doc, move |_, ev: &super::super::DocEvent, _| match ev {
            super::super::DocEvent::Go { tick } => s.borrow_mut().push(format!("go {tick}")),
            super::super::DocEvent::RevealTrack(id) => s.borrow_mut().push(format!("reveal {id}")),
            _ => {}
        }));
        let (view, cx) = cx.add_window_view(|_, cx| BrowserPanel::new(doc.clone(), lib, cx));
        view.update(cx, |b, cx| {
            b.click_row(&item("s:a", "Verse", What::Section(1920.0)), cx);
            b.click_row(&item("t:t1", "Drums", What::Track("t1".into())), cx);
        });
        cx.run_until_parked();
        assert_eq!(*seen.borrow(), vec!["go 1920".to_string(), "reveal t1".to_string()]);
    }

    #[test]
    fn lengths_and_matches() {
        assert_eq!(fmt_length(48000.0 * 65.0, 48000.0), "1:05");
        assert_eq!(fmt_length(48000.0 * 4.2, 48000.0), "0:04.2");
        assert!(matches("Kick Drum 01", "drum kick"));
        assert!(!matches("Kick Drum 01", "snare"));
    }

    #[test]
    fn projects_list_pins_first_and_trash_last() {
        let entry = |n: &str, at: f64| ProjectEntry { name: n.into(), file: format!("/m/{n}/{n}.togeda").into(), at, alternatives: vec![] };
        let mut lib = Library { projects: vec![entry("New", 3.0), entry("Old", 2.0), entry("Gone", 1.0)], ..Default::default() };
        lib.marks.pin(&lib.projects[1].file.clone(), true);
        lib.marks.trash(&lib.projects[2].file.clone(), true, 5.0);
        let song = project::edit::Editor::new(loro::LoroDoc::new(), None, "t", project::edit::Env::real()).song();
        let v = items(Section::Projects, &song, "New", &lib, &BTreeSet::new(), false, 10.0);
        let titles: Vec<&str> = v.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, vec!["", "Old", "", "New", "", "Gone", "Empty Trash…"]);
        let groups: Vec<&str> = v.iter().filter_map(|i| i.group.as_deref()).collect();
        assert_eq!(groups, vec!["Pinned", "My Projects", "Trash"]);
        assert_eq!(v[3].sub.as_deref(), Some("Open now"));
        assert_eq!(count(Section::Projects, &song, &lib), 2);
    }

    #[test]
    fn plug_ins_list_racks_first_and_presets_under_their_plug_in() {
        use editor_core::presets::{plugin_key, Entry};
        let pd = |id: &str, name: &str, format: &str| applink::msg::PluginDesc { id: id.into(), format: format.into(), name: name.into(), vendor: "Apple".into(), version: "1".into(), category: "Effect".into(), tags: None };
        let entry = |id: &str, kind: &str, name: &str, plugins: Vec<(&str, &str)>| Entry {
            id: id.into(), kind: kind.into(), name: name.into(),
            plugin: (kind == "plugin").then(|| plugin_key("Apple", plugins[0].0)),
            plugins: plugins.iter().map(|(n, f)| (n.to_string(), "Apple".to_string(), f.to_string())).collect(),
            colors: 0, updated_at: 0.0, body: project::edit::presets::PresetBody { v: 1, slots: vec![], rack: None },
        };
        let plugins = vec![pd("a", "AUDelay", "au"), pd("b", "AUReverb", "au")];
        let none = plugin_rows(&plugins, &[]);
        assert_eq!(none[1].what, What::Note, "no racks yet: a line says how to make one");
        let presets = vec![
            entry("r1", "rack", "Space", vec![("AUDelay", "au"), ("AUReverb", "au")]),
            entry("r2", "rack", "Gone", vec![("Pro-Q 4", "au")]),
            entry("p1", "plugin", "Slap", vec![("AUDelay", "au")]),
            entry("p2", "plugin", "Slap VST", vec![("AUDelay", "vst3")]),
        ];
        let v = plugin_rows(&plugins, &presets);
        let titles: Vec<&str> = v.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["", "Space", "Gone", "", "AUDelay", "Slap", "AUReverb"]);
        assert_eq!(v[1].sub.as_deref(), Some("AUDelay · AUReverb"));
        assert!(v[2].dim && v[2].sub.as_deref() == Some("Pro-Q 4 · 1 not installed"));
        assert_eq!((v[5].indent, &v[5].what), (2, &What::Preset("p1".into())), "a preset sits under its plug-in, in its format only");
    }
}
