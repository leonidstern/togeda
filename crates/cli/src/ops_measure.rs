//! `level`, `masking`, `analyze`, `compare`, `match` and `ab` (web/scripts/headless/togeda.ts): the commands that measure
//! the project's own mix. Every one of them hears the project first, through `readbounce` (a bounce, or the engine
//! snapshot togeda-render reads), and that isn't ported yet: what is here is everything that comes before it, as Node
//! orders it (flags that clash, a missing tool, a bad bar, an empty range, a missing reference), so those errors read
//! the same, and then the one call that is refused. When `readbounce` is swapped for the real thing, what follows it
//! (the numbers, `lookOf`, the comparison rows, the EQ, the A/B WAV) is what still has to be ported here.
use crate::args::Args;
use crate::hits::render_bin;
use crate::ops_core::{Op, Out};
use crate::ops_midi::home;
use crate::project::Open;
use crate::readbounce::{self, Req};
use crate::view::tick;
use anyhow::{bail, Result};
use togeda_project::edit::length_ticks;
use togeda_project::types::Song;

pub const OPS_MEASURE: &[Op] = &[
    Op { name: "compare", usage: "compare <project> <reference.wav…> [--deep] [--taste <profile>] | --before [--runs n] | --since 10m | --with <project> [--from <bar>] [--to <bar>]", write: false,
        help: "the mix next to references (averaged), itself before the last run, or another project: loudness, dynamics, 10 bands, width, tempo, key, streaming, suggested commands; --deep: section by section, the arrangement, the groove and the low end against the first reference, how yours goes as heard (listen), its monotony and its transitions next to theirs; --taste: where it falls outside a taste profile's ranges",
        run: compare_op },
    Op { name: "match", usage: "match <project> <reference.wav> [--track <track|main>] [--from <bar>] [--to <bar>] | match <project> --track <track> --cut <hz> [--db -4] [--width 0.66]", write: true,
        help: "EQ match: an EQ (Apple's AUNBandEQ, on every Mac) on Main or a track, set from the octave-band differences to the reference: half of each gap of 2 dB or more, ±6 dB at most, shelves at the ends; then compare --before tells if it got closer",
        run: match_op },
    Op { name: "ab", usage: "ab <project> <reference.wav> [--from <bar> --to <bar>] [--seconds 10] [--out <file>]", write: false,
        help: "a level-matched A/B: your mix (its loudest stretch, or the bars given) then the reference's loudest stretch, both at -16 LUFS, twice, as one WAV in Bounced Files/ (and A and B apart), to judge by ear without louder-sounds-better",
        run: ab_op },
    Op { name: "level", usage: "level <project> [--target -20] [--tracks Bass,Keys]", write: true,
        help: "gain staging: each track's fader so it plays at the target LUFS in the mix (not tracks with volume automation)",
        run: level_op },
    Op { name: "masking", usage: "masking <project> [--from <bar>] [--to <bar>] [--like <profile>] [--deltas] [--max 3]", write: false,
        help: "every track as a stem: its 1/3-octave spectrum alone and worst second, which parts share each band and hide which (dB buried), the top clashes with fixes (a cut, a register move, another patch), the mix against a profile; --deltas: the mix without each track (level, low share, hits a second by band)",
        run: masking_op },
    Op { name: "analyze", usage: "analyze <project> [--from <bar>] [--to <bar>] [--at <track>/<plug-in> | --vs [last|<runs>|<10m>|<backup.togeda>]]", write: false,
        help: "the mix in numbers: loudness (and per section), peaks, clipping, low/mid/high balance, silence, mono, each track's share; --at: what one plug-in does here (its chain before and with it, in words); --vs: what changed audibly since the last run (or n runs, an age, a backup), with the edits",
        run: analyze_op },
];

fn song(o: &Open) -> std::rc::Rc<Song> { o.ed.song() }

/// togeda.ts songEnd: where the last unmuted clip ends (ticks here; Node counts frames, which order the same).
fn song_end(sg: &Song) -> f64 { sg.clips.iter().filter(|c| !c.mute && c.lane.as_deref().unwrap_or("").is_empty()).fold(0.0, |m, c| m.max(c.span.s + length_ticks(sg, c))) }

