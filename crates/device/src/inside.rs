//! A device's inside, for the card's Inside window (Leo 2026-12-08, recs 1-4 on the "Look inside a device" page,
//! after Bitwig's The Grid): its blocks in the order they run, laid out in columns by how many blocks stand before
//! them, the cords between them, each input's math written out in words, and which knobs each block reads. Nothing
//! here is stored: the layout comes from the file every time, so an agent's next version draws itself.
//!
//! What is drawn as a cord: a block read by another (a cord per block it reads, `back` when it reads through a delay
//! or history: feedback), and the sources the device hears (`in`, `sidechain`, the notes). Knobs are not cords (as
//! Grid's pre-cords keep the usual wires away): they are named in the math, and a knob picked on the left lights the
//! blocks that read it.

use crate::{expr::{self, Ast}, Device, KINDS, PLAY_NAMES, VOICE_NAMES};

/// Kinds that move other blocks rather than make sound: Listen Here isn't offered on them (an LFO heard as audio is
/// a loud wobble of DC, not what the device sounds like).
pub const CONTROL: &[&str] = &["lfo", "env", "follower", "stages", "chaos", "table", "counter", "sh", "impulse", "slew", "history"];

/// One end of a cord.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    /// What the device hears: `in`, `sidechain`, `notes` (a note's pitch, velocity, gate…).
    Source(String),
    /// A block, by its place in the running order (the engine's node index).
    Node(usize),
    /// Where its sound or modulation goes: `Sinks` by index.
    Sink(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub from: End,
    pub to: End,
    /// The input it goes into (`time`, `wet`…).
    pub slot: String,
    /// Feedback: read through a delay or history (it runs later, or is the block itself).
    pub back: bool,
}

/// An input written in the file (one left at its kind's default isn't shown as a line; a default that reads a
/// block or source is still a cord).
#[derive(Clone, Debug, PartialEq)]
pub struct Line { pub slot: String, pub text: String }

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub name: String,
    pub kind: String,
    /// Its option in words ("sine", "2000 ms"), empty for none.
    pub option: String,
    /// What its kind does, the words `togeda device blocks` gives.
    pub about: String,
    pub lines: Vec<Line>,
    /// The knobs it reads (ids), in the file's order of knobs.
    pub knobs: Vec<String>,
    pub col: usize,
    pub row: usize,
    /// In an instrument's `[post]` stage (runs once, on the voices' sum).
    pub post: bool,
    /// Bypass Block passes this input through (its `input`, a mix's `dry`); None: it plays silence when bypassed.
    pub through: Option<usize>,
    /// Sound to hear at it (Listen Here): not a block that only moves others.
    pub sound: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sink { pub name: String, pub col: usize, pub row: usize }

#[derive(Clone, Debug, PartialEq)]
pub struct Knob { pub id: String, pub label: String, /// Its range, unit and choices (the Inside window turns it).
    pub param: crate::Param }

#[derive(Clone, Debug, PartialEq)]
pub struct Inside {
    pub name: String,
    /// effect, instrument, midi or modulator.
    pub kind: String,
    pub knobs: Vec<Knob>,
    /// Sources it hears, in the order they're drawn down the left.
    pub sources: Vec<String>,
    pub nodes: Vec<Node>,
    pub sinks: Vec<Sink>,
    pub edges: Vec<Edge>,
    /// Columns of blocks (sources are left of column 0, sinks in the last).
    pub cols: usize,
}

/// What a source is called on the drawing.
/// A kind's inputs by name, in the order the engine runs them (the taps' order for a picked block).
pub fn input_names(kind: &str) -> Vec<&'static str> {
    KINDS.iter().find(|k| k.name == kind).map(|k| k.inputs.iter().map(|(n, _)| *n).collect()).unwrap_or_default()
}

pub fn source_label(s: &str) -> &str {
    match s { "in" => "Input", "sidechain" => "Sidechain", "notes" => "Notes", other => other }
}

