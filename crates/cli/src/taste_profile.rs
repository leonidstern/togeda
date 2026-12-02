#![allow(dead_code, clippy::unnecessary_sort_by, clippy::manual_map, clippy::manual_is_multiple_of, clippy::manual_memcpy, clippy::unnecessary_unwrap)]
//! Taste profiles, the model learned from Keep and Revert and the words (taste.ts, second half): ranges, `check`,
//! `showProfile`, the decisions file, the logistic fit and the taught words.
use crate::json::*;
use crate::taste::*;
use crate::util::js_round;
use serde_json::Value;
use std::path::PathBuf;

fn pad_end(t: &str, n: usize) -> String { let l = t.encode_utf16().count(); if l >= n { t.to_string() } else { format!("{t}{}", " ".repeat(n - l)) } }
fn pw10(x: f64) -> f64 { 10f64.powf(x) }
fn plural(n: usize) -> &'static str { if n == 1 { "" } else { "s" } }

// ---------- taste profiles ----------

#[derive(Clone, Debug)]
pub struct SongP { pub j: J, pub file: String, pub title: String, pub measures: Measures, pub via: String, pub vibe: Option<J> }
impl SongP {
    pub fn from_j(j: &J) -> SongP {
        let st = |k: &str| match j.get(k) { Some(J::Str(t)) => t.clone(), _ => String::new() };
        let measures = match j.get("measures") { Some(J::Obj(o)) => Measures(o.iter().map(|(k, v)| (k.clone(), if let J::Num(x) = v { Some(*x) } else { None })).collect()), _ => Measures::default() };
        SongP { j: j.clone(), file: st("file"), title: st("title"), measures, via: st("via"), vibe: j.get("vibe").cloned().filter(|v| !matches!(v, J::Null)) }
    }
    /// A new song as `taste add` builds it: file, title, measures, vibe (when read), added, via.
    pub fn make(file: &str, title: &str, measures: &Measures, vibe: Option<J>, added: &str, via: &str) -> SongP {
        let mut o = vec![("file", s(file)), ("title", s(title)), ("measures", measures.to_j())];
        if let Some(v) = &vibe { o.push(("vibe", v.clone())); }
        o.push(("added", s(added)));
        o.push(("via", s(via)));
        SongP::from_j(&obj(o))
    }
}
#[derive(Clone, Debug)]
pub struct Profile { pub entries: Vec<(String, J)>, pub name: String, pub made: String, pub songs: Vec<SongP> }
impl Profile {
    pub fn new(name: &str, made: &str) -> Profile { Profile { entries: vec![("name".into(), s(name)), ("made".into(), s(made)), ("songs".into(), arr(vec![]))], name: name.into(), made: made.into(), songs: vec![] } }
    pub fn from_j(j: &J) -> Profile {
        let J::Obj(entries) = j else { return Profile { entries: vec![], name: String::new(), made: String::new(), songs: vec![] } };
        let st = |k: &str| match j.get(k) { Some(J::Str(t)) => t.clone(), _ => String::new() };
        let songs = match j.get("songs") { Some(J::Arr(a)) => a.iter().map(SongP::from_j).collect(), _ => vec![] };
        Profile { entries: entries.clone(), name: st("name"), made: st("made"), songs }
    }
    pub fn to_j(&self) -> J {
        let songs = arr(self.songs.iter().map(|x| x.j.clone()).collect());
        let mut e = self.entries.clone();
        match e.iter_mut().find(|x| x.0 == "songs") { Some(x) => x.1 = songs, None => e.push(("songs".into(), songs)) }
        J::Obj(e)
    }
}
/// `profileFile`: the name with each run of characters outside `\w space . -` made `_`, trimmed.
pub fn profile_file(name: &str) -> PathBuf {
    let mut out = String::new();
    let mut in_run = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == ' ' || c == '.' || c == '-' { out.push(c); in_run = false; } else if !in_run { out.push('_'); in_run = true; }
    }
    taste_dir().join(format!("{}.json", out.trim()))
}
pub fn load_profile(name: &str) -> anyhow::Result<Option<Profile>> {
    let f = profile_file(name);
    if !f.exists() { return Ok(None); }
    let t = std::fs::read_to_string(&f)?;
    let j = crate::jsonparse::parse_ordered(&t).ok_or_else(|| anyhow::anyhow!("Unexpected token in JSON at position 0"))?;
    Ok(Some(Profile::from_j(&j)))
}
/// `JSON.stringify(p, null, 1)`.
pub fn save_profile(p: &Profile) -> anyhow::Result<()> {
    std::fs::create_dir_all(taste_dir())?;
    std::fs::write(profile_file(&p.name), p.to_j().pretty_n(1))?;
    Ok(())
}
pub fn remove_profile(name: &str) -> bool { let f = profile_file(name); if !f.exists() { return false; } std::fs::remove_file(f).is_ok() }
/// (name, songs, made) of each profile in the folder.
pub fn profiles() -> Vec<(String, usize, String)> {
    let Ok(rd) = std::fs::read_dir(taste_dir()) else { return vec![] };
    let mut names: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".json")).collect();
    names.sort();
    names.into_iter().filter_map(|n| {
        let t = std::fs::read_to_string(taste_dir().join(n)).ok()?;
        let j = crate::jsonparse::parse_ordered(&t)?;
        let J::Arr(songs) = j.get("songs")? else { return None };
        let st = |k: &str| match j.get(k) { Some(J::Str(t)) => t.clone(), _ => String::new() };
        Some((st("name"), songs.len(), st("made")))
    }).collect()
}

