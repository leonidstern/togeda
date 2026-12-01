//! Comment pins (web collab.ts `tickOf`, `stepThread`, `selectFor`; ui/Collab.tsx `placeOf`): every comment with a
//! place in the project, in timeline order, with the track or ruler it sits on and the author's color. Next and
//! Previous Comment step through the open ones. No window, no drawing.
use project::types::Thread;
use project::{Song, PPQ};
use serde_json::Value;

/// A comment with a place: its dot's track (None: on the ruler), its start and end (ticks), who wrote it and where
/// it is in words.
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub thread: String,
    pub track: Option<String>,
    pub tick: f64,
    pub end: Option<f64>,
    /// The clip a comment on a clip points at.
    pub clip: Option<String>,
    pub author: String,
    pub resolved: bool,
    pub place: String,
}

/// What Next and Previous Comment select: the clip, or time on tracks, or nothing (a point).
#[derive(Clone, Debug, PartialEq)]
pub enum Pick { Nothing, Clip(String), Range { s: f64, e: f64, tracks: Vec<String> } }

fn bar_of(song: &Song, tick: f64) -> i64 {
    (tick / PPQ / song.sig.0.max(1) as f64).floor() as i64 + 1
}

fn track_name<'a>(song: &'a Song, id: &str) -> Option<&'a str> {
    song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == id).map(|t| t.name.as_str())
}

/// A pin's place in words: "Bass, bar 17", "Bass, bars 17 to 19"; without a track "Bar 17".
pub fn place_text(song: &Song, track: Option<&str>, tick: f64, end: Option<f64>) -> String {
    let (a, b) = (bar_of(song, tick), end.map(|e| bar_of(song, e)).unwrap_or(0));
    match (track.and_then(|t| track_name(song, t)), b > a) {
        (Some(n), false) => format!("{n}, bar {a}"),
        (Some(n), true) => format!("{n}, bars {a} to {b}"),
        (None, false) => format!("Bar {a}"),
        (None, true) => format!("Bars {a} to {b}"),
    }
}

/// The pin of one comment, or None for a comment on the whole project (and an ask's thread, which its Chat entry lists).
pub fn pin_of(song: &Song, t: &Thread) -> Option<Pin> {
    if t.extra.get("askedIn").is_some_and(|v| !v.is_null()) { return None; }
    let a = &t.anchor;
    let num = |k: &str| a.get(k).and_then(Value::as_f64);
    let (track, tick, end, clip) = match a.get("k").and_then(Value::as_str)? {
        "time" => (a.get("track").and_then(Value::as_str).map(str::to_string), num("s")?, num("e"), None),
        "clip" => {
            let id = a.get("clip").and_then(Value::as_str)?;
            match song.clips.iter().find(|c| c.id == id) {
                Some(c) => {
                    let s = c.span.s + num("dt").unwrap_or(0.0);
                    (Some(c.span.t.clone()), s, num("dl").map(|l| s + l), Some(id.to_string()))
                }
                // A deleted clip keeps no place we can find: it stays in the Chat only.
                None => return None,
            }
        }
        _ => return None,
    };
    let place = place_text(song, track.as_deref(), tick, end);
    Some(Pin { thread: t.id.clone(), track, tick, end, clip, author: t.author.clone(), resolved: t.resolved.is_some(), place })
}

/// Every pin in timeline order (a tie keeps the order the comments were made in).
pub fn pins(song: &Song, threads: &[Thread]) -> Vec<Pin> {
    let mut v: Vec<Pin> = threads.iter().filter_map(|t| pin_of(song, t)).collect();
    v.sort_by(|a, b| a.tick.partial_cmp(&b.tick).unwrap_or(std::cmp::Ordering::Equal));
    v
}

/// The pin Go to Next (`forward`) or Previous Comment lands on, as an index into `pins`. From the open comment it
/// steps to the next open one; with none open, from `at` (the playhead, ticks). Resolved comments are skipped.
pub fn step(pins: &[Pin], open: Option<&str>, at: f64, forward: bool) -> Result<usize, &'static str> {
    let list: Vec<usize> = (0..pins.len()).filter(|&i| !pins[i].resolved).collect();
    if list.is_empty() {
        return Err(if pins.is_empty() { "No comments yet." } else { "No more comments." });
    }
    let cur = open.and_then(|id| list.iter().position(|&i| pins[i].thread == id));
    let i: i64 = match cur {
        Some(c) => c as i64 + if forward { 1 } else { -1 },
        None if forward => list.iter().position(|&i| pins[i].tick > at).map_or(list.len() as i64, |p| p as i64),
        None => list.iter().filter(|&&i| pins[i].tick < at).count() as i64 - 1,
    };
    if i < 0 || i >= list.len() as i64 {
        return Err(if forward { "That was the last comment." } else { "That was the first comment." });
    }
    Ok(list[i as usize])
}

/// What a pin selects (web `selectFor`): its clip, or its bars on its track (every track when it has none); a point
/// selects nothing.
pub fn pick(song: &Song, p: &Pin) -> Pick {
    if let Some(c) = &p.clip { return Pick::Clip(c.clone()); }
    match p.end {
        Some(e) if e > p.tick => {
            let own = p.track.as_ref().filter(|t| song.tracks.iter().any(|x| &x.id == *t));
            let tracks = match own { Some(t) => vec![t.clone()], None => song.tracks.iter().map(|t| t.id.clone()).collect() };
            Pick::Range { s: p.tick, e, tracks }
        }
        _ => Pick::Nothing,
    }
}

