//! A plug-in card's look (Leo 2026-12-03, "do recs and look presets": CD, the look file): a TOML file that places
//! Togeda's own controls on the card's unit grid. A unit is a knob cell (56 pt); the body is 3 units tall and 1 to 6
//! wide; slots snap to a quarter unit. Only the kit's controls exist, each with its sizes and the parameters it fits,
//! so every look stays in the design system whoever wrote it (a person, Edit Look, Ask Agent or a device's `[look]`).
//!
//! ```toml
//! name = "Big Peak"          # optional: what the Look menu calls it
//! by = "Claude"              # optional: who made it
//! plugin = "AU:Compressor"   # optional: the plug-in it was made for
//! size = [3, 3]              # units across, down (down is always 3)
//! [[slot]]
//! at = [0, 0, 2, 2]          # x, y, w, h in units (w, h may be left out: the control's own size)
//! control = "knob"           # see KINDS
//! param = "peak_reduction"   # the host's id (its name matches too)
//! ```
//! This crate reads and checks it (togeda, the editor and a device's file share it); editor_core::look lays out
//! Auto, finds the layers and fills what's gone.
use toml::Value;

/// The body's height in units: Live's device height, what the Detail View holds with no scrolling.
pub const BODY_H: f64 = 3.0;
/// The widest card, in units.
pub const MAX_W: f64 = 6.0;
/// Slots snap to a quarter unit.
pub const SNAP: f64 = 0.25;
pub const MAX_SLOTS: usize = 72;
/// A look file's size at most, in bytes.
pub const MAX_LOOK: usize = 16 * 1024;
pub const FORMAT: i64 = 1;

/// The controls a slot can be (the kit's, nothing drawn free-form).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind { Knob, LargeKnob, Toggle, TwoStep, Menu, Field, Meter, Xy, Display, Pads, Heading, Page, Search, Row, Block }

