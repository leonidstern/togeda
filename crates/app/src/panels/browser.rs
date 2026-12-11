//! The browser panel left of the arrangement, as Bitwig's Browser Panel with Live's small words (Leo 2026-12-03, the
//! Bitwig sketch on the browser panel page, "font size smaller like in live (everywhere to fit)"; before it Live 12's
//! sidebar of names, and Bitwig's icon row before that): a row of source icons on top (Projects, Sections, My Library,
//! Plug-ins, then the five Collections as color squares), the search under it, and a head line naming what the list
//! shows. A plug-in list has Bitwig's filter column beside it (Kind, Category, Maker, Format: All and each choice
//! counted; a click narrows, again shows all) and lists one line a plug-in by name with its maker on the right. A
//! selected plug-in's maker, kind, categories and formats show at the foot. A plug-in's › opens its sounds in the
//! list under one line, "‹ Diva" and where they come from (Library, Its Presets, Mine); one dragged onto a track or
//! double-clicked adds the plug-in with that sound. No Project Audio, Tracks, Recordings or Places (Leo 2026-12-02,
//! removed). Typing in search shows every source's matches, the source icons greying those with none.
//! A section drags above
//! or below another in the Sections list to move its time there, Option-drag to copy it (timeline_sections.rs).
//! My Library lists the account's files (`GET /v1/library`, signed in). A click on one of its files previews it to
//! this person only
//! (the preview bar at the foot, shown in My Library and inside a plug-in: Preview on Click, play or stop, what plays); a double-click adds it to the selected
//! track at the playhead, and it drags onto the timeline (timeline_import.rs fetches it first). The rows' logic is editor_core::browse.
use super::state::{Doc, Library, ProjectEntry};
use crate::kit::{theme, FieldEvent, GroupRow, ListRow, Push, TextField};
use gpui::{
    App, Context, Entity, Subscription, Window, div, prelude::*, px,
};
use editor_core::plugin_filters::{self as pf, Filters, Which};
use editor_core::surf::{Item as Sound, Src};
use project::Song;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section { Projects, Sections, Library, Plugins }

pub const SECTIONS: [Section; 4] = [Section::Projects, Section::Sections, Section::Library, Section::Plugins];

impl Section {
    pub fn name(self) -> &'static str {
        match self {
            Section::Projects => "Projects",
            Section::Sections => "Sections",
            Section::Library => "My Library",
            Section::Plugins => "Plug-ins",
        }
    }
    /// Its 1 px line icon in the source row.
    fn icon(self) -> crate::kit::icon::Icon {
        use crate::kit::icon::Icon;
        match self {
            Section::Projects => Icon::Projects,
            Section::Sections => Icon::Section,
            Section::Library => Icon::Library,
            Section::Plugins => Icon::Plug,
        }
    }
}

/// One line of the list, built from the song and the library (plain data, so it can be tested without a window).
/// What the open kit menu (Linux, tests) is for.
#[derive(Clone)]
enum MenuOn { Project(std::path::PathBuf), Collection(usize), PluginsSource, Plugin(String) }

/// A Spectrasonics product's patches as the app read them (folder, name), once per product for the app's life.
#[derive(Clone, Debug)]
enum Listed { Loading, Ready(std::rc::Rc<Vec<(String, String)>>), Failed(String) }
/// A plug-in's built-in presets (AU factory presets, VST3 programs): from the computer's cache, else read from the
/// plug-in, opened once on its own (a print copy, never heard) while the list waits.
#[derive(Clone)]
enum Builtins { Reading, Ready(std::rc::Rc<Vec<pf::PresetFile>>), Failed(String) }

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
    /// A header's rows show (Live's folders); always true on other rows.
    pub open: bool,
}

impl Item {
    /// What a click, double-click or drag does with this row, for the info bar (web Browser.tsx row data-info).
    pub fn info(&self) -> String {
        let head = [Some(self.title.clone()), self.sub.clone(), self.right.clone()].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        let tail = match &self.what {
            What::Project(_) => ". Click to open this project.",
            What::Section(_) => ". Click to go there; drag it above or below another section to move it in the project, Option-drag to copy it.",
            What::Header => "",
            What::LibFile(_) => ". Drag it onto a track, or double-click to add it to the selected track.",
            What::Plugin(_) => ". Drag it onto a track, or double-click to add it to the selected track; › shows its sounds.",
            What::Preset(_) => ". Drag it onto a track, or double-click to add it to the selected track.",
            What::Sound { .. } => ". Drag it onto a track, or double-click to add the plug-in with this sound to the selected track.",
            What::EmptyTrash => ": deletes every project in the Trash for good.",
            What::Note => "",
            What::NewDevice => ": double-click or drag it onto a track for a blank device; describe what it should do and Claude builds it.",
        };
        format!("{head}{tail}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Header,
    Project(std::path::PathBuf),
    Section(f64),
    Plugin(String),
    /// A saved rack or plug-in preset (editor_core::presets), by id.
    Preset(String),
    /// One of a plug-in's sounds inside its row: a library patch or one of its preset files.
    Sound { plugin: String, sound: Sound },
    /// A line that only says something (no rack presets yet).
    Note,
    /// A file of My Library.
    LibFile(editor_core::browse::LibraryFile),
    /// Projects' "Empty Trash…" line.
    EmptyTrash,
    /// Devices' New Device… line: a blank device card on the selected track that asks Claude to build one.
    NewDevice,
}

/// The Plug-ins section (web Browser.tsx pluginItems, rackItems): the saved racks on top (Live's browser keeps racks
/// with their devices; `racks` false leaves them out, as a filter does), then the plug-ins by maker, one line each.
/// The person's presets for a plug-in are inside its row (Mine). A rack whose plug-ins aren't all here is dimmed and
/// says so.
pub fn plugin_rows(plugins: &[applink::msg::PluginDesc], presets: &[editor_core::presets::Entry], racks: bool) -> Vec<Item> {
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
    let mut v = vec![];
    if racks {
        let racks: Vec<&editor_core::presets::Entry> = presets.iter().filter(|e| e.is_rack()).collect();
        // Only when there are some (Leo 2026-12-03, declutter): how to make one is in the guide.
        if !racks.is_empty() {
            v.push(header("rk", "Racks", racks.len()));
            v.extend(racks.iter().map(|e| preset(e, 1)));
        }
    }
    // One line a plug-in (Leo 2026-12-03, "some stuff like this" on AU/VST3 twins): its AU on a Mac, else VST3,
    // else CLAP; the Format filter picks another. By name with the maker on the right (Bitwig's results list; the
    // filter column's Maker narrows to one).
    let mut list: Vec<&applink::msg::PluginDesc> = plugins.iter().collect();
    list.sort_by_key(|p| (pf::twin_key(p), format_rank(&p.format)));
    list.dedup_by(|b, a| pf::twin_key(a) == pf::twin_key(b));
    list.sort_by_key(|p| (p.name.trim().to_lowercase(), pf::twin_key(p).0));
    for p in list {
        let mut it = item(format!("pl:{}", p.id), &p.name, What::Plugin(p.id.clone()));
        // The maker on the right where both fit on the line; else the name keeps the line whole (no word broken) and
        // the maker is in the info bar and the details at the foot.
        let maker = pf::vendor_of(p);
        if p.name.chars().count() + maker.chars().count() <= LINE_CHARS { it.right = Some(maker); }
        v.push(it);
    }
    v
}

/// The person's saved presets of single plug-ins that `q` finds: the search lists them, the plug-in list keeps them
/// inside each plug-in's row (Mine).
fn single_presets(q: &str) -> Vec<Item> {
    editor_core::presets::Store::load().entries.iter().filter(|e| !e.is_rack() && matches(&e.name, q)).map(|e| {
        let mut it = item(format!("pr:{}", e.id), &e.name, What::Preset(e.id.clone()));
        it.right = Some("Preset".into());
        it
    }).collect()
}

/// Which of a plug-in's formats the list shows when it is here more than once.
/// Devices with none kept yet.
pub const DEVICES_EMPTY: &str = "Describe an effect or a sound and Claude builds it as a device.";

fn format_rank(format: &str) -> u8 {
    match format.to_ascii_lowercase().as_str() { "au" => 0, "vst3" => 1, "clap" => 2, _ => 3 }
}

/// Folders that start closed (Leo 2026-12-03, "make everything collapsed at once"): a plug-in list's makers, Racks and
/// a collection's Presets. Projects' groups and search results start open.
fn starts_closed(key: &str) -> bool { key == "rk" || key == "g:saved" }

fn item(key: impl Into<String>, title: impl Into<String>, what: What) -> Item {
    Item { key: key.into(), group: None, title: title.into(), sub: None, right: None, color: None, indent: 0, dim: false, what, open: true }
}
fn header(key: impl Into<String>, title: impl Into<String>, count: usize) -> Item {
    Item { group: Some(title.into()), right: Some(count.to_string()), ..item(key, "", What::Header) }
}

/// When, in a few letters for a list's right edge: "now", "5 min", "2 h", "1 d", "12 d".
pub fn short_ago(ms: f64, now: f64) -> String {
    let s = ((now - ms) / 1000.0).max(0.0);
    if s < 60.0 { "now".into() } else if s < 3600.0 { format!("{} min", (s / 60.0) as i64) } else if s < 86400.0 { format!("{} h", (s / 3600.0) as i64) } else { format!("{} d", (s / 86400.0) as i64) }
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

pub fn items(section: Section, song: &Song, open_name: &str, lib: &Library, now: f64) -> Vec<Item> {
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
                    // One line (Leo 2026-12-03, "list should be much smaller"): "Open", else when it was last edited.
                    it.right = Some(if p.name == open_name { "Open".to_string() } else { short_ago(p.at, now) });
                    v.push(it);
                }
            }
            if !trash.is_empty() {
                v.push(header("g:trash", "Trash", trash.len()));
                for p in trash {
                    let mut it = item(format!("t:{}", p.file.display()), &p.name, What::Project(p.file.clone()));
                    it.right = Some(short_ago(lib.marks.trashed.get(&p.file).copied().unwrap_or(p.at), now));
                    it.dim = true;
                    v.push(it);
                }
                let mut it = item("t:empty", "Empty Trash…", What::EmptyTrash);
                it.dim = true;
                v.push(it);
            }
            v
        }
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
                    // R5: the section's color as the row's bar, as on the ruler (timeline_sections.rs).
                    it.color = m.and_then(|m| m.color).map(|c| project::PALETTE[(c as i64).rem_euclid(12) as usize]);
                    let note = crate::sections::note_text(m.and_then(|m| m.about.as_deref()), m.is_some_and(|m| m.no_agent));
                    if !note.is_empty() { it.sub = Some(note); }
                    it
                })
                .collect()
        }
        Section::Plugins => plugin_rows(&lib.plugins, &editor_core::presets::Store::load().entries, true),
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
    }
}

/// The sidebar's width (Live 12's browser sidebar, names only); the results take the rest of `theme::W_BROWSER`, so
/// the timeline keeps its room.
pub const W_SIDEBAR: f32 = 104.0;
/// How many 11 px characters a plug-in line holds beside the filter column, name and maker together.
const LINE_CHARS: usize = 18; // 11 pt words (Leo 2026-12-08): 20 at 10 pt
/// The collections' colors (red, orange, yellow, green, blue), here, in the Add Plug-in list and the Save sheet: track
/// colors (clay, sand, mustard, sage, steel blue), so they match the clips in the theme in use (Leo 2026-12-07, "match
/// these to track colors"). An empty one is drawn at full color too; its words say it is empty.
pub(crate) const COLLECTION_COLORS: [u32; 5] = [theme::TRACK[1], theme::TRACK[0], theme::TRACK[2], theme::TRACK[4], theme::TRACK[6]];

/// The number beside a section (web Browser.tsx sectionCount): Plug-ins once the app has listed them, the others
/// only when there are some.
pub fn count_text(section: Section, n: usize, app: bool) -> String {
    match section {
        Section::Plugins if !app => String::new(),
        Section::Plugins => n.to_string(),
        _ if n == 0 => String::new(),
        _ => n.to_string(),
    }
}

fn count(section: Section, song: &Song, lib: &Library) -> usize {
    match section {
        Section::Projects => lib.projects.iter().filter(|p| !lib.marks.in_trash(&p.file)).count(),
        Section::Sections => song.sections.len(),
        Section::Library => match &lib.my_library { super::state::MyLibrary::Got(f) => f.len(), _ => 0 },
        // As the list shows them: one a plug-in, whatever its formats.
        Section::Plugins => lib.plugins.iter().map(|p| (p.vendor.as_str(), p.name.trim().to_lowercase())).collect::<std::collections::HashSet<_>>().len(),
    }
}

