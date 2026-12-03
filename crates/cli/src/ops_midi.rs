//! MIDI commands of `togeda.ts` (model work only): cc, scale, role, alias, transform, bars, grid, copy-bars, harmony,
//! midi-import, midi-export. Same words as the Node CLI; the note tools are midi.rs (midiTools.ts).
use crate::project::song;
use togeda_project::util::plural_s as plural;
use crate::args::Args;
use crate::json::*;
use crate::midi::*;
use crate::ops_core::{Op, Out};
use crate::ops_mix::{js_str, note_extras, notes_arg, pitch_of};
use crate::project::Open;
use crate::util::*;
use crate::view::{find_clip, find_track};
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use togeda_project::edit::notes2::NoteEdit;
use togeda_project::tempo::PPQ;
use togeda_project::types::{Clip, Note, Song};

fn t(x: impl Into<String>) -> Result<Out> { Ok(Out::Text(x.into())) }
/// togeda.ts `num(a.flags[k], what)`: a flag with no value is JavaScript's `true`, which is 1.
pub fn fnum(a: &Args, k: &str, what: &str) -> Result<Option<f64>> {
    match a.flags.get(k) { None => Ok(None), Some(None) => Ok(Some(1.0)), Some(Some(v)) => num_of(v, what).map(Some) }
}
/// `a.pos[i].replace(...)` on a missing word: JavaScript's TypeError.
fn pos_or_type_error<'a>(a: &'a Args, i: usize) -> Result<&'a str> { a.pos.get(i).map(String::as_str).ok_or_else(|| anyhow!("Cannot read properties of undefined (reading 'replace')")) }
fn clip_ref(s: &Song, r: &str) -> Result<Clip> { Ok(find_clip(s, r.strip_prefix('#').unwrap_or(r))?.clone()) }
fn locked_note(n: usize) { if n > 0 { eprintln!("{n} locked note{} left as {} (locked for agents)", plural(n), if n == 1 { "it is" } else { "they are" }); } }
fn on_midi_track(s: &Song, c: &Clip) -> Result<()> {
    let tr = find_track(s, &c.span.t).ok();
    if !tr.is_some_and(|t| t.midi) { bail!("{} is on {}, an audio track: notes are edited only on MIDI tracks (togeda move #{} --track <MIDI track>)", c.name, tr.map_or("a track", |t| t.name.as_str()), c.id); }
    Ok(())
}

pub const OPS4: &[Op] = &[
    Op { name: "cc", usage: "cc <project> <#clip> [<lane> --points json | <lane> --clear]", write: true,
        help: "a MIDI clip's controller lanes (pitch bend, mod wheel, sustain, CC 0-119, pressure): read (no lane), or a lane's points [[beat, value], …] (pitch bend −1..1, the rest 0..127), straight lines between; the track's instrument plays them", run: cc },
    Op { name: "scale", usage: "scale <project> <\"A minor\" | none>", write: true, help: "the project's key and scale: the piano roll shows it; transform … transpose --in-scale moves notes along it", run: scale },
    Op { name: "transform", usage: "transform <project> <#clip | track> <quantize|velocity|spread|feel|fit|humanize|reverse|invert|stretch|length|transpose|thin|hold|strokes> [--take <drummer take or saved part> --amount 0-1 --as kick|snare|hat|all] [--semitones n | --in-scale --steps n] [thin: --grid 1/8 --bars a-b] [hold: --gap beats] [strokes: --grid 1/16 --push 100 --pull 62 --lean 0,6,2,9 (ms) --breathe 4 --rest 2 --ghost 0.8 --fill] [--of velocity|chance --width % --shift n --scatter n] [--ids a,b] [--grid 1/16] [--strength 0-1] [--swing 0-1] [--groove <name> --feel 0-1] [--ends] [--amount beats] [--factor n] [--length beats] [--from v] [--to v]",
        write: true, help: "a note tool on a MIDI clip's notes (all, or --ids), as the piano roll's; feel: a real drummer's (or a saved part's) timing and accents per 16th on what you wrote, re-centred on the grid (--take, --amount, --as for a one-sound track)", run: transform_op },
    Op { name: "bars", usage: "bars <project> <track> <5-8> [--clear] [--add json | --replace json | --file notes.json]", write: true,
        help: "a MIDI track's notes in some bars: read (no flags), add, clear or replace (at: beats from the first bar); notes past a clip's end lengthen it to the next bar line (refused if another clip is in the way)", run: bars },
    Op { name: "grid", usage: "grid <project> <5-8> [--tracks Bass,Keys] [--step 1/16]", write: false, help: "MIDI tracks' notes in some bars as a step grid (X loud, x, o soft, - holds), to read like a drum machine", run: grid },
    Op { name: "role", usage: "role <project> <track> <drums|bass|chords|lead|pad|none>", write: true, help: "what a track's part does: drum names, the harmony check and agents read it", run: role },
    Op { name: "alias", usage: "alias <project> <#clip> <#clip>… | alias <project> <#clip> --unlink", write: true,
        help: "links MIDI clips as aliases (Bitwig's): they take the first one's notes, and a note edit to one is an edit to all", run: alias },
    Op { name: "copy-bars", usage: "copy-bars <project> <track> <1-4> --to <bar> [--track-to <track>] [--tool quantize|velocity|humanize|… with its flags; velocity's end is --velocity-to]", write: true,
        help: "copies a MIDI track's bars to start at another bar (onto another track with --track-to), optionally through a note tool", run: copy_bars },
    Op { name: "harmony", usage: "harmony <project> [<5-8>]", write: false,
        help: "the MIDI tracks bar by bar: chord, notes outside the scale, clashes between tracks, notes per track, and how the notes sound together (roughness: a minor second at middle C is 1; periodicity: a major triad 2, minor 3.3; close low voicings, the usual start of mud); a bass above C3", run: harmony_op },
    Op { name: "midi-import", usage: "midi-import <project> <file.mid> [--at <bar>] [--track <track>]", write: true, help: "a .mid as MIDI tracks (a track per part, or all onto --track)", run: midi_import },
    Op { name: "midi-export", usage: "midi-export <project> <out.mid> [#clip…]", write: false, help: "MIDI clips (or all of them) as a .mid, a part per track", run: midi_export },
];

// ---------- cc ----------

const CC_NAMED: &[(&str, &str)] = &[("pb", "Pitch Bend"), ("1", "Mod Wheel"), ("11", "Expression"), ("64", "Sustain"), ("7", "Volume"), ("10", "Pan"), ("74", "Brightness"), ("2", "Breath"), ("at", "Pressure")];
fn cc_name(id: &str) -> String { CC_NAMED.iter().find(|x| x.0 == id).map_or_else(|| format!("CC {id}"), |x| x.1.to_string()) }
fn is_cc_lane(id: &str) -> bool { id == "pb" || id == "at" || (!id.is_empty() && id.len() <= 3 && id.bytes().all(|b| b.is_ascii_digit()) && id.parse::<u32>().is_ok_and(|n| n <= 119)) }
/// midiOps.ts ccLaneOf.
fn cc_lane_of(v: &str) -> Result<String> {
    let lower = v.trim().to_lowercase();
    let mut w = String::new();
    let mut sp = false;
    for c in lower.chars() { if c.is_whitespace() || c == '_' || c == '-' { if !sp { w.push(' '); } sp = true; } else { w.push(c); sp = false; } }
    if let Some(x) = CC_NAMED.iter().find(|x| x.0 == w || x.1.to_lowercase() == w) { return Ok(x.0.to_string()); }
    let alias = match w.as_str() { "bend" | "pitch bend" | "pitchbend" => Some("pb"), "mod" | "modwheel" => Some("1"), "expr" => Some("11"), "sus" | "pedal" => Some("64"), "vol" => Some("7"), "brightness" | "cutoff" => Some("74"), "aftertouch" | "pressure" => Some("at"), _ => None };
    if let Some(a) = alias { return Ok(a.into()); }
    let n = w.strip_prefix("cc ").or_else(|| w.strip_prefix("cc")).unwrap_or(&w);
    if is_cc_lane(n) { return Ok(if n == "pb" || n == "at" { n.to_string() } else { n.parse::<u32>().unwrap().to_string() }); }
    Err(crate::util::usage(format!("lane {v}: pitch bend, pressure, a CC number 0-119, or one of {}", CC_NAMED.iter().map(|x| x.1).collect::<Vec<_>>().join(", "))))
}
/// The lanes in the order JavaScript gives an object's keys: whole numbers first (ascending), then the rest.
fn js_key_order<'a, T>(m: &'a std::collections::BTreeMap<String, T>) -> Vec<(&'a String, &'a T)> {
    let mut nums: Vec<(&String, &T)> = m.iter().filter(|(k, _)| !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()) && (k.len() == 1 || !k.starts_with('0'))).collect();
    nums.sort_by_key(|(k, _)| k.parse::<u64>().unwrap_or(0));
    let rest = m.iter().filter(|(k, _)| !(!k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()) && (k.len() == 1 || !k.starts_with('0'))));
    nums.into_iter().chain(rest).collect()
}

