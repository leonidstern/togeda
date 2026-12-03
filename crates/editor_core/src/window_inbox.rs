//! Agents and the open window talk (web main.tsx "Agents and the window talk", songFolder.ts inbox, native/services
//! SongFolders.cpp `inbox` / `inboxDone` / `event`): while the window has a project open, `togeda` asks it through the
//! project folder's `.togeda-inbox/` ("<id>.flush": write the project now; "<id>.ask": a question, `selection` or
//! `show`; "<id>.togeda": an agent's new file, which the window brings in and writes itself) and the window answers
//! "<id>.done" ("ok", an error's words, or the ask's JSON). `togeda watch --window` reads the window's live events
//! (the person's edits, comments, play and stop, the bar playing, selection) from `.togeda-events.jsonl`.
//! No window here: crates/app/src/agents.rs reads and answers, the timeline fills in what's selected.
use project::tempo::TempoMap;
use project::PPQ;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const INBOX: &str = ".togeda-inbox";
pub const EVENTS: &str = ".togeda-events.jsonl";

/// What an agent put in the inbox.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind { Flush, Ask, Edit }

#[derive(Clone, Debug, PartialEq)]
pub struct Item { pub id: String, pub kind: Kind, pub path: PathBuf, pub body: String }

/// An inbox id: what `togeda` names its asks (hex, at most 32).
pub fn id_ok(id: &str) -> bool { !id.is_empty() && id.len() <= 32 && id.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) }

/// The asks waiting in the project's folder `dir`, at most 16; an ask's body is a small JSON object (8 KB at most).
pub fn inbox(dir: &Path) -> Vec<Item> {
    let mut out = vec![];
    let Ok(rd) = fs::read_dir(dir.join(INBOX)) else { return out };
    let mut names: Vec<PathBuf> = rd.filter_map(|e| e.ok()).filter(|e| e.file_type().is_ok_and(|t| t.is_file())).map(|e| e.path()).collect();
    names.sort();
    for p in names {
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
        let Some((id, ext)) = name.rsplit_once('.') else { continue };
        // An answer no agent came back for (it stopped waiting): gone after 10 minutes (lean folders rec 6).
        if ext == "done" {
            let old = fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > 600);
            if old { let _ = fs::remove_file(&p); }
            continue;
        }
        let kind = match ext { "flush" => Kind::Flush, "ask" => Kind::Ask, "togeda" => Kind::Edit, _ => continue };
        if !id_ok(id) { continue; }
        let mut body = String::new();
        if kind == Kind::Ask {
            let Ok(b) = fs::read(&p) else { continue };
            if b.len() > 8192 { continue; }
            body = String::from_utf8_lossy(&b).into_owned();
        }
        out.push(Item { id: id.to_string(), kind, path: p.clone(), body });
        if out.len() >= 16 { break; }
    }
    out
}

/// Answers an ask: it goes from the inbox and "<id>.done" holds `answer` (256 KB at most), written in one move.
pub fn done(dir: &Path, id: &str, answer: &str) {
    if !id_ok(id) { return; }
    let b = dir.join(INBOX);
    for ext in ["flush", "togeda", "ask"] { let _ = fs::remove_file(b.join(format!("{id}.{ext}"))); }
    let tmp = b.join(format!("{id}.done.part"));
    let mut end = answer.len().min(256 * 1024);
    while !answer.is_char_boundary(end) { end -= 1; }
    if fs::write(&tmp, &answer[..end]).is_ok() { let _ = fs::rename(&tmp, b.join(format!("{id}.done"))); }
}

/// One live event for `togeda watch --window`: a JSON line with `at` (ms); past 2 MB the file keeps its newest
/// 1 MB from a whole line.
pub fn event(dir: &Path, at_ms: f64, e: &Value) {
    let mut o = serde_json::Map::new();
    o.insert("at".into(), json!(at_ms.round() as i64));
    if let Value::Object(m) = e { for (k, v) in m { o.insert(k.clone(), v.clone()); } }
    let line = Value::Object(o).to_string();
    if line.len() > 16384 { return; }
    let f = dir.join(EVENTS);
    if fs::metadata(&f).is_ok_and(|m| m.len() > 2 * 1024 * 1024) && let Ok(all) = fs::read(&f) {
        let from = all.len() - 1024 * 1024;
        let keep = all[from..].iter().position(|&b| b == b'\n').map_or(&[][..], |i| &all[from + i + 1..]);
        let _ = fs::write(&f, keep);
    }
    if let Ok(mut w) = fs::OpenOptions::new().create(true).append(true).open(&f) { let _ = writeln!(w, "{line}"); }
}

