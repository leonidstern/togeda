//! The selected notes' values, typed or dragged (web ui/NoteTools.tsx `Selected`, Leo 2026-11-29 pick 75, Bitwig's
//! Inspector): a typed Pitch, Length, Velocity or Chance goes to every selected note, a drag moves them all by as much;
//! Start moves the selection so its first note starts there. "Mixed" when the notes differ.
use crate::timefmt;
use project::types::Note;
use project::PPQ;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field { Pitch, Start, Length, Velocity, Chance }

pub const FIELDS: [Field; 5] = [Field::Pitch, Field::Start, Field::Length, Field::Velocity, Field::Chance];

/// The clip's bars, to write and read Start and Length.
#[derive(Clone, Copy, Debug)]
pub struct Bars { pub shift: f64, pub tpb: f64, pub beat: f64 }

impl Field {
    pub fn label(self) -> &'static str {
        match self { Field::Pitch => "Pitch", Field::Start => "Start", Field::Length => "Length", Field::Velocity => "Velocity", Field::Chance => "Chance" }
    }
    /// What one pixel of a drag moves, and the step it lands on.
    fn per_px(self) -> (f64, f64) {
        match self {
            Field::Pitch => (0.15, 1.0),
            Field::Start => (PPQ / 32.0, PPQ / 4.0),
            Field::Length => (PPQ / 32.0, PPQ / 16.0),
            Field::Velocity | Field::Chance => (0.5, 1.0),
        }
    }
    fn of(self, n: &Note) -> f64 {
        match self {
            Field::Pitch => n.p as f64,
            Field::Start => n.t,
            Field::Length => n.d,
            Field::Velocity => n.v as f64,
            Field::Chance => (n.c.unwrap_or(1.0) * 100.0).round(),
        }
    }
}

/// The note the fields show: the first, the highest on a tie.
pub fn lead(picked: &[Note]) -> Option<&Note> {
    picked.iter().min_by(|a, b| a.t.total_cmp(&b.t).then(b.p.cmp(&a.p)))
}

const NAMES: [&str; 12] = ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];
fn note_name(p: i64) -> String { format!("{}{}", NAMES[p.rem_euclid(12) as usize], p.div_euclid(12) - 2) }

/// A pitch typed as a number or a name (C3 = 60, C#3, Db3).
pub fn parse_pitch(s: &str) -> Option<i64> {
    let t = s.trim().replace('♯', "#").replace('♭', "b");
    if let Ok(n) = t.parse::<i64>() { return (0..=127).contains(&n).then_some(n); }
    let mut ch = t.chars();
    let base = match ch.next()?.to_ascii_uppercase() { 'C' => 0, 'D' => 2, 'E' => 4, 'F' => 5, 'G' => 7, 'A' => 9, 'B' => 11, _ => return None };
    let rest: String = ch.collect();
    let (acc, oct) = match rest.chars().next() { Some('#') => (1, &rest[1..]), Some('b') => (-1, &rest[1..]), _ => (0, &rest[..]) };
    let p = base + acc + (oct.parse::<i64>().ok()? + 2) * 12;
    (0..=127).contains(&p).then_some(p)
}

/// What a field shows: its text, and whether the selected notes differ there.
pub fn shown(f: Field, picked: &[Note], b: Bars) -> (String, bool) {
    let Some(l) = lead(picked) else { return (String::new(), false) };
    let mixed = f != Field::Start && picked.iter().any(|n| f.of(n) != f.of(l));
    let text = match f {
        Field::Pitch => note_name(l.p),
        Field::Start => timefmt::bars(l.t + b.shift, b.tpb, b.beat, false),
        Field::Length => timefmt::bars(l.d, b.tpb, b.beat, true),
        Field::Velocity => format!("{}", l.v),
        Field::Chance => format!("{} %", f.of(l)),
    };
    (text, mixed)
}

fn undo_name(f: Field, typed: bool) -> &'static str {
    match f {
        Field::Pitch => if typed { "Change Pitch" } else { "Transpose Notes" },
        Field::Start => "Move Notes",
        Field::Length => "Change Note Length",
        Field::Velocity => "Change Velocity",
        Field::Chance => "Change Chance",
    }
}

fn with(f: Field, n: &Note, v: f64) -> Note {
    let mut n = n.clone();
    match f {
        Field::Pitch => n.p = (v.round() as i64).clamp(0, 127),
        Field::Start => n.t = v.round().max(0.0),
        Field::Length => n.d = v.round().max(1.0),
        Field::Velocity => n.v = (v.round() as i64).clamp(1, 127),
        Field::Chance => { let c = v.round().clamp(0.0, 100.0) / 100.0; n.c = (c < 1.0).then_some(c); }
    }
    n
}

