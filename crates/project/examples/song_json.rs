//! A project's song as JSON, read with the same code the Togeda app reads it with: a `.togeda`, or the Loro bytes
//! `GET /v1/projects/{id}/snapshot` answers. For the page tests in web/scripts (jam-e2e checks what a jam made).
//!
//! ```sh
//! cargo run -q -p togeda-project --example song_json -- <file>
//! ```

fn main() {
    let path = std::env::args().nth(1).expect("song_json <file>");
    let song = togeda_project::open_song(std::path::Path::new(&path)).expect("the song");
    let out = serde_json::json!({
        "bpm": song.bpm,
        "tracks": song.tracks.iter().map(|t| serde_json::json!({ "id": t.id, "name": t.name })).collect::<Vec<_>>(),
        "clips": song.clips.iter().map(|c| serde_json::json!({ "name": c.name, "blob": c.blob, "s": c.span.s, "n": c.span.n, "t": c.span.t })).collect::<Vec<_>>(),
    });
    println!("{out}");
}
