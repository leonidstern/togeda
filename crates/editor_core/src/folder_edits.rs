//! Edits from the project's folder while it plays (web songMerge.ts `editLabel`, `structural`; main.tsx `onNextBar`,
//! live agent edits 2): an agent's run saved to the `.togeda` goes in at the next bar line while playing, or at the next
//! section's start when it moves things (tempo, signature, sections, tracks, clip places), so it never lands mid-bar or
//! makes a jump; a loop's end counts as its start. Stopped, it goes in at once. The info bar names it and where it
//! lands: "Claude: Bass −6 dB, from bar 17". No window here: the watcher (crates/app/src/agents.rs) waits and imports.
use anyhow::{anyhow, Result};
use loro::{LoroDoc, ID};
use project::edit::{Editor, Env};
use project::tempo::TempoMap;
use project::types::Song;

/// What a file holds that the open doc doesn't.
#[derive(Clone, Debug, PartialEq)]
pub struct News {
    /// "Claude: Bass −6 dB" (one run), "Claude: 3 edits", or "An edit to the project file".
    pub label: String,
    /// It moves where things are: it waits for a section's start.
    pub structural: bool,
}

/// The file's song (`song.loro` bytes) against the open doc: None when it holds nothing new.
pub fn news(doc: &LoroDoc, song: &Song, file_song: &[u8]) -> Result<Option<News>> {
    let before = doc.oplog_vv();
    let f = doc.fork();
    f.import(file_song).map_err(|e| anyhow!("song.loro: {e}"))?;
    if f.oplog_vv() == before { return Ok(None); }
    let mut messages: Vec<String> = vec![];
    for (peer, end) in f.oplog_vv().iter() {
        let mut counter = before.get(peer).copied().unwrap_or(0);
        while counter < *end {
            let Some(m) = f.get_change(ID::new(*peer, counter)) else { break };
            let next = m.id.counter + m.len as i32;
            if next <= counter { break; }
            counter = next;
            if let Some(msg) = m.message.as_deref() && !messages.iter().any(|x| x == msg) { messages.push(msg.to_string()); }
        }
    }
    let after = Editor::new(f, None, "peek", Env::real()).song();
    Ok(Some(News { label: label(&messages, Some(&after)), structural: structural(song, &after) }))
}

/// What the open project's file holds that its doc doesn't (read from disk; nothing is imported), with the file as it
/// was read: a waiting edit imports exactly that revision (`EditDoc::bring_in_parts`), so a later save can't ride in
/// on an earlier edit's landing.
pub fn news_in_file(ed: &crate::edit::EditDoc) -> Result<Option<(News, project::Parts)>> {
    let parts = project::read_parts(&ed.path)?;
    Ok(news(&ed.ed.doc, &ed.song(), &parts.song)?.map(|n| (n, parts)))
}

/// Where playback is, for an edit waiting for its bar: the tempo map, the playhead (ticks), the sections' starts and
/// this person's loop (ticks) when it is on.
#[derive(Clone, Debug)]
pub struct Playing { pub map: TempoMap, pub now: f64, pub sections: Vec<f64>, pub looped: Option<(f64, f64)> }

/// Whose and what (web `editLabel`): "Claude: Bass −6 dB" for one run, else "Claude: 3 edits". Never the command line
/// itself (Leo 2026-12-08, "less spam like this pls" on a toast with a MIDI clip's notes as JSON): the run's short line
/// from `agent_say`, no flags, no notes, no comment id; names from the song as it is after the edit.
pub fn label(messages: &[String], song: Option<&Song>) -> String {
    let runs: Vec<(&str, &str)> = messages.iter().filter_map(|m| {
        let (by, what) = m.split_once(": ")?;
        let ok = !by.is_empty() && by.chars().count() <= 40 && by.chars().all(|c| c.is_alphanumeric() || " _.'-".contains(c));
        (ok && !what.is_empty()).then_some((by, what))
    }).collect();
    let Some(&(by, what)) = runs.first() else { return GENERIC.into() };
    let by = cap(by);
    if runs.len() > 1 { return format!("{by}: {} edits", runs.len()); }
    let w = project::edit::agent_edits::readable(project::edit::agent_edits::thread_of(what).0);
    // "mix Bass --volume -6" reads as a fader: "Bass −6 dB".
    if let Some(rest) = w.strip_prefix("mix ") && let Some((track, db)) = rest.rsplit_once(" --volume ")
        && !track.contains(" --") && db.parse::<f64>().is_ok() { return format!("{by}: {track} {} dB", db.replacen('-', "−", 1)); }
    let say = crate::agent_say::say_edit(&w, song).say;
    if say.is_empty() { format!("{by}: an edit") } else { format!("{by}: {say}") }
}

/// The label of a file edit no agent named.
pub const GENERIC: &str = "An edit to the project file";

