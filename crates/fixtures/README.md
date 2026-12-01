# Fixtures: the TypeScript model's frozen answers

Everything under `parity/` is checked in and was written by the page's own code (`web/src/arrange`, run in Node).
The Rust crates are tested against these files, so `cargo test` needs no Node, and the TypeScript model can be deleted
later without losing the oracle. Treat the files as the answers the TypeScript model gave; change them only on purpose.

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

The generators are not deterministic (ids and times), so a regeneration changes every `.togeda`. Run all of it, never one
file, and review the diff: a golden that changes without a reason is a parity break.

```sh
cargo xtask fixtures                      # pnpm install, make-projects.mjs, golden.mjs
node crates/snapshot/parity/run.mjs       # the snapshot goldens (separate)
cargo test -p togeda-project -p togeda-snapshot
```

The Node harnesses (`crates/project/parity/*.mjs`: `compare.mjs`, `edit-parity.mjs`, `edit-merge.mjs`) stay as they
were; they compare the two implementations live and need `cargo build --release` first.