#[derive(Clone, Debug)]
pub struct Range { pub median: f64, pub p10: f64, pub p90: f64, pub n: usize, pub values: Vec<f64> }
pub fn ranges(p: &Profile) -> std::collections::HashMap<String, Range> {
    let mut keys: Vec<&String> = vec![];
    for sg in &p.songs { for (k, _) in &sg.measures.0 { if !keys.contains(&k) { keys.push(k); } } }
    let mut out = std::collections::HashMap::new();
    for k in keys {
        let v: Vec<f64> = p.songs.iter().filter_map(|sg| sg.measures.get(k)).filter(|x| x.is_finite()).collect();
        if !v.is_empty() { out.insert(k.clone(), Range { median: r1(median(&v)), p10: r1(quant(&v, 0.1)), p90: r1(quant(&v, 0.9)), n: v.len(), values: v }); }
    }
    out
}

fn pc(x: f64) -> String { format!("{}%", js(js_round(x * 100.0))) }
pub struct Word { pub key: &'static str, pub what: &'static str, pub is: fn(f64) -> String, pub range: fn(f64) -> String, pub more: &'static str, pub less: &'static str }
fn rs(x: f64) -> String { js(x) }
fn rd(x: f64) -> String { js(js_round(x)) }
pub fn words_table() -> Vec<Word> {
    macro_rules! w { ($k:expr, $what:expr, $is:expr, $range:expr, $more:expr, $less:expr) => { Word { key: $k, what: $what, is: $is, range: $range, more: $more, less: $less } }; }
    vec![
        w!("introBars", "intro", |x| format!("is {} bars", js(x)), rs, "longer", "shorter"),
        w!("sections", "song", |x| format!("has {} sections", js(x)), rs, "more", "fewer"),
        w!("sectionBars", "sections", |x| format!("are {} bars long (median)", js(x)), rs, "longer", "shorter"),
        w!("bars", "song", |x| format!("is {} bars long", js(x)), rs, "longer", "shorter"),
        w!("fullEnergyBar", "full energy", |x| format!("arrives at bar {}", js(x)), |x| format!("bar {}", js(x)), "later", "earlier"),
        w!("barsPerChord", "chords", |x| format!("change every {} bars", js(x)), rs, "slower", "faster"),
        w!("busyLow", "low end", |x| format!("has {} hits a second (under 150 Hz)", js(x)), rs, "busier", "sparser"),
        w!("busyMid", "mids", |x| format!("have {} hits a second (150 Hz-4 kHz)", js(x)), rs, "busier", "sparser"),
        w!("busyHigh", "top", |x| format!("has {} hits a second (over 4 kHz)", js(x)), rs, "busier", "sparser"),
        w!("swing", "swing", |x| format!("is {}%", js(x)), |x| format!("{}%", js(x)), "more", "less"),
        w!("feltBpm", "felt tempo", |x| format!("is {} BPM", js(x)), |x| format!("{} BPM", rd(x)), "faster", "slower"),
        w!("decayMs", "sound", |x| format!("rings {} ms after a hit (to 12 dB under)", rd(x)), |x| format!("{} ms", rd(x)), "longer", "shorter"),
        w!("wet", "space", |x| format!("is {}% wet (how little it falls between hits)", rd(x * 100.0)), |x| format!("{}%", rd(x * 100.0)), "wetter", "drier"),
        w!("predelayMs", "reverb", |x| format!("starts {} ms after a hit", rd(x)), |x| format!("{} ms", rd(x)), "later", "sooner"),
        w!("earlyDb", "early reflections", |x| format!("are {} dB against the hit", js(x)), |x| format!("{} dB", js(x)), "stronger", "weaker"),
        w!("widthLow", "low end", |x| format!("is {}% wide", rd(x)), |x| format!("{}%", rd(x)), "wider", "narrower"),
        w!("widthMid", "mids", |x| format!("are {}% wide", rd(x)), |x| format!("{}%", rd(x)), "wider", "narrower"),
        w!("widthHigh", "top", |x| format!("is {}% wide", rd(x)), |x| format!("{}%", rd(x)), "wider", "narrower"),
        w!("attackMs", "attacks", |x| format!("take {} ms", rd(x)), |x| format!("{} ms", rd(x)), "softer", "sharper"),
        w!("sustainMs", "notes", |x| format!("hold {} ms (to 6 dB under)", rd(x)), |x| format!("{} ms", rd(x)), "longer", "shorter"),
        w!("noisy", "sound", |x| format!("is {} noisy (flatness; tonal is near 0)", js(x)), rs, "noisier", "more tonal"),
        w!("centroidHz", "tone", |x| format!("centres at {} Hz", rd(x)), |x| format!("{} Hz", rd(x)), "brighter", "darker"),
        w!("harsh", "2-5 kHz", |x| format!("hold {}% of the energy", rd(x * 100.0)), |x| format!("{}%", rd(x * 100.0)), "harsher", "softer"),
        w!("saturation", "harmonics", |x| format!("fill {}% of the spectrum", rd(x * 100.0)), |x| format!("{}%", rd(x * 100.0)), "more saturated", "cleaner"),
        w!("floorDb", "quiet moments", |x| format!("sit {} dB under the middle", js(x)), |x| format!("{} dB", js(x)), "fuller", "emptier"),
        w!("hiss", "hiss", |x| format!("is {} dB", js(x)), |x| format!("{} dB", js(x)), "more", "less"),
        w!("sweeps", "filter sweeps", |x| format!("come {} times in 16 bars", js(x)), rs, "more often", "less often"),
        w!("swells", "swells", |x| format!("come {} times in 16 bars", js(x)), rs, "more often", "less often"),
        w!("moving", "motion", |x| format!("moves in {}% of the bars (static under 10%)", rd(x * 100.0)), |x| format!("{}%", rd(x * 100.0)), "busier", "stiller"),
        w!("lfoHz", "tremolo or wobble", |x| format!("runs at {} Hz", js(x)), |x| format!("{} Hz", js(x)), "faster", "slower"),
        w!("throws", "throws (one hit sent to a reverb or delay)", |x| format!("come {} times in 16 bars", js(x)), rs, "more often", "less often"),
        w!("breakShare", "breaks", |x| format!("take {} of the bars", pc(x)), pc, "more", "less"),
        w!("dropoutShare", "low end", |x| format!("drops out in {} of the bars", pc(x)), pc, "more", "less"),
        w!("longestStill", "longest stretch with nothing new", |x| if x != 0.0 && !x.is_nan() { format!("is {} bars", js(x)) } else { "is under 8 bars".into() }, rs, "longer", "shorter"),
        w!("copiedShare", "bars", |x| format!("copy an earlier bar exactly {} of the time", pc(x)), pc, "more", "less"),
        w!("changesWithNothing", "section changes", |x| format!("have nothing at the change {} of the time", pc(x)), pc, "more", "less"),
        w!("fillShare", "changes", |x| format!("have a fill {} of the time", pc(x)), pc, "more", "less"),
        w!("riserShare", "changes", |x| format!("have a riser {} of the time", pc(x)), pc, "more", "less"),
        w!("gapShare", "changes", |x| format!("have a gap or drop-out {} of the time", pc(x)), pc, "more", "less"),
        w!("impactShare", "changes", |x| format!("have an impact {} of the time", pc(x)), pc, "more", "less"),
        w!("reverseShare", "changes", |x| format!("have a reverse {} of the time", pc(x)), pc, "more", "less"),
        w!("contrastDb", "loudest section", |x| format!("is {} dB over the quietest", js(x)), |x| format!("{} dB", js(x)), "more contrast", "less contrast"),
        w!("contrastBusy", "loudest section", |x| if x >= 0.0 { format!("has {} more hits a second than the quietest", js(x)) } else { format!("has {} fewer hits a second than the quietest", js(-x)) }, rs, "more", "fewer"),
        w!("contrastWidth", "loudest section", |x| if x >= 0.0 { format!("is {} points wider than the quietest", js(x)) } else { format!("is {} points narrower than the quietest", js(-x)) }, rs, "more", "less"),
        w!("hookRange", "top line", |x| format!("spans {} semitones", js(x)), rs, "wider", "narrower"),
        w!("hookSteps", "top line", |x| format!("moves by step {} of the time", pc(x)), pc, "more", "less"),
        w!("hookRepeat", "top line", |x| format!("repeats an earlier bar's phrase {} of the time", pc(x)), pc, "more", "less"),
        w!("hookNotes", "top line", |x| format!("has {} notes a bar", js(x)), rs, "more", "fewer"),
        w!("tensionPeaks", "song", |x| format!("has {} tension peaks", js(x)), rs, "more", "fewer"),
        w!("tensionBuilt", "tension peaks", |x| format!("are built up to {} of the time", pc(x)), pc, "more", "less"),
        w!("tensionReleased", "tension peaks", |x| format!("are let go after {} of the time", pc(x)), pc, "more", "less"),
        w!("midShare", "mids", |x| format!("hold {} of the energy", pc(x)), pc, "more", "less"),
        w!("accentSpread", "drum loudness", |x| format!("varies {}", pc(x)), pc, "more", "less"),
        w!("clubLow", "low end", |x| format!("is {} of what's heard on a club system", pc(x)), pc, "heavier", "lighter"),
        w!("subDb", "very low bass (under 36 Hz)", |x| format!("is {} dB against 50-100 Hz", js(x)), |x| format!("{} dB", js(x)), "more", "less"),
        w!("changeEvery", "changes", |x| format!("come every {} bars", js(x)), rs, "rarer (more static)", "more often (busier)"),
        w!("onPhrase", "changes", |x| format!("land on a 4-bar line {} of the time", pc(x)), pc, "more", "less"),
        w!("longestNoChange", "longest run with no change", |x| format!("is {} bars", js(x)), rs, "longer", "shorter"),
        w!("drops", "song", |x| format!("has {} drops after a breakdown", js(x)), rs, "more", "fewer"),
        w!("dropLowDb", "drops", |x| format!("bring the low end back {} dB", js(x)), |x| format!("{} dB", js(x)), "harder", "softer"),
        w!("dropBuilt", "breakdowns", |x| format!("build into the drop {} of the time", pc(x)), pc, "more", "less"),
        w!("dropOnPhrase", "drops", |x| format!("land on an 8-bar line {} of the time", pc(x)), pc, "more", "less"),
        w!("lowJitterMs", "low end", |x| format!("wanders {} ms off its beat", js(x)), |x| format!("{} ms", js(x)), "looser", "tighter"),
    ]
}
pub const ARCS: [(&str, &str); 3] = [("energy", "loudness"), ("bright", "brightness"), ("width", "width")];
pub const ARC: usize = 8;
const PART: [&str; 8] = ["the start", "the first quarter", "the first third", "before the middle", "after the middle", "the last third", "the last quarter", "the end"];