fn cc(o: &mut Open, a: &Args) -> Result<Out> {
    let r = pos_or_type_error(a, 0)?;
    let sg = song(o);
    let c = clip_ref(&sg, r)?;
    let one = if a.pos.get(1).is_some_and(|x| !x.is_empty()) && !a.has("clear") && !a.has("points") { Some(cc_name(&cc_lane_of(&a.pos[1..].join(" "))?)) } else { None };
    if a.pos.get(1).is_none_or(|x| x.is_empty()) || one.is_some() {
        o.read_only = true;
        if c.notes.is_none() { bail!("clip {} isn't a MIDI clip", c.id); }
        let off = c.span.o / fpt(&sg);
        let out: Vec<(String, J)> = c.cc.as_ref().map(|m| js_key_order(m).into_iter().map(|(id, pts)| (cc_name(id), arr(pts.iter().map(|(t, v)| arr(vec![n(round3((t - off) / PPQ)), n(if id == "pb" { round3(v * 2.0 - 1.0) } else { js_round(v * 127.0) })])).collect()))).collect()).unwrap_or_default();
        let out = match &one { Some(w) => out.into_iter().filter(|(k, _)| k == w).collect(), None => out };
        return Ok(Out::Json(J::Obj(out)));
    }
    let lane = a.pos[1..].join(" ");
    drop(sg);
    if a.has("clear") { set_cc(o, &c.id, &lane, None)?; return t(format!("{}: {lane} cleared", c.name)); }
    let Some(raw) = a.str("points") else { return Err(crate::util::usage("cc: --points [[beat, value], …] or --clear")) };
    let pts: Value = serde_json::from_str(&raw).map_err(|e| anyhow!("{e}"))?;
    let ok = pts.as_array().is_some_and(|l| l.iter().all(|p| p.as_array().is_some_and(|x| x.len() == 2)));
    if !ok { return Err(crate::util::usage("--points: [[beat, value], …]")); }
    let list: Vec<(Value, Value)> = pts.as_array().unwrap().iter().map(|p| (p[0].clone(), p[1].clone())).collect();
    let k = set_cc(o, &c.id, &lane, Some(&list))?;
    t(format!("{}: {lane}, {k} points", c.name))
}
/// midiOps.ts setCc.
fn set_cc(o: &mut Open, clip: &str, lane: &str, pts: Option<&[(Value, Value)]>) -> Result<usize> {
    let sg = song(o);
    let c = clip_ref(&sg, clip)?;
    if c.notes.is_none() { bail!("clip {clip} isn't a MIDI clip"); }
    on_midi_track(&sg, &c)?;
    if c.nl { bail!("{} is locked for agents: its lanes stay as they are", c.name); }
    let id = cc_lane_of(lane)?;
    let off = c.span.o / fpt(&sg);
    let pts: Option<Vec<(f64, f64)>> = match pts {
        Some(p) if !p.is_empty() => Some(p.iter().map(|(b, v)| {
            let (bn, vn) = (b.as_f64(), v.as_f64());
            let (Some(bn), Some(vn)) = (bn, vn) else { bail!("point [{}, {}]: two numbers, a beat and a value", js_str(b), js_str(v)) };
            Ok(((off + bn * PPQ).max(0.0), if id == "pb" { ((vn + 1.0) / 2.0).clamp(0.0, 1.0) } else { (vn / 127.0).clamp(0.0, 1.0) }))
        }).collect::<Result<_>>()?),
        _ => None,
    };
    drop(sg);
    o.ed.set_clip_cc(clip, &id, pts.as_deref(), false);
    let sg = song(o);
    Ok(sg.clips.iter().find(|x| x.id == clip).and_then(|x| x.cc.as_ref()).and_then(|m| m.get(&id)).map_or(0, |v| v.len()))
}

// ---------- scale, role, alias ----------

fn scale(o: &mut Open, a: &Args) -> Result<Out> {
    let w = a.pos.join(" ");
    if a.pos.is_empty() { o.read_only = true; return t(crate::view::scale_name(&song(o)).unwrap_or_else(|| "no scale".into())); }
    if matches!(w.trim().to_lowercase().as_str(), "none" | "off" | "chromatic") { o.ed.set_scale(None); return t("no scale"); }
    let Some(s) = parse_scale(&w) else { return Err(crate::util::usage(format!("\"{w}\" isn't a scale: a root and a name, like \"A minor\" ({})", SCALES.iter().map(|x| x.1).collect::<Vec<_>>().join(", ")))) };
    o.ed.set_scale(Some((s.root, &s.mode)));
    t(scale_name(&s))
}

pub(crate) const ROLES: [&str; 5] = ["drums", "bass", "chords", "lead", "pad"];
fn role(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = song(o);
    let tr = find_track(&sg, a.pos.first().map_or("", |x| x))?.clone();
    drop(sg);
    let r = a.pos.get(1).map(String::as_str);
    if r.is_none() { o.read_only = true; return t(format!("{}: {}", tr.name, tr.role.as_deref().unwrap_or("none"))); }
    if r != Some("none") && !r.is_some_and(|r| ROLES.contains(&r)) { return Err(crate::util::usage(format!("role: {} or none", ROLES.join(", ")))); }
    o.ed.set_track_role(&tr.id, if r == Some("none") { None } else { r });
    t(format!("{}: {}", tr.name, r.unwrap()))
}

fn alias(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = song(o);
    let ids: Vec<String> = a.pos.iter().map(|r| clip_ref(&sg, r).map(|c| c.id)).collect::<Result<_>>()?;
    if !a.has("unlink") { if let Some(c) = ids.iter().find_map(|i| sg.clips.iter().find(|c| &c.id == i).filter(|c| c.notes.is_none())) { bail!("{} is an audio clip: aliases link MIDI clips", c.id); } }
    drop(sg);
    if a.has("unlink") { o.ed.unlink_aliases(&ids); return t(format!("unlinked {}", ids.len())); }
    if ids.len() < 2 { return Err(crate::util::usage("alias: give two clips or more (or --unlink)")); }
    o.ed.link_aliases(&ids);
    t(format!("linked {}: {}", ids.len(), ids.join(", ")))
}

// ---------- transform ----------

fn origin_of(s: &Song, c: &Clip) -> f64 { let m = map(s); source_tick(s, c, m.tick_of_bar((m.bar_at(c.span.s) + 1e-9).floor())) }