/// Every selected note moved by `d` (in the field's own units), kept in range: a transpose stops at the keyboard's
/// ends, a move at the clip's source start. None when nothing changes.
pub fn moved(f: Field, picked: &[Note], d: f64) -> Option<(&'static str, Vec<Note>)> {
    let d = match f {
        Field::Pitch => { let lo = picked.iter().map(|n| n.p).min()? as f64; let hi = picked.iter().map(|n| n.p).max()? as f64; d.clamp(-lo, 127.0 - hi) }
        Field::Start => d.max(-picked.iter().map(|n| n.t).fold(f64::INFINITY, f64::min)),
        _ => d,
    };
    if d == 0.0 { return None; }
    Some((undo_name(f, false), picked.iter().map(|n| with(f, n, f.of(n) + d)).collect()))
}

/// A typed value: Pitch, Length, Velocity and Chance go to every note; Start moves the selection so its first note
/// starts there. None when it doesn't read or changes nothing.
pub fn typed(f: Field, picked: &[Note], s: &str, b: Bars) -> Option<(&'static str, Vec<Note>)> {
    let l = lead(picked)?;
    let v = match f {
        Field::Pitch => parse_pitch(s)? as f64,
        Field::Start => timefmt::parse_bars(s, b.tpb, b.beat, false)? - b.shift,
        Field::Length => timefmt::parse_bars(s, b.tpb, b.beat, true)?,
        Field::Velocity => s.trim().parse::<f64>().ok()?,
        Field::Chance => s.trim().trim_end_matches('%').trim().parse::<f64>().ok()?,
    };
    if !v.is_finite() { return None; }
    if f == Field::Start { return moved(f, picked, (v - l.t).round()); }
    let out: Vec<Note> = picked.iter().map(|n| with(f, n, v)).collect();
    (out.iter().zip(picked).any(|(a, b)| f.of(a) != f.of(b))).then_some((undo_name(f, true), out))
}

/// A drag of `dy` px on a field's name (up is more): how far the notes move, on the field's step.
pub fn drag_by(f: Field, dy: f32) -> f64 {
    let (per, step) = f.per_px();
    ((-dy as f64) * per / step).round() * step
}

/// What a drag in the roll is doing, for its readout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dragging { Move { copy: bool }, Length, Start, Velocity, Chance }

/// The info bar's readout while notes are dragged (web PianoRoll info.drag): the grabbed note's place, length or value.
pub fn drag_line(what: Dragging, n: &Note, b: Bars) -> String {
    let one = std::slice::from_ref(n);
    match what {
        Dragging::Move { copy } => format!("{}{} · {}", if copy { "Copy " } else { "" }, note_name(n.p), shown(Field::Start, one, b).0),
        Dragging::Length => format!("Length {}", shown(Field::Length, one, b).0),
        Dragging::Start => format!("Start {}", shown(Field::Start, one, b).0),
        Dragging::Velocity => match n.r.map(|r| r.round() as i64).filter(|r| *r > 0) {
            Some(r) => format!("Velocity {} to {}", (n.v - r).max(1), n.v),
            None => format!("Velocity {}", n.v),
        },
        Dragging::Chance => format!("Chance {}%", (n.c.unwrap_or(1.0) * 100.0).round()),
    }
}

/// What the pointer is over in the roll, as its hover words need it.
pub enum Over<'a> {
    Note(&'a Note),
    /// A key on the keyboard (its pitch).
    Key(i64),
    /// A lane's name under the keys.
    LaneName(String),
    Ruler,
    /// A Velocity or Chance lane.
    Stems { chance: bool },
    /// A controller lane: its name, its value there as shown, and that place in bars.
    Cc { name: String, value: String, at: String },
    LaneBar,
    /// The line between the notes and the lanes.
    LaneEdge,
    /// Fold in the corner over the keys.
    Corner,
    Grid { draw: bool },
}