pub struct CheckRow { pub key: &'static str, pub yours: f64, pub median: f64, pub p10: f64, pub p90: f64, pub below: f64 }
pub struct CheckOut { pub profile: String, pub songs: usize, pub outside: Vec<String>, pub rows: Vec<CheckRow>, pub suggested: Vec<String>, pub note: Option<String> }
impl CheckOut {
    /// The answer as JSON in the order `check` builds it (taste check appends `vibe` and `theirVibe`).
    pub fn to_j(&self) -> Vec<(String, J)> {
        let mut o = vec![("profile".to_string(), s(self.profile.clone())), ("songs".into(), n(self.songs as f64)), ("outside".into(), arr(self.outside.iter().map(|x| s(x.clone())).collect())),
            ("measures".into(), J::Obj(self.rows.iter().map(|r| (r.key.to_string(), obj(vec![("yours", n(r.yours)), ("median", n(r.median)), ("p10", n(r.p10)), ("p90", n(r.p90)), ("below", n(r.below))]))).collect())),
            ("suggested".into(), arr(self.suggested.iter().map(|x| s(x.clone())).collect()))];
        if let Some(t) = &self.note { o.push(("note".into(), s(t.clone()))); }
        o
    }
}
fn qs(t: &str) -> String { let mut o = String::new(); quote(t, &mut o); o }
pub struct CheckOpts<'a> { pub project: Option<&'a str>, pub transitions_of: Option<&'a [Change]>, pub monotony_of: Option<&'a Monotony>, pub drum_track: Option<&'a str> }
pub fn check(m: &Measures, p: &Profile, opts: &CheckOpts) -> CheckOut {
    let r = ranges(p);
    let nn = p.songs.len();
    let (mut out, mut suggested, mut rows): (Vec<String>, Vec<String>, Vec<CheckRow>) = (vec![], vec![], vec![]);
    let of = |share: f64| if nn >= 10 { format!("{}% of {}", js(js_round(share * 100.0)), p.name) } else { format!("{} of the {} songs in {}", js(js_round(share * nn as f64)), nn, p.name) };
    for w in words_table() {
        let (Some(x), Some(rg)) = (m.get(w.key), r.get(w.key)) else { continue };
        if rg.n < 2 { continue; }
        let below = rg.values.iter().filter(|v| **v < x).count() as f64 / rg.n as f64;
        let above = rg.values.iter().filter(|v| **v > x).count() as f64 / rg.n as f64;
        rows.push(CheckRow { key: w.key, yours: x, median: rg.median, p10: rg.p10, p90: rg.p90, below: r1(below) });
        let theirs = format!("theirs: {}", if rg.p10 == rg.p90 { (w.range)(rg.median) } else { format!("{} to {}", (w.range)(rg.p10), (w.range)(rg.p90)) });
        if x > rg.p90 && below >= 0.8 { out.push(format!("your {} {}, {} than {} ({})", w.what, (w.is)(x), w.more, of(below), theirs)); }
        else if x < rg.p10 && above >= 0.8 { out.push(format!("your {} {}, {} than {} ({})", w.what, (w.is)(x), w.less, of(above), theirs)); }
    }
    for (a, word) in ARCS {
        let mut worst: Option<(usize, f64, f64, &Range)> = None;
        for k in 1..=ARC {
            let key = format!("{a}{k}");
            let (Some(x), Some(rg)) = (m.get(&key), r.get(&key)) else { continue };
            if rg.n < 3 { continue; }
            let d = if x > rg.p90 { x - rg.p90 } else if x < rg.p10 { x - rg.p10 } else { 0.0 };
            if d.abs() > worst.map_or(0.0, |w| w.1.abs()) { worst = Some((k, d, x, rg)); }
        }
        let big = if a == "energy" { 2.0 } else if a == "bright" { 3.0 } else { 10.0 };
        if let Some((k, d, x, rg)) = worst.filter(|w| w.1.abs() >= big) {
            out.push(format!("{}: your {} is {} than theirs ({}{}, theirs {} to {})", PART[k - 1], word, if d > 0.0 { "higher" } else { "lower" }, js(r1(x)),
                if a == "energy" { " dB under your loudest" } else if a == "bright" { "% over 4 kHz" } else { "% side" }, js(rg.p10), js(rg.p90)));
        }
    }
    let tr = opts.transitions_of;
    if let (Some(tr), Some(cn)) = (tr.filter(|t| !t.is_empty()), r.get("changesWithNothing")) {
        if m.get("changesWithNothing").is_some_and(|x| x > cn.p90) {
            let theirs: Vec<&str> = ["fill", "gap", "riser", "impact", "reverse"].into_iter().filter(|k| r.get(&format!("{k}Share")).map_or(0.0, |x| x.median) >= 0.3).collect();
            let none: Vec<&Change> = tr.iter().filter(|c| change_text(c) == "nothing").collect();
            out.push(format!("{} of {} changes have nothing{} (bars {})", none.len(), tr.len(),
                if theirs.is_empty() { String::new() } else { format!(", theirs have {}", theirs.iter().map(|k| match *k { "gap" => "a gap".to_string(), "impact" => "an impact".to_string(), k => format!("a {k}") }).collect::<Vec<_>>().join(" or ")) },
                none.iter().map(|c| js(c.bar)).collect::<Vec<_>>().join(", ")));
        }
    }
    if let Some(project) = opts.project {
        let pq = qs(project);
        let drums = qs(opts.drum_track.unwrap_or("Drums"));
        let med = |k: &str| r.get(k).map_or(0.0, |x| x.median);
        for c in tr.unwrap_or(&[]).iter().filter(|c| change_text(c) == "nothing").take(3) {
            if med("fillShare") >= 0.3 { suggested.push(format!("togeda patterns --fill   # then: togeda pattern {pq} <a drummer's fill> --at {} --bars 1 --track {drums} --dry-run, or write a fill into bar {} in your score file (a fill into {})", js(c.bar - 1.0), js(c.bar - 1.0), c.name)); }
            if med("riserShare") >= 0.3 { suggested.push(format!("togeda auto {pq} <pad or noise track> vol --shape ramp --from {} --to {} --start -24 --end 0 --dry-run   # a riser into bar {}", js((c.bar - 2.0).max(1.0)), js(c.bar), js(c.bar))); }
            if med("gapShare") >= 0.3 { suggested.push(format!("togeda auto {pq} main vol {b}.4.1=0 {b}.4.2=-60 {b}.4.4=-60 {c}=0 --dry-run   # a gap on the last beat before bar {c}", b = js(c.bar - 1.0), c = js(c.bar))); }
        }
        if let (Some(mono), Some(ls), Some(x)) = (opts.monotony_of, r.get("longestStill"), m.get("longestStill")) {
            if x > ls.p90 { for sr in mono.still_runs.iter().take(2) { suggested.push(format!("togeda vary {pq} '#<clip in {}>' --busier 0.4 --bar {} --dry-run   # something new in {}; or write a change there in your score file", bars(sr.from, sr.to), js(sr.from + 7.0), bars(sr.from, sr.to))); } }
        }
        if let (Some(x), Some(ib)) = (m.get("introBars"), r.get("introBars")) {
            if x > ib.p90 { suggested.push(format!("togeda section {pq} list   # then shorten the intro to about {} bars (section … delete, or move clips with move)", js(ib.median))); }
        }
    }
    CheckOut { profile: p.name.clone(), songs: nn, outside: if out.is_empty() { vec![format!("inside {}'s ranges on every measure", p.name)] } else { out }, rows, suggested,
        note: if nn < 3 { Some(format!("only {nn} song{} in {}: the ranges are rough", plural(nn), p.name)) } else { None } }
}
pub fn show_profile(p: &Profile) -> String {
    let r = ranges(p);
    let mut lines = vec![format!("{}: {} song{} (made {})", p.name, p.songs.len(), plural(p.songs.len()), p.made.chars().take(10).collect::<String>())];
    for w in words_table() {
        let Some(rg) = r.get(w.key) else { continue };
        lines.push(format!("  {} {} {} (10-90%: {} to {})", pad_end(w.key, 20), w.what, (w.is)(rg.median), (w.range)(rg.p10), (w.range)(rg.p90)));
    }
    for (a, word) in ARCS {
        let v: Vec<Option<f64>> = (0..ARC).map(|k| r.get(&format!("{a}{}", k + 1)).map(|x| x.median)).collect();
        if v.iter().all(Option::is_some) { lines.push(format!("  {} {}", pad_end(&format!("{word} over the song (eighths)"), 44), v.iter().map(|x| js(x.unwrap())).collect::<Vec<_>>().join(" "))); }
    }
    lines.push(String::new());
    for sg in &p.songs { lines.push(format!("  {}{}", sg.title, if sg.via == "link" { "  (listened)" } else { "" })); }
    lines.join("\n")
}

// ---------- learning from Keep and Revert ----------

pub const FEATURES: [&str; 10] = ["loudness", "brightness", "busy", "lowEnd", "width", "novelty", "copied", "earCandy", "lufs", "notes"];
pub type Feat = [f64; 10];
fn say_of(k: usize) -> (&'static str, &'static str) {
    [("edits that make their bars louder", "quieter ones"), ("edits that make it brighter", "darker ones"), ("edits that make it busier", "sparser ones"), ("edits that add low end", "ones that take it away"),
     ("edits that make it wider", "narrower ones"), ("edits that add change from bar to bar", "steadier ones"), ("edits that add exact repeats", "ones with fewer"),
     ("edits that add fills, gaps or risers at changes", "ones with fewer"), ("edits that make the mix louder", "quieter ones"), ("bigger edits (more notes)", "smaller ones")][k]
}
fn short_of(k: usize) -> (&'static str, &'static str) {
    [("louder bars", "quieter bars"), ("brighter", "darker"), ("busier", "sparser"), ("more low end", "less low end"), ("wider", "narrower"), ("more change", "steadier"),
     ("more exact repeats", "fewer exact repeats"), ("more at changes", "less at changes"), ("louder mix", "quieter mix"), ("more notes changed", "fewer notes changed")][k]
}
#[derive(Clone, Debug)]
pub struct Decision { pub key: String, pub project: String, pub kind: String, pub at: f64, pub by: String, pub what: String, pub x: Feat, pub y: f64, pub words: Option<String> }
impl Decision {
    pub fn to_j(&self) -> J {
        let mut o = vec![("key", s(self.key.clone())), ("project", s(self.project.clone())), ("kind", s(self.kind.clone())), ("at", n(self.at)), ("by", s(self.by.clone())), ("what", s(self.what.clone())),
            ("x", J::Obj(FEATURES.iter().enumerate().map(|(i, f)| (f.to_string(), n(self.x[i]))).collect())), ("y", n(self.y))];
        if let Some(w) = &self.words { o.push(("words", s(w.clone()))); }
        obj(o)
    }
}
pub fn decisions_file() -> PathBuf { taste_dir().join("decisions.jsonl") }
pub fn decisions(all: bool) -> Vec<Decision> {
    let Ok(t) = std::fs::read_to_string(decisions_file()) else { return vec![] };
    t.split('\n').filter(|l| !l.is_empty()).filter_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        let what = v.get("what").and_then(Value::as_str).unwrap_or("").to_string();
        if !all && what == "marker" { return None; }
        let xo = v.get("x");
        let mut x = [0.0; 10];
        for (i, f) in FEATURES.iter().enumerate() { x[i] = xo.and_then(|o| o.get(f)).and_then(Value::as_f64).unwrap_or(f64::NAN); }
        let st = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        Some(Decision { key: st("key"), project: st("project"), kind: st("kind"), at: v.get("at").and_then(Value::as_f64).unwrap_or(f64::NAN), by: st("by"), what, x, y: v.get("y").and_then(Value::as_f64).unwrap_or(f64::NAN),
            words: v.get("words").and_then(Value::as_str).filter(|w| !w.is_empty()).map(str::to_string) })
    }).collect()
}
pub fn log_decision(d: &Decision) -> anyhow::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(taste_dir())?;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(decisions_file())?;
    writeln!(f, "{}", d.to_j().compact())?;
    Ok(())
}