/// The tool's settings from the flags, in togeda.ts' order (so the first bad flag is the one named).
fn settings(o: &Open, a: &Args) -> Result<Set> {
    let mut s = Set::default();
    if let Some(g) = a.str("grid") { s.grid = Some(grid_of(&g)?); }
    let unit = |k: &str| -> Result<Option<f64>> { fnum(a, k, k)?.map(|v| crate::util::within(v, 0.0, 1.0, k, "")).transpose() };
    s.strength = unit("strength")?;
    s.swing = unit("swing")?;
    s.ends = a.has("ends");
    s.amount = fnum(a, "amount", "amount")?.map(|x| js_round(x * 960.0));
    s.factor = fnum(a, "factor", "factor")?.map(|v| crate::util::within(v, 1.0 / 64.0, 64.0, "factor", "")).transpose()?;
    s.length = fnum(a, "length", "length")?.map(|x| js_round(x * 960.0));
    if let Some(gn) = a.str("groove") {
        let sg = song(o);
        let gs: Vec<Groove> = sg.grooves.iter().filter_map(Groove::read).collect();
        match gs.iter().find(|g| g.name == gn) {
            Some(g) => s.groove = Some(g.clone()),
            None => { let names = gs.iter().map(|g| g.name.clone()).collect::<Vec<_>>().join(", "); bail!("no groove \"{gn}\": {}", if names.is_empty() { "none yet (togeda music <file> --groove-to <project>)".to_string() } else { names }) }
        }
    }
    s.feel = unit("feel")?;
    s.from = fnum(a, "from", "from")?;
    s.to = fnum(a, "to", "to")?;
    if a.has("of") { s.of_chance = Some(a.str("of").as_deref() == Some("chance")); }
    s.width = fnum(a, "width", "width")?;
    s.shift = fnum(a, "shift", "shift")?;
    s.scatter = fnum(a, "scatter", "scatter")?;
    Ok(s)
}

fn transform_op(o: &mut Open, a: &Args) -> Result<Out> {
    let r = a.pos.first().cloned();
    let tool = a.pos.get(1).cloned().unwrap_or_else(|| "undefined".into());
    if tool == "feel" { return feel_op(o, a, r.as_deref().unwrap_or("")); }
    let set = settings(o, a)?;
    let sg = song(o);
    let ids: Vec<String> = match &r {
        Some(x) if x.starts_with('#') => vec![find_clip(&sg, &x[1..])?.id.clone()],
        _ => { let tr = find_track(&sg, r.as_deref().unwrap_or(""))?; sg.clips.iter().filter(|c| c.notes.is_some() && c.span.t == tr.id).map(|c| c.id.clone()).collect() }
    };
    if ids.is_empty() { return Err(crate::ops_project::CliError("not_found", format!("transform: {} has no MIDI clips", r.as_deref().unwrap_or("undefined"))).into()); }
    drop(sg);
    let pick: Option<Vec<String>> = a.str("ids").map(|x| x.split(',').map(str::to_string).collect());
    let picked = |n: &Note| pick.as_ref().is_none_or(|p| p.contains(&n.id));
    let clip_of = |o: &Open, id: &str| song(o).clips.iter().find(|c| c.id == id).cloned().unwrap();
    let s_on = |k: usize| if k == 1 { "" } else { "s" };
    match tool.as_str() {
        "transpose" => {
            let in_scale = a.has("in-scale");
            if a.has("steps") && !in_scale { return Err(crate::util::usage("--steps needs --in-scale (it counts notes of the scale; --semitones moves by semitones)")); }
            let scale = if in_scale {
                if a.has("semitones") { return Err(crate::util::usage("--in-scale moves by --steps, not --semitones")); }
                Some(song_scale(&song(o)).ok_or_else(|| crate::util::usage("--in-scale needs a project scale: set one with togeda scale <project> \"A minor\""))?)
            } else { None };
            let st = match &scale {
                Some(sc) => js_round(fnum(a, "steps", "steps")?.unwrap_or(scale_len(sc) as f64)),
                None => js_round(fnum(a, "semitones", "semitones")?.unwrap_or(12.0)),
            };
            let moved = |p: i64| -> Option<f64> { match &scale { Some(sc) => scale_step(sc, p, st as i64).map(|x| x as f64), None => { let q = p as f64 + st; (0.0..=127.0).contains(&q).then_some(q) } } };
            // A note that would leave 0-127 makes the run refuse, nothing saved (XF-12).
            for id in &ids {
                if clip_of(o, id).notes.iter().flatten().any(|x| picked(x) && !x.lk && moved(x.p).is_none()) {
                    return Err(crate::util::usage(if scale.is_some() { format!("--steps {}: a note would leave 0-127 (C-2 to G8)", num(st)) } else { format!("--semitones {}: a note would leave 0-127 (C-2 to G8)", num(st)) }));
                }
            }
            let mut k = 0;
            for id in &ids {
                let c = clip_of(o, id);
                let ns: Vec<&Note> = c.notes.as_ref().unwrap().iter().filter(|x| picked(x) && !x.lk).collect();
                // The notes keep their ids (comments on a note stay with it): GEN-10.
                let put: Vec<NoteEdit> = ns.iter().map(|x| { let mut e = NoteEdit::of(x); e.p = moved(x.p).unwrap(); e }).collect();
                o.ed.edit_notes_full(id, &put, &[], false, true);
                k += ns.len();
            }
            t(format!("transpose {}{}{}: {k} notes on {} clip{}", if st > 0.0 { "+" } else { "" }, num(st), if scale.is_some() { " scale steps" } else { "" }, ids.len(), s_on(ids.len())))
        }
        "hold" => {
            let gap = js_round(fnum(a, "gap", "gap")?.unwrap_or(0.5) * PPQ);
            let mut merged = 0;
            for id in &ids {
                let c = clip_of(o, id);
                let mut ns: Vec<Note> = c.notes.as_ref().unwrap().iter().filter(|x| !x.lk).cloned().collect();
                ns.sort_by(|x, y| x.t.partial_cmp(&y.t).unwrap());
                let (mut drop_ids, mut put): (Vec<String>, Vec<NoteEdit>) = (vec![], vec![]);
                let mut open: Vec<(i64, Vec<Note>)> = vec![];
                let mut close = |run: &Vec<Note>, drop_ids: &mut Vec<String>, put: &mut Vec<NoteEdit>| {
                    if run.len() < 2 { return; }
                    drop_ids.extend(run[1..].iter().map(|x| x.id.clone()));
                    let mut e = NoteEdit::of(&run[0]); // the first note stays, longer, with its id
                    e.d = run.iter().map(|x| x.t + x.d).fold(f64::NEG_INFINITY, f64::max) - run[0].t;
                    put.push(e);
                    merged += run.len() - 1;
                };
                for x in ns {
                    let pos = open.iter().position(|(p, _)| *p == x.p);
                    match pos {
                        Some(i) if x.t - open[i].1.iter().map(|r| r.t + r.d).fold(f64::NEG_INFINITY, f64::max) <= gap => open[i].1.push(x),
                        Some(i) => { let run = std::mem::take(&mut open[i].1); close(&run, &mut drop_ids, &mut put); open.remove(i); open.push((x.p, vec![x])); }
                        None => open.push((x.p, vec![x])),
                    }
                }
                for (_, run) in &open { close(run, &mut drop_ids, &mut put); }
                if !drop_ids.is_empty() { o.ed.edit_notes_full(id, &put, &drop_ids, false, true); }
            }
            t(format!("hold: {merged} repeated notes joined into the notes before them on {} clip{}", ids.len(), s_on(ids.len())))
        }
        "strokes" => strokes(o, a, &ids),
        "thin" => {
            let gs = a.str("grid").unwrap_or_else(|| "1/8".into());
            let g = grid_of(&gs)?;
            let (b0, b1) = match a.flags.get("bars") { Some(Some(b)) => { let p: Vec<f64> = b.split('-').map(js_number).collect(); (p[0], p.get(1).copied().unwrap_or(f64::NAN)) } _ => (1.0, 1e9) };
            let hi = if b1.is_nan() || b1 == 0.0 { b0 } else { b1 };
            let mut gone = 0;
            for id in &ids {
                let sg = song(o);
                let c = sg.clips.iter().find(|c| c.id == *id).unwrap();
                let drop_ids: Vec<String> = c.notes.as_ref().unwrap().iter().filter(|x| {
                    if x.lk { return false; }
                    let at = on_timeline(&sg, c, x.t);
                    let bar_no = (map(&sg).bar_at(at) + 1e-9).floor() + 1.0;
                    let r = ((at % g) + g) % g;
                    bar_no >= b0 && bar_no <= hi && r > g / 8.0 && g - r > g / 8.0
                }).map(|x| x.id.clone()).collect();
                drop(sg);
                if !drop_ids.is_empty() { o.ed.edit_notes_full(id, &[], &drop_ids, false, true); }
                gone += drop_ids.len();
            }
            t(format!("thin to {}: {gone} notes off the grid removed on {} clip{}", a.str("grid").unwrap_or_else(|| "1/8".into()), ids.len(), s_on(ids.len())))
        }
        _ => {
            let mut k = 0;
            for id in &ids { k += transform_notes(o, id, &tool, &set, pick.as_deref())?; }
            t(format!("{tool}: {k} notes written{}", if ids.len() > 1 { format!(" on {} clips", ids.len()) } else { String::new() }))
        }
    }
}