/// The author's color: an index into `project::PALETTE`, the same for the same name everywhere.
pub fn person_color(author: &str) -> usize {
    let h = author.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    h as usize % project::PALETTE.len()
}

/// The letter on an author's avatar ("Anna" and "agent:claude" give A and C).
pub fn initial(author: &str) -> String {
    let n = author.strip_prefix("agent:").unwrap_or(author);
    n.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn project() -> (tempfile::TempDir, crate::edit::EditDoc) {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        (dir, crate::edit::EditDoc::open(&file, "Anna").unwrap())
    }

    #[test]
    fn pins_come_in_timeline_order_with_places() {
        let (_d, mut doc) = project();
        let song = doc.song();
        let t = song.tracks[0].clone();
        let bar = |n: f64| n * 4.0 * PPQ;
        doc.ed.add_comment(&json!({"k":"time","s":bar(16.0),"e":null,"track":t.id}), "late", &[], None);
        doc.ed.add_comment(&json!({"k":"time","s":bar(2.0),"e":bar(4.0),"track":null}), "ruler", &[], None);
        doc.ed.add_comment(&json!({"k":"song"}), "whole", &[], None);
        let song = doc.ed.song();
        let v = pins(&song, &doc.ed.threads());
        assert_eq!(v.len(), 2, "the whole-project comment has no pin");
        assert_eq!(v[0].track, None);
        assert_eq!(v[0].place, "Bars 3 to 5");
        assert_eq!(v[1].place, format!("{}, bar 17", t.name));
        assert_eq!(v[1].author, "Anna");
    }

    #[test]
    fn next_and_previous_step_through_open_pins() {
        let mk = |id: &str, tick: f64, resolved: bool| Pin { thread: id.into(), track: None, tick, end: None, clip: None, author: "A".into(), resolved, place: String::new() };
        let v = vec![mk("a", 10.0, false), mk("b", 20.0, true), mk("c", 30.0, false)];
        assert_eq!(step(&v, None, 0.0, true), Ok(0));
        assert_eq!(step(&v, None, 10.0, true), Ok(2), "from the playhead: the next one after it, resolved skipped");
        assert_eq!(step(&v, None, 40.0, false), Ok(2));
        assert_eq!(step(&v, Some("a"), 0.0, true), Ok(2));
        assert_eq!(step(&v, Some("c"), 0.0, false), Ok(0));
        assert_eq!(step(&v, Some("c"), 0.0, true), Err("That was the last comment."));
        assert_eq!(step(&v, Some("a"), 0.0, false), Err("That was the first comment."));
        assert_eq!(step(&v, None, 5.0, false), Err("That was the first comment."));
        assert_eq!(step(&[], None, 0.0, true), Err("No comments yet."));
        assert_eq!(step(&[mk("x", 1.0, true)], None, 0.0, true), Err("No more comments."));
    }

    #[test]
    fn a_range_selects_its_bars_on_its_track_and_a_point_nothing() {
        let (_d, doc) = project();
        let song = doc.song();
        let id = song.tracks[0].id.clone();
        let p = Pin { thread: "t".into(), track: Some(id.clone()), tick: 100.0, end: Some(900.0), clip: None, author: "A".into(), resolved: false, place: String::new() };
        assert_eq!(pick(&song, &p), Pick::Range { s: 100.0, e: 900.0, tracks: vec![id.clone()] });
        let none = Pin { track: None, ..p.clone() };
        match pick(&song, &none) { Pick::Range { tracks, .. } => assert_eq!(tracks.len(), song.tracks.len()), x => panic!("{x:?}") }
        assert_eq!(pick(&song, &Pin { end: None, ..p.clone() }), Pick::Nothing);
        assert_eq!(pick(&song, &Pin { clip: Some("c1".into()), ..p }), Pick::Clip("c1".into()));
    }

    #[test]
    fn a_clip_comment_follows_its_clip() {
        let (_d, mut doc) = project();
        let song = doc.song();
        let c = song.clips[0].clone();
        doc.ed.add_comment(&json!({"k":"clip","clip":c.id,"dt":960.0}), "hm", &[], None);
        doc.ed.add_comment(&json!({"k":"clip","clip":"gone","dt":0.0}), "gone", &[], None);
        let v = pins(&doc.ed.song(), &doc.ed.threads());
        assert_eq!(v.len(), 1, "a deleted clip has no pin");
        assert_eq!(v[0].tick, c.span.s + 960.0);
        assert_eq!(v[0].track.as_deref(), Some(c.span.t.as_str()));
        assert_eq!(v[0].clip.as_deref(), Some(c.id.as_str()));
    }

    #[test]
    fn people_have_a_stable_color_and_a_letter() {
        assert_eq!(person_color("Anna"), person_color("Anna"));
        assert!(person_color("Ben") < project::PALETTE.len());
        assert_eq!(initial("agent:claude"), "C");
        assert_eq!(initial("anna"), "A");
    }
}
