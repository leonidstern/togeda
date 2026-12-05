---
name: break-it
description: Try to break the native Togeda editor offscreen on purpose (agentic UI testing option 12) - odd orders, interrupted drags, Esc mid-way, Undo storms, hostile projects - checking the editor's invariants after every step and shrinking any failure to the shortest script that still fails. Use when asked to "break it", stress or abuse a feature, or hunt for state bugs in the native app.
---

# Break-it agent

The monkey (`local-tests.sh --monkey`) presses things at random. You press them with intent: you know where bugs live
(half-finished gestures, focus moving away, Undo across a held step, edits on hidden or locked things, values at their
limits) and go there. Same offscreen editor as the persona skill, no screen, no sound.

## Setup

```bash
cargo build --release -p gpui-timeline --features shots --bin shots --bin mkproject   # nice -n 15 on Leo's Mac
S=crates/app/scenarios/persona/session.sh
$S start b1              # or: $S start b1 --hostile   (long names, 50 tracks, odd tempos and signatures)
$S look b1               # state + targets
```

## Invariants: check after every step

`$S step b1 'expect:<key>=<value>'` sends a check (an error answer means it broke). After every step:
- `expect:sane=yes`: the editor's own consistency check (clips on tracks, spans, selection pointing at real things);
  anything else names what's wrong.
- `expect:undo_held=no` (and `expect:pointer_hidden=no` where `state` lists it: it comes with the value drags) once a
  gesture has let go (after `up:`, Esc, a click elsewhere): an Undo step left open or a hidden pointer is a bug.
- A check answers `ok` or `error: …`; `$S step` never calls a check a dead click.

And at the end of a run, or every ~20 steps:
- **Undo all**: note `song_sig` (`$S step b1 'keep:song_sig'` at the start), press `key:cmd-z` until `undo_steps=0`,
  then `same:song_sig`: Undo must bring back exactly what was there.
- **Esc restores**: during a drag or a held value (`hold:`), `key:escape`, then `up:`: the value is what it was before
  the press (`keep:` before, `same:` after) and Redo doesn't offer the canceled step.

## Where to push

- Gestures cut short: `hold:` then `key:escape`, a second `hold:` without `up:`, `key:tab` mid-drag, a menu opened
  mid-drag, Option/Shift/Cmd changing during it.
- Order: delete what is selected in another panel, Undo while a field is picked, Split at a clip's exact edge, edits on
  a muted, locked or inactive track, a take lane while takes are hidden.
- Values at limits: gain past +24 dB, tempo 20 and 999, signatures 1/16 and 32/1, loop length 0, timecode at minute
  boundaries in drop frame.
- Many at once: several clips selected across tracks with different values; the hostile project's 50 tracks.
- Views: Tab to Session View and back mid-gesture, the Detail View hidden and shown, zoom in Settings.

Keep each probe short (5-15 steps) and start a fresh session when the state gets muddy.

## Shrink a failure

When a check fails: `$S save b1 <dir>/broken.test` writes the steps that worked as a script and adds the check that
failed last at its end (an `expect:`, `same:` or `changed:`; a failure you saw only in `look` or a picture needs
its `expect:` added by hand). When the editor stopped (a crash), save writes the script from `$S log` instead: every step that
worked and the one it stopped on (`$S log` shows them all). Then shrink it: delete one step at a time and run `crates/app/scenarios/run.sh <dir>/broken.test` (NO_BUILD=1
when shots is built); keep a deletion when it still fails the same way. Stop when no single step can go. That script,
with its `expect:` stating the right outcome, is the bug report and later the failing test that the fix makes pass
(crates/app/scenarios/, one comment line saying what broke).

## Report

A numbered list: what broke, the shrunk script (a few lines), which invariant caught it, and how likely a person hits
it. Nothing fixed in the run itself. `$S stop b1` at the end (always).