/// The words for a block kind, as `togeda device blocks` has them.
pub fn about_of(kind: &str) -> &'static str {
    KINDS.iter().find(|k| k.name == kind).map(|k| k.about).unwrap_or(match kind {
        "rule" => "makes notes from the notes it hears",
        "arp" => "plays the held notes one after another",
        "seq" => "plays its steps on the beat",
        _ => "",
    })
}

fn source_of(name: &str, kind: &str) -> Option<&'static str> {
    match name {
        "in" | "left" | "right" => Some("in"),
        "sidechain" => Some("sidechain"),
        n if (kind == "instrument" && VOICE_NAMES.contains(&n)) || (kind == "modulator" && PLAY_NAMES.contains(&n)) || (kind == "midi" && n == "note") => Some("notes"),
        _ => None,
    }
}

impl Inside {
    pub fn of(d: &Device) -> Inside {
        let post = d.post.min(d.blocks.len());
        let stage = |i: usize| i >= post && post < d.blocks.len();
        // Names resolve within a stage: an instrument's voice blocks and its post blocks may both have an `out`.
        let find = |from: usize, n: &str| (0..d.blocks.len()).find(|&j| stage(j) == stage(from) && d.blocks[j].name == n);
        let label = |id: &str| d.params.iter().find(|p| p.id == id).map(|p| p.label.clone());
        let mut edges = vec![];
        let mut sources: Vec<String> = vec![];
        let add_source = |s: &str, sources: &mut Vec<String>| if !sources.iter().any(|x| x == s) { sources.push(s.to_string()) };
        let mut nodes: Vec<Node> = vec![];
        for (i, b) in d.blocks.iter().enumerate() {
            let kind = KINDS.iter().find(|k| k.name == b.kind);
            let mut lines = vec![];
            let mut knobs: Vec<String> = vec![];
            for (j, (slot, a)) in b.inputs.iter().enumerate() {
                let default = kind.and_then(|k| k.inputs.get(j)).and_then(|(_, t)| expr::parse(t).ok());
                // An input that is just a block or what the device hears is its cord: no line for it.
                let cord_only = matches!(a, Ast::Name(n) if find(i, n).is_some() || source_of(n, &d.kind).is_some() || (stage(i) && n == "in"));
                if default.as_ref() != Some(a) && !cord_only { lines.push(Line { slot: slot.clone(), text: words(a, d) }); }
                let mut ns = vec![];
                expr::names(a, &mut ns);
                let mut seen: Vec<&str> = vec![];
                for n in &ns {
                    if seen.contains(&n.as_str()) { continue; }
                    seen.push(n);
                    if label(n).is_some() && find(i, n).is_none() { if !knobs.contains(n) { knobs.push(n.clone()); } continue; }
                    if let Some(j) = find(i, n) {
                        // Feedback is settled below, once every cord is known.
                        let back = false;
                        if !edges.iter().any(|e: &Edge| e.from == End::Node(j) && e.to == End::Node(i) && e.slot == *slot) {
                            edges.push(Edge { from: End::Node(j), to: End::Node(i), slot: slot.clone(), back });
                        }
                    } else if stage(i) && n == "in" {
                        // A post block's `in` is what the voices play, summed: a cord from the voices' out.
                        if d.voice_out < post { edges.push(Edge { from: End::Node(d.voice_out), to: End::Node(i), slot: slot.clone(), back: false }); }
                    } else if let Some(s) = source_of(n, &d.kind) {
                        add_source(s, &mut sources);
                        let from = End::Source(s.to_string());
                        if !edges.iter().any(|e: &Edge| e.from == from && e.to == End::Node(i)) { edges.push(Edge { from, to: End::Node(i), slot: slot.clone(), back: false }); }
                    }
                }
            }
            // A live grain plays its record block.
            if let Some(j) = b.option.strip_prefix('@').filter(|_| b.kind == "grain").and_then(|r| find(i, r)) {
                edges.push(Edge { from: End::Node(j), to: End::Node(i), slot: "source".into(), back: j >= i });
            }
            knobs.sort_by_key(|k| d.params.iter().position(|p| &p.id == k));
            let option = match (b.kind.as_str(), b.option.as_str()) {
                (_, "" | "-") => String::new(),
                ("delay" | "allpass" | "comb", ms) => format!("{ms} ms"),
                ("record", s) => format!("{s} s"),
                ("grain", o) if o.starts_with('@') => String::new(),
                (_, o) => o.to_string(),
            };
            let through = kind.and_then(|k| k.inputs.iter().position(|(n, _)| *n == "input" || (k.name == "mix" && *n == "dry")));
            nodes.push(Node {
                name: b.name.clone(), kind: b.kind.clone(), option, about: about_of(&b.kind).to_string(), lines, knobs, col: 0, row: 0,
                post: stage(i), through, sound: d.kind != "midi" && !CONTROL.contains(&b.kind.as_str()),
            });
        }
        // Feedback: a delay or history reading a block its own sound reaches (or itself). Only those may.
        let reaches = |from: usize, to: usize, edges: &[Edge]| {
            let mut seen = vec![false; nodes.len()];
            let mut want = vec![from];
            while let Some(k) = want.pop() {
                if k == to { return true; }
                if std::mem::replace(&mut seen[k], true) { continue; }
                for e in edges { match (&e.from, &e.to) { (End::Node(a), End::Node(b)) if *a == k && !matches!(nodes[*b].kind.as_str(), "delay" | "history") => want.push(*b), _ => {} } }
            }
            false
        };
        let backs: Vec<bool> = edges.iter().map(|e| match (&e.from, &e.to) {
            (End::Node(j), End::Node(i)) if matches!(nodes[*i].kind.as_str(), "delay" | "history") => reaches(*i, *j, &edges),
            _ => false,
        }).collect();
        for (e, b) in edges.iter_mut().zip(backs) { e.back = b; }
        // Where its sound and modulation go.
        let mut sinks = vec![];
        if d.kind == "midi" {
            sinks.push(Sink { name: "Notes out".into(), col: 0, row: 0 });
            for i in 0..nodes.len() { edges.push(Edge { from: End::Node(i), to: End::Sink(0), slot: String::new(), back: false }); }
        } else if d.output < d.blocks.len() {
            sinks.push(Sink { name: "Output".into(), col: 0, row: 0 });
            edges.push(Edge { from: End::Node(d.output), to: End::Sink(0), slot: String::new(), back: false });
        }
        for (name, a) in &d.mods {
            let k = sinks.len();
            sinks.push(Sink { name: format!("Moves: {name}"), col: 0, row: 0 });
            let mut ns = vec![];
            expr::names(a, &mut ns);
            ns.dedup();
            for n in ns {
                if let Some(j) = find(0, &n) { if !edges.iter().any(|e: &Edge| e.from == End::Node(j) && e.to == End::Sink(k)) { edges.push(Edge { from: End::Node(j), to: End::Sink(k), slot: name.clone(), back: false }); } }
                else if let Some(s) = source_of(&n, &d.kind) { add_source(s, &mut sources); edges.push(Edge { from: End::Source(s.into()), to: End::Sink(k), slot: name.clone(), back: false }); }
            }
        }
        // Columns: a block stands one past the furthest block it reads forward (sources are column -1). Blocks run in
        // that order already, so one pass sets them; the post stage starts past every voice block.
        let mut col = vec![0usize; nodes.len()];
        let voice_cols = |col: &[usize]| (0..post.min(nodes.len())).map(|j| col[j] + 1).max().unwrap_or(0);
        for i in 0..nodes.len() {
            let mut c = if nodes[i].post { voice_cols(&col) } else { 0 };
            for e in edges.iter().filter(|e| e.to == End::Node(i) && !e.back) {
                if let End::Node(j) = e.from { c = c.max(col[j] + 1); }
            }
            col[i] = c;
        }
        let cols = col.iter().map(|c| c + 1).max().unwrap_or(0);
        let mut rows = vec![0usize; cols + 1];
        for (i, n) in nodes.iter_mut().enumerate() { n.col = col[i]; n.row = rows[col[i]]; rows[col[i]] += 1; }
        for (k, s) in sinks.iter_mut().enumerate() { s.col = cols; s.row = k; }
        let order = ["in", "sidechain", "notes"];
        sources.sort_by_key(|s| order.iter().position(|o| o == s));
        Inside {
            name: d.name.clone(), kind: d.kind.clone(),
            knobs: d.params.iter().map(|p| Knob { id: p.id.clone(), label: p.label.clone(), param: p.clone() }).collect(),
            sources, nodes, sinks, edges, cols,
        }
    }

