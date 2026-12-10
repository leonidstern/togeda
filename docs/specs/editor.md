# Editor behavior spec (EDT)

How the native editor's features must work, written 2026-12-02 for the editor's unit tests. Each rule has an id
(`EDT-<area>-<n>`, shown below without the `EDT-` prefix, so GRID-7 is EDT-GRID-7); a test that checks it
names the full id in a comment above it. Sources: the guide
(`docs/guide/05-arrangement.md`, `08-mixing.md`), CLAUDE.md's decisions, and the Pro Tools, Logic and Ableton Live
manuals (`docs/reference/TOPICS.md` maps them). "Critique" lines are what long-time Pro Tools, Logic and Live users
expect or complain about on forums; the rule is written so Togeda doesn't give them that complaint. Where this file
and CLAUDE.md disagree, CLAUDE.md wins and this file is fixed.

Beats are quarter notes; 960 ticks a beat. "Main" is the main output.

## GRID: Snap, grid and Nudge

Reference: Pro Tools Edit Modes (Grid, Relative Grid) and Nudge; Logic drag modes; Live's editing grid (Cmd+1/2/3/4).

- **GRID-1** A new project starts on Live's adaptive grid (Medium), Snap on; Option+5 swaps it with the last fixed
  grid.
- **GRID-2** Option+1 makes the grid one step finer, Option+2 one step wider, along Bar, 1/2, 1/4, 1/8, 1/16, 1/32
  (finer from Bar goes straight to 1/4). It stops at the ends (never wraps). Either key turns Snap on.
- **GRID-3** Option+3 toggles triplets: 1/8 becomes 1/8T (two thirds of the step) and back. From Bar it
  first goes to 1/2; the adaptive grid takes triplets as it is.
- **GRID-4** Option+4 turns Snap off and on without forgetting the grid.
- **GRID-5** With Snap off, edits land on the finest place (one tick), never on a coarse grid.
- **GRID-6** A grid id round-trips: "16", "8t", "bar", "auto"; an unknown id ("7", "64") is refused.
- **GRID-7** A clip that sits off the grid keeps its distance from the grid when dragged (Pro Tools' Relative
  Grid). Critique: Logic users hate a clip "jumping" onto the grid on the first drag and losing its feel.
- **GRID-8** The arrow keys move selected clips by the Nudge amount: the grid, a note (1/16, 1/32, 1/64) or a time
  (1, 10, 100 ms). With nothing selected, they move the playhead by the same amount. A group stops whole at the
  project's start, keeping its spacing. A Bar is the bar where the playhead is (3 beats in 3/4).
- **GRID-9** Snap also catches nearby targets within 8 px: clip starts and ends, sections, the loop, the playhead.
- **GRID-10** The grid drawn down the lanes, through clips, on the returns and Main and as notches on the ruler is the
  grid edits snap to at that zoom (Snap off still draws it, as Live): bars a step stronger, a sub-bar grid counted from
  each bar line, a fixed grid finer than 6 pt shown every second line (bars closer than 8 pt every second bar).

## CLIP: Clips

Reference: Pro Tools Editing Clips, Trim tool, Separate, Time Lock; Logic loop pointer and region editing; Live clip
zones.

- **CLIP-1** Moving clips keeps their length and audio; a move straight to another track keeps the time. A clip only
  moves onto a track of its kind (audio on audio, MIDI on MIDI); otherwise it stays on its own track.
- **CLIP-2** Option-drag copies; the original stays where it was. A locked clip can still be copied.
- **CLIP-3** Trimming an edge changes only that edge; the audio stays where it is heard. A start can't be trimmed
  before the file's first sample, nor an end past its last (unless warped/looped).
- **CLIP-4** Rolling edit (Option-drag a shared edge): one clip gets longer by exactly what the other loses; no gap,
  no overlap.
- **CLIP-5** Split at a point inside a clip makes two clips that meet there and play the same audio as before. A
  split point at or outside a clip's edge changes nothing. A drawn fade-in stays on the left piece and a fade-out on
  the right one; neither fades at the cut (Insert Silence and Delete inside a clip the same).
- **CLIP-6** Duplicate (Cmd+D) puts the copy right after the clip(s), end to end, keeping the group's spacing.
- **CLIP-7** Repeat N puts N copies end to end after the selection, as one undo step.
- **CLIP-8** Loop corner: dragging to the right repeats the clip end to end up to the drop point; the last repeat is
  cut short there; dragging back removes repeats.