/// A region of a song in the features above (the ear's bars a..z, 1-based), plus the whole mix's loudness.
pub fn region_features(ear: &Ear, a: f64, z: f64, lufs: f64, notes: f64, changes: &[Change]) -> Feat {
    let lo = (a - 1.0).max(0.0) as usize;
    let hi = (ear.bars.len() as f64).min(z).max(0.0) as usize;
    let b: Vec<&EarBar> = ear.bars.get(lo..hi.max(lo)).unwrap_or(&[]).iter().filter(|x| x.level > -70.0).collect();
    let copied: f64 = ear.copies.iter().map(|c| (z.min(c.to) - a.max(c.from) + 1.0).max(0.0)).sum();
    let nlo = (a - 1.0).max(0.0) as usize;
    let nov: Vec<f64> = ear.novelty.iter().skip(nlo).take((z.max(0.0) as usize).saturating_sub(nlo)).copied().collect();
    [
        if b.is_empty() { -80.0 } else { 10.0 * mean(&b.iter().map(|x| pw10(x.level / 10.0)).collect::<Vec<_>>()).log10() },
        mean(&b.iter().map(|x| mean(&x.bright)).collect::<Vec<_>>()), mean(&b.iter().map(|x| x.on[0] + x.on[1] + x.on[2]).collect::<Vec<_>>()),
        if b.is_empty() { -80.0 } else { 10.0 * (mean(&b.iter().map(|x| pw10(x.band[0] / 10.0)).collect::<Vec<_>>()) + 1e-12).log10() },
        mean(&b.iter().map(|x| x.width).collect::<Vec<_>>()), mean(&nov), copied / (z - a + 1.0).max(1.0),
        changes.iter().filter(|c| c.bar >= a && c.bar <= z + 1.0).map(|c| change_kinds(c) as f64).sum(), lufs, (1.0 + notes).log2(),
    ]
}

