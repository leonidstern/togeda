//! Commit Track (Pro Tools' Commit; web commit.ts): a track printed through its plug-ins by the app into a new
//! audio track right under it, so it sounds the same for everyone. The new track takes over the volume, pan, sends,
//! Output and volume and pan automation; the original stays, muted and with its plug-ins off, to go back to. One
//! Undo step for every track committed at once.
use project::edit::{Editor, NewClip, TrackFields};
use project::edit::auto::AutoPut;
use project::Song;

/// Frames (48 kHz) after the last clip where reverbs and delays ring out; the app cuts trailing silence.
pub const TAIL: f64 = 6.0 * 48000.0;

/// One track to commit: its audio from its first clip to its last clip's end (ticks) and the new track's name.
#[derive(Clone, Debug, PartialEq)]
pub struct CommitJob { pub id: String, pub s: f64, pub e: f64, pub name: String }

/// Why a track can't be committed (commit.ts commitProblem), or its job.
pub fn plan(song: &Song, ids: &[String]) -> Result<Vec<CommitJob>, String> {
    let printed = crate::chains::print_tracks(song);
    let mut out: Vec<CommitJob> = vec![];
    for id in ids {
        if out.iter().any(|j| &j.id == id) { continue; }
        let Some(t) = song.tracks.iter().find(|t| &t.id == id) else { return Err("That track is gone.".into()) };
        if t.kind != "audio" || t.group || t.vca { return Err("Only audio tracks can be committed.".into()); }
        if !printed.contains(id) { return Err(format!("{} has no plug-ins on, so there is nothing to commit.", t.name)); }
        if song.tracks.iter().any(|x| x.out.as_deref() == Some(id.as_str()) || x.parent.as_deref() == Some(id.as_str())) {
            return Err(format!("Other tracks play into {}. Commit those first, or change their Output.", t.name));
        }
        let clips: Vec<_> = song.clips.iter().filter(|c| &c.span.t == id && c.lane.is_none()).collect();
        if clips.is_empty() { return Err(format!("{} has no clips to commit.", t.name)); }
        let s = clips.iter().map(|c| c.span.s).fold(f64::MAX, f64::min);
        let e = clips.iter().map(|c| c.end_tick).fold(0.0, f64::max);
        out.push(CommitJob { id: id.clone(), s, e, name: format!("{} Committed", t.name).chars().take(64).collect() });
    }
    if out.is_empty() { return Err("Select a track with plug-ins to commit.".into()); }
    Ok(out)
}

/// What the app made for a job: the file's hash, its frames at the song's rate and its BWF time stamp (seconds).
#[derive(Clone, Debug)]
pub struct Made { pub id: String, pub hash: String, pub frames: f64, pub stamp: f64 }

/// Writes the committed tracks (inside one Undo step); returns the new tracks' ids.
pub fn place(ed: &mut Editor, song: &Song, jobs: &[CommitJob], made: &[Made]) -> Vec<String> {
    let mut ids = vec![];
    for j in jobs {
        let (Some(t), Some(m)) = (song.tracks.iter().find(|t| t.id == j.id), made.iter().find(|m| m.id == j.id)) else { continue };
        let id = ed.add_track(&j.name, Some(t.color), Some(&j.id));
        ed.set_track(&id, TrackFields { volume_db: Some(t.volume_db), pan: Some(t.pan), ..Default::default() });
        for (ret, (db, pre)) in &t.sends { ed.set_send(&id, ret, *db, *pre); }
        if t.out.is_some() { ed.set_audio_to(&id, t.out.as_deref()); }
        for target in ["vol", "pan"] {
            let Some(lane) = song.auto_lanes.iter().find(|l| l.node == j.id && l.target == target) else { continue };
            let put: Vec<AutoPut> = lane.pts.iter().map(|p| AutoPut { id: None, tick: p.tick, v: p.v, sub: Some(p.sub as f64) }).collect();
            if !put.is_empty() { ed.edit_auto(&id, target, &[], &put); }
            if !lane.read { ed.set_auto_read(&id, target, false); }
        }
        ed.add_file(&m.hash, &format!("{}.wav", j.name), m.frames, None, true);
        ed.set_file_stamp(&m.hash, m.stamp, false);
        ed.add_clip(NewClip::audio(&id, j.s, &m.hash, m.frames, &j.name), false);
        ed.set_track(&j.id, TrackFields { mute: Some(true), ..Default::default() });
        for s in &t.fx { if !crate::chains::fx_off(t, s) { ed.set_fx_bypass(&j.id, &s.key, true); } }
        ids.push(id);
    }
    ed.commit();
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commits_under_the_track_and_mutes_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        let mut doc = crate::edit::EditDoc::open(&file, "t").unwrap();
        let song = doc.song();
        let t = song.tracks.iter().find(|t| !t.midi && song.clips.iter().any(|c| c.span.t == t.id)).unwrap().clone();
        assert!(plan(&song, &[t.id.clone()]).unwrap_err().contains("no plug-ins"));
        doc.ed.tx("Add Plug-in", |e| e.add_fx(&t.id, &project::edit::NewFx { key: "k1".into(), plugin: "AU:aufx:dely:appl".into(), name: "AUDelay".into(), vendor: "Apple".into(), format: "AU".into(), inst: false }, true));
        let song = doc.ed.song();
        let jobs = plan(&song, &[t.id.clone()]).unwrap();
        assert_eq!(jobs[0].name, format!("{} Committed", t.name));
        let ids = doc.ed.tx("Commit Track", |ed| place(ed, &song, &jobs, &[Made { id: t.id.clone(), hash: "cd".repeat(32), frames: 48000.0, stamp: 3.0 }]));
        let after = doc.ed.song();
        let pos = after.tracks.iter().position(|x| x.id == t.id).unwrap();
        assert_eq!(after.tracks[pos + 1].id, ids[0], "right under the original");
        let old = &after.tracks[pos];
        assert!(old.mute && old.fx.iter().all(|s| s.bypass));
        assert!(after.clips.iter().any(|c| c.span.t == ids[0] && c.blob.as_deref() == Some(&"cd".repeat(32)) && c.span.s == jobs[0].s));
    }
}