/// A file being dragged onto the timeline, fetched first (`from`); `hash` is My Library's.
#[derive(Clone, Debug)]
pub struct FileDrag { pub hash: String, pub name: String, pub from: FileFrom }
/// Where a dragged or added file comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum FileFrom {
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
    /// A My Library file: on the selected track at the playhead, else a new track (fetched first).
    AddFetched { name: String, from: FileFrom },
    AddPlugin(String),
    /// A plug-in with one of its sounds (from inside its row): on the selected track, the sound put in once it plays.
    AddPluginSound { id: String, sound: Sound },
    /// A saved rack or plug-in preset: onto the selected track's chain, at the end.
    AddPreset(String),
    /// A line for the status bar (a preview or a folder that didn't work).
    Say(String),
    /// Projects' New Project button.
    NewProject,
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
    /// The placing strip's Cancel, or Esc in an empty search: the "+" or Swap… stops waiting for a plug-in.
    CancelPick,
}

impl gpui::EventEmitter<BrowserEvent> for BrowserPanel {}

pub struct BrowserPanel {
    doc: Entity<Doc>,
    lib: Entity<Library>,
    search: Entity<TextField>,
    query: String,
    section: Section,
    selected: Option<String>,
    /// A collection on show instead of the section (Live's Collections under the sections).
    coll: Option<usize>,
    colls: editor_core::collections::Collections,
    /// A collection being renamed in the sidebar: which, and its name field.
    renaming: Option<(usize, Entity<TextField>)>,
    /// Projects Cmd or Shift-clicked, for Move to Trash on several; a plain click clears them.
    picked: Vec<std::path::PathBuf>,
    /// The open right-click menu: where, and on which project, collection or plug-in.
    menu: Option<(gpui::Point<gpui::Pixels>, MenuOn)>,
    /// A section dragged over another in the list: that one's id and whether the drop goes below it.
    sec_over: Option<(String, bool)>,
    /// The app (previews, the account for My Library), when connected.
    live: Option<super::audio::LiveOf>,
    /// The preview that plays, and Preview on Click.
    playing: Option<editor_core::browse::Playing>,
    preview_on: bool,
    /// Waveforms of sounds heard, by row key, for the preview bar's line (Live's preview waveform); the last few.
    peaks: Vec<(String, std::rc::Rc<Vec<u8>>)>,
    /// The preview bar's line is held: a drag moves playback along it (Live's preview scrub).
    seeking: bool,
    /// Signed in to the account (Projects' Sign Out), once the app has said.
    signed_in: bool,
    /// The plug-in filters (Vendor, Category, Format; the column shows no Kind).
    filters: Filters,
    /// The plug-in whose sounds the list shows instead (by id), and from which source.
    inside: Option<(String, Src)>,
    /// Library lists by product, and preset files by plug-in id, read when first shown.
    lib_lists: std::collections::HashMap<String, Listed>,
    files: std::collections::HashMap<String, std::rc::Rc<Vec<pf::PresetFile>>>,
    /// The maker's own preset files (FabFilter, Valhalla, SSL, Eventide, UADx) by "vendor/name": every format takes them.
    vendor: std::collections::HashMap<String, std::rc::Rc<Vec<pf::PresetFile>>>,
    builtins: std::collections::HashMap<String, Builtins>,
    /// Folders the person opened or closed against how they start (`starts_closed`), by header key.
    flipped: std::collections::HashSet<String>,
    /// The list's rows have their own heights (a long name wraps), so a `list`, not `uniform_list`; `list_keys` is
    /// what it was last set up for.
    list: gpui::ListState,
    list_keys: Vec<String>,
    /// Each row's words that set its height (title, sub, right), so a row whose words change is measured again.
    list_words: Vec<u64>,
    /// A "+" or Swap… waits for a plug-in (Leo 2026-12-07, "like in bitwig, from browser panel not dropdown"): where
    /// it goes, in the strip at the top ("Insert on Bass before Pro-Q 3"); a double-click or Return puts it there.
    placing: Option<String>,
    /// The search takes the keyboard when the panel next draws (a pick just started).
    focus_search: bool,
    _subs: Vec<Subscription>,
}

