//! Computer MIDI Keyboard (Live's, Logic's Musical Typing; Leo 2026-12-03, "recs" on keyboard-only note entry): the
//! letter keys play notes. The middle row A S D F G H J K L ; ' plays the white keys from C, the row above W E T Y U
//! O P the black ones, Z and X move an octave down and up, C and V the velocity by 20. Pure, so the rules are tested;
//! the window turns it on (Cmd+K) and sends what it says.

/// The keys that play, and their semitone above the octave's C.
const NOTES: [(&str, i64); 18] = [
    ("a", 0), ("w", 1), ("s", 2), ("e", 3), ("d", 4), ("f", 5), ("t", 6), ("g", 7), ("y", 8), ("h", 9), ("u", 10), ("j", 11),
    ("k", 12), ("o", 13), ("l", 14), ("p", 15), (";", 16), ("'", 17),
];

/// What a key does with the keyboard on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// A note on (channel 1): play it.
    Note([u8; 3]),
    /// The lowest key's octave moved: the C it now plays.
    Octave(i64),
    /// The velocity notes now play at.
    Velocity(u8),
    /// A key already down (the system's repeat): nothing new, but the key is still the keyboard's.
    Held,
    /// Not a key it uses: it goes to the rest of the window.
    Not,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Qwerty {
    /// The C the A key plays (C3 = 60, as Live's default).
    pub base: i64,
    pub vel: u8,
    /// Keys down and the pitch each started, so a key let go after an octave change lets go of its own note.
    held: Vec<(String, u8)>,
}

impl Default for Qwerty {
    fn default() -> Self { Qwerty { base: 60, vel: 100, held: vec![] } }
}

/// The key's name as GPUI reports it, in the table's spelling (also how held notes are named).
pub fn norm(key: &str) -> &str {
    match key { "semicolon" => ";", "quote" | "apostrophe" => "'", k => k }
}

impl Qwerty {
    pub fn down(&mut self, key: &str) -> Press {
        let key = norm(key);
        if self.held.iter().any(|(k, _)| k == key) { return Press::Held; }
        match key {
            "z" => { self.base = (self.base - 12).max(0); Press::Octave(self.base) }
            "x" => { self.base = (self.base + 12).min(120); Press::Octave(self.base) }
            "c" => { self.vel = vel_step(self.vel, false); Press::Velocity(self.vel) }
            "v" => { self.vel = vel_step(self.vel, true); Press::Velocity(self.vel) }
            _ => match NOTES.iter().find(|(k, _)| *k == key) {
                Some((_, n)) if self.base + n <= 127 => {
                    let p = (self.base + n) as u8;
                    self.held.push((key.to_string(), p));
                    Press::Note([0x90, p, self.vel])
                }
                Some(_) => Press::Held,
                None => Press::Not,
            },
        }
    }
    /// A key let go: its note off, if it played one.
    pub fn up(&mut self, key: &str) -> Option<[u8; 3]> {
        let key = norm(key);
        let i = self.held.iter().position(|(k, _)| k == key)?;
        let (_, p) = self.held.remove(i);
        Some([0x80, p, 0])
    }
    /// Every note still down let go (the keyboard turned off, the window lost the keys), with the key that played it.
    pub fn release_all(&mut self) -> Vec<(String, [u8; 3])> { self.held.drain(..).map(|(k, p)| (k, [0x80, p, 0])).collect() }
    /// No key held: a step input step is over.
    pub fn idle(&self) -> bool { self.held.is_empty() }
    /// The words for the info bar: "C3–F4 · velocity 100".
    pub fn line(&self) -> String {
        format!("Computer MIDI Keyboard: {}–{} · velocity {} (Z X octave, C V velocity)", crate::roll::layout::note_name(self.base), crate::roll::layout::note_name((self.base + 17).min(127)), self.vel)
    }
}

/// Live's steps: 1, 20, 40 … 120, 127.
fn vel_step(v: u8, up: bool) -> u8 {
    let v = v as i64;
    let n = if up { if v < 20 { 20 } else { (v / 20 + 1) * 20 } } else if v > 120 { 120 } else { ((v - 1) / 20) * 20 };
    n.clamp(1, 127) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_row_plays_white_keys_from_c3_and_the_row_above_black_ones() {
        let mut q = Qwerty::default();
        assert_eq!(q.down("a"), Press::Note([0x90, 60, 100]));
        assert_eq!(q.down("w"), Press::Note([0x90, 61, 100]));
        assert_eq!(q.down("k"), Press::Note([0x90, 72, 100]));
        assert_eq!(q.down("semicolon"), Press::Note([0x90, 76, 100]));
        assert_eq!(q.down("b"), Press::Not, "other keys stay the window's");
    }

    #[test]
    fn a_held_key_plays_once_and_its_release_ends_its_own_note() {
        let mut q = Qwerty::default();
        assert_eq!(q.down("a"), Press::Note([0x90, 60, 100]));
        assert_eq!(q.down("a"), Press::Held, "the key's repeat plays nothing");
        assert_eq!(q.down("x"), Press::Octave(72));
        assert_eq!(q.up("a"), Some([0x80, 60, 0]), "the note it started, not the new octave's");
        assert_eq!(q.up("a"), None);
        assert!(q.idle());
    }

    #[test]
    fn octaves_and_velocity_stay_in_range() {
        let mut q = Qwerty::default();
        for _ in 0..10 { q.down("z"); }
        assert_eq!(q.base, 0);
        for _ in 0..20 { q.down("x"); }
        assert_eq!(q.base, 120);
        assert_eq!(q.down("k"), Press::Held, "past 127 nothing plays");
        let mut q = Qwerty::default();
        assert_eq!(q.down("v"), Press::Velocity(120));
        assert_eq!(q.down("v"), Press::Velocity(127));
        assert_eq!(q.down("v"), Press::Velocity(127));
        assert_eq!(q.down("c"), Press::Velocity(120));
        for _ in 0..10 { q.down("c"); }
        assert_eq!(q.vel, 1);
        assert_eq!(q.down("v"), Press::Velocity(20));
    }

    #[test]
    fn turning_off_lets_go_of_every_note() {
        let mut q = Qwerty::default();
        q.down("a");
        q.down("d");
        assert_eq!(q.release_all(), vec![("a".to_string(), [0x80, 60, 0]), ("d".to_string(), [0x80, 64, 0])]);
        assert!(q.idle());
    }
}