/// midiOps.ts transformNotes.
fn transform_notes(o: &mut Open, id: &str, tool: &str, set: &Set, ids: Option<&[String]>) -> Result<usize> {
    let sg = song(o);
    let c = sg.clips.iter().find(|c| c.id == id).cloned().ok_or_else(|| anyhow!("clip {id} isn't a MIDI clip"))?;
    let Some(notes) = &c.notes else { bail!("clip {id} isn't a MIDI clip") };
    on_midi_track(&sg, &c)?;
    if !TOOLS.contains(&tool) { return Err(crate::util::usage(format!("no tool \"{tool}\": {}", TOOLS.join(", ")))); }
    let picked: Vec<Note> = notes.iter().filter(|n| ids.is_none_or(|i| i.contains(&n.id))).cloned().collect();
    let put = transform(tool, &picked, set, song_scale(&sg).as_ref(), origin_of(&sg, &c));
    drop(sg);
    let done = o.ed.edit_notes_full(id, &put, &[], false, true);
    if done.locked > 0 && done.ids.is_some() { eprintln!("{} locked note{} left as {} (locked for agents)", done.locked, if done.locked == 1 { "" } else { "s" }, if done.locked == 1 { "it is" } else { "they are" }); }
    match done.ids { Some(v) => Ok(v.len()), None => bail!("{}", if c.nl { format!("{} is locked for agents", c.name) } else { "the clip isn't a MIDI clip on a MIDI track".into() }) }
}

fn strokes(o: &mut Open, a: &Args, ids: &[String]) -> Result<Out> {
    let g = grid_of(&a.str("grid").unwrap_or_else(|| "1/16".into()))?;
    let push = fnum(a, "push", "push")?.unwrap_or(100.0);
    let pull = fnum(a, "pull", "pull")?.unwrap_or(62.0);
    let lean: Vec<f64> = match a.flags.get("lean") { Some(Some(l)) => l.split(',').map(js_number).map(|x| if x.is_finite() { x } else { 0.0 }).collect(), _ => vec![0.0, 6.0, 2.0, 9.0] };
    let every = match fnum(a, "breathe", "breathe")? { Some(b) => js_round(b).max(1.0), None => 0.0 };
    let rest = js_round(fnum(a, "rest", "rest")?.unwrap_or(2.0)).max(1.0);
    let ghost = fnum(a, "ghost", "ghost")?.map_or(1.0, |g| g.clamp(0.0, 1.0));
    let per_beat = js_round(PPQ / g).max(1.0) as i64;
    let bpm = song(o).bpm;
    let ms_ticks = |ms: f64| js_round(ms / 1000.0 * (bpm / 60.0) * PPQ);
    let (mut k, mut rests, mut fills) = (0, 0, 0);
    for id in ids {
        let sg = song(o);
        let c = sg.clips.iter().find(|c| c.id == *id).cloned().unwrap();
        let mut ns: Vec<Note> = c.notes.as_ref().unwrap().iter().filter(|x| !x.lk).cloned().collect();
        ns.sort_by(|x, y| x.t.partial_cmp(&y.t).unwrap());
        let (mut put, mut drop_ids): (Vec<NoteEdit>, Vec<String>) = (vec![], vec![]);
        let m = map(&sg);
        let tpb = m.ticks_per_bar_at(0.0);
        let end_t = ns.iter().map(|x| x.t + x.d).fold(0.0, f64::max);
        for x in &ns {
            let step = js_round(x.t / g);
            let in_beat = (step as i64).rem_euclid(per_beat);
            let push_stroke = (step as i64) % 2 == 0;
            let bar = m.bar_at(on_timeline(&sg, &c, step * g) + 1.0);
            let bar_no = (bar + 1e-9).floor() + 1.0;
            let steps_per_bar = js_round(tpb / g);
            let step_in_bar = js_round((bar - (bar_no - 1.0)) * steps_per_bar);
            if every > 0.0 && bar_no % every == 0.0 && step_in_bar >= steps_per_bar - rest { drop_ids.push(x.id.clone()); rests += 1; continue; }
            let v = js_round((if push_stroke { push } else { pull }) + if in_beat == 0 { 6.0 } else { 0.0 } + (roll(7, &x.id, 0) * 2.0 - 1.0) * 4.0);
            let tt = (x.t + ms_ticks(lean.get(in_beat as usize % lean.len()).copied().unwrap_or(0.0)) + js_round((roll(8, &x.id, 0) * 2.0 - 1.0) * ms_ticks(1.0))).max(0.0);
            let mut e = NoteEdit::of(x);
            e.t = tt; e.v = v.clamp(1.0, 127.0);
            if !push_stroke && ghost < 1.0 { e.c = Some(Some(ghost)); }
            put.push(e);
            k += 1;
        }
        if a.has("fill") && !ns.is_empty() {
            let p0 = ns[ns.len() - 1].p;
            let t0 = (end_t / tpb - 1e-6).ceil() * tpb - PPQ / 2.0;
            put.retain(|e| e.t < t0 - PPQ / 16.0);
            for i in 0..4 { put.push(NoteEdit { id: None, p: p0 as f64, t: t0 + i as f64 * PPQ / 8.0, d: PPQ / 8.0 - 4.0, v: 55.0 + i as f64 * 14.0, ..Default::default() }); }
            fills += 1;
        }
        drop(sg);
        // Notes keep their ids; those rested, or cut off by the fill, go (GEN-10).
        let mut remove = drop_ids.clone();
        remove.extend(ns.iter().filter(|x| !drop_ids.contains(&x.id) && !put.iter().any(|e| e.id.as_deref() == Some(x.id.as_str()))).map(|x| x.id.clone()));
        o.ed.edit_notes_full(id, &put, &remove, false, true);
    }
    let lean_s = lean.iter().map(|x| num(*x)).collect::<Vec<_>>().join("/");
    t(format!("strokes: {k} notes played push {} / pull {}, leaning {lean_s} ms by the beat's steps, {rests} rested at phrase ends{}{}", num(push), num(pull),
        if ghost < 1.0 { format!(", pulls at {}% chance", num(js_round(ghost * 100.0))) } else { String::new() },
        if fills > 0 { format!(", {fills} fill{}", if fills == 1 { "" } else { "s" }) } else { String::new() }))
}

// ---------- bars ----------

