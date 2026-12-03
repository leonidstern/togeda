//! Reading a project the way `togeda.ts` reports it: bar positions, `data()` (the `info --json` and `json` shape),
//! the `info` text and `changes()` (diff, --dry-run and --json's `changes`).
use crate::json::*;
use crate::project::Open;
use crate::util::*;
use togeda_project::{
    tempo::{TempoMap, PPQ},
    types::{Clip, Song, Track},
};

pub const RATE: f64 = 48000.0;
pub const MIDI_BPM: f64 = 120.0;

// ---------- bars ----------

/// `model.barsText(t)`: "bar.beat.sixteenth", from 1.
pub fn bars_text(map: &TempoMap, t: f64) -> String {
    let starts = map.sig_starts();
    let seg = if t < 0.0 { starts[0] } else { *starts.iter().rev().find(|s| s.1 <= t).unwrap_or(&starts[0]) };
    let (sbar, stick, n, d) = seg;
    let tpb = PPQ * 4.0 * n as f64 / d as f64;
    let into = t - stick;
    let bar = sbar + (into / tpb).floor();
    let in_bar = into - (into / tpb).floor() * tpb;
    let bt = PPQ * 4.0 / d as f64;
    let beat = (in_bar / bt).floor();
    let ticks = in_bar - beat * bt;
    format!("{}.{}.{}", num(bar + 1.0), num(beat + 1.0), num((ticks / (bt / 4.0)).floor() + 1.0))
}
pub fn bar(s: &Song, t: f64) -> String { bars_text(s.tempo.as_ref().expect("tempo map"), t) }

/// `model.parseBarsText`: "9" is bar 9, "9.2" its second beat; None when it isn't a position.
pub fn parse_bars_text(map: &TempoMap, s: &str) -> Option<f64> {
    let parts = bar_parts(s)?;
    let (b, beat, six) = (parts[0], *parts.get(1).unwrap_or(&1.0), *parts.get(2).unwrap_or(&1.0));
    let at = map.tick_of_bar(b - 1.0);
    let bt = map.beat_ticks_at(at);
    Some(at + (beat - 1.0) * bt + (six - 1.0) * (bt / 4.0))
}
/// The numbers of a typed position ("5", "5.2", "5.2.3"), each at least 1; None when it isn't one.
fn bar_parts(s: &str) -> Option<Vec<f64>> {
    // `s.trim().split(/[.:\s]+/).map(Number)`: runs of separators split, a leading or trailing run leaves an empty piece (Number("") is 0).
    let t = s.trim();
    let sep = |c: char| c == '.' || c == ':' || c.is_whitespace();
    let mut parts: Vec<f64> = vec![];
    let mut cur = String::new();
    let mut in_sep = false;
    for c in t.chars() {
        if sep(c) { if !in_sep { parts.push(cur.parse::<f64>().unwrap_or(if cur.is_empty() { 0.0 } else { f64::NAN })); cur.clear(); in_sep = true; } }
        else { in_sep = false; cur.push(c); }
    }
    parts.push(cur.parse::<f64>().unwrap_or(if cur.is_empty() { 0.0 } else { f64::NAN }));
    if parts.is_empty() || parts.len() > 3 || parts.iter().any(|n| !n.is_finite() || *n < 1.0) { return None; }
    Some(parts)
}
/// A beat past the bar's beats (1.5 in 4/4) or a sixteenth past 4 would roll into the next beat or bar: refused (COM-2).
fn rolls_over(map: &TempoMap, s: &str) -> bool {
    let Some(p) = bar_parts(s) else { return false };
    let (n, _) = map.sig_at(map.tick_of_bar(p[0] - 1.0));
    p.get(1).is_some_and(|b| *b > n as f64) || p.get(2).is_some_and(|x| *x > 4.0)
}
pub fn tick(s: &Song, text: &str) -> anyhow::Result<f64> {
    let map = s.tempo.as_ref().expect("tempo map");
    parse_bars_text(map, text).filter(|_| !rolls_over(map, text)).ok_or_else(|| crate::util::usage(format!("\"{text}\" isn't a bar position (bar.beat.sixteenth, like 5 or 5.1.1)")))
}
pub fn song_end(s: &Song) -> f64 { s.clips.iter().fold(0.0, |a, c| a.max(c.end_tick)) }

// ---------- lookups ----------

