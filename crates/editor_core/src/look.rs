//! Plug-in card looks (Leo 2026-12-03, "do recs and look presets" on the lab page "Plug-in card system"): CF's layers
//! with CD's look files and CE's automatic layout inside them, AA's look from Ask Agent, AD's Edit Look and AE's Look
//! line. The file format and its checker are togeda_device::look (the `togeda` CLI shares them); this module has what
//! the editor adds, with no GPUI:
//! - where looks live: Mine in ~/Music/Togeda/Looks/<plug-in key>.toml (named ones in its folder), a device's `[look]`
//!   inside its .togeda-device (a project keeps no looks: Leo 2026-12-03, "use look in project remove it");
//! - `auto`: a card laid out from the parameter data alone (CE);
//! - `resolve`: the layers, what this person tries first, then Mine, Device, Auto, with the pins kept and
//!   gone parameters found by id, then by name, else a dashed slot that Auto fills (the fallback);
//! - the sealed Ask Agent run that writes a look (AA).
pub use togeda_device::look::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Where the card's look comes from (the foot's "Look: …").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source { Auto, Mine, Device, Kit, /// Claude's, playing as a try until Keep (AA).
    Claude, /// A look picked in the Look menu, playing as a try until Keep (AE): its words.
    Trying(String) }

impl Source {
    pub fn word(&self) -> String {
        match self {
            Source::Auto => "Auto".into(), Source::Mine => "Mine".into(), Source::Device => "Device".into(),
            Source::Kit => "Kit".into(), Source::Claude => "Claude".into(), Source::Trying(s) => s.clone(),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Files.

/// A plug-in's key for its look files: the plug-in's id made safe for a file name; a device's is its name (every
/// device has the plug-in id Togeda:Device).
pub fn key_of(plugin: &str, name: &str) -> String {
    let raw = if plugin == togeda_device::PLUGIN_ID { format!("Togeda Device {name}") } else { plugin.to_string() };
    let k: String = raw.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == ' ' { c } else { '_' }).collect();
    let k = k.trim().trim_start_matches('.').to_string();
    if k.is_empty() { "plugin".into() } else { k.chars().take(120).collect() }
}

/// ~/Music/Togeda/Looks.
pub fn dir() -> Option<PathBuf> { Some(PathBuf::from(std::env::var_os("HOME")?).join("Music").join("Togeda").join("Looks")) }

fn read_small(p: &Path) -> Option<String> {
    use std::io::Read;
    if !std::fs::metadata(p).ok()?.is_file() { return None; }
    let mut s = String::new();
    std::fs::File::open(p).ok()?.take(MAX_LOOK as u64 + 1).read_to_string(&mut s).ok()?;
    (s.len() <= MAX_LOOK).then_some(s)
}

/// This person's look for a plug-in (Mine), if it reads.
pub fn mine(dir: &Path, key: &str) -> Option<Look> { parse(&read_small(&dir.join(format!("{key}.toml")))?).ok() }

/// Keeps `l` as Mine (Keep, Done, Save Look…).
pub fn write_mine(dir: &Path, key: &str, l: &Look) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(format!("{key}.toml")), to_toml(l))
}
/// Mine goes (the card is Auto again); a named copy stays if it has a name.
pub fn remove_mine(dir: &Path, key: &str) -> std::io::Result<()> {
    if let Some(l) = mine(dir, key) && let Some(n) = l.name.clone() && !saved(dir, key).iter().any(|s| s.name.as_deref() == Some(&n)) { save_named(dir, key, &l)?; }
    match std::fs::remove_file(dir.join(format!("{key}.toml"))) { Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e), _ => Ok(()) }
}

fn file_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_alphanumeric() || " -_.()".contains(c) { c } else { '_' }).collect();
    let n = n.trim().trim_start_matches('.').to_string();
    if n.is_empty() { "Look".into() } else { n.chars().take(64).collect() }
}
/// Save Look…: a named look in <key>/<name>.toml (the Look menu's Mine lists them).
pub fn save_named(dir: &Path, key: &str, l: &Look) -> std::io::Result<PathBuf> {
    let d = dir.join(key);
    std::fs::create_dir_all(&d)?;
    let p = d.join(format!("{}.toml", file_name(l.name.as_deref().unwrap_or("Look"))));
    std::fs::write(&p, to_toml(l))?;
    Ok(p)
}
/// The named looks for a plug-in, by name.
pub fn saved(dir: &Path, key: &str) -> Vec<Look> {
    let mut v: Vec<Look> = std::fs::read_dir(dir.join(key)).ok().into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .filter_map(|p| { let mut l = parse(&read_small(&p)?).ok()?; if l.name.is_none() { l.name = p.file_stem().map(|s| s.to_string_lossy().into_owned()); } Some(l) })
        .collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

pub use togeda_device::{look_params, Device, SeqStep, ARP_ORDERS, PLUGIN_ID as DEVICE_ID};
pub use togeda_device::expr::eval as eval_expr;
pub use togeda_device::expr::names as expr_names;

/// A device slot's file, from its settings: the base64 text a slot keeps, or the bytes kept by their hash.
pub fn device_file(state_b64: Option<&str>, raw: Option<&[u8]>) -> Option<Device> {
    use base64::Engine;
    let bytes = match (state_b64, raw) {
        (Some(s), _) => base64::engine::general_purpose::STANDARD.decode(s.trim()).ok()?,
        (None, Some(b)) => b.to_vec(),
        _ => return None,
    };
    let program = String::from_utf8(bytes).ok()?;
    togeda_device::read(togeda_device::source_of(&program)?).ok()
}

/// A device's `[look]`, from its slot's settings (base64 of the program; the device file follows `source`).
pub fn device_look(state_b64: &str) -> Option<Look> {
    use base64::Engine;
    let program = String::from_utf8(base64::engine::general_purpose::STANDARD.decode(state_b64.trim()).ok()?).ok()?;
    let src = togeda_device::source_of(&program)?;
    let doc: toml::Table = src.parse().ok()?;
    from_table(doc.get("look")?.as_table()?, src).ok()
}

// ---------------------------------------------------------------------------------------------------------------
// The resolved card.

/// One slot as the card draws it: the look's slot with its parameters found (indexes into the params).
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub at: [f64; 4],
    pub kind: Kind,
    pub param: Option<usize>,
    pub param_y: Option<usize>,
    /// A heading's or page line's words.
    pub text: Option<String>,
    /// The name to show when not the parameter's own (a group's prefix taken off).
    pub label: Option<String>,
    pub squash: bool,
    pub picture: Option<String>,
    /// A pin: stays whatever the look (the blue dot).
    pub pinned: bool,
    /// Its parameter is gone: the name the look asked for (drawn dashed).
    pub gone: Option<String>,
    /// Auto put a parameter here in place of a gone one.
    pub filled: bool,
}

impl Placed {
    fn of(kind: Kind, at: [f64; 4], param: Option<usize>) -> Placed {
        Placed { at, kind, param, param_y: None, text: None, label: None, squash: false, picture: None, pinned: false, gone: None, filled: false }
    }
    fn words(kind: Kind, at: [f64; 4], text: &str) -> Placed { Placed { text: Some(text.into()), ..Placed::of(kind, at, None) } }
}

/// A page of slots behind the page line.
#[derive(Clone, Debug, PartialEq)]
pub struct Page { pub name: String, pub slots: Vec<Placed> }

/// The card's body: where it came from, its width in units, the slots always shown, and its pages.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub source: Source,
    pub name: Option<String>,
    pub w: f64,
    pub slots: Vec<Placed>,
    pub pages: Vec<Page>,
    /// Search in the title bar: some parameters aren't on the card, or there are many.
    pub search: bool,
    /// Pins that didn't fit on the card.
    pub off_card: usize,
    /// The body's height in units: 3 for a look file; Auto fills what the card has (`auto_h`).
    pub h: f64,
}

impl Resolved {
    pub fn gone(&self) -> usize { self.slots.iter().filter(|s| s.gone.is_some()).count() }
    pub fn filled(&self) -> usize { self.slots.iter().filter(|s| s.filled).count() }
    pub fn pinned(&self) -> usize { self.slots.iter().chain(self.pages.iter().flat_map(|p| &p.slots)).filter(|s| s.pinned).count() }
    /// The foot's words: "Look: Mine · 1 gone", "Look: Auto · 4 pinned".
    pub fn foot(&self) -> String {
        let mut s = format!("Look: {}", self.source.word());
        if self.gone() > 0 { s += &format!(" · {} gone", self.gone()); }
        if self.filled() > 0 { s += &format!(" · {} Auto", self.filled()); }
        if self.pinned() > 0 && self.source == Source::Auto { s += &format!(" · {} pinned", self.pinned()); }
        if self.off_card > 0 { s += &format!(" · {} pinned off the card", self.off_card); }
        s
    }
    /// Every parameter on the card (any page).
    pub fn shown(&self) -> BTreeSet<usize> {
        self.slots.iter().chain(self.pages.iter().flat_map(|p| &p.slots)).flat_map(|s| [s.param, s.param_y]).flatten().collect()
    }
}

/// Auto splits a big group over pages only while the card has at most this many.
pub const MAX_PAGES: usize = 16;

/// The plug-in's picture as Auto places it (editor_core::picture finds it): its kind's word, the knobs it wants
/// beside it, and for an EQ the picked band's heading and the output.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Display { pub word: String, pub knobs: Vec<String>, pub band: Option<String>, pub out: Option<String> }

/// The control Auto gives a parameter (CE): 2 steps a toggle, 3 a two-step, 4–16 a menu, the rest knobs.
pub fn auto_kind(steps: i64) -> Kind {
    match steps { 2 => Kind::Toggle, 3 => Kind::TwoStep, 4..=16 => Kind::Menu, _ => Kind::Knob }
}
/// The same for a parameter as a look sees it: a device's choice knob is a menu up to 64 choices (its names, not a knob).
pub fn auto_kind_of(p: &ParamData) -> Kind {
    if !p.choices.is_empty() && (4..=togeda_device::MAX_CHOICES as i64).contains(&p.steps) { Kind::Menu } else { auto_kind(p.steps) }
}
/// What a row does with its parameter: a knob drags, 2 steps switch, 3 to 64 open a menu of the steps (CE's kinds).
pub fn row_act(p: &ParamData) -> Kind {
    match auto_kind_of(p) { Kind::Toggle => Kind::Toggle, Kind::TwoStep | Kind::Menu => Kind::Menu, _ => Kind::Knob }
}

/// Where a parameter's level starts filling from, 0..1: the middle of a pan or a range across zero (Gain −12..12 dB),
/// else its bottom (the Level field, Ferro's pin).
pub fn zero_of(p: &ParamData) -> f32 {
    if p.name.to_ascii_lowercase().split_whitespace().any(|w| w == "pan" || w == "balance") { return 0.5; }
    match p.range { Some((lo, hi)) if lo < 0.0 && hi > 0.0 => (-lo / (hi - lo)) as f32, _ => 0.0 }
}