pub struct Fit { pub weights: Feat, pub scale: Feat, pub bias: f64, pub fits: f64 }
pub fn fit(rows: &[Decision]) -> Fit {
    let nrows = rows.len();
    let mut scale = [1.0; 10];
    for (i, sc) in scale.iter_mut().enumerate() { let v = mean(&rows.iter().map(|r| r.x[i].powi(2)).collect::<Vec<_>>()).sqrt(); *sc = if v == 0.0 || v.is_nan() { 1.0 } else { v }; }
    struct Row { v: [f64; 10], y: f64, b: f64 }
    let mut xs: Vec<Row> = vec![];
    for r in rows {
        let mut v = [0.0; 10];
        for i in 0..10 { v[i] = r.x[i] / scale[i]; }
        if r.kind == "take" {
            let mut nv = [0.0; 10];
            for i in 0..10 { nv[i] = -r.x[i] / scale[i]; }
            xs.push(Row { v, y: 1.0, b: 0.0 });
            xs.push(Row { v: nv, y: 0.0, b: 0.0 });
        } else {
            xs.push(Row { v, y: r.y, b: 1.0 });
        }
    }
    let mut w = [0.0f64; 10];
    let mut bias = 0.0f64;
    let (lambda, rate) = (1.0 / 1.0f64.max(nrows as f64), 0.5);
    for _ in 0..2000 {
        let mut g = [0.0f64; 10];
        let mut gb = 0.0;
        for r in &xs {
            let mut z = 0.0;
            for i in 0..10 { z += r.v[i] * w[i]; }
            let z = z + bias * r.b;
            let p = 1.0 / (1.0 + (-z).exp());
            let e = p - r.y;
            for i in 0..10 { g[i] += e * r.v[i]; }
            gb += e * r.b;
        }
        for i in 0..10 { w[i] -= rate * (g[i] / xs.len() as f64 + lambda * w[i]); }
        bias -= rate * (gb / xs.len() as f64);
    }
    let right = xs.iter().filter(|r| { let mut z = 0.0; for i in 0..10 { z += r.v[i] * w[i]; } (if z + bias * r.b > 0.0 { 1.0 } else { 0.0 }) == r.y }).count();
    let mut weights = [0.0; 10];
    for i in 0..10 { weights[i] = js_round(w[i] * 100.0) / 100.0; }
    Fit { weights, scale, bias: js_round(bias * 100.0) / 100.0, fits: r1(right as f64 / 1.0f64.max(xs.len() as f64)) }
}
pub const ENOUGH: usize = 10;
pub fn learned_text(rows: &[Decision]) -> Vec<String> {
    let c = |k: &str| rows.iter().filter(|r| r.kind == k).count();
    let (keeps, reverts, takes) = (c("keep"), c("revert"), c("take"));
    let head = format!("learned from {} decision{} ({keeps} kept, {reverts} reverted, {takes} take pair{})", rows.len(), plural(rows.len()), plural(takes));
    if rows.len() < ENOUGH { return vec![head, format!("too few to learn from: {ENOUGH} or more first (keep or revert agents' edits, keep takes), so nothing is ranked by it yet")]; }
    let f = fit(rows);
    let strength = |w: f64| if w.abs() >= 1.0 { "strongly" } else if w.abs() >= 0.4 { "clearly" } else { "slightly" };
    let mut idx: Vec<usize> = (0..10).filter(|k| f.weights[*k].abs() >= 0.15).collect();
    idx.sort_by(|a, b| f.weights[*b].abs().partial_cmp(&f.weights[*a].abs()).unwrap_or(std::cmp::Ordering::Equal));
    let said: Vec<String> = idx.iter().map(|k| { let w = f.weights[*k]; let (a, b) = say_of(*k); format!("{} {} {} (and {} {})", strength(w), if w > 0.0 { "keeps" } else { "reverts" }, a, if w > 0.0 { "reverts" } else { "keeps" }, b) }).collect();
    let mut out = vec![head, format!("fits {}% of them; keeps {}% of edits when nothing stands out", js(js_round(f.fits * 100.0)), js(js_round(100.0 / (1.0 + (-f.bias).exp()))))];
    if said.is_empty() { out.push("no feature stands out yet".into()); } else { out.extend(said); }
    out
}
pub fn score(rows: &[Decision], x: &Feat) -> Option<f64> {
    if rows.len() < ENOUGH { return None; }
    let f = fit(rows);
    let mut sum = 0.0;
    for k in 0..10 { sum += (f.weights[k] * x[k]) / f.scale[k]; }
    Some(js_round(sum * 100.0) / 100.0)
}
pub fn delta_text(x: &Feat) -> String {
    let big = [1.0, 2.0, 1.0, 2.0, 5.0, 0.02, 0.15, 1.0, 0.5, 1.0];
    let w: Vec<String> = (0..10).filter(|k| x[*k].abs() >= big[*k]).map(|k| { let sh = short_of(k); format!("{} ({}{})", if x[k] > 0.0 { sh.0 } else { sh.1 }, if x[k] > 0.0 { "+" } else { "" }, js(r1(x[k]))) }).collect();
    if w.is_empty() { "little change you'd hear".into() } else { w.join(", ") }
}