pub fn all_tracks(s: &Song) -> Vec<&Track> { s.tracks.iter().chain(s.returns.iter()).collect() }
/// `track(o, ref)`: by id, name (exact first, else ignoring case when only one matches), or 1-based number among the tracks.
pub fn find_track<'a>(s: &'a Song, r: &str) -> anyhow::Result<&'a Track> {
    let all = all_tracks(s);
    // By id, then the exact name; with none, a name in any case, which must be one track's (REN-5).
    let loose: Vec<&&Track> = all.iter().filter(|x| x.name.to_lowercase() == r.to_lowercase()).collect();
    if !all.iter().any(|x| x.id == r || x.name == r) && loose.len() > 1 {
        return Err(crate::util::usage(format!("\"{r}\" matches more than one track: {}; use the exact name, the id or the number", loose.iter().map(|x| format!("\"{}\"", x.name)).collect::<Vec<_>>().join(", "))));
    }
    let t = all.iter().find(|x| x.id == r).or_else(|| all.iter().find(|x| x.name == r)).or_else(|| loose.first().copied()).copied()
        .or_else(|| if !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()) { r.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|i| s.tracks.get(i)) } else { None });
    t.ok_or_else(|| anyhow::anyhow!("no track \"{r}\"; tracks: {}", all.iter().enumerate().map(|(i, x)| format!("{} {}", i + 1, x.name)).collect::<Vec<_>>().join(", ")))
}
pub fn find_clip<'a>(s: &'a Song, r: &str) -> anyhow::Result<&'a Clip> {
    s.clips.iter().map(|c| &**c).find(|c| c.id == r).or_else(|| s.clips.iter().map(|c| &**c).find(|c| c.name == r)).ok_or_else(|| anyhow::anyhow!("no clip \"{r}\""))
}
pub fn track_by_id<'a>(s: &'a Song, id: &str) -> Option<&'a Track> { all_tracks(s).into_iter().find(|t| t.id == id).or_else(|| s.main.as_ref().filter(|m| m.id == id)) }

/// Why a clip can't go onto a track: MIDI and audio stay apart; groups, VCAs and returns hold none.
pub fn kind_clash(c: &Clip, t: Option<&Track>) -> String {
    match t {
        Some(t) if t.kind == "audio" && !t.group && !t.vca => {
            if c.notes.is_some() { format!("{} is a MIDI clip: it goes only onto MIDI tracks, and {} is an audio track", c.name, t.name) }
            else { format!("{} is an audio clip: it goes only onto audio tracks, and {} is a MIDI track", c.name, t.name) }
        }
        _ => format!("{} holds no clips", t.map_or("that track", |t| t.name.as_str())),
    }
}

const ROOTS: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
fn scale_label(mode: &str) -> String {
    match mode {
        "major" => "Major", "minor" => "Minor", "dorian" => "Dorian", "phrygian" => "Phrygian", "lydian" => "Lydian", "mixolydian" => "Mixolydian",
        "locrian" => "Locrian", "harmonic" => "Harmonic Minor", "melodic" => "Melodic Minor", "major-pent" => "Major Pentatonic",
        "minor-pent" => "Minor Pentatonic", "blues" => "Blues", m => m,
    }.to_string()
}
pub fn scale_name(s: &Song) -> Option<String> {
    s.scale.as_ref().map(|sc| format!("{} {}", ROOTS.get(sc.root as usize).copied().unwrap_or("undefined"), scale_label(&sc.mode)))
}

// ---------- data() ----------

fn auto_name(t: &Track, target: &str) -> String {
    let Some(rest) = target.strip_prefix("fx:") else { return target.to_string() };
    let Some((slot, param)) = rest.split_once(':') else { return target.to_string() };
    let s = t.fx.iter().find(|f| f.key == slot);
    let pname = s.and_then(|s| s.info.as_ref()).and_then(|i| i.as_array()).and_then(|a| a.iter().find(|p| p["id"].as_str() == Some(param))).and_then(|p| p["name"].as_str()).unwrap_or(param);
    format!("{}/{}", s.map_or("(removed plug-in)", |s| s.name.as_str()), pname)
}

