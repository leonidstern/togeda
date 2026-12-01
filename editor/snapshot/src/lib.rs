//! The ESN1 engine snapshot written from Rust (M2a of the GPUI migration): a port of `SnapshotWriter`
//! (web/src/arrange/snapshot.ts) and of what `Engine.fill` (web/src/arrange/engine.ts) puts in it.
//!
//! `SnapshotInput` is the small data the writer needs; `build` turns it into bytes the C++ engine reads
//! (`daw::readSnapshot`); `adapter::from_project` fills it from `togeda_project::Project`.
//! Parity with the TypeScript: parity/ (a Node script writes the TS bytes and the same project's input as JSON).

pub mod adapter;
pub mod autos;
pub mod fill;
pub mod input;
pub mod launch;
pub mod tempo;
pub mod writer;

pub use fill::build;
pub use input::{Built, SnapshotInput};
pub use writer::SnapshotWriter;

/// What this port does not carry yet, whatever the adapter: listed so a test or a caller can say so.
pub const KNOWN_GAPS: &[&str] = &[
    "warped clips (render keys, live streams): skipped, reported in Built::gaps",
    "take lanes and comps (Model.compPieces): lane clips skipped, reported in Built::gaps",
    "launched warped or MIDI Session clips (audio ones play: SnapshotInput::launch, cuts)",
    "live overrides (liveVol, livePan, held tracks), audition, plug-in link ids (always -1)",
    "master link record (never written by fill) and the Main volume (written by the caller: SnapshotInput::master_db)",
    "note operators (playedIn) and controller events (ccEvents): the adapter expands them, only the TS extractor does so today",
    "tempo map from a .togeda: signature changes and the `tempo` map are read by the TS extractor only",
];