/// "17.1.1": bar, beat and sixteenth (main.tsx `barText`).
pub fn bar_text(map: &TempoMap, tick: f64) -> String {
    let t = tick.max(0.0);
    let bar = (map.bar_at(t) + 1e-9).floor();
    let into = (t - map.tick_of_bar(bar)).max(0.0);
    let bt = map.beat_ticks_at(t);
    let beat = (into / bt + 1e-9).floor();
    let six = ((into - beat * bt) / (PPQ / 4.0) + 1e-9).floor();
    format!("{}.{}.{}", bar as i64 + 1, beat as i64 + 1, six as i64 + 1)
}

/// A question the window answers.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Selection,
    /// `togeda show <bars> [--track] [--play]`: from and to as typed ("17", "25.3").
    Show { from: String, to: Option<String>, track: Option<String>, play: bool },
    Other(String),
}

pub fn parse_ask(body: &str) -> Result<Ask, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| "the ask isn't JSON".to_string())?;
    let text = |k: &str| match v.get(k) { Some(Value::String(s)) => Some(s.clone()), Some(Value::Number(n)) => Some(n.to_string()), _ => None };
    match v.get("op").and_then(Value::as_str) {
        Some("selection") => Ok(Ask::Selection),
        Some("show") => Ok(Ask::Show { from: text("from").unwrap_or_else(|| "1".into()), to: text("to"), track: text("track"), play: v.get("play").is_some_and(|p| p.as_bool() == Some(true)) }),
        o => Ok(Ask::Other(o.map_or_else(|| "undefined".into(), str::to_string))),
    }
}

/// The bars `show` points at (ticks): from the start of bar `from` to the start of bar `to`, or one bar.
pub fn show_span(map: &TempoMap, from: &str, to: Option<&str>) -> (f64, f64) {
    let bar = |x: &str| (x.split('.').next().and_then(|b| b.trim().parse::<f64>().ok()).unwrap_or(1.0) - 1.0).max(0.0).floor();
    let s = map.tick_of_bar(bar(from));
    let e = match to { Some(t) => map.tick_of_bar(bar(t)), None => s + map.ticks_per_bar_at(s) };
    (s, e)
}

/// One selected clip, for `togeda selection`.
#[derive(Clone, Debug, PartialEq)]
pub struct PickedClip { pub id: String, pub name: String, pub track: String, pub from: f64, pub to: f64 }

/// What the person has selected (main.tsx `selectionNow`): track names, selected time, clips, notes, the playhead.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picked {
    pub tracks: Vec<String>,
    /// Ticks and track names.
    pub range: Option<(f64, f64, Vec<String>)>,
    pub clips: Vec<PickedClip>,
    /// A MIDI clip's id and its selected notes (pitch, tick in the clip's source); count may pass the list's 512.
    pub notes: Option<(String, usize, Vec<Value>)>,
    pub playhead: f64,
    pub playing: bool,
}

impl Picked {
    pub fn to_json(&self, map: &TempoMap) -> Value {
        let b = |t: f64| bar_text(map, t);
        json!({
            "tracks": self.tracks,
            "range": self.range.as_ref().map(|(s, e, t)| json!({ "from": b(*s), "to": b(*e), "tracks": t })),
            "clips": self.clips.iter().take(256).map(|c| json!({ "id": c.id, "name": c.name, "track": c.track, "from": b(c.from), "to": b(c.to) })).collect::<Vec<_>>(),
            "notes": self.notes.as_ref().map(|(c, n, l)| json!({ "clip": c, "count": n, "notes": l.iter().take(512).collect::<Vec<_>>() })),
            "playhead": b(self.playhead),
            "playing": self.playing,
        })
    }
}

/// What the window looks at four times a second for `watch --window`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Glance {
    /// The person's own edits to the project (their peer's op count) and Undo's name for the newest.
    pub edits: u64,
    pub undo: Option<String>,
    /// The person's own comments and replies.
    pub comments: usize,
    pub playing: bool,
    /// The bar playing, or where the playhead stands ("17").
    pub bar: String,
    /// Something that changes when the selection does.
    pub sel_key: String,
    /// What `select` says: track names, selected time ("17.1.1", "25.1.1"), clip and note counts.
    pub tracks: Vec<String>,
    pub range: Option<(String, String)>,
    pub clips: usize,
    pub notes: usize,
}