fn clip_j(s: &Song, c: &Clip) -> J {
    let mut o = vec![
        ("id", J::Str(c.id.clone())), ("name", J::Str(c.name.clone())), ("at", J::Str(bar(s, c.span.s))), ("to", J::Str(bar(s, c.end_tick))),
        ("seconds", n(fixed_num(c.span.n / RATE, 3))), ("gainDb", n(c.gain_db)),
    ];
    if let Some(notes) = &c.notes { o.push(("notes", n(notes.len() as f64))); }
    if let Some(offers) = c.offers.as_ref().and_then(|v| v.as_array()).filter(|a| !a.is_empty()) {
        o.push(("sounds", n(offers.len() as f64)));
        let name = offers.iter().find(|x| c.offer_on.as_deref().is_some_and(|on| x["id"].as_str() == Some(on))).or(offers.first()).and_then(|x| x["name"].as_str()).unwrap_or("");
        o.push(("playing", s_(name)));
    }
    let fades = c.fades.as_ref().and_then(|f| f.as_array());
    if let Some(f) = fades {
        let (a, b) = (f.first().and_then(|x| x.as_f64()).unwrap_or(0.0), f.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0));
        if a != 0.0 || b != 0.0 { o.push(("fades", arr(vec![n(fixed_num(a / RATE, 3)), n(fixed_num(b / RATE, 3))]))); }
        if let Some(xf) = c.xf {
            o.push(("crossfade", n(fixed_num(xf / RATE, 3))));
            if xf == 0.0 { o.push(("crossfadeAfter", n(fixed_num(a / RATE, 3)))); }
        }
    }
    if let Some(w) = c.warp.as_ref().filter(|w| w.on) {
        o.push(("warp", obj(vec![("mode", s_(&w.mode)), ("bpm", c.wb.map_or(J::Null, n)), ("transpose", n(w.transpose))])));
    }
    if c.mute { o.push(("muted", J::Bool(true))); }
    if let Some(l) = &c.lane { if !l.is_empty() { o.push(("take", s_(l))); } }
    obj(o)
}
fn s_(x: &str) -> J { J::Str(x.to_string()) }

fn track_j(op: &Open, s: &Song, t: &Track) -> J {
    let mut o: Vec<(&str, J)> = vec![("id", s_(&t.id)), ("name", s_(&t.name)), ("kind", s_(&t.kind))];
    if t.midi { o.push(("midi", J::Bool(true))); }
    if t.group { o.push(("group", J::Bool(true))); if t.closed { o.push(("closed", J::Bool(true))); } }
    if let Some(p) = &t.parent { if let Some(pt) = track_by_id(s, p) { o.push(("in", s_(&pt.name))); } }
    if t.off { o.push(("inactive", J::Bool(true))); }
    if t.vca { o.push(("vca", J::Bool(true))); }
    if let Some(v) = t.vca_of.as_ref().and_then(|v| track_by_id(s, v)) { o.push(("vcaOf", s_(&v.name))); }
    if let Some(g) = t.mix.as_ref().and_then(|g| s.mix_groups.iter().find(|x| &x.id == g)) { o.push(("mixGroup", s_(&g.name))); }
    o.push(("volumeDb", n(t.volume_db))); o.push(("pan", n(t.pan))); o.push(("mute", J::Bool(t.mute)));
    o.push(("out", t.out.as_ref().map_or(J::Null, |x| s_(x))));
    if !t.sends.is_empty() {
        o.push(("sends", J::Obj(t.sends.iter().map(|(r, (db, _))| (s.returns.iter().find(|x| &x.id == r).map_or(r.clone(), |x| x.name.clone()), n(*db))).collect())));
    }
    o.push(("plugins", arr(t.fx.iter().map(|f| {
        // Its preset or patch by name when its settings say, and which settings (a change made in the plug-in's window counts in diff).
        let st = crate::ops_fx::stored_state(op, f);
        let preset = crate::ops_fx::preset_name(st.as_deref());
        let mut p = vec![("key", s_(&f.key)), ("name", s_(&f.name)), ("vendor", s_(&f.vendor)), ("format", s_(&f.format)), ("bypass", J::Bool(f.bypass)),
            ("params", J::Obj(f.params.iter().map(|(k, v)| (k.clone(), n(*v))).collect()))];
        if let Some(pr) = preset { p.insert(6, ("preset", J::Str(pr))); }
        let settings = match (&f.state_hash, &st) { (Some(h), _) => Some(h[..h.len().min(8)].to_string()), (None, Some(st)) => { use sha2::{Digest, Sha256}; Some(hex(&Sha256::digest(st.as_bytes()))[..8].to_string()) } _ => None };
        if let Some(h) = settings { p.push(("settings", s_(&h))); }
        obj(p)
    }).collect())));
    o.push(("clips", arr(s.clips.iter().filter(|c| c.span.t == t.id).map(|c| clip_j(s, c)).collect())));
    let mut auto: Vec<(String, J)> = vec![];
    for l in s.auto_lanes.iter().filter(|l| l.node == t.id && !l.pts.is_empty()) {
        let v = arr(l.pts.iter().map(|p| J::Str(format!("{}={}", bar(s, p.tick), num(round_to(p.v, 3))))).collect());
        let k = auto_name(t, &l.target);
        match auto.iter_mut().find(|(x, _)| *x == k) { Some(e) => e.1 = v, None => auto.push((k, v)) }
    }
    o.push(("automation", J::Obj(auto)));
    obj(o)
}