/// What a kind is called in a file, its sizes (w from..to, h from..to, in units) and what it holds.
pub struct KindInfo { pub kind: Kind, pub word: &'static str, pub label: &'static str, pub w: (f64, f64), pub h: (f64, f64), pub holds: &'static str }

pub const KINDS: &[KindInfo] = &[
    KindInfo { kind: Kind::Knob, word: "knob", label: "Knob", w: (1.0, 2.0), h: (1.0, 2.0), holds: "any parameter; 1 x 1, or 2 x 2 drawn large" },
    KindInfo { kind: Kind::LargeKnob, word: "large-knob", label: "Large Knob", w: (2.0, 2.0), h: (2.0, 2.0), holds: "any parameter, 2 x 2" },
    KindInfo { kind: Kind::Toggle, word: "toggle", label: "Toggle", w: (1.0, 2.0), h: (0.25, 0.5), holds: "a parameter with 2 steps" },
    KindInfo { kind: Kind::TwoStep, word: "two-step", label: "Two-Step", w: (1.0, 2.0), h: (0.5, 0.5), holds: "a parameter with 2 or 3 steps" },
    KindInfo { kind: Kind::Menu, word: "menu", label: "Menu", w: (1.0, 2.0), h: (0.25, 0.5), holds: "a parameter with 2 to 16 steps, or a choice knob of up to 64" },
    KindInfo { kind: Kind::Field, word: "field", label: "Field", w: (1.0, 2.0), h: (0.5, 0.5), holds: "any parameter: its name and value, drag to change" },
    KindInfo { kind: Kind::Meter, word: "meter", label: "Meter", w: (1.0, 1.0), h: (2.0, 3.0), holds: "any parameter as a level; squash = true hangs it from the top (gain reduction)" },
    KindInfo { kind: Kind::Xy, word: "xy", label: "XY", w: (2.0, 2.0), h: (2.0, 2.0), holds: "two parameters without steps: param across, param_y up" },
    KindInfo { kind: Kind::Display, word: "display", label: "Display", w: (2.0, 6.0), h: (1.0, 3.0), holds: "the plug-in's picture (its curve); no parameter" },
    KindInfo { kind: Kind::Pads, word: "pads", label: "Pads", w: (4.0, 6.0), h: (2.0, 3.0), holds: "a kit's pad grid; no parameter, kits only" },
    KindInfo { kind: Kind::Heading, word: "heading", label: "Heading", w: (1.0, 6.0), h: (0.25, 0.25), holds: "text = the group's name; no parameter" },
    KindInfo { kind: Kind::Page, word: "page", label: "Page Line", w: (3.0, 6.0), h: (0.5, 0.5), holds: "pages of the parameters no slot holds; no parameter" },
    KindInfo { kind: Kind::Search, word: "search", label: "Search", w: (3.0, 6.0), h: (0.5, 0.5), holds: "finds any parameter; no parameter" },
    KindInfo { kind: Kind::Row, word: "row", label: "Row", w: (1.0, 6.0), h: (0.25, 0.25), holds: "any parameter: its name on the left, its value on the right edge (a knob drags, a switch clicks, steps open a menu)" },
    KindInfo { kind: Kind::Block, word: "block", label: "Block", w: (1.0, 6.0), h: (0.5, 3.0), holds: "text = its title; a box the slots inside it sit on; param = its on/off switch (2 steps), optional" },
];

impl Kind {
    pub fn info(self) -> &'static KindInfo { KINDS.iter().find(|k| k.kind == self).expect("every kind is listed") }
    pub fn word(self) -> &'static str { self.info().word }
    pub fn label(self) -> &'static str { self.info().label }
    pub fn from_word(w: &str) -> Option<Kind> { KINDS.iter().find(|k| k.word == w).map(|k| k.kind) }
    /// Whether it holds a parameter (Xy holds two).
    pub fn needs_param(self) -> bool { !matches!(self, Kind::Display | Kind::Pads | Kind::Heading | Kind::Page | Kind::Search | Kind::Block) }
    /// Whether it may hold a parameter without needing one (a block's switch).
    pub fn may_param(self) -> bool { self.needs_param() || self == Kind::Block }
    /// Whether it takes text (a heading's or a block's title).
    pub fn has_text(self) -> bool { matches!(self, Kind::Heading | Kind::Block) }
    /// The size it takes when a file gives only x and y.
    pub fn size(self) -> (f64, f64) { let i = self.info(); (i.w.0, i.h.0) }
    /// Whether a parameter with `steps` (0: continuous) fits it.
    pub fn fits(self, steps: i64) -> bool {
        match self {
            Kind::Toggle | Kind::Block => steps == 2,
            Kind::TwoStep => steps == 2 || steps == 3,
            Kind::Menu => (2..=crate::MAX_CHOICES as i64).contains(&steps),
            Kind::Xy => steps == 0 || steps > 16,
            _ => true,
        }
    }
    /// The kinds a parameter with `steps` can be, in the order Edit Look's tray offers them.
    pub fn for_steps(steps: i64) -> Vec<Kind> {
        [Kind::Row, Kind::Knob, Kind::LargeKnob, Kind::Toggle, Kind::TwoStep, Kind::Menu, Kind::Field, Kind::Meter].into_iter().filter(|k| k.fits(steps)).collect()
    }
}

/// One slot: where it is (x, y, w, h in units) and what it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub at: [f64; 4],
    pub kind: Kind,
    /// The parameter: the host's id, or its name.
    pub param: Option<String>,
    /// An XY's second parameter (up).
    pub param_y: Option<String>,
    /// A heading's words.
    pub text: Option<String>,
    /// A meter that hangs from the top (gain reduction).
    pub squash: bool,
    /// A display's picture kind (editor_core::picture's words); none: the plug-in's own.
    pub picture: Option<String>,
}

impl Slot {
    pub fn new(kind: Kind, at: [f64; 4], param: Option<&str>) -> Slot {
        Slot { at, kind, param: param.map(str::to_string), param_y: None, text: None, squash: false, picture: None }
    }
    pub fn right(&self) -> f64 { self.at[0] + self.at[2] }
    pub fn bottom(&self) -> f64 { self.at[1] + self.at[3] }
    pub fn overlaps(&self, o: &Slot) -> bool { overlap(self.at, o.at) }
}