- **CLIP-9** Lock Clip: a locked clip can't be moved, nudged or trimmed, and the editor says so.
- **CLIP-10** Trim End to Next Clip / Start to Previous Clip meet the neighbor, as far as the audio reaches.
- **CLIP-11** Close Gaps makes each selected clip reach the next selected one on its track.
- **CLIP-12** Delete removes the clips; Cmd+Z brings them back exactly (same place, gain, fades).
- **CLIP-13** Slip (Control+Cmd drag inside a clip) moves the audio under the clip; place, length and fades stay;
  it stops at the file's ends.
- **CLIP-14** Stretch (Control+Cmd drag an edge) keeps the other edge; the clip turns warped and its Seg. BPM is the
  tempo the sound is now read at (twice as long at 120 BPM reads 240).
- **CLIP-15** Spot parses "17.2.3" as bar 17, beat 2, sixteenth 3 and "1:23.5" as minutes:seconds; anything else is
  refused, not guessed.
- **CLIP-16** Fades never overlap past each other: fade-in plus fade-out is at most the clip's length.
- **CLIP-17** A clip fills its grid cells exactly: from its start's bar line to its end's, its row's top to its
  bottom (over the line between tracks), square, with no line round it; every pixel of it is the clip for the
  pointer. A faint seam shows only where one clip ends as the next starts. Tested in edit.rs (`hits_zones_and_tracks`).
- Critique: Pro Tools users expect Separate at the edit cursor (not the playhead) while stopped, and expect Undo to
  bring back exactly what was there. Live users complain that clicking a clip body moves clips by accident: in Togeda
  only the name bar moves a clip.

## SEL: Selection and ranges

Reference: Pro Tools Selector and Edit selection, Shuffle, Cut Time / Insert Time; Logic Marquee; Live time selection.

- **SEL-1** A range is time on a set of tracks; it lights clips and empty space alike.
- **SEL-2** Shift-click extends the range to that point and that track; the tracks between are taken in.
- **SEL-3** Delete on a range removes the audio inside and cuts clips at its edges; audio outside is untouched.
- **SEL-4** Copy then Paste of a range puts the same audio at the paste point, same lengths, same gaps.
- **SEL-5** Paste to Fill Selection repeats the copy across the range, the last copy cut at the range's end.
- **SEL-6** Cmd+D on a range puts a copy right after it, and the range moves onto the copy.
- **SEL-7** Delete and Close Gap (Shift+Delete) takes the range's time out of those tracks only; later clips there
  move earlier by its length, other tracks don't move.
- **SEL-8** Delete Time takes the time out of every track; clips, automation and sections after it move earlier.
  Insert Silence does the opposite. Each is one undo step. Of the sections inside the deleted time, only the last
  stays, moved to the cut, and only when no section starts at either end: never two sections at one place.
- **SEL-9** Restore Last Selection walks back through earlier selections, and forward again.
- **SEL-10** Clicking the tracks never moves the playhead; it sets the insert line. Critique: the most common Live
  complaint from Pro Tools users is the click-moves-playhead behavior.
- **SEL-11** One time selection for the Arrangement and the Detail View (Live; Leo 2026-12-04, "selecting on
  arrangement should select in clip as well?"): a range over a MIDI clip's track shows the same time shaded in the
  piano roll and selects the notes that start inside it; a box drawn in the roll is the Arrangement's range on that
  track. Tested in crates/app's view_tests (`a_time_selection_is_one_for_the_arrangement_and_the_piano_roll`).

## LOOP: Loop and moving around

Reference: Live's loop brace and L; Pro Tools Loop Playback; Logic cycle area.

- **LOOP-1** L with no loop set makes a 4-bar loop from the bar the playhead is in, and turns it on.
- **LOOP-2** L with a loop set turns it on and off without changing it.
- **LOOP-3** L with time selected loops exactly that time; L again on the same loop turns it off.
- **LOOP-4** I sets the loop start, O the end, on the grid drawn; the other end stays if it can, else the loop keeps
  its length. An end at the very start is refused. A drag on the loop strip lands its ends on the grid drawn too.
- **LOOP-5** The brace says whole bars as "4 bars" / "1 bar"; otherwise bars.beats.sixteenths.
- **LOOP-6** The loop is this person's: it is never written into the shared project.
- **LOOP-7** Zoom keeps the point under the pointer still. Zoom to selection (Z) and back (X) are a stack.
- **LOOP-8** While playing, the view pages along with the playhead (or keeps it centered when chosen).
- **LOOP-9** The ruler numbers bars when zoomed out, beats and sixteenths when zoomed in, and minutes/seconds/ms past
  sixteenths.

## TEMPO: Tempo and meter

Reference: Pro Tools tick/sample timebase and Tempo ruler; Logic tempo track; Live warp and time signature changes.

- **TEMPO-1** A step tempo change jumps to the new tempo at its bar; a ramp glides linearly from the change before.
  The project's first tempo is the one at bar 1; a change can't sit at or before it.
- **TEMPO-2** Converting beats to seconds and back returns the same beat (round trip) across steps and ramps.
- **TEMPO-3** A time signature change happens on a whole bar; bars after it count in the new meter (7/8 has 3.5
  beats).
- **TEMPO-4** Bars tracks keep their clips on their bars when the tempo changes; Time tracks keep them at the same
  second. Critique: the most repeated complaint across FL, Studio One and Pro Tools forums is "changing the tempo
  moved my audio"; Time tracks and locked sections are the answer.
- **TEMPO-5** Tempos are whole numbers unless typed: found or default tempos round; "120" not "120.00".
- **TEMPO-6** The tempo is kept in 20..999 BPM. Typed tempo parses "120", "87.5"; nonsense, zero or negative is refused. Typed meter parses "7/8";
  "0/4", "7/0", "7/5" are refused.
- **TEMPO-7** The tempo track shows once the project has a change.
- **TEMPO-8** Locked sections stay at their time when the tempo changes.

## SECT: Sections

Reference: Pro Tools Memory Locations; Logic arrangement markers; Live locators.

- **SECT-1** Text after "@" in a section name is its note for agents; the name keeps only the part before it.
- **SECT-2** Sections are kept in time order; jump keys 1-9 go to the first nine.
- **SECT-3** Moving a section by drag keeps its name and note.
- **SECT-4** A new section without a name gets a made-up one that doesn't clash with existing names (app code; no
  headless test yet).

