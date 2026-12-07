---
name: first-click
description: First-click test of the native Togeda editor (agentic UI testing option 15) - for each everyday task, a fresh agent sees only the starting picture and says where it would click first; the point is scored against where the right control really is. Use when asked for a first-click test or "can people find X".
---

# First-click test

Cheap findability check: can a Pro Tools or Logic user tell where to start? One picture can mislead, so treat a miss
as a question for a persona round (the persona skill), not a verdict.

## Run

```bash
cargo build --release -p gpui-timeline --features shots --bin shots --bin mkproject   # nice -n 15 on Leo's Mac
F=crates/app/scenarios/first-click/first-click.mjs
DIR=$(mktemp -d "${TMPDIR:-/tmp}/first-click.XXXXXX")
node $F --verify                 # every task's right control is on screen (tasks.md)
node $F prepare "$DIR"           # $DIR/<task>.png pictures, targets, and asks.md (one run id in all of them)
```

## Answer blind

The one who answers must not know the layout: not you if you read the targets, the code or the guide. Start a fresh
agent with only `$DIR/asks.md`; it reads each picture (Read the png) and writes one line per task, `<id> <x%> <y%>`
(percent of the picture's width and height from its top-left corner), to `$DIR/answers.txt`, and nothing else
there; why it went there, and where it wasn't sure, a line per task in `$DIR/reasons.txt`. Tell it to play a
long-time Pro Tools or Logic user and to answer from the picture alone, never from the window's code or files.

## Score

```bash
node $F score "$DIR" "$DIR/answers.txt"
```

A line per task: `hit` (on the right control), `near` (within 16 pt, the kit's smallest hit size), `miss`, with what
the point would have pressed and how far from the right control it was. The last line counts them.

## Report

The count, then each near or miss: the task's ask, what the agent clicked instead, the picture, and why that spot drew
it (from reasons.txt: a label it read, a Pro Tools or Logic habit in tasks.md's `daw:`). Recommendations numbered, the recommended ones
marked. New tasks go in tasks.md (`--verify` must pass).