/// Whether two boxes share any area.
pub fn overlap(a: [f64; 4], b: [f64; 4]) -> bool {
    let e = 1e-6;
    a[0] + a[2] > b[0] + e && b[0] + b[2] > a[0] + e && a[1] + a[3] > b[1] + e && b[1] + b[3] > a[1] + e
}

/// A look: a name, the card's width and its slots.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Look {
    pub name: Option<String>,
    pub plugin: Option<String>,
    /// Units across (1..6).
    pub w: f64,
    pub slots: Vec<Slot>,
}

/// One parameter of a plug-in as a look sees it: the host's id, name, unit and steps (0: continuous), a range and
/// choices when known (a device's), and a group (a device's [groups]).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ParamData {
    pub id: String,
    pub name: String,
    pub unit: String,
    pub steps: i64,
    pub range: Option<(f64, f64)>,
    pub choices: Vec<String>,
    pub group: Option<String>,
    /// A device's momentary button: its toggle is pressed and held, not switched.
    pub button: bool,
}

/// Which parameter a slot names: by id first, then by name (any case).
pub fn find(params: &[ParamData], want: &str) -> Option<usize> {
    params.iter().position(|p| p.id == want).or_else(|| params.iter().position(|p| p.name.eq_ignore_ascii_case(want)))
}

fn snapped(x: f64) -> bool { ((x / SNAP).round() * SNAP - x).abs() < 1e-6 }
fn num(v: &Value) -> Option<f64> { v.as_float().or_else(|| v.as_integer().map(|i| i as f64)) }

fn line_of(src: &str, n: usize) -> String {
    // The n-th [[slot]] header's line, so an error points into the file.
    match src.lines().enumerate().filter(|(_, l)| l.trim_start().starts_with("[[slot]]") || l.trim_start().starts_with("[[look.slot]]")).nth(n) {
        Some((i, _)) => format!("line {}: ", i + 1),
        None => String::new(),
    }
}

/// Reads a look file: its words and shape (`check` then holds it to a plug-in).
pub fn parse(src: &str) -> Result<Look, String> {
    if src.len() > MAX_LOOK { return Err(format!("the look is {} KB, at most 16", src.len() / 1024)); }
    let doc: toml::Table = src.parse().map_err(|e: toml::de::Error| {
        let line = e.span().map(|s| src[..s.start.min(src.len())].lines().count().max(1));
        match line { Some(n) => format!("line {n}: {}", e.message()), None => e.message().to_string() }
    })?;
    from_table(&doc, src)
}

