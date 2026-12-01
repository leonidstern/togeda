//! The vibe read (vibe.ts: space, sound character, felt tempo, layers, harmony colour, motion, story, in the browser's
//! words) is not ported to the Rust CLI yet. A music read whose ear carries the space part (togeda-render always sends
//! it) therefore makes `taste add` and `taste check` stop with a plain message instead of leaving the vibe out of what
//! they write (see `ops_taste::need_no_vibe`); `listen` does not use it.
use crate::taste::Music;

#[derive(Clone, Debug)]
pub struct Vibe;

pub fn vibe_of(_m: &Music) -> Option<Vibe> { None }
pub fn vibe_measures(_v: &Vibe) -> Vec<(String, Option<f64>)> { vec![] }
