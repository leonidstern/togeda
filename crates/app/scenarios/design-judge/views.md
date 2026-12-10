# Design judge views (agentic UI testing option 7)

The screens a design judge looks at, each from a fresh Demo Song. design-judge.mjs reads this file: `## <id>`, then
`setup:` (steps, ` ; ` between them, optional), `look:` (what to look at hardest there), `crop:` (close-ups, ` | `
between them: a target name, `A + B` for the box round both, or `x,y,w,h` in points).

## arrangement
look: toolbar, track headers, clips and lanes, the ruler, Main pinned at the foot
crop: Play + Import | Drums + Guitar pan | Main + Main volume

## clip-view
setup: click:@clip:Bass
look: Clip View's row and the waveform well under it
crop: Clip + Clip FX | −6 + Reverse

## piano-roll
setup: do:NewMidiTrack ; drag:@lane:MIDI 1|1>@lane:MIDI 1|5 ; do:InsertMidiClip ; dbl:300,660 ; dbl:520,700 ; dbl:860,640 ; dbl:1100,680
look: the roll's row of fields, keys, notes, the lane at its foot
crop: 0,564,720,336 | 720,564,720,336

## track-view
setup: click:@track:Bass ; click:@Track
look: the device chain and its cards
crop: 0,564,1440,336

## session
setup: do:ToggleSessionView
look: the slot grid, column heads, scenes, the mixer strips, one panel edge to edge
crop: 0,56,720,420 | 720,56,720,420 | 0,476,1440,424

## export
setup: do:Export
look: the sheet: its title, sections, fields, buttons, margins
crop: 300,80,840,740

## comments
setup: do:ShowComments
look: the Chat panel: messages, the box at its foot, its edges
crop: 1040,56,400,844

## audio
setup: do:ShowAudio
look: the Audio pop-up: tabs, rows, numbers, short warnings only
crop: 1080,760,360,140

## history
setup: do:ShowVersionHistory
look: the History panel: Versions and Undo tabs, rows with name and time only
crop: 1040,56,400,844