/// A row's steps as segments (pick 3 of the components): a menu of 3 or 4 short choices shows them all on the row.
pub fn segments_of(p: &ParamData) -> Option<&[String]> {
    (row_act(p) == Kind::Menu && (3..=4).contains(&p.steps) && p.choices.len() == p.steps as usize && p.choices.iter().map(|c| c.chars().count()).sum::<usize>() <= 12)
        .then_some(p.choices.as_slice())
}

/// A group's key from a name: its first word, or two when the second is a number or one letter ("Band 2", "Osc A").
fn prefix(name: &str) -> Option<String> {
    let w: Vec<&str> = name.split_whitespace().collect();
    if w.len() < 2 { return None; }
    let two = w[1].chars().all(|c| c.is_ascii_digit()) || (w[1].len() == 1 && w[1].chars().all(|c| c.is_ascii_alphabetic()));
    if two { (w.len() >= 3).then(|| format!("{} {}", w[0], w[1])) } else { Some(w[0].to_string()) }
}

/// The groups of `idx` (CE): a device's own [groups] as written, else names sharing a prefix (two or more), the rest
/// in "Main" where its first one stands. Each entry: (name, [(param, label)]).
pub fn groups(params: &[ParamData], idx: &[usize]) -> Vec<(String, Vec<(usize, Option<String>)>)> {
    let mut out: Vec<(String, Vec<(usize, Option<String>)>)> = vec![];
    let push = |out: &mut Vec<(String, Vec<(usize, Option<String>)>)>, g: &str, i: usize, label: Option<String>| {
        match out.iter_mut().find(|x| x.0 == g) { Some(x) => x.1.push((i, label)), None => out.push((g.to_string(), vec![(i, label)])) }
    };
    if idx.iter().any(|&i| params[i].group.is_some()) {
        for &i in idx { push(&mut out, params[i].group.as_deref().unwrap_or("More"), i, None); }
        return out;
    }
    let mut count = std::collections::BTreeMap::<String, usize>::new();
    for &i in idx { if let Some(p) = prefix(&params[i].name) { *count.entry(p).or_default() += 1; } }
    for &i in idx {
        match prefix(&params[i].name).filter(|p| count[p] >= 2) {
            Some(p) => { let label = params[i].name[p.len()..].trim().to_string(); push(&mut out, &p, i, (!label.is_empty()).then_some(label)) }
            None => push(&mut out, "Main", i, None),
        }
    }
    out
}

/// A row's height and a block's head, in units (14 pt: Live's list rows).
pub const ROW: f64 = 0.25;
/// A block's width in Auto, in units (two knob cells: a name and its value on one line).
pub const BLOCK_W: f64 = 2.0;

/// One group as Auto stacks it: its title, its parameters with their labels, and whether they are pins.
type Group = (String, Vec<(usize, Option<String>)>, bool);

/// Stacks groups into columns `BLOCK_W` wide and `h` units tall (Leo 2026-12-04, "ok build it" on pick 20, Blocks):
/// each group a block (a 14 pt head with its title, then a row per parameter); a group that doesn't fit the column's
/// rest starts the next column, one taller than a column goes on in parts under the same title; the last block of a
/// column reaches its foot, so no space is left under the controls. Each column's slots start at x 0, y 0.
fn columns(params: &[ParamData], gs: &[Group], h: f64) -> Vec<Vec<Placed>> {
    let cap = (h / ROW).round() as usize;
    let mut cols: Vec<Vec<Placed>> = vec![];
    let mut cur: Vec<Placed> = vec![];
    let mut used = 0usize;
    let close = |cur: &mut Vec<Placed>, cols: &mut Vec<Vec<Placed>>| {
        if cur.is_empty() { return; }
        if let Some(b) = cur.iter_mut().rev().find(|p| p.kind == Kind::Block) { b.at[3] = h - b.at[1]; }
        cols.push(std::mem::take(cur));
    };
    for (name, items, pinned) in gs {
        // A group's mode (its first parameter of 3 to 64 steps) goes in its block's head as the tiny corner menu
        // (Reels, Leo's pin); a group of switches only is a column of buttons, two to a row (Reels' buttons).
        let mode = (!*pinned && items.len() > 1).then(|| items.iter().position(|(i, _)| row_act(&params[*i]) == Kind::Menu)).flatten();
        let items: Vec<(usize, Option<String>)> = items.iter().enumerate().filter(|(k, _)| Some(*k) != mode).map(|(_, x)| x.clone()).collect();
        let buttons = !*pinned && items.len() >= 2 && items.iter().all(|(i, _)| row_act(&params[*i]) == Kind::Toggle && !params[*i].button);
        let per_row = if buttons { 2 } else { 1 };
        let mut rest: &[(usize, Option<String>)] = &items;
        let mut first = true;
        while !rest.is_empty() {
            let free = cap - used;
            let lines = rest.len().div_ceil(per_row);
            let whole = lines + 1;
            if used > 0 && (free < 2 || (whole > free && whole <= cap)) {
                close(&mut cur, &mut cols);
                used = 0;
                continue;
            }
            let n_lines = lines.min(cap - used - 1);
            let n = (n_lines * per_row).min(rest.len());
            let y0 = used as f64 * ROW;
            cur.push(Placed::words(Kind::Block, [0.0, y0, BLOCK_W, (n_lines + 1) as f64 * ROW], name));
            if let (true, Some(m)) = (first, mode) {
                let (i, l) = &items_mode(gs_items(gs, name), m);
                // The title keeps what its words need (about 5.5 pt a letter and 10 pt of edge), the menu the rest.
                let title_w = (((name.chars().count() as f64 * 5.5 + 10.0) / 56.0) / SNAP).ceil() * SNAP;
                let w = (BLOCK_W - title_w).clamp(1.0, 1.5);
                cur.push(Placed { label: l.clone(), ..Placed::of(Kind::Menu, [BLOCK_W - w, y0, w, ROW], Some(*i)) });
            }
            for (k, (i, l)) in rest[..n].iter().enumerate() {
                let at = if buttons { [(k % 2) as f64 * BLOCK_W / 2.0, y0 + (k / 2 + 1) as f64 * ROW, BLOCK_W / 2.0, ROW] } else { [0.0, y0 + (k + 1) as f64 * ROW, BLOCK_W, ROW] };
                cur.push(Placed { label: l.clone(), pinned: *pinned, ..Placed::of(if buttons { Kind::Toggle } else { Kind::Row }, at, Some(*i)) });
            }
            used += n_lines + 1;
            rest = &rest[n..];
            first = false;
        }
    }
    close(&mut cur, &mut cols);
    cols
}

fn gs_items<'a>(gs: &'a [Group], name: &str) -> &'a [(usize, Option<String>)] { gs.iter().find(|g| g.0 == name).map(|g| g.1.as_slice()).unwrap_or(&[]) }
fn items_mode(items: &[(usize, Option<String>)], m: usize) -> (usize, Option<String>) { items[m].clone() }

/// Columns side by side from x0, as one list of slots.
fn side_by_side(cols: &[Vec<Placed>], x0: f64, y0: f64) -> Vec<Placed> {
    cols.iter().enumerate().flat_map(|(n, c)| c.iter().map(move |p| { let mut p = p.clone(); p.at[0] += x0 + n as f64 * BLOCK_W; p.at[1] += y0; p })).collect()
}

/// CE with pick 20 (Blocks): a card from the parameter data alone. Its body is blocks: each group a titled block of
/// rows, a name on the left and the value on the right edge (as the Steps card Leo pointed at), stacked in columns two
/// units wide. Pins are the first block. A picture is a block of its own, three units wide: the picture fills it above
/// the rows of the knobs it wants (an EQ: the picked band's, titled by the band, and the output); the rest go in one
/// column beside it and search finds what doesn't fit. Without a picture up to three columns make the card; past that
/// they go behind a page line, three columns a page.
pub fn auto(params: &[ParamData], pins: &[String], display: Option<&Display>) -> Resolved { auto_h(params, pins, display, BODY_H) }

/// `auto` in a body `h` units tall (at least 3, on the row grid): the card's room below its title and sound lines, so
/// blocks reach the card's foot whatever the Detail View's height (Leo's pins on Blocks: no free space).
pub fn auto_h(params: &[ParamData], pins: &[String], display: Option<&Display>, h: f64) -> Resolved {
    let h = ((h.max(BODY_H) / ROW).floor() * ROW).max(BODY_H);
    let mut r = auto_in(params, pins, display, h, None);
    r.h = h;
    r
}

/// `auto_h` with the card's controls in `order` (pick 8, `ranked`): blocks come in the order of their best-ranked
/// control and rows in rank order; a card that needs pages starts with a "Top" page of the first `WIDE_TOP`.
pub fn auto_ranked(params: &[ParamData], pins: &[String], display: Option<&Display>, h: f64, order: &[usize]) -> Resolved {
    let h = ((h.max(BODY_H) / ROW).floor() * ROW).max(BODY_H);
    let mut r = auto_in(params, pins, display, h, Some(order));
    r.h = h;
    r
}