fn main_j(s: &Song) -> J {
    let mut o = vec![("volumeDb", n(s.main.as_ref().map_or(0.0, |m| m.volume_db)))];
    if let Some(m) = &s.main {
        let mut auto: Vec<(String, J)> = vec![];
        for l in s.auto_lanes.iter().filter(|l| l.node == m.id && !l.pts.is_empty()) {
            let v = arr(l.pts.iter().map(|p| J::Str(format!("{}={}", bar(s, p.tick), num(round_to(p.v, 3))))).collect());
            let k = auto_name(m, &l.target);
            match auto.iter_mut().find(|(x, _)| *x == k) { Some(e) => e.1 = v, None => auto.push((k, v)) }
        }
        if !auto.is_empty() { o.push(("automation", J::Obj(auto))); }
    }
    obj(o)
}

/// `data(o)`: the project as `info --json` and `json` give it.
pub fn data(o: &Open, s: &Song) -> J {
    let mut v: Vec<(&str, J)> = vec![
        ("project", s_(&o.project)), ("name", s_(&o.name)), ("file", s_(&o.file.to_string_lossy())), ("bpm", n(s.bpm)),
        ("sig", arr(vec![n(s.sig.0 as f64), n(s.sig.1 as f64)])), ("scale", scale_name(s).map_or(J::Null, J::Str)),
        ("end", s_(&bar(s, song_end(s)))),
        ("sections", arr(s.markers.iter().map(|k| obj(vec![("at", s_(&bar(s, k.tick))), ("name", s_(&k.name))])).collect())),
        ("tracks", arr(s.tracks.iter().map(|t| track_j(o, s, t)).collect())),
        ("returns", arr(s.returns.iter().map(|t| track_j(o, s, t)).collect())),
        ("main", main_j(s)),
        ("files", arr(s.files.iter().filter(|f| !f.deleted).map(|f| obj(vec![("hash", s_(&f.hash)), ("name", s_(&f.name)), ("seconds", n(fixed_num(f.frames / RATE, 3)))])).collect())),
    ];
    // Only when there is something: mix groups, the scenes, the Notes tab, the score plan.
    if !s.mix_groups.is_empty() { v.push(("mixGroups", arr(s.mix_groups.iter().map(|g| obj(vec![("name", s_(&g.name)), ("on", J::Bool(g.on))])).collect()))); }
    if !s.session.scenes.is_empty() { v.push(("scenes", arr(s.session.scenes.iter().map(|x| s_(&x.name)).collect()))); }
    if !s.notes.trim().is_empty() { v.push(("notes", s_(&s.notes))); }
    if let Some(p) = s.score_plan.as_ref().filter(|p| !p.is_null()) { v.push(("scorePlan", J::from_value(p))); }
    obj(v)
}