// ---------- words ----------

/// An ask's words as kept: the comment without @names and the bars note, lower case.
pub fn ask_words(body: &str) -> String {
    let cs: Vec<char> = body.chars().collect();
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-');
    let mut a: Vec<char> = vec![];
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '@' && cs.get(i + 1).is_some_and(|c| word(*c)) {
            i += 1;
            while i < cs.len() && word(cs[i]) { i += 1; }
            a.push(' ');
        } else { a.push(cs[i]); i += 1; }
    }
    // /\(bars? [^)]*\)/gi
    let mut b: Vec<char> = vec![];
    let mut i = 0;
    while i < a.len() {
        if a[i] == '(' {
            let head: String = a[i + 1..].iter().take(5).collect::<String>().to_lowercase();
            let plen = if head.starts_with("bars ") { 6 } else if head.starts_with("bar ") { 5 } else { 0 };
            if plen > 0 {
                if let Some(close) = a[i + plen..].iter().position(|c| *c == ')') { i += plen + close + 1; b.push(' '); continue; }
            }
        }
        b.push(a[i]);
        i += 1;
    }
    let t: String = b.into_iter().collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase().chars().take(80).collect()
}
fn zeroed(x: &Feat) -> Feat { let mut o = [0.0; 10]; for i in 0..6 { o[i] = x[i]; } o }

