---
name: design-judge
description: Design judge of the native Togeda editor (agentic UI testing option 7) - pictures of the main screens and close-ups go to a fresh agent that judges them against docs/dev/design-system.md's numbered rules; findings come back grouped by rule. Use when asked for a design check, a design judge round or "does this follow the design system".
---

# Design judge

A reader of pictures and rules, not a pixel diff. ds-check catches raw values in code; the judge catches what only
shows on screen (a color used for the wrong job, uneven insets, words cut, a chosen item off its 2 px inset). The
window's own `looks` lines go beside each picture so the judge spends its time on what they can't see.

## Run

```bash
cargo build --release -p gpui-timeline --features shots --bin shots --bin mkproject   # nice -n 15 on Leo's Mac
F=crates/app/scenarios/design-judge/design-judge.mjs
DIR=$(mktemp -d "${TMPDIR:-/tmp}/design-judge.XXXXXX")
node $F --verify                 # every view opens and every close-up names something on screen (views.md)
node $F prepare "$DIR"           # $DIR/<view>.png, <view>-<n>.png close-ups, and judge.md (the brief)
```

## Judge blind

The judge must not know the code: not you if you wrote or read the screens it looks at. Start a fresh agent with only
`$DIR/judge.md` and docs/dev/design-system.md; it reads each picture (Read the png) and writes one line per finding,
`<view> | <rule number> | <where in the picture> | <what breaks the rule>`, to `$DIR/findings.txt`, under the
`round: <id>` line judge.md gives. Tell it to leave
out what it isn't sure of and to judge from pictures and rules only.

## Report

```bash
node $F report "$DIR"          # reads only this round: judge.md and findings.txt with the same round id
```

Findings numbered, grouped by rule. Before passing one on, check it against the code: a color the rules allow for that
part (Live's yellow track activator is the warning token on purpose), or a finding about a decision in CLAUDE.md, is
dropped with the reason. What stays: each finding, its close-up, and a fix, numbered, the recommended ones marked. New
views go in views.md (`setup:` steps, `look:`, `crop:` names or boxes; `--verify` must pass).
