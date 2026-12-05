---
name: feedback-test
description: Turn a Send Feedback report into a failing test (agentic UI testing option 9) - its trace (commands, keys, presses, drags and what each changed) is drafted into a `shots --test` script on the Demo Song, finished until it fails the way the person saw, and kept by the fix's PR. Use when asked to reproduce a feedback item, make a test from feedback, or "turn this feedback into a test".
---

# Feedback becomes a failing test

## Get the feedback

The item as `GET /v1/feedback` gives it (admins; the /waitlist page lists the same): one item's JSON with its `body`
and `context`, or the whole list and its id. The trace lines alone work too, with their names table
(`--names names.json`, `{id: name}`) or `--anonymized` when it was sent without names: the draft refuses bare text, since
nothing else says which of its words are people's. Without "Where you are" ticked there is no trace: say so and ask for
steps instead.

## Draft

```bash
cargo build --release -p gpui-timeline --features shots --bin shots --bin mkproject   # nice -n 15 on Leo's Mac
F=crates/app/scenarios/feedback/feedback-test.mjs
node $F --verify                                     # a trace drafted back into steps makes the same trace
node $F draft item.json --summary "<one line, your words>" --out crates/app/scenarios/feedback/<short-name>.test
                                                     # or: list.json --id 42, or lines.txt --names names.json
```

Each trace line that came from input becomes its step (`cmd`/`cmd-off` → `do:`, `key` → `key:`, `press … at x,y` →
`click:`, `right:`, `dbl:`, `shift:`/`cmd:`/`alt:`, `press … to x,y` → `drag:`, with keys held `drag.alt.shift:`); what the window did on its own stays a
comment under it, with what each step changed (`→ …`) and the trace's flags (`!off`, `!again`, `!error`, `!lag`).

Never commit the report's text or anyone's names: the draft carries only `# feedback <id>` and your one-line summary,
and swaps names (the item's `names` table, or --names) back to their ids in its comments only, whole names, never in a
step's kind, command or keys. Don't paste the person's words into comments
when you finish it either; keep item.json out of the repo.

## Finish it

The person's project isn't here: the ids and points are theirs. Make the steps reach the same state on the Demo Song
(`session.sh` from the persona skill, or `shots --serve`; `targets` lists names): press by name, a hostile project with
`# project: hostile` when the Demo Song has nothing like theirs. Then end with the check of what the person expected
(`expect:` on a readout `state` lists), never of what they saw. Keep the trace lines as comments.

```bash
node $F check crates/app/scenarios/feedback/<short-name>.test             # --runs 20 for a bug that comes and goes
```

`reproduced` (exit 0: a check's comparison didn't hold) is the goal; `not reproduced` (1) means the steps miss the bug
(or it's fixed); `broken` (2) means a step the Demo Song can't do, an unknown readout or a check written wrong (only
shots' `check failed: expect:…` counts as reproduced, so an expect whose own words say "failed:" is broken too). It
refuses (2) a script with no `expect:` line, or one that opens anything but the fresh `open: Demo Song`.

## Keep it

Commit it in crates/app/scenarios/feedback/ with `# feedback <id>` as its first line (a script made from a session
trace says so instead); that folder isn't run by
run.sh, so main stays green. The fix's PR moves it to crates/app/scenarios/ (run.sh and `local-tests.sh --native` run
it from then on) and quotes the check's before and after.