pub struct WordLearned { pub word: String, pub asks: usize, pub kept: usize, pub reverted: usize, pub kept_change: Option<String>, pub line: String }
impl WordLearned {
    pub fn to_j(&self) -> J { obj(vec![("word", s(self.word.clone())), ("asks", n(self.asks as f64)), ("kept", n(self.kept as f64)), ("reverted", n(self.reverted as f64)), ("keptChange", self.kept_change.clone().map_or(J::Null, J::Str)), ("line", s(self.line.clone()))]) }
}
pub fn words_learned(rows: &[Decision]) -> Vec<WordLearned> {
    let mut by: Vec<(String, Vec<&Decision>)> = vec![];
    for r in rows { if let (Some(w), true) = (&r.words, r.kind != "take") { match by.iter_mut().find(|x| x.0 == *w) { Some(x) => x.1.push(r), None => by.push((w.clone(), vec![r])) } } }
    by.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
    by.into_iter().map(|(word, rs)| {
        let k: Vec<&&Decision> = rs.iter().filter(|r| r.y == 1.0).collect();
        let v: Vec<&&Decision> = rs.iter().filter(|r| r.y == 0.0).collect();
        let avg = |xs: &[&&Decision]| { let mut o = [0.0; 10]; for i in 0..10 { o[i] = mean(&xs.iter().map(|r| r.x[i]).collect::<Vec<_>>()); } o };
        let kept_change = if k.is_empty() { None } else { Some(delta_text(&zeroed(&avg(&k)))) };
        let rev_change = if v.is_empty() { None } else { Some(delta_text(&zeroed(&avg(&v)))) };
        let line = format!("\"{word}\": {} ask{}, {} kept, {} reverted{}{}", rs.len(), plural(rs.len()), k.len(), v.len(),
            kept_change.as_ref().map_or(String::new(), |c| format!("; kept edits made it {c}")), rev_change.as_ref().map_or(String::new(), |c| format!("; reverted ones {c}")));
        WordLearned { word, asks: rs.len(), kept: k.len(), reverted: v.len(), kept_change, line }
    }).collect()
}