impl BrowserPanel {
    pub fn new(doc: Entity<Doc>, lib: Entity<Library>, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| { let mut f = TextField::new("Search", cx).light(); f.lead_icon = Some(crate::kit::icon::Icon::Search); f });
        let subs = vec![
            cx.observe(&doc, |_, _, cx| cx.notify()),
            cx.observe(&lib, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |this: &mut Self, _, ev: &FieldEvent, cx| {
                match ev {
                    FieldEvent::Changed(q) => this.query = q.clone(),
                    // Esc: a search goes first, then a waiting pick.
                    FieldEvent::Cancel if this.query.is_empty() && this.placing.is_some() => cx.emit(BrowserEvent::CancelPick),
                    FieldEvent::Cancel => {
                        this.query.clear();
                        this.search.update(cx, |f, cx| f.set_text("", cx));
                    }
                    // Return while a pick waits: the first plug-in (or sound, or preset) in the list goes there.
                    FieldEvent::Submit(_) if this.placing.is_some() => {
                        let first = this.rows(cx).into_iter().find(|r| matches!(r.what, What::Plugin(_) | What::Sound { .. } | What::Preset(_)));
                        if let Some(it) = first { this.activate(&it, cx); }
                    }
                    FieldEvent::Submit(_) => {}
                }
                cx.notify();
            }),
        ];
        BrowserPanel { doc, lib, search, query: String::new(), section: Section::Plugins, selected: None, coll: None, colls: editor_core::collections::Collections::load(), picked: vec![], renaming: None, menu: None, sec_over: None,
            live: None, playing: None, preview_on: editor_core::browse::preview_on(), peaks: vec![], seeking: false, signed_in: false, filters: Filters::default(), inside: None,
            lib_lists: Default::default(), files: Default::default(), vendor: Default::default(), builtins: Default::default(), flipped: Default::default(),
            list: gpui::ListState::new(0, gpui::ListAlignment::Top, theme::sp(50.)), list_keys: vec![], list_words: vec![], placing: None, focus_search: false, _subs: subs }
    }
    /// A "+" or Swap… waits for a plug-in (`words` say where it goes), or stopped waiting (None). Starting shows the
    /// plug-ins with an empty search that takes the keyboard; the filters and collections stay as the person left them.
    pub fn set_placing(&mut self, words: Option<String>, cx: &mut Context<Self>) {
        if words == self.placing { return; }
        let start = self.placing.is_none() && words.is_some();
        self.placing = words;
        if start {
            if self.coll.is_none() && self.section != Section::Plugins { self.set_section(Section::Plugins, cx); }
            self.inside = None;
            self.query.clear();
            self.search.update(cx, |f, cx| f.set_text("", cx));
            self.focus_search = true;
        }
        cx.notify();
    }
    pub fn placing(&self) -> Option<&str> { self.placing.as_deref() }
    /// Search in Browser (Live's and Logic's Cmd+F): the search box takes the keyboard at the next frame.
    pub fn focus_search_box(&mut self, cx: &mut Context<Self>) { self.focus_search = true; cx.notify(); }
    /// While a pick waits, the list's head line says where it goes, with Cancel (Bitwig's insert header in its
    /// browser). It takes the head line's place at its height, so nothing under it moves (Leo 2026-12-10, "add this
    /// cancel somehow without pushing"); a place too long for the line ends in "…", the info bar names it whole.
    fn placing_line(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        use crate::kit::glyph::Fit;
        let words = self.placing.clone()?;
        Some(crate::info::tip(div().id("placing"), words.clone()).role(gpui::Role::Status).aria_label(gpui::SharedString::from(words.clone()))
            .flex().flex_none().items_center().gap(theme::sp(2.)).min_h(px(theme::H_CTL_SM)).pl(theme::sp(3.)).pr(theme::sp(1.))
            .bg(theme::c(theme::ACCENT_WASH))
            .child(div().flex_1().name_line().text_color(theme::c(theme::FG)).child(words))
            .child(Self::placing_cancel(cx))
            .into_any_element())
    }
    fn placing_cancel(cx: &mut Context<Self>) -> Push {
        Push::new("placing-cancel", "Cancel").small().on_click(cx.listener(|_, _, _, cx| cx.emit(BrowserEvent::CancelPick)))
    }
    /// The app link, for previews and My Library.
    pub fn with_live(mut self, live: super::audio::LiveOf) -> Self { self.live = Some(live); self }
    pub fn library(&self) -> Entity<Library> { self.lib.clone() }
    pub fn section(&self) -> Section { self.section }
    pub fn set_section(&mut self, s: Section, cx: &mut Context<Self>) {
        self.section = s;
        self.coll = None;
        self.inside = None;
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
            self.lib.update(cx, |l, cx| { l.my_library = MyLibrary::Failed(super::audio::needs_engine("My Library")); cx.notify() });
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

    // ---------- Preview ----------

    /// What a row previews, if it is a sound.
    fn sound_of(what: &What) -> Option<editor_core::browse::Sound> {
        use editor_core::browse::Sound;
        match what {
            What::LibFile(f) => Some(Sound::Hash(f.hash.clone())),
            _ => None,
        }
    }
    /// Plays a row to this person only (a second click on the one playing stops it), on the next beat while the
    /// project plays. A library file is fetched and kept by the app first.
    pub fn preview(&mut self, it: &Item, cx: &mut Context<Self>) {
        if self.playing.as_ref().is_some_and(|p| p.key == it.key) { return self.stop_preview(cx); }
        self.preview_from(it, 0.0, cx);
    }
    /// A press or drag on the preview bar's line at `at` (0..1): what plays jumps there; else the picked file plays
    /// from there (Live's preview waveform). A drag only moves what plays.
    fn seek_to(&mut self, at: f64, target: Option<&Item>, start: bool, cx: &mut Context<Self>) {
        if let Some(p) = self.playing.as_mut().filter(|p| p.secs > 0.0) {
            p.seek(at, super::now_ms());
            if let Some(l) = self.live.as_ref().and_then(|l| l(cx)) { l.preview_seek(at); }
            cx.notify();
        } else if start && self.playing.is_none() && let Some(t) = target {
            self.preview_from(t, at, cx);
        }
    }
    /// A preview playing `at` (0..1) through a made-up minute-long mix with a waveform, for shots (no engine there).
    pub fn shot_preview(&mut self, title: &str, at: f64, cx: &mut Context<Self>) {
        let peaks: Vec<u8> = (0..400).map(|i| { let x = i as f64; (60.0 + 120.0 * (x / 23.0).sin().abs() * (0.6 + 0.4 * (x / 7.0).cos().abs()) + if i % 25 < 2 { 60.0 } else { 0.0 }).min(255.0) as u8 }).collect();
        self.keep_peaks("shots:preview", peaks);
        self.playing = Some(editor_core::browse::Playing { key: "shots:preview".into(), title: title.into(), at_ms: super::now_ms(), delay_s: 0.0, secs: 60.0, from_s: at.clamp(0.0, 1.0) * 60.0 });
        cx.notify();
    }
    /// 0..1 through what plays (shots' `expect:`).
    pub fn preview_progress(&self) -> Option<f64> { self.playing.as_ref().map(|p| p.progress(super::now_ms())) }
    /// The waveform kept for row `key`, if it was heard.
    fn peaks_of(&self, key: &str) -> Option<std::rc::Rc<Vec<u8>>> { self.peaks.iter().find(|(k, _)| k == key).map(|(_, p)| p.clone()) }
    fn keep_peaks(&mut self, key: &str, peaks: Vec<u8>) {
        if peaks.is_empty() { return; }
        self.peaks.retain(|(k, _)| k != key);
        self.peaks.push((key.to_string(), std::rc::Rc::new(peaks)));
        if self.peaks.len() > 32 { self.peaks.remove(0); }
    }
    fn preview_from(&mut self, it: &Item, at: f64, cx: &mut Context<Self>) {
        use editor_core::browse::{Playing, Sound};
        let Some(mut sound) = Self::sound_of(&it.what) else { return };
        let Some(live) = self.live.as_ref().and_then(|l| l(cx)) else { return self.say(&super::audio::needs_engine("Preview"), cx) };
        let (key, title, lib_file) = (it.key.clone(), it.title.clone(), if let What::LibFile(f) = &it.what { Some(f.clone()) } else { None });
        self.playing = Some(Playing { key: key.clone(), title: title.clone(), at_ms: super::now_ms(), delay_s: 0.0, secs: 0.0, from_s: 0.0 });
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
                        let path = editor_core::browse::library_file(&api, &sync::Edge::new(site.media.clone()), &f2, &dir, &super::state::Library::project_roots()).await?;
                        let bytes = std::fs::read(&path)?;
                        l2.media.import(&f2.name, 48000, &bytes, Some(&f2.hash), true).await?;
                        anyhow::Ok(())
                    }).await;
                    if !matches!(got, Ok(Ok(()))) {
                        // Says why (Leo 2026-12-04: "Couldn't load MIX 0006 …mp3" alone told nothing).
                        let why = match got { Ok(Err(e)) => e.to_string(), Err(e) => e.to_string(), Ok(Ok(())) => String::new() };
                        let _ = this.update(cx, |this, cx| { if this.playing.as_ref().is_some_and(|p| p.key == key) { this.playing = None; } this.say(&format!("Couldn't load {}: {why}", f.name), cx); });
                        return;
                    }
                }
                sound = Sound::Hash(f.hash.clone());
            }
            let got = live.clone().preview(sound, at).await;
            let _ = this.update(cx, |this, cx| {
                if !this.playing.as_ref().is_some_and(|p| p.key == key) { return; } // another one or Stop since
                match got {
                    Ok(heard) => {
                        this.keep_peaks(&key, heard.peaks);
                        let (secs, delay_s) = (heard.secs, heard.delay_s);
                        this.playing = Some(Playing { key, title, at_ms: super::now_ms(), delay_s, secs, from_s: at.clamp(0.0, 1.0) * secs });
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
        let v = self.all_rows(cx);
        self.fold(v)
    }
    /// Whether folder `key` shows its rows.
    fn group_open(&self, key: &str) -> bool { starts_closed(key) == self.flipped.contains(key) }
    /// Leaves out the rows of closed folders (a header's rows run to the next header).
    fn fold(&self, v: Vec<Item>) -> Vec<Item> {
        let mut out = Vec::with_capacity(v.len());
        // A closed folder hides the rows after it up to the next header, or up to the first row less indented than
        // its own rows (Racks' presets are indented; the plug-ins after them are not).
        let mut shut = false;
        let mut depth: Option<u8> = None;
        for mut it in v {
            if it.what == What::Header {
                it.open = self.group_open(&it.key);
                shut = !it.open;
                depth = None;
                out.push(it);
                continue;
            }
            let d = *depth.get_or_insert(it.indent);
            if it.indent < d { shut = false; }
            if !shut { out.push(it); }
        }
        out
    }
    /// Opens or closes folder `key` where it is, the list keeping its place.
    pub fn toggle_group(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.flipped.remove(key) { self.flipped.insert(key.to_string()); }
        cx.notify();
    }
    fn all_rows(&self, cx: &App) -> Vec<Item> {
        if self.inside.is_some() { return self.inside_rows(cx); }
        let doc = self.doc.read(cx);
        let lib = self.lib.read(cx);
        let now = super::now_ms();
        if self.query.trim().is_empty() {
            let mut v = if let Some(i) = self.coll { self.collection_rows(i, lib) } else if self.section == Section::Plugins {
                let kept: Vec<applink::msg::PluginDesc> = pf::share_tags(&lib.plugins).into_iter().filter(|p| self.filters.keeps(p)).collect();
                let mut v = plugin_rows(&kept, &editor_core::presets::Store::load().entries, !self.filters.any());
                // New Device… first on the whole list (Live's blank Max Audio Effect); My Devices sit among the plug-ins
                // by name. No Kind filter (Leo 2026-12-08, "remove kind").
                if !self.filters.any() { v.insert(0, item("new-device", "New Device…", What::NewDevice)); }
                v
            } else {
                items(self.section, &doc.song, doc.name(), lib, now)
            };
            // A plug-in's collections as Bitwig's dots: the first one's color square.
            for it in v.iter_mut() {
                if let What::Plugin(id) = &it.what && let Some(p) = lib.plugins.iter().find(|p| &p.id == id) {
                    it.color = (0..editor_core::presets::COLLECTIONS.len()).find(|&i| self.colls.has(&p.vendor, &p.name, i)).map(|i| COLLECTION_COLORS[i]);
                }
            }
            return v;
        }
        let mut v = vec![];
        for s in SECTIONS {
            let found: Vec<Item> = items(s, &doc.song, doc.name(), lib, now)
                .into_iter()
                .map(|i| self.in_picked_format(i, lib))
                .filter(|i| i.what != What::Header && matches(&i.title, &self.query))
                .map(|mut i| { i.indent = 0; i })
                .chain(if s == Section::Plugins { single_presets(&self.query) } else { vec![] })
                .collect();
            if !found.is_empty() {
                v.push(header(format!("r:{}", s.name()), s.name(), found.len()));
                v.extend(found);
            }
        }
        v
    }

    /// A plug-in's line as the Format picked in the filter column, when it's here in that format (the search keeps
    /// the pick); anything else as it is.
    fn in_picked_format(&self, mut it: Item, lib: &Library) -> Item {
        let (What::Plugin(id), Some(f)) = (&it.what, self.filters.format.as_deref()) else { return it };
        let Some(p) = lib.plugins.iter().find(|p| &p.id == id) else { return it };
        if let Some(t) = lib.plugins.iter().find(|q| q.format.eq_ignore_ascii_case(f) && pf::twin_key(q) == pf::twin_key(p)) {
            it.key = format!("pl:{}", t.id);
            it.what = What::Plugin(t.id.clone());
        }
        it
    }
    /// What collection `i` holds: its plug-ins (those the app has found and the filters keep), by maker, then the
    /// presets saved into it.
    fn collection_rows(&self, i: usize, lib: &Library) -> Vec<Item> {
        let kept: Vec<applink::msg::PluginDesc> = pf::share_tags(&lib.plugins).into_iter().filter(|p| self.colls.has(&p.vendor, &p.name, i) && self.filters.keeps(p)).collect();
        let mut v = plugin_rows(&kept, &[], false);
        let saved: Vec<Item> = editor_core::presets::Store::load().entries.iter().filter(|e| e.colors & (1 << i) != 0).map(|e| {
            let mut it = item(format!("pr:{}", e.id), &e.name, What::Preset(e.id.clone()));
            it.right = Some(if e.is_rack() { "Rack".to_string() } else { "Preset".to_string() });
            it.indent = 1;
            it
        }).collect();
        if !saved.is_empty() {
            v.push(header("g:saved", "Presets", saved.len()));
            v.extend(saved);
        }
        v
    }

    // ---------- Inside a plug-in's row (Bitwig's Show Presets) ----------

    fn can_library(&self, cx: &App) -> bool {
        self.live.as_ref().and_then(|l| l(cx)).is_some_and(|l| l.client.hello().can.iter().any(|c| c == "library"))
    }
    fn plugin(&self, id: &str, cx: &App) -> Option<applink::msg::PluginDesc> { self.lib.read(cx).plugins.iter().find(|p| p.id == id).cloned() }
    /// `p` and the same plug-in in its other formats (one line in the list), `p` first.
    fn twins(&self, p: &applink::msg::PluginDesc, cx: &App) -> Vec<applink::msg::PluginDesc> {
        let mut v = vec![p.clone()];
        v.extend(self.lib.read(cx).plugins.iter().filter(|q| q.id != p.id && q.vendor == p.vendor && q.name.trim().eq_ignore_ascii_case(p.name.trim())).cloned());
        v
    }
    /// The sources inside plug-in `p`: Library for a Spectrasonics product the app can read, then Its Presets and Mine.
    fn sources(&self, p: &applink::msg::PluginDesc, cx: &App) -> Vec<Src> {
        let mut v = vec![];
        if editor_core::surf::product_for(&p.vendor, &p.name, &p.format, self.can_library(cx)).is_some() { v.push(Src::Lib); }
        v.extend([Src::Own, Src::Mine]);
        v
    }
    /// The plug-in's sounds in the list (its › on the row).
    pub fn open_inside(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(p) = self.plugin(id, cx) else { return };
        let src = self.sources(&p, cx)[0];
        self.inside = Some((id.to_string(), src));
        self.selected = None;
        self.query.clear();
        self.search.update(cx, |f, cx| f.set_text("", cx));
        self.load_source(&p, src, cx);
        cx.notify();
    }
    /// Guide pictures: a filter picked, and a plug-in's preset files as if read from disk.
    #[cfg(feature = "shots")]
    pub fn show_for_picture(&mut self, filter: Option<(Which, &str)>, files: Option<(&str, Vec<pf::PresetFile>)>, cx: &mut Context<Self>) {
        if let Some((w, v)) = filter { self.filters.set(w, Some(v)); }
        if let Some((id, f)) = files {
            let (built, files): (Vec<_>, Vec<_>) = f.into_iter().partition(|x| x.builtin);
            self.builtins.insert(id.to_string(), Builtins::Ready(std::rc::Rc::new(built)));
            self.files.insert(id.to_string(), std::rc::Rc::new(files));
        }
        cx.notify();
    }
    /// Guide pictures: plug-ins put in collections (vendor, name, collection) and collection `show` on show.
    #[cfg(feature = "shots")]
    pub fn collections_for_picture(&mut self, members: &[(&str, &str, usize)], show: usize, cx: &mut Context<Self>) {
        self.colls = Default::default();
        for (v, n, i) in members { self.colls.toggle(v, n, Some(*i)); }
        self.coll = Some(show);
        cx.notify();
    }
    /// Lab pictures: words typed in the search field.
    #[cfg(feature = "shots")]
    pub fn search_for_picture(&mut self, q: &str, cx: &mut Context<Self>) {
        self.query = q.to_string();
        self.search.update(cx, |f, cx| f.set_text(q, cx));
        cx.notify();
    }
    /// For a picture: the row titled `title` selected, as a click leaves it.
    pub fn select_for_picture(&mut self, title: &str, cx: &mut Context<Self>) {
        self.selected = self.rows(cx).into_iter().find(|r| r.group.is_none() && r.title == title).map(|r| r.key);
        cx.notify();
    }
    /// Shows collection `i` in the list (a click on its name in the sidebar, or Space on it).
    pub fn show_collection(&mut self, i: usize, cx: &mut Context<Self>) {
        self.coll = Some(i); self.inside = None; self.selected = None; cx.notify();
    }

    pub fn close_inside(&mut self, cx: &mut Context<Self>) {
        let Some((id, _)) = self.inside.take() else { return };
        self.selected = Some(format!("pl:{id}"));
        self.query.clear();
        self.search.update(cx, |f, cx| f.set_text("", cx));
        cx.notify();
    }
    fn set_source(&mut self, src: Src, cx: &mut Context<Self>) {
        let Some((id, _)) = self.inside.clone() else { return };
        let Some(p) = self.plugin(&id, cx) else { return };
        self.inside = Some((id, src));
        self.selected = None;
        self.load_source(&p, src, cx);
        cx.notify();
    }
    /// Reads a source's list the first time: preset files from disk, a library through the app.
    fn load_source(&mut self, p: &applink::msg::PluginDesc, src: Src, cx: &mut Context<Self>) {
        match src {
            // Its twins' files too (the list shows one line for AU and VST3): a .vstpreset is the VST3's.
            Src::Own => {
                // The maker's own files fit every format: kept apart, listed once with the line's own format.
                self.vendor.entry(format!("{}/{}", p.vendor, p.name)).or_insert_with(|| std::rc::Rc::new(pf::vendor_files(p)));
                for t in self.twins(p, cx) {
                    self.files.entry(t.id.clone()).or_insert_with(|| std::rc::Rc::new(pf::preset_files(&t)));
                    self.load_builtins(t, cx);
                }
            }
            Src::Lib => {
                let Some(product) = editor_core::surf::product_for(&p.vendor, &p.name, &p.format, self.can_library(cx)) else { return };
                if matches!(self.lib_lists.get(product), Some(Listed::Loading | Listed::Ready(_))) { return; }
                let Some(live) = self.live.as_ref().and_then(|l| l(cx)) else { return };
                self.lib_lists.insert(product.to_string(), Listed::Loading);
                let c = live.client.clone();
                cx.spawn(async move |this, cx| {
                    let got = live.on_runtime(async move { c.library(product).await }).await;
                    let next = match got { Ok(Ok(l)) => Listed::Ready(std::rc::Rc::new(l)), Ok(Err(e)) => Listed::Failed(e.to_string()), Err(e) => Listed::Failed(e.to_string()) };
                    let _ = this.update(cx, |b, cx| { b.lib_lists.insert(product.to_string(), next); cx.notify(); });
                }).detach();
            }
            Src::Mine | Src::Claude => {}
        }
    }
    /// A plug-in's built-in presets: the computer's cache when the app has read them before, else the plug-in is opened
    /// once on its own in the app (a print copy: its own helper, never heard) and asked, then let go.
    fn load_builtins(&mut self, t: applink::msg::PluginDesc, cx: &mut Context<Self>) {
        if matches!(self.builtins.get(&t.id), Some(Builtins::Reading | Builtins::Ready(_))) { return; }
        if let Some(l) = pf::builtin_presets(&t.id) { self.builtins.insert(t.id, Builtins::Ready(std::rc::Rc::new(l))); return; }
        let Some(live) = self.live.as_ref().and_then(|l| l(cx)) else { return };
        self.builtins.insert(t.id.clone(), Builtins::Reading);
        cx.spawn(async move |this, cx| {
            let got: Result<Vec<pf::PresetFile>, String> = match live.load_print_plugin(&t.name, &t.id, None, Default::default()) {
                Err(e) => Err(e),
                Ok(print) => {
                    let since = std::time::Instant::now();
                    let ready = loop {
                        match live.print_ready(&print) {
                            Some(r) => break r,
                            None if since.elapsed() > std::time::Duration::from_secs(60) => break Err(format!("{} took too long to start.", t.name)),
                            None => cx.background_executor().timer(std::time::Duration::from_millis(50)).await,
                        }
                    };
                    let out = match ready {
                        Err(e) => Err(e),
                        Ok(()) => {
                            let (c, id) = (live.client.clone(), print.clone());
                            match live.on_runtime(async move { c.plugin_presets(&id, "p").await }).await {
                                Ok(Ok(l)) => Ok(pf::builtin_of(&l.into_iter().map(|e| (e.name, e.folder, e.file)).collect::<Vec<_>>())),
                                Ok(Err(e)) => Err(e.to_string()),
                                Err(e) => Err(e.to_string()),
                            }
                        }
                    };
                    live.unload_print(&print);
                    out
                }
            };
            let _ = this.update(cx, |b, cx| {
                b.builtins.insert(t.id.clone(), match got { Ok(l) => Builtins::Ready(std::rc::Rc::new(l)), Err(e) => Builtins::Failed(e) });
                cx.notify();
            });
        }).detach();
    }
    /// The rows inside the open plug-in, those the search matches.
    fn inside_rows(&self, cx: &App) -> Vec<Item> {
        let Some((id, src)) = self.inside.clone() else { return vec![] };
        let Some(p) = self.plugin(&id, cx) else { return vec![] };
        let q = self.query.trim().to_string();
        let ok = |name: &str, folder: &str| q.is_empty() || matches(&format!("{name} {folder}"), &q);
        let words = |f: &str| f.split('/').filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" › ");
        let twins = self.twins(&p, cx);
        let sound_of = |plugin: &str, key: String, name: &str, folder: &str, s: Sound| {
            let mut it = item(key, name, What::Sound { plugin: plugin.to_string(), sound: s });
            if !folder.is_empty() { it.right = Some(words(folder)); }
            it
        };
        let sound = |key: String, name: &str, folder: &str, s: Sound| {
            let mut it = item(key, name, What::Sound { plugin: id.clone(), sound: s });
            if !folder.is_empty() { it.right = Some(words(folder)); }
            it
        };
        match src {
            // Its built-in presets first (once: an AU's factory presets and its VST3 twin's programs are mostly the same
            // names), then each file, adding the format it belongs to (an .aupreset the AU, a .vstpreset the VST3).
            Src::Own => {
                let mut seen = std::collections::HashSet::new();
                let mut rows = vec![];
                for t in &twins {
                    let Some(Builtins::Ready(l)) = self.builtins.get(&t.id) else { continue };
                    for f in l.iter() {
                        if !seen.insert((f.folder.clone(), f.name.clone())) || !ok(&f.name, &f.folder) { continue; }
                        // Keyed by folder and name, so a selection stays put as the twins' lists come in.
                        let mut it = sound_of(&t.id, format!("bi:{:?}:{:?}", f.folder, f.name), &f.name, &f.folder, Sound::Own { name: f.name.clone(), folder: f.folder.clone(), at: 0, builtin: true });
                        if f.folder.is_empty() { it.right = Some("Built-in".into()); }
                        rows.push(it);
                    }
                }
                rows.extend(twins.iter().flat_map(|t| self.files.get(&t.id).map(|l| l.iter().enumerate().filter(|(_, f)| ok(&f.name, &f.folder))
                    .map(|(i, f)| sound_of(&t.id, format!("own:{}:{i}", t.id), &f.name, &f.folder, Sound::Own { name: f.name.clone(), folder: f.folder.clone(), at: 0, builtin: false })).collect::<Vec<_>>()).unwrap_or_default()));
                if let (Some(first), Some(l)) = (twins.first(), self.vendor.get(&format!("{}/{}", p.vendor, p.name))) {
                    rows.extend(l.iter().enumerate().filter(|(_, f)| ok(&f.name, &f.folder))
                        .map(|(i, f)| sound_of(&first.id, format!("mk:{i}"), &f.name, &f.folder, Sound::Own { name: f.name.clone(), folder: f.folder.clone(), at: 0, builtin: false })));
                }
                rows
            }
            Src::Lib => {
                let product = editor_core::surf::product_for(&p.vendor, &p.name, &p.format, self.can_library(cx));
                match product.and_then(|x| self.lib_lists.get(x)) {
                    Some(Listed::Ready(l)) => l.iter().enumerate().filter(|(_, (f, n))| ok(n, f))
                        .map(|(i, (f, n))| sound(format!("lib:{i}"), n, f, Sound::Lib { name: n.clone(), folder: f.clone() })).collect(),
                    _ => vec![],
                }
            }
            Src::Mine | Src::Claude => {
                let k = editor_core::presets::plugin_key(&p.vendor, &p.name);
                editor_core::presets::Store::load().entries.iter()
                    .filter(|e| !e.is_rack() && e.plugin.as_deref() == Some(k.as_str()) && e.plugins.first().is_some_and(|x| twins.iter().any(|t| x.2.eq_ignore_ascii_case(&t.format))) && ok(&e.name, ""))
                    .map(|e| item(format!("pr:{}", e.id), &e.name, What::Preset(e.id.clone()))).collect()
            }
        }
    }
    /// What the list says inside a plug-in with nothing to show.
    fn inside_empty(&self, cx: &App) -> String {
        let Some((id, src)) = self.inside.clone() else { return String::new() };
        let name = self.plugin(&id, cx).map(|p| p.name).unwrap_or_default();
        if !self.query.trim().is_empty() { return "Nothing found.".into(); }
        match src {
            Src::Own => {
                let twins = self.plugin(&id, cx).map(|p| self.twins(&p, cx)).unwrap_or_default();
                let states: Vec<Option<&Builtins>> = twins.iter().map(|t| self.builtins.get(&t.id)).collect();
                if states.iter().any(|b| matches!(b, Some(Builtins::Reading))) { format!("Reading {name}'s presets…") }
                else if let Some(Some(Builtins::Failed(why))) = states.iter().find(|b| matches!(b, Some(Builtins::Failed(_)))) { format!("No preset files for {name}, and it didn't say its own: {why}") }
                else if states.iter().all(|b| b.is_none()) { format!("No preset files for {name}. Its built-in presets show here while the Togeda app runs.") }
                else { format!("{name} has no presets on this computer.") }
            }
            Src::Lib => match self.plugin(&id, cx).and_then(|p| editor_core::surf::product_for(&p.vendor, &p.name, &p.format, self.can_library(cx))).and_then(|x| self.lib_lists.get(x)) {
                Some(Listed::Failed(why)) => why.clone(),
                Some(Listed::Loading) | None => "Reading the library…".into(),
                Some(Listed::Ready(_)) => format!("{name}'s library is empty here."),
            },
            Src::Mine | Src::Claude => format!("No presets of yours for {name} yet. Save one from its card's ··· menu."),
        }
    }

    // ---------- Filters ----------

    /// A filter's menu: Any, then each choice with how many plug-ins it would show; the pick is checked.
    /// The plug-ins the filters choose among: the open collection's, else every one the app found.
    fn filterable(&self, cx: &App) -> Vec<applink::msg::PluginDesc> {
        let all = pf::share_tags(&self.lib.read(cx).plugins);
        match self.coll {
            Some(i) => all.into_iter().filter(|p| self.colls.has(&p.vendor, &p.name, i)).collect(),
            None => all,
        }
    }
    /// A collection's right-click menu (its square in the source row) (the guide's Rename Collection…).
    fn collection_menu_items(&self, i: usize, cx: &mut Context<Self>) -> Vec<crate::kit::menu::MenuItem> {
        let me = cx.entity().downgrade();
        vec![crate::kit::menu::MenuItem::new("Rename Collection…", move |window, cx| { me.update(cx, |b, cx| { b.menu = None; b.rename_collection(i, window, cx); }).ok(); })]
    }
    /// The Plug-ins source's right-click menu: Rescan Plug-ins (Audio › Rescan Plug-ins).
    fn plugins_menu_items() -> Vec<crate::kit::menu::MenuItem> {
        vec![crate::kit::menu::MenuItem::new("Rescan Plug-ins", |window, cx| window.dispatch_action(Box::new(crate::commands::RescanPlugins), cx))]
    }
    fn side_menu(&mut self, on: MenuOn, at: gpui::Point<gpui::Pixels>, _window: &mut Window, cx: &mut Context<Self>) {
        self.menu = Some((at, on));
        cx.notify();
    }
    /// The collection's name in a field in its own place: Return keeps it (empty goes back to the color's name), Esc
    /// leaves it.
    pub fn rename_collection(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        // Its name is a field in the head line, so the collection shows first.
        self.coll = Some(i);
        self.inside = None;
        let name = self.colls.name(i);
        let f = cx.new(|cx| { let mut f = TextField::new("Collection name", cx); f.inline(theme::T_XS, theme::H_CTL_XS); f.set_text(name, cx); f.select_whole(cx); f });
        self._subs.push(cx.subscribe(&f, move |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => {
                    let s = s.trim().to_string();
                    if this.colls.names.len() <= i { this.colls.names.resize(i + 1, String::new()); }
                    this.colls.names[i] = if s == editor_core::presets::COLLECTIONS[i] { String::new() } else { s };
                    this.colls.save();
                    this.renaming = None;
                }
                FieldEvent::Cancel => this.renaming = None,
                FieldEvent::Changed(_) => return,
            }
            cx.notify();
        }));
        let h = gpui::Focusable::focus_handle(f.read(cx), cx);
        window.focus(&h, cx);
        self.renaming = Some((i, f));
        cx.notify();
    }
    /// Bitwig's filter column beside a plug-in list (Leo 2026-12-03, the Bitwig sketch): Category, Maker and Format
    /// (no Kind: Leo 2026-12-08, "remove kind"), each with All and its choices counted (a filter with nothing to choose is left out). A click narrows the
    /// list to that choice, a click on it again (or All) shows all.
    fn filter_column(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let groups = self.column_groups(&self.filterable(cx));
        if groups.is_empty() { return None; }
        // Each heading is the list's head line's box, so the first sits on the row of "Plug-ins 19" beside it (Leo 2026-12-04,
        // board pin 148: "align it maybe same row").
        let label = |t: &'static str| div().px(theme::sp(1.)).min_h(px(theme::H_CTL_SM)).flex().items_center().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(t);
        let mut col = div().id("filter-column").w(px(W_SIDEBAR)).flex_none().h_full().overflow_y_scroll().pt(theme::sp(0.5)).pb(theme::sp(1.)) /* level with the list's head line and rows (pin 148) */.px(theme::sp(0.5)).relative()
            .child(div().absolute().top_0().bottom_0().right_0().child(crate::kit::line::edge(crate::kit::line::Side::Right)));
        for (g, (w, word, opts)) in groups.into_iter().enumerate() {
            let now = self.filters.shown(w);
            // 8 px after a group's last choice before the next heading (sasa's bold themes review, comment 5).
            col = col.child(label(word).when(g > 0, |d| d.mt(px(theme::SPACE_GAP))));
            let choices = std::iter::once((None, String::new())).chain(opts.into_iter().map(|(n, c)| (Some(n), c.to_string())));
            for (k, (value, count)) in choices.enumerate() {
                let on = value == now;
                let id: gpui::ElementId = (gpui::SharedString::from(format!("filter-{word}")), k).into();
                let name = value.clone().unwrap_or_else(|| "All".into());
                let pick = if on { None } else { value.clone() };
                let words = match &value { None => format!("{word}: show all"), Some(v) if on => format!("{word}: {v}. Click to show all."), Some(v) => format!("{word}: {v} · {count}. Click to show only these.") };
                let fh = crate::kit::focus::handle(&id, window, cx);
                let me = cx.entity().downgrade();
                let p2 = pick.clone();
                let press: std::rc::Rc<dyn Fn(&mut Window, &mut App)> = std::rc::Rc::new(move |_, cx| { let p = p2.clone(); me.update(cx, |b, cx| b.set_filter(w, p.as_deref(), cx)).ok(); });
                let el = crate::info::tip(div().id(id), words).role(gpui::Role::Button).aria_selected(on).aria_label(format!("{word} {name}"))
                    .flex().items_center().gap(theme::sp(1.)).min_h(px(theme::H_CTL_XS)).px(theme::sp(1.)).rounded(px(theme::R1)).cursor_pointer()
                    .text_size(px(theme::T_XS)).text_color(theme::c(if on { theme::FG } else { theme::FG_2 })) // the list's and headings' size (Leo 2026-12-04, pins 77, 87)
                    .when(on, |d| d.bg(theme::c(theme::FILL_3)))
                    .when(!on, |d| d.hover(|st| st.bg(theme::c(theme::ROW_HOVER))))
                    .child(div().flex_1().min_w_0().child(name))
                    .child(div().flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(count))
                    .on_click(cx.listener(move |b, _, _, cx| b.set_filter(w, pick.as_deref(), cx)));
                col = col.child(crate::kit::focus::control(el, &fh, window, cx, Some(press)));
            }
        }
        Some(col.into_any_element())
    }
    /// The filter column's groups: each filter with its choices counted. One choice and nothing picked is nothing to
    /// narrow (left out); a pick that nothing here has stays, counted 0, so All clears it.
    fn column_groups(&self, plugins: &[applink::msg::PluginDesc]) -> Vec<(Which, &'static str, Vec<(String, usize)>)> {
        [(Which::Category, "Category"), (Which::Vendor, "Maker"), (Which::Format, "Format")].into_iter().filter_map(|(w, word)| {
            let mut opts = self.filters.options(plugins, w);
            let now = self.filters.shown(w);
            if now.is_none() && opts.len() < 2 { return None; }
            if let Some(v) = now.filter(|v| !opts.iter().any(|o| &o.0 == v)) { opts.push((v, 0)); }
            Some((w, word, opts))
        }).collect()
    }
    /// Filter `w` set to `value` (None: all), from the filter column.
    pub fn set_filter(&mut self, w: Which, value: Option<&str>, cx: &mut Context<Self>) {
        self.filters.set(w, value);
        self.selected = None;
        cx.notify();
    }
    /// The selected plug-in's maker, kind, categories and formats for the foot (Bitwig's info at the browser's foot).
    fn details(&self, rows: &[Item], cx: &App) -> Option<(String, String)> {
        let key = self.selected.as_ref()?;
        let What::Plugin(id) = &rows.iter().find(|r| &r.key == key)?.what else { return None };
        let all = pf::share_tags(&self.lib.read(cx).plugins);
        let p = all.iter().find(|p| &p.id == id)?;
        let kind = match (pf::is_device(p), pf::is_instrument(p)) { (true, true) => "Instrument Device", (true, false) => "Device", (false, true) => "Instrument", (false, false) => "Audio Effect" };
        let mut formats: Vec<(u8, String)> = all.iter().filter(|q| pf::twin_key(q) == pf::twin_key(p)).map(|q| (format_rank(&q.format), q.format.to_uppercase())).collect();
        formats.sort();
        formats.dedup();
        let line = std::iter::once(kind.to_string()).chain(pf::categories(p)).chain(std::iter::once(formats.into_iter().map(|f| f.1).collect::<Vec<_>>().join(", "))).collect::<Vec<_>>().join(" · ");
        Some((format!("{} · {}", p.name, pf::vendor_of(p)), line))
    }
    /// Right-click on a plug-in: which collections it is in, each a click to toggle, and Remove from Collections.
    fn collections_menu(&mut self, id: &str, at: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        self.menu = Some((at, MenuOn::Plugin(id.to_string())));
        cx.notify();
    }
    fn collections_menu_items(&mut self, id: &str, cx: &mut Context<Self>) -> Vec<crate::kit::menu::MenuItem> {
        use crate::kit::menu::MenuItem;
        let Some(p) = self.lib.read(cx).plugins.iter().find(|p| p.id == id).cloned() else { return vec![] };
        let me = cx.entity().downgrade();
        let mut items: Vec<MenuItem> = (0..editor_core::presets::COLLECTIONS.len()).map(|i| {
            let (me, q) = (me.clone(), p.clone());
            MenuItem::new(format!("{}  {}", i + 1, self.colls.name(i)), move |_, cx| { me.update(cx, |b, cx| b.toggle_collection(&q.vendor, &q.name, Some(i), cx)).ok(); })
                .checked(self.colls.has(&p.vendor, &p.name, i))
        }).collect();
        items.push(MenuItem::Divider);
        let any = (0..editor_core::presets::COLLECTIONS.len()).any(|i| self.colls.has(&p.vendor, &p.name, i));
        items.push(MenuItem::new("Remove from Collections", move |_, cx| { me.update(cx, |b, cx| b.toggle_collection(&p.vendor, &p.name, None, cx)).ok(); }).disabled(!any));
        items
    }
    fn toggle_collection(&mut self, vendor: &str, name: &str, i: Option<usize>, cx: &mut Context<Self>) {
        if !self.colls.toggle(vendor, name, i) { return; }
        self.colls.save();
        cx.notify();
    }

    fn activate(&mut self, it: &Item, cx: &mut Context<Self>) {
        match &it.what {
            What::Project(p) => cx.emit(BrowserEvent::OpenProject(p.clone())),
            What::Plugin(id) => cx.emit(BrowserEvent::AddPlugin(id.clone())),
            What::Preset(id) => cx.emit(BrowserEvent::AddPreset(id.clone())),
            What::Sound { plugin, sound } => cx.emit(BrowserEvent::AddPluginSound { id: plugin.clone(), sound: sound.clone() }),
            What::LibFile(f) => cx.emit(BrowserEvent::AddFetched { name: f.name.clone(), from: FileFrom::Library(f.clone()) }),
            What::Section(tick) => self.doc.update(cx, |_, cx| cx.emit(super::DocEvent::Go { tick: *tick })),
            What::EmptyTrash => self.empty_trash(cx),
            What::NewDevice => cx.emit(BrowserEvent::AddPlugin(editor_core::devices::NEW.into())),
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

    /// A click on any other row: a section's goes there, a sound previews (Preview on Click).
    fn click_row(&mut self, it: &Item, cx: &mut Context<Self>) {
        match &it.what {
            What::Section(_) => self.activate(it, cx),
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
    fn project_menu(&mut self, it: &Item, at: gpui::Point<gpui::Pixels>, _window: &mut Window, cx: &mut Context<Self>) {
        let What::Project(f) = &it.what else { return };
        // The kit's own menu (`menu_layer`).
        self.menu = Some((at, MenuOn::Project(f.clone())));
        cx.notify();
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
    fn menu_layer(&mut self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        use gpui::{anchored, deferred};
        let (at, on) = self.menu.clone()?;
        let items = match &on {
            MenuOn::Project(f) => self.project_menu_items(f, cx),
            MenuOn::Collection(i) => self.collection_menu_items(*i, cx),
            MenuOn::PluginsSource => Self::plugins_menu_items(),
            MenuOn::Plugin(id) => self.collections_menu_items(id, cx),
        };
        let me = cx.entity().downgrade();
        let close = move |_: &mut Window, cx: &mut App| { me.update(cx, |t, cx| { t.menu = None; cx.notify(); }).ok(); };
        Some(deferred(anchored().position(at).child(div().occlude().child(crate::kit::menu::Menu::new("projects-menu", items).right_click().min_w(200.).on_close(close)))).with_priority(crate::kit::theme::Z_POP).into_any_element())
    }

    fn head_buttons(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let row = div().flex().gap(theme::sp(1.));
        match self.section {
            Section::Library => {
                let loading = self.lib.read(cx).my_library == super::state::MyLibrary::Loading;
                row.child(Push::new("library-reload", "Reload Library").small().disabled(loading).on_click(cx.listener(|this, _, _, cx| this.load_library(cx)))).into_any_element()
            }
            Section::Projects => row.child(Push::new("project-new", "New Project").small().on_click(cx.listener(|_, _, _, cx| cx.emit(BrowserEvent::NewProject))))
                .when(self.signed_in, |r| r.child(Push::new("sign-out", "Sign Out").small().on_click(cx.listener(|this, _, _, cx| this.sign_out(cx)))))
                .into_any_element(),
            _ => row.into_any_element(),
        }
    }
}

impl Render for BrowserPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.focus_search) {
            let h = gpui::Focusable::focus_handle(self.search.read(cx), cx);
            window.focus(&h, cx);
        }
        let placing = self.placing_line(cx);
        let searching = !self.query.trim().is_empty();
        let rows = self.rows(cx);
        let song_counts: Vec<(Section, usize, String)> = {
            let doc = self.doc.read(cx);
            let lib = self.lib.read(cx);
            SECTIONS.iter().map(|&s| { let n = if searching { 0 } else { count(s, &doc.song, lib) }; (s, n, count_text(s, n, lib.app)) }).collect()
        };
        // Searching: each source's matches.
        let song_counts: Vec<(Section, usize, String)> = if searching {
            song_counts.into_iter().map(|(s, _, _)| { let n = rows.iter().find(|r| r.key == format!("r:{}", s.name())).and_then(|r| r.right.as_deref()?.parse().ok()).unwrap_or(0); (s, n, if n > 0 { n.to_string() } else { String::new() }) }).collect()
        } else { song_counts };
        let plugin_list = !searching && self.inside.is_none() && (self.coll.is_some() || self.section == Section::Plugins);
        let inside = self.inside.clone().and_then(|(id, src)| self.plugin(&id, cx).map(|p| (p, src)));
        let coll_counts: Vec<(usize, usize, String)> = {
            let store = editor_core::presets::Store::load();
            (0..editor_core::presets::COLLECTIONS.len())
                .map(|i| (i, self.colls.count(i) + store.entries.iter().filter(|e| e.colors & (1 << i) != 0).count(), self.colls.name(i)))
                .collect()
        };
        let scanning = self.lib.read(cx).scanning;
        let selected = self.selected.clone();
        let picked = self.picked.clone();
        let sec_over = self.sec_over.clone();
        let view = cx.entity().downgrade();
        let empty = rows.is_empty();
        let empty_line = self.empty_line(cx);
        let bar = self.preview_bar(&rows, cx);
        let menu = self.menu_layer(cx);
        self.sync_list(&rows);

        // The preview bar shows where something can play: My Library, inside a plug-in, a list with sounds in it (a
        // search from anywhere finds them too), or while a preview plays. It stays for the whole list, so stepping
        // from a sound to a folder or a header never takes it away and moves the rows (Leo 2026-12-07, "make browser
        // not jump while surfing").
        let has_sound = rows.iter().any(|r| Self::sound_of(&r.what).is_some());
        let preview = (self.section == Section::Library && self.inside.is_none()) || self.inside.is_some() || has_sound || self.playing.is_some();
        let crumb = inside.clone().map(|(p, src)| {
            let mut sel = crate::kit::Select::new("inside-src", src.label()).small().fit().info("Where its sounds come from");
            for x in self.sources(&p, cx) { sel = sel.option(x.label(), x.label()); }
            let me = cx.entity().downgrade();
            let back_me = me.clone();
            let back_press: std::rc::Rc<dyn Fn(&mut Window, &mut App)> = std::rc::Rc::new(move |_, cx| { back_me.update(cx, |b, cx| b.close_inside(cx)).ok(); });
            let back_fh = crate::kit::focus::handle(&"inside-back".into(), window, cx);
            div().flex().items_center().gap(theme::sp(2.)).px(theme::sp(2.)).h(px(theme::H_CTL_SM)).flex_none()
                .child(crate::kit::focus::control(crate::info::tip(div().id("inside-back"), "Back to the plug-ins").role(gpui::Role::Button).aria_label("Back to Plug-ins")
                    .flex().items_center().gap(theme::sp(1.)).px(theme::sp(1.)).rounded(px(theme::R1)).cursor_pointer()
                    .hover(|st| st.bg(theme::c(theme::HOVER)))
                    .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("‹")
                    .child(div().text_color(theme::c(theme::FG)).child(p.name.clone()))
                    .on_click(cx.listener(|this, _, _, cx| this.close_inside(cx))), &back_fh, window, cx, Some(back_press)))
                .child(div().flex_1())
                .child(sel.on_change(move |v, _, cx| {
                    let pick = [Src::Lib, Src::Own, Src::Mine].into_iter().find(|x| x.label() == v.as_ref());
                    if let Some(x) = pick { me.update(cx, |b, cx| b.set_source(x, cx)).ok(); }
                }))
                .when_some(self.placing.clone(), |d, w| d.child(crate::info::tip(div().id("placing-sounds"), w.clone()).aria_label(w).child(Self::placing_cancel(cx))))
        });
        // The head line: what the list shows (a collection's name, a field while it's renamed) and its buttons.
        let head = if placing.is_some() { None } else { inside.is_none().then(|| {
            let (name, n) = if searching { ("Found".to_string(), String::new()) } else if let Some(i) = self.coll {
                (self.colls.name(i), coll_counts.get(i).map(|c| c.1).filter(|&n| n > 0).map(|n| n.to_string()).unwrap_or_default())
            } else {
                let c = song_counts.iter().find(|c| c.0 == self.section).map(|c| c.2.clone()).unwrap_or_default();
                (self.section.name().to_string(), if self.section == Section::Plugins && scanning && !c.is_empty() { format!("{c}…") } else { c })
            };
            let field = self.coll.and_then(|i| self.renaming.as_ref().filter(|r| r.0 == i)).map(|r| r.1.clone());
            div().flex().items_center().gap(theme::sp(2.)).min_h(px(theme::H_CTL_SM)).px(theme::sp(3.)).flex_none()
                .text_size(px(theme::T_XS))
                .child(match field {
                    Some(f) => div().flex_1().min_w_0().child(f).into_any_element(),
                    None => div().flex_1().min_w_0().flex().gap(theme::sp(1.5)).items_baseline()
                        .child(div().text_color(theme::c(theme::FG_2)).child(name))
                        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(n)).into_any_element(),
                })
                .when(!searching && self.coll.is_none() && matches!(self.section, Section::Library | Section::Projects), |d| d.child(self.head_buttons(cx)))
        }) };
        // Inside a plug-in's sounds the crumb is the head line: the pick's Cancel goes at its end, the place in its info text.
        let placing = if inside.is_some() { None } else { placing };
        let filters = plugin_list.then(|| self.filter_column(window, cx)).flatten();
        // No device kept yet: one sentence over New Device… (rec 1 of the device onboarding page).
        let devices_hint = (plugin_list && rows.first().is_some_and(|r| matches!(r.what, What::NewDevice)) && !self.lib.read(cx).plugins.iter().any(pf::is_device))
            .then(|| div().px(theme::sp(3.)).pb(theme::sp(1.5)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(DEVICES_EMPTY));
        // The selected plug-in's details keep their two lines on any list of plug-ins, empty while no plug-in is
        // picked, so picking one (or a rack, a header) never shortens the list under the pointer.
        let details_slot = !preview && (plugin_list || rows.iter().any(|r| matches!(r.what, What::Plugin(_))));
        let details = if details_slot { Some(self.details(&rows, cx).unwrap_or_default()) } else { None };
        // Bitwig's quick source icons, then the Collections as color squares at the row's end (the head line names
        // the open one; right-click or double-click renames it).
        let source = |id: gpui::ElementId, on: bool, words: String| crate::info::tip(div().id(id), words)
            .role(gpui::Role::Button).aria_selected(on)
            .flex_none().flex().items_center().justify_center().rounded(px(theme::R1)).cursor_pointer()
            .when(on, |d| d.bg(theme::c(theme::FILL_3)))
            .when(!on, |d| d.hover(|st| st.bg(theme::c(theme::HOVER))));
        let sources = div().flex().items_center().gap(theme::sp(0.5)).px(theme::sp(2.)).pt(theme::sp(2.)).flex_none()
            .children(song_counts.into_iter().map(|(s, n, shown)| {
                let on = !searching && self.coll.is_none() && s == self.section;
                // Searching, a source with nothing found greys its icon.
                let none = searching && n == 0;
                let words = if shown.is_empty() { s.name().to_string() } else { format!("{} · {shown}", s.name()) };
                let id: gpui::ElementId = s.name().into();
                let fh = crate::kit::focus::handle(&id, window, cx);
                let me = cx.entity().downgrade();
                let press: std::rc::Rc<dyn Fn(&mut Window, &mut App)> = std::rc::Rc::new(move |_, cx| { me.update(cx, |b, cx| b.set_section(s, cx)).ok(); });
                let el = source(id, on, format!("{words}: click to show it")).aria_label(s.name()).size(px(theme::H_CTL))
                    .child(crate::kit::icon::glyph(s.icon(), crate::kit::theme::ICON).text_color(theme::c(if none { theme::FILL_4 } else if on { theme::FG } else { theme::FG_2 })))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_section(s, cx)))
                    .when(s == Section::Plugins, |d| d.on_mouse_down(gpui::MouseButton::Right, cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| this.side_menu(MenuOn::PluginsSource, ev.position, window, cx))));
                crate::kit::focus::control(el, &fh, window, cx, Some(press))
            }))
            .child(div().flex_1())
            .children(coll_counts.into_iter().map(|(i, n, name)| {
                let on = !searching && self.coll == Some(i);
                let words = if n > 0 { format!("{name} · {n}: click to show it") } else { format!("{name}: empty. Right-click a plug-in, or press {} on one, to put it here.", i + 1) };
                let id: gpui::ElementId = ("collection", i).into();
                let fh = crate::kit::focus::handle(&id, window, cx);
                let me = cx.entity().downgrade();
                let press: std::rc::Rc<dyn Fn(&mut Window, &mut App)> = std::rc::Rc::new(move |_, cx| { me.update(cx, |b, cx| b.show_collection(i, cx)).ok(); });
                let el = source(id, on, words).aria_label(name.clone()).size(px(theme::H_CTL_SM))
                    .child(div().size(theme::sp(2.5)).rounded(px(theme::R1)).bg(theme::c(COLLECTION_COLORS[i])))
                    .on_mouse_down(gpui::MouseButton::Right, cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| this.side_menu(MenuOn::Collection(i), ev.position, window, cx)))
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                        // A double-click renames it, as the guide says.
                        if ev.click_count() >= 2 {
                            if !this.renaming.as_ref().is_some_and(|r| r.0 == i) { this.rename_collection(i, window, cx); }
                            return;
                        }
                        this.show_collection(i, cx);
                    }))
                    // F2 renames it from the keyboard.
                    .on_key_down(cx.listener(move |this, ev: &gpui::KeyDownEvent, window, cx| {
                        if ev.keystroke.key == "f2" && !this.renaming.as_ref().is_some_and(|r| r.0 == i) { cx.stop_propagation(); this.rename_collection(i, window, cx); }
                    }));
                crate::kit::focus::control(el, &fh, window, cx, Some(press))
            }));

        div()
            .id("browser")
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::c(theme::FILL_2))
            .border_r_1()
            .border_color(crate::kit::line::clear()) // no edge line (Leo 2026-12-04, "we can do without this line?")
            .text_color(theme::c(theme::FG))
            // Live's small words everywhere in the browser (Leo 2026-12-03, "font size smaller like in live"; 2026-12-04,
            // "much smaller text size pls": 10 pt).
            .text_size(px(theme::T_XS))
            .children(menu)
            .child(sources)
            .child(div().flex().items_center().px(theme::sp(2.)).py(theme::sp(1.5)).flex_none().child(self.search.clone()))
            // Lighter panels P-e (Leo 2026-12-03): debossed, not black.
            // Inset to the search box's sides: the line closes inside the panel, never dangles at its edge (Leo 2026-12-04).
            .child(div().px(theme::sp(2.)).flex_none().child(crate::kit::line::across()))
            .child(div().flex().flex_1().min_h_0()
                .children(filters)
                .child(div().flex_1().min_w_0().flex().flex_col().pt(theme::sp(0.5))
                    .children(crumb)
                    .children(placing)
                    .children(head)
                    .children(devices_hint)
            .child(if empty {
                div()
                    .flex_1()
                    .px(theme::sp(4.))
                    .py(theme::sp(2.))
                    .text_size(px(theme::T_XS))
                    .text_color(theme::c(theme::FG_3))
                    .child(if inside.is_some() { self.inside_empty(cx) } else if searching { "Nothing found.".to_string() } else if self.coll.is_some() && self.filters.any() { "No plug-in here passes the filters.".to_string() } else if self.coll.is_some() { "Nothing in this collection yet. Right-click a plug-in to add it.".to_string() } else if plugin_list && self.filters.any() { "No plug-in passes the filters.".to_string() } else { empty_line })
                    .into_any_element()
            } else {
                gpui::list(self.list.clone(), move |i, _, _| {
                            let Some(it) = rows.get(i).cloned() else { return div().into_any_element() };
                            if let Some(g) = &it.group {
                                let (v0, key) = (view.clone(), it.key.clone());
                                return div().px(theme::sp(1.)).child(GroupRow::new(i, g.clone(), it.open).compact().count(it.right.clone().unwrap_or_default())
                                    .on_toggle(move |_, _, cx| { v0.update(cx, |b, cx| b.toggle_group(&key, cx)).ok(); })).into_any_element();
                            }
                            let is_project = matches!(it.what, What::Project(_));
                            let is_picked = matches!(&it.what, What::Project(f) if picked.contains(f));
                            // Live's dense lines (Leo 2026-12-03, "list should be much smaller").
                            let mut r = ListRow::new(i, it.title.clone()).compact().indent(it.indent).dim(it.dim).selected(is_picked || selected.as_deref() == Some(it.key.as_str()));
                            if let Some(s) = &it.sub { r = r.sub(s.clone()); }
                            if let Some(s) = &it.right { if !s.is_empty() { r = r.right(s.clone()); } }
                            if let Some(c) = it.color { r = r.color(c); }
                            // A plug-in's › shows its sounds in the list (Bitwig's Show Presets).
                            if let What::Plugin(id) = &it.what {
                                let (v7, id) = (view.clone(), id.clone());
                                r = r.trailing(crate::info::tip(div().id(("sounds", i)), "Show its sounds: Library, Its Presets and Mine").role(gpui::Role::Button).aria_label("Show Sounds")
                                    .w(px(theme::H_CTL_XS)).h(px(theme::H_CTL_XS)).flex().items_center().justify_center().rounded(px(theme::R1)).cursor_pointer()
                                    .text_color(theme::c(theme::FG_2)).hover(|st| st.bg(theme::c(theme::HOVER)).text_color(theme::c(theme::FG)))
                                    .child("›")
                                    .on_click(move |_, _, cx| { cx.stop_propagation(); v7.update(cx, |b, cx| b.open_inside(&id, cx)).ok(); }));
                            }
                            // My Library's files read as sounds.
                            if matches!(it.what, What::LibFile(_)) { r = r.glyph("∿"); }
                            let (v1, v2, v3, a, b, c) = (view.clone(), view.clone(), view.clone(), it.clone(), it.clone(), it.clone());
                            // A plug-in drags onto the device chain (Add Plug-in at the drop).
                            let drag = match &it.what {
                                What::Plugin(id) => Some(super::devices::PluginDrag { id: id.clone(), name: it.title.to_string(), sound: None }),
                                What::NewDevice => Some(super::devices::PluginDrag { id: editor_core::devices::NEW.into(), name: "New Device".into(), sound: None }),
                                What::Sound { plugin, sound } => Some(super::devices::PluginDrag { id: plugin.clone(), name: it.title.to_string(), sound: Some(sound.clone()) }),
                                _ => None,
                            };
                            // A My Library file drags onto the timeline.
                            let file = match &it.what {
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
                                .px(theme::sp(1.))
                                .when_some(plugin_id, |d, id| d.on_mouse_down(gpui::MouseButton::Right, move |ev, _, cx| {
                                    let (id, at) = (id.clone(), ev.position);
                                    v4.update(cx, |this, cx| this.collections_menu(&id, at, cx)).ok();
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
                                        if !matches!(b.what, What::Project(_) | What::EmptyTrash) { v2.update(cx, |this, cx| this.activate(&b, cx)).ok(); }
                                    }),
                                )
                                .into_any_element()
                })
                .flex_1()
                .into_any_element()
            })))
            .when(preview, |d| d.child(bar))
            .when_some(details, |d, (name, line)| d.child(crate::kit::line::across()).child(
                // One line each, ending in "…" when long (design-system rule 7): the foot is always two lines high.
                div().id("plugin-details").flex_none().px(theme::sp(3.)).py(theme::sp(1.5)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                    .child(div().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().text_color(theme::c(theme::FG)).child(if name.is_empty() { "\u{a0}".to_string() } else { name }))
                    .child(div().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().child(if line.is_empty() { "\u{a0}".to_string() } else { line }))))
    }
}