/// The line said once a file edit is in: "Claude: New MIDI clip Chords on Keys at bar 1, 22 bars."
pub fn brought_line(label: &str) -> String {
    if label == GENERIC { "Brought in an edit from the project's folder.".into() } else { format!("{label}.") }
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Whether the new song moves where things are: tempo, signature, sections, tracks added, removed or moved, clips
/// placed, moved or removed. Levels, plug-ins and notes don't.
pub fn structural(a: &Song, b: &Song) -> bool {
    if a.bpm != b.bpm || a.sig != b.sig || a.tempo_points != b.tempo_points || a.sig_changes != b.sig_changes { return true; }
    let marks = |s: &Song| s.markers.iter().map(|m| (m.id.clone(), m.tick)).collect::<Vec<_>>();
    if marks(a) != marks(b) { return true; }
    let tracks = |s: &Song| s.tracks.iter().chain(&s.returns).map(|t| (t.id.clone(), t.parent.clone())).collect::<Vec<_>>();
    if tracks(a) != tracks(b) { return true; }
    let clips = |s: &Song| { let mut v: Vec<_> = s.clips.iter().map(|c| (c.id.clone(), c.span.t.clone(), c.span.s, c.span.o, c.span.n, c.lane.clone())).collect(); v.sort_by(|x, y| x.0.cmp(&y.0)); v };
    clips(a) != clips(b)
}

/// Where a queued edit lands while playing (ticks), the bar it shows (1-based), and whether it waits for the loop to
/// wrap: the next bar line after `now`, or the next section's start for a structural one; when that is past the
/// loop's end, the loop's start.
pub fn landing(map: &TempoMap, now: f64, structural: bool, sections: &[f64], looped: Option<(f64, f64)>) -> (f64, u32, bool) {
    let mut target = map.tick_of_bar((map.bar_at(now) + 1e-9).floor() + 1.0);
    if structural && let Some(s) = sections.iter().copied().filter(|t| *t > now).fold(None, |m: Option<f64>, t| Some(m.map_or(t, |m| m.min(t)))) { target = s; }
    let wraps = looped.is_some_and(|(s, e)| e > s && now < e && target >= e);
    if wraps { target = looped.unwrap().0; }
    let bar = (map.bar_at(target) + 1e-9).floor() as u32 + 1;
    (target, bar, wraps)
}

/// Whether the playhead reached the landing: past it, or (waiting for the loop) gone back to the loop's start.
pub fn landed(target: f64, wraps: bool, last: f64, now: f64) -> bool { if wraps { now < last } else { now >= target } }

/// An edit waiting for its landing while playing. The landing is worked out again when the loop is turned on, off or
/// moved, so an edit that waited for a wrap that won't come still lands at the next bar (or section).
#[derive(Clone, Debug, PartialEq)]
pub struct Wait { pub target: f64, pub bar: u32, pub wraps: bool, structural: bool, looped: Option<(f64, f64)>, last: f64 }

/// What one look at playback says about a waiting edit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step { Waiting, Landed, Moved }

impl Wait {
    pub fn new(p: &Playing, structural: bool) -> Wait {
        let (target, bar, wraps) = landing(&p.map, p.now, structural, &p.sections, p.looped);
        Wait { target, bar, wraps, structural, looped: p.looped, last: p.now }
    }
    /// Looks at playback now: landed, still waiting, or waiting for a new landing (`Moved`: show its bar).
    pub fn step(&mut self, q: &Playing) -> Step {
        if q.looped != self.looped {
            *self = Wait::new(q, self.structural);
            return Step::Moved;
        }
        if landed(self.target, self.wraps, self.last, q.now) { return Step::Landed; }
        self.last = q.now;
        Step::Waiting
    }
}

/// The info bar's line while it waits.
pub fn waiting_line(label: &str, bar: u32) -> String { format!("{label}, from bar {bar}") }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditDoc;
    use project::PPQ;

    #[test]
    fn the_label_names_the_agent_and_its_edit() {
        assert_eq!(label(&["Claude: mix Bass --volume -6 --agent claude".into()], None), "Claude: Bass −6 dB");
        assert_eq!(label(&["Claude: tempo 98".into(), "Claude: mix Bass --volume -6".into()], None), "Claude: 2 edits");
        assert_eq!(label(&["just a commit".into()], None), "An edit to the project file");
        assert_eq!(label(&[], None), "An edit to the project file");
    }

    #[test]
    fn the_label_never_shows_the_command_line() {
        // The name as `togeda` writes it: cut in the notes' JSON, then the asking comment's id.
        let msg = r#"claude: midi Keys --at 1 --bars 22 --name Chords --notes [{"pitch":53,"at":0,"length":3.8,"velocity":62},{"pitch":53,"at":24," (re: comment e34Y_iB5eRCh5TrP)"#;
        let l = label(&[msg.into()], None);
        assert_eq!(l, "Claude: New MIDI clip Chords on Keys at bar 1, 22 bars");
        assert_eq!(brought_line(&l), "Claude: New MIDI clip Chords on Keys at bar 1, 22 bars.");
        assert_eq!(brought_line(GENERIC), "Brought in an edit from the project's folder.");
        // A command `agent_say` has no words for keeps its words, never flags or values.
        let l = label(&["Claude: humanize Drums --amount 0.3 --notes [{\"pitch\":36}]".into()], None);
        assert_eq!(l, "Claude: Humanize Drums");
    }

    #[test]
    fn an_edit_waits_for_the_next_bar_or_the_next_section_and_the_loop() {
        let map = TempoMap::new(120.0, &[], 48000.0, (4, 4), &[]);
        let bar = PPQ * 4.0;
        // Playing in bar 16 (0-based 15): a level change lands at bar 17.
        assert_eq!(landing(&map, bar * 15.5, false, &[bar * 20.0], None), (bar * 16.0, 17, false));
        // A structural one waits for the next section, at bar 21.
        assert_eq!(landing(&map, bar * 15.5, true, &[bar * 8.0, bar * 20.0], None), (bar * 20.0, 21, false));
        // No section after: the next bar line.
        assert_eq!(landing(&map, bar * 25.5, true, &[bar * 20.0], None).0, bar * 26.0);
        // Looping bars 9 to 17, in its last bar: it lands when the loop starts again.
        let (t, b, wraps) = landing(&map, bar * 15.5, false, &[], Some((bar * 8.0, bar * 16.0)));
        assert_eq!((t, b, wraps), (bar * 8.0, 9, true));
        assert!(!landed(t, wraps, bar * 15.6, bar * 15.7));
        assert!(landed(t, wraps, bar * 15.9, bar * 8.01));
        assert!(landed(bar * 16.0, false, 0.0, bar * 16.0));
        assert_eq!(waiting_line("Claude: Bass −6 dB", 17), "Claude: Bass −6 dB, from bar 17");
    }

    #[test]
    fn a_wait_for_the_loop_lands_at_the_next_bar_once_the_loop_is_off() {
        let map = TempoMap::new(120.0, &[], 48000.0, (4, 4), &[]);
        let bar = PPQ * 4.0;
        let at = |now: f64, looped| Playing { map: map.clone(), now, sections: vec![], looped };
        let lp = Some((bar * 8.0, bar * 16.0));
        let mut w = Wait::new(&at(bar * 15.5, lp), false);
        assert!(w.wraps);
        assert_eq!(w.step(&at(bar * 15.6, lp)), Step::Waiting);
        // Loop turned off before the wrap: it lands at the next bar line instead of never.
        assert_eq!(w.step(&at(bar * 15.7, None)), Step::Moved);
        assert_eq!((w.target, w.bar, w.wraps), (bar * 16.0, 17, false));
        assert_eq!(w.step(&at(bar * 15.9, None)), Step::Waiting);
        assert_eq!(w.step(&at(bar * 16.01, None)), Step::Landed);
        // The loop kept as it is: the wrap still lands it.
        let mut w = Wait::new(&at(bar * 15.5, lp), false);
        assert_eq!(w.step(&at(bar * 15.9, lp)), Step::Waiting);
        assert_eq!(w.step(&at(bar * 8.01, lp)), Step::Landed);
    }

    #[test]
    fn a_files_news_says_what_it_moves() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "News").unwrap().togeda;
        let here = EditDoc::open(&file, "here").unwrap();
        let mut agent = EditDoc::open(&file, "agent").unwrap();
        assert_eq!(news(&here.ed.doc, &here.song(), &agent.ed.doc.export(loro::ExportMode::Snapshot).unwrap()).unwrap(), None, "nothing new");
        // A level: not structural.
        let t = agent.song().tracks[0].id.clone();
        agent.ed.doc.set_next_commit_message("Claude: mix Bass --volume -6");
        agent.ed.set_track(&t, project::edit::TrackFields { volume_db: Some(-6.0), ..Default::default() });
        let n = news(&here.ed.doc, &here.song(), &agent.ed.doc.export(loro::ExportMode::Snapshot).unwrap()).unwrap().unwrap();
        assert_eq!(n, News { label: "Claude: Bass −6 dB".into(), structural: false });
        // A section: structural.
        agent.ed.doc.set_next_commit_message("Claude: section Chorus");
        agent.ed.add_marker(PPQ * 16.0, "Chorus");
        let n = news(&here.ed.doc, &here.song(), &agent.ed.doc.export(loro::ExportMode::Snapshot).unwrap()).unwrap().unwrap();
        assert!(n.structural);
        assert_eq!(n.label, "Claude: 2 edits");
    }
}
