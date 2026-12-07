# togeda-project

Reads a `.togeda` project (the zip of `songFile.ts`, or a bare Loro snapshot) into plain Rust data
(`Song`, `src/types.rs`) the way `web/src/arrange/model.ts`, `session.ts` and `collab.ts` read it.
Values the page validates (`peer.ts`) are validated here too (`schema.rs`, `peer.rs`), so bad data
falls back to the same defaults. Keys the reader does not model stay in each entity's `extra` map
(raw JSON), and root containers and `meta` keys it does not know in `Song::roots_extra` and
`meta_extra`, so a writer never drops them.

Modeled: track tree (groups, returns, Main, VCAs, mix groups, protect, off, timebase, in/out, sends,
routes), fx slots, racks, macros, `p:` values; clips (span, fades, gain, warp, take lanes, comp
pieces, MIDI notes with ops, chance, velocity range, lock, alias, CC lanes); automation including
`fx:<slot>:<param>`; tempo map and signatures; sections, markers, scale, grooves; Session View
scenes and slots; the comments doc; `versions.json`; plug-in settings (hash and size).
Kept as validated JSON, not typed: presets, `was`, `offers`, `info`, `pv`, `scorePlan`.

## Build and test

    cargo build --release
    cargo test --release
    target/release/dump file.togeda     # canonical JSON of the whole Song

## Parity with the TypeScript model

The TypeScript model is deleted (2026-12-02). Its answers are frozen in `../fixtures/parity` (crates/fixtures/README.md):
`tests/golden.rs` compares the Rust reader's canonical dump and the Editor's writes with them, numbers within 1e-9
relative, everything else exactly. The known-key lists are the `*_KEYS` constants in `src/read.rs`.

The page still reads projects with `web/src/arrange/model.ts` (the listen view, comment export).
`node web/scripts/reader-parity.mjs` (in local-tests) reads every parity project with it and with this crate and
compares every field both read: tracks, returns, clips, markers, sections, tempo.

## Bench

    cargo run --release --bin bench -- ../fixtures/big.togeda 5
    cargo run --release --bin bench -- --edit ../fixtures/big.togeda 300   # one edit: write, read, timeline, save, memory

## Reading after an edit

`Editor::song()` re-reads only what changed: the doc's events (`subscribe_root`) name the roots and clip ids an edit or
import touched (`read::Dirty`), and `read::ReadCache` keeps every other root's value and every other clip (`Song.clips`
is `Vec<Arc<Clip>>`, shared between reads; change one through `Arc::make_mut` or a new `Arc`). A change of the tempo map
alone recomputes each kept clip's end; a change of the rate, the picture or a Delete Time counter reads all clips again.
Writes not committed yet send no events, so a read then is a whole one, unless the edit says which roots it wrote
(`song_after`, as a tempo edit does). `TOGEDA_VERIFY_READ=1` (or `read::verify(true)`)
compares each such read with a whole one and panics on a difference: run the tests with it.

`Editor::save` never exports a snapshot from the live doc: Loro keeps about a file's worth of memory for each one. It
exports the changes since the last save into a kept copy of the file (`edit::FileSnapshot`).

## Writing (`edit`)

`togeda_project::edit::Editor` writes the same document as `web/src/arrange/model.ts`: tracks, returns, groups, VCAs, clips (move, trim,
split, duplicate, soft delete, gain, fades, look), take lanes and comps, files, sections, tempo and signatures (Time tracks' clips and
locked sections keep their time), and comments in their own doc. `Editor::tx(name, ..)` is one undo step; `undo`/`redo` port undo.ts
(own steps only, another peer's newer value is kept, 200 steps, quiet origins). Spans go through `stored()` (Delete Time counters);
`fitsTrack` is checked like the model does. Protect Track's marks in older files are ignored (removed 2026-12-03).

- The TypeScript model's edit scripts, merges and undo are frozen in `../fixtures/parity/edit` and `scenario`
  (`tests/golden.rs`).
- `cargo test`: `tests/edit.rs`.