/// `data` for comparing two looks: also what a clip's notes are (so a move that keeps the count shows) and the comments.
pub fn looking(o: &Open, s: &Song) -> J {
    let mut d = data(o, s);
    let by_id: std::collections::HashMap<&str, &_> = s.clips.iter().map(|c| (c.id.as_str(), c)).collect();
    if let J::Obj(m) = &mut d {
        for (k, v) in m.iter_mut() {
            if k != "tracks" && k != "returns" { continue; }
            let J::Arr(list) = v else { continue };
            for tj in list.iter_mut() {
                let J::Obj(tm) = tj else { continue };
                for (tk, tv) in tm.iter_mut() {
                    if tk != "clips" { continue }
                    let J::Arr(cl) = tv else { continue };
                    for cj in cl.iter_mut() {
                        let J::Obj(cm) = cj else { continue };
                        let id = cm.iter().find(|(x, _)| x == "id").and_then(|(_, x)| if let J::Str(i) = x { Some(i.clone()) } else { None }).unwrap_or_default();
                        let Some(c) = by_id.get(id.as_str()) else { continue };
                        let Some(notes) = &c.notes else { continue };
                        cm.push(("noteSig".into(), arr(notes.iter().map(|x| s_(&format!("{}:{}:{}:{}:{}", x.id, x.p, num(x.t), num(x.d), x.v))).collect())));
                    }
                }
            }
        }
        // The tempo and meter maps, so a time edit that only moves them still shows as a change.
        if let Some(tm) = s.tempo.as_ref() {
            m.push(("tempoMap".into(), arr(tm.points.iter().map(|p| s_(&format!("{} {} BPM{} (tick {})", bar(s, p.tick), num(p.bpm), if p.ramp { " ramp" } else { "" }, num(p.tick)))).collect())));
            m.push(("meterMap".into(), arr(tm.sigs.iter().map(|x| s_(&format!("{} {}/{}", bar(s, tm.tick_of_bar(x.bar)), x.n, x.d))).collect())));
        }
        let cl = crate::comments::list_comments(s, o.ed.comments.as_ref(), true, None);
        if let J::Arr(a) = &cl {
            if !a.is_empty() {
                m.push(("comments".into(), arr(a.iter().map(|c| obj(vec![
                    ("id", c.get("id").cloned().unwrap_or(J::Null)),
                    ("where", c.get("where").and_then(|w| w.get("text")).cloned().unwrap_or(J::Null)),
                    ("body", c.get("body").cloned().unwrap_or(J::Null)),
                    ("replies", arr(match c.get("replies") { Some(J::Arr(r)) => r.iter().map(|x| x.get("id").cloned().unwrap_or(J::Null)).collect(), _ => vec![] })),
                    ("resolved", c.get("resolved").cloned().unwrap_or(J::Null)),
                    ("replyWords", arr(match c.get("replies") { Some(J::Arr(r)) => r.iter().map(|x| obj(vec![("id", x.get("id").cloned().unwrap_or(J::Null)), ("body", x.get("body").cloned().unwrap_or(J::Null))])).collect(), _ => vec![] })),
                ])).collect())));
            }
        }
    }
    d
}

/// The `info` text.
pub fn info(o: &Open, s: &Song) -> String {
    let sc = scale_name(s);
    let mut lines = vec![format!("{}  {} BPM {}/{}{}  ends {}  {}", o.name, num(s.bpm), s.sig.0, s.sig.1, sc.map_or(String::new(), |x| format!("  {x}")), bar(s, song_end(s)), o.file.display())];
    if !s.markers.is_empty() { lines.push(format!("sections: {}", s.markers.iter().map(|k| format!("{} {}", bar(s, k.tick), k.name)).collect::<Vec<_>>().join(" · "))); }
    for (i, t) in s.tracks.iter().enumerate() {
        let up = t.parent.as_ref().and_then(|p| track_by_id(s, p));
        let wh = format!("{}{}{}{}{}{}", if t.vca { "  VCA".to_string() } else { String::new() }, t.vca_of.as_ref().and_then(|v| track_by_id(s, v)).map_or(String::new(), |v| format!("  in VCA {}", v.name)), t.mix.as_ref().and_then(|g| s.mix_groups.iter().find(|x| &x.id == g)).map_or(String::new(), |g| format!("  mix group {}", g.name)), if t.group { format!("  group{}", if t.closed { " (folded)" } else { "" }) } else { String::new() }, up.map_or(String::new(), |u| format!("  in {}", u.name)), if t.off { "  inactive" } else { "" });
        let plugins = if t.fx.is_empty() { String::new() } else { format!("  [{}]", t.fx.iter().map(|f| f.name.clone()).collect::<Vec<_>>().join(", ")) };
        lines.push(format!("{} {}{}{}{}  {} dB  pan {}{}{}", i + 1, t.name, if t.midi { "  MIDI" } else { "" }, wh, t.role.as_ref().map_or(String::new(), |r| format!(" {r}")), to_fixed(t.volume_db, 1), num(t.pan), if t.mute { "  muted" } else { "" }, plugins));
        for c in s.clips.iter().filter(|c| c.span.t == t.id) {
            let body = match &c.notes { Some(nn) => format!("{} notes", nn.len()), None => format!("{}s", num(fixed_num(c.span.n / RATE, 3))) };
            lines.push(format!("    {}-{}  {}  {}{}{}  #{}", bar(s, c.span.s), bar(s, c.end_tick), c.name, body, if c.gain_db != 0.0 { format!("  {} dB", num(c.gain_db)) } else { String::new() }, if c.mute { "  muted" } else { "" }, c.id));
        }
    }
    for r in &s.returns { lines.push(format!("return {}  {} dB", r.name, to_fixed(r.volume_db, 1))); }
    lines.join("\n")
}

// ---------- changes ----------

