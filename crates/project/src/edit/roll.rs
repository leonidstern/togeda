//! Note writes for the piano roll (model.ts editNotes as the roll calls it): a note keeps its id when it moves,
//! changes length or velocity, so two people's edits of different notes merge and the selection survives the write.
//! `edit_notes` (notes.rs) is the agents' put/remove and gives every put a new id; the roll needs these.
use super::*;

/// Notes are at most 1,024 bars long (model.ts NOTE_LEN_MAX).
const NOTE_LEN_MAX: f64 = 1024.0 * 4.0 * PPQ;

impl Editor {
    /// The clip whose notes `clip` plays: itself, or with a Clip Alias the first of its group by id (every edit goes
    /// through the lead, so copies can't drift apart).
    pub fn notes_lead(&self, clip: &str) -> String {
        let song = self.song();
        let Some(c) = song.clips.iter().find(|c| c.id == clip) else { return clip.to_string() };
        let Some(a) = &c.alias else { return clip.to_string() };
        song.clips.iter().filter(|x| x.alias.as_ref() == Some(a) && x.notes.is_some()).map(|x| x.id.clone()).min().unwrap_or_else(|| clip.to_string())
    }

    /// Writes notes into a MIDI clip and takes `remove` out (ids as in `Note::id`). A note with an id the clip holds
    /// is replaced (its place, length, velocity, chance and the rest as given); an empty id is a new note. Values are
    /// clamped as the page's reader clamps them. Returns the ids written, in order; None when the clip can't change
    /// (not MIDI, or not on a MIDI track). Wrap it in `tx` for a named undo step.
    pub fn write_notes(&mut self, clip: &str, notes: &[Note], remove: &[String], commit: bool) -> Option<Vec<String>> {
        let lead = self.notes_lead(clip);
        let song = self.song();
        // An arrangement clip, else a MIDI clip in a Session View slot (the roll edits those too).
        let (track, have) = match song.clips.iter().find(|c| c.id == lead) {
            Some(c) => (c.span.t.clone(), c.notes.as_ref()?.len()),
            None => { let c = song.session.clips.iter().find(|c| c.id == lead && c.midi)?; (c.track.clone(), c.notes.as_ref().map_or(0, |n| n.len())) }
        };
        if !find_track(&song, &track).is_some_and(|t| t.midi) { return None; }
        let m = self.clip(&lead)?;
        let mut count = have;
        for id in remove { if m.get(&format!("n:{id}")).is_some() { m.delete(&format!("n:{id}")).unwrap(); count = count.saturating_sub(1); } }
        let mut ids = vec![];
        for n in notes {
            let mut n = n.clone();
            n.p = n.p.clamp(0, 127);
            n.t = js_round(n.t.max(0.0));
            n.d = js_round(n.d).clamp(1.0, NOTE_LEN_MAX);
            n.v = n.v.clamp(1, 127);
            n.c = n.c.map(|c| js_round(c.clamp(0.0, 1.0) * 100.0) / 100.0).filter(|c| *c < 1.0);
            if n.id.is_empty() {
                if count >= notes::NOTES_PER_CLIP_MAX { continue; }
                count += 1;
                n.id = self.new_id();
            } else if m.get(&format!("n:{}", n.id)).is_none() {
                continue; // a collaborator took it out meanwhile: don't bring it back
            }
            m.insert(&format!("n:{}", n.id), clips::note_value(&n)).unwrap();
            ids.push(n.id.clone());
        }
        if commit { self.commit(); }
        Some(ids)
    }

    /// A controller lane's points on a MIDI clip (model.ts setClipCC), or None to take the lane away; every alias of
    /// the clip too, as the notes. Lanes: "pb", "at", or a control change "0".."119". Points in source ticks, values
    /// 0..1 (clamped, sorted, at most CC_POINTS_MAX). False when the clip can't change.
    pub fn set_clip_cc(&mut self, clip: &str, lane: &str, pts: Option<&[(f64, f64)]>, commit: bool) -> bool {
        if !is_cc_lane(lane) { return false; }
        let lead = self.notes_lead(clip);
        let song = self.song();
        let Some(c) = song.clips.iter().find(|c| c.id == lead) else { return false };
        if c.notes.is_none() || !find_track(&song, &c.span.t).is_some_and(|t| t.midi) { return false; }
        let clean: Option<Vec<(f64, f64)>> = pts.map(|p| {
            let mut v: Vec<(f64, f64)> = p.iter().filter(|(t, v)| t.is_finite() && v.is_finite() && *t >= 0.0)
                .take(CC_POINTS_MAX).map(|&(t, v)| (t, v.clamp(0.0, 1.0))).collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            v
        }).filter(|v| !v.is_empty());
        let group: Vec<String> = match &c.alias {
            Some(a) => song.clips.iter().filter(|x| x.alias.as_ref() == Some(a)).map(|x| x.id.clone()).collect(),
            None => vec![lead.clone()],
        };
        let key = format!("cc:{lane}");
        for id in group {
            let Some(m) = self.clip(&id) else { continue };
            match &clean {
                Some(v) => { m.insert(&key, llist(v.iter().map(|(a, b)| llist(vec![lnum(*a), lnum(*b)])).collect())).unwrap(); }
                None => if m.get(&key).is_some() { m.delete(&key).unwrap(); },
            }
        }
        self.touch();
        if commit { self.commit(); }
        true
    }
}

/// At most this many points a lane (model.ts CC_POINTS_MAX).
pub const CC_POINTS_MAX: usize = 4000;
/// A lane id is pb, at or a control change 0-119 (120-127 are channel mode messages).
pub fn is_cc_lane(id: &str) -> bool {
    id == "pb" || id == "at" || (!id.is_empty() && id.len() <= 3 && id.bytes().all(|b| b.is_ascii_digit()) && id.parse::<u32>().is_ok_and(|n| n <= 119))
}