/// A look from its table (a look file, or a device file's `[look]`); `src` only names lines in errors.
pub fn from_table(doc: &toml::Table, src: &str) -> Result<Look, String> {
    for k in doc.keys() {
        // `by` (who made it) is read and left out: looks have no other people (Leo 2026-12-03); old files keep reading.
        if !["format", "name", "by", "plugin", "size", "slot"].contains(&k.as_str()) {
            return Err(format!("unknown key `{k}` (a look has name, plugin, size and [[slot]]s)"));
        }
    }
    if doc.get("format").and_then(Value::as_integer).unwrap_or(FORMAT) > FORMAT { return Err("this look needs a newer Togeda".into()); }
    let s = |k: &str| -> Result<Option<String>, String> {
        match doc.get(k) {
            None => Ok(None),
            Some(Value::String(x)) if x.chars().count() <= 64 => Ok(Some(x.replace(['\n', '\r'], " "))),
            Some(_) => Err(format!("`{k}` is words, 64 letters at most")),
        }
    };
    let (name, _by, plugin) = (s("name")?, s("by")?, s("plugin")?);
    let size: Vec<f64> = match doc.get("size") {
        None => vec![4.0, BODY_H],
        Some(v) => v.as_array().and_then(|a| a.iter().map(num).collect::<Option<Vec<_>>>()).filter(|a| a.len() == 2).ok_or("size is [across, down], like [4, 3]")?,
    };
    let w = size[0];
    if !(1.0..=MAX_W).contains(&w) || w.fract() != 0.0 { return Err(format!("size: a card is 1 to {MAX_W} whole units across, not {w}")); }
    if (size[1] - BODY_H).abs() > 1e-9 { return Err(format!("size: a card is {BODY_H} units down, not {}", size[1])); }
    let list = match doc.get("slot") {
        None => vec![],
        Some(v) => v.as_array().ok_or("`slot` is a list: write each one as [[slot]]")?.clone(),
    };
    if list.len() > MAX_SLOTS { return Err(format!("{} slots, at most {MAX_SLOTS}", list.len())); }
    let mut slots = vec![];
    for (n, v) in list.iter().enumerate() {
        let e = |m: String| format!("{}slot {}: {m}", line_of(src, n), n + 1);
        let t = v.as_table().ok_or_else(|| e("must be a table ([[slot]])".into()))?;
        for k in t.keys() {
            if !["at", "control", "param", "param_y", "text", "squash", "picture"].contains(&k.as_str()) {
                return Err(e(format!("unknown key `{k}` (a slot has at, control, param, param_y, text, squash, picture)")));
            }
        }
        let word = t.get("control").and_then(Value::as_str).ok_or_else(|| e("needs control = one of the kinds (knob, toggle, menu, …)".into()))?;
        let kind = Kind::from_word(word).ok_or_else(|| e(format!("unknown control `{word}`: {}", KINDS.iter().map(|k| k.word).collect::<Vec<_>>().join(", "))))?;
        let at: Vec<f64> = t.get("at").and_then(Value::as_array).and_then(|a| a.iter().map(num).collect::<Option<Vec<_>>>())
            .filter(|a| a.len() == 2 || a.len() == 4).ok_or_else(|| e("at = [x, y] or [x, y, w, h], in units".into()))?;
        let (dw, dh) = kind.size();
        let at = [at[0], at[1], at.get(2).copied().unwrap_or(dw), at.get(3).copied().unwrap_or(dh)];
        let st = |k: &str| t.get(k).map(|v| v.as_str().map(|x| x.to_string()).ok_or_else(|| e(format!("{k} is words")))).transpose();
        let squash = match t.get("squash") { None => false, Some(Value::Boolean(b)) => *b, Some(_) => return Err(e("squash is true or false".into())) };
        slots.push(Slot { at, kind, param: st("param")?, param_y: st("param_y")?, text: st("text")?, squash, picture: st("picture")? });
    }
    let look = Look { name, plugin, w, slots };
    shape(&look, src)?;
    Ok(look)
}

/// The rules that need no plug-in: sizes, the snap, inside the card, no two slots in one place, the right keys.
fn shape(l: &Look, src: &str) -> Result<(), String> {
    for (n, s) in l.slots.iter().enumerate() {
        let e = |m: String| format!("{}slot {} ({}): {m}", line_of(src, n), n + 1, s.kind.word());
        let i = s.kind.info();
        if s.at.iter().any(|x| !x.is_finite() || !snapped(*x)) { return Err(e(format!("at {:?} is off the quarter-unit grid", s.at))); }
        let (w, h) = (s.at[2], s.at[3]);
        if w < i.w.0 - 1e-9 || w > i.w.1 + 1e-9 || h < i.h.0 - 1e-9 || h > i.h.1 + 1e-9 {
            return Err(e(format!("is {w} x {h}; a {} is {} x {}", i.word, span(i.w), span(i.h))));
        }
        if s.kind == Kind::Knob && w != h { return Err(e("a knob is 1 x 1 or 2 x 2".into())); }
        if s.at[0] < 0.0 || s.at[1] < 0.0 || s.right() > l.w + 1e-9 || s.bottom() > BODY_H + 1e-9 {
            return Err(e(format!("goes outside the card ({} x {BODY_H} units)", l.w)));
        }
        if s.kind.needs_param() && s.param.as_deref().is_none_or(|p| p.trim().is_empty()) { return Err(e("needs param = the parameter's id".into())); }
        if !s.kind.may_param() && s.param.is_some() { return Err(e(format!("a {} holds no parameter", i.word))); }
        if (s.kind == Kind::Xy) != s.param_y.is_some() { return Err(e(if s.kind == Kind::Xy { "an xy needs param_y too".into() } else { "only an xy has param_y".to_string() })); }
        if s.text.is_some() && !s.kind.has_text() { return Err(e("only a heading or a block has text".into())); }
        if s.kind.has_text() && s.text.as_deref().is_none_or(|t| t.trim().is_empty()) { return Err(e(format!("a {} needs text", i.word))); }
        if s.squash && s.kind != Kind::Meter { return Err(e("only a meter has squash".into())); }
        if s.picture.is_some() && s.kind != Kind::Display { return Err(e("only a display has picture".into())); }
        // A block is a box under the slots inside it: only another block may not overlap it.
        if let Some(o) = l.slots[..n].iter().position(|o| o.overlaps(s) && ((o.kind == Kind::Block) == (s.kind == Kind::Block))) { return Err(e(format!("sits on slot {}", o + 1))); }
    }
    Ok(())
}

