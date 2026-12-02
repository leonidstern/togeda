# Fixtures: the TypeScript model's frozen answers

Everything under `parity/` is checked in and was written by the page's own code (`web/src/arrange`, run in Node).
The Rust crates are tested against these files, so `cargo test` needs no Node, and the TypeScript model (now deleted) stays the
oracle. Treat the files as the answers the TypeScript model gave; change them only on purpose.

| File | What |
|---|---|
| `parity/<name>.togeda` | Small projects made with the page's Model and Session: demo, midi, mix, tempo, automation, takes-session, comments, hostile, bare |
| `parity/<name>.dump.json` | The TypeScript model's canonical dump of that project. `crates/project/tests/golden.rs` compares the Rust reader's `canonical()` with it (numbers within 1e-9, the rest exactly) |
| `parity/edit/<name>.json` | `{peer, script, dump}`: a script of edits the TypeScript model ran on that project, and what it wrote. The Rust test replays the script and compares the saved file, read back |
| `parity/scenario/` | Two replicas editing the same project at once (`merge-*.togeda`, `merge.json`), an Undo that keeps a collaborator's newer change (`undo-y.togeda`, `undo.json`), and the 200-step cap (`many.json`) |

The snapshot goldens (`crates/snapshot/parity/out/*.bin`, `.json`) are checked in too and read by
`crates/snapshot/tests/parity.rs`.

`big.togeda` and `media/` (benchmarks only) are git-ignored and never needed by a test.

## Regenerating

They can't be regenerated any more: the TypeScript model and its generators were deleted with the web editor
(2026-12-02). They are the frozen answers. A change to the Rust model that needs a golden changed edits that golden by
hand, in the same PR, saying why.