fn auto_in(params: &[ParamData], pins: &[String], display: Option<&Display>, h: f64, order: Option<&[usize]>) -> Resolved {
    let mut pinned: Vec<usize> = vec![];
    for p in pins { if let Some(i) = find(params, p) && !pinned.contains(&i) { pinned.push(i); } }
    let pin_group: Option<Group> = (!pinned.is_empty()).then(|| ("Pinned".to_string(), pinned.iter().map(|&i| (i, None)).collect(), true));
    if let Some(d) = display {
        const DW: f64 = 3.0;
        let mut want: Vec<usize> = d.knobs.iter().filter_map(|k| find(params, k)).filter(|i| !pinned.contains(i)).collect();
        want.truncate(4);
        if let Some(o) = d.out.as_deref().and_then(|o| find(params, o)).filter(|i| !pinned.contains(i) && !want.contains(i)) { want.push(o); }
        let title = d.band.clone().unwrap_or_else(|| title_of(&d.word));
        let mut slots = vec![Placed::words(Kind::Block, [0.0, 0.0, DW, h], &title)];
        let rows_h = want.len() as f64 * ROW;
        slots.push(Placed { picture: Some(d.word.clone()), ..Placed::of(Kind::Display, [0.0, ROW, DW, h - ROW - rows_h], None) });
        for (k, i) in want.iter().enumerate() {
            slots.push(Placed { label: Some(crate::picture::short_name(&params[*i].name)), ..Placed::of(Kind::Row, [0.0, h - rows_h + k as f64 * ROW, DW, ROW], Some(*i)) });
        }
        let rest: Vec<usize> = in_order(params.len(), order).into_iter().filter(|i| !pinned.contains(i) && !want.contains(i)).collect();
        let mut gs: Vec<Group> = pin_group.into_iter().collect();
        gs.extend(groups(params, &rest).into_iter().map(|(n, v)| (n, v, false)));
        let cols = columns(params, &gs, h);
        let w = if cols.is_empty() { DW } else { DW + BLOCK_W };
        slots.extend(side_by_side(&cols[..cols.len().min(1)], DW, 0.0));
        let mut r = Resolved { source: Source::Auto, name: None, w, slots, pages: vec![], search: false, off_card: 0, h: BODY_H };
        r.search = params.len() > 16 || r.shown().len() < params.len();
        return r;
    }
    if let Some(r) = big_knobs(params, &pinned, order, h) { return r; }
    let rest: Vec<usize> = in_order(params.len(), order).into_iter().filter(|i| !pinned.contains(i)).collect();
    let mut gs: Vec<Group> = pin_group.clone().into_iter().collect();
    gs.extend(groups(params, &rest).into_iter().map(|(n, v)| (n, v, false)));
    let per_page = (MAX_W / BLOCK_W) as usize;
    let cols = columns(params, &gs, h);
    if cols.len() <= per_page {
        let w = (cols.len().max(1) as f64 * BLOCK_W).min(MAX_W);
        let mut r = Resolved { source: Source::Auto, name: None, w, slots: side_by_side(&cols, 0.0, 0.0), pages: vec![], search: false, off_card: 0, h: BODY_H };
        r.search = params.len() > 16;
        return r;
    }
    // Pages behind a page line, three columns a page, named by their first block (and last, when it differs). Past
    // MAX_PAGES the rest is a search away.
    let top = 0.5;
    // The pages keep the plug-in's own groups in its order; with a ranking, the "Top" page comes first.
    let mut pages: Vec<Page> = vec![];
    if let Some(o) = order {
        let best: Vec<(usize, Option<String>)> = o.iter().filter(|i| !pinned.contains(i)).take(WIDE_TOP).map(|&i| (i, None)).collect();
        let mut tg: Vec<Group> = pin_group.clone().into_iter().collect();
        tg.push(("Top".to_string(), best, false));
        let tc = columns(params, &tg, h - top);
        pages.push(Page { name: "Top".to_string(), slots: side_by_side(&tc[..tc.len().min(per_page)], 0.0, top) });
        let natural: Vec<usize> = (0..params.len()).filter(|i| !pinned.contains(i)).collect();
        gs = groups(params, &natural).into_iter().map(|(n, v)| (n, v, false)).collect();
    }
    let cols = columns(params, &gs, h - top);
    let room = MAX_PAGES - pages.len();
    for chunk in cols.chunks(per_page).take(room) {
        let names: Vec<&str> = chunk.iter().flatten().filter(|p| p.kind == Kind::Block).filter_map(|p| p.text.as_deref()).collect();
        let (first, last) = (names.first().copied().unwrap_or(""), names.last().copied().unwrap_or(""));
        let name = if first == last { first.to_string() } else { format!("{first} – {last}") };
        pages.push(Page { name, slots: side_by_side(chunk, 0.0, top) });
    }
    let w = MAX_W;
    let slots = vec![Placed::words(Kind::Page, [0.0, 0.0, w, 0.5], &format!("{} pages", pages.len()))];
    Resolved { source: Source::Auto, name: None, w, slots, pages, search: true, off_card: 0, h: BODY_H }
}

/// Big knobs (Leo 2026-12-04, "Big knobs (Live)" for a card whose few controls left its body mostly empty): when every
/// parameter is a knob and all of them fit the body as knob cells, Auto lays them out as knobs across it, as Live's
/// small devices do, instead of rows at the top. Up to three are large knobs (two units square) side by side in the
/// middle of the body; four to six are knob cells in two rows, three across. Pins and the ranking keep their order.
pub const BIG_KNOBS: usize = 6;

fn big_knobs(params: &[ParamData], pinned: &[usize], order: Option<&[usize]>, h: f64) -> Option<Resolved> {
    let n = params.len();
    if n == 0 || n > BIG_KNOBS || params.iter().any(|p| row_act(p) != Kind::Knob) { return None; }
    let mut seq: Vec<usize> = pinned.to_vec();
    seq.extend(in_order(n, order).into_iter().filter(|i| !pinned.contains(i)));
    let snap = |v: f64| (v / SNAP).floor() * SNAP;
    let (w, slots): (f64, Vec<Placed>) = if n <= 3 {
        let y = snap((h - 2.0) / 2.0);
        (2.0 * n as f64, seq.iter().enumerate().map(|(k, &i)| Placed { pinned: pinned.contains(&i), ..Placed::of(Kind::LargeKnob, [2.0 * k as f64, y, 2.0, 2.0], Some(i)) }).collect())
    } else {
        // Two rows, as many columns as it takes: six knobs sit 3 × 2, so a value never runs into the label below it.
        let cols = n.div_ceil(2);
        let gap = snap((h - 2.0) / 3.0);
        (cols as f64, seq.iter().enumerate().map(|(k, &i)| Placed { pinned: pinned.contains(&i), ..Placed::of(Kind::Knob, [(k % cols) as f64, gap + (k / cols) as f64 * (1.0 + gap), 1.0, 1.0], Some(i)) }).collect())
    };
    Some(Resolved { source: Source::Auto, name: None, w, slots, pages: vec![], search: false, off_card: 0, h: BODY_H })
}

/// Pick 14 (Leo 2026-12-04, "Big synths: named tabs, Macros first"): a big instrument's pages are its own parameter
/// groups, one tab each, Macros first and the rest in the plug-in's order (the card shows five tabs, then More).
pub const SYNTH_TABS: usize = 5;
/// An instrument past this many parameters is a big synth (its card has tabs, as search shows past 16).
pub const SYNTH_MIN: usize = 16;

/// The display a synth tab brings, from its group's name: the keyboard on Macros, the filter curve on Filter, the
/// envelope on Amp or Env, the wave on Osc; other tabs are blocks only.
pub fn synth_word(group: &str) -> Option<&'static str> {
    let g = group.to_lowercase();
    if g.contains("macro") { Some("keys") }
    else if g.contains("filt") { Some("filter") }
    else if g.contains("amp") || g.contains("env") { Some("env") }
    else if g.contains("osc") || g.contains("wave") { Some("osc") }
    else { None }
}

/// How many controls a Graphic card shows under its picture (the rest a search away).
pub const GRAPHIC_TOP: usize = 5;

/// The Graphic card (Leo 2026-12-04, pins on the Graphic plug-in cards page: option 1's picture with option 3's rows):
/// the plug-in's picture (`word`, three units wide) over its top `GRAPHIC_TOP` controls in their ranking (`order`, pins
/// first) as rows, and a search for the rest under them. Without a picture, its top four as big knobs (Live's small
/// devices) when they are knobs, else as rows.
pub fn graphic(params: &[ParamData], order: &[usize], word: Option<&str>, h: f64) -> Resolved {
    const DW: f64 = 3.0;
    let h = ((h.max(BODY_H) / ROW).floor() * ROW).max(BODY_H);
    let Some(word) = word else {
        let mut r = auto_only(params, &top(order, 4), h);
        r.w = r.w.min(DW);
        r.search = params.len() > 4;
        return r;
    };
    let rows = top(order, GRAPHIC_TOP);
    let more = params.len() > rows.len();
    let foot = if more { 0.5 } else { 0.0 };
    let rows_h = rows.len() as f64 * ROW;
    let mut slots = vec![Placed { picture: Some(word.to_string()), ..Placed::of(Kind::Display, [0.0, 0.0, DW, (h - rows_h - foot).max(1.0)], None) }];
    let y0 = h - foot - rows_h;
    for (k, &i) in rows.iter().enumerate() {
        slots.push(Placed { label: Some(crate::picture::short_name(&params[i].name)), ..Placed::of(Kind::Row, [0.0, y0 + k as f64 * ROW, DW, ROW], Some(i)) });
    }
    if more { slots.push(Placed::of(Kind::Search, [0.0, h - foot, DW, foot], None)); }
    Resolved { source: Source::Auto, name: None, w: DW, slots, pages: vec![], search: more, off_card: 0, h }
}

/// The picture an instrument's Graphic card shows (it has no effect's picture): the filter curve when it has a cutoff,
/// else its envelope when it has an attack, else the keys.
pub fn inst_word(params: &[ParamData]) -> &'static str {
    let has = |w: &str| params.iter().any(|p| p.name.to_lowercase().contains(w));
    if has("cutoff") { "filter" } else if has("attack") { "env" } else { "keys" }
}

/// A big instrument's card (pick 14): a page per parameter group (three or more groups, else None), Macros first, pins
/// as the first page's first block; a tab with a display has it three units wide on its left, its blocks beside it, and
/// what doesn't fit is a search away.
pub fn synth_tabs(params: &[ParamData], pins: &[String], h: f64) -> Option<Resolved> {
    const DW: f64 = 3.0;
    let h = ((h.max(BODY_H) / ROW).floor() * ROW).max(BODY_H);
    let mut pinned: Vec<usize> = vec![];
    for p in pins { if let Some(i) = find(params, p) && !pinned.contains(&i) { pinned.push(i); } }
    let rest: Vec<usize> = (0..params.len()).filter(|i| !pinned.contains(i)).collect();
    let mut gs = groups(params, &rest);
    if gs.len() < 3 { return None; }
    if let Some(m) = gs.iter().position(|g| g.0.to_lowercase().contains("macro")) { let g = gs.remove(m); gs.insert(0, g); }
    let top = 0.5;
    let mut w: f64 = 0.0;
    let mut pages: Vec<Page> = vec![];
    for (k, (name, items)) in gs.into_iter().enumerate() {
        let word = synth_word(&name);
        let x0 = if word.is_some() { DW } else { 0.0 };
        let mut g: Vec<Group> = vec![];
        if k == 0 && !pinned.is_empty() { g.push(("Pinned".to_string(), pinned.iter().map(|&i| (i, None)).collect(), true)); }
        g.push((name.clone(), items, false));
        let cols = columns(params, &g, h - top);
        let fit = ((MAX_W - x0) / BLOCK_W).floor() as usize;
        let n = cols.len().min(fit);
        let mut slots: Vec<Placed> = vec![];
        if let Some(wd) = word { slots.push(Placed { picture: Some(wd.to_string()), ..Placed::of(Kind::Display, [0.0, top, DW, h - top], None) }); }
        slots.extend(side_by_side(&cols[..n], x0, top));
        w = w.max(x0 + n as f64 * BLOCK_W);
        pages.push(Page { name, slots });
    }
    let w = w.clamp(BLOCK_W * 2.0, MAX_W);
    let slots = vec![Placed::words(Kind::Page, [0.0, 0.0, w, 0.5], &format!("{} pages", pages.len()))];
    Some(Resolved { source: Source::Auto, name: None, w, slots, pages, search: true, off_card: 0, h: BODY_H })
}

