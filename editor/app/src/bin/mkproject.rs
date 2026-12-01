//! Writes a small made-up project folder (a .togeda and real WAV files in Audio Files) to open with gpui-timeline.
//! Usage: mkproject <dir> [name]
fn main() -> anyhow::Result<()> {
    let mut a = std::env::args().skip(1);
    let dir = a.next().ok_or_else(|| anyhow::anyhow!("usage: mkproject <dir> [name]"))?;
    let name = a.next().unwrap_or_else(|| "Viewer Demo".into());
    let f = gpui_timeline::fixture::make_project(std::path::Path::new(&dir), &name)?;
    println!("{}", f.togeda.display());
    Ok(())
}
