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

`parity/` loads the page's own code (vite SSR, loro Wasm) and compares its canonical dump with
`dump`'s. Numbers match within 1e-9 relative, everything else exactly.

    pnpm install                        # at the repo root (web/ dependencies, vite)
    npm install                         # in crates/project (loro-crdt for the bench)
    cargo build --release
    node parity/make-projects.mjs       # writes ../fixtures/parity/*.togeda (checked in; ids and times differ on every run)
    node parity/golden.mjs              # the TS model's answers for them, as files tests/golden.rs reads (no Node there)
    node parity/compare.mjs ../fixtures/parity/*.togeda ../fixtures/big.togeda

It prints PASS or FAIL per file and the first differences; the exit code is 1 on any FAIL. The feature
projects (demo, midi, mix, tempo, automation, takes-session, comments, hostile, bare) are built with
the page's Model and Session. `parity/dump-ts.mjs` holds the TS side and its known-key lists, which
must match the `*_KEYS` constants in `src/read.rs`.

## Bench

    cargo run --release --bin bench -- ../fixtures/big.togeda 5
    node bench-js.mjs ../fixtures/big.togeda
    cargo run --release --bin bench -- --edit ../fixtures/big.togeda 300   # one edit: write, read, timeline, save, memory

## Reading after an edit

`Editor::song()` re-reads only what changed: the doc's events (`subscribe_root`) name the roots and clip ids an edit or
import touched (`read::Dirty`), and `read::ReadCache` keeps every other root's value and every other clip (`Song.clips`
is `Vec<Arc<Clip>>`, shared between reads; change one through `Arc::make_mut` or a new `Arc`). A change of the tempo map
alone recomputes each kept clip's end; a change of the rate, the picture or a Delete Time counter reads all clips again.
Writes not committed yet send no events, so a read then is a whole one, unless the edit says which roots it wrote
(`song_after`, as a tempo edit does). `TOGEDA_VERIFY_READ=1` (or `read::verify(true)`)
compares each such read with a whole one and panics on a difference: run the tests and parity with it.

`Editor::save` never exports a snapshot from the live doc: Loro keeps about a file's worth of memory for each one. It
exports the changes since the last save into a kept copy of the file (`edit::FileSnapshot`).

## Writing (`edit`)

`togeda_project::edit::Editor` writes the same document as `web/src/arrange/model.ts`: tracks, returns, groups, VCAs, clips (move, trim,
split, duplicate, soft delete, gain, fades, look), take lanes and comps, files, sections, tempo and signatures (Time tracks' clips and
locked sections keep their time), and comments in their own doc. `Editor::tx(name, ..)` is one undo step; `undo`/`redo` port undo.ts
(own steps only, a collaborator's newer value is kept, 200 steps, quiet origins). Spans go through `stored()` (Delete Time counters);
`fitsTrack` and `shut` (Protect Track) are checked like the model does.

- `parity/edit-parity.mjs`: one JSON script (`src/edit/script.rs`, `parity/apply-ts.mjs`) runs with the TS model and the Rust Editor on
  each fixture; both outputs are read by both readers and the four dumps must be equal.
- `parity/edit-merge.mjs`: a TS and a Rust replica edit concurrently and exchange updates (they converge); undo keeps a collaborator's
  newer change; the 200-step cap.
- `parity/edit-bench.mjs`: write time and file size on `fixtures/big.togeda`.
- `cargo test`: `tests/edit.rs`.