/// midiOps.ts barsRange: "5-8" (or "5") → timeline ticks [start of bar 5, end of bar 8).
pub fn bars_range(s: &Song, bars: &str) -> Result<(f64, f64)> {
    let t = bars.trim();
    let (x, y) = match t.split_once('-') { Some((x, y)) => (x.trim(), Some(y.trim())), None => (t, None) };
    let digits = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit());
    if !digits(x) || y.is_some_and(|y| !digits(y)) { return Err(crate::util::usage(format!("\"{bars}\" isn't bars: like 5-8 or 5"))); }
    let a: f64 = x.parse().unwrap();
    let b: f64 = y.map_or(a, |y| y.parse().unwrap());
    if a < 1.0 || b < a { return Err(crate::util::usage(format!("bars {bars}: from 1 up, first to last"))); }
    let m = map(s);
    Ok((m.tick_of_bar(a - 1.0), m.tick_of_bar(b)))
}
/// The MIDI clips of a track over timeline ticks [a, b).
fn clips_over<'a>(s: &'a Song, track: &str, a: f64, b: f64) -> Vec<&'a Clip> {
    s.clips.iter().filter(|c| c.span.t == track && c.notes.is_some() && c.lane.is_none() && c.span.s < b && c.end_tick > a).map(|c| &**c).collect()
}
pub struct BarNote { pub id: String, pub clip: String, pub p: i64, pub at: f64, pub length: f64, pub v: i64, pub lk: bool, pub c: Option<f64>, pub r: Option<f64>, pub op: Option<Value>, pub off: bool }
/// midiOps.ts readBars.
pub fn read_bars(s: &Song, track: &str, bars: &str) -> Result<Vec<BarNote>> {
    let (a, b) = bars_range(s, bars)?;
    let mut out: Vec<BarNote> = vec![];
    for c in clips_over(s, track, a, b) { for n in c.notes.as_ref().unwrap() {
        let tt = on_timeline(s, c, n.t);
        if tt >= a && tt < b { out.push(BarNote { id: n.id.clone(), clip: c.id.clone(), p: n.p, at: round3((tt - a) / PPQ), length: round3(n.d / PPQ), v: n.v, lk: n.lk, c: n.c.filter(|c| *c < 1.0), r: n.r, op: n.op.clone(), off: n.off }); }
    } }
    out.sort_by(|x, y| x.at.partial_cmp(&y.at).unwrap().then(x.p.cmp(&y.p)));
    Ok(out)
}
fn bar_note_json(n: &BarNote, drums: bool) -> J {
    let mut f = vec![("id", s(n.id.clone())), ("clip", s(n.clip.clone())), ("pitch", s(name_on(drums, n.p))), ("note", self::n(n.p as f64)), ("at", self::n(n.at)), ("length", self::n(n.length)), ("velocity", self::n(n.v as f64))];
    if n.lk { f.push(("locked", J::Bool(true))); }
    if let Some(c) = n.c { f.push(("chance", self::n(c))); }
    obj(f)
}

/// midiOps.ts editBars.
pub fn edit_bars(o: &mut Open, track: &str, bars: &str, clear: bool, add: &[Value]) -> Result<String> {
    let sg = song(o);
    let tr = crate::view::track_by_id(&sg, track).cloned();
    if !tr.as_ref().is_some_and(|t| t.midi) { bail!("{} is an audio track: notes go on MIDI tracks (togeda midi-track)", tr.as_ref().map_or(track, |t| t.name.as_str())); }
    let tr = tr.unwrap();
    let (a, b) = bars_range(&sg, bars)?;
    let mut clips: Vec<Clip> = clips_over(&sg, track, a, b).into_iter().cloned().collect();
    drop(sg);
    let (mut made, mut gone, mut locked) = (0, 0, 0);
    if clear {
        for c in &clips {
            let sg = song(o);
            let ids: Vec<String> = c.notes.as_ref().unwrap().iter().filter(|n| { let x = on_timeline(&sg, c, n.t); x >= a && x < b }).map(|n| n.id.clone()).collect();
            let before = sg.clips.iter().find(|x| x.id == c.id).and_then(|x| x.notes.as_ref()).map_or(0, |n| n.len());
            drop(sg);
            locked += o.ed.edit_notes_full(&c.id, &[], &ids, false, true).locked;
            let after = song(o).clips.iter().find(|x| x.id == c.id).and_then(|x| x.notes.as_ref()).map_or(before, |n| n.len());
            gone += before as i64 - after as i64;
        }
    }
    if !add.is_empty() {
        if clips.is_empty() {
            let Some(id) = o.ed.add_midi_clip(track, a, b - a, Some("MIDI"), &[], None, true) else { bail!("couldn\'t add a MIDI clip on {}", tr.name) };
            clips = vec![song(o).clips.iter().find(|c| c.id == id).map(|c| (**c).clone()).unwrap()];
        }
        let first = bars.split('-').next().unwrap_or("");
        let mut reach: std::collections::BTreeMap<String, (f64, f64)> = Default::default();
        for (i, nv) in add.iter().enumerate() {
            let p = pitch_of(nv.get("pitch").unwrap_or(&Value::Null));
            let at = nv.get("at").and_then(Value::as_f64);
            let len = nv.get("length").and_then(Value::as_f64);
            let (Some(p), Some(at), Some(len)) = (p, at.filter(|x| *x >= 0.0), len.filter(|x| *x > 0.0)) else { bail!("note {}: pitch, at (beats from bar {first}) and length please", i + 1) };
            let vel = match nv.get("velocity") { None | Some(Value::Null) => 100.0, Some(x) => x.as_f64().unwrap_or(f64::NAN) };
            if !(1.0..=127.0).contains(&vel) { return Err(crate::util::usage(format!("note {}: velocity {} (1-127)", i + 1, nv["velocity"]))); }
            let (cc, rr, op) = note_extras(nv, i)?;
            let op = nv.get("_op").filter(|x| x.is_object()).cloned().or(op); // copy-bars hands a note's repeats and plays over as they are
            let tt = a + at * PPQ;
            // A note before every clip gets a MIDI clip of its own from its bar, up to the next clip or the range's end (BARS-2);
            // one after a clip's end lengthens that clip (MIDI-9).
            if !clips.iter().any(|x| x.span.s <= tt) {
                let sg = song(o);
                let m = map(&sg);
                let s0 = sg.clips.iter().filter(|c| c.span.t == track && c.lane.is_none() && c.end_tick <= tt).fold(m.tick_of_bar((m.bar_at(tt) + 1e-9).floor()).max(a), |s, c| s.max(c.end_tick));
                let e0 = sg.clips.iter().filter(|c| c.span.t == track && c.lane.is_none() && c.span.s > tt).fold(b.max(m.tick_of_bar((m.bar_at(tt) + 1e-9).floor() + 1.0)), |e, c| e.min(c.span.s));
                drop(sg);
                let Some(id) = o.ed.add_midi_clip(track, s0, e0 - s0, Some("MIDI"), &[], None, true) else { bail!("couldn\'t add a MIDI clip on {}", tr.name) };
                clips.push(song(o).clips.iter().find(|c| c.id == id).map(|c| (**c).clone()).unwrap());
            }
            let c = clips.iter().find(|x| x.span.s <= tt && x.end_tick > tt).or_else(|| clips.iter().filter(|x| x.span.s <= tt).max_by(|x, y| x.span.s.total_cmp(&y.span.s))).unwrap_or(&clips[0]).clone();
            let sg = song(o);
            let e = NoteEdit { id: None, p: p as f64, t: js_round(source_tick(&sg, &c, tt)).max(0.0), d: js_round(len * PPQ).max(1.0), v: js_round(vel), lk: None, c: Some(cc), r: Some(rr), off: None, op: Some(op) };
            drop(sg);
            let (s0, e0) = (e.t, e.t + e.d);
            let r = o.ed.edit_notes_full(&c.id, &[e], &[], false, true);
            if r.ids.is_some() { let x = reach.entry(c.id.clone()).or_insert((s0, e0)); x.0 = x.0.max(s0); x.1 = x.1.max(e0); }
            locked += r.locked;
            if r.ids.is_some_and(|v| !v.is_empty()) { made += 1; }
        }
        // Notes past a clip's end lengthen it, or refuse when the next clip is in the way (MIDI-9).
        for (id, (s0, e0)) in reach { crate::ops_mix::lengthen_for_notes(o, &id, s0, e0)?; }
    }
    o.ed.commit();
    locked_note(locked);
    Ok(format!("bars {bars} on {}: {gone} taken out, {made} put in", tr.name))
}

