//! Writes a small made-up project folder (a .togeda and real WAV files in Audio Files) to open with gpui-timeline.
//! Usage: mkproject <dir> [name]
//!        mkproject <dir> --demo     (the Demo Song a first launch makes, editor_core::demo)
fn main() -> anyhow::Result<()> {
    let mut a = std::env::args().skip(1);
    let dir = a.next().ok_or_else(|| anyhow::anyhow!("usage: mkproject <dir> [name | --demo]"))?;
    let name = a.next().unwrap_or_else(|| "Viewer Demo".into());
    let file = if name == "--demo" {
        editor_core::demo::create(std::path::Path::new(&dir))?
    } else {
        gpui_timeline::fixture::make_project(std::path::Path::new(&dir), &name)?.togeda
    };
    println!("{}", file.display());
    Ok(())
}
