//! Session View for VoiceOver (the old Session.tsx had roles and `aria-pressed` on every control): from the layout the
//! painter draws, the controls a person can use as invisible, named elements over them: column heads, clip slots
//! (Click launches), scenes, Stop buttons, and each strip's Mute, Solo, Record Enable, volume, pan, sends, Input,
//! Output and level. Plain data (`spots`), so a test reads what a project offers without a screen.
use super::layout::{strip_parts, Hit, Layout, Part, R};
use super::paint::Frame;
use crate::kit::access::{Kind, Spot};
use crate::kit::access::{pan_words, vol_words};
use crate::mixer::values::{return_letter, send_to_knob, VOL_MAX, VOL_MIN};

/// What an accessible control does: the click of its painted part, or (sliders) a step.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Head(usize), Slot(usize, usize), Scene(usize), Stop(usize), StopAll,
    /// A strip's part: the strip's column (None: Main), compact, its rectangle and the part's.
    Strip { c: Option<usize>, compact: bool, strip: R, part: Part, b: R },
}

fn rect(r: R) -> (f32, f32, f32, f32) { (r.x, r.y, r.w, r.h) }
fn overlaps(a: R, b: R) -> bool { a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h }

/// Every control in view, in paint order. A control scrolled out of its region is left out.
pub fn spots(f: &Frame, l: &Layout) -> Vec<(Spot, Act)> {
    let mut v = vec![];
    for it in &l.items {
        if l.region(it.region).is_some_and(|g| !overlaps(g, it.r)) { continue; }
        let col = |c: usize| f.cols.get(c);
        match &it.hit {
            Hit::Head(c) => if let Some(k) = col(*c) { v.push((Spot::new(format!("session-head-{}", k.id), k.name.clone(), Kind::Button, rect(it.r)), Act::Head(*c))); },
            Hit::Slot(c, Some(si)) => if let Some(k) = col(*c) {
                let label = match f.clips.get(&(*c, *si)) {
                    Some(clip) => format!("{} on {}, scene {}", clip.name, k.name, si + 1),
                    None => format!("Empty slot on {}, scene {}", k.name, si + 1),
                };
                v.push((Spot::new(format!("session-slot-{}-{}", k.id, si), label, Kind::Button, rect(it.r)), Act::Slot(*c, *si)));
            },
            Hit::Scene(i) => {
                let name = f.scenes.get(*i).filter(|n| !n.is_empty()).map_or(String::new(), |n| format!(" {n}"));
                v.push((Spot::new(format!("session-scene-{i}"), format!("Launch scene {}{name}", i + 1), Kind::Button, rect(it.r)), Act::Scene(*i)));
            }
            Hit::Stop(c) => if let Some(k) = col(*c) { v.push((Spot::new(format!("session-stop-{}", k.id), format!("Stop clips on {}", k.name), Kind::Button, rect(it.r)), Act::Stop(*c))); },
            Hit::StopAll => v.push((Spot::new("session-stop-all", "Stop all clips", Kind::Button, rect(it.r)), Act::StopAll)),
            Hit::Strip(c, compact) => strip(&mut v, f, *c, *compact, it.r, l.region(it.region)),
            _ => {}
        }
    }
    v
}

/// A strip's controls; with its region, only those wholly in it: a track's strip scrolled half under the returns'
/// shows its left part only (monkey 2026-12-04: Gtr 1's input read as overlapping a return's output).
fn strip(v: &mut Vec<(Spot, Act)>, f: &Frame, c: Option<usize>, compact: bool, r: R, region: Option<R>) {
    let col = c.and_then(|c| f.cols.get(c));
    if c.is_some() && col.is_none() { return; }
    let (id, name) = col.map_or(("main", "Main".to_string()), |k| (k.id.as_str(), k.name.clone()));
    let vol = col.map_or(f.main_volume, |k| k.volume);
    for (b, part) in strip_parts(r, &super::paint::spec(col, f.returns.len(), compact, f.sends_scroll)) {
        let slider = |what: &str, text: String, now: f64, min: f64, max: f64| (format!("{name} {what}"), Kind::Slider { text, now, min, max });
        let made = match &part {
            Part::Activator => col.map(|k| (format!("Mute {name}"), Kind::Toggle(k.mute))),
            Part::Solo if f.cue_mode => Some((format!("Cue {name}"), Kind::Toggle(f.cue.contains(id)))),
            Part::Solo => Some((format!("Solo {name}"), Kind::Toggle(f.solo.contains(id)))),
            Part::CueSwitch => Some(("Cue mode: S cues tracks".to_string(), Kind::Toggle(f.cue_mode))),
            Part::CueVol => Some(slider("cue volume", vol_words(f.cue_db), f.cue_db, VOL_MIN, VOL_MAX)),
            Part::Arm => Some((format!("Record Enable {name}"), Kind::Toggle(f.armed.as_deref() == Some(id)))),
            Part::Mono => Some(("Mono".to_string(), Kind::Toggle(f.mono))),
            Part::Bypass => Some(("Bypass".to_string(), Kind::Toggle(f.bypass))),
            Part::Volume => Some(slider("volume", vol_words(vol), vol, VOL_MIN, VOL_MAX)),
            Part::Pan => col.map(|k| slider("pan", pan_words(k.pan), k.pan, -1.0, 1.0)),
            Part::Send(i) => col.and_then(|k| k.sends.get(*i)).map(|(db, _)| slider(&format!("send {}", return_letter(*i)), vol_words(*db), send_to_knob(*db), 0.0, 1.0)),
            Part::SendPre(i) => col.and_then(|k| k.sends.get(*i)).map(|(_, pre)| (format!("{name} send {} pre-fader", return_letter(*i)), Kind::Toggle(*pre))),
            Part::Input => col.map(|k| match (k.midi, &k.instrument) {
                (true, Some((_, i))) => (format!("{name} instrument: {i}"), Kind::Button),
                (true, None) => (format!("Add an instrument to {name}"), Kind::Button),
                _ => (format!("{name} input: {}", k.input), Kind::Button),
            }),
            Part::Output => col.map(|k| (format!("{name} output: {}", k.output), Kind::Button)),
            Part::Fader => Some((format!("{name} level"), Kind::Meter(f.peaks.get(id).map_or("off".into(), |t| format!("peak {t} dB"))))),
            Part::Notes => Some((format!("{name} notes"), Kind::Meter(if f.notes_on.get(&c.unwrap_or(usize::MAX)).is_some_and(|v| !v.is_empty()) { "playing".into() } else { "silent".into() }))),
            Part::Channel => Some((format!("{name} MIDI channel: 1"), Kind::Button)),
            Part::LastNote => Some((format!("{name} last note"), Kind::Meter(f.last_note.get(&c.unwrap_or(usize::MAX)).map_or("none".into(), |(p, v)| format!("{} velocity {v}", editor_core::roll::layout::note_name(*p)))))),
            Part::Peak | Part::Name | Part::Sends => None,
        };
        // The volume box is the slider in both layouts; the Fader part is the level meter (its drawing is the fader and meter).
        if let Some(g) = region && !(b.x >= g.x - 0.5 && b.y >= g.y - 0.5 && b.x + b.w <= g.x + g.w + 0.5 && b.y + b.h <= g.y + g.h + 0.5) { continue; }
        if let Some((label, kind)) = made {
            let key = format!("session-{}-{id}", format!("{part:?}").to_lowercase());
            v.push((Spot::new(key, label, kind, rect(b)), Act::Strip { c, compact, strip: r, part, b }));
        }
    }
}
