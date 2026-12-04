//! Separate Clip › At Transients and On Grid (parity M7; Pro Tools' Edit › Separate Clip, web main.tsx separateAt,
//! sample cutting pick 1): the selected clips, or the selected time's, cut at every hit in each track's own audio
//! (found in the app) or at every grid line the timeline shows. Nothing moves; one Undo step; the pieces stay selected.
use super::Timeline;
use gpui::Context;
use project::edit::cutting::{self, MIN_PIECE};
use project::PPQ;

/// What Separate Clip cuts at.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum At { Transients, Grid }


/// What the selection cuts into: the audio clips it takes (unlocked, on the timeline), the selected time, and the
/// pieces each clip that gets a cut becomes (cutting::pieces_at, source frames).
pub(super) struct CutPlan { pub song: std::rc::Rc<project::Song>, pub clips: Vec<std::sync::Arc<project::types::Clip>>, pub range: Option<(f64, f64)>, pub pieces: Vec<(String, Vec<(f64, f64)>)> }

impl Timeline {
    pub(super) fn separate(&mut self, at: At, cx: &mut Context<Self>) {
        let name = if at == At::Grid { "Separate Clip on Grid" } else { "Separate Clip at Transients" };
        let none = if at == At::Grid { "No grid lines cross those clips: zoom in for a finer grid" } else { "No hits found in those clips" };
        self.cut_plan(at, "to separate", cx, move |t, p, cx| t.cut_pieces(name, p.pieces, none, cx));
    }

    /// The selection's cuts at its hits (found in the app) or on the grid, handed to `then` (later, for hits).
    /// `what` ends the hint when nothing is selected ("to separate").
    pub(super) fn cut_plan(&mut self, at: At, what: &str, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, CutPlan, &mut Context<Self>) + 'static) {
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let range = self.range(cx).map(|r| (r.s, r.e));
        let ids = self.picked_clips(cx);
        let clips: Vec<_> = song.clips.iter().filter(|c| ids.contains(&c.id) && c.lane.is_none() && c.blob.is_some() && c.notes.is_none() && !c.lock).cloned().collect();
        let say = |t: &Self, m: &str| *t.shared.status.lock().unwrap() = m.to_string();
        let how = if at == At::Grid { "on the grid" } else { "at their hits" };
        if clips.is_empty() { return say(self, &format!("Select audio clips, or time on audio tracks, {what} {how}")); }
        let s = range.map_or_else(|| clips.iter().map(|c| c.span.s).fold(f64::INFINITY, f64::min), |r| r.0);
        let e = range.map_or_else(|| clips.iter().map(|c| c.end_tick).fold(0.0, f64::max), |r| r.1);
        if at == At::Grid {
            let lines = cutting::grid_lines(&song, s, e, self.grid_or_auto() * PPQ);
            let pieces = cutting::pieces_at(&song, clips.iter().map(|c| &**c), |_| lines.clone(), range);
            // Past the limit nothing changes (Leo 2026-12-04, "refuse").
            if let Some(m) = cutting::too_many(&pieces, "On Grid", "Select less or widen the grid.") { return say(self, &m); }
            return then(self, CutPlan { song: song.clone(), clips, range, pieces }, cx);
        }
        let Some(live) = self.live() else { return say(self, &crate::panels::audio::needs_engine("Finding hits")) };
        let mut tracks: Vec<String> = vec![];
        for c in &clips { if !tracks.contains(&c.span.t) { tracks.push(c.span.t.clone()); } }
        // Every clip on those tracks in the stretch counts (a hit's loudness is against its track's loudest).
        let hashes: Vec<String> = song.clips.iter()
            .filter(|c| tracks.contains(&c.span.t) && c.lane.is_none() && c.end_tick > s && c.span.s < e)
            .filter_map(|c| c.blob.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        say(self, "Finding the hits…");
        cx.spawn(async move |this, cx| {
            let found = live.analysis(hashes).await;
            let _ = this.update(cx, |t, cx| {
                let found = match found { Ok(f) => f, Err(e) => { say(t, &format!("Can't find the hits: {e}")); return cx.notify(); } };
                let hits = cutting::hits_in(&song, &tracks, s, e, |h| found.get(h).map(|a| (a.0.as_slice(), a.1.as_slice()))).unwrap_or_default();
                let (merge, pre) = (cutting::ticks_for(&song, s, cutting::RATE * 0.03), cutting::ticks_for(&song, s, cutting::PRE_HIT));
                let sens = super::timeline_quantize::last().sensitivity; // the sensitivity Quantize Audio last used
                let per: std::collections::HashMap<String, Vec<f64>> = tracks.iter()
                    .map(|tr| (tr.clone(), cutting::cuts(&hits, Some(tr), sens, merge, s, e).into_iter().map(|x| x - pre).collect())).collect();
                let pieces = cutting::pieces_at(&song, clips.iter().map(|c| &**c), |c| per.get(&c.span.t).cloned().unwrap_or_default(), range);
                if let Some(m) = cutting::too_many(&pieces, "At Transients", "Select less.") { say(t, &m); return cx.notify(); }
                say(t, "");
                then(t, CutPlan { song: song.clone(), clips, range, pieces }, cx);
                cx.notify();
            });
        }).detach();
    }

    fn cut_pieces(&mut self, name: &str, pieces: Vec<(String, Vec<(f64, f64)>)>, none: &str, cx: &mut Context<Self>) {
        if pieces.is_empty() {
            *self.shared.status.lock().unwrap() = format!("{none} (cuts within {} ms of an edge are left out)", MIN_PIECE / 48.0);
            return;
        }
        let ids = self.write(name, cx, |e| e.cut_into(&pieces)).unwrap_or_default();
        self.sel.replace(ids);
        self.share_sel(cx);
    }
}
