//! The Fades… dialog (web ui/FadesSheet.tsx; Pro Tools' Fades, Cmd+F): a fade in and a fade out for the selected clips, each on
//! or off with a length in ms and a shape (Linear, Equal Power). An off fade is taken away. Crossfades have their own
//! command (F), which keeps the clips' places and shapes.
use crate::clipprops::{fades_of, frames_of, to_frames, Fades};
use project::{Shape, Song};
use project::types::Clip;
use serde_json::Value;

/// One fade's setting: on or off, its length in ms and its shape ("lin" or "eqp").
#[derive(Clone, Debug, PartialEq)]
pub struct One { pub on: bool, pub ms: f64, pub eqp: bool }
#[derive(Clone, Debug, PartialEq)]
pub struct Settings { pub fin: One, pub fout: One }

impl Default for Settings {
    fn default() -> Self { Settings { fin: One { on: true, ms: 10.0, eqp: false }, fout: One { on: true, ms: 10.0, eqp: false } } }
}

/// The dialog's start for these clips: the first one's fades as they are (an off fade starts at 10 ms, its shape kept).
pub fn start(song: &Song, clips: &[&Clip]) -> Settings {
    let Some(c) = clips.first() else { return Settings::default() };
    let f = fades_of(c, frames_of(song, c));
    let one = |frames: f64, s: &Shape| One { on: frames > 0.0, ms: if frames > 0.0 { crate::clipprops::to_ms(song, c, frames) } else { 10.0 }, eqp: *s == Shape::Eqp };
    Settings { fin: one(f.fin, &f.sin), fout: one(f.fout, &f.sout) }
}

/// The fades value for each audio clip, with the dialog's settings applied (a fade never longer than the room the
/// other leaves); (id, fades) for `Editor::set_fades` after `with_xf`.
pub fn apply(song: &Song, clips: &[&Clip], s: &Settings) -> Vec<(String, Value)> {
    let shape = |eqp: bool| if eqp { Shape::Eqp } else { Shape::Lin };
    clips.iter().filter(|c| c.blob.is_some() && c.notes.is_none()).map(|c| {
        let was = fades_of(c, frames_of(song, c));
        let fin = if s.fin.on { to_frames(song, c, s.fin.ms.max(0.0)).min(c.span.n) } else { 0.0 };
        let fout = if s.fout.on { to_frames(song, c, s.fout.ms.max(0.0)).min((c.span.n - fin).max(0.0)) } else { 0.0 };
        let _ = was;
        (c.id.clone(), Fades { fin, fout, sin: shape(s.fin.eqp), sout: shape(s.fout.eqp) }.value())
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditDoc;

    #[test]
    fn the_dialog_writes_lengths_and_shapes() {
        let dir = tempfile::tempdir().unwrap();
        let path = crate::fixture::make_project(dir.path(), "Fades").unwrap().togeda;
        let mut d = EditDoc::open(&path, "t").unwrap();
        let song = d.song();
        let c = song.clips.iter().find(|c| c.blob.is_some() && c.notes.is_none()).unwrap();
        let mut s = start(&song, &[c]);
        s.fin = One { on: true, ms: 250.0, eqp: true };
        s.fout.on = false;
        let out = apply(&song, &[c], &s);
        assert_eq!(out.len(), 1);
        let f = &out[0].1;
        assert_eq!((f[1].as_f64(), f[2].as_str(), f[3].as_str()), (Some(0.0), Some("eqp"), Some("lin")));
        assert!((crate::clipprops::to_ms(&song, c, f[0].as_f64().unwrap()) - 250.0).abs() <= 1.0);
        let edits: Vec<_> = out.into_iter().map(|(id, v)| (id, v, None, None)).collect();
        d.ed.tx("Fades", |e| e.set_fades(&edits));
        let after = d.song().clips.iter().find(|x| x.id == c.id).cloned().unwrap();
        let g = fades_of(&after, None);
        assert!(g.fin > 0.0 && g.fout == 0.0 && g.sin == Shape::Eqp);
        // A fade can't be longer than the clip.
        let long = apply(&song, &[c], &Settings { fin: One { on: true, ms: 1e9, eqp: false }, fout: One { on: true, ms: 1e9, eqp: false } });
        assert_eq!(long[0].1[0].as_f64().unwrap() + long[0].1[1].as_f64().unwrap(), c.span.n);
    }
}