/// Pick 15 (Leo 2026-12-04, "Small instruments and your devices"): an instrument of a few knobs (a device made with
/// Claude) is four cells: its oscillator as the display (two units square, the wave named by `shape`), its knobs in
/// two columns beside it, its voices as a number under the display, and a glide knob (a parameter named glide or
/// portamento) as a number beside that. None past six parameters or for anything but knobs.
pub fn small_inst(params: &[ParamData], pins: &[String], order: Option<&[usize]>, h: f64, shape: &str, voices: usize) -> Option<Resolved> {
    let n = params.len();
    if n == 0 || n > BIG_KNOBS || params.iter().any(|p| row_act(p) != Kind::Knob) { return None; }
    let h = ((h.max(BODY_H) / ROW).floor() * ROW).max(BODY_H);
    let is_glide = |p: &ParamData| { let l = p.name.to_lowercase(); l.contains("glide") || l.contains("porta") };
    let glide = params.iter().position(is_glide);
    let mut pinned: Vec<usize> = vec![];
    for p in pins { if let Some(i) = find(params, p) && !pinned.contains(&i) && Some(i) != glide { pinned.push(i); } }
    let mut seq = pinned.clone();
    seq.extend(in_order(n, order).into_iter().filter(|i| !pinned.contains(i) && Some(*i) != glide));
    let snap = |v: f64| (v / SNAP).floor() * SNAP;
    let mut slots = vec![
        Placed { picture: Some("osc".into()), text: Some(shape.to_string()), ..Placed::of(Kind::Display, [0.0, 0.0, 2.0, h - 1.0], None) },
        Placed { picture: Some("voices".into()), text: Some(voices.to_string()), ..Placed::of(Kind::Display, [0.0, h - 1.0, 1.0, 1.0], None) },
    ];
    if let Some(g) = glide { slots.push(Placed { label: Some("Glide".into()), ..Placed::of(Kind::Field, [1.0, h - 1.0, 1.0, 1.0], Some(g)) }); }
    let rows = seq.len().div_ceil(2).max(1);
    let gap = snap((h - rows as f64) / (rows as f64 + 1.0));
    for (k, &i) in seq.iter().enumerate() {
        slots.push(Placed { pinned: pinned.contains(&i), ..Placed::of(Kind::Knob, [2.0 + (k % 2) as f64, gap + (k / 2) as f64 * (1.0 + gap), 1.0, 1.0], Some(i)) });
    }
    let w = if seq.len() > 1 { 4.0 } else { 3.0 };
    Some(Resolved { source: Source::Auto, name: None, w, slots, pages: vec![], search: false, off_card: 0, h: BODY_H })
}

/// Pick 16 (Leo 2026-12-04, "MIDI devices: the notes are the picture"): a MIDI device's display is its notes, `dw`
/// units wide down the whole body ("seq": a step sequencer's note grid with its lane tabs; "arp": an arpeggiator's
/// order and held notes), its knobs as blocks in one column beside it; the rest is a search away.
pub fn midi_card(params: &[ParamData], pins: &[String], order: Option<&[usize]>, h: f64, word: &str, dw: f64) -> Resolved {
    let h = ((h.max(BODY_H) / ROW).floor() * ROW).max(BODY_H);
    let mut pinned: Vec<usize> = vec![];
    for p in pins { if let Some(i) = find(params, p) && !pinned.contains(&i) { pinned.push(i); } }
    let mut gs: Vec<Group> = (!pinned.is_empty()).then(|| ("Pinned".to_string(), pinned.iter().map(|&i| (i, None)).collect(), true)).into_iter().collect();
    let rest: Vec<usize> = in_order(params.len(), order).into_iter().filter(|i| !pinned.contains(i)).collect();
    gs.extend(groups(params, &rest).into_iter().map(|(n, v)| (n, v, false)));
    let cols = if params.is_empty() { vec![] } else { columns(params, &gs, h) };
    let mut slots = vec![Placed { picture: Some(word.to_string()), ..Placed::of(Kind::Display, [0.0, 0.0, dw, h], None) }];
    slots.extend(side_by_side(&cols[..cols.len().min(1)], dw, 0.0));
    let w = if cols.is_empty() { dw } else { dw + BLOCK_W };
    let mut r = Resolved { source: Source::Auto, name: None, w, slots, pages: vec![], search: false, off_card: 0, h: BODY_H };
    r.search = r.shown().len() < params.len();
    r
}

/// Pick 8 (Leo 2026-12-04, "One ranked list fills any width"): a narrow card shows its first 5 controls, a wide card's
/// first page its first 18, whatever the plug-in (a 1,204-parameter synth and a 2-knob device follow the same rule).
pub const NARROW_TOP: usize = 5;
pub const WIDE_TOP: usize = 18;

/// What orders an Auto card's controls besides its pins: values changed (Claude's newest ask, a sound being surfed),
/// automated (a lane plays them), and how often this person turned each on an Auto card (parameter id → turns).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Signals { pub changed: BTreeSet<String>, pub automated: BTreeSet<String>, pub used: BTreeMap<String, u32> }

impl Signals {
    pub fn is_empty(&self) -> bool { self.changed.is_empty() && self.automated.is_empty() && self.used.is_empty() }
}

/// The card's controls ranked (pick 8): pinned (in pin order), then changed, then automated, then the ones used most
/// (more turns first), then the plug-in's order. Each tier keeps the plug-in's order inside it.
pub fn ranked(params: &[ParamData], pins: &[String], sig: &Signals) -> Vec<usize> {
    let mut out: Vec<usize> = vec![];
    for p in pins { if let Some(i) = find(params, p) && !out.contains(&i) { out.push(i); } }
    let tier = |out: &mut Vec<usize>, f: &dyn Fn(&ParamData) -> bool| { for (i, p) in params.iter().enumerate() { if f(p) && !out.contains(&i) { out.push(i); } } };
    tier(&mut out, &|p| sig.changed.contains(&p.id));
    tier(&mut out, &|p| sig.automated.contains(&p.id));
    let mut used: Vec<(usize, u32)> = params.iter().enumerate().filter_map(|(i, p)| sig.used.get(&p.id).filter(|n| **n > 0).map(|n| (i, *n))).filter(|(i, _)| !out.contains(i)).collect();
    used.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    out.extend(used.into_iter().map(|(i, _)| i));
    tier(&mut out, &|_| true);
    out
}

/// The first `n` of a ranking, for a narrow card (`NARROW_TOP`) or a wide card's first page (`WIDE_TOP`).
pub fn top(order: &[usize], n: usize) -> Vec<usize> { order.iter().take(n).copied().collect() }

/// Indices 0..n in `order` (all of them, the rest after in their own order), else in their own order.
fn in_order(n: usize, order: Option<&[usize]>) -> Vec<usize> {
    let Some(o) = order else { return (0..n).collect() };
    let mut v: Vec<usize> = o.iter().copied().filter(|&i| i < n).collect();
    for i in 0..n { if !v.contains(&i) { v.push(i); } }
    v
}

/// The chain's views (card system pick 7, Leo 2026-12-04): the same cards, filtered and sized. Graphic, the default
/// (Leo 2026-12-04, "i want it to be more graphic on default not detailed"), is each plug-in's picture over its top five
/// controls with the rest a search away (`graphic`); Detailed is the cards with every block; Compact makes every card one
/// column; Mix keeps the level controls; Review keeps what Claude's newest ask changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum View { #[default] Graphic, Detailed, Compact, Mix, Review }

impl View {
    pub const ALL: [View; 5] = [View::Graphic, View::Detailed, View::Compact, View::Mix, View::Review];
    pub fn label(self) -> &'static str { match self { View::Graphic => "Graphic", View::Detailed => "Detailed", View::Compact => "Compact", View::Mix => "Mix", View::Review => "Review" } }
    /// Kept in prefs: "regular" (the default before Detailed came) is Graphic.
    pub fn code(self) -> &'static str { match self { View::Graphic => "regular", View::Detailed => "detailed", View::Compact => "compact", View::Mix => "mix", View::Review => "review" } }
    pub fn from_code(c: &str) -> View { View::ALL.into_iter().find(|v| v.code() == c).unwrap_or_default() }
}

/// A level control by its name: gain, level, volume, output and input, mix and dry/wet, threshold, makeup, drive, trim,
/// ceiling (whole words, any case).
pub fn is_level(p: &ParamData) -> bool {
    const WORDS: &[&str] = &["gain", "level", "volume", "vol", "output", "out", "input", "in", "mix", "dry", "wet", "dry/wet", "threshold", "thresh", "makeup", "drive", "trim", "ceiling"];
    p.name.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '/').any(|w| WORDS.contains(&w))
}

/// Auto over only the parameters `keep` (indices into `params`), its slots naming the indices in `params`.
pub fn auto_only(params: &[ParamData], keep: &[usize], h: f64) -> Resolved {
    let sub: Vec<ParamData> = keep.iter().filter_map(|&i| params.get(i).cloned()).collect();
    let mut r = auto_h(&sub, &[], None, h);
    let back = |i: &mut Option<usize>| { if let Some(x) = i { *x = keep[*x]; } };
    for s in r.slots.iter_mut() { back(&mut s.param); back(&mut s.param_y); }
    for pg in r.pages.iter_mut() { for s in pg.slots.iter_mut() { back(&mut s.param); back(&mut s.param_y); } }
    r.search = r.search || keep.len() < params.len();
    r
}

/// One column of `r`: its first page's first column, the rest behind the search (Compact).
pub fn one_column(r: &mut Resolved) {
    if r.w <= BLOCK_W && r.pages.is_empty() { return; }
    let mut slots = if r.pages.is_empty() { std::mem::take(&mut r.slots) } else { r.pages[0].slots.iter().map(|s| Placed { at: [s.at[0], s.at[1] - 0.5, s.at[2], s.at[3]], ..s.clone() }).collect() };
    slots.retain(|s| s.at[0] < BLOCK_W - 1e-9 && s.kind != Kind::Page);
    for s in slots.iter_mut() { s.at[2] = s.at[2].min(BLOCK_W - s.at[0]); }
    r.slots = slots;
    r.pages.clear();
    r.w = BLOCK_W;
    r.search = true;
}

