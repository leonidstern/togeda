# Doc store: projects' working copies on disk

The Mac app keeps each project's Loro docs as plain files, so the native editor (crates/, Rust) can open a project
without a web view. The old web editor kept its own working copy in IndexedDB (its sync client, gone with the relay
on 2026-12-03) and handed it to the app every time it writes the project's folder copy (`songAssemble`
with `kv`, when the app can `docHandover`). The C++ that wrote them (`DocStore.h`) was removed with the web page's C++ (#623); the native app reads the copies an older
app left in `crates/editor_core/src/migrate/docs.rs` and brings their edits in.

## Layout

```
<data>/Docs/<project>/               the project's doc
<data>/Docs/<project>-comments/      its comments doc
  snap.loro                          a Loro snapshot (doc.export({mode: "snapshot"})); may be missing
  log/000000000012.upd               Loro update bytes written after the snapshot, one per file
  log/000000000012.acked.upd         the same once the server acked it (renamed, never rewritten)
  log/last                           the highest seq ever written, as text: seqs never go back after a compaction
  kv.json                            the sync client's kv, see below
  lock                               the writer's pid, as text, while one holds it
```

`<data>` is the app's data folder (`~/Library/Application Support/DAW Bridge` on a Mac, `DAW_BRIDGE_DATA` when set). A project id is letters,
digits, `-` and `_` only; anything else has no folder.

- **Seqs** are 12 digits, zero-padded, so a plain name sort is the order. Open a doc with `snap.loro`, then every
  `.upd` in seq order (`doc.importBatch`).
- **Acked** means the server has the update (the old relay's acks; the native app now asks the api by version vector). Unacked ones are what still has to be sent.
- **Compaction** writes a new `snap.loro` whole first, then deletes the log files it covers. A crash in between
  leaves updates the snapshot already holds, which Loro imports again without harm.
- **A hand-over** (the window's copy) replaces the doc at once: the new log is written into `log.new` and swapped in.

## kv.json

One JSON object, the same keys as the IndexedDB `kv` store minus the snapshot:

| key | value |
| --- | --- |
| `peers` | the Loro peer ids this computer writes with (strings) |
| `retired` | peers no longer used here |
| `adopted` | peers taken over from another tab or computer |
| `meta:<peer>` | `{"ackedOwn": n}`: how many of that peer's own ops the server had acked |

Unsent edits are a peer's ops past its `ackedOwn` (the snapshot holds them all; the log only what came after it).

## One writer at a time

The process whose pid is in `lock` writes; everyone else only reads. A lock whose process is gone is taken over.

- The app takes the lock for each of its own writes and lets it go right after.
- A native editor takes it when it opens the project (write its pid to `lock` if the file is missing or its pid is
  dead), writes the files itself while the project is open, and deletes `lock` when it closes. While it holds the
  lock, the app's hand-overs fail and the editor's copy wins.
