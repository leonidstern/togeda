//! The Togeda editor's program: everything lives in the library (src/app/), so tests and other binaries can use it.
fn main() -> anyhow::Result<()> {
    gpui_timeline::app::run()
}
