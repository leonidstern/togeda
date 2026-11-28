# Togeda's generative side

Material played by people, and helpers, for an agent that writes the parts itself
(Leo 2026-11-28: "add it all as generative side thing so easy to fill or clean";
then "remove recs": Togeda's own rule patterns, rhythm algorithms, `arrange` and
`arrange --like` were removed, since generated takes lost to written ones). Used
by the agents' command line (`togeda patterns`, `togeda pattern`, `togeda score
--file`, `togeda groove`); kept out of the page's build.

| File | What |
|---|---|
| `common.ts` | the `Pattern` shape, General MIDI drum notes, a seeded random, the project's time |
| `groove.ts` | the drummers' MIDI sets (Groove MIDI, Expanded Groove MIDI; CC BY 4.0): fill, index, repeats, feel, clean |
| `lean.ts` | the drummers' sets distilled: every distinct loop and fill, notes inside (kept when the full sets are cleaned) |
| `saved.ts` | parts written by hand, kept to play again or lay as a feel (`togeda groove save`) |
| `vary.ts` | variations of any notes (busier, sparser, ghosts, accents, rotate, swing) |
| `score.ts` | the score plan: chords (7ths, 9ths, sus, slash) and voicings, energy by bar, cues; the project's own drum tracks |
| `index.ts` | the registry (`SOURCES`) and `makeNotes` |

Data lives in `~/.togeda/patterns/` (or `TOGEDA_PATTERNS`), only after
`togeda patterns fill <source>`; `togeda patterns clean <source>` removes it,
`togeda patterns sources` shows what's here.

To add a source: a module that lists `Pattern`s (with their notes inside, or a
`file`), with its licence and credit, and one entry in `SOURCES`. Credits go to the
project's Notes and Credits.txt wherever its patterns are placed.
