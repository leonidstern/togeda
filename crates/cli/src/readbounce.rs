//! The one place the read-only measuring commands (`spectrum`, `masking`, `analyze`, `compare`, `match`, `ab`, `level`)
//! ask for a bounce of the project or for its engine snapshot. Both go through render.rs (the same snapshot `bounce`
//! writes), so there is no second snapshot path.
use crate::json::J;
use crate::project::Open;
use crate::render::{self, BounceOpts};
use anyhow::Result;
use std::path::PathBuf;

/// What a measuring command asks of a bounce (togeda.ts `bounce(o, { out, tail, tailGiven, from, to, stems, heard, dry })`).
#[derive(Clone, Debug, Default)]
pub struct Req {
    /// The WAV to write, or with `stems` the folder for each track's stem.
    pub out: PathBuf,
    pub tail: f64,
    pub tail_given: bool,
    pub from: Option<String>,
    pub to: Option<String>,
    pub stems: bool,
    pub heard: bool,
    pub dry: bool,
}

/// The engine snapshot togeda-render reads (`song.esn1` and `sources.tsv`, togeda.ts prepRender): the scratch folder,
/// which the caller removes when done.
pub fn prep_render(_cmd: &str, o: &Open) -> Result<PathBuf> { render::prep_render(o, &o.ed.song()) }

/// Bounces the project as `cmd` needs it (the answer is `bounce`'s: one row, or `files` for several).
pub fn bounce(_cmd: &str, o: &Open, r: &Req) -> Result<J> {
    render::bounce(o, &BounceOpts {
        out: Some(r.out.to_string_lossy().into()), tail: r.tail, tail_given: r.tail_given, from: r.from.clone().filter(|x| !x.is_empty()), to: r.to.clone().filter(|x| !x.is_empty()),
        stems: r.stems, heard: r.heard, dry: r.dry, ..Default::default()
    })
}
