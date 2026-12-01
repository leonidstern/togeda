//! `togeda tui`: the project in the terminal.
use anyhow::{bail, Result};

pub fn tui_cmd(rest: &[String]) -> Result<()> {
    if rest.is_empty() { bail!("usage: togeda tui <project>"); }
    bail!("togeda tui isn't ported to the Rust CLI yet (see crates/cli/README.md)")
}