## ROLL: Piano roll

Reference: Live's MIDI editor (Note Stretch, Fold, Multi-Clip), Logic Piano Roll, Bitwig Inspector.

- **ROLL-1** Double-click adds a note one grid step long at the cell under the pointer, snapped to the grid (1/16
  when the grid is Bar or Off). Cmd places it freely.
- **ROLL-2** Moving notes keeps their lengths and velocities; pitch stays in 0..127 (a move past an end clamps).
- **ROLL-3** Resizing a note's end never makes it shorter than one grid step (one tick with Cmd): it never vanishes
  or turns negative. Resizing the start keeps the end.
- **ROLL-4** Up/down move a semitone; with Shift an octave (clamped at 0 and 127); with a scale, a step in key.
- **ROLL-5** Velocity drag on several notes moves all by the same amount, clamped to 1..127. Critique: Logic users
  complain when multi-note velocity drags flatten everything to one value; relative is expected.
- **ROLL-6** Box select picks notes that touch the box; Shift adds to the selection.
- **ROLL-7** Quantize moves note starts toward the grid by Strength (100% = on the grid, 0% = unchanged) and keeps
  lengths; swing delays every second step.
- **ROLL-8** Rows are 6 to 48 px (20 to start); time zoom keeps the tick under the pointer still.
- **ROLL-9** Controller lanes: one lane shows at a time, picked in the bar over it (Leo 2026-12-02); a stroke
  replaces the points under it, values clamp to 0..1.
