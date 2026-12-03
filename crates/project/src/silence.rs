//! What a muted or Inactive track silences: its own output, and every track inside it (a group) or playing into it
//! (its Output). Export and `togeda bounce --stems` leave those tracks out of the stems (Leo 2026-12-03).
use crate::types::{Song, Track};

/// The muted or Inactive group (or track `t` plays into by its Output) that silences `t`'s own output, nearest first.
pub fn silenced_by<'a>(song: &'a Song, t: &Track) -> Option<&'a Track> {
    let up = |id: &str| -> Option<String> {
        let x = song.tracks.iter().find(|x| x.id == id)?;
        x.parent.clone().or_else(|| song.routes.iter().find(|(r, _)| r == id).and_then(|(_, r)| r.to.clone()))
    };
    let mut at = up(&t.id);
    for _ in 0..256 {  // a route loop can't hang it
        let g = song.tracks.iter().find(|x| Some(&x.id) == at.as_ref())?;
        if g.mute || g.off { return Some(g); }
        at = up(&g.id);
    }
    None
}

/// Whether `t` gets no stem: muted, Inactive, or inside a muted or Inactive group (`silenced_by`).
pub fn no_stem(song: &Song, t: &Track) -> bool { t.mute || t.off || silenced_by(song, t).is_some() }
