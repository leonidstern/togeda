# Togeda's generative side

Patterns to place in a project, from sources that each live in their own module
(Leo 2026-11-28: "add it all as generative side thing so easy to fill or clean").
Used by the agents' command line (`togeda patterns`, `togeda pattern`); kept out of
the page's build, though `rules.ts` and `algos.ts` are pure and could serve it.

| File | What |
|---|---|
| `common.ts` | the `Pattern` shape, General MIDI drum notes, a seeded random |
| `rules.ts` | Togeda's own electronic patterns: drums by genre, basslines, chords, arps |
| `algos.ts` | rhythm algorithms (Euclidean, additive, every n, deep, complement, cellular automata, Turing machine, probability grids, Markov) and styles learned from loops |
| `lean.ts` | the drummers' sets distilled: loops no rule makes and distinct fills, notes inside (kept when the full sets are cleaned) |
| `groove.ts` | the drummers' MIDI sets (Groove MIDI, Expanded Groove MIDI; CC BY 4.0): fill, index, repeats, clean |
| `pitched.ts` | a bass on the kick or in its gaps, Euclidean arps, motif melodies |
| `vary.ts` | variations of any notes |
| `score.ts` | the score plan: chords (7ths, 9ths, sus) and voicings, energy by bar, cues; shaping notes by it, a player's velocities, the project's own drum tracks |
| `saved.ts` | parts written by hand, kept to play again or lay as a feel (`togeda groove save`) |
| `arrange.ts` | a whole song's plan by genre |
| `index.ts` | the registry (`SOURCES`) and `makeNotes` |

Data lives in `~/.togeda/patterns/` (or `TOGEDA_PATTERNS`), only after
`togeda patterns fill <source>`; `togeda patterns clean <source>` removes it,
`togeda patterns sources` shows what's here.

To add a source: a module that lists `Pattern`s (and makes their notes, or gives
each a `file`), with its licence and credit, and one entry in `SOURCES`. Credits
go to the project's Notes and Credits.txt wherever its patterns are placed.
