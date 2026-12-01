//! The canonical JSON of a `Song`: what `dump` prints and the parity script compares with the
//! TypeScript model's dump (crates/project/parity/). Object keys come out sorted.
use crate::types::Song;
use serde_json::Value;

pub fn canonical(song: &Song) -> Value {
    serde_json::to_value(song).expect("a song is plain data")
}