    /// The blocks that read a knob (lit when it is picked).
    pub fn readers(&self, knob: &str) -> Vec<usize> { (0..self.nodes.len()).filter(|&i| self.nodes[i].knobs.iter().any(|k| k == knob)).collect() }
}

/// An expr in words: knobs by their names on the card, × and − for * and -, a choice knob's test by its choice.
pub fn words(a: &Ast, d: &Device) -> String { say(a, d, 0) }

fn prec(o: &str) -> u8 {
    match o { "||" => 2, "&&" => 3, "==" | "!=" => 4, "<" | ">" | "<=" | ">=" => 5, "+" | "-" => 6, "*" | "/" | "%" => 7, "^" => 8, _ => 9 }
}

fn num(n: f64) -> String {
    let t = if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { let s = format!("{n:.4}"); s.trim_end_matches('0').trim_end_matches('.').to_string() };
    t.replace('-', "−")
}

fn say(a: &Ast, d: &Device, outer: u8) -> String {
    let knob = |n: &str| d.params.iter().find(|p| p.id == n);
    let (s, p) = match a {
        Ast::Num(n) => (num(*n), 10),
        Ast::Name(n) => (knob(n).map(|p| p.label.clone()).unwrap_or_else(|| n.clone()), 10),
        Ast::Neg(x) => (format!("−{}", say(x, d, 9)), 9),
        Ast::Not(x) => (format!("not {}", say(x, d, 9)), 9),
        Ast::Bin(o, l, r) => {
            // A choice knob tested against one of its choices: "Mode is Tape".
            let choice = match (&**l, &**r) {
                (Ast::Name(n), Ast::Num(k)) if *o == "==" || *o == "!=" => knob(n).and_then(|p| p.choices.get(*k as usize).map(|c| (p.label.clone(), c.clone()))),
                _ => None,
            };
            if let Some((label, c)) = choice {
                (format!("{label} {} {c}", if *o == "==" { "is" } else { "isn't" }), 4)
            } else {
                let p = prec(o);
                let w = match *o { "*" => "×", "-" => "−", "<=" => "≤", ">=" => "≥", "!=" => "≠", "==" => "=", "&&" => "and", "||" => "or", x => x };
                // Left-leaning: the right side of − and / needs brackets at the same strength.
                (format!("{} {w} {}", say(l, d, p), say(r, d, if matches!(*o, "-" | "/" | "%" | "^") { p + 1 } else { p })), p)
            }
        }
        Ast::Sel(c, x, y) => (format!("{} ? {} : {}", say(c, d, 2), say(x, d, 2), say(y, d, 1)), 1),
        Ast::Call(f, xs) => {
            let f = match f.as_str() { "db" => "dB", "todb" => "to dB", x => x };
            (format!("{f}({})", xs.iter().map(|x| say(x, d, 0)).collect::<Vec<_>>().join(", ")), 10)
        }
    };
    if p < outer { format!("({s})") } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{DUCK, SYNTH};

    #[test]
    fn the_ducking_delay_reads_left_to_right_in_the_order_it_runs() {
        let d = crate::read(DUCK).unwrap();
        let x = Inside::of(&d);
        let at = |n: &str| x.nodes.iter().position(|b| b.name == n).unwrap();
        // lfo and env read nothing but sources: the first column; the delay reads the lfo; sat the delay; out both.
        assert_eq!((x.nodes[at("lfo")].col, x.nodes[at("env")].col, x.nodes[at("dly")].col, x.nodes[at("sat")].col, x.nodes[at("out")].col), (0, 0, 1, 2, 3));
        assert_eq!(x.cols, 4);
        assert_eq!(x.sources, vec!["in", "sidechain"]);
        assert_eq!(x.sinks, vec![Sink { name: "Output".into(), col: 4, row: 0 }]);
        // The delay's feedback reads `out`, which runs after it: a cord drawn as feedback.
        assert!(x.edges.contains(&Edge { from: End::Node(at("out")), to: End::Node(at("dly")), slot: "feedback".into(), back: true }));
        assert!(x.edges.contains(&Edge { from: End::Source("sidechain".into()), to: End::Node(at("env")), slot: "input".into(), back: false }));
        // The delay's input was left at `in`: a cord from the input, no line.
        assert!(x.edges.contains(&Edge { from: End::Source("in".into()), to: End::Node(at("dly")), slot: "input".into(), back: false }));
        let dly = &x.nodes[at("dly")];
        assert_eq!(dly.lines.iter().map(|l| (l.slot.as_str(), l.text.as_str())).collect::<Vec<_>>(),
            vec![("time", "Time × (1 + Wobble × 0.02 × lfo)"), ("feedback", "0.35 + 0.1 × out")]);
        assert_eq!(dly.option, "2000 ms");
        assert_eq!(x.nodes[at("sat")].lines[0].text, "Mode is Tape ? 6 : 0");
        assert_eq!(x.nodes[at("out")].lines.iter().map(|l| (l.slot.as_str(), l.text.as_str())).collect::<Vec<_>>(), vec![("wet", "sat × dB(−Duck × env)")]);
        assert_eq!(x.readers("duck"), vec![at("out")]);
        assert_eq!(x.readers("time"), vec![at("dly")]);
        // Bypass passes a delay's input, a mix's dry; an LFO isn't sound to hear.
        assert_eq!((dly.through, x.nodes[at("out")].through, x.nodes[at("lfo")].through), (Some(0), Some(0), None));
        assert!(dly.sound && !x.nodes[at("lfo")].sound && !x.nodes[at("env")].sound);
        assert!(!x.nodes[at("lfo")].about.is_empty());
    }

    #[test]
    fn an_instrument_hears_notes_and_its_post_stage_hears_the_voices() {
        let d = crate::read(SYNTH).unwrap();
        let x = Inside::of(&d);
        assert!(x.sources.contains(&"notes".to_string()), "{:?}", x.sources);
        assert_eq!(x.sinks.len(), 1);
        // Every block stands right of what it reads, unless it reads it back.
        for e in &x.edges {
            if let (End::Node(a), End::Node(b), false) = (&e.from, &e.to, e.back) { assert!(x.nodes[*a].col < x.nodes[*b].col, "{e:?}"); }
        }
        // Rows in a column don't repeat.
        for c in 0..x.cols { let mut r: Vec<usize> = x.nodes.iter().filter(|n| n.col == c).map(|n| n.row).collect(); let n = r.len(); r.dedup(); assert_eq!(r.len(), n); }
    }

    #[test]
    fn math_keeps_its_brackets_only_where_they_matter() {
        let d = crate::read("name = \"X\"\n[params]\nmix = { range = [0, 1], default = 0.5 }\n[blocks]\nout = { kind = \"gain\", input = \"in * (1 - mix) - (in - 2) / (3 * mix)\", db = -6 }\n").unwrap();
        let x = Inside::of(&d);
        assert_eq!(x.nodes[0].lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), vec!["in × (1 − Mix) − (in − 2) / (3 × Mix)", "−6"]);
    }

    #[test]
    fn a_modulators_outputs_are_where_it_ends() {
        let d = crate::read("name = \"Wob\"\nkind = \"modulator\"\n[params]\nrate = { range = [0.1, 10], default = 1 }\n[blocks]\nl = { kind = \"lfo\", rate = \"rate\" }\n[mods]\nwobble = \"l\"\n").unwrap();
        let x = Inside::of(&d);
        assert_eq!(x.sinks.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), vec!["Moves: wobble"]);
        assert!(x.edges.contains(&Edge { from: End::Node(0), to: End::Sink(0), slot: "wobble".into(), back: false }));
    }
}