/// The roll's hover words (web PianoRoll onMove's info.dom).
pub fn hover_line(o: &Over, b: Bars) -> String {
    match o {
        Over::Note(n) => format!("{} · velocity {} · {}{}", note_name(n.p), n.v, shown(Field::Start, std::slice::from_ref(*n), b).0, if n.lk { " · locked for agents" } else { "" }),
        Over::Key(p) => format!("{} · click to select its notes (Shift adds), drag sideways or Option-scroll for taller rows", note_name((*p).clamp(0, 127))),
        Over::LaneName(l) => format!("{l}: click to show another lane here"),
        Over::Ruler => "Click to move the playhead · drag down or up to zoom, sideways to scroll".into(),
        Over::Stems { chance: true } => "Drag a stem to set its note's chance".into(),
        Over::Stems { chance: false } => "Drag a stem to set its note's velocity".into(),
        Over::Cc { name, value, at } => format!("{name} {value} at {at} · drag to draw, drag a point to move it"),
        Over::LaneBar => "Lanes under the notes: click a name to show or hide it".into(),
        Over::LaneEdge => "Drag up or down to make the lanes taller or shorter, double-click for their usual height".into(),
        Over::Corner => "Fold: click for every row, only the rows with notes, or the scale's".into(),
        Over::Grid { draw: true } => "Draw mode (B): drag to draw notes, click a note to delete it".into(),
        Over::Grid { draw: false } => "Double-click to add a note, drag to select".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(id: &str, p: i64, t: f64, d: f64, v: i64) -> Note { Note { id: id.into(), p, t, d, v, lk: false, c: None, r: None, off: false, op: None } }
    const B: Bars = Bars { shift: 3840.0, tpb: 3840.0, beat: 960.0 };

    #[test]
    fn fields_show_the_first_note_and_say_mixed() {
        let ns = [n("a", 64, 960.0, 480.0, 100), n("b", 60, 0.0, 480.0, 90)];
        assert_eq!(shown(Field::Pitch, &ns, B), ("C3".into(), true));
        assert_eq!(shown(Field::Start, &ns, B), ("2.1.1".into(), false), "the clip starts at bar 2");
        assert_eq!(shown(Field::Length, &ns, B), ("0.0.2".into(), false));
        assert_eq!(shown(Field::Chance, &ns, B), ("100 %".into(), false));
    }

    #[test]
    fn typed_values_go_to_every_note_and_start_moves_them_together() {
        let ns = [n("a", 64, 960.0, 480.0, 100), n("b", 60, 0.0, 480.0, 90)];
        let (_, out) = typed(Field::Velocity, &ns, "127", B).unwrap();
        assert!(out.iter().all(|x| x.v == 127));
        let (_, out) = typed(Field::Pitch, &ns, "D#3", B).unwrap();
        assert!(out.iter().all(|x| x.p == 63));
        let (name, out) = typed(Field::Start, &ns, "2.2.1", B).unwrap();
        assert_eq!((name, out[0].t, out[1].t), ("Move Notes", 1920.0, 960.0));
        let (_, out) = typed(Field::Chance, &ns, "50 %", B).unwrap();
        assert!(out.iter().all(|x| x.c == Some(0.5)));
        assert!(typed(Field::Pitch, &ns, "H2", B).is_none());
        assert!(typed(Field::Velocity, &[n("a", 1, 0.0, 1.0, 127)], "127", B).is_none(), "nothing changes");
    }

    #[test]
    fn drag_lines_read_like_the_old_roll() {
        let x = n("a", 60, 960.0, 480.0, 100);
        assert_eq!(drag_line(Dragging::Move { copy: true }, &x, B), "Copy C3 · 2.2.1");
        assert_eq!(drag_line(Dragging::Length, &x, B), "Length 0.0.2");
        assert_eq!(drag_line(Dragging::Velocity, &Note { r: Some(20.0), ..x.clone() }, B), "Velocity 80 to 100");
        assert_eq!(drag_line(Dragging::Chance, &Note { c: Some(0.25), ..x }, B), "Chance 25%");
    }

    #[test]
    fn hover_lines_name_the_note() {
        let x = Note { lk: true, ..n("a", 60, 960.0, 480.0, 100) };
        assert_eq!(hover_line(&Over::Note(&x), B), "C3 · velocity 100 · 2.2.1 · locked for agents");
        assert!(hover_line(&Over::Key(62), B).starts_with("D3 · click"));
    }

    #[test]
    fn drags_move_by_steps_and_stop_at_the_ends() {
        assert_eq!(drag_by(Field::Pitch, -20.0), 3.0);
        assert_eq!(drag_by(Field::Start, -64.0), PPQ * 2.0);
        assert_eq!(drag_by(Field::Start, -3.0), 0.0, "under half a step: nothing");
        let ns = [n("a", 126, 0.0, 480.0, 100), n("b", 60, 0.0, 480.0, 90)];
        let (_, out) = moved(Field::Pitch, &ns, 5.0).unwrap();
        assert_eq!((out[0].p, out[1].p), (127, 61), "the highest note stops at 127, the rest keep the interval");
        assert!(moved(Field::Start, &ns, -100.0).is_none(), "already at the clip's source start");
    }
}