/// Pick 9, fit on open (Leo 2026-12-04): a chain `over` px wider than its room when it opens narrows cards from the
/// far end until it fits. `cards` in chain order: what narrowing each saves and whether it may (Auto, not selected,
/// not a look the person made). Returns which to narrow; nothing when the chain fits.
pub fn fit_from_end(cards: &[(f32, bool)], over: f32) -> Vec<bool> {
    let mut out = vec![false; cards.len()];
    let mut left = over;
    for (i, (save, can)) in cards.iter().enumerate().rev() {
        if left <= 0.0 { break; }
        if *can && *save > 0.0 { out[i] = true; left -= save; }
    }
    out
}

/// Auto's body stretched across a card held wider than its columns (a long name, a device's lines): every column
/// widens alike, so no part of the card stands empty (Leo's pins on Blocks: no free space). Looks keep their places.
pub fn widen(r: &mut Resolved, w: f64) {
    if r.source != Source::Auto || !r.pages.is_empty() || r.w <= 0.0 || w <= r.w { return; }
    let k = w / r.w;
    for s in r.slots.iter_mut() { s.at[0] *= k; s.at[2] *= k; }
    r.w = w;
}

/// A picture's word as a block's title ("dyn" is "Dynamics").
fn title_of(word: &str) -> String {
    match word {
        "eq" => "EQ".into(), "dyn" => "Dynamics".into(), "trem" => "Tremolo".into(), "mod" => "Modulation".into(), "sat" => "Saturation".into(),
        "deess" => "De-esser".into(), "denoise" => "Denoise".into(), "crush" => "Bit Crusher".into(),
        w => { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }
    }
}

/// The layers of a card, top first: what this person tries (AA, AE), Mine, the device's.
#[derive(Clone, Debug, Default)]
pub struct Layers { pub trying: Option<(Look, Source)>, pub mine: Option<Look>, pub device: Option<Look> }

/// CF: the card's body from its layers (else Auto), with the pins kept. `fill` lets Auto fill a gone parameter's slot
/// (the card does; Edit Look shows it dashed).
pub fn resolve(params: &[ParamData], layers: &Layers, pins: &[String], display: Option<&Display>, fill: bool) -> Resolved { resolve_h(params, layers, pins, display, fill, BODY_H) }

/// `resolve` with Auto in a body `h` units tall (a look file keeps its 3).
pub fn resolve_h(params: &[ParamData], layers: &Layers, pins: &[String], display: Option<&Display>, fill: bool, h: f64) -> Resolved {
    let pick = layers.trying.clone()
        .or_else(|| layers.mine.clone().map(|l| (l, Source::Mine)))
        .or_else(|| layers.device.clone().map(|l| (l, Source::Device)));
    let Some((look, source)) = pick else { return auto_h(params, pins, display, h) };
    let mut r = apply(params, &look, fill);
    r.source = source;
    keep_pins(params, &mut r, pins);
    r
}

/// A look's slots with their parameters found (by id, then by name); a missing one is a dashed slot, which Auto fills
/// with the first parameter no slot holds that fits its control when `fill`.
pub fn apply(params: &[ParamData], look: &Look, fill: bool) -> Resolved {
    let mut slots: Vec<Placed> = look.slots.iter().map(|s| {
        let mut p = Placed::of(s.kind, s.at, None);
        p.text = s.text.clone();
        p.squash = s.squash;
        p.picture = s.picture.clone();
        if let Some(want) = &s.param {
            match find(params, want).filter(|i| s.kind.fits(params[*i].steps)) { Some(i) => p.param = Some(i), None => p.gone = Some(want.clone()) }
        }
        if let Some(want) = &s.param_y {
            match find(params, want) { Some(i) => p.param_y = Some(i), None => if p.gone.is_none() { p.gone = Some(want.clone()) } }
        }
        p
    }).collect();
    if fill {
        let mut used: BTreeSet<usize> = slots.iter().flat_map(|s| [s.param, s.param_y]).flatten().collect();
        for s in slots.iter_mut().filter(|s| s.gone.is_some() && s.kind != Kind::Xy) {
            if let Some(i) = (0..params.len()).find(|i| !used.contains(i) && s.kind.fits(params[*i].steps)) {
                used.insert(i);
                s.param = Some(i);
                s.gone = None;
                s.filled = true;
            }
        }
    }
    let mut r = Resolved { source: Source::Mine, name: look.name.clone(), w: look.w, slots, pages: vec![], search: false, off_card: 0, h: BODY_H };
    r.search = r.shown().len() < params.len();
    r
}

/// Pins on a look: a pinned parameter already on the card gets the dot; else it takes the first free 1 x 1 place, else
/// a new column (to 6 units), else it is counted off the card.
pub fn keep_pins(params: &[ParamData], r: &mut Resolved, pins: &[String]) {
    for p in pins {
        let Some(i) = find(params, p) else { continue };
        if let Some(s) = r.slots.iter_mut().find(|s| s.param == Some(i) || s.param_y == Some(i)) { s.pinned = true; continue; }
        loop {
            if let Some(at) = free(&r.slots, r.w) { r.slots.push(Placed { pinned: true, ..Placed::of(Kind::Knob, at, Some(i)) }); break; }
            if r.w + 1.0 > MAX_W + 1e-9 { r.off_card += 1; break; }
            r.w += 1.0;
        }
    }
}

/// The first 1 x 1 place on the quarter grid that no slot covers, top row first.
pub fn free(slots: &[Placed], w: f64) -> Option<[f64; 4]> {
    let steps = |n: f64| (0..=((n - 1.0) / SNAP).round() as i64).map(|k| k as f64 * SNAP);
    for y in steps(BODY_H) {
        for x in steps(w) {
            let at = [x, y, 1.0, 1.0];
            if !slots.iter().any(|s| overlap(s.at, at)) { return Some(at); }
        }
    }
    None
}

/// A look from a resolved card (Edit Look starts from what the card shows; Auto's pages give their first page).
pub fn to_look(params: &[ParamData], r: &Resolved, page: usize) -> Look {
    let mut slots: Vec<Slot> = vec![];
    for p in r.slots.iter().chain(r.pages.get(page).map(|p| p.slots.as_slice()).unwrap_or(&[])) {
        if p.kind == Kind::Page { continue; }
        let mut s = Slot::new(p.kind, p.at, p.param.map(|i| params[i].id.as_str()).or(p.gone.as_deref()));
        s.param_y = p.param_y.map(|i| params[i].id.clone());
        s.text = p.text.clone();
        s.squash = p.squash;
        s.picture = if p.kind == Kind::Display { None } else { p.picture.clone() };
        slots.push(s);
    }
    Look { name: r.name.clone(), plugin: None, w: r.w, slots }
}

// ---------------------------------------------------------------------------------------------------------------
// Ask Agent for a Look (AA): the desk, the prompt, the sealed run.

/// The desk a run works in: params.json (the plug-in's parameter data) and look.toml (the look to start from, and
/// what the agent writes with `togeda look write .`).
pub fn write_desk(desk: &Path, plugin: &str, name: &str, kit: bool, params: &[ParamData], base: Option<&Look>) -> std::io::Result<()> {
    std::fs::create_dir_all(desk)?;
    let ps: Vec<serde_json::Value> = params.iter().map(|p| serde_json::json!({
        "id": p.id, "name": p.name, "unit": p.unit, "steps": p.steps, "range": p.range.map(|(a, b)| vec![a, b]), "choices": p.choices, "group": p.group, "button": p.button,
    })).collect();
    std::fs::write(desk.join("params.json"), serde_json::to_string_pretty(&serde_json::json!({ "plugin": plugin, "name": name, "kit": kit, "params": ps }))?)?;
    let look = desk.join("look.toml");
    match base { Some(b) => std::fs::write(&look, to_toml(b))?, None => { let _ = std::fs::remove_file(&look); } }
    Ok(())
}

/// The agent's task: the person's words, the plug-in's parameters and the format; it may only write a look file.
pub fn prompt(name: &str, words: &str, params: &[ParamData], base: Option<&Look>) -> String {
    let list: Vec<String> = params.iter().take(400).map(|p| {
        let mut l = format!("{} | {}", p.id, p.name);
        if !p.unit.is_empty() { l += &format!(" | {}", p.unit); }
        if p.steps > 0 { l += &format!(" | {} steps", p.steps); }
        if !p.choices.is_empty() { l += &format!(" | {}", togeda_device::choices_text(&p.choices)); }
        if let Some(g) = &p.group { l += &format!(" | group {g}"); }
        l
    }).collect();
    let more = if params.len() > 400 { format!("\n(and {} more: `togeda look show .` lists them all)", params.len() - 400) } else { String::new() };
    let start = match base { Some(b) => format!("The card's look now (start from it when the words ask for a change):\n{}", to_toml(b)), None => "The card has no look file now (Auto).".into() };
    format!(
        "You make the card of the plug-in {name} in the Togeda app (a DAW). You may only write one look file: \
run `togeda look write . --toml '<the whole file>'`, which checks it and keeps it, or says what's wrong so you can fix it and run it again. \
`togeda look show .` lists the parameters, `togeda look format` the format. Nothing else can be drawn: only the controls below, on the unit grid. \
Pick the few parameters a person turns most for what they asked, give big controls to what matters, group what belongs together, and keep it tidy. \
Answer in one short line on what you made.\n\n{}\nParameters (id | name | unit | steps | group):\n{}{more}\n\n{start}\n\nThe person's words: {words}",
        format_help(), list.join("\n"))
}

/// The person's own shell starts Claude Code sealed (as Ask Agent: no settings or MCP, dontAsk), able only to run
/// `togeda look` and read the desk. Arguments: $1 desk, $2 prompt, $3 stdout file, $4 stderr file.
pub const SCRIPT: &str = "cd \"$1\" || exit 9; export PATH=\"$HOME/.togeda/bin:$PATH:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin\" TOGEDA_AGENT=claude; \
command -v claude >/dev/null 2>&1 || exit 127; command -v togeda >/dev/null 2>&1 || exit 126; \
exec claude -p \"$2\" --output-format json --setting-sources '' --strict-mcp-config --permission-mode dontAsk \
--tools Bash,Read --allowedTools 'Bash(togeda look:*)' 'Bash(togeda look *)' 'Read(./**)' > \"$3\" 2> \"$4\"";

/// The shell's arguments for a run on `desk` (`zsh -lc SCRIPT zsh $1 …`).
pub fn args(desk: &Path, prompt: &str) -> Vec<String> {
    let s = |p: PathBuf| p.to_string_lossy().into_owned();
    vec!["-lc".into(), SCRIPT.into(), "zsh".into(), s(desk.to_path_buf()), prompt.into(), s(desk.join("run.json")), s(desk.join("run.err"))]
}