/// The events since the last glance (main.tsx's 250 ms watcher): an edit or a comment once a burst (400 ms quiet), play
/// and stop, each new bar while playing, a new selection.
#[derive(Default)]
pub struct Watch { last: Option<Glance>, edit_due: Option<(f64, String)>, comment_due: Option<f64> }

impl Watch {
    pub fn step(&mut self, g: &Glance, now_ms: f64) -> Vec<Value> {
        let mut out = vec![];
        let Some(last) = self.last.replace(g.clone()) else { return out };
        if g.edits != last.edits { self.edit_due = Some((now_ms + 400.0, g.undo.clone().unwrap_or_else(|| "edit".into()))); }
        if let Some((due, what)) = self.edit_due.clone() && now_ms >= due { out.push(json!({ "t": "edit", "what": what })); self.edit_due = None; }
        if g.comments != last.comments { self.comment_due = Some(now_ms + 400.0); }
        if self.comment_due.is_some_and(|d| now_ms >= d) { out.push(json!({ "t": "comment" })); self.comment_due = None; }
        if g.playing != last.playing { out.push(json!({ "t": if g.playing { "play" } else { "stop" }, "bar": g.bar })); }
        else if g.playing && g.bar != last.bar { out.push(json!({ "t": "position", "bar": g.bar })); }
        if g.sel_key != last.sel_key {
            out.push(json!({ "t": "select", "tracks": g.tracks, "range": g.range.as_ref().map(|(a, b)| json!({ "from": a, "to": b })), "clips": g.clips, "notes": g.notes }));
        }
        out
    }
}

/// Where an agent's newest run changed things (its cursor, main.tsx `placeAgent`): the start of its first place on a
/// track's clips, else of any place.
pub fn cursor_of(places: &[crate::agent_places::EditPlace]) -> Option<(f64, String)> {
    let first = |w: bool| places.iter().filter(|p| p.whole == w).min_by(|a, b| a.s.total_cmp(&b.s));
    first(false).or_else(|| first(true)).map(|p| (p.s, p.track.clone()))
}