#[derive(Clone, Debug)]
pub struct WordExample { pub word: String, pub project: String, pub from: f64, pub to: f64, pub x: Feat, pub at: f64, pub j: J }
impl WordExample {
    pub fn make(word: &str, project: &str, from: f64, to: f64, x: &Feat, at: f64) -> WordExample {
        let j = obj(vec![("word", s(word)), ("project", s(project)), ("from", n(from)), ("to", n(to)), ("x", J::Obj(FEATURES.iter().enumerate().map(|(i, f)| (f.to_string(), n(x[i]))).collect())), ("at", n(at))]);
        WordExample { word: word.into(), project: project.into(), from, to, x: *x, at, j }
    }
}
pub fn words_file() -> PathBuf { taste_dir().join("words.json") }
pub fn word_examples() -> Vec<WordExample> {
    let Some(J::Arr(a)) = std::fs::read_to_string(words_file()).ok().and_then(|t| crate::jsonparse::parse_ordered(&t)) else { return vec![] };
    a.iter().map(|e| {
        let st = |k: &str| match e.get(k) { Some(J::Str(t)) => t.clone(), _ => String::new() };
        let f = |k: &str| match e.get(k) { Some(J::Num(x)) => *x, _ => f64::NAN };
        let mut x = [f64::NAN; 10];
        for (i, k) in FEATURES.iter().enumerate() { if let Some(J::Num(v)) = e.get("x").and_then(|o| o.get(k)) { x[i] = *v; } }
        WordExample { word: st("word"), project: st("project"), from: f("from"), to: f("to"), x, at: f("at"), j: e.clone() }
    }).collect()
}
pub fn save_word_examples(list: &[WordExample]) -> anyhow::Result<()> {
    std::fs::create_dir_all(taste_dir())?;
    std::fs::write(words_file(), arr(list.iter().map(|e| e.j.clone()).collect()).pretty_n(1))?;
    Ok(())
}
pub fn word_sound(word: &str, list: &[WordExample]) -> Option<(Feat, usize)> {
    let xs: Vec<&WordExample> = list.iter().filter(|e| e.word == word).collect();
    if xs.is_empty() { return None; }
    let mut x = [0.0; 10];
    for i in 0..10 { x[i] = mean(&xs.iter().map(|e| e.x[i]).collect::<Vec<_>>()); }
    Some((x, xs.len()))
}
pub fn against_word(x: &Feat, word: &Feat) -> Option<String> {
    let mut d = [0.0; 10];
    for i in 0..10 { d[i] = x[i] - word[i]; }
    let t = delta_text(&zeroed(&d));
    if t == "little change you'd hear" { None } else { Some(t) }
}