#[derive(Debug, Clone)]
pub enum Change {
    Added(String),
    Removed(String),
    /// `from` / `to`: None is JavaScript's undefined.
    Changed { what: String, from: Option<J>, to: Option<J> },
    /// A change said in words (notes moved).
    Said(String),
}
pub fn change_line(c: &Change) -> String {
    let js = |x: &Option<J>| x.as_ref().map_or("undefined".to_string(), |j| j.compact());
    match c {
        Change::Changed { what, from, to } => format!("~ {what}: {} → {}", js(from), js(to)),
        Change::Said(w) => format!("~ {w}"),
        Change::Added(w) => format!("+ {w}"),
        Change::Removed(w) => format!("- {w}"),
    }
}

fn arr_of<'a>(j: &'a J, k: &str) -> &'a [J] { match j.get(k) { Some(J::Arr(a)) => a, _ => &[] } }
fn text<'a>(j: &'a J, k: &str) -> &'a str { match j.get(k) { Some(J::Str(x)) => x, _ => "" } }
fn jstr(j: Option<&J>) -> String { match j { Some(J::Str(x)) => x.clone(), Some(J::Num(x)) => num(*x), Some(J::Bool(b)) => b.to_string(), Some(J::Null) => "null".into(), None => "undefined".into(), Some(x) => x.compact() } }
/// A list as JavaScript's `new Map(list.map(x => [key(x), x]))` keeps it: first position, last value.
fn by_key<'a>(list: &'a [J], key: impl Fn(&J) -> String) -> Vec<(String, &'a J)> {
    let mut out: Vec<(String, &J)> = vec![];
    for x in list { let k = key(x); match out.iter_mut().find(|(a, _)| *a == k) { Some(e) => e.1 = x, None => out.push((k, x)) } }
    out
}
fn get<'a, 'b>(m: &'b [(String, &'a J)], k: &str) -> Option<&'a J> { m.iter().find(|(a, _)| a == k).map(|(_, v)| *v) }