- **ROLL-10** With Preview on (Live's switch, Bitwig's Audition; on by default, the person's for every MIDI track),
  a click on a key, a press on a note, a new note and a note moved to another pitch (drag or ↑ ↓) sound that pitch
  for a moment on the clip's track's instrument, playing or stopped. Tested in crates/app's view_tests
  (`a_click_on_a_key_or_a_note_in_the_piano_roll_sounds_it`).
- **ROLL-11** Z zooms to the selected notes (else all of them) and X goes back (Live), while the Computer MIDI
  Keyboard is off (on, Z and X move its octave, ROLL-12). Tested in view_tests
  (`z_zooms_the_piano_roll_to_the_notes_and_x_goes_back`).
- **ROLL-12** Computer MIDI Keyboard (Cmd+K, Live's): A W S E D F T G Y H U J K O L P ; ' play C to F an octave
  and a half up from C3, Z X move the octave, C V the velocity (1, 20, 40 … 120, 127); a key let go after an octave
  change lets go of its own note, on the track its note went to; the window going behind lets go of every held
  note. Text fields and keys with Cmd, Option or Control keep their keys. Tested in
  editor_core::qwerty.
- **ROLL-13** Step input: with the clip's track armed and the song stopped, a note from the computer keyboard goes in
  at the step line (playhead in the clip, else its start; a click on the empty grid moves it), one grid step long;
  keys held together make a chord, and the line moves on a step when every key is up. Playing or not armed, the keys
  only sound. Tested in view_tests (`the_computer_keyboard_steps_notes_into_an_armed_clip`).

## TRACK: Tracks and headers

Reference: Pro Tools track list, Duplicate Track, Make Inactive, Solo Safe; Logic track stacks;
Live group tracks.

- **TRACK-1** A new track goes right after the selected one, named "Audio N" / "MIDI N" with the next free N.
- **TRACK-2** Duplicate Track adds a copy right under it with clips, plug-ins, sends, automation, volume, pan and
  color. The copy is named as the Finder names one: "Bass copy", then "Bass copy 2" (Leo 2026-12-03).
- **TRACK-3** Deleting tracks is one undo step; Undo brings them back in the same places.
- **TRACK-4** Moving tracks up or down one place keeps their order relative to each other.
- **TRACK-5** Track height is clamped to the allowed range; dragging a header drops it between rows.
- **TRACK-6** Make Inactive: the track plays nothing and can't be soloed; the header says "Inactive".
- **TRACK-7** (removed 2026-12-03) Protect Track went: nobody else edits a project; an older file's mark is ignored.
- **TRACK-8** Group (Cmd+G) puts the selected tracks in a new group in the first one's place, order kept; Ungroup
  puts them back.
- **TRACK-9** Hiding a track is per person and hidden tracks still play.

## MIX: Mixer

Reference: Pro Tools Mix window, mix groups and VCA Masters; Logic VCAs; Live mixer and solo rules.

- **MIX-1** Volume text parses "-6", "-6 dB", "0", "-inf"; displays one decimal with a true minus ("−6.0"), and
  "-inf" at silence. Typed values clamp to −60..+6 dB (−60 is -inf).
- **MIX-2** Fader position and dB round-trip; 0 dB sits at the notch (80% of the travel); the top is +6 dB.
- **MIX-3** Pan text: "C" at center, "L50"/"R50"; typed values past 50 clamp to 50, as the volume box clamps; text
  that is not a pan is refused.
- **MIX-4** Double-click or Option-click resets: 0 dB, center, send off.
- **MIX-5** With several tracks selected, a volume move changes each by the same dB, keeping the balance; a track at
  -inf stays there.
- **MIX-6** Solo: soloing a track mutes the non-soloed ones, except Solo Safe tracks, the soloed track's group and
  the returns it feeds. Critique: Live users expect solo to keep the path to returns open.
- **MIX-7** A mix group links volume (relative), mute, solo and selection, never pan or Out.
- **MIX-8** A VCA scales its members' volume on top of their own faders; muting a VCA mutes its members.
- **MIX-9** The Output menu never offers an Out that would make a feedback loop; a loop made anyway (two people at
  once) is flagged when read and plays to Main, so nothing feeds back.
- **MIX-10** Sends: knob position and send level round-trip; return letters are A, B, C, D.

## BROWSE: Browser panel

Reference: Live's browser, Logic's All Files browser.

- **BROWSE-2** File names split into name and extension; a dotfile or a name without a dot has no extension.
- **BROWSE-3** Durations read as m:ss ("1:05").
- **BROWSE-4** Preview in tempo starts on the next beat of the playing project; preview stops when another starts.
- **BROWSE-5** A library error shows words, never a raw error code.

## Findings (2026-12-02 run)

248 tests in `crates/editor_core/tests/spec_*.rs` (run by CI's `cargo test -p togeda-editor-core` and the nightly).

Fixed in the same PR:
- **GRID-7** A clip off the grid jumped onto it on the first drag (`edit::plan_move` snapped the clip's start). It now
  moves by whole grid steps, keeping its distance from the grid (Relative Grid, as the guide already said).
- **ROLL-1** A double-click in the later half of a grid cell put the note in the next cell (nearest line). It now goes
  in the cell under the pointer, as in Live and Logic.

Decided by Leo afterwards (2026-12-03): **TRACK-2** a duplicate is named as the Finder names a copy ("Bass copy").

Spec corrected to the code (deliberate): GRID-2 (Bar to 1/4), CLIP-14 (Seg. BPM), MIX-1/2/3 (text, clamping), MIX-9
(loops refused by the menu, flagged on read), ROLL-1..8 and TEMPO-1/6 details.

Not testable without a window (pointer or drawing code in crates/app; candidates for `shots --test` scripts):
GRID-8 playhead arrows, GRID-9 snap targets, CLIP-2/4 gestures, SEL-2 hit test, SEL-10 insert line, LOOP-6 prefs,
LOOP-7 wheel, SECT-4 made-up names, TRACK-1 "Audio N" names, MIX-4/5/7 gestures and linked moves, MIX-6 and MIX-8
(snapshot/engine: the engine thread's tests), BROWSE-4 preview stop.