/// What a finished run left: its look file, checked again (whatever the agent did, only a checked look is played).
pub fn result(desk: &Path, params: &[ParamData], kit: bool) -> Result<Look, String> {
    let src = read_small(&desk.join("look.toml")).ok_or("Claude wrote no look.")?;
    let l = parse(&src)?;
    check(&l, params, kit)?;
    Ok(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(id: &str, name: &str, steps: i64) -> ParamData { ParamData { id: id.into(), name: name.into(), steps, ..Default::default() } }
    fn ids(r: &Resolved, params: &[ParamData]) -> Vec<String> { r.slots.iter().filter_map(|s| s.param.map(|i| params[i].id.clone())).collect() }

    #[test]
    fn a_few_knobs_are_big_knobs_across_the_body() {
        // Tape Wobble: two knobs, large, side by side in the middle of a 3-unit body.
        let ps = vec![p("d", "Depth", 0), p("s", "Speed", 0)];
        let r = auto(&ps, &[], None);
        assert_eq!((r.w, r.search), (4.0, false));
        assert_eq!(r.slots.iter().map(|s| (s.kind, s.at)).collect::<Vec<_>>(), [(Kind::LargeKnob, [0.0, 0.5, 2.0, 2.0]), (Kind::LargeKnob, [2.0, 0.5, 2.0, 2.0])]);
        // Five knobs: knob cells in two rows, three across; a pin leads.
        let ps: Vec<ParamData> = ["a", "b", "c", "d", "e"].iter().map(|n| p(n, &n.to_uppercase(), 0)).collect();
        let r = auto(&ps, &["c".into()], None);
        assert_eq!((r.w, r.slots.len(), r.slots[0].kind, r.slots[0].pinned), (3.0, 5, Kind::Knob, true));
        assert_eq!(r.slots.iter().map(|s| s.at[0]).collect::<Vec<_>>(), [0.0, 1.0, 2.0, 0.0, 1.0]);
        assert_eq!(ids(&r, &ps), ["c", "a", "b", "d", "e"]);
        assert!(r.slots.iter().all(|s| s.at[1] + s.at[3] <= BODY_H));
        // A menu among them, or seven knobs: rows as before.
        let mut m = ps.clone();
        m[4] = p("e", "Mode", 3);
        assert!(auto(&m, &[], None).slots.iter().any(|s| s.kind == Kind::Block));
        let seven: Vec<ParamData> = (0..7).map(|i| p(&format!("k{i}"), &format!("K{i}"), 0)).collect();
        assert!(auto(&seven, &[], None).slots.iter().any(|s| s.kind == Kind::Block));
    }

    #[test]
    fn a_big_synth_has_a_tab_per_group_macros_first_each_with_its_display() {
        // The plug-in's own groups (VST3 units, AU groups, CLAP modules; a device's [groups]).
        let names = [("Osc", "Shape"), ("Osc", "Tune"), ("Filter", "Cutoff"), ("Filter", "Resonance"), ("Amp", "Attack"), ("Amp", "Release"), ("LFO", "Rate"), ("LFO", "Depth"), ("Macros", "Bright"), ("Macros", "Motion")];
        let ps: Vec<ParamData> = names.iter().enumerate().map(|(i, (g, n))| ParamData { group: Some(g.to_string()), ..p(&format!("p{i}"), n, 0) }).collect();
        let r = synth_tabs(&ps, &["p6".into()], BODY_H).unwrap();
        assert_eq!(r.pages.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Macros", "Osc", "Filter", "Amp", "LFO"]);
        let word = |k: usize| r.pages[k].slots.iter().find(|s| s.kind == Kind::Display).and_then(|s| s.picture.clone());
        assert_eq!((word(0).as_deref(), word(1).as_deref(), word(2).as_deref(), word(3).as_deref(), word(4)), (Some("keys"), Some("osc"), Some("filter"), Some("env"), None));
        // The pin leads the first page; nothing reaches past the card.
        assert!(r.pages[0].slots.iter().any(|s| s.pinned && s.param == Some(6)));
        assert!(r.pages.iter().flat_map(|p| &p.slots).all(|s| s.at[0] + s.at[2] <= r.w + 1e-9));
        assert!(r.search && r.slots[0].kind == Kind::Page);
        // Two groups are not a big synth.
        assert!(synth_tabs(&ps[..4], &[], BODY_H).is_none());
    }

    #[test]
    fn a_small_instrument_is_its_wave_its_knobs_its_voices_and_glide() {
        let ps: Vec<ParamData> = [("cut", "Cutoff"), ("res", "Resonance"), ("att", "Attack"), ("glide", "Glide"), ("rel", "Release")].iter().map(|(i, n)| p(i, n, 0)).collect();
        let r = small_inst(&ps, &["rel".into()], None, BODY_H, "saw", 4).unwrap();
        assert_eq!(r.w, 4.0);
        assert_eq!((r.slots[0].picture.as_deref(), r.slots[0].text.as_deref(), r.slots[0].at), (Some("osc"), Some("saw"), [0.0, 0.0, 2.0, BODY_H - 1.0]));
        assert_eq!((r.slots[1].picture.as_deref(), r.slots[1].text.as_deref()), (Some("voices"), Some("4")));
        assert_eq!((r.slots[2].kind, r.slots[2].param), (Kind::Field, Some(3)));
        let knobs: Vec<usize> = r.slots.iter().filter(|s| s.kind == Kind::Knob).filter_map(|s| s.param).collect();
        assert_eq!(knobs, [4, 0, 1, 2], "the pin leads; glide is a number, not a knob");
        assert!(r.slots.iter().all(|s| s.at[0] + s.at[2] <= r.w && s.at[1] + s.at[3] <= BODY_H));
        // A menu among them, or seven: not a small instrument.
        let mut m = ps.clone();
        m[0] = p("cut", "Mode", 3);
        assert!(small_inst(&m, &[], None, BODY_H, "saw", 4).is_none());
    }

    #[test]
    fn a_midi_device_is_its_notes_with_its_knobs_beside() {
        let ps: Vec<ParamData> = ["Root", "Swing", "Gate"].iter().enumerate().map(|(i, n)| p(&format!("k{i}"), n, 0)).collect();
        let r = midi_card(&ps, &[], None, BODY_H, "seq", 4.0);
        assert_eq!((r.w, r.slots[0].picture.as_deref(), r.slots[0].at), (6.0, Some("seq"), [0.0, 0.0, 4.0, BODY_H]));
        assert_eq!(r.slots.iter().filter(|s| s.kind == Kind::Row).count(), 3);
        assert!(!r.search);
        // No knobs: the display alone.
        assert_eq!(midi_card(&[], &[], None, BODY_H, "arp", 3.0).w, 3.0);
    }

    #[test]
    fn controls_rank_pinned_changed_automated_used_then_the_plug_ins_order() {
        let ps: Vec<ParamData> = ["a", "b", "c", "d", "e", "f", "g"].iter().map(|n| p(n, &n.to_uppercase(), 0)).collect();
        let mut sig = Signals::default();
        assert_eq!(ranked(&ps, &[], &sig), [0, 1, 2, 3, 4, 5, 6]);
        sig.changed.insert("f".into());
        sig.automated.insert("d".into());
        sig.automated.insert("f".into());
        sig.used.insert("b".into(), 2);
        sig.used.insert("g".into(), 9);
        sig.used.insert("c".into(), 0);
        // pin e, then changed f, automated d (f already placed), used g (9) before b (2), then the rest in order.
        assert_eq!(ranked(&ps, &["e".into()], &sig), [4, 5, 3, 6, 1, 0, 2]);
        assert_eq!(top(&ranked(&ps, &["e".into()], &sig), NARROW_TOP), [4, 5, 3, 6, 1]);
    }

    #[test]
    fn a_ranking_orders_blocks_and_rows_and_a_paged_card_starts_on_top() {
        // Two groups: the used Out control brings its block first, its rows in rank order.
        let ps = vec![p("a", "Mod Rate", 0), p("b", "Mod Depth", 0), p("c", "Out Mix", 0), p("d", "Out Width", 0), p("e", "Out Sync", 2)];
        let mut sig = Signals::default();
        sig.used.insert("d".into(), 3);
        let r = auto_ranked(&ps, &[], None, BODY_H, &ranked(&ps, &[], &sig));
        assert_eq!(ids(&r, &ps), ["d", "c", "e", "a", "b"]);
        assert_eq!(r.slots[0].text.as_deref(), Some("Out"));
        // No signal: the same card as Auto.
        assert_eq!(auto_ranked(&ps, &[], None, BODY_H, &ranked(&ps, &[], &Signals::default())), auto_h(&ps, &[], None, BODY_H));
        // A big synth: a Top page of the first 18, the used one first, then the plug-in's pages.
        let big: Vec<ParamData> = (0..400).map(|i| p(&format!("p{i}"), &format!("Osc {} Level", i / 4), 0)).collect();
        let mut sig = Signals::default();
        sig.used.insert("p399".into(), 5);
        let r = auto_ranked(&big, &[], None, BODY_H, &ranked(&big, &[], &sig));
        assert_eq!(r.pages[0].name, "Top");
        let first: Vec<String> = r.pages[0].slots.iter().filter_map(|s| s.param.map(|i| big[i].id.clone())).collect();
        assert_eq!(first.len(), WIDE_TOP);
        assert_eq!(first[0], "p399");
        assert!(r.pages.len() <= MAX_PAGES && r.pages[1].name != "Top");
    }

    #[test]
    fn keys_are_file_safe_and_devices_go_by_name() {
        assert_eq!(key_of("AU:aufx:dcmp:appl", "AUDynamicsProcessor"), "AU_aufx_dcmp_appl");
        assert_eq!(key_of("Togeda:Device", "Ducking Delay"), "Togeda Device Ducking Delay");
        assert_eq!(key_of("../x", ""), "_x");
    }

    #[test]
    fn three_params_make_one_block_of_rows_with_its_mode_in_the_corner() {
        let ps = vec![p("t", "Thresh", 0), p("r", "Release", 0), p("m", "Mode", 3)];
        let r = auto(&ps, &[], None);
        assert_eq!((r.w, r.source.clone(), r.pages.len(), r.search), (2.0, Source::Auto, 0, false));
        assert_eq!(r.slots.iter().map(|s| (s.kind, s.at)).collect::<Vec<_>>(), [
            (Kind::Block, [0.0, 0.0, 2.0, BODY_H]),
            (Kind::Menu, [0.75, 0.0, 1.25, 0.25]),
            (Kind::Row, [0.0, 0.25, 2.0, 0.25]), (Kind::Row, [0.0, 0.5, 2.0, 0.25]),
        ]);
        assert_eq!(ids(&r, &ps), ["m", "t", "r"]);
        assert_eq!(r.slots[0].text.as_deref(), Some("Main"));
    }

    #[test]
    fn levels_fill_from_the_middle_of_a_pan_or_a_range_across_zero() {
        let mut g = p("g", "Gain", 0);
        g.range = Some((-12.0, 12.0));
        assert_eq!((zero_of(&g), zero_of(&p("pn", "Pan", 0)), zero_of(&p("m", "Mix", 0))), (0.5, 0.5, 0.0));
        let mut d = p("d", "Drive", 0);
        d.range = Some((-6.0, 18.0));
        assert_eq!(zero_of(&d), 0.25);
    }

    #[test]
    fn three_or_four_short_choices_are_segments_and_longer_ones_a_menu() {
        let mut m = p("m", "Mode", 3);
        m.choices = vec!["A".into(), "B".into(), "C".into()];
        assert_eq!(segments_of(&m).map(|c| c.len()), Some(3));
        m.choices = vec!["Vintage".into(), "Modern".into(), "Clean".into()];
        assert!(segments_of(&m).is_none());
    }

    #[test]
    fn a_group_of_switches_is_a_column_of_buttons_two_to_a_row() {
        let ps = vec![p("a", "Stereo", 2), p("b", "Link", 2), p("c", "Auto", 2)];
        let r = auto(&ps, &[], None);
        assert_eq!(r.slots.iter().map(|s| (s.kind, s.at)).collect::<Vec<_>>(), [
            (Kind::Block, [0.0, 0.0, 2.0, BODY_H]),
            (Kind::Toggle, [0.0, 0.25, 1.0, 0.25]), (Kind::Toggle, [1.0, 0.25, 1.0, 0.25]), (Kind::Toggle, [0.0, 0.5, 1.0, 0.25]),
        ]);
    }

    #[test]
    fn shared_prefixes_make_blocks_stacked_in_a_column() {
        let ps = vec![p("a", "Mod Rate", 0), p("b", "Mod Depth", 0), p("c", "Out Mix", 0), p("d", "Out Width", 0), p("e", "Out Sync", 2), p("f", "Out Voices", 8)];
        let r = auto(&ps, &[], None);
        let blocks: Vec<(&str, [f64; 4])> = r.slots.iter().filter(|s| s.kind == Kind::Block).map(|s| (s.text.as_deref().unwrap(), s.at)).collect();
        assert_eq!(blocks, [("Mod", [0.0, 0.0, 2.0, 0.75]), ("Out", [0.0, 0.75, 2.0, BODY_H - 0.75])], "the last block reaches the foot");
        assert_eq!(r.w, 2.0);
        let rate = r.slots.iter().find(|s| s.param == Some(0)).unwrap();
        assert_eq!(rate.label.as_deref(), Some("Rate"), "the prefix comes off under its block's title");
        assert!(r.slots.iter().all(|s| s.at[1] + s.at[3] <= BODY_H + 1e-9));
        // "Band 2 Gain" groups by "Band 2".
        assert_eq!(prefix("Band 2 Gain").as_deref(), Some("Band 2"));
        assert_eq!(prefix("Gain"), None);
    }

    #[test]
    fn a_taller_card_gives_auto_more_rows_and_the_last_block_still_reaches_the_foot() {
        let ps: Vec<ParamData> = (0..15).map(|i| p(&format!("p{i}"), &format!("Osc A Level {i}"), 0)).collect();
        let r = auto_h(&ps, &[], None, 4.1);
        assert_eq!((r.h, r.w), (4.0, 2.0), "15 rows and a head fit one column 4 units tall");
        assert_eq!(r.slots[0].at, [0.0, 0.0, 2.0, 4.0]);
        assert_eq!(auto_h(&ps, &[], None, 1.0).h, BODY_H, "never shorter than a look file's body");
    }

    #[test]
    fn a_group_taller_than_a_column_goes_on_in_the_next_under_its_title() {
        let ps: Vec<ParamData> = (0..15).map(|i| p(&format!("p{i}"), &format!("Osc A Level {i}"), 0)).collect();
        let r = auto(&ps, &[], None);
        assert_eq!(r.w, 4.0);
        let blocks: Vec<(&str, [f64; 4])> = r.slots.iter().filter(|s| s.kind == Kind::Block).map(|s| (s.text.as_deref().unwrap(), s.at)).collect();
        assert_eq!(blocks, [("Osc A", [0.0, 0.0, 2.0, BODY_H]), ("Osc A", [2.0, 0.0, 2.0, BODY_H])]);
        assert_eq!(r.slots.iter().filter(|s| s.kind == Kind::Row).count(), 15);
    }

    #[test]
    fn a_row_drags_a_knob_switches_two_steps_and_opens_a_menu_for_choices() {
        let mut rate = p("rate", "Rate", 40);
        rate.choices = (0..40).map(|i| format!("1/{i}")).collect();
        assert_eq!(row_act(&rate), Kind::Menu);
        assert_eq!(row_act(&p("semi", "Semitones", 25)), Kind::Knob);
        assert_eq!(row_act(&p("on", "On", 2)), Kind::Toggle);
        assert_eq!(row_act(&p("mode", "Mode", 3)), Kind::Menu);
        assert!(Kind::Menu.fits(64) && !Kind::Menu.fits(65));
    }

    #[test]
    fn a_devices_groups_are_used_as_written() {
        let mut ps = vec![p("time", "Time", 0), p("fb", "Feedback", 0), p("duck", "Duck", 0)];
        ps[0].group = Some("Delay".into());
        ps[1].group = Some("Delay".into());
        ps[2].group = Some("Duck".into());
        let gs = groups(&ps, &[0, 1, 2]);
        assert_eq!(gs.iter().map(|g| g.0.as_str()).collect::<Vec<_>>(), ["Delay", "Duck"]);
    }

    #[test]
    fn many_params_go_behind_a_page_line_with_search() {
        let ps: Vec<ParamData> = (0..120).map(|i| p(&format!("p{i}"), &format!("Osc {} Level {i}", i / 10), 0)).collect();
        let r = auto(&ps, &["p7".into(), "p50".into()], None);
        assert_eq!(r.w, MAX_W);
        assert!(r.search);
        assert_eq!(r.slots[0].kind, Kind::Page);
        assert_eq!(r.slots[0].at, [0.0, 0.0, MAX_W, 0.5]);
        let first = &r.pages[0].slots;
        assert_eq!((first[0].kind, first[0].text.as_deref()), (Kind::Block, Some("Pinned")), "pins are the first block");
        assert!(first[1].pinned && first[2].pinned);
        for pg in &r.pages { assert!(pg.slots.iter().all(|s| s.at[1] >= 0.5 - 1e-9 && s.at[1] + s.at[3] <= BODY_H + 1e-9 && s.at[0] + s.at[2] <= MAX_W + 1e-9), "{}", pg.name); }
        assert_eq!(r.shown().len(), 120, "three columns a page hold every parameter here");
        assert_eq!(r.pages[0].name, "Pinned – Osc 1");
        assert_eq!(r.foot(), "Look: Auto · 2 pinned");
    }

    #[test]
    fn an_eq_gets_its_curve_in_a_block_titled_by_the_picked_band() {
        let mut ps: Vec<ParamData> = (1..=4).flat_map(|b| [p(&format!("f{b}"), &format!("Band {b} Frequency"), 0), p(&format!("g{b}"), &format!("Band {b} Gain"), 0), p(&format!("q{b}"), &format!("Band {b} Q"), 0)]).collect();
        ps.push(p("out", "Output Gain", 0));
        let d = Display { word: "eq".into(), knobs: vec!["f2".into(), "g2".into(), "q2".into()], band: Some("Band 2 · Bell".into()), out: Some("out".into()) };
        let r = auto(&ps, &[], Some(&d));
        assert_eq!((r.slots[0].kind, r.slots[0].text.as_deref(), r.slots[0].at), (Kind::Block, Some("Band 2 · Bell"), [0.0, 0.0, 3.0, BODY_H]));
        assert_eq!((r.slots[1].kind, r.slots[1].at), (Kind::Display, [0.0, 0.25, 3.0, BODY_H - 0.25 - 1.0]), "the picture takes what the rows leave");
        assert_eq!(ids(&r, &ps)[..4], ["f2", "g2", "q2", "out"]);
        assert_eq!(r.w, 5.0, "the other bands in a column beside it");
        assert_eq!((r.search, r.shown().len()), (false, 13), "bands 1, 3 and 4 fill the column");
    }

    #[test]
    fn layers_go_trying_mine_device_auto() {
        let ps = vec![p("a", "A", 0), p("b", "B", 0), p("c", "C", 0)];
        let one = |id: &str| Look { w: 2.0, slots: vec![Slot::new(Kind::Knob, [0.0, 0.0, 1.0, 1.0], Some(id))], ..Default::default() };
        let mut l = Layers { device: Some(one("c")), ..Default::default() };
        assert_eq!((resolve(&ps, &l, &[], None, true).source, ids(&resolve(&ps, &l, &[], None, true), &ps)), (Source::Device, vec!["c".to_string()]));
        l.mine = Some(one("b"));
        assert_eq!(resolve(&ps, &l, &[], None, true).source, Source::Mine);
        l.trying = Some((one("a"), Source::Claude));
        let r = resolve(&ps, &l, &[], None, true);
        assert_eq!((r.source.clone(), r.foot(), ids(&r, &ps)), (Source::Claude, "Look: Claude".to_string(), vec!["a".to_string()]));
        assert_eq!(resolve(&ps, &Layers::default(), &[], None, true).source, Source::Auto);
    }

    #[test]
    fn pins_are_kept_on_every_look() {
        let ps = vec![p("a", "A", 0), p("b", "B", 0), p("c", "C", 0), p("d", "D", 0)];
        // A full 1-wide look: the pin on it gets the dot, the other grows a column.
        let full = Look { w: 1.0, slots: vec![Slot::new(Kind::Knob, [0.0, 0.0, 1.0, 1.0], Some("a")), Slot::new(Kind::Knob, [0.0, 1.0, 1.0, 1.0], Some("b")), Slot::new(Kind::Knob, [0.0, 2.0, 1.0, 1.0], Some("c"))], ..Default::default() };
        let r = resolve(&ps, &Layers { mine: Some(full.clone()), ..Default::default() }, &["b".into(), "d".into()], None, true);
        assert!(r.slots[1].pinned);
        assert_eq!((r.w, r.slots[3].at, r.slots[3].pinned), (2.0, [1.0, 0.0, 1.0, 1.0], true));
        // A 6-wide card with no room left counts the pin off the card.
        let six = Look { w: 6.0, slots: vec![Slot::new(Kind::Display, [0.0, 0.0, 6.0, 3.0], None)], ..Default::default() };
        let r = resolve(&ps, &Layers { mine: Some(six), ..Default::default() }, &["d".into()], None, true);
        assert_eq!((r.off_card, r.w), (1, 6.0));
        assert!(r.foot().contains("1 pinned off the card"));
    }

    #[test]
    fn a_gone_param_is_found_by_name_then_dashed_then_filled_by_auto() {
        let ps = vec![p("time2", "Time", 0), p("fb", "Feedback", 0), p("shimmer", "Shimmer", 0)];
        let look = Look { w: 3.0, slots: vec![
            Slot::new(Kind::LargeKnob, [0.0, 0.0, 2.0, 2.0], Some("wobble")),
            Slot::new(Kind::Knob, [0.0, 2.0, 1.0, 1.0], Some("Time")), // an id that changed: found by its name
            Slot::new(Kind::Knob, [1.0, 2.0, 1.0, 1.0], Some("fb")),
        ], ..Default::default() };
        let dashed = apply(&ps, &look, false);
        assert_eq!(dashed.slots[0].gone.as_deref(), Some("wobble"));
        assert_eq!(dashed.slots[1].param, Some(0));
        let r = resolve(&ps, &Layers { device: Some(look), ..Default::default() }, &[], None, true);
        assert_eq!((r.slots[0].param, r.slots[0].filled, r.slots[0].gone.clone()), (Some(2), true, None));
        assert_eq!(r.foot(), "Look: Device · 1 Auto");
        // Nothing free that fits: it stays dashed and the foot says so.
        let tog = Look { w: 2.0, slots: vec![Slot::new(Kind::Toggle, [0.0, 0.0, 1.0, 0.5], Some("bypass"))], ..Default::default() };
        let r = resolve(&ps, &Layers { mine: Some(tog), ..Default::default() }, &[], None, true);
        assert_eq!(r.foot(), "Look: Mine · 1 gone");
    }

    #[test]
    fn a_look_round_trips_through_the_card() {
        let ps = vec![p("t", "Thresh", 0), p("r", "Release", 0), p("m", "Mode", 3)];
        let r = auto(&ps, &[], None);
        let l = to_look(&ps, &r, 0);
        check(&l, &ps, false).unwrap();
        assert_eq!(apply(&ps, &l, true).slots.iter().map(|s| (s.kind, s.at, s.param)).collect::<Vec<_>>(), r.slots.iter().map(|s| (s.kind, s.at, s.param)).collect::<Vec<_>>());
    }

    #[test]
    fn mine_and_named_looks_live_in_the_looks_folder() {
        let d = tempfile::tempdir().unwrap();
        let l = Look { name: Some("XY Pad".into()), w: 2.0, slots: vec![Slot::new(Kind::Knob, [0.0, 0.0, 1.0, 1.0], Some("a"))], ..Default::default() };
        assert!(mine(d.path(), "k").is_none());
        write_mine(d.path(), "k", &l).unwrap();
        assert_eq!(mine(d.path(), "k").unwrap(), l);
        save_named(d.path(), "k", &Look { name: Some("Filter/Only".into()), ..l.clone() }).unwrap();
        assert_eq!(saved(d.path(), "k").iter().map(|x| x.name.clone().unwrap()).collect::<Vec<_>>(), ["Filter/Only"]);
        assert!(d.path().join("k/Filter_Only.toml").exists(), "a name can't leave the folder");
        remove_mine(d.path(), "k").unwrap();
        assert!(mine(d.path(), "k").is_none());
        assert_eq!(saved(d.path(), "k").len(), 2, "Mine's named copy stays in the list");
    }

    #[test]
    fn a_devices_look_comes_from_its_settings() {
        let src = "name = \"Wide\"\n[params]\nwidth = { range = [0, 1], default = 0.5 }\n[blocks]\nout = { kind = \"pan\", pan = \"width - 0.5\" }\n[look]\nsize = [2, 3]\n[[look.slot]]\nat = [0, 0, 2, 2]\ncontrol = \"large-knob\"\nparam = \"width\"\n";
        let d = togeda_device::read(src).unwrap();
        let (state, _) = crate::devices::slot_settings(&d);
        let l = device_look(&state).unwrap();
        assert_eq!((l.w, l.slots[0].kind), (2.0, Kind::LargeKnob));
        assert!(device_look("not base64!").is_none());
    }

    #[test]
    fn the_look_run_is_sealed_and_only_writes_a_checked_look() {
        for need in ["--setting-sources ''", "--strict-mcp-config", "--permission-mode dontAsk", "--tools Bash,Read", "'Bash(togeda look:*)'", "'Read(./**)'"] {
            assert!(SCRIPT.contains(need), "{need}");
        }
        assert!(!SCRIPT.contains("'Bash(togeda:*)'"), "no other togeda command");
        let d = tempfile::tempdir().unwrap();
        let ps = vec![p("gain", "Gain", 0), p("mode", "Mode", 2)];
        write_desk(d.path(), "AU:x", "Comp", false, &ps, None).unwrap();
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(d.path().join("params.json")).unwrap()).unwrap();
        assert_eq!(j["params"][1]["steps"], 2);
        assert_eq!(result(d.path(), &ps, false).unwrap_err(), "Claude wrote no look.");
        std::fs::write(d.path().join("look.toml"), "size = [2, 3]\n[[slot]]\nat = [0, 0]\ncontrol = \"toggle\"\nparam = \"gain\"\n").unwrap();
        assert!(result(d.path(), &ps, false).unwrap_err().contains("toggle holds"));
        std::fs::write(d.path().join("look.toml"), "size = [2, 3]\n[[slot]]\nat = [0, 0]\ncontrol = \"knob\"\nparam = \"gain\"\n").unwrap();
        assert_eq!(result(d.path(), &ps, false).unwrap().slots.len(), 1);
        let pr = prompt("Comp", "big gain knob", &ps, None);
        assert!(pr.contains("gain | Gain") && pr.contains("mode | Mode | 2 steps") && pr.ends_with("big gain knob") && pr.contains("togeda look write"));
        let a = args(d.path(), &pr);
        assert_eq!(&a[..3], ["-lc", SCRIPT, "zsh"]);
    }
    #[test]
    fn a_card_held_wider_than_autos_columns_stretches_them_to_its_edge() {
        // A switch among them keeps rows (two knobs alone are big knobs).
        let ps = vec![ParamData { id: "a".into(), name: "Depth".into(), ..Default::default() }, ParamData { id: "b".into(), name: "Speed".into(), ..Default::default() }, ParamData { id: "c".into(), name: "Sync".into(), steps: 2, ..Default::default() }];
        let mut r = auto(&ps, &[], None);
        assert_eq!(r.w, BLOCK_W);
        widen(&mut r, 3.0);
        assert_eq!(r.w, 3.0);
        assert!(r.slots.iter().all(|s| s.at[0] + s.at[2] <= 3.0 + 1e-9));
        assert!(r.slots.iter().any(|s| (s.at[0] + s.at[2] - 3.0).abs() < 1e-9), "something reaches the card's right edge");
    }

    #[test]
    fn mix_keeps_the_level_controls_by_their_names() {
        let p = |n: &str| ParamData { name: n.into(), ..Default::default() };
        assert!(is_level(&p("Output Gain")) && is_level(&p("Dry/Wet")) && is_level(&p("Threshold")) && is_level(&p("IN")));
        assert!(!is_level(&p("Attack")) && !is_level(&p("Inner Width")) && !is_level(&p("Ratio")));
    }

    #[test]
    fn auto_over_a_few_parameters_names_them_by_their_place_in_the_whole_list() {
        let ps: Vec<ParamData> = ["Attack", "Gain", "Ratio", "Mix"].iter().map(|n| ParamData { id: n.to_lowercase(), name: (*n).into(), ..Default::default() }).collect();
        let r = auto_only(&ps, &[1, 3], BODY_H);
        let shown: Vec<usize> = r.slots.iter().filter_map(|s| s.param).collect();
        assert_eq!(shown, vec![1, 3]);
        assert!(r.search, "the others are a search away");
    }

    /// Graphic (Leo 2026-12-04): the picture fills the body over the top five rows in ranking order and the search;
    /// without a picture the top four are big knobs, no wider than the picture would be.
    #[test]
    fn graphic_is_the_picture_over_the_top_five() {
        let ps: Vec<ParamData> = (0..20).map(|i| ParamData { id: format!("p{i}"), name: format!("P {i}"), ..Default::default() }).collect();
        let order: Vec<usize> = (0..20).rev().collect();
        let r = graphic(&ps, &order, Some("eq"), 6.0);
        let rows: Vec<usize> = r.slots.iter().filter(|s| s.kind == Kind::Row).filter_map(|s| s.param).collect();
        assert_eq!(rows, [19, 18, 17, 16, 15]);
        let pic = r.slots.iter().find(|s| s.kind == Kind::Display).unwrap();
        let first_row = r.slots.iter().find(|s| s.kind == Kind::Row).unwrap();
        assert!((pic.at[1] + pic.at[3] - first_row.at[1]).abs() < 1e-9, "the rows start right under the picture");
        let search = r.slots.iter().find(|s| s.kind == Kind::Search).unwrap();
        assert!((search.at[1] + search.at[3] - 6.0).abs() < 1e-9, "the search sits at the foot");
        let k = graphic(&ps[..6], &[0, 1, 2, 3, 4, 5], None, 6.0);
        assert!(k.w <= 3.0 && k.shown().len() == 4 && k.search);
    }

    #[test]
    fn compact_keeps_one_column_and_the_rest_behind_the_search() {
        let ps: Vec<ParamData> = (0..30).map(|i| ParamData { id: format!("p{i}"), name: format!("Knob {i}"), group: Some(format!("G{}", i / 6)), ..Default::default() }).collect();
        let mut r = auto(&ps, &[], None);
        assert!(r.w > BLOCK_W || !r.pages.is_empty());
        one_column(&mut r);
        assert_eq!(r.w, BLOCK_W);
        assert!(r.pages.is_empty() && r.search);
        assert!(r.slots.iter().all(|s| s.at[0] + s.at[2] <= BLOCK_W + 1e-9 && s.at[1] >= 0.0));
        assert!(r.slots.iter().any(|s| s.param.is_some()));
    }


    #[test]
    fn a_long_chain_narrows_from_the_far_end_once_and_skips_what_it_may_not() {
        // Fits: nothing narrows.
        assert_eq!(fit_from_end(&[(60.0, true), (60.0, true)], 0.0), vec![false, false]);
        // 100 px over: the last card (60) and the one before it (60); the first stays.
        assert_eq!(fit_from_end(&[(60.0, true), (60.0, true), (60.0, true)], 100.0), vec![false, true, true]);
        // The selected (or person-made) last card is skipped, a card that saves nothing too.
        assert_eq!(fit_from_end(&[(60.0, true), (0.0, true), (60.0, false)], 30.0), vec![true, false, false]);
        // More over than all can save: every card that may narrows, the rest scrolls.
        assert_eq!(fit_from_end(&[(10.0, true), (10.0, false)], 500.0), vec![true, false]);
    }
}
