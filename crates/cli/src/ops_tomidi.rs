//! `tomidi` (Convert to MIDI, Leo 2026-12-11, recs 1-6 of the audio and voice to MIDI page): audio clips heard as a
//! melody, drums, a beatbox or chords on a new MIDI track after each source track, the audio left as it is. The same
//! hearing as the app's Clip › Convert to MIDI (project::edit::tomidi); drums and beatbox take their hits from
//! togeda-render's `onsets` (daw::media::findHits), as `split --hits` does.
use crate::args::Args;
use crate::hits::{audio_paths, pcm_of, render_json, RATE};
use crate::midi::{grid_of, pitch_name};
use crate::ops_core::{Op, Out};
use crate::project::{song, Open};
use crate::util::*;
use crate::view::*;
use togeda_project::util::plural_s as plural;
use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;
use togeda_project::edit::tomidi::{self, Kind, Opts};

pub fn tomidi(o: &mut Open, a: &Args) -> Result<Out> {
    let kinds: Vec<Kind> = Kind::ALL.into_iter().filter(|k| a.has(k.word())).collect();
    let kind = match kinds.as_slice() {
        [k] => *k,
        [] => bail!("tomidi: --melody, --drums, --beatbox or --chords"),
        _ => bail!("tomidi: one of --melody, --drums, --beatbox, --chords"),
    };
    let mut opts = Opts::new(kind);
    opts.bend = a.has("bend");
    opts.key = !a.has("no-key");
    if let Some(v) = a.str("snap") { opts.grid = if v == "off" { 0.0 } else { grid_of(&v)? }; }
    let pct = |name: &str, dflt: f64| -> Result<f64> {
        match a.str(name) {
            Some(v) => { let x = num_of(&v, name)?; if !(0.0..=100.0).contains(&x) { bail!("--{name}: 0 to 100"); } Ok(x / 100.0) }
            None => Ok(dflt),
        }
    };
    opts.amount = pct("amount", opts.amount)?;
    opts.sensitivity = pct("sensitivity", opts.sensitivity)?;
    if let Some(v) = a.str("shortest") {
        let x = num_of(&v, "shortest")?;
        if !(20.0..=1000.0).contains(&x) { bail!("--shortest: 20 to 1000 ms"); }
        opts.shortest_ms = x;
    }
    let cs = crate::ops_edit::audio_clips_of(o, &a.pos, "tomidi")?.into_iter().filter(|c| c.lane.as_deref().unwrap_or("").is_empty()).collect::<Vec<_>>();
    let sg = song(o);
    let r: Option<(f64, f64)> = if a.has("from") || a.has("to") {
        Some((match a.str("from") { Some(x) => tick(&sg, &x)?, None => 0.0 }, match a.str("to") { Some(x) => tick(&sg, &x)?, None => f64::INFINITY }))
    } else { None };
    let sources = togeda_project::edit::tomidi::sources_of(&sg, &cs, r);
    if sources.is_empty() { bail!("tomidi: no audio inside --from/--to"); }
    let files = audio_paths(o);
    let mut audio: HashMap<String, Vec<Vec<f32>>> = HashMap::new();
    let mut hits: HashMap<String, Vec<f64>> = HashMap::new();
    for c in &cs {
        let Some(b) = c.blob.as_ref() else { continue };
        if audio.contains_key(b) { continue; }
        let path = files.get(b).ok_or_else(|| anyhow!("{}: its audio isn't in Audio Files", c.name))?;
        audio.insert(b.clone(), pcm_of(path)?);
        if kind.needs_hits() {
            let on = render_json(&["onsets", &path.to_string_lossy()])?;
            hits.insert(b.clone(), on["onsets"].as_array().map(|x| x.iter().filter_map(|v| v.as_f64()).collect()).unwrap_or_default());
        }
    }
    let heard = tomidi::hear(&sg, &sources, RATE, |h| audio.get(h).map(|v| v.as_slice()), |h| hits.get(h).map(|v| v.as_slice()), &opts).map_err(|e| anyhow!("{e}"))?;
    drop(sg);
    let mut out = vec![];
    for h in &heard {
        if h.notes.is_empty() { out.push(format!("{}: no notes heard", h.name)); continue; }
        let (track, clip) = o.ed.place_heard(h).map_err(|e| anyhow!("{e}"))?;
        let sg = song(o);
        let tname = sg.tracks.iter().find(|t| t.id == track).map_or(h.name.clone(), |t| t.name.clone());
        let from = sg.tracks.iter().find(|t| t.id == h.from).map_or(String::new(), |t| t.name.clone());
        let n = h.notes.len();
        let said = if h.said.is_empty() { String::new() } else { format!(", {}", h.said) };
        let bend = if h.bend.is_empty() { String::new() } else { format!("; pitch bend, {} points", h.bend.len()) };
        out.push(format!("{tname} ({}{said}): {n} note{} in #{clip}, on a new MIDI track after {from}{bend}", h.role, plural(n)));
        if kind == Kind::Melody {
            let unsure: Vec<String> = h.notes.iter().filter(|m| m.sure < 0.5).map(|m| format!("{} {} ({})", bar(&sg, m.t), pitch_name(m.p), to_fixed(m.sure, 2))).collect();
            if !unsure.is_empty() { out.push(format!("  unsure (check these): {}", unsure.join(", "))); }
            let first: Vec<String> = h.notes.iter().take(16).map(|m| format!("{} {}", bar(&sg, m.t), pitch_name(m.p))).collect();
            out.push(format!("  {}{}", first.join(" · "), if n > 16 { " …" } else { "" }));
        }
    }
    Ok(Out::Text(out.join("\n")))
}

pub const OPS_TOMIDI: &[Op] = &[
    Op { name: "tomidi", usage: "tomidi <project> <#clip|track…> --melody|--drums|--beatbox|--chords [--from <bar> --to <bar>] [--bend] [--no-key] [--snap 1/16|1/8|off] [--amount 0-100] [--sensitivity 0-100] [--shortest 70]", write: true,
        help: "Convert to MIDI: the audio heard as notes on a new MIDI track right after its track (the audio stays). --melody: one voice (singing, humming, a lead, a bass): its notes, velocities from their level, the singer's tuning taken off; --bend keeps slides and vibrato as the pitch bend lane (±2 semitones); notes a little off the key move onto it (the project's scale, else the key the notes say; --no-key keeps them as heard). --drums: each hit named Kick, Snare, Hat, Open Hat, Tom, Cymbal or Perc on General MIDI's keys, velocity from its level. --beatbox: a mouth's hits as Kick, Snare and Hat. --chords: a major or minor chord a beat, held as a bass note and a close triad. Starts move --amount (default 50) of the way to --snap (default 1/16; off keeps them as played); --sensitivity (default 50) keeps quieter notes and splits on softer attacks; --shortest is the shortest melody note in ms. Says how sure the melody's notes are: check the unsure ones by ear", run: tomidi },
];
