//! What the root view calls to play the mix as this person hears it (see README.md in this folder): the transport
//! and meters in, solo and launches out to the snapshot. Small standalone functions, so the window wires them
//! without knowing the Session View.
use super::{MAIN_ID, Mix, Transport};
use project::Song;
use snapshot::SnapshotInput;
use snapshot::launch::LaunchPiece;
use std::collections::HashMap;

/// The app's transport (device frames at `device_rate`) as the Mix counts it (song frames).
pub fn transport(playing: bool, device_pos: f64, device_rate: f64, song: &Song) -> Transport {
    let r = if song.rate > 0.0 { song.rate } else { 48000.0 };
    Transport { playing, pos: device_pos * r / device_rate.max(1.0) }
}

/// The app's meters (one peak per snapshot track, in `input.tracks` order, then Main) by track id.
pub fn meters(track_ids: &[String], peaks: &[f64]) -> HashMap<String, (f64, f64)> {
    let mut m: HashMap<String, (f64, f64)> = track_ids.iter().zip(peaks.iter()).map(|(id, p)| (id.clone(), (*p, *p))).collect();
    if peaks.len() > track_ids.len() {
        let p = *peaks.last().unwrap();
        m.insert(MAIN_ID.into(), (p, p));
    }
    m
}

/// This person's part of the snapshot (solo, launched pieces, cut stretches of the arrangement), in song frames.
/// Taken from the `Mix` when it changes, so the window can rebuild the snapshot later without the Mix at hand.
#[derive(Clone, Debug, Default)]
pub struct Patch {
    pub solo: Vec<String>,
    pub launch: Vec<LaunchPiece>,
    pub cuts: HashMap<String, (f64, f64)>,
    pub song_rate: f64,
}

impl Patch {
    pub fn of(mix: &mut Mix, song: &Song) -> Patch {
        let warped: std::collections::HashSet<String> = song.session.clips.iter()
            .filter(|c| c.midi || c.warp.as_ref().is_some_and(|w| w.on)).map(|c| c.id.clone()).collect();
        let pos = mix.transport.pos;
        Patch {
            solo: mix.solo.iter().cloned().collect(),
            launch: mix.launcher.pieces(pos).into_iter().map(|p| LaunchPiece {
                warped: warped.contains(&p.id), track: p.track, start: p.start, length: p.length,
                blob: p.blob, offset: p.offset, ch: p.ch.map(|c| c as i32), gain_db: p.gain_db, order: 0.0,
            }).collect(),
            cuts: mix.launcher.cuts().iter().map(|(t, o)| (t.clone(), (o.from, o.to))).collect(),
            song_rate: if song.rate > 0.0 { song.rate } else { 48000.0 },
        }
    }
    /// Puts it into a snapshot input before `snapshot::build`, scaled from the song's rate to the input's.
    pub fn apply(&self, input: &mut SnapshotInput) {
        let k = input.rate / self.song_rate.max(1.0);
        input.solo = self.solo.clone();
        input.launch = self.launch.iter().cloned().map(|p| LaunchPiece { start: (p.start * k).round(), length: (p.length * k).round(), ..p }).collect();
        input.cuts = self.cuts.iter().map(|(t, (a, b))| (t.clone(), (a * k, if b.is_finite() { b * k } else { f64::INFINITY }))).collect();
    }
}

/// Puts this person's solo and launches into a snapshot input before `snapshot::build`.
pub fn apply(mix: &mut Mix, song: &Song, input: &mut SnapshotInput) {
    Patch::of(mix, song).apply(input);
}

#[cfg(test)]
mod tests {
    #[test]
    fn meters_map() {
        let m = super::meters(&["a".into(), "b".into()], &[0.1, 0.2, 0.5]);
        assert_eq!(m["b"], (0.2, 0.2));
        assert_eq!(m["master"], (0.5, 0.5));
    }
}
