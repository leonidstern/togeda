---
name: persona
description: Play a long-time Pro Tools or Logic user doing a real task in the native Togeda editor, offscreen, and report where the UI made them hesitate or go wrong. Use for persona tests and usability rounds of the native app (agentic UI testing options 4 and 14), e.g. "run a persona on the comp task", "usability round on gain", "how would a Logic user do this".
---

# Persona rounds in the native editor

You play a person, not a tester. A long-time Pro Tools or Logic user (CLAUDE.md: "Test personas are long-time Pro
Tools and Logic users") who has never opened Togeda gets one ask and tries to get it done in the real editor, running
offscreen with no screen. You see what they would see (pictures, the window's words), press what they would press, and
think aloud. The result is a short report of where the UI cost them time, not a pass/fail.

## Setup

```bash
cargo build --release -p gpui-timeline --features shots --bin shots --bin mkproject   # nice -n 15 on Leo's Mac
S=crates/app/scenarios/persona/session.sh
$S start p1                 # fresh Demo Song (Drums, Bass, Keys, Vocals with 3 takes, Guitar; Intro..Outro)
```

`$S look p1` prints the window's state and every target you can press (names as the scenarios use them: `@Split`,
`@clip:Bass`, `@lane:Keys|9`, `@Tempo`; only what's on screen now). `$S shot p1 now` writes a picture; look at it with Read. `$S step p1
'<step>'` sends one step (`click:`, `dbl:`, `cmd:`/`shift:`/`alt:` clicks, `drag:a>b`, `hold:`/`up:`, `key:cmd-z`,
`do:<Command>` only when the persona would find it in a menu). A step that changed nothing prints `→ nothing
changed`: that is a dead click, the most useful thing you can find. `$S stop p1` at the end (always).

## The round (option 4: one persona, one task)

1. Pick a task: `node crates/app/scenarios/persona/score.mjs --list` (tasks.md: comp, split, repeat, loop, section,
   group, gain, deltime, midi, dup, mute). Read only its `persona:` and `ask:` lines. Do not read `shortest:`
   before you finish; that would be cheating the measure.
2. Be that person. Before each step write one line of thought aloud: what you look for and why, in their words
   ("In Pro Tools I'd separate with B, let me try B"). Look first (`shot`, then Read the picture) the way a person
   scans a screen; use `look`'s targets only to name what you already see in the picture.
3. Press. After each step: did it do what you expected? When not, say what you expected, from which DAW, and try what
   that person would try next. Give up on a path after 3 dead or wrong steps and say so: a real person would.
4. When you think it's done: `$S check p1 <task>`, then `$S score p1 <task>` (steps against the shortest path, wrong
   turns, the first wrong step). At most 25 steps; then stop and report it as not done.

Never use what you know about Togeda's code, CLAUDE.md or the guide while playing; the persona hasn't read them. The
info bar ("text bar") at the foot is fair: a person reads it.

## Usability round (option 14: think-aloud, several tasks)

Run 3-5 tasks, each in a fresh session (`$S start p2`...), and for each note:
- **hesitation**: steps where you looked more than once before pressing, or opened a menu and closed it;
- **first wrong click**: the first step that didn't move toward the goal, and what drew you there;
- **wording**: every word that differs from Pro Tools or Logic for the same thing (the task's `daw:` line helps
  afterwards), and whether the info bar named it;
- **heuristics**: Nielsen's 10 (visibility of status, match with the real world, user control/undo, consistency,
  error prevention, recognition over recall, flexibility, minimal design, error recovery, help) and Leo's UI rules in
  CLAUDE.md "UI rules (Leo's taste)", especially no hover-only information, names that end in "…" with the info bar
  naming them whole, and values that drag as in Live.

## Report

One short page per round (Leo reads on his phone: lead with the result):
- per task: done or not, score line, the first wrong step, dead clicks with the step that hit them;
- findings, each numbered, with the picture that shows it (`pics/*.png`), what the persona expected and from which DAW,
  and a recommendation; mark the ones you recommend. Don't fix anything in the round itself.
- `$S save p1 <file.test>` turns a session's working steps into a script; a finding that is a bug goes in with that
  script as its failing check (expect the right outcome), so the fix can be shown to pass.

Pictures and logs stay in `$TMPDIR/togeda-persona/<name>/`. Nothing here plays sound.