fn span((a, b): (f64, f64)) -> String { if a == b { fmt(a) } else { format!("{}–{}", fmt(a), fmt(b)) } }
fn fmt(x: f64) -> String { if x.fract() == 0.0 { format!("{x:.0}") } else { format!("{x}") } }

/// Holds a look to a plug-in: every parameter it names is there (by id or name) and fits its control; pads only on
/// a kit. What Ask Agent and `togeda look write` must pass.
pub fn check(l: &Look, params: &[ParamData], kit: bool) -> Result<(), String> {
    for (n, s) in l.slots.iter().enumerate() {
        let e = |m: String| format!("slot {} ({}): {m}", n + 1, s.kind.word());
        if s.kind == Kind::Pads && !kit { return Err(e("pads are a kit's: this plug-in isn't one".into())); }
        for p in [&s.param, &s.param_y].into_iter().flatten() {
            let Some(i) = find(params, p) else { return Err(e(format!("no parameter `{p}` (ids from `togeda look show`)"))) };
            if !s.kind.fits(params[i].steps) {
                return Err(e(format!("{} has {} steps; a {} holds {}", params[i].name, params[i].steps, s.kind.word(), s.kind.info().holds)));
            }
        }
    }
    Ok(())
}

/// The look as a file (what Keep, Save Look and Edit Look write).
pub fn to_toml(l: &Look) -> String {
    let q = |s: &str| Value::String(s.to_string()).to_string();
    let mut o = String::new();
    if let Some(n) = &l.name { o += &format!("name = {}\n", q(n)); }
    if let Some(p) = &l.plugin { o += &format!("plugin = {}\n", q(p)); }
    o += &format!("size = [{}, {}]\n", fmt(l.w), fmt(BODY_H));
    for s in &l.slots {
        o += &format!("\n[[slot]]\nat = [{}, {}, {}, {}]\ncontrol = {}\n", fmt(s.at[0]), fmt(s.at[1]), fmt(s.at[2]), fmt(s.at[3]), q(s.kind.word()));
        if let Some(p) = &s.param { o += &format!("param = {}\n", q(p)); }
        if let Some(p) = &s.param_y { o += &format!("param_y = {}\n", q(p)); }
        if let Some(t) = &s.text { o += &format!("text = {}\n", q(t)); }
        if s.squash { o += "squash = true\n"; }
        if let Some(p) = &s.picture { o += &format!("picture = {}\n", q(p)); }
    }
    o
}

