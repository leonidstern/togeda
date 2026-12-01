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

/// Puts this person's solo and launches into a snapshot input before `snapshot::build`. Frames are scaled from the
/// song's rate to the input's (the device's).
pub fn apply(mix: &mut Mix, song: &Song, input: &mut SnapshotInput) {
    input.solo = mix.solo.iter().cloned().collect();
    let k = input.rate / if song.rate > 0.0 { song.rate } else { 48000.0 };
    let pos = mix.transport.pos;
    let warped: std::collections::HashSet<String> = song.session.clips.iter()
        .filter(|c| c.midi || c.warp.as_ref().is_some_and(|w| w.on)).map(|c| c.id.clone()).collect();
    input.launch = mix.launcher.pieces(pos).into_iter().map(|p| LaunchPiece {
        warped: warped.contains(&p.id), track: p.track, start: (p.start * k).round(), length: (p.length * k).round(),
        blob: p.blob, offset: p.offset, ch: p.ch.map(|c| c as i32), gain_db: p.gain_db, order: 0.0,
    }).collect();
    input.cuts = mix.launcher.cuts().iter().map(|(t, o)| (t.clone(), (o.from * k, if o.to.is_finite() { o.to * k } else { f64::INFINITY }))).collect();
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