impl BrowserPanel {
    /// Sets the list up for `rows`: a folder opened or closed changes only its own rows, so the list keeps its place;
    /// anything else starts it again at the top.
    fn sync_list(&mut self, rows: &[Item]) {
        let keys = rows.iter().map(|r| r.key.as_str());
        let words: Vec<u64> = rows.iter().map(|r| {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (&r.title, &r.sub, &r.right).hash(&mut h);
            h.finish()
        }).collect();
        if keys.clone().eq(self.list_keys.iter().map(|k| k.as_str())) {
            // Same rows: measure again only those whose words changed (a section's note typed in).
            for (i, (a, b)) in self.list_words.iter().zip(&words).enumerate() { if a != b { self.list.remeasure_items(i..i + 1); } }
            self.list_words = words;
            return;
        }
        self.list_words = words;
        let new: Vec<String> = keys.map(str::to_string).collect();
        let (a, b) = (&self.list_keys, &new);
        // The same rows before and after one stretch that came or went.
        let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
        let (gone, came) = (a.len() - head - tail, b.len() - head - tail);
        let fold = head > 0 && (gone == 0 || came == 0) && rows.get(head - 1).is_some_and(|r| r.what == What::Header);
        if fold { self.list.splice(head..head + gone, came); } else { self.list.reset(new.len()); }
        self.list_keys = new;
    }
    /// What the list says with no rows: My Library's state, else the section's line.
    fn empty_line(&self, cx: &App) -> String {
        use super::state::MyLibrary;
        let lib = self.lib.read(cx);
        match self.section {
            Section::Library => match &lib.my_library {
                MyLibrary::Failed(why) => why.clone(),
                MyLibrary::Loading | MyLibrary::NotLoaded => "Loading…".into(),
                MyLibrary::Got(_) => editor_core::browse::LIBRARY_EMPTY.into(),
            },
            Section::Plugins if !lib.app => super::audio::ENGINE_DOWN.into(),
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
        let line_el = self.preview_line(progress, target.clone(), cx);
        let square = |id: &'static str, name: &'static str| div().id(id).role(gpui::Role::Button).aria_label(name).size(px(theme::H_CTL)).flex_none().flex().items_center().justify_center().rounded(px(theme::R2));
        // Preview on Click: the headphones, lit blue while on (web PreviewBar).
        let phones = crate::info::tip(square("preview-on-click", "Preview on Click"), if on { "Preview on click is on" } else { "Preview on click is off" })
            .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
            .when(on, |d| d.bg(theme::c(theme::ACCENT_WASH)))
            .when(!on, |d| d.hover(|s| s.bg(theme::c(theme::HOVER))).active(|s| s.bg(theme::c(theme::PRESSED))))
            .child(icon::glyph(icon::Icon::Headphones, crate::kit::theme::ICON).text_color(theme::c(if on { theme::ACCENT } else { theme::FG_2 })))
            .on_click(move |_, _, cx| {
                v1.update(cx, |this, cx| {
                    this.preview_on = !this.preview_on;
                    editor_core::browse::set_preview_on(this.preview_on);
                    if !this.preview_on { this.stop_preview(cx); }
                    cx.notify();
                }).ok();
            });
        let play = crate::info::tip(square("preview-play", if playing { "Stop Preview" } else { "Play Preview" }), if playing { "Stop Preview" } else { "Play Preview: plays the picked file or clip, for you only" }).bg(theme::c(theme::FILL_2))
            .child(icon::glyph(if playing { icon::Icon::StopSm } else { icon::Icon::PlaySm }, crate::kit::theme::ICON).text_color(theme::c(theme::FG)))
            .when(!playing && !has_target, |b| b.opacity(theme::O_DISABLED))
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
            // Lighter panels P-e (Leo 2026-12-03): the line over the preview bar debossed, not black.
            .border_t_1()
            .border_color(crate::kit::line::clear())
            .child(crate::kit::line::edge(crate::kit::line::Side::Top))
            .child(phones)
            .child(play)
            .child(div().flex_1().min_w_0().flex().flex_col().gap(theme::sp(1.))
                .child(div().text_size(px(theme::T_XS)).text_color(theme::c(if playing || has_target { theme::FG } else { theme::FG_2 })).child(line))
                .child(line_el))
            .into_any_element()
    }

    /// The preview bar's line: the sound's waveform once it was heard (Live's preview), else a thin line, played part
    /// bright. A press jumps playback there (or plays the picked file from there) and a drag scrubs, as in Live.
    fn preview_line(&self, progress: f32, target: Option<Item>, cx: &mut Context<Self>) -> gpui::AnyElement {
        use gpui::{Bounds, fill, point, size};
        let key = self.playing.as_ref().map(|p| p.key.clone()).or_else(|| target.as_ref().map(|t| t.key.clone()));
        let peaks = key.as_deref().and_then(|k| self.peaks_of(k));
        let can = self.playing.as_ref().is_some_and(|p| p.secs > 0.0) || (self.playing.is_none() && target.is_some());
        let area: std::rc::Rc<std::cell::Cell<Option<Bounds<gpui::Pixels>>>> = Default::default();
        let (a1, a2) = (area.clone(), area.clone());
        let (v1, v2, v3) = (cx.entity().downgrade(), cx.entity().downgrade(), cx.entity().downgrade());
        let held = self.seeking;
        let paint = gpui::canvas(move |b, _, _| a1.set(Some(b)), move |b, _, window, _| {
            let (x0, y0, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
            let cols = w.floor().max(0.0) as usize;
            let played = (progress * w).round();
            let mid = y0 + h / 2.0;
            let ink = |x: f32| theme::c(if x < played { theme::FG } else { theme::FG_3 });
            let px1 = 1.0; // ds-ok: one pixel column a slice
            match peaks.as_ref().map(|p| editor_core::browse::wave_columns(p, cols)) {
                Some(cs) if !cs.is_empty() => for (i, v) in cs.iter().enumerate() {
                    // Mirrored around the middle, at least a hairline so silence still shows the line.
                    let half = (v * h / 2.0).max(0.5);
                    window.paint_quad(fill(Bounds::new(point(px(x0 + i as f32), px(mid - half)), size(px(px1), px(2.0 * half))), ink(i as f32))); // ds-ok: one column a waveform slice
                },
                _ => {
                    window.paint_quad(fill(Bounds::new(point(px(x0), px(mid - 0.5)), size(px(w), px(px1))), theme::c(theme::FG_3)));
                    window.paint_quad(fill(Bounds::new(point(px(x0), px(mid - 0.5)), size(px(played), px(px1))), theme::c(theme::FG)));
                }
            }
            // Where it plays: a hairline across the whole height while something plays.
            if progress > 0.0 { window.paint_quad(fill(Bounds::new(point(px(x0 + played.min(w - px1)), px(y0)), size(px(px1), px(h))), theme::c(theme::FG))); }
        }).size_full();
        let at = move |x: f32| area.get().map_or(0.0, |b| editor_core::browse::line_fraction(x, f32::from(b.origin.x), f32::from(b.size.width)));
        let at2 = std::rc::Rc::new(move |x: f32| a2.get().map_or(0.0, |b| editor_core::browse::line_fraction(x, f32::from(b.origin.x), f32::from(b.size.width))));
        let t1 = target.clone();
        crate::info::tip(div().id("preview-line").relative().h(theme::sp(5.)).w_full().child(paint), "Preview position: click or drag to play from there")
            .when(can, |d| d.on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
                let f = at(f32::from(ev.position.x));
                v1.update(cx, |this, cx| { this.seeking = true; this.seek_to(f, t1.as_ref(), true, cx); }).ok();
                cx.stop_propagation();
            }))
            .when(held, |d| d.child(crate::kit::value::follow(
                move |x, _, _, _, cx| { let f = at2(x); v2.update(cx, |this, cx| this.seek_to(f, None, false, cx)).ok(); },
                move |_, cx| { v3.update(cx, |this, cx| { this.seeking = false; cx.notify(); }).ok(); },
            )))
            .into_any_element()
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
        Section::Sections => "No sections. Add one from the ruler's menu.",
        Section::Plugins => "No plug-ins found yet.",
        Section::Library => editor_core::browse::LIBRARY_EMPTY,
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    /// A Sections row acts on one click (the old browser): the playhead goes to the section.
    #[gpui::test]
    fn a_click_on_a_section_row_goes_there(cx: &mut gpui::TestAppContext) {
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
        });
        cx.run_until_parked();
        assert_eq!(*seen.borrow(), vec!["go 1920".to_string()]);
    }

    /// Option 1 and 5 (Leo 2026-12-02): a filter narrows the plug-ins, › shows a plug-in's sounds in the list, and a
    /// double-click on one adds the plug-in with it.
    #[gpui::test]
    fn filters_narrow_the_plug_ins_and_a_sound_inside_adds_its_plug_in(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        let pd = |id: &str, name: &str, category: &str, tags: &str| applink::msg::PluginDesc { id: id.into(), format: "vst3".into(), name: name.into(), vendor: "Maker".into(), version: "1".into(), category: category.into(), tags: Some(tags.into()) };
        let lib = cx.new(|_| Library { plugins: vec![pd("q", "Pro-Q 4", "Effect", "Fx|EQ"), pd("d", "Diva", "Instrument", "Instrument|Synth")], app: true, ..Default::default() });
        let seen = std::rc::Rc::new(std::cell::RefCell::new(vec![]));
        let (view, cx) = cx.add_window_view(|_, cx| BrowserPanel::new(doc.clone(), lib, cx));
        let s = seen.clone();
        let _sub = cx.update(|_, cx| cx.subscribe(&view, move |_, ev: &BrowserEvent, _| s.borrow_mut().push(ev.clone())));
        let plugins = |cx: &mut gpui::VisualTestContext| view.update(cx, |b, cx| b.rows(cx).iter().filter(|r| matches!(r.what, What::Plugin(_))).map(|r| r.title.clone()).collect::<Vec<_>>());
        assert_eq!(plugins(cx), vec!["Diva", "Pro-Q 4"], "by name, no makers' folders");
        view.update(cx, |b, _| b.filters.set(Which::Category, Some("EQ")));
        assert_eq!(plugins(cx), vec!["Pro-Q 4"]);
        view.update(cx, |b, _| b.filters = Filters::default());
        let cats = view.update(cx, |b, cx| {
            b.colls = Default::default();
            b.colls.toggle("Maker", "Pro-Q 4", Some(0));
            b.coll = Some(0);
            let cats = b.filters.options(&b.filterable(cx), Which::Category);
            b.coll = None;
            cats
        });
        assert_eq!(cats, vec![("EQ".to_string(), 1)], "in a collection the filters count only its plug-ins");
        view.update(cx, |b, cx| {
            b.files.insert("q".into(), std::rc::Rc::new(vec![pf::PresetFile { name: "Vocal Air".into(), folder: "Mix".into(), path: "/x".into(), builtin: false }]));
            b.open_inside("q", cx);
        });
        let rows = view.update(cx, |b, cx| b.rows(cx));
        assert_eq!(rows.iter().map(|r| (r.title.as_str(), r.right.as_deref())).collect::<Vec<_>>(), vec![("Vocal Air", Some("Mix"))]);
        view.update(cx, |b, cx| b.activate(&rows[0], cx));
        cx.run_until_parked();
        assert_eq!(*seen.borrow(), vec![BrowserEvent::AddPluginSound { id: "q".into(), sound: Sound::Own { name: "Vocal Air".into(), folder: "Mix".into(), at: 0, builtin: false } }]);
        view.update(cx, |b, cx| b.close_inside(cx));
        assert_eq!(plugins(cx), vec!["Diva", "Pro-Q 4"], "‹ Plug-ins goes back to the list");
    }

    /// Rec 1 of the device onboarding page (Leo 2026-12-03), with no Kind filter (Leo 2026-12-08, "remove kind"):
    /// New Device… tops the plug-in list, My Devices sit among the plug-ins by name, and New Device… asks for a blank
    /// device.
    #[gpui::test]
    fn new_device_tops_the_plugin_list_and_my_devices_sit_by_name(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        let pd = |id: &str, name: &str, format: &str, vendor: &str| applink::msg::PluginDesc { id: id.into(), format: format.into(), name: name.into(), vendor: vendor.into(), version: "1".into(), category: "Effect".into(), tags: Some("Device".into()) };
        let lib = cx.new(|_| Library { plugins: vec![pd("q", "Pro-Q 4", "vst3", "FabFilter")], app: true, ..Default::default() });
        let seen = std::rc::Rc::new(std::cell::RefCell::new(vec![]));
        let (view, cx) = cx.add_window_view(|_, cx| BrowserPanel::new(doc.clone(), lib.clone(), cx));
        let s = seen.clone();
        let _sub = cx.update(|_, cx| cx.subscribe(&view, move |_, ev: &BrowserEvent, _| s.borrow_mut().push(ev.clone())));
        view.update(cx, |b, cx| b.set_section(Section::Plugins, cx));
        let titles = |cx: &mut gpui::VisualTestContext| view.update(cx, |b, cx| b.rows(cx).iter().map(|r| r.title.clone()).collect::<Vec<_>>());
        assert_eq!(titles(cx), vec!["New Device…", "Pro-Q 4"]);
        lib.update(cx, |l, cx| { l.plugins.push(pd("Togeda:Device:wobble", "Tape Wobble", "Togeda", "Claude")); cx.notify() });
        assert_eq!(titles(cx), vec!["New Device…", "Pro-Q 4", "Tape Wobble"]);
        let groups = view.update(cx, |b, cx| b.column_groups(&b.filterable(cx)));
        assert!(groups.iter().all(|g| g.1 != "Kind"), "no Kind in the filter column");
        let rows = view.update(cx, |b, cx| b.rows(cx));
        view.update(cx, |b, cx| b.activate(&rows[0], cx));
        cx.run_until_parked();
        assert_eq!(*seen.borrow(), vec![BrowserEvent::AddPlugin(editor_core::devices::NEW.into())]);
    }

    /// With no plug-ins scanned New Device… is still on the list, and the empty filter column isn't drawn.
    #[gpui::test]
    fn new_device_stays_with_no_plugins(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        let lib = cx.new(|_| Library { app: true, ..Default::default() });
        let (view, cx) = cx.add_window_view(|_, cx| BrowserPanel::new(doc.clone(), lib, cx));
        view.update(cx, |b, cx| b.set_section(Section::Plugins, cx));
        let groups = view.update(cx, |b, cx| b.column_groups(&b.filterable(cx)));
        assert!(groups.is_empty(), "nothing to choose: no groups");
        let rows = view.update(cx, |b, cx| b.rows(cx));
        assert_eq!(rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), vec!["New Device…"]);
    }

    /// Leo 2026-12-03 (the Bitwig sketch): one line a plug-in by name with its maker on the right; the filter
    /// column's Maker narrows to one maker and a second click shows all; an Audio Unit is found by its twin's Category.
    #[gpui::test]
    fn the_filter_column_narrows_the_list_by_maker_and_category(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        let pd = |id: &str, name: &str, vendor: &str, format: &str, tags: Option<&str>| applink::msg::PluginDesc { id: id.into(), format: format.into(), name: name.into(), vendor: vendor.into(), version: "1".into(), category: "Effect".into(), tags: tags.map(str::to_string) };
        let lib = cx.new(|_| Library { plugins: vec![pd("a", "Efx", "Arturia", "au", None), pd("e1", "UltraTap", "Eventide", "au", None), pd("e1v", "UltraTap", "Eventide", "vst3", Some("Fx|Delay")), pd("e2", "Emote", "Eventide", "au", None)], app: true, ..Default::default() });
        let (view, cx) = cx.add_window_view(|_, cx| BrowserPanel::new(doc.clone(), lib, cx));
        let shown = |cx: &mut gpui::VisualTestContext| view.update(cx, |b, cx| b.rows(cx).iter().filter(|r| matches!(r.what, What::Plugin(_))).map(|r| format!("{} {}", r.title, r.right.clone().unwrap_or_default())).collect::<Vec<_>>());
        assert_eq!(shown(cx), vec!["Efx Arturia", "Emote Eventide", "UltraTap Eventide"]);
        view.update(cx, |b, cx| b.set_filter(Which::Vendor, Some("Eventide"), cx));
        assert_eq!(shown(cx), vec!["Emote Eventide", "UltraTap Eventide"]);
        view.update(cx, |b, cx| b.set_filter(Which::Vendor, None, cx));
        view.update(cx, |b, cx| b.set_filter(Which::Category, Some("Delay"), cx));
        let rows = view.update(cx, |b, cx| b.rows(cx));
        assert_eq!(rows.iter().map(|r| &r.what).collect::<Vec<_>>(), vec![&What::Plugin("e1".into())], "the AU's line, found by its VST3's tags");
        let counts = view.update(cx, |b, cx| { b.filters = Filters::default(); b.filters.options(&b.filterable(cx), Which::Vendor) });
        assert_eq!(counts, vec![("Arturia".to_string(), 1), ("Eventide".to_string(), 2)], "a plug-in in two formats counts once");
        // The search keeps the Format picked in the column.
        let found = view.update(cx, |b, cx| { b.filters.set(Which::Format, Some("VST3")); b.query = "ultra".into(); b.rows(cx) });
        assert_eq!(found.iter().filter(|r| r.what != What::Header).map(|r| &r.what).collect::<Vec<_>>(), vec![&What::Plugin("e1v".into())]);
        let found = view.update(cx, |b, cx| { b.filters = Filters::default(); b.rows(cx) });
        assert_eq!(found.iter().filter(|r| r.what != What::Header).map(|r| &r.what).collect::<Vec<_>>(), vec![&What::Plugin("e1".into())], "no pick: its AU");
    }

    /// CodeRabbit on #669: Racks closed hides only the racks, never the plug-ins after them.
    #[gpui::test]
    fn closed_racks_leave_the_plug_ins_showing(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        let lib = cx.new(|_| Library::default());
        let (view, cx) = cx.add_window_view(|_, cx| BrowserPanel::new(doc.clone(), lib, cx));
        view.update(cx, |b, cx| {
            let mut rack = item("pr:r", "Space", What::Preset("r".into()));
            rack.indent = 1;
            let rows = vec![header("rk", "Racks", 1), rack, item("pl:a", "AUDelay", What::Plugin("a".into()))];
            let shown = |b: &BrowserPanel| b.fold(rows.clone()).into_iter().map(|r| r.key).collect::<Vec<_>>();
            assert_eq!(shown(b), vec!["rk", "pl:a"], "Racks starts closed, the plug-in shows");
            b.toggle_group("rk", cx);
            assert_eq!(shown(b), vec!["rk", "pr:r", "pl:a"]);
        });
    }

    /// CodeRabbit on #669: a Maker picked elsewhere that this collection doesn't have still shows, with All to clear
    /// it; renaming a collection shows it first.
    #[gpui::test]
    fn a_pick_nothing_here_has_can_still_be_cleared(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        let pd = |id: &str, name: &str, vendor: &str| applink::msg::PluginDesc { id: id.into(), format: "vst3".into(), name: name.into(), vendor: vendor.into(), version: "1".into(), category: "Effect".into(), tags: Some("Fx|EQ".into()) };
        let lib = cx.new(|_| Library { plugins: vec![pd("q", "Pro-Q 4", "FabFilter"), pd("u", "UltraTap", "Eventide")], app: true, ..Default::default() });
        let (view, cx) = cx.add_window_view(|window, cx| { let _ = window; BrowserPanel::new(doc.clone(), lib, cx) });
        view.update_in(cx, |b, window, cx| {
            b.colls = Default::default();
            b.colls.toggle("FabFilter", "Pro-Q 4", Some(0));
            b.filters.set(Which::Vendor, Some("Eventide"));
            b.coll = Some(0);
            assert!(b.rows(cx).is_empty(), "the pick hides everything here");
            let groups = b.column_groups(&b.filterable(cx));
            let maker = groups.iter().find(|g| g.0 == Which::Vendor).expect("Maker stays while it has a pick");
            assert_eq!(maker.2, vec![("FabFilter".to_string(), 1), ("Eventide".to_string(), 0)], "the pick stays beside what is here");
            b.rename_collection(2, window, cx);
            assert_eq!(b.coll, Some(2), "the renamed collection shows, its name a field in the head line");
        });
    }

    /// CodeRabbit on #669: the same rows with other words (a section's note typed in) are measured again.
    #[gpui::test]
    fn a_row_whose_words_change_is_measured_again(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        let lib = cx.new(|_| Library::default());
        let (view, cx) = cx.add_window_view(|_, cx| BrowserPanel::new(doc.clone(), lib, cx));
        view.update(cx, |b, _| {
            let mut rows = vec![item("a", "Verse", What::Note), item("b", "Chorus", What::Note)];
            b.sync_list(&rows);
            let before = b.list_words.clone();
            rows[0].sub = Some("dark, sparse and a long note that wraps".into());
            b.sync_list(&rows);
            assert_eq!(b.list.item_count(), 2, "the same rows stay");
            assert_ne!(b.list_words[0], before[0], "the changed row's words are new");
            assert_eq!(b.list_words[1], before[1]);
        });
    }

    /// Leo 2026-12-03 ("togeda doesnt see presets of vst"): with AU and VST3 on one line, Its Presets lists both
    /// formats' files, and a .vstpreset adds the VST3.
    #[gpui::test]
    fn its_presets_lists_every_format_of_a_plug_in(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        let pd = |id: &str, format: &str| applink::msg::PluginDesc { id: id.into(), format: format.into(), name: "Pro-Q 4".into(), vendor: "FabFilter".into(), version: "1".into(), category: "Effect".into(), tags: None };
        let lib = cx.new(|_| Library { plugins: vec![pd("v", "vst3"), pd("a", "au")], app: true, ..Default::default() });
        let (view, cx) = cx.add_window_view(|_, cx| BrowserPanel::new(doc.clone(), lib, cx));
        let f = |name: &str| std::rc::Rc::new(vec![pf::PresetFile { name: name.into(), folder: String::new(), path: "/x".into(), builtin: false }]);
        let rows = view.update(cx, |b, cx| {
            b.files.insert("a".into(), f("Air AU"));
            b.files.insert("v".into(), f("Air VST3"));
            b.open_inside("a", cx);
            b.rows(cx)
        });
        let got: Vec<(&str, String)> = rows.iter().map(|r| (r.title.as_str(), match &r.what { What::Sound { plugin, .. } => plugin.clone(), _ => String::new() })).collect();
        assert_eq!(got, vec![("Air AU", "a".to_string()), ("Air VST3", "v".to_string())]);
    }

    /// Leo 2026-12-03 ("show all plug-in presets in the browser"): its built-in presets come first, marked Built-in,
    /// once for an AU and its VST3 twin, and a pick says it is a built-in one (the app's list has the same name for a file).
    #[gpui::test]
    fn its_presets_lists_built_in_ones_first_once(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "anna").unwrap());
        let pd = |id: &str, format: &str| applink::msg::PluginDesc { id: id.into(), format: format.into(), name: "Diva".into(), vendor: "u-he".into(), version: "1".into(), category: "Instrument".into(), tags: None };
        let lib = cx.new(|_| Library { plugins: vec![pd("v", "vst3"), pd("a", "au")], app: true, ..Default::default() });
        let (view, cx) = cx.add_window_view(|_, cx| BrowserPanel::new(doc.clone(), lib, cx));
        let built = |names: &[&str]| Builtins::Ready(std::rc::Rc::new(names.iter().map(|n| pf::PresetFile { name: (*n).into(), builtin: true, ..Default::default() }).collect()));
        let rows = view.update(cx, |b, cx| {
            b.builtins.insert("a".into(), built(&["Init", "Warm Pad"]));
            b.builtins.insert("v".into(), built(&["Init", "Warm Pad", "Only VST3"]));
            b.files.insert("a".into(), std::rc::Rc::new(vec![pf::PresetFile { name: "Warm Pad".into(), path: "/x".into(), ..Default::default() }]));
            b.files.insert("v".into(), std::rc::Rc::new(vec![]));
            b.open_inside("a", cx);
            b.rows(cx)
        });
        let got: Vec<(&str, Option<&str>, bool)> = rows.iter().map(|r| (r.title.as_str(), r.right.as_deref(), matches!(&r.what, What::Sound { sound: Sound::Own { builtin: true, .. }, .. }))).collect();
        assert_eq!(got, vec![("Init", Some("Built-in"), true), ("Warm Pad", Some("Built-in"), true), ("Only VST3", Some("Built-in"), true), ("Warm Pad", None, false)]);
    }

    /// Leo 2026-12-03 ("some stuff like this"): a plug-in here as AU and VST3, or twice in one format, is one line,
    /// its AU.
    #[test]
    fn a_plug_in_here_twice_is_one_line() {
        let pd = |id: &str, name: &str, format: &str| applink::msg::PluginDesc { id: id.into(), format: format.into(), name: name.into(), vendor: "Softube".into(), version: "1".into(), category: "Effect".into(), tags: None };
        let v = plugin_rows(&[pd("v", "British Class A", "vst3"), pd("a", "British Class A", "au"), pd("s1", "O11 Session", "vst3"), pd("s2", "O11 Session", "vst3"), pd("c", "Compressor", "vst3")], &[], false);
        let lines: Vec<(&str, &What)> = v.iter().map(|r| (r.title.as_str(), &r.what)).collect();
        assert_eq!(lines, vec![("British Class A", &What::Plugin("a".into())), ("Compressor", &What::Plugin("c".into())), ("O11 Session", &What::Plugin("s1".into()))]);
        assert_eq!(v[1].right.as_deref(), Some("Softube"), "the maker on the right");
        assert!(v.iter().all(|r| r.right.as_deref() != Some("VST3")), "never the format");
        let long = plugin_rows(&[pd("l", "Black Box Analog Design HG-2", "vst3")], &[], false);
        assert_eq!(long[0].right, None, "a name too long for the maker beside it keeps the line");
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
        let entry = |n: &str, at: f64| ProjectEntry { name: n.into(), file: format!("/m/{n}/{n}.togeda").into(), at };
        let mut lib = Library { projects: vec![entry("New", 3.0), entry("Old", 2.0), entry("Gone", 1.0)], ..Default::default() };
        lib.marks.pin(&lib.projects[1].file.clone(), true);
        lib.marks.trash(&lib.projects[2].file.clone(), true, 5.0);
        let song = project::edit::Editor::new(loro::LoroDoc::new(), None, "t", project::edit::Env::real()).song();
        let v = items(Section::Projects, &song, "New", &lib, 10.0);
        let titles: Vec<&str> = v.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, vec!["", "Old", "", "New", "", "Gone", "Empty Trash…"]);
        let groups: Vec<&str> = v.iter().filter_map(|i| i.group.as_deref()).collect();
        assert_eq!(groups, vec!["Pinned", "My Projects", "Trash"]);
        assert_eq!(v[3].right.as_deref(), Some("Open"));
        assert!(v.iter().all(|i| i.sub.is_none()), "projects are one line each");
        assert_eq!(count(Section::Projects, &song, &lib), 2);
    }

    #[test]
    fn plug_ins_list_racks_first_then_plug_ins_one_line_each() {
        use editor_core::presets::{plugin_key, Entry};
        let pd = |id: &str, name: &str, format: &str| applink::msg::PluginDesc { id: id.into(), format: format.into(), name: name.into(), vendor: "Apple".into(), version: "1".into(), category: "Effect".into(), tags: None };
        let entry = |id: &str, kind: &str, name: &str, plugins: Vec<(&str, &str)>| Entry {
            id: id.into(), kind: kind.into(), name: name.into(),
            plugin: (kind == "plugin").then(|| plugin_key("Apple", plugins[0].0)),
            plugins: plugins.iter().map(|(n, f)| (n.to_string(), "Apple".to_string(), f.to_string())).collect(),
            colors: 0, updated_at: 0.0, body: project::edit::presets::PresetBody { v: 1, slots: vec![], rack: None },
        };
        let plugins = vec![pd("a", "AUDelay", "au"), pd("b", "AUReverb", "au")];
        let none = plugin_rows(&plugins, &[], true);
        assert!(none.iter().all(|i| i.group.as_deref() != Some("Racks")), "no racks yet: no Racks group");
        let presets = vec![
            entry("r1", "rack", "Space", vec![("AUDelay", "au"), ("AUReverb", "au")]),
            entry("r2", "rack", "Gone", vec![("Pro-Q 4", "au")]),
            entry("p1", "plugin", "Slap", vec![("AUDelay", "au")]),
            entry("p2", "plugin", "Slap VST", vec![("AUDelay", "vst3")]),
        ];
        let v = plugin_rows(&plugins, &presets, true);
        let titles: Vec<&str> = v.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["", "Space", "Gone", "AUDelay", "AUReverb"], "a plug-in's own presets are inside its row (Mine)");
        assert_eq!(v[1].sub.as_deref(), Some("AUDelay · AUReverb"));
        assert!(v[2].dim && v[2].sub.as_deref() == Some("Pro-Q 4 · 1 not installed"));
        let filtered = plugin_rows(&plugins, &presets, false);
        assert_eq!(filtered.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["AUDelay", "AUReverb"], "a filter shows plug-ins only");
    }
}