fn bars(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = song(o);
    let tr = find_track(&sg, a.pos.first().map_or("", |x| x))?.clone();
    drop(sg);
    let range = a.pos.get(1).cloned().unwrap_or_default();
    let add = if a.has("replace") { notes_arg(a, "replace")? } else { notes_arg(a, "add")? };
    if add.is_empty() && !a.has("clear") && !a.has("replace") {
        o.read_only = true;
        let sg = song(o);
        let drums = tr.role.as_deref() == Some("drums");
        return Ok(Out::Json(arr(read_bars(&sg, &tr.id, &range)?.iter().map(|n| bar_note_json(n, drums)).collect())));
    }
    t(edit_bars(o, &tr.id, &range, a.has("clear") || a.has("replace"), &add)?)
}

fn copy_bars(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = song(o);
    let tr = find_track(&sg, a.pos.first().map_or("", |x| x))?.clone();
    drop(sg);
    let range = a.pos.get(1).cloned().unwrap_or_default();
    let tool = a.str("tool");
    let mut set = Set::default();
    if let Some(g) = a.str("grid") { set.grid = Some(grid_of(&g)?); }
    set.strength = fnum(a, "strength", "strength")?.map(|v| crate::util::within(v, 0.0, 1.0, "strength", "")).transpose()?;
    set.amount = fnum(a, "amount", "amount")?.map(|x| js_round(x * 960.0));
    set.from = fnum(a, "from", "from")?;
    if tool.as_deref() == Some("velocity") { set.to = fnum(a, "velocity-to", "velocity-to")?; }
    set.factor = fnum(a, "factor", "factor")?.map(|v| crate::util::within(v, 1.0 / 64.0, 64.0, "factor", "")).transpose()?;
    let to_bar = match a.flags.get("to") { None => num_of("undefined", "--to bar")?, Some(None) => return Err(crate::util::usage("copy-bars: --to <bar>, like --to 9")), Some(Some(v)) => num_of(v, "--to bar")? };
    let dest = match a.str("track-to") { Some(r) => find_track(&song(o), &r)?.id.clone(), None => tr.id.clone() };
    let sg = song(o);
    let src = read_bars(&sg, &tr.id, &range)?;
    let (a0, b0) = bars_range(&sg, &range)?;
    let len = b0 - a0;
    let m = map(&sg);
    let t0 = m.tick_of_bar(to_bar - 1.0);
    let last_bar = (m.bar_at(t0 + len - 1.0) + 1e-9).floor() + 1.0;
    let mut notes: Vec<Note> = src.iter().map(|n| Note { id: n.id.clone(), p: n.p, t: js_round(n.at * PPQ), d: js_round(n.length * PPQ), v: n.v, lk: false, c: n.c, r: n.r, off: false, op: n.op.clone() }).collect();
    if tool.as_deref() == Some("transpose") {
        let st = js_round(fnum(a, "semitones", "semitones")?.unwrap_or(12.0));
        if notes.iter().any(|n| !(0.0..=127.0).contains(&(n.p as f64 + st))) { return Err(crate::util::usage(format!("--semitones {}: a note would leave 0-127 (C-2 to G8)", num(st)))); }
        for n in notes.iter_mut() { n.p += st as i64; }
    } else if let Some(tl) = &tool {
        if !TOOLS.contains(&tl.as_str()) { return Err(crate::util::usage(format!("no tool \"{tl}\": {}", TOOLS.join(", ")))); }
        let put = transform(tl, &notes, &set, song_scale(&sg).as_ref(), 0.0);
        notes = put.iter().enumerate().map(|(i, x)| Note { id: x.id.clone().unwrap_or_else(|| format!("new{i}")), p: x.p as i64, t: x.t, d: x.d, v: x.v as i64, lk: false, c: x.c.flatten(), r: x.r.flatten(), off: false, op: x.op.clone().flatten() }).collect();
    }
    drop(sg);
    let add: Vec<Value> = notes.iter().map(|n| {
        let mut v = serde_json::json!({ "pitch": n.p, "at": n.t / PPQ, "length": n.d / PPQ, "velocity": n.v });
        if let Some(c) = n.c { v["chance"] = serde_json::json!(c); }
        if let Some(r) = n.r { v["range"] = serde_json::json!(r); }
        if let Some(op) = &n.op { v["_op"] = op.clone(); }
        v
    }).collect();
    let r = edit_bars(o, &dest, &format!("{}-{}", num(to_bar), num(last_bar)), false, &add)?;
    t(r.replacen("bars", &format!("copied bars {range} to"), 1))
}

// ---------- grid ----------

fn grid(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = song(o);
    let bars = a.pos.first().cloned().unwrap_or_else(|| "1-4".into());
    let only: Option<Vec<String>> = match a.str("tracks") { Some(l) => Some(l.split(',').map(|x| find_track(&sg, x.trim()).map(|t| t.id.clone())).collect::<Result<_>>()?), None => None };
    let step = match a.str("step") { Some(g) => grid_of(&g)?, None => PPQ / 4.0 };
    let (a0, b0) = bars_range(&sg, &bars)?;
    let m = map(&sg);
    let cells = js_round((b0 - a0) / step).max(1.0) as usize;
    let mut out = vec![format!("bars {bars}, a column every {}: X loud, x medium, o soft, - holds, . rest", if step == PPQ / 4.0 { "16th".to_string() } else { format!("{} beat", num(round3(step / PPQ))) })];
    for tr in sg.tracks.iter().filter(|t| t.midi && only.as_ref().is_none_or(|l| l.contains(&t.id))) {
        let mut rows: Vec<(i64, Vec<char>)> = vec![];
        for c in clips_over(&sg, &tr.id, a0, b0) {
            for (nt, s0, e0) in sounding(&sg, c) {
                if e0 <= a0 || s0 >= b0 { continue; }
                let i = match rows.iter().position(|r| r.0 == nt.p) { Some(i) => i, None => { rows.push((nt.p, vec!['.'; cells])); rows.len() - 1 } };
                let row = &mut rows[i].1;
                let i0 = js_round((s0 - a0) / step) as i64;
                let i1 = (i0 + 1).max(js_round((e0 - a0) / step) as i64);
                for k in i0.max(0)..i1.min(cells as i64) {
                    let k = k as usize;
                    if k as i64 == i0 { row[k] = if nt.v >= 100 { 'X' } else if nt.v < 60 { 'o' } else { 'x' }; } else if row[k] == '.' { row[k] = '-'; }
                }
            }
        }
        out.push(String::new());
        out.push(format!("{}{}", tr.name, if rows.is_empty() { "  (no notes in these bars)" } else { "" }));
        let drums = tr.role.as_deref() == Some("drums");
        let pad = if drums { 11 } else { 6 };
        if rows.is_empty() { continue; }
        let mut marks = std::collections::HashSet::new();
        let mut bar = js_round(m.bar_at(a0));
        while m.tick_of_bar(bar) < b0 { marks.insert(js_round((m.tick_of_bar(bar) - a0) / step) as i64); bar += 1.0; }
        let line = |r: &[String]| r.iter().enumerate().map(|(i, ch)| if marks.contains(&(i as i64)) { format!("|{ch}") } else { ch.clone() }).collect::<String>() + "|";
        let head: Vec<String> = (0..cells).map(|i| if marks.contains(&(i as i64)) { num(js_round(m.bar_at(a0 + i as f64 * step)) + 1.0) } else { " ".into() }).collect();
        out.push(format!("{}{}", " ".repeat(pad), line(&head).replace("| ", "|")));
        rows.sort_by(|x, y| y.0.cmp(&x.0));
        for (p, r) in rows {
            let name = name_on(drums, p);
            let w = if drums { 10 } else { 5 };
            out.push(format!("{name:<w$} {}", line(&r.iter().map(|c| c.to_string()).collect::<Vec<_>>())));
        }
    }
    t(out.join("\n"))
}

// ---------- harmony ----------

pub struct HarmonyBar { pub bar: f64, pub chord: String, pub out_of_scale: Vec<String>, pub clashes: Vec<String>, pub notes: Vec<(String, usize)>, pub rough: f64, pub worst: f64, pub periodicity: f64, pub low: Vec<String> }
pub struct Harmony { pub scale: Option<String>, pub bars: Vec<HarmonyBar>, pub bass_high: Vec<String> }