/// The format in a few lines, for `togeda look format` and Ask Agent's prompt.
pub fn format_help() -> String {
    let mut o = String::from("A look file is TOML. The card's body is a grid of units (a unit is one knob cell): 3 units down, 1 to 6 across; slots snap to 0.25.\n\
name = \"<what the Look menu calls it>\"\nsize = [<units across 1-6>, 3]\n[[slot]]  (one per control)\nat = [x, y, w, h]  (units; w and h may be left out for the control's own size)\ncontrol = \"<kind>\"\nparam = \"<parameter id>\"\n\
Kinds (w x h in units, what they hold):\n");
    for k in KINDS { o += &format!("  {:<11} {} x {}  {}\n", k.word, span(k.w), span(k.h), k.holds); }
    o += "Rules: slots don't overlap and stay inside the card; a parameter is named by its id; steps decide what fits (2: toggle, 3: two-step, 4-16 or a choice knob: menu, the rest knobs, fields, meters); \
an xy takes param and param_y; a heading takes text; a meter may take squash = true; nothing else can be drawn.\n";
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const COMP: &str = r#"# The Compressor card, as its look file
plugin = "AU:Compressor"
size = [3, 3]
[[slot]]
at = [0, 0, 2, 2]
control = "knob"
param = "peak_reduction"
[[slot]]
at = [2, 0, 1, 2]
control = "meter"
param = "gain_reduction"
squash = true
[[slot]]
at = [0, 2]
control = "knob"
param = "gain"
[[slot]]
at = [1, 2.25, 2, 0.5]
control = "two-step"
param = "comp_limit"
"#;

    fn p(id: &str, name: &str, steps: i64) -> ParamData { ParamData { id: id.into(), name: name.into(), steps, ..Default::default() } }
    fn comp_params() -> Vec<ParamData> { vec![p("peak_reduction", "Peak Reduction", 0), p("gain_reduction", "Gain Reduction", 0), p("gain", "Gain", 0), p("comp_limit", "Comp/Limit", 2)] }

    #[test]
    fn the_lab_sample_reads_and_checks() {
        let l = parse(COMP).unwrap();
        assert_eq!(l.w, 3.0);
        assert_eq!(l.slots.len(), 4);
        assert_eq!(l.slots[2].at, [0.0, 2.0, 1.0, 1.0], "at = [x, y] takes the control's own size");
        assert!(l.slots[1].squash);
        check(&l, &comp_params(), false).unwrap();
        // Written back, it reads the same.
        assert_eq!(parse(&to_toml(&l)).unwrap(), l);
    }

    #[test]
    fn only_kit_controls_and_the_grid() {
        let bad = |src: &str| parse(src).unwrap_err();
        assert!(bad("size = [3, 3]\n[[slot]]\nat = [0, 0]\ncontrol = \"slider\"\nparam = \"a\"").contains("unknown control `slider`"));
        assert!(bad("size = [7, 3]").contains("1 to 6"));
        assert!(bad("size = [3, 4]").contains("3 units down"));
        assert!(bad("size = [3, 3]\ncolor = \"red\"").contains("unknown key `color`"));
        assert!(bad("[[slot]]\nat = [0.1, 0]\ncontrol = \"knob\"\nparam = \"a\"").contains("quarter-unit"));
        assert!(bad("[[slot]]\nat = [0, 0, 1, 2]\ncontrol = \"knob\"\nparam = \"a\"").contains("1 x 1 or 2 x 2"));
        assert!(bad("size = [2, 3]\n[[slot]]\nat = [1.5, 0]\ncontrol = \"knob\"\nparam = \"a\"").contains("outside"));
        assert!(bad("[[slot]]\nat = [0, 0]\ncontrol = \"knob\"\nparam = \"a\"\n[[slot]]\nat = [0.5, 0.5]\ncontrol = \"knob\"\nparam = \"b\"").contains("line 5: slot 2 (knob): sits on slot 1"));
        assert!(bad("[[slot]]\nat = [0, 0]\ncontrol = \"knob\"").contains("needs param"));
        assert!(bad("[[slot]]\nat = [0, 0, 4, 1]\ncontrol = \"display\"\nparam = \"a\"").contains("holds no parameter"));
        assert!(bad("[[slot]]\nat = [0, 0]\ncontrol = \"xy\"\nparam = \"a\"").contains("param_y"));
        assert!(bad("[[slot]]\nat = [0, 0, 2, 0.25]\ncontrol = \"heading\"").contains("needs text"));
        assert!(bad("[[slot]]\nat = [0, 0]\ncontrol = \"knob\"\nparam = \"a\"\nsquash = true").contains("only a meter"));
        assert!(bad("[[slot]]\nat = [0, 0]\ncontrol = \"knob\"\nparam = \"a\"\nhue = 3").contains("unknown key `hue`"));
    }

    #[test]
    fn check_holds_it_to_the_plugin() {
        let ps = comp_params();
        let mut l = parse(COMP).unwrap();
        l.slots[0].param = Some("Peak Reduction".into());
        check(&l, &ps, false).expect("a name matches as well as an id");
        l.slots[0].param = Some("threshold".into());
        assert!(check(&l, &ps, false).unwrap_err().contains("no parameter `threshold`"));
        let mut l = parse(COMP).unwrap();
        l.slots[3].kind = Kind::Toggle;
        l.slots[3].at[2] = 1.0;
        check(&l, &ps, false).expect("2 steps fit a toggle");
        let mut ps3 = ps.clone();
        ps3[3].steps = 5;
        assert!(check(&l, &ps3, false).unwrap_err().contains("has 5 steps; a toggle holds"));
        let pads = parse("size = [4, 3]\n[[slot]]\nat = [0, 0, 4, 3]\ncontrol = \"pads\"").unwrap();
        assert!(check(&pads, &ps, false).unwrap_err().contains("kit"));
        check(&pads, &ps, true).unwrap();
    }

    #[test]
    fn an_old_files_author_is_read_and_dropped() {
        let l = parse("name = \"Mix\"\nby = \"Anna\"\nsize = [2, 3]\n").unwrap();
        assert_eq!(l.name.as_deref(), Some("Mix"));
        assert!(!to_toml(&l).contains("by"), "looks have no authors (Leo 2026-12-03)");
    }

    #[test]
    fn kinds_fit_steps() {
        assert_eq!(Kind::for_steps(2), [Kind::Row, Kind::Knob, Kind::LargeKnob, Kind::Toggle, Kind::TwoStep, Kind::Menu, Kind::Field, Kind::Meter]);
        assert_eq!(Kind::for_steps(3), [Kind::Row, Kind::Knob, Kind::LargeKnob, Kind::TwoStep, Kind::Menu, Kind::Field, Kind::Meter]);
        assert_eq!(Kind::for_steps(0), [Kind::Row, Kind::Knob, Kind::LargeKnob, Kind::Field, Kind::Meter]);
        assert!(Kind::Xy.fits(0) && !Kind::Xy.fits(4));
        assert!(format_help().contains("two-step") && format_help().contains("2 x 0.5"));
    }

    #[test]
    fn rows_sit_inside_a_block_and_blocks_never_overlap() {
        let ok = "size = [2, 3]\n[[slot]]\nat = [0, 0, 2, 3]\ncontrol = \"block\"\ntext = \"Filter\"\nparam = \"filter_on\"\n[[slot]]\nat = [0, 0.25, 2, 0.25]\ncontrol = \"row\"\nparam = \"cutoff\"\n";
        let l = parse(ok).unwrap();
        assert_eq!(l.slots[1].kind, Kind::Row);
        assert!(parse(&format!("{ok}[[slot]]\nat = [0, 1, 2, 1]\ncontrol = \"block\"\ntext = \"Amp\"\n")).unwrap_err().contains("sits on slot 1"));
        assert!(parse("size = [2, 3]\n[[slot]]\nat = [0, 0, 2, 3]\ncontrol = \"block\"\n").unwrap_err().contains("a block needs text"));
        assert!(parse("size = [2, 3]\n[[slot]]\nat = [0, 0, 2, 0.5]\ncontrol = \"row\"\nparam = \"x\"\n").unwrap_err().contains("a row is"));
        let ps = [ParamData { id: "filter_on".into(), name: "Filter".into(), steps: 3, ..Default::default() }, ParamData { id: "cutoff".into(), name: "Cutoff".into(), ..Default::default() }];
        assert!(check(&l, &ps, false).unwrap_err().contains("a block holds"), "a block's switch has 2 steps");
    }
}