/// What differs between two looks at a project (`data`), as short facts.
pub fn changes(a: &J, b: &J) -> Vec<Change> {
    let mut out: Vec<Change> = vec![];
    let field = |out: &mut Vec<Change>, what: String, x: Option<&J>, y: Option<&J>| {
        if x.map(|j| j.compact()) != y.map(|j| j.compact()) { out.push(Change::Changed { what, from: x.cloned(), to: y.cloned() }); }
    };
    field(&mut out, "name".into(), a.get("name"), b.get("name"));
    field(&mut out, "bpm".into(), a.get("bpm"), b.get("bpm"));
    field(&mut out, "signature".into(), a.get("sig"), b.get("sig"));
    field(&mut out, "tempo changes".into(), a.get("tempoMap"), b.get("tempoMap"));
    field(&mut out, "meter changes".into(), a.get("meterMap"), b.get("meterMap"));
    field(&mut out, "scale".into(), a.get("scale"), b.get("scale"));
    field(&mut out, "Main volumeDb".into(), a.get("main").and_then(|m| m.get("volumeDb")), b.get("main").and_then(|m| m.get("volumeDb")));
    field(&mut out, "Main automation".into(), a.get("main").and_then(|m| m.get("automation")), b.get("main").and_then(|m| m.get("automation")));
    field(&mut out, "notes".into(), a.get("notes"), b.get("notes"));
    field(&mut out, "score plan".into(), a.get("scorePlan"), b.get("scorePlan"));
    let (ga, gb) = (by_key(arr_of(a, "mixGroups"), |x| text(x, "name").to_string()), by_key(arr_of(b, "mixGroups"), |x| text(x, "name").to_string()));
    for (k, _) in &ga { if get(&gb, k).is_none() { out.push(Change::Removed(format!("mix group {k}"))); } }
    for (k, x) in &gb { match get(&ga, k) { None => out.push(Change::Added(format!("mix group {k}"))), Some(old) => field(&mut out, format!("mix group {k}: on"), old.get("on"), x.get("on")) } }
    let (xa, xb): (Vec<&str>, Vec<&str>) = (arr_of(a, "scenes").iter().map(|x| if let J::Str(s) = x { s.as_str() } else { "" }).collect(), arr_of(b, "scenes").iter().map(|x| if let J::Str(s) = x { s.as_str() } else { "" }).collect());
    for k in &xa { if !xb.contains(k) { out.push(Change::Removed(format!("scene {k}"))); } }
    for k in &xb { if !xa.contains(k) { out.push(Change::Added(format!("scene {k}"))); } }
    let (ca_, cb_) = (by_key(arr_of(a, "comments"), |x| text(x, "id").to_string()), by_key(arr_of(b, "comments"), |x| text(x, "id").to_string()));
    // A deleted comment or reply drops out of the list (comments --all reads only the live ones).
    for (k, c) in &ca_ {
        let words: String = text(c, "body").chars().take(60).collect();
        match get(&cb_, k) {
            None => out.push(Change::Removed(format!("comment {k}: \"{words}\""))),
            Some(now) => for r in arr_of(c, "replyWords") {
                let rid = text(r, "id");
                if !arr_of(now, "replyWords").iter().any(|x| text(x, "id") == rid) { out.push(Change::Removed(format!("reply {rid} to {k}: \"{}\"", text(r, "body").chars().take(60).collect::<String>()))); }
            }
        }
    }
    for (k, c) in &cb_ {
        let body: String = text(c, "body").chars().take(60).collect();
        match get(&ca_, k) {
            None => out.push(Change::Added(format!("comment on {}: \"{body}\" #{k}", text(c, "where")))),
            Some(old) => {
                let had: Vec<&str> = arr_of(old, "replies").iter().map(|x| if let J::Str(s) = x { s.as_str() } else { "" }).collect();
                for r in arr_of(c, "replies") { if let J::Str(r) = r { if !had.contains(&r.as_str()) { out.push(Change::Added(format!("reply to {k} #{r}"))); } } }
                if text(old, "body") != text(c, "body") { out.push(Change::Said(format!("edit comment {k}: \"{body}\""))); }
                for r in arr_of(c, "replyWords") {
                    let rid = text(r, "id");
                    if let Some(was) = arr_of(old, "replyWords").iter().find(|x| text(x, "id") == rid) {
                        if text(was, "body") != text(r, "body") { out.push(Change::Said(format!("edit reply {rid} to {k}: \"{}\"", text(r, "body").chars().take(60).collect::<String>()))); }
                    }
                }
                let (was, now) = (old.get("resolved").is_some_and(|r| matches!(r, J::Bool(true))), c.get("resolved").is_some_and(|r| matches!(r, J::Bool(true))));
                if was && !now { out.push(Change::Said(format!("reopen comment {k}"))); }
                if !was && now { out.push(Change::Said(format!("resolve comment {k}"))); }
            }
        }
    }
    let (sa, sb) = (by_key(arr_of(a, "sections"), |x| text(x, "at").to_string()), by_key(arr_of(b, "sections"), |x| text(x, "at").to_string()));
    for (k, x) in &sa { if get(&sb, k).is_none() { out.push(Change::Removed(format!("section {} at {k}", text(x, "name")))); } }
    for (k, x) in &sb {
        match get(&sa, k) { None => out.push(Change::Added(format!("section {} at {k}", text(x, "name")))), Some(old) => field(&mut out, format!("section at {k}"), old.get("name"), x.get("name")) }
    }
    let ta_list: Vec<J> = arr_of(a, "tracks").iter().chain(arr_of(a, "returns")).cloned().collect();
    let tb_list: Vec<J> = arr_of(b, "tracks").iter().chain(arr_of(b, "returns")).cloned().collect();
    let (ta, tb) = (by_key(&ta_list, |t| text(t, "id").to_string()), by_key(&tb_list, |t| text(t, "id").to_string()));
    for (id, t) in &ta { if get(&tb, id).is_none() { out.push(Change::Removed(format!("track {}", text(t, "name")))); } }
    for (id, t) in &tb {
        let tname = text(t, "name");
        let Some(old) = get(&ta, id) else {
            let nc = arr_of(t, "clips").len();
            out.push(Change::Added(format!("track {tname}{}", if nc > 0 { format!(" with {nc} clip(s)") } else { String::new() })));
            continue;
        };
        for k in ["name", "volumeDb", "pan", "mute", "out", "inactive", "vca", "vcaOf", "mixGroup", "sends"] { field(&mut out, format!("{tname}: {k}"), old.get(k), t.get(k)); }
        let (pa, pb) = (by_key(arr_of(old, "plugins"), |p| text(p, "key").to_string()), by_key(arr_of(t, "plugins"), |p| text(p, "key").to_string()));
        for (k, p) in &pa { if get(&pb, k).is_none() { out.push(Change::Removed(format!("{tname}: plug-in {}", text(p, "name")))); } }
        for (k, p) in &pb {
            let pname = text(p, "name");
            let Some(q) = get(&pa, k) else { out.push(Change::Added(format!("{tname}: plug-in {pname}"))); continue; };
            field(&mut out, format!("{tname}: {pname} bypass"), q.get("bypass"), p.get("bypass"));
            let before = out.len();
            let (qp, pp) = (q.get("params"), p.get("params"));
            let mut keys: Vec<String> = vec![];
            for src in [qp, pp] { if let Some(J::Obj(m)) = src { for (kk, _) in m { if !keys.contains(kk) { keys.push(kk.clone()); } } } }
            for key in keys { field(&mut out, format!("{tname}: {pname} {key}"), qp.and_then(|x| x.get(&key)), pp.and_then(|x| x.get(&key))); }
            let (qpre, ppre) = (q.get("preset"), p.get("preset"));
            if qpre.map(|j| j.compact()) != ppre.map(|j| j.compact()) && ppre.is_some_and(|j| !matches!(j, J::Str(x) if x.is_empty())) {
                out.push(Change::Changed { what: format!("{tname}: {pname} preset"), from: Some(qpre.cloned().unwrap_or(J::Null)), to: ppre.cloned() });
            } else if q.get("settings").map(|j| j.compact()) != p.get("settings").map(|j| j.compact()) && out.len() == before {
                out.push(Change::Changed { what: format!("{tname}: {pname} settings (changed in its window)"), from: Some(q.get("settings").cloned().unwrap_or(J::Null)), to: Some(p.get("settings").cloned().unwrap_or(J::Null)) });
            }
        }
        let keys_of = |x: &J| arr_of(x, "plugins").iter().map(|p| text(p, "key").to_string()).collect::<Vec<_>>();
        if keys_of(old) != keys_of(t) && pa.len() == pb.len() {
            let names = |x: &J| arr(arr_of(x, "plugins").iter().map(|p| s_(text(p, "name"))).collect());
            out.push(Change::Changed { what: format!("{tname}: plug-in order"), from: Some(names(old)), to: Some(names(t)) });
        }
        field(&mut out, format!("{tname}: automation"), old.get("automation"), t.get("automation"));
        let (ca, cb) = (by_key(arr_of(old, "clips"), |c| text(c, "id").to_string()), by_key(arr_of(t, "clips"), |c| text(c, "id").to_string()));
        for (cid, c) in &ca {
            if get(&cb, cid).is_none() && !tb.iter().any(|(_, x)| arr_of(x, "clips").iter().any(|y| text(y, "id") == cid)) {
                out.push(Change::Removed(format!("{tname}: clip {} at {} #{cid}", text(c, "name"), text(c, "at"))));
            }
        }
        for (cid, c) in &cb {
            let here = get(&ca, cid).map(|x| (x, None::<String>));
            let found = here.or_else(|| ta.iter().find_map(|(_, x)| arr_of(x, "clips").iter().find(|y| text(y, "id") == cid).map(|y| (y, Some(text(x, "name").to_string())))));
            let cname = text(c, "name");
            let Some((oldc, from_track)) = found else { out.push(Change::Added(format!("{tname}: clip {cname} at {} #{cid}", text(c, "at")))); continue; };
            if let Some(ft) = from_track { if ft != tname { out.push(Change::Changed { what: format!("clip {cname} #{cid} track"), from: Some(s_(&ft)), to: Some(s_(tname)) }); } }
            let sigs = |x: &J| -> Vec<(String, String)> { arr_of(x, "noteSig").iter().filter_map(|v| if let J::Str(s) = v { s.split_once(':').map(|(i, r)| (i.to_string(), r.to_string())) } else { None }).collect() };
            let (so, sn) = (sigs(oldc), sigs(c));
            let moved = sn.iter().filter(|(i, r)| so.iter().any(|(j, q)| j == i && q != r)).count();
            if moved > 0 { out.push(Change::Said(format!("{tname}: clip {cname} #{cid} notes moved: {moved}"))); }
            for k in ["name", "at", "to", "gainDb", "fades", "warp", "muted", "notes"] { field(&mut out, format!("{tname}: clip {cname} #{cid} {k}"), oldc.get(k), c.get(k)); }
        }
    }
    let (fa, fb) = (by_key(arr_of(a, "files"), |f| text(f, "hash").to_string()), by_key(arr_of(b, "files"), |f| text(f, "hash").to_string()));
    for (h, f) in &fb { if get(&fa, h).is_none() { out.push(Change::Added(format!("file {} ({} s)", text(f, "name"), jstr(f.get("seconds"))))); } }
    for (h, f) in &fa { if get(&fb, h).is_none() { out.push(Change::Removed(format!("file {}", text(f, "name")))); } }
    out
}