/// midiOps.ts harmony.
pub fn harmony(s: &Song, bars: Option<&str>) -> Result<Harmony> {
    let tracks: Vec<&togeda_project::types::Track> = s.tracks.iter().filter(|t| t.midi && t.role.as_deref() != Some("drums")).collect();
    let sc = song_scale(s);
    let m = map(s);
    struct P { track: String, p: i64, s: f64, e: f64, v: i64 }
    let mut all: Vec<P> = vec![];
    for c in &s.clips {
        if c.notes.is_none() || c.lane.is_some() || c.mute { continue; }
        let Some(tr) = tracks.iter().find(|t| t.id == c.span.t) else { continue };
        for (n, a, b) in sounding(s, c) { all.push(P { track: tr.name.clone(), p: n.p, v: n.v, s: a, e: b }); }
    }
    let last = if all.is_empty() { 0.0 } else { (m.bar_at(all.iter().map(|x| x.e).fold(f64::NEG_INFINITY, f64::max)) - 1e-9).ceil() };
    let (b0, b1) = match bars { Some(b) => { let (x, y) = bars_range(s, b)?; (js_round(m.bar_at(x)), js_round(m.bar_at(y))) } None => (0.0, last) };
    let mut out = vec![];
    let mut b = b0;
    while b < b1.max(b0 + 1.0) && b < last {
        let (st, en) = (m.tick_of_bar(b), m.tick_of_bar(b + 1.0));
        let mut w = [0.0f64; 12];
        let here: Vec<&P> = all.iter().filter(|x| x.s < en && x.e > st).collect();
        for x in &here { w[x.p.rem_euclid(12) as usize] += x.e.min(en) - x.s.max(st); }
        let out_of = if sc.is_some() { uniq(here.iter().filter(|x| !in_scale(sc.as_ref(), x.p)).map(|x| format!("{} on {}", pitch_name(x.p), x.track))) } else { vec![] };
        let mut clashes = vec![];
        for i in 0..here.len() { for j in i + 1..here.len() {
            let (x, y) = (here[i], here[j]);
            let d = (x.p - y.p).abs();
            if x.track != y.track && (d == 1 || d == 13) && x.s < y.e && y.s < x.e { clashes.push(format!("{} ({}) against {} ({})", pitch_name(x.p), x.track, pitch_name(y.p), y.track)); }
        } }
        let mut notes: Vec<(String, usize)> = vec![];
        for x in &here { if x.s >= st { match notes.iter_mut().find(|n| n.0 == x.track) { Some(n) => n.1 += 1, None => notes.push((x.track.clone(), 1)) } } }
        let cons = consonance_of(&here.iter().map(|x| (x.p, x.s, x.e, x.v)).collect::<Vec<_>>(), st, en);
        out.push(HarmonyBar { bar: b + 1.0, chord: chord_of(&w), out_of_scale: out_of, clashes: uniq(clashes.into_iter()).into_iter().take(8).collect(), notes,
            rough: cons.rough, worst: js_round(cons.worst * 100.0) / 100.0, periodicity: cons.periodicity, low: cons.low.into_iter().take(6).collect() });
        b += 1.0;
    }
    let avg = |name: &str| { let ps: Vec<i64> = all.iter().filter(|x| x.track == name).map(|x| x.p).collect(); if ps.is_empty() { 999.0 } else { ps.iter().sum::<i64>() as f64 / ps.len() as f64 } };
    let bass = tracks.iter().find(|t| t.role.as_deref() == Some("bass")).map(|t| t.name.clone())
        .or_else(|| tracks.iter().find(|t| t.name.to_lowercase().contains("bass")).map(|t| t.name.clone()))
        .or_else(|| { let mut v = tracks.clone(); v.sort_by(|a, c| avg(&a.name).partial_cmp(&avg(&c.name)).unwrap()); v.first().map(|t| t.name.clone()) });
    let bass_high = match bass { Some(bn) => uniq(all.iter().filter(|x| x.track == bn && x.p > 60).map(|x| format!("{} in bar {}", pitch_name(x.p), num(m.bar_at(x.s).floor() + 1.0)))).into_iter().take(12).collect(), None => vec![] };
    Ok(Harmony { scale: sc.map(|x| scale_name(&x)), bars: out, bass_high })
}

fn harmony_op(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = song(o);
    let h = harmony(&sg, a.pos.first().map(String::as_str))?;
    if crate::json_out() {
        let sv = |v: &[String]| arr(v.iter().map(|x| s(x.clone())).collect());
        let rows: Vec<J> = h.bars.iter().map(|b| obj(vec![("bar", n(b.bar)), ("chord", s(b.chord.clone())),
            ("notes", obj(b.notes.iter().map(|(k, v)| (k.as_str(), n(*v as f64))).collect())),
            ("outOfScale", sv(&b.out_of_scale)), ("clashes", sv(&b.clashes)), ("rough", n(b.rough)), ("worst", n(b.worst)), ("periodicity", n(b.periodicity)), ("low", sv(&b.low))])).collect();
        return Ok(Out::Json(arr(rows)));
    }
    let mut l = vec![format!("scale: {}", h.scale.clone().unwrap_or_else(|| "none (togeda scale)".into()))];
    for b in &h.bars {
        let mut x = format!("{:>4}  {:<6} {}", num(b.bar), b.chord, b.notes.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", "));
        if !b.out_of_scale.is_empty() { x += &format!("  · out of scale: {}", b.out_of_scale.join(", ")); }
        if !b.clashes.is_empty() { x += &format!("  · clash: {}", b.clashes.join("; ")); }
        if b.rough != 0.0 || b.periodicity != 0.0 { x += &format!("  · rough {}{}, period {}", num(b.rough), if b.worst > b.rough + 0.3 { format!(" (at worst {})", num(b.worst)) } else { String::new() }, num(b.periodicity)); }
        if !b.low.is_empty() { x += &format!("  · close low: {}", b.low.join("; ")); }
        l.push(x);
    }
    if !h.bass_high.is_empty() { l.push(format!("bass above C3: {}", h.bass_high.join(", "))); }
    let lows: Vec<&HarmonyBar> = h.bars.iter().filter(|b| !b.low.is_empty()).collect();
    if !lows.is_empty() { l.push(format!("close low voicings in {} bar{} ({}{}): spread them, an octave up for the upper note, or leave the low register to the bass", lows.len(), plural(lows.len()), lows.iter().take(8).map(|b| num(b.bar)).collect::<Vec<_>>().join(", "), if lows.len() > 8 { " …" } else { "" })); }
    t(l.join("\n"))
}

// ---------- .mid ----------

/// togeda.ts home(): ~ is the home folder, then path.resolve.
pub fn home(p: &str) -> std::path::PathBuf {
    let h = std::env::var("HOME").unwrap_or_default();
    let x = if p == "~" { h } else if let Some(r) = p.strip_prefix("~/") { format!("{h}/{r}") } else { p.to_string() };
    resolve(&x)
}

