//! Automation lanes from a full `Song` into the snapshot input (what `Engine.fill` reads with `model.autoPlays`): the
//! lanes in Read that hold points, volume and pan of tracks, returns, VCAs and Main. The adapter's small `Project`
//! doesn't carry them, so the app calls `apply` after `adapter::from_project`.
//! Plug-in lanes (`fx:<slot>:<param>`) are not in the ESN1 snapshot: the plug-in host plays them (Chain::setAutomation),
//! so they are left out here.
use crate::input::{AutoIn, SnapshotInput};
use togeda_project::Song;

/// The lanes the engine plays, in the song's order (points sorted by tick, then `sub`, as the reader gives them).
pub fn autos_of(song: &Song) -> Vec<AutoIn> {
    song.auto_lanes.iter()
        .filter(|l| l.read && !l.pts.is_empty() && (l.target == "vol" || l.target == "pan"))
        .map(|l| AutoIn { node: l.node.clone(), target: l.target.clone(), pts: l.pts.iter().map(|p| (p.tick, p.v)).collect() })
        .collect()
}

/// Puts the lanes and Main's id (so its volume lane plays) into `input`.
pub fn apply(song: &Song, input: &mut SnapshotInput) {
    input.autos = autos_of(song);
    input.main_id = song.master_id.clone();
}
