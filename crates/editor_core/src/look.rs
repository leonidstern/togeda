//! Plug-in card looks (Leo 2026-12-03, "do recs and look presets" on the lab page "Plug-in card system"): CF's layers
//! with CD's look files and CE's automatic layout inside them, AA's look from Ask Agent, AD's Edit Look and AE's Look
//! line. The file format and its checker are togeda_device::look (the `togeda` CLI shares them); this module has what
//! the editor adds, with no GPUI:
//! - where looks live: Mine in ~/Music/Togeda/Looks/<plug-in key>.toml (named ones in its folder), the project's in
//!   the slot's `lookFile` (Use Look in Project), a device's `[look]` inside its .togeda-device;
//! - `auto`: a card laid out from the parameter data alone (CE);
//! - `resolve`: the layers, what this person tries first, then Project, Mine, Device, Auto, with the pins kept and
//!   gone parameters found by id, then by name, else a dashed slot that Auto fills (the fallback);
//! - the Look line's list (AE) and the sealed Ask Agent run that writes a look (AA).
pub use togeda_device::look::*;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Where the card's look comes from (the foot's "Look: …").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source { Auto, Mine, Project, Device, Kit, /// Claude's, playing for this person until Keep (AA).
    Claude, /// A look from the Look line, playing for this person until Keep (AE): its words.
    Trying(String) }

