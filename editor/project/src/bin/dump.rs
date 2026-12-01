//! cargo run --release --bin dump -- file.togeda [out.json]
//! Prints the project's canonical JSON (what the TypeScript model's dump is compared with).
fn main() {
    let mut a = std::env::args().skip(1);
    let Some(path) = a.next() else { eprintln!("usage: dump file.togeda [out.json]"); std::process::exit(2) };
    let song = togeda_project::open_song(std::path::Path::new(&path)).unwrap_or_else(|e| { eprintln!("{e:#}"); std::process::exit(1) });
    let json = serde_json::to_string(&togeda_project::canon::canonical(&song)).unwrap();
    match a.next() { Some(out) => std::fs::write(out, json).unwrap(), None => println!("{json}") }
}