/// The start of `analyze(o, {from, to})` up to where it prepares the render: the tool, the bars, the range.
fn analyze_start(o: &Open, a: &Args) -> Result<()> {
    render_bin()?; // here first: no tool, no files written
    let sg = song(o);
    let end = song_end(&sg);
    let from = match a.str("from") { Some(v) => tick(&sg, &v)?, None => 0.0 };
    let to = match a.str("to") { Some(v) => tick(&sg, &v)?, None => end };
    if to <= from { bail!("nothing to analyze: the range is empty"); }
    Ok(())
}
/// What the measuring commands ask of the project: its snapshot for togeda-render, or a bounce.
fn hear(cmd: &str, o: &Open, a: &Args) -> Result<Out> {
    readbounce::prep_render(cmd, o)?;
    readbounce::bounce(cmd, o, &Req { from: a.str("from"), to: a.str("to"), ..Default::default() })?;
    bail!("togeda {cmd}: hearing the project returned, and what follows it isn't ported to the Rust CLI yet (see crates/cli/README.md)")
}

fn analyze_op(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    if a.has("at") && a.has("vs") { bail!("analyze: --at or --vs, not both"); }
    if let Some(Some(spec)) = a.flags.get("at") {
        // analyzeAt: <track>/<plug-in>, the tools, then the track and its plug-in
        if spec.rfind('/').is_none_or(|i| i == 0) { bail!("--at {spec}: <track>/<plug-in>, like Vocals/2 or \"Vocals/Pro-Q 3\""); }
        render_bin()?;
        return hear("analyze --at", o, a);
    }
    if a.has("vs") {
        let v = match a.flags.get("vs") { Some(Some(v)) => v.clone(), _ => "last".into() };
        let runs = v == "last" || !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit());
        if runs || is_age_or_time(&v) {
            let doc = &o.ed.doc;
            if v == "last" { crate::hist::before(doc, None, Some(1.0))?; }
            else if runs { crate::hist::before(doc, None, v.parse::<f64>().ok())?; }
            else { crate::hist::before(doc, Some(&v), None)?; }
        } else if !home(&v).exists() { bail!("--vs {v}: last, a number of runs (2), an age (10m, 2h), a time (2026-11-29T09:00) or a backup .togeda"); }
        analyze_start(o, a)?;
        return hear("analyze --vs", o, a);
    }
    analyze_start(o, a)?;
    hear("analyze", o, a)
}
/// `/^\d+(?:\.\d+)?\s*(s|m|h)$/` or `/^\d{4}-\d\d-\d\d/`.
fn is_age_or_time(v: &str) -> bool {
    let b = v.as_bytes();
    if b.len() >= 10 && b[..4].iter().all(u8::is_ascii_digit) && b[4] == b'-' && b[5..7].iter().all(u8::is_ascii_digit) && b[7] == b'-' && b[8..10].iter().all(u8::is_ascii_digit) { return true; }
    let t = v.trim_end_matches(['s', 'm', 'h']);
    if t.len() + 1 != v.len() { return false; }
    let num = t.trim_end();
    let mut parts = num.splitn(2, '.');
    let (i, f) = (parts.next().unwrap_or(""), parts.next());
    !i.is_empty() && i.bytes().all(|c| c.is_ascii_digit()) && f.is_none_or(|f| !f.is_empty() && f.bytes().all(|c| c.is_ascii_digit()))
}

fn level_op(o: &mut Open, a: &Args) -> Result<Out> {
    analyze_start(o, &Args::default())?;
    hear("level", o, a)
}
fn masking_op(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    hear("masking", o, a)
}
fn compare_op(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    if a.has("taste") && a.pos.is_empty() && !a.has("before") && !a.has("runs") && !a.has("since") && !a.has("with") { bail!("togeda compare --taste (a taste check of the project) isn't ported to the Rust CLI yet (see crates/cli/README.md)"); }
    analyze_start(o, a)?;
    hear("compare", o, a)
}
fn match_op(o: &mut Open, a: &Args) -> Result<Out> {
    if std::env::consts::OS != "macos" { bail!("match uses Apple's AUNBandEQ: a Mac only for now"); }
    if a.has("cut") { bail!("togeda match --cut (the AUNBandEQ band on a track) isn't ported to the Rust CLI yet (see crates/cli/README.md)"); }
    if a.pos.is_empty() { bail!("match <project> <reference.wav>"); }
    analyze_start(o, a)?;
    hear("match", o, a)
}
fn ab_op(o: &mut Open, a: &Args) -> Result<Out> {
    o.read_only = true;
    let r = a.pos.first().map(|x| home(x));
    if r.as_ref().is_none_or(|r| r.as_os_str().is_empty() || !r.exists()) { bail!("ab <project> <reference.wav>"); }
    hear("ab", o, a)
}