/// How long an agent's cursor shows after its last run came in (songMerge.ts QUIET_MS).
pub const CURSOR_MS: f64 = 2.0 * 60_000.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> TempoMap { TempoMap::new(120.0, &[], 48000.0, (4, 4), &[]) }

    #[test]
    fn inbox_lists_answers_and_skips_strangers() {
        let d = tempfile::tempdir().unwrap();
        let b = d.path().join(INBOX);
        fs::create_dir_all(&b).unwrap();
        fs::write(b.join("ab12.flush"), "").unwrap();
        fs::write(b.join("cd34.ask"), r#"{"op":"selection"}"#).unwrap();
        fs::write(b.join("ef56.togeda"), "x").unwrap();
        fs::write(b.join("ef57.part"), "").unwrap();
        fs::write(b.join("NOTHEX.ask"), "{}").unwrap();
        fs::write(b.join("aa.ask"), "x".repeat(9000)).unwrap();
        let items = inbox(d.path());
        assert_eq!(items.iter().map(|i| (i.id.as_str(), i.kind.clone())).collect::<Vec<_>>(), vec![("ab12", Kind::Flush), ("cd34", Kind::Ask), ("ef56", Kind::Edit)]);
        assert_eq!(items[1].body, r#"{"op":"selection"}"#);
        done(d.path(), "cd34", "{\"x\":1}");
        assert!(!b.join("cd34.ask").exists());
        assert_eq!(fs::read_to_string(b.join("cd34.done")).unwrap(), "{\"x\":1}");
        done(d.path(), "../x", "no");
        assert!(!d.path().join("x.done").exists());
    }

    #[test]
    fn an_answer_nobody_came_back_for_goes_after_ten_minutes() {
        let d = tempfile::tempdir().unwrap();
        let b = d.path().join(INBOX);
        fs::create_dir_all(&b).unwrap();
        fs::write(b.join("ab12.done"), "ok").unwrap();
        fs::write(b.join("cd34.done"), "ok").unwrap();
        fs::File::options().write(true).open(b.join("ab12.done")).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(700)).unwrap();
        assert!(inbox(d.path()).is_empty());
        assert!(!b.join("ab12.done").exists(), "old: gone");
        assert!(b.join("cd34.done").exists(), "new: an agent may still read it");
    }

    #[test]
    fn events_are_lines_with_their_time() {
        let d = tempfile::tempdir().unwrap();
        event(d.path(), 1000.4, &json!({ "t": "play", "bar": "3" }));
        event(d.path(), 2000.0, &json!({ "t": "stop", "bar": "4" }));
        let text = fs::read_to_string(d.path().join(EVENTS)).unwrap();
        // Compared as values: key order depends on serde_json's `preserve_order`, which other crates turn on.
        let lines: Vec<serde_json::Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert!(text.ends_with('\n'));
        assert_eq!(lines, vec![json!({"at":1000,"bar":"3","t":"play"}), json!({"at":2000,"bar":"4","t":"stop"})]);
    }

    #[test]
    fn bars_read_as_the_cli_writes_them() {
        let m = map();
        assert_eq!(bar_text(&m, 0.0), "1.1.1");
        assert_eq!(bar_text(&m, PPQ * 4.0 * 16.0 + PPQ * 2.0 + PPQ / 4.0), "17.3.2");
        assert_eq!(show_span(&m, "17", Some("25")), (PPQ * 64.0, PPQ * 96.0));
        assert_eq!(show_span(&m, "3.2", None), (PPQ * 8.0, PPQ * 12.0));
        assert_eq!(parse_ask(r#"{"op":"show","from":"17","to":null,"track":"Bass","play":true}"#).unwrap(),
            Ask::Show { from: "17".into(), to: None, track: Some("Bass".into()), play: true });
        assert_eq!(parse_ask(r#"{"op":"dance"}"#).unwrap(), Ask::Other("dance".into()));
    }

    #[test]
    fn selection_reads_like_the_old_window() {
        let p = Picked { tracks: vec!["Bass".into()], range: Some((0.0, PPQ * 8.0, vec!["Bass".into()])),
            clips: vec![PickedClip { id: "c1".into(), name: "Riff".into(), track: "Bass".into(), from: 0.0, to: PPQ * 4.0 }], notes: None, playhead: PPQ * 4.0, playing: false };
        let v = p.to_json(&map());
        assert_eq!(v, serde_json::from_str::<serde_json::Value>(r#"{"clips":[{"from":"1.1.1","id":"c1","name":"Riff","to":"2.1.1","track":"Bass"}],"notes":null,"playhead":"2.1.1","playing":false,"range":{"from":"1.1.1","to":"3.1.1","tracks":["Bass"]},"tracks":["Bass"]}"#).unwrap());
    }

    #[test]
    fn watch_says_each_change_once() {
        let mut w = Watch::default();
        let mut g = Glance { bar: "1".into(), ..Default::default() };
        assert!(w.step(&g, 0.0).is_empty(), "the first look is the start");
        g.edits = 3; g.undo = Some("Split".into());
        assert!(w.step(&g, 250.0).is_empty(), "an edit waits for its burst to end");
        g.edits = 5; g.undo = Some("Move".into());
        assert!(w.step(&g, 500.0).is_empty());
        assert_eq!(w.step(&g, 950.0), vec![json!({ "t": "edit", "what": "Move" })]);
        g.playing = true;
        assert_eq!(w.step(&g, 1200.0), vec![json!({ "t": "play", "bar": "1" })]);
        g.bar = "2".into();
        assert_eq!(w.step(&g, 1450.0), vec![json!({ "t": "position", "bar": "2" })]);
        g.sel_key = "a".into(); g.clips = 2; g.playing = false;
        let ev = w.step(&g, 1700.0);
        assert_eq!(ev[0], json!({ "t": "stop", "bar": "2" }));
        assert_eq!(ev[1], json!({ "t": "select", "tracks": [], "range": null, "clips": 2, "notes": 0 }));
        g.comments = 1;
        w.step(&g, 1950.0);
        assert_eq!(w.step(&g, 2400.0), vec![json!({ "t": "comment" })]);
    }

    #[test]
    fn cursor_goes_where_the_music_changed() {
        use crate::agent_places::EditPlace;
        let p = |t: &str, s: f64, whole: bool| EditPlace { track: t.into(), s, e: s + 1.0, whole };
        assert_eq!(cursor_of(&[p("a", 50.0, true), p("b", 90.0, false), p("c", 70.0, false)]), Some((70.0, "c".into())));
        assert_eq!(cursor_of(&[p("a", 50.0, true)]), Some((50.0, "a".into())));
        assert_eq!(cursor_of(&[]), None);
    }
}
