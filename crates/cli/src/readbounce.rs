#![allow(dead_code)]
//! The one place the read-only measuring commands (`spectrum`, `masking`, `analyze`, `compare`, `match`, `ab`, `level`)
//! ask for a bounce of the project. `bounce` isn't ported yet, so this refuses; when it lands, replace the body of
//! `bounce` with a call to it (the request has the same fields as togeda.ts's BounceOpts these commands use) and every
//! command picks it up. Nothing else in those commands bounces.
use crate::project::Open;
use anyhow::{bail, Result};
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

/// The engine snapshot togeda-render reads (`song.esn1` and `sources.tsv`, togeda.ts prepRender) for `analyze`, `level`,
/// `compare` and what hears the project without a bounce. Not ported either (it needs the snapshot of the whole project
/// and the warp renders it names): refused here, in one place, until it is.
pub fn prep_render(cmd: &str, _o: &Open) -> Result<PathBuf> {
    bail!("togeda {cmd} (the project's engine snapshot for togeda-render) isn't ported to the Rust CLI yet (see crates/cli/README.md)")
}

/// Bounces the project as `cmd` needs it. For now: refused, as every command that needs `bounce`.
pub fn bounce(cmd: &str, _o: &Open, _r: &Req) -> Result<()> {
    bail!("togeda {cmd} (the project bounced first) isn't ported to the Rust CLI yet (see crates/cli/README.md)")
}