fn midi_import(o: &mut Open, a: &Args) -> Result<Out> {
    let file = home(a.pos.first().map_or("", |x| x));
    let bytes = std::fs::read(&file).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { anyhow!("ENOENT: no such file or directory, open '{}'", file.display()) } else { anyhow!("{}: {e}", file.display()) })?;
    let sg = song(o);
    let at = match a.str("at") { Some(b) => crate::view::tick(&sg, &b)?, None => 0.0 };
    let onto = match a.str("track") { Some(r) => Some(find_track(&sg, &r)?.clone()), None => None };
    let name = stem(&file);
    let smf = read_smf(&bytes)?;
    if smf.is_empty() { bail!("the MIDI file has no notes"); }
    let bar = map(&sg).ticks_per_bar_at(at);
    if let Some(tr) = &onto { if !tr.midi { bail!("{} is an audio track: a .mid goes onto a MIDI track, or onto new ones", tr.name); } }
    drop(sg);
    let mut out = vec![];
    let many = smf.len() > 1;
    for (i, part) in smf.iter().enumerate() {
        let tr = match &onto { Some(t) => t.id.clone(), None => {
            let tname = if part.name.is_empty() { format!("{name}{}", if many { format!(" {}", i + 1) } else { String::new() }) } else { part.name.clone() };
            let id = o.ed.add_midi_track(&crate::util::free_track_name(&o.ed.song(), &tname), None, None);
            if let Some(r) = crate::ops_mix::guess_role(&tname) { o.ed.set_track_role(&id, Some(r)); } // a role from its name, as midi-track does (MIMP-2)
            id
        } };
        let end = part.notes.iter().map(|n| n.t + n.d).fold(f64::NEG_INFINITY, f64::max) * PPQ;
        let ticks = bar.max((end / bar).ceil() * bar);
        let notes: Vec<(i64, f64, f64, i64)> = part.notes.iter().map(|n| (n.p, js_round(n.t * PPQ), js_round(n.d * PPQ).max(1.0), n.v)).collect();
        let cname = if part.name.is_empty() { name.clone() } else { part.name.clone() };
        let Some(id) = o.ed.add_midi_clip(&tr, at, ticks, Some(if cname.is_empty() { "MIDI" } else { &cname }), &notes, None, false) else { bail!("couldn\'t add a MIDI clip on {}", onto.as_ref().map_or(tr.as_str(), |t| t.name.as_str())) };
        out.push((id, tr, part.notes.len()));
    }
    o.ed.commit();
    let sg = song(o);
    t(out.iter().map(|(c, tr, k)| format!("{}: {k} notes  #{c}", crate::view::track_by_id(&sg, tr).map_or("undefined", |t| t.name.as_str()))).collect::<Vec<_>>().join("\n"))
}

/// The same file on disk: one path, a symbolic link to it, or (on Unix) a hard link.
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    let (Ok(x), Ok(y)) = (std::fs::metadata(a), std::fs::metadata(b)) else { return false };
    #[cfg(unix)] { use std::os::unix::fs::MetadataExt; x.dev() == y.dev() && x.ino() == y.ino() }
    #[cfg(not(unix))] { let _ = (x, y); std::fs::canonicalize(a).ok() == std::fs::canonicalize(b).ok() }
}

fn midi_export(o: &mut Open, a: &Args) -> Result<Out> {
    let sg = song(o);
    let out_path = a.pos.first().cloned().ok_or_else(|| anyhow!("usage: togeda midi-export <project> <out.mid> [#clip…]"))?;
    let ids: Option<Vec<String>> = if a.pos.len() > 1 { Some(a.pos[1..].iter().map(|r| clip_ref(&sg, r).map(|c| c.id)).collect::<Result<_>>()?) } else { None };
    let clips: Vec<&Clip> = sg.clips.iter().filter(|c| c.notes.is_some() && c.lane.is_none() && !c.mute && ids.as_ref().is_none_or(|i| i.contains(&c.id))).map(|c| &**c).collect();
    if clips.is_empty() { bail!("no MIDI clips to export"); }
    let m = map(&sg);
    let origin = m.tick_of_bar((m.bar_at(clips.iter().map(|c| c.span.s).fold(f64::INFINITY, f64::min)) + 1e-9).floor());
    let f = fpt(&sg);
    let mut parts: Vec<(String, SmfTrack)> = vec![];
    for c in &clips {
        let off = c.span.o / f;
        let i = match parts.iter().position(|p| p.0 == c.span.t) { Some(i) => i, None => { parts.push((c.span.t.clone(), SmfTrack { name: crate::view::track_by_id(&sg, &c.span.t).map_or("MIDI".into(), |t| t.name.clone()), notes: vec![] })); parts.len() - 1 } };
        for (nt, _) in notes_in(c, off, off + c.span.n / f) {
            if nt.off || nt.t < off { continue; }
            parts[i].1.notes.push(SmfNote { p: nt.p, t: (on_timeline(&sg, c, nt.t) - origin) / PPQ, d: nt.d / PPQ, v: nt.v, ch: 0 });
        }
    }
    let bytes = write_smf(&parts.into_iter().map(|p| p.1).collect::<Vec<_>>(), sg.bpm, sg.sig);
    let file = home(&out_path);
    if same_file(&file, &o.file) { bail!("{} is the open project: give another file for the MIDI", file.display()); }
    std::fs::write(&file, &bytes)?;
    t(format!("{} ({} bytes)", file.display(), bytes.len()))
}

/// togeda.ts transform … feel: a drummer's (or a saved part's) feel on notes someone wrote, per piece and per 16th.
fn feel_op(o: &mut Open, a: &Args, r: &str) -> Result<Out> {
    let Some(take) = a.flags.get("take").cloned().flatten() else { bail!("transform <project> <#clip> feel --take <gmd-…|egmd-…|lean-…|saved part|style> [--amount 0-1] [--as kick|snare|hat|all]") };
    let sg = song(o);
    let (clips, tname, label): (Vec<Clip>, String, String) = if r.starts_with('#') {
        let c = find_clip(&sg, &r[1..])?.clone();
        let tn = sg.tracks.iter().find(|t| t.id == c.span.t).map_or(String::new(), |t| t.name.clone());
        let nm = c.name.clone();
        (vec![c], tn, nm)
    } else {
        let tr = find_track(&sg, r)?;
        let cs: Vec<Clip> = sg.clips.iter().filter(|c| c.notes.is_some() && c.span.t == tr.id).map(|c| (**c).clone()).collect();
        if cs.is_empty() { return Err(crate::ops_project::CliError("not_found", format!("transform: {} has no MIDI clips", tr.name)).into()); }
        (cs, tr.name.clone(), tr.name.clone())
    };
    let as_: Option<String> = match a.flags.get("as").cloned().flatten() {
        Some(x) => Some(x),
        None => match crate::check::piece_of_track(&tname) { Some("kick") => Some("kick".into()), Some("snare" | "clap" | "rim") => Some("snare".into()), Some("hat" | "openhat" | "ride" | "shaker") => Some("hat".into()), _ => None },
    };
    if let Some(x) = &as_ { if !["kick", "snare", "hat", "all"].contains(&x.as_str()) { bail!("--as kick, snare, hat or all"); } }
    let fp = crate::midi::fpt(&sg);
    let mut text = sg.notes.clone();
    drop(sg);
    let amount = fnum(a, "amount", "amount")?;
    let (mut total, mut from_all) = (0usize, String::new());
    for c in &clips {
        let Some(ns) = &c.notes else { bail!("clip {} isn't a MIDI clip", c.id) };
        let off = c.span.o / fp;
        let before: Vec<crate::gen::NoteIn> = ns.iter().map(|n| crate::gen::NoteIn { pitch: n.p, at: crate::midi::round3((n.t - off) / PPQ), length: crate::midi::round3(n.d / PPQ), velocity: n.v as f64 }).collect();
        let (notes, credits, from) = crate::patterns::with_feel(&before, &take, Some(amount.unwrap_or(1.0)), as_.as_deref())?;
        let add: Vec<Value> = notes.iter().map(|n| serde_json::json!({"pitch": n.pitch, "at": n.at, "length": n.length, "velocity": n.velocity})).collect();
        crate::ops_mix::put_notes(o, &c.id, &add, &[], true)?;
        for cr in &credits { if !text.contains(cr.as_str()) { text = format!("{text}{}{cr}", if !text.is_empty() && !text.ends_with('\n') { "\n" } else { "" }); } }
        if !credits.is_empty() { o.ed.set_song_notes(&text); }
        total += notes.len();
        from_all = from;
    }
    o.ed.commit();
    let shown = a.flags.get("amount").cloned().map_or("1".to_string(), |v| v.unwrap_or_else(|| "true".into()));
    t(format!("feel of {from_all}{} at {shown} on {label}: {total} notes", as_.as_ref().map_or(String::new(), |x| format!(" (its {x})"))))
}