impl Source {
    pub fn word(&self) -> String {
        match self {
            Source::Auto => "Auto".into(), Source::Mine => "Mine".into(), Source::Project => "Project".into(), Source::Device => "Device".into(),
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
/// Save Look…: a named look in <key>/<name>.toml (the Look line's Mine lists them).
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

pub use togeda_device::{look_params, Device, PLUGIN_ID as DEVICE_ID};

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
fn auto_w(k: Kind) -> f64 { if matches!(k, Kind::TwoStep | Kind::Menu) { 2.0 } else { 1.0 } }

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

/// Lays a group out at y0 in width w: its heading (¼), knobs in rows of w, then the small controls in rows of ½.
fn pack(params: &[ParamData], items: &[(usize, Option<String>)], heading: Option<&str>, w: f64, y0: f64) -> (Vec<Placed>, f64) {
    let mut out = vec![];
    let mut y = y0;
    if let Some(h) = heading { out.push(Placed::words(Kind::Heading, [0.0, y, w, 0.25], h)); y += 0.25; }
    let (knobs, smalls): (Vec<_>, Vec<_>) = items.iter().partition(|(i, _)| auto_kind_of(&params[*i]) == Kind::Knob);
    for row in knobs.chunks(w.max(1.0) as usize) {
        for (n, (i, l)) in row.iter().enumerate() { out.push(Placed { label: l.clone(), ..Placed::of(Kind::Knob, [n as f64, y, 1.0, 1.0], Some(*i)) }); }
        y += 1.0;
    }
    let mut x = 0.0;
    let mut row_open = false;
    for (i, l) in smalls {
        let k = auto_kind_of(&params[*i]);
        let kw = auto_w(k).min(w);
        if x + kw > w + 1e-9 { x = 0.0; y += 0.5; }
        out.push(Placed { label: l.clone(), ..Placed::of(k, [x, y, kw, 0.5], Some(*i)) });
        x += kw;
        row_open = true;
    }
    if row_open { y += 0.5; }
    (out, y - y0)
}

fn shift(v: &[Placed], dy: f64) -> Vec<Placed> { v.iter().map(|p| { let mut p = p.clone(); p.at[1] += dy; p }).collect() }

/// CE: a card from the parameter data alone. Pins take the top row; a picture goes next with its knobs (an EQ: the
/// picked band's heading and knobs, its output as a field); otherwise groups fill 3 units down in the narrowest of
/// 2–4 units that holds them, and past that they go behind a page line, 4 units wide.
pub fn auto(params: &[ParamData], pins: &[String], display: Option<&Display>) -> Resolved {
    let mut pinned: Vec<usize> = vec![];
    for p in pins { if let Some(i) = find(params, p) && !pinned.contains(&i) { pinned.push(i); } }
    let pin_w = (pinned.len() as f64).min(MAX_W);
    let mut slots: Vec<Placed> = vec![];
    let mut off_card = 0;
    let base_w = if display.is_some() { 4.0 } else { 2.0f64 }.max(pin_w);
    let mut y = 0.0;
    if !pinned.is_empty() {
        for (n, &i) in pinned.iter().enumerate() {
            if n as f64 >= MAX_W { off_card += 1; continue; }
            slots.push(Placed { pinned: true, ..Placed::of(Kind::Knob, [n as f64, 0.0, 1.0, 1.0], Some(i)) });
        }
        y = 1.0;
    }
    let rest: Vec<usize> = (0..params.len()).filter(|i| !pinned.contains(i)).collect();
    if let Some(d) = display {
        let w = base_w;
        let eq = d.band.is_some();
        let dh = if eq && pinned.is_empty() { 1.25 } else { 1.0 };
        slots.push(Placed { picture: Some(d.word.clone()), ..Placed::of(Kind::Display, [0.0, y, w, dh], None) });
        y += dh;
        if let (Some(b), true) = (&d.band, pinned.is_empty()) { slots.push(Placed::words(Kind::Heading, [0.0, y, w, 0.25], b)); y += 0.25; }
        let want: Vec<usize> = d.knobs.iter().filter_map(|k| find(params, k)).filter(|i| !pinned.contains(i)).collect();
        let mut x = 0.0;
        for i in want.iter().take(w as usize) {
            let k = auto_kind_of(&params[*i]);
            let (kw, kh) = if k == Kind::Knob { (1.0, 1.0) } else { (1.0, 0.5) };
            slots.push(Placed { label: Some(crate::picture::short_name(&params[*i].name)), ..Placed::of(k, [x, y + if kh < 1.0 { 0.25 } else { 0.0 }, kw, kh], Some(*i)) });
            x += 1.0;
        }
        if !want.is_empty() { y += 1.0; }
        if let Some(o) = d.out.as_deref().and_then(|o| find(params, o)).filter(|i| !pinned.contains(i) && !want.contains(i)) && y + 0.5 <= BODY_H + 1e-9 {
            slots.push(Placed::of(Kind::Field, [0.0, y, 2.0, 0.5], Some(o)));
        }
        let mut r = Resolved { source: Source::Auto, name: None, w, slots, pages: vec![], search: false, off_card };
        r.search = params.len() > 16 || r.shown().len() < params.len();
        return r;
    }
    let gs = groups(params, &rest);
    let headings = gs.len() > 1;
    let area = BODY_H - y;
    // One page in the narrowest width that holds it.
    for w in [base_w, 3.0, 4.0].into_iter().filter(|w| *w >= base_w) {
        let mut yy = 0.0;
        let mut page = vec![];
        for (name, items) in &gs {
            let (v, h) = pack(params, items, headings.then_some(name.as_str()), w, yy);
            page.extend(v);
            yy += h;
        }
        if yy <= area + 1e-9 {
            slots.extend(shift(&page, y));
            let mut r = Resolved { source: Source::Auto, name: None, w, slots, pages: vec![], search: false, off_card };
            r.search = params.len() > 16;
            return r;
        }
    }
    // Pages behind a page line, named by their group (the line says it: no headings in a page). A group too big for a
    // page goes in parts while that keeps the pages few (MAX_PAGES); past that each group gets one page with what fits
    // and search finds the rest (lab CF: "A · Filter, 3 of 40").
    let w = base_w.max(4.0);
    let top = y + 0.5;
    let room = BODY_H - top;
    let parts_of = |items: &[(usize, Option<String>)]| {
        let mut parts: Vec<Vec<(usize, Option<String>)>> = vec![];
        let mut cur: Vec<(usize, Option<String>)> = vec![];
        for it in items {
            cur.push(it.clone());
            if pack(params, &cur, None, w, 0.0).1 > room + 1e-9 {
                let last = cur.pop().unwrap();
                if !cur.is_empty() { parts.push(std::mem::take(&mut cur)); }
                cur.push(last);
            }
        }
        if !cur.is_empty() { parts.push(cur); }
        parts
    };
    let split: Vec<(String, Vec<Vec<(usize, Option<String>)>>)> = gs.iter().map(|(n, items)| (n.clone(), parts_of(items))).collect();
    let many = split.iter().map(|(_, p)| p.len()).sum::<usize>() > MAX_PAGES;
    let mut pages: Vec<Page> = vec![];
    for (name, parts) in split {
        let n = parts.len();
        for (k, part) in parts.into_iter().enumerate() {
            if many && k > 0 { break; }
            let title = if !headings { format!("Page {}", pages.len() + 1) } else if n > 1 && !many { format!("{name} {}", k + 1) } else { name.clone() };
            let (v, _) = pack(params, &part, None, w, 0.0);
            pages.push(Page { name: title, slots: shift(&v, top) });
        }
    }
    let n = pages.len();
    slots.push(Placed::words(Kind::Page, [0.0, y, w, 0.5], &format!("{n} pages")));
    Resolved { source: Source::Auto, name: None, w, slots, pages, search: true, off_card }
}

/// The layers of a card, top first: what this person tries (AA, AE), the project's, Mine, the device's.
#[derive(Clone, Debug, Default)]
pub struct Layers { pub trying: Option<(Look, Source)>, pub project: Option<Look>, pub mine: Option<Look>, pub device: Option<Look> }

/// CF: the card's body from its layers (else Auto), with the pins kept. `fill` lets Auto fill a gone parameter's slot
/// (the card does; Edit Look shows it dashed).
pub fn resolve(params: &[ParamData], layers: &Layers, pins: &[String], display: Option<&Display>, fill: bool) -> Resolved {
    let pick = layers.trying.clone()
        .or_else(|| layers.project.clone().map(|l| (l, Source::Project)))
        .or_else(|| layers.mine.clone().map(|l| (l, Source::Mine)))
        .or_else(|| layers.device.clone().map(|l| (l, Source::Device)));
    let Some((look, source)) = pick else { return auto(params, pins, display) };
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
    let mut r = Resolved { source: Source::Mine, name: look.name.clone(), w: look.w, slots, pages: vec![], search: false, off_card: 0 };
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
    Look { name: r.name.clone(), by: None, plugin: None, w: r.w, slots }
}

// ---------------------------------------------------------------------------------------------------------------
// The Look line's list (AE).

/// One look the Look line offers: its words, under which heading, and the look.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer { pub label: String, pub group: &'static str, pub look: Look }

/// Looks shared in this project on slots of the same plug-in (`same` says whether a slot is), each once.
pub fn in_project(song: &project::Song, same: &dyn Fn(&project::types::FxSlot) -> bool) -> Vec<Offer> {
    in_tracks(song.tracks.iter().chain(&song.returns).chain(&song.main), same)
}
fn in_tracks<'a>(tracks: impl Iterator<Item = &'a project::types::Track>, same: &dyn Fn(&project::types::FxSlot) -> bool) -> Vec<Offer> {
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    for t in tracks {
        for s in t.fx.iter().filter(|s| same(s)) {
            let Some(l) = s.look.file.as_deref().and_then(|f| parse(f).ok()) else { continue };
            if !seen.insert(to_toml(&l)) { continue; }
            let label = format!("{}{}", l.name.clone().unwrap_or_else(|| format!("{}'s look", t.name)), l.by.as_ref().map(|b| format!(" ({b})")).unwrap_or_default());
            out.push(Offer { label, group: "In This Project", look: l });
        }
    }
    out
}

/// Looks others put in projects you have (Shared With Me): the .togeda files one folder down in `root`, except
/// `skip`, whose slots of the same plug-in share a look made by someone else than `me`.
pub fn shared_in(root: &Path, skip: &Path, plugin: &str, name: &str, me: &str) -> Vec<Offer> {
    let key = key_of(plugin, name);
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    let files = std::fs::read_dir(root).ok().into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir())
        .flat_map(|d| std::fs::read_dir(&d).ok().into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>())
        .filter(|p| p.extension().is_some_and(|x| x == "togeda") && p != skip);
    for f in files.take(200) {
        let Ok(song) = project::file::open_song(&f) else { continue };
        for o in in_project(&song, &|s| key_of(&s.plugin, &s.name) == key) {
            if o.look.by.as_deref().is_none_or(|b| b == me) || !seen.insert(to_toml(&o.look)) { continue; }
            out.push(Offer { group: "Shared With Me", ..o });
        }
    }
    out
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
    fn keys_are_file_safe_and_devices_go_by_name() {
        assert_eq!(key_of("AU:aufx:dcmp:appl", "AUDynamicsProcessor"), "AU_aufx_dcmp_appl");
        assert_eq!(key_of("Togeda:Device", "Ducking Delay"), "Togeda Device Ducking Delay");
        assert_eq!(key_of("../x", ""), "_x");
    }

    #[test]
    fn three_params_make_a_two_unit_card_with_no_headings() {
        let ps = vec![p("t", "Thresh", 0), p("r", "Release", 0), p("m", "Mode", 3)];
        let r = auto(&ps, &[], None);
        assert_eq!((r.w, r.source.clone(), r.pages.len(), r.search), (2.0, Source::Auto, 0, false));
        assert_eq!(r.slots.iter().map(|s| (s.kind, s.at)).collect::<Vec<_>>(),
            [(Kind::Knob, [0.0, 0.0, 1.0, 1.0]), (Kind::Knob, [1.0, 0.0, 1.0, 1.0]), (Kind::TwoStep, [0.0, 1.0, 2.0, 0.5])]);
    }

    #[test]
    fn shared_prefixes_make_groups_with_headings() {
        let ps = vec![p("a", "Mod Rate", 0), p("b", "Mod Depth", 0), p("c", "Out Mix", 0), p("d", "Out Width", 0), p("e", "Out Sync", 2), p("f", "Out Voices", 8)];
        let r = auto(&ps, &[], None);
        let heads: Vec<&str> = r.slots.iter().filter(|s| s.kind == Kind::Heading).filter_map(|s| s.text.as_deref()).collect();
        assert_eq!(heads, ["Mod", "Out"]);
        assert_eq!(r.w, 3.0, "a toggle and a 2-unit menu side by side");
        let rate = r.slots.iter().find(|s| s.param == Some(0)).unwrap();
        assert_eq!(rate.label.as_deref(), Some("Rate"), "the prefix comes off under its heading");
        assert_eq!(r.slots.iter().find(|s| s.param == Some(4)).unwrap().kind, Kind::Toggle);
        assert_eq!(r.slots.iter().find(|s| s.param == Some(5)).unwrap().kind, Kind::Menu);
        assert!(r.slots.iter().all(|s| s.at[1] + s.at[3] <= BODY_H));
        // "Band 2 Gain" groups by "Band 2".
        assert_eq!(prefix("Band 2 Gain").as_deref(), Some("Band 2"));
        assert_eq!(prefix("Gain"), None);
    }

    #[test]
    fn a_choice_knob_of_up_to_64_is_a_menu_and_a_plain_stepped_knob_stays_a_knob() {
        let mut rate = p("rate", "Rate", 40);
        rate.choices = (0..40).map(|i| format!("1/{i}")).collect();
        let ps = vec![rate, p("semi", "Semitones", 25)];
        let r = auto(&ps, &[], None);
        assert_eq!(r.slots.iter().find(|s| s.param == Some(0)).unwrap().kind, Kind::Menu);
        assert_eq!(r.slots.iter().find(|s| s.param == Some(1)).unwrap().kind, Kind::Knob);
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
        assert_eq!(r.w, 4.0);
        assert!(r.search);
        assert_eq!(r.pages.len(), 12, "one page a group when splitting would make too many");
        assert_eq!(r.pages[0].name, "Osc 0");
        assert_eq!(r.slots[0].at, [0.0, 0.0, 1.0, 1.0]);
        assert!(r.slots[0].pinned && r.slots[1].pinned, "pins on top");
        assert_eq!(r.slots.iter().find(|s| s.kind == Kind::Page).unwrap().at, [0.0, 1.0, 4.0, 0.5]);
        for pg in &r.pages { assert!(pg.slots.iter().all(|s| s.at[1] >= 1.5 - 1e-9 && s.at[1] + s.at[3] <= BODY_H + 1e-9), "{}", pg.name); }
        assert!(r.shown().len() < 120, "the rest is a search away");
        assert_eq!(r.foot(), "Look: Auto · 2 pinned");
        // Fewer: the big group goes in parts and every parameter is on a page.
        let few: Vec<ParamData> = (0..30).map(|i| p(&format!("p{i}"), &format!("Osc {} Level {i}", i / 10), 0)).collect();
        let r = auto(&few, &[], None);
        assert_eq!((r.pages.len(), r.pages[1].name.as_str(), r.shown().len()), (6, "Osc 0 2", 30));
        assert_eq!(r.foot(), "Look: Auto");
    }

    #[test]
    fn an_eq_gets_its_curve_and_the_picked_band() {
        let mut ps: Vec<ParamData> = (1..=4).flat_map(|b| [p(&format!("f{b}"), &format!("Band {b} Frequency"), 0), p(&format!("g{b}"), &format!("Band {b} Gain"), 0), p(&format!("q{b}"), &format!("Band {b} Q"), 0)]).collect();
        ps.push(p("out", "Output Gain", 0));
        let d = Display { word: "eq".into(), knobs: vec!["f2".into(), "g2".into(), "q2".into()], band: Some("Band 2 · Bell".into()), out: Some("out".into()) };
        let r = auto(&ps, &[], Some(&d));
        assert_eq!(r.slots[0].kind, Kind::Display);
        assert_eq!(r.slots[0].at, [0.0, 0.0, 4.0, 1.25]);
        assert_eq!(r.slots[1].text.as_deref(), Some("Band 2 · Bell"));
        assert_eq!(ids(&r, &ps), ["f2", "g2", "q2", "out"]);
        assert!(r.search, "the other bands are a search away");
    }

    #[test]
    fn layers_go_project_mine_device_auto() {
        let ps = vec![p("a", "A", 0), p("b", "B", 0), p("c", "C", 0)];
        let one = |id: &str| Look { w: 2.0, slots: vec![Slot::new(Kind::Knob, [0.0, 0.0, 1.0, 1.0], Some(id))], ..Default::default() };
        let mut l = Layers { device: Some(one("c")), ..Default::default() };
        assert_eq!((resolve(&ps, &l, &[], None, true).source, ids(&resolve(&ps, &l, &[], None, true), &ps)), (Source::Device, vec!["c".to_string()]));
        l.mine = Some(one("b"));
        assert_eq!(resolve(&ps, &l, &[], None, true).source, Source::Mine);
        l.project = Some(one("a"));
        assert_eq!(ids(&resolve(&ps, &l, &[], None, true), &ps), ["a"]);
        l.trying = Some((one("c"), Source::Claude));
        let r = resolve(&ps, &l, &[], None, true);
        assert_eq!((r.source.clone(), r.foot()), (Source::Claude, "Look: Claude".to_string()));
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
    fn project_looks_are_listed_once() {
        use project::types::{FxSlot, Track};
        let l = Look { name: Some("Mix Look".into()), by: Some("Anna".into()), w: 2.0, slots: vec![], ..Default::default() };
        let slot = |k: &str| { let mut s = FxSlot { key: k.into(), plugin: "AU:x".into(), ..Default::default() }; s.look.file = Some(to_toml(&l)); s };
        let tracks = [Track { name: "Bass".into(), fx: vec![slot("a"), slot("b")], ..Default::default() }];
        let o = in_tracks(tracks.iter(), &|s| s.plugin == "AU:x");
        assert_eq!(o.len(), 1);
        assert_eq!((o[0].label.as_str(), o[0].group), ("Mix Look (Anna)", "In This Project"));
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
}
