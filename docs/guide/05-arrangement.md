# Arrangement View

**Edit the way you already know.** Arrangement View is the project's
timeline: tracks top to bottom, time left to right. Editing works as in Pro
Tools: the Selector, Separate, Heal, Batch Fades, Strip Silence, Tab to
Transients (on Option+→ here), Beat Detective (Quantize Audio) and clip gain. Zoom all the way
down to single samples.

![Arrangement View](images/arrangement.png)

## The overview

**See the whole project at a glance.** The strip above the ruler shows the whole project: a thin line per track with
its clips, and the loop along the top. With more tracks than the strip has lines, nearby tracks share a
line, so every track still shows.

- The **box** is what you see below. Drag it to scroll; it keeps its size. Drag one of its ends to set the zoom.
- **Click** anywhere outside it to go there. **Double-click** zooms the
  window, as a double-click on the toolbar does.
- **Cmd+Option+O** hides or shows it.

![The overview](images/overview.png)

## The ruler

**Find your way around.** The ruler has three rows:

- **Sections** (top): named parts of the project such as Intro or Chorus.
  Double-click the strip to add or rename one. Type **@** after the name for
  a note to Claude, such as "Verse @dark, sparse" ([Togeda
  Notes](02-working-together.md#togeda-notes)). Right-click a section to play
  or loop from it. The first nine are numbered: press **1** to **9** to jump
  to one. **Keypad Enter** adds one at the playhead and opens its name. While
  the project plays, it adds one without the name, so you can keep marking.
  **Lock to Time** in a section's right-click menu keeps it at its time when
  the tempo changes. A locked section shows a
  padlock. Click a section to go there, **drag** it to move it, and
  **Option**-click it to delete it. **Section Color** in its menu colors the
  tag, and a faint line runs down the tracks where each section starts.
  **Option+,** and **Option+.** go to the section before or after the
  playhead. A section's menu also edits the project by sections:
  **Duplicate Section** puts a copy right after it, **Move Section
  Earlier** and **Later** swap it with its neighbor, and **Delete Section and
  Its Time** takes it out of the project. Each moves every track's clips and
  automation with it, in one undo step. The **Sections** list in the browser
  panel shows them in order, each with a thin bar in its Section Color. Click
  one to go there, or drag it above or below another to move it in the
  project. **Option**-drag copies it there instead. Drop it on its own lower
  half for a copy right after it.

  ![The Sections list in the browser, the Chorus selected](images/browser-sections.png)
- **Bar numbers**, one row as tall as the time ruler: drag up or down to
  zoom, and sideways to scroll. Double-click to fit the whole project. A
  click anywhere in the row plays from there.
  While the project plays, the jump waits for the next step of **Launch
  Quantize** (1 Bar to start), so the music stays in time. With a range selected, small blue flags
  mark its start and end. Drag one to move that end. While stopped, drag
  the playhead's triangle to move the playhead; while playing, a click on
  it is a click on the bar numbers like any other. Small marks like these (flags, the
  triangle, clip edges, fade handles, the loop brace's ends) take a press
  a little way off them, and the info bar says which one is under the
  pointer.
- **The loop brace** is the thin bar along the foot of the bar numbers, so
  the numbers stay readable. Drag its ends or its middle. It's light blue
  when the loop is on and gray when it's off. While it's on, a dark line
  runs down the tracks at each end. To draw a new loop, press
  along the row's bottom edge, hold for a moment, then drag, so a slip while
  clicking doesn't make one. **L** loops the selected clips, or turns the
  loop on and off. Right-click the brace for time commands on the
  loop's bars: **Copy**, **Cut Time**, **Paste Time**, **Duplicate Time**,
  **Delete Time** and **Insert Silence**. A film project shows the picture's timecode in this row
  too.

Under the tracks, the **time ruler** counts minutes and seconds
from the project's start along its tempo.

The bar numbers are lighter than the tracks:
each number sits beside a line, and beats read 1.2, 1.3, 1.4.
When zoomed out, every few bars are numbered; zoomed in,
the beats and then the sixteenths get numbers too, as bars.beats.sixteenths
(**3.2**, **3.2.3**). However far you zoom, the place at the left edge stays
on the ruler, so it always says where you are.

Selected time is light blue: a range lights the time it covers
on each track, whole clips and empty space alike, with the grid showing
through and a thin blue line at each end. A selected clip keeps its color
and waveform; its track's lane lights up a step. The clip open
in the piano roll or Clip View below stands out: its body takes a
quieter light blue under its colored name bar, and the notes you select in the
piano roll show on it in the track's color.

**Click to edit, not to jump.** Only these rows, and a picture track's
filmstrip, move the playhead. A click on the tracks selects instead. It
leaves a thin cyan line on that track, on the grid, that slowly fades in and
out so you can find it. Hold **Shift** to place it freely. A click on a clip's
left or right edge puts it exactly on that edge. Over a selected clip the
line is dark. Selecting time, picking a clip or pressing **Esc** clears it.

This line is the **insert line**. While the project
is stopped, edits at one point use it instead of the playhead:

- **Cmd+E** (or **B**) splits the clip under it.
- **Cmd+V** pastes there, on the track under the mouse if it's over one.
- **D** and **G** fade to and from it.
- **Option+Shift+[** and **Option+Shift+]** trim a clip's start or end to
  it.

Without an insert line, or while the project plays, they use the playhead.

**Space** and the **Play** button start there too. The playhead
jumps to the insert line and plays on. The line stays, so the next **Space**
starts at it again. With time selected, play starts where the selection
starts. If you move the playhead after the click, with the bar numbers, a
section, a typed position or a second **Stop**, play starts at the playhead
until you click the tracks again. **Esc** clears the line. Togeda keeps the line
with the project: open the project again and **Space** still starts there.

The right end of the info bar shows where the pointer is on the timeline,
snapped as a click there would be. Over the
tracks a faint line under the pointer shows the same place: where a click or
a drag will start on the grid. Hold **Shift** (no snap) and it goes away.

Tempo, time signature, loop start and loop length are fields in the toolbar.
Drag them up or down, scroll over them, or click to type. Tempo and time
signature show the values at the playhead. A change there edits the tempo or
signature in force at that point.

**Set the loop where you are.** Press **I** to start the loop at the insert
line and **O** to end it there, like in and out points in a picture editor (Live keys: **Cmd+F10** and
**Cmd+F11**; Logic keys have none).
While playing, they set it at the playhead. Right-click the loop fields for
**Set Loop Start**, **Set Loop End** and **Loop Playback**.

## Song Tempo and time signatures

**Ramps, steps and odd bars.** A project can change tempo and time
signature as it goes, and the song's tempo is an automation
lane of Main. There is no tempo track: open Main's lane chooser and pick
**Song Tempo** (or choose **Show or Hide Song Tempo** in the View menu). The
tempo line is drawn over Main's row or in a lane of its own, like any other
automation. Time signatures sit in a thin **Signature** strip under the
ruler, which shows by itself once the project has a change, or with **Show
or Hide Time Signatures** in the View menu. Right-click the ruler for **Add
Tempo Change at…** and **Add Time Signature Change at Bar…**.

![Song Tempo on Main with a ramp, a step and a 7/8 bar](images/tempo-track.png)

- **Add a tempo change**: double-click the Song Tempo line where it should
  change, at the height of the new tempo. It lands on the grid. Or
  right-click and choose **Add Tempo Change at…** to type the BPM.
- **Change one**: drag its square up or down for the tempo (hold **Shift**
  for fine steps) or sideways to move it. To type a tempo, right-click it
  and choose **Edit Tempo…**.
- **Step or Ramp**: right-click a change. A step jumps to the new tempo. A
  **Ramp from the Change Before** glides there in a straight line, as an
  accelerando or ritardando.
- **Remove one**: double-click or **Option**-click its square, select it and
  press **Delete**, or right-click and choose **Delete Tempo Change**.
- **Time signatures**: double-click the Signature strip at a bar and type
  the signature, such as `7/8`. Double-click a signature to change it, and
  right-click it to delete it. Bars after a change count in the new
  signature, and the grid and bar numbers follow.

Every change is saved in the project and undoes in one step.
Tracks set to **Bars** (below) follow the tempo: their clips stay on their
bars, and warped clips speed up and slow down with it. Tracks set to **Time**,
spotted clips and locked sections stay where they are heard. Exports
and the comment markers' MIDI file carry the whole tempo
map. A DAWproject file opened into an empty project brings its tempo and
signature changes along.

## Clips

**Edit fast, the way you're used to.** A clip has two zones:

- **Move**: drag a clip by its **name bar** at the top. A narrow clip
  keeps what matters: under 120 pixels its loop count goes, under 40 its name
  gives way to a dark grab strip (drag it to move the clip), and under 8 it's
  just its color.
  Hold **Option** to copy it, **Shift** to drag without snapping. A copy
  starts only after the pointer has moved a little further than a move does,
  so an Option-click that slips doesn't leave a duplicate. A clip off the
  grid keeps its distance from the grid as it moves. A drag straight up or down to another track keeps its time, even if
  your hand drifts a little sideways. Drop clips below the last track and
  each gets a new track of its own kind. Press **Tab** while
  dragging to carry them into Session View and drop them on slots. The arrow
  keys move the selected clips by the **Nudge** amount (below).
- **Select time**: drag anywhere in a clip below its name bar, or on empty
  space, the empty area under the last track too (drag up from there to take
  the tracks above). See [Selecting a range](#selecting-a-range) below.
- **Trim**: drag a clip's left or right edge. Where two clips meet,
  **Option**-drag the edge to move the edit. One clip gets longer and the
  other shorter, with no gap (a rolling edit). **Option+Shift+[** and
  **Option+Shift+]** trim the selected clips' start or end to the insert
  line. The pointer shows what a drag will do: a bracket on an edge, a fade
  pointer on a fade handle. Where the audio file itself starts or ends, the
  info bar says so, such as "the file starts here: it can only get
  shorter".
- **Slide the audio** inside a clip: **Control+Cmd**-drag
  anywhere in a clip. The audio moves under
  the clip while its place, length and fades stay, so you can pick a
  different take of a loop or line up a hit without trimming. It stops at
  the file's start and end, and the info bar says how far it went.
- **Stretch**: **Control+Cmd**-drag a clip's edge.
  The other edge stays and the same audio
  plays faster or slower to fill the new length, so a music cue fits a
  picture hit in one drag. It works by [warping](07-warping.md): a clip that
  wasn't warped turns Warp on in Complex, which keeps the pitch, and its
  Seg. BPM shows the new speed. It snaps unless you hold Shift. One Cmd+Z
  puts it back.

  ![A clip stretched from its end to 125%](images/clip-stretch.png)
- **Select several clips**: **Shift**-click or **Cmd**-click them.
- **Split**: **Cmd+E** or **B** at the insert line (or the playhead), or
  right-click and choose **Split Here**. **Cmd+D** duplicates, and
  **Delete** removes.
- **Separate at every hit or grid line**: right-click a clip or a range and
  choose **Separate Clip › At Transients** or **On Grid**. At Transients cuts
  just before each hit, with
  the sensitivity you last used in [Quantize Audio](#quantize-audio). On Grid
  cuts on every line of the grid you snap to, or on every beat when Snap is
  off. Nothing moves and no audio is lost, so the pieces play as before.
  With a range, only the range is cut. One Cmd+Z puts the clip back. A cut
  that would make more than 1,000 pieces changes nothing and says how many:
  select less or widen the grid.
- **Repeat**: **Option+R** asks how many times, then places that many copies
  end to end after the selected clips or range, in one undo step.
- **Spot**: **Option+P** (or **Spot Clip…** in the right-click menu) asks for
  a start, in bars (`17.2.3`) or time (`1:23.5`), and moves the selected
  clips there. With a picture track, it asks for a timecode. See
  [Spot](04-picture.md#spot). The menu also has **Move Clip Start to
  Playhead** and **Move Clip End to Playhead**.
- **Rename**: double-click the clip's name bar, or press **Option+Shift+N**:
  the name opens right on the bar, in its own size. Type and press **Return**, or **Esc** to leave it. You can
  also click the name in Clip View.
- **Loop**: drag the **loop corner** (the circular arrow at the right end of
  the name bar) to the right. The clip repeats end to end up to where you let
  go, and the last repeat is cut short there.
  Drag the corner back to remove repeats. The repeats are ordinary clips, so
  you can move, trim or delete any one of them. One moved on its own leaves
  the loop.
- **Fades**: drag the small squares at a clip's top corners. Drag the diamond
  up or down to bend the curve, and double-click it to make it straight
  again. A new audio clip (a dropped or imported file, a pasted piece) starts
  and ends with a 4 ms fade, so its edges never click. Drag the squares to
  change them like any fade.
  For exact lengths and shapes, use the [Fades dialog](#the-fades-dialog).
- **Lock**: **Lock Clip** in the right-click menu keeps the selected clips
  where they are. They can't be moved, nudged or
  trimmed until **Unlock Clip**, and a note says so if you try. A locked clip
  says **Locked** before its name. The lock is saved in the project.
  An **Option**-drag still copies a locked clip.
- **Normalize…**, under **Process** in the right-click menu, sets clip gain
  so each selected clip peaks at the level you type (−1 dBFS to start with).
  Or so the loudest of them does, and the others keep their balance. The audio file doesn't change.
- **Trim to the next clip**: the **Trim** submenu has **Trim End to Next
  Clip** and **Trim Start to Previous Clip**, which make the selected clips
  meet their neighbor on the track, as far as their audio reaches.
- **Close Gaps** makes each selected clip reach the next selected one on its
  track and puts a 10 ms crossfade where they meet.
- **Mute**: **Control+M** mutes the selected clips, or
  use **Mute** in Clip View or the right-click menu. A muted clip is grey,
  says **Muted** before its name, and is silent. The track stays on.
- **Color**: right-click a clip and choose a color under **Clip Color**.
  **Track Color** goes back to the track's. Select time across clips and pick
  a **Clip Color** to color only that part: the clips split at the selection's
  edges, one Undo step.
- **Reverse**: **Option+Shift+R**, or **Reverse** in Clip View, plays the
  selected clips backwards. The clip stays where it was, just as long. Togeda
  writes the reversed audio as a new file in the project's Audio Files, with two seconds
  extra on each side so you can still trim it. **Cmd+Z** goes back.
- **Consolidate**: **Option+Shift+3** turns the clips in a range, or the
  selected clips, into one new clip per track, as they sound there, with clip
  gain, fades, crossfades and warping. Gaps become silence. The track's fader
  and plug-ins aren't printed. On a MIDI track (**Cmd+J** in the Live key
  set) the MIDI clips join into one MIDI clip: every note stays
  where it played, a looping clip's repeats are written out, controller
  lanes come along and gaps become empty bars. It takes the first clip's
  name and color, and one **Cmd+Z** brings the clips back. With audio and
  MIDI tracks selected, each track does its own kind.
- **Audio only**: Reverse, Normalize, Strip Silence, Quantize Audio, Fades,
  Crossfade, Separate Clip, Slice to MIDI Track and Render with Plug-in work
  on audio clips. With only MIDI clips selected they're greyed, and their key
  says why in the info bar.
- **Snap targets**: with Snap on, a dragged clip, edge, fade, range, loop or
  section also snaps to things nearby: another clip's start or end, a
  section, the loop or the playhead, within 8 pixels. The tag by the pointer
  names what it snapped to, such as "10.1.1 · playhead". While a clip or
  its edge holds there, a blue line runs down the tracks at that place.
- **Drag past the edge**: drag a clip, an edge, a range, a fade, an
  automation point, the loop brace or one of its ends, or a section to the
  edge of the timeline and the view scrolls along, faster the further past the edge you go.
  Keep going over the browser or past the window: it keeps scrolling while
  you hold. Clips and ranges also scroll up and down. In a zoomed-in Clip
  View the **S** and **E** flags, warp markers and selected time do the same.
- **Grid**: new projects start on the **adaptive** grid, which follows the
  zoom: **Narrowest**, **Narrow**, **Medium**, **Wide** or **Widest** lines
  apart, whatever the zoom. **Option+1** narrows it, **Option+2** widens it,
  **Option+3** switches it to triplets and back (1/8 to 1/8T), **Option+4**
  turns Snap on or off and **Option+5** switches between the adaptive grid
  and the last fixed one. The **Snap** pop-up in the toolbar has every grid,
  adaptive and triplets too. With Live keys these are **Cmd+1** to **Cmd+5**.
  The lines you see are the grid you snap to, at every zoom: down the
  tracks, through clips and as small notches on the ruler above the loop, so
  a loop or an edit always lands on a line you can see.
  The right-click menu of a clip, a range or an empty lane ends
  with the grid: **Snap to Grid**, **Adaptive Grid**, **Fixed Grid** (8, 4
  and 2 Bars, 1 Bar, then 1/2 to 1/32), **Narrow Grid**, **Widen Grid** and
  **Triplet Grid**.
- **Snap off for a moment**: hold **Cmd** while you drag and the drag ignores
  the grid; with Snap off, **Cmd** brings it back for that drag. **Option**
  copies a clip once you've moved it a few pixels, so a small slip on a click
  never makes a copy.
- **Live keys' mouse**: with the Live key set, **Shift+click** on a clip's name
  bar takes every clip between it and the selected one, **Cmd+click** adds or
  removes one, **Shift+Option+drag** slides the audio or notes inside a clip
  (a MIDI clip that loops doesn't slide) or selects time on its name bar,
  **Shift+drag** an edge stretches the clip, and **Option+scroll** makes the
  track under the pointer taller or shorter. A click on the loop brace picks
  it and selects its time: then the arrows move it, **Cmd+↑** / **Cmd+↓**
  double or halve it, **Cmd+→** / **Cmd+←** add or take off a grid step and
  **Cmd+Shift+L** selects its time again. **Option+→** / **Option+←** move the
  insert line to the next or previous clip edge.
- **Nudge**: the **Nudge** pop-up next to Snap sets how far the arrow keys
  move clips: the grid, a note (1/16, 1/32, 1/64) or a time (1, 10 or 100
  ms, or one frame with a picture track). With nothing selected, the arrows move
  the playhead by the same amount.

**Waveforms you can read.** Zoomed out, a waveform shows its average loudness solid and its peaks in a
lighter shade around it. Where the peaks reach only a few pixels past the
loudness, as in a steady tone, the waveform is all solid. Waveforms have a
faint center line, so a quiet stretch still shows where the clip is. A peak
that reaches full scale (clipping) gets a red mark at its tip.

![A clip looped by its corner on Keys](images/loop-clip.png)

**Every detail in Clip View.** Select a clip to see it in **Clip View** at
the bottom. Double-click it to bring Clip View back when Track View is
showing. One row holds everything, and the waveform takes the rest of the
width with its fades, gain line, warp markers and **S** and **E** flags always
drawn. A thin line in the track's color runs down the row's left edge, and the
clip's name bar on the timeline turns dark with its name in the clip's color,
so you always see which clip you're editing.

- At the row's start: **Clip | Track**, the clip's color and its name (click
  to rename). At its end: **Mute**, **Reverse**, **Zoom to Clip** and **Hide**.
- **Start** and **Length** trim the clip, as dragging an edge does. The audio
  stays where it is. Type a value in bar.beat.sixteenth, or drag up and down.
  With a picture in the project, **Start** reads and takes timecode. To put
  Start or End at the playhead, right-click the row and choose **Set Clip
  Start to Playhead** or **Set Clip End to Playhead**. To move the clip, drag
  it.
- **Warp**, its mode and **Seg. BPM** always show, so you see at a glance how
  the clip plays.
- The waveform sits on the same grid as the piano roll: every other bar a
  shade lighter, bar and beat lines, in every theme.
- Then pick what to work on: **Gain and Fades**, **Warp** or **Clip FX**.
  Grabbing a fade or the gain line on the waveform picks Gain and Fades;
  grabbing a warp marker picks Warp.
  - **Gain and Fades**: **Gain** in dB with the −6 to +6 steps, **Fade In**
    and **Fade Out** in ms, the fade shape and **Loop**. Drag a fade's value up
    or down and its steps grow with it: a few ms on a short fade, 50 ms on a
    fade over a second. Hold **Shift** for fine steps, or double-click to type
    it. **Loop** makes an audio clip repeat:
    turn it on and drag the clip's right edge past the end
    of its audio, and the clip as it was plays again and again. A small notch
    in the clip's top edge marks each pass. Turn it off and the clip plays
    straight through again, cut at the audio's end.
  - **Warp**: the [warp settings](07-warping.md).
  - **Clip FX**: see [Render a plug-in onto a clip](08-mixing.md#render-a-plug-in-onto-a-clip).
- Select several audio clips and Clip View edits all of them: a typed Gain, the −6 to +6 steps (each clip from its own
  gain), fades and their shape, Loop, Warp, its mode, Transpose and
  Formants.

On the clip's waveform, drag to select time on the clip. It's the
same range as in the arrangement, so **Delete**, **Cmd+E**, **Cmd+X** and
**Cmd+C** act on it. A click on the bar numbers above it moves the
playhead.

To look closer, **Cmd+scroll** or pinch over the waveform to zoom at the
pointer, and scroll to move along. Or drag down on the bar numbers to zoom
in, up to zoom out, and sideways to move along. Double-click them
to see the whole clip again. Zoom out past the clip to see the rest of its
file, dimmed. Drag the **S** and **E** flags on the bar numbers to move where
the clip starts and ends; the audio stays
where it plays. They snap to the grid; hold **Cmd** to move them freely.

![Clip View](images/clip-view.png)

## Selecting a range

**Select any time, on any tracks.** Drag across time in a clip below its
name bar, or on empty space, and up or down over the tracks you want. The time is lit on each of those tracks. Hold
**Shift** while dragging to turn off snapping. **Esc** clears the range.

- **Shift**-click extends the range to that point, and to that track. Drag a
  range's left or right edge to change just that end.
- The info bar shows the range's **Start**, **End** and **Length**. Click one
  to type a new value.
- **Control+P** and **Control+;** move the range to the track above or below.
  Add **Shift** to take that track in as well (Mac).
- **Cmd+Option+Z** (**Restore Last Selection**) brings back the clips or range
  you had selected before. Press it again to go further back.
  **Cmd+Option+Shift+Z** goes forward again.
- **Select All After Insert Line** (right-click on empty space) selects the
  clips that start at or after the insert line, or the playhead. It works on
  the selected tracks, or on every track with none selected.

![A range over Bass and Keys](images/range.png)

The edit keys on a range:

- **Delete** removes the audio in it and cuts the clips at its edges.
- **Cmd+C** and **Cmd+X** copy or cut just that audio. **Cmd+V** pastes it at
  the start of the range, or at the insert line on that track.
- **Cmd+Option+V** (**Paste to Fill Selection**) repeats what you copied
  across the range, the last copy cut at its end.
- **Option+Shift+T** (**Trim to Selection**) trims the clips to the range.
- **Cmd+D** puts a copy right after it, and the range moves onto the copy.
- **Cmd+E** splits the clips at both edges.
- **Shift+Delete** (**Delete and Close Gap**) takes the range's time out of
  just those tracks. Their later clips move up.
  **Insert Silence on These Tracks** in the range's menu does the opposite.
- **Cmd+J** (**Heal**) joins pieces of one clip that still sit end to end,
  for example after an unwanted split. It works on the selected clips or the
  clips in the range.
- **L** loops it, **Z** zooms to it, and **Export** can export just it
  (**Range** › **Selection**).

### Deleting or adding time in the whole project

**Cut a bar, add an intro, everything follows.** Select a range of that
length on any track, and use:

- **Delete Time** (**Cmd+Shift+Delete**): takes that time out of every track.
  Everything after it, with its automation, sections, comments and tempo
  changes, moves up to close the gap.
- **Insert Silence** (**Cmd+I**): adds that much empty time at the start of
  the range on every track. Clips across it are split, and everything from
  there moves later, comments and tempo changes too.

- **Cut Time** (Live keys: **Cmd+Shift+X**; Logic keys: **Control+Cmd+X**): Delete Time that keeps what it
  took on the clipboard.
- **Paste Time** (Live keys: **Cmd+Shift+V**; Logic keys: **Control+Cmd+V**): adds the copied time at the
  start of the range (else the insert line, else the playhead) with the copy
  in it, on the tracks it came from. Everything after it moves later.
- **Duplicate Time** (Live keys: **Cmd+Shift+D**): the range's time again
  right after it, on every track, with its automation and sections.
  Everything after it moves later, and the range moves onto the copy, so
  pressing it again repeats it again.

All of them are in a range's right-click menu and the loop brace's, and undo in one step.

To play the loop's bars twice:

1. Right-click the loop brace.
2. Choose **Duplicate Time**. The bars are copied right after the loop, and
   the rest of the song moves later. The range stays
selected after the undo. The loop moves with the project. Comments stay where
they were. When two people use them at the same moment, both apply, and a clip
someone moves meanwhile keeps its move.

### Going to the next hit

**Jump from hit to hit.** With Pro Tools keys, **Tab** moves the playhead to the next hit in
the selected track's audio, such as a drum hit or the start of a note or word,
or to the next clip edge, and **Option+Tab** goes to the one before
(**Cmd+=** switches Arrangement and Session View there). With Logic keys, **Control+.** and **Control+,**.

- With Logic keys, **Control+.** and **Control+,** go to the next and
  previous hit, and **Shift+→** and **Shift+←** select up to it.
- Add **Shift** to select from the playhead up to the hit, or to extend a
  range to it. With a range, it looks at the range's tracks.
- To split right on a hit, select up to it, then press **Cmd+E**.

### Crossfades

**Seamless edits.** Where one clip ends and the next starts, a crossfade
blends them so the edit doesn't click. The clip before fades out while the
next fades in. Use
**Crossfade** (**F**; **Cmd+Option+F** in the Live key set; or right-click):

- **On selected clips**, every edit between them gets a 10 ms crossfade that
  ends right at the edit, so a drum hit or word that starts there plays in
  full. With one clip selected, both of its
  edges get one.
- **When you drag** an audio clip over the end or start of another on its
  track, the overlap becomes a crossfade instead of a hard cut. Drop it end to
  end with another and the edit gets a 4 ms crossfade. Undo takes back the
  move and its crossfade together.
- **With a range** over an edit, the crossfade covers the whole range on
  both clips: the clip before fades out from the range's start, the clip
  after fades in up to its end. Each plays on across the edit as far as its
  audio file has more. A range with no edit in it fades in the clips that
  start inside it and fades out the clips that end inside it.

**D** fades a clip in from its start to the insert line, or the playhead.
**G** fades it out from there to its end. With a range, they fade up to its
end and from its start. These are Fade from Start and Fade to End.

![A crossfade across an edit on Bass](images/crossfade.png)

A crossfade is drawn as an X across the edit: the fade-out and the fade-in
cross, with one square where they meet. Drag that square up or down to bend
both curves together: up keeps more of both sounds where they cross, down
less. It uses audio from just before the second clip's start and just after
the first clip's end. So it reaches only as far as those clips have more
audio. Between two different sounds it is equal power. At a cut in one
recording, where both sides are the same sound, it is equal gain, so the
level stays even. To change its length, select the time it should cover and
press **F** again. **Fades › Delete Fades** in the
right-click menu (**Cmd+Option+Delete**) takes the crossfades off the
selected clips' edits. Every
other clip edge already gets a short fade so it doesn't click.

### The Fades dialog

**Exact fades, in batches.** **Cmd+F**, or **Fades…** in the right-click
menu, opens the Fades dialog for
the selected clips or the range:

- **Fade In** and **Fade Out**: on or off, the length in milliseconds and the
  shape (Linear, Equal Power, Fast Start or Slow Start), with a picture of
  the curve.
- **Crossfades**, where selected clips meet: the length, the link (**Equal
  Power**, **Equal Gain**, or **Automatic**: equal gain across a cut in one
  recording and equal power between different audio), and where it sits:
  ending at the edit, centered on it, or starting at it. With a range, the
  crossfade covers the range.

An end that is a crossfade keeps it, and each fade reaches only as far as the
clip has audio. **Apply** makes all of it one undo step. **Save Preset**
keeps the settings under a name on this Mac. Click a preset to load it.

![The Fades dialog](images/fades-dialog.png)

### Strip Silence

**Clean up a recording in seconds.** **Cmd+U**, or **Strip Silence…** in the
right-click menu, opens the Strip Silence panel for the selected clips, or
the part of them inside a range. It floats over the
timeline, so you see what it will do while you change it. The audio that
would go is dark, and each piece that would stay has a white outline.

- **Threshold**: audio quieter than this counts as silence. The clip's gain
  counts.
- **Minimum Silence**: a quiet part shorter than this stays, so short gaps
  between words don't cut a phrase up.
- **Minimum Clip**: a loud part shorter than this goes, such as a click or a
  breath.
- **Start Pad** and **End Pad**: kept before and after each loud part, so the
  attack and the tail stay.

**Strip** takes the quiet parts out and leaves the rest where it was.
**Separate** cuts at the same places and keeps all the audio. Each is one
undo step, and the new pieces stay selected. The new edges get the usual
short fade, so they don't click. The panel stays open, so you can strip more
clips. **Close** or **Esc** closes it.

![Strip Silence](images/strip-silence.png)

### Quantize Audio

**Tighten the groove.** **Quantize Audio…**, in the right-click menu of a
range or a clip, moves the hits in a recording onto the grid. Select a range across the tracks to tighten, or
their clips, then open it:

- **Method**: **Slices** cuts the audio at each hit and moves the pieces.
  **Warp Markers** puts a warp marker at each hit instead and stretches the
  audio between them. Nothing is cut. A clip that wasn't warped is warped in
  Beats mode at the project's tempo, so it plays as before.
- **Find Hits In**: **All Tracks**, or one track, such as the kick or the
  snare, whose hits decide. Every selected track is cut, or pinned, at the same
  places, so tracks recorded together, such as a multitrack drum kit, stay
  in phase.
- **Grid**: 1/4 to 1/32, or 1/8 and 1/16 triplets. Hits move to the nearest
  line, counted from each bar.
- **Strength**: how far each hit moves toward its line (100% is all the way).
- **Swing**: how late every other line sits. 100% is a triplet feel.
- **Sensitivity**: how quiet a hit may be and still count. Turn it down when
  quiet ghost notes or bleed get cut.
- **Fill Gaps** (Slices): each piece starts earlier in its own audio to fill
  the gap a move leaves. Every cut gets a crossfade, 5 ms by default, that
  ends at the cut, so no hit is heard twice.

**See it before you apply it.** The dialog sits at the bottom right, with
the selection zoomed to fill the timeline beside it. The timeline shows each
hit as a yellow line, and a dark line where it will go. The count is under
the settings. **Apply** is one undo step.

![Quantize Audio](images/quantize-audio.png)

**Fix the hits by hand.** A hit Togeda missed, or one it found in bleed, is a
click away. While the dialog is open:

1. To take a hit away, click its yellow line.
2. To add one, Option-click where it should be.

The count says how many you changed ("By hand: 1 added, 2 removed"), and
**Reset Hits** throws your changes away. They stay while you change the
other settings. **Separate** cuts the clips at the hits, as they stand,
without moving anything, so you can move or delete the pieces yourself.

![Quantize Audio with a hit added by hand](images/quantize-hits.png)

### Find a loop

**Ask for the loop, get it on its own track.** To find the best loop in a long
take, right-click the clip, choose **Ask Agent…** and type what you want, for
example "a clean 4 bar loop from this take". Claude ranks the take's loops by
how cleanly they repeat, puts the best on its own track warped to its bars,
and repeats it. Its edit comes with **Before**, **After** and **Revert** in the
Chat, like any agent edit.

## Clip gain

**Even out a part before any plug-in.** The dashed line in Clip View is the
clip's gain. Use it to tame a loud word in a vocal, for
example.

- **Drag the line** up or down to change the whole clip. The **Gain** field
  does the same, and the **−6**, **−1**, **+1** and **+6** buttons beside it
  change it by that many dB.

![The Gain field with its step buttons](images/clip-gain-steps.png)
- **Click the line** to put a point on it, then **drag the point** to shape
  the line. The level goes straight from one point to the next, and holds the
  first and last points' levels before and after them.
- **Double-click** a point, or **Option**-click it, to remove it. Right-click
  for **Add Gain Point** and **Clear Gain Points**.
- **Control+Shift+↑** and **Control+Shift+↓** raise or lower the selected clips' gain by 1 dB.

A clip with points shows its line on the timeline too, and its waveform
follows it. The points stay on the same sound when you trim, split or copy the
clip.

## Tracks

**Build and organize your session.**

**Audio or MIDI, you pick.** An audio track holds recordings and audio files.
A MIDI track holds MIDI clips: notes you edit in the piano roll and play
through an instrument. Each keeps to its own kind, so the piano roll and the
note tools are only ever on MIDI tracks, and audio never lands on a MIDI
track. A MIDI track's header says **MIDI**.

![+ Audio and + MIDI above the track headers, a MIDI track under an audio track](images/add-tracks.png)

- **+ Audio** above the headers (**Cmd+T**; Pro Tools keys: **Cmd+Shift+N**) adds an audio track, and
  **+ MIDI** (**Cmd+Shift+T**; Pro Tools and Logic keys: **Cmd+Option+Shift+T**) a MIDI track. Both are in the **Track**
  menu too, and in the right-click menu of an empty lane or of the empty space
  under the track headers (where it says "Drop files and plug-ins here"),
  each with its key. The new track's name
  opens for typing. Type a
  name and press **Return**, or just press **Return** to keep "Audio N". A
  line in the track's color runs down the left of each header. Drag a header
  to reorder. Double-click a track's name to rename it there, or right-click
  a header to rename, color or delete the track.
  Click a header to select its track, **Shift**-click another to select every
  track between them, and **Cmd**-click to add or remove one.
  One track is always selected, so Track View always shows a chain: a project
  opens with its top track selected, and deleting the selected track selects
  the one above.
  Dropping files on an empty "Audio N" track names it after the first file,
  and the whole drop is one **Cmd+Z**. Audio dropped or pasted onto a MIDI
  track gets a new audio track of its own.
- Clips move and paste only onto tracks of their kind. Dragged over the other
  kind of track, a clip stays on its own track.
- **Duplicate Track** (**Option+Shift+D**, or right-click a header) adds a
  copy right under the track, named like "Bass copy", as the Finder names a copy (then "Bass copy 2"). The
  copy has the track's clips, takes, Session View clips, plug-ins with their
  settings, racks, sends, Input and Output, automation, volume, pan and
  color. Click a track's header and press **Cmd+D** to
  duplicate the track (clicking the header lets go of selected clips).
- **Compact headers.** Each header has the name on one line, with the chat
  button at its end. Under it is **Out**, where the track plays, then the plug-ins on one line. On the
  right is a small grid: the track number, **S** and the record dot (**Record Enable**, red while armed), with volume and pan
  under them. The number is grey while the track plays and fades when it is off. Values you haven't changed (**Out Main**, **0.0**, **C**) are drawn fainter, so the ones you changed stand out. Click **Out** to pick another track or Main. A long name ends in "…", and the info bar
  shows it in full.
- **Make a track taller for more.** From about one and a third times the standard height, a track shows **In**
  (what it records) under **Out**, then every plug-in on a line of its own. Headers never grow by themselves:
  the height you give a track is the height it keeps.
- On the right of each header: the track number turns the track on and off
  (mute), **S** solos it, and the two boxes under them set volume and pan.
  Drag them or scroll over them (**Shift** for 0.1 dB steps), click to type an
  exact value, and double-click or **Option**-click to reset. The thin bar is the
  level meter.
- **Option+=** and **Option+-** make all tracks taller or shorter. Drag a
  header's bottom edge for one track, or **Option+Shift**-drag it to resize
  every selected track. **Cmd+Option+=** and **Cmd+Option+-**, or **View** ›
  **Track Height** (Taller, Shorter, Standard, Fit Track in Window), change
  the selected tracks.
- **Option**-click a track's number or **S** to mute or solo every track.
  To make a track **Solo Safe**, choose **Solo Safe** in its header's menu
  or **Track** › **Solo Safe**, in every key set. With Pro Tools keys
  **Cmd**-click **S**, with Logic keys **Control**-click **S**; with Live
  keys **Cmd**-click **S** adds the track to the solo, as in Live. Soloing
  other tracks never mutes a Solo Safe track, handy for a reverb return or a
  click. A lock shows beside its **S**. Solo Safe is saved in the project.
  Soloing stays yours.
- **Cmd+Option+Up** and **Cmd+Option+Down** move the selected tracks up or
  down one place, each press one undo step. It's also in the header's menu.
- **Make Inactive** in the header's menu turns a track
  off. It plays nothing, its plug-ins stop running in the Togeda
  app, and it can't be soloed. Its header greys out and says
  **Inactive**. **Make Active** brings it back. Use it for a track you want
  to keep but not hear, and to free CPU on a big project.

  ![An inactive Drums track](images/inactive-track.png)
- While renaming a track, **Tab** saves the name and opens the next track's,
  **Shift+Tab** the one before.
- A new track goes right after the selected one. Click a track's header and press **Delete**
  (or **Cmd+Delete**, or **Delete Track** in the header's right-click menu) to delete the
  selected tracks, in one undo step. With clips selected, Delete takes the clips first.
  A project always keeps one track, so the last one stays.
- **Cmd+Option+F** (**Find Track…**) finds a track by name and scrolls to it.
- **Main** is the last row. When there are more tracks than fit, Main stays
  at the bottom of the view, and the tracks scroll behind it. Scrolled all
  the way down, it sits under the last track again. Its header
  keeps the same height and doesn't list plug-ins: click it, and its
  plug-ins show in Track View below.

![Track headers: Drums made taller shows In and each plug-in](images/inserts.png)

### Timebase: Bars or Time

**Music on the grid, sound on the picture.** Each track follows the bars or stays at its time. Right-click a header and pick **Timebase**:

- **Bars: Follows the Tempo**: when the tempo changes, the track's clips,
  take copies and automation stay on their bars, so a part played at 120 BPM
  still starts on bar 9 at 100 BPM.
- **Time: Stays at Its Time**: they stay where they're heard instead, at
  the same second, and the bars move under them. The header shows **Time**.
  Use it for dialog, effects, a recorded band without a click, or anything
  cut to picture.

**Set All Tracks to Bars** and **Set All Tracks to Time** change every
track at once. Tracks are Bars until you choose, except in a project with a
picture. There, audio tracks are Time and sections are locked to their time,
until you choose otherwise. The timebase is saved in the project.

![Timebase menu, a Time track and a locked section](images/timebase.png)

### Inserts

**Your whole chain, right on the track.** Under **Out** are the track's plug-ins, in the order they play. At the
standard height they share one line, and **+2** means two more are in Track View. On a taller track each one gets its
own line.

- The square turns a plug-in on and off. Filled is on, and an outline with a
  grey name is off. **Missing** or **Failed** in yellow means it isn't running for
  you.
- A plug-in that delays the sound shows its latency at the end of its line,
  such as **50.0 ms**, so you can see which insert makes the track late.
  Togeda lines the track up with the others for you either way.

![An insert with its latency](images/insert-latency.png)
- Click a name to open its **Plug-in Window** and see that plug-in in
  **Track View**. Click it again to close the window. Right-click for the same menu as the plug-in's
  **···** in Track View: **Show Plug-in Window**, **Turn Off**, **Swap…**,
  **Show in Track View**, **Load Preset**, **Save Preset…**, **Fold**,
  **Move Left** and **Right**, **Group Plug-ins** and **Delete**. See
  [Presets](08-mixing.md#presets).
- **Swap…** puts another plug-in in its place, keeping its place, rack and
  on/off. The browser shows your plug-ins to pick from, and the insert is
  outlined in blue until you do. It needs the Togeda app, which lists your plug-ins.
- Drag an insert up or down to reorder it, or onto another track's header to
  move it there, racks too. Hold **Option** to copy it instead, settings and
  all. A preset dragged from the browser lands where you drop it. Drop a
  plug-in or an insert anywhere on a track's lane and it goes at the end of
  that track's chain; drop it below the last track for a new track with it
  (an instrument gets a MIDI track named after it).
- **+**, or **+ Add Plug-in** on a track with none, opens the browser on
  **Plug-ins** to add one at the end: a blue line marks where it goes,
  and a double-click or **Return** puts it there. See
  [Plug-ins and racks](08-mixing.md#plug-ins-and-racks). You can also drag
  one in from the browser's **Plug-ins** section.
- Drag a track header's bottom edge down to see all its inserts and the **+** under
  them. When they don't fit, the last line says how many more there are and opens Track View.
  Double-click the header's bottom edge to go back to the standard height. Tracks size only from
  their headers: on the timeline the line between tracks is just a line.
- A rack takes one line, with the number of plug-ins in it.

## Recording

**Get the idea down while it's fresh.** Record a vocal sketch, a guitar
line or your synth straight onto a track, over the project as it plays.
Every take lands on its own take lane, so nothing you recorded before is
lost.

To record:

1. Pick what the track records: its **Input** (see below). A new track's
   Input is **None**, so nothing records by accident.
2. Click the record dot on the track's header (**Record Enable**): it turns red. With none
   picked, Togeda records on the selected track if it's empty. Takes are
   audio, so they go on audio tracks: MIDI tracks have no record dot.
3. Click **Record** in the toolbar, or press **R** or **F9**. The project
   plays from the playhead and the take records.
4. Click **Record** again, or press **R**, to stop.

The take plays at once, as **Take 1**, **Take 2** and so on, ready to comp
(see [Takes](#takes)).

**Never lose a take.** The Togeda app writes each take to disk while it
records, so a crash or a full disk keeps what you played. When the disk has
room for less than about ten minutes of recording, the info bar says so as
the take starts. If the disk fills up mid-take, recording stops there and
the take up to that moment is kept. If it can't go into Audio Files, the
info bar says where it is safe, so you can make room and import it.
A take has no length limit: past 4 GB it turns into an RF64 file by itself,
and your Mac doesn't go to sleep while you record.

**Loop it, pass after pass.** With Loop Playback on, recording keeps
looping. Each pass lands as a take of its own,
on its own lane, and the last whole pass plays on the track. Ride the synth's knobs
or sing the line again, then comp the best bars (see [Takes](#takes)). A
last pass shorter than a second is dropped.

![Recording the third pass of a loop](images/loop-record.png)

![Each loop pass on its own take lane](images/loop-takes.png)

**Play in time.** Turn on **Click** (Transport menu, **Keypad 7**) and
Togeda ticks on every beat, the first beat of each bar higher, following the
song's tempo changes and signatures. Only you hear it: it never goes into a
take, an export or the meters. Under **Recording** in the Audio menu, pick its
sound (**Beep** or **Wood**), its level, and **Only While Recording** to keep
it quiet while you just play back.

**Count yourself in.** With **Countoff** on (Transport menu, **Keypad 8**),
Record first clicks **1 Bar**, **2 Bars** or **4 Bars** (the Audio menu) at
the tempo where you start, in silence. Then the project plays and the take
starts on the beat. Stop during the count stops it. While it counts, the
Record button blinks and the position counts down to the start,
such as **−2.1.1**.

**See what you're recording.** While a take records, it shows in red on its
track from where it started to the playhead, and its waveform draws in as it
comes, so you see the level and the gaps while you play. The record dot of the
track that records breathes, so you can tell it from a track that is only armed.

**Replace just the bars you missed.** To punch in:

1. Select the time to replace (drag in a lane or the ruler).
2. Choose **Transport › Punch In/Out**, or press **Cmd+Shift+P**. A red bar
   marks the range in the ruler, with red lines down the tracks.
3. Press **Record**. The project plays from a bar before the punch-in, with
   Countoff first if it's on, and you play along.
4. Stop when you like. Only what fell inside the red range lands on the
   take lane, so the bars around it stay as they were.

Press **Cmd+Shift+P** with no time selected to turn the punch range off or
on again. Each pass round a loop gets its own punched take.

**Play through your plug-ins without the lag.** With **Low Latency
Monitoring** on (Audio menu), plug-ins with more than 5 ms of
latency on the recording track and on Main switch off while a take records,
so what you play comes straight back. They come back when you stop. The
Audio menu names the ones it switched off; instruments always stay on.

**Pick what a track records.** A track's **Input** is on its header when the track is tall enough, and in its
right-click menu or on its strip in Session View. It is one of:

- **None**: the start for every track. It records nothing.
- **Microphone**: your computer's input, in mono.
- **Another track**: what that track plays after its fader, in stereo and in
  time, with nothing to calibrate. Print a bus, a send or your outboard
  synth while you play with its knobs (see
  [Outboard gear](03-togeda-app.md#outboard-gear)).
- **In 1-2**, **In 3-4** and so on: your audio interface's inputs, in stereo,
  in the Togeda app on a Mac (see
  [Record from your interface](08-mixing.md#record-from-your-interface)).
  They show once the Audio menu's Hardware Interface has an interface.

**Land every take on time.** On the Audio menu's **Input** tab,
**Calibrate** measures how late a take arrives:

1. Connect an output of your interface to an input with a cable, and turn
   your speakers down.
2. Click **Calibrate**. Togeda plays a short sound and listens for it.

Takes from the microphone are moved back by what it measured. Until you
calibrate, Togeda uses an estimate, and the Audio menu says so. In the Togeda
app the microphone needs no cable: the app beeps out of your speakers and
hears it through the mic.

![Calibrate in the Audio menu](images/calibrate.png)

- Use wired headphones or your audio interface. Bluetooth is too slow to
  play in time, and the Audio menu warns you.
- To hear yourself without delay, use your interface's direct monitoring,
  or Input Monitoring in Native.

## Takes

**Comp the best take, bar by bar.** When a track has several takes, the
track plays the first one and the others stay hidden. **U**, or **Show Takes**
in the track's right-click menu, shows them as lanes under the track.

**Pick a take like an output.** A track with takes has a **Take** chooser in
its header, under **Out**. It says which take plays ("2 of 3"), or **Comp of
3** when parts of several play. Click it to play another take whole, to
**Copy Selection to Main**, or to **Show Takes**.

To build a comp:

1. Drag across a range on a take lane, below the take's name.
2. Press **Shift+Option+↑**, or click **Copy to Main** on that lane.

That part of the take now plays on the track, over what played there before. Repeat on other
takes and ranges until the comp sounds right. Each part of a take that plays
is tagged **Used** on its lane. Copy to Main with nothing selected uses the
whole take, and double-clicking a take lane selects the take under the
pointer. Use the play button on a lane to hear just that take.

To get rid of a take, double-click it on its lane and press **Delete**. With
a range dragged on a take lane, **Delete** takes only that part out of the
take. Right-click inside the selection for the same **Delete**. Where the
comp plays that take, the track keeps a copy as its own clip, so the comp
sounds the same. **Cmd+Z** brings it back.

**Takes edit like clips.** A take's name bar moves
it onto another take lane, or onto the track itself, where it plays in place
of what was there. **Option** copies it. Its edges trim it, its corners
set fades, and Clip View works on it too. The comp keeps sounding the same:
whatever it played from the take before the edit stays on the track as the
track's own clip.

## MIDI clips and the piano roll

**Write notes right on the track.** A MIDI track holds MIDI clips: notes, not
audio. Open one in Clip View and its piano roll shows the notes on a grid,
with the keys down the left, the bars along the top and each note's velocity
underneath. Agents can write notes too, through the same project file, and
you refine them here.

**See the part at a glance.** On the timeline a MIDI clip is its track's
color with its notes dark, like a waveform, spread over the clip's height, so a kick
pattern, a bass line and a chord part read apart before you open them. A small notch in the clip's top edge marks each place its loop starts
over, and a name too long for the clip wraps onto a second line instead of
being cut. Selected time turns light blue with the notes dark, as on audio
clips.

![MIDI clips on the timeline: notes in each track's color, a velocity build in Build kick and Build roll, loop marks in the hats](images/midi-clips.png)

**Play it on the instruments you own.** Add a plug-in instrument to a MIDI
track, the same way you add an effect: in its Track View, **Add Plug-in**
opens the browser's **Plug-ins**; pick an instrument (**Category** › **Synth** narrows the list, or search its name; Audio Units, VST3 and CLAP instruments, through the
Togeda app's Plug-ins). The instrument goes first on the track and plays its
notes, live and in every export; effects after it process its sound. A MIDI
track without an instrument, or with its instrument switched off, plays a
plain test tone so you can still hear the pitches and timing.

**Start anywhere.** Start the project in the middle of a long note, jump, or
loop back, and the instrument plays the notes already sounding there,
struck again where playback starts: a synth with a slow attack fades in
from there, as if you pressed its keys.
Delete or move a note while it
sounds, or let one run past the loop's end, and it stops: nothing hangs.
Put a note back under the playhead while playing (Undo of a delete, a
paste) and it sounds at once, without waiting for the next play.
Change the tempo while playing and the playhead stays on its beat (while
recording, stop first: a take keeps one tempo).

![A bass line in the piano roll, under the Bass and Keys MIDI tracks](images/piano-roll.png)

To start:

1. Click **+ MIDI** above the track headers, or choose **Track › New MIDI
   Track** (**Cmd+Option+Shift+T**).
2. Double-click an empty spot on it, or press **Cmd+Shift+M** (Insert MIDI
   Clip). You get a one-bar clip there, or a clip across the selected time.
3. Double-click the grid in Clip View to add a note.

In the piano roll:

- **The keys light as the song plays.** A key takes the track's color
  while one of its notes sounds.
- **Click a key** to hear it and select every note of that pitch. **Shift**
  adds them to the selection, and a drag down or up the keys selects a range
  of pitches.
- **One selection for both.** Select time over a MIDI clip in the
  Arrangement and the piano roll shades the same time and selects the notes
  that start in it; drag a box in the roll and that time is selected on the
  Arrangement too.
- **Click and play from there.** Click an empty spot on the grid and press
  **Space**: it plays from that time (the nearest grid line; **Cmd**-click for
  exactly there), as a click on the tracks does, and the insert line shows
  there on the clip's track. After a box, it plays from the box's start.
- **Double-click** the grid to add a note one grid step long, and
  **double-click a note** to delete it.
- **Preview** in the bar above the roll (on to start) plays what you touch on
  the track's instrument: a key you click, a note you click or add, and a
  note you move to another pitch with the mouse or **↑ ↓**, each note as long
  and as loud as it is. Turn it off to
  edit in silence; it stays as you left it for every MIDI track.
- **Play notes from your Mac's keyboard.** Transport › **Computer MIDI Keyboard**
  (**Cmd+K**) turns the letter keys into a piano: **A S D F G H J K L ; '**
  are the white keys from C3, **W E T Y U O P** the black ones, **Z X** move an
  octave down and up, and **C V** change the velocity. They play the armed
  MIDI track, else the selected one, and Record and Capture MIDI take them as
  a controller's. Text fields keep their keys, and so does any key with Cmd,
  Option or Control.
- **Step input.** With the clip's track armed and the song stopped, each
  note you play on the Computer MIDI Keyboard goes into the clip at the blue step line, one grid step long:
  keys held together make a chord, and the line moves on a step when you let
  go. It starts at the playhead (else the clip's start), and a click on the
  empty grid moves it there.
- **Drag a note** to move it in time and pitch. Drag its **right edge** to
  change its length, or its **left edge** to move its start. **Option**-drag
  copies it.
- **Drag on the empty grid** to select notes in a box, and **Shift** adds to
  the selection. **Delete** removes the selected notes, **↑ ↓** move them a
  semitone (with **Shift** or **Cmd+Shift**, an octave; with Logic keys
  **Option** and **Option+Shift**, while **Shift+↑ ↓** select the highest or
  lowest note of each chord), **← →** move them a grid step, and
  **Cmd+A** selects every note. Notes stay between C-2 and G8: a move that
  would take one past them doesn't happen, so a chord keeps its shape.
- **Drag a stem** in the velocity lane to set that note's velocity. With
  several notes selected, they all change by the same amount. Zoomed out,
  where stems stand closer than 4 pixels, the lane draws the curve without
  its dots; zoom in to see each note's dot again.
- Notes snap to the toolbar's grid, or to sixteenths when the grid is Bar,
  Frame or Off. Hold **Cmd** to place them freely.
- **Cmd+scroll** or pinch to zoom, scroll to move through the pitches, and
  **Shift+scroll** to move along the clip. Drag **down or up on the ruler**
  to zoom in or out around that spot, and sideways to scroll.
  **=** and **−** zoom in and out too. Zoomed out, the bar numbers go every
  2, 4 or 8 bars so they never crowd. A click on the ruler still moves the
  playhead.

**Room for every note.** Make the rows taller or shorter: drag **sideways on
the keys**, or **Option+scroll** over the roll. Rows start at 20 pixels and go from 6 to 48,
and from 14 pixels up every white key shows its name. For more of the roll,
**drag the Detail View's top edge** (the line above its row) up;
drag it down for more tracks. Double-click the edge and the
Detail View takes all the room there is, leaving the ruler and a track above
it; double-click again for its starting height. Its height stays as you left it in each
project, and the row height everywhere, for you only.

![The piano roll made taller by dragging the Detail View's top edge up](images/piano-roll-tall.png)

**One row, values in fixed places.** The row over the piano roll holds the
clip and what your hand is on. Its left half never moves:
**Clip | Track** and the clip's name, then **Start**, **Length** and **Loop**
with the loop's start and length. Its right half follows you:

- Select notes and it shows their **Pitch**, **Start**, **Length**,
  **Velocity** and **Chance**. Type a value and
  every selected note takes it, or drag a name up or down to move them all
  by the same amount. **Start** moves the selection so its first note starts
  there. A field says **Mixed** when the notes differ.
- With nothing selected it shows the note count.

At the row's end: **Grid** (1/4 to 1/32), **Draw** (**B**), **Snap to Key**
(with a scale), **Preview**, then **Mute**, **Zoom to Clip** and **Hide**.

**Play in key, shape fast.** The roll sits on the timeline's grey with the
notes in the track's color, as strong as their velocity; selected notes turn
white. Right-click the roll for the rest:

- **Scale ▸**: pick the project's key and scale (A Minor, F♯ Dorian…). Rows
  in it are a step lighter and its root a step more, **↑ ↓** move notes a step
  in key, and agents are told the scale.
- **Fold**: the word in the corner above the keys. Click it to step through
  **All**, **Notes** (only the rows that have notes) and **Scale** (only the
  scale's rows).
- **Draw** (**B**): drag across the grid to draw a note in every grid step, click
  a note to delete it, and drag across the velocity lane to paint velocities.
- **Set Clip Start to Playhead**, **Set Clip End to Playhead** and **Lock
  Clip for Agents**.
- **Quantize Notes to Grid** (**Cmd+U**), and **Quantize Settings…** for
  the grid, groove, strength and swing. **Apply** works on the selected
  notes, or on every note in the clip when none are selected, as one Undo
  step. To ramp, squeeze or scatter velocities, paint them in the velocity
  lane or ask an agent (`togeda transform … velocity|spread`).

**Drums by name.** A drum track's clip (its role is Drums, it plays a kit
Togeda made, or it's called Drums, Beat, Kit or Perc) opens in the same roll
with the pads' names on the keys (Kick, Snare, Open Hat…) and only the rows
it uses.

**Play with someone else's feel.** Quantize can follow a groove heard in a
reference track instead of the straight grid: where each 16th really lands
and how hard it hits. Agents keep a reference's groove in the project
(`togeda music <file> --groove-to <project>`), then pick it in **Tools ›
Groove**. **Feel** sets how far the velocities follow the
groove's accents.

**Keep your hands on the keys.** In the piano roll, **Shift+← →** makes the
selected notes a grid step shorter or longer (with **Option**, a fine step),
**Cmd+D** puts a copy of them right after themselves, and **0** deactivates
them: they stay, grey, and don't play until you press **0** again.
**Cmd**-drag a note up or down to change its velocity without going to the
lane. **Option+1** and **Option+2** make the grid finer or wider, **Option+3**
turns triplets on and off and **Option+4** turns snapping off and on, as
everywhere in Togeda. With two or more notes selected, small markers sit
over the ends of the selection on the ruler: drag one to stretch or squeeze
the notes' timing.

**Bring MIDI in, take it out.** Drop a .mid file on the timeline, or use
Import, and each of its parts lands on a MIDI track from that bar (onto the
MIDI track under it, when you drop it on one). **Save as MIDI File…** in the
clip menu saves the selected MIDI clips as a .mid, a part per track.

**See the parts together.** Select MIDI clips on up to eight tracks (Shift-
or Cmd-click them) and the piano roll shows all of them, each in its track's
color. You edit one at a time: its notes are
bright, the others faint behind it. Click another clip's note, or its name
over the ruler, to edit that one instead.

In the piano roll, **Z** zooms to the selected notes (or all of them) and
**X** zooms back.

**Show the lanes you need.** The bar on the roll's foot names the lanes:
**Velocity**, **Chance**, **Pitch Bend**, **Mod Wheel** and **More** for the
other controllers. A dot marks a lane that has data in this clip. Click a
name to show that lane (it lights grey); one lane shows at a time, and the selected notes'
value reads at the bar's right end. Drag the line between the notes and the
lane up or down to make the lane taller or shorter (double-click it for the
standard height). In a short Detail View the lane closes to its bar.

**Chance and velocity range.** Show the **Chance** lane, then drag a note's
stem down so it plays only some of the time. In the velocity lane, **Cmd**-drag a stem to give the note a range: it
plays up to that much softer, at random. Each play rolls again.

**Bend it, sweep it, hold it.** The lanes also draw pitch bend, the mod
wheel and any controller. Click **Pitch Bend** or **Mod Wheel** on the lanes'
bar, or **More** for **Expression**, **Sustain**, **Volume**, **Pan**,
**Brightness**, **Breath** or **Pressure**. Drag across the lane to draw a
line; drag a point to move it, double-click a point to delete it, and
right-click the lane to clear it. The clip's instrument plays the lanes
live and in every export; start anywhere and it gets each lane's value
there first. A track without an
instrument ignores them.

**Notes that change as the loop plays.** Ask Claude for them (**Ask
Agent…** on the notes): a note can repeat 2 to 16 times inside its own
length (a hi-hat roll from one note), speeding up or slowing down, and play
only on some passes of the loop: the first only, all but the first, or every
second, third or fourth. The roll draws
repeats as ticks inside the note, and a note on some passes only with a
dashed top edge.

**Stay in key.** Once the project has a scale, notes you add, paint or drag
land on its nearest note (Snap to Key). Hold **Cmd** to place one off the
scale. Drum tracks are left alone.

**One part, many places.** Select a MIDI clip and choose **Duplicate as
Alias** in its menu, or select several and choose **Link as Aliases**: the
clips now play the same notes, and a note edit in any of them changes all of
them. Their name bars say **Alias**. **Unlink Alias**
makes a clip its own again, with its notes as they are.

**Loop** in the clip's settings repeats part of the clip to its end. Drag the brace on the piano roll's ruler to move the loop
or change its length. The clip itself moves, trims, splits, copies and
repeats like any audio clip, and its notes go with it.

### Drum kits from audio

**Play your own loop from the keys.** In Togeda for Mac, right-click an audio
clip and choose **Slice to MIDI Track**. Each piece becomes a pad of a drum
kit in Apple's AUSampler, on a new MIDI track. A MIDI clip plays the pads exactly where the audio played them,
so it sounds the same. Then move, quantize, repeat or rewrite the notes.

- **At Transients**: a real drum kit. Each hit is cut just before it, with
  the sensitivity you last used in [Quantize Audio](#quantize-audio), and
  named by its sound: Kick, Snare, Hat, Open Hat, Tom, Cymbal or Perc. The
  pads sit on the keys General MIDI uses for them (Kick on C1, Snare on D1,
  Hat on F#1); a second or third sound of one kind, and any Perc, goes from
  C5 (84) up, so no pad lands on a key that means another drum. Hits that
  sound alike share one pad, and each note plays it at the hit's own
  velocity and right on the hit, so a busy beat comes out as a handful of
  pads you can swap or tweak. A hit with more room before the next one
  than its pad's sound gets a pad of its own, so no note goes quiet before
  the next hit. Hats and cymbals share a pad only when they
  sound very close.
- **On Grid**: a pad for each grid line of Snap, in order from C1 (36), as
  an MPC chops a loop.
- **New Drum Kit from Clips**: a pad for each selected clip, named by its
  sound. Use it for one-shots: a kick, a snare and a hat you've cut by hand.

Each note lasts as long as its slice, and the pads crossfade where they
meet, so the kit plays the loop back whole. A warped clip is cut from the
audio as you hear it at the project's tempo, so its pads fit their places. The audio clips are muted, not
deleted, so you can compare them. One Cmd+Z takes it all back. A kit holds
up to 85 pads.

**Hits hidden under other sounds.** Togeda also listens to the hits apart
from the tones around them: a ghost note on the snare, or a soft hat on the
ring of a loud one, counts as a hit even with a pad or a bass held under the
drums. The same hits show in Quantize Audio and Separate at Transients.

Each pad is a WAV of its own in the project's Audio Files ("Loop Kick",
"Loop Snare 2", "Loop Slice 01"). On someone else's Mac the kit plays once
those files have come down with the project. Until then its plug-in card
says the sounds aren't on this computer yet.

### Convert to MIDI

**Hum it, get the notes.** Sing a line, play a riff, beatbox a groove or bring
in a chord loop, then turn it into MIDI you can edit. Select audio clips, or
time on audio tracks, right-click and choose **Convert to MIDI**:

- **Melody**: one voice or instrument as notes. The pitch is read frame by
  frame, so a slide belongs to the note it reaches and a held note with
  vibrato stays one note.
- **Drums**: each hit as a note on its General MIDI key (Kick on C1, Snare
  on D1, Hat on F#1, Open Hat, Cymbal, Toms and Perc).
- **Beatbox to Drums**: mouth sounds as drums. A low thump is a Kick, a
  hiss a Hat, a crack a Snare.
- **Chords**: a chord a beat, played as a bass note and a triad, named in
  the info bar ("C Am F G").

A new MIDI track goes under each source track, named after it ("Vox
Melody", "Loop Drums"). The audio stays where it was and keeps playing, so
you hear both. Put an instrument on the new track, or mute the audio. One
Cmd+Z takes it all back.

The panel sets how it listens:

- **Sensitivity**: higher keeps quieter notes and splits on softer attacks.
- **Shortest Note**: anything shorter joins its neighbor.
- **Snap to Grid** and **Amount**: note starts move toward the grid, by
  that much. Off keeps the timing you played.
- **Pitch Bend**: a melody's slides and vibrato go in the clip's pitch bend
  lane (±2 semitones), so the instrument sings them.
- **Snap to Key**: notes a little off the project's scale (or the key the
  notes say, when it's clear) move onto it. Far-off notes stay put.

Velocities follow how loud each note was. The info bar says what was heard:
the key, how far off concert pitch the take was, and how many notes Togeda
was unsure of. Melody hears one voice at a time; for a full mix, convert the
part you want from its own track.

### One kit from many one-shots

**Twelve instruments for twelve clicks? One kit plays them all.** When a
project has a track for every short sound (a tick, a tap, a chime, each with
its own instrument), select those MIDI tracks in Togeda for Mac, right-click
one and choose **Combine 5 Tracks into Kit**. Togeda prints each track
through its instrument, cuts the print at its own notes, and puts the sounds
on the pads of one AUSampler kit on a new MIDI track. Each pad is named after
its track ("Tap" from UI Tap), and one MIDI clip plays every hit where it
was, so it sounds the same with one instrument loaded instead of twelve.

The source tracks aren't deleted. They go into a closed group, "UI Kit
Sources", made inactive, so their instruments don't load or play. To change a
sound:

1. Open the group and choose **Make Active** on the group and on the track.
2. Pick another patch or tweak the instrument.
3. Right-click the kit's track and choose **Update Kit**.

Update Kit prints the sources again into the same pads. Your notes on the kit
stay as they are, and the sources go back to inactive. One **Cmd+Z** undoes a
Combine or an Update.

### A kit's pads

**Every pad in view, like a Drum Rack.** Select a kit's track and its card in
Track View shows 16 pads at a time, 4 by 4, with the lowest key at the bottom
left. Each pad has its name and key, an edge in the color of the track it came
from, and **M** (Mute), **S** (Solo) and ▶ (Play) on it. A pad lights up as
its notes play. An empty pad shows its key and the General MIDI drum that key
usually plays, so you can see where a new sound would go.

The strip on the left maps all 128 keys, with the pads in color and a box
around the 16 in view. Drag or click the strip, or press ↑ and ↓ (Cmd+↑ and
Cmd+↓ for one row), to see other pads.

Click a pad to pick it. It shows beside the grid with its own **M** and **S**,
its **Level** knob (−30 to +12 dB, double-click for 0 dB) and **Listen**.
Mute and Solo work like a track's: they're saved in the project, so everyone
hears them, and a muted pad's notes don't play in exports either. Each change
is one Undo step. A kit made from tracks has **Update Kit** under the picked pad, and
**Plug-in Window** still opens AUSampler itself.

### Sounds to try

**Hear the choices in place, then keep one.** When an agent offers a few
sounds for one spot, they wait on that spot instead of on new tracks or
copies: other audio for a clip, other files for a kit's pad, or other settings
for a plug-in. The clip's name bar says which one plays ("1 of 4").

![A clip's sounds to try in the Clip View](images/clip-offers.png)

- In the Clip View (or beside a kit's picked pad), the sound line names what
  plays. **‹** and **›** play the previous and next sound, and a click on a
  row of the list plays that one. The song keeps playing and the sound changes
  in place: the clip keeps its place, length, fades and bars.
- Each sound plays as loud as the original, so you judge the sound, not the
  level. The list shows why the agent picked each one and any credit.
- Only you hear a sound until you press **Keep**, which puts it in for
  everyone as one Undo step, at its matched level. **Back** plays what was
  there, and the project never changed. Picking another clip or pad keeps what
  plays.
- A plug-in's sounds are in its card's sound line, under **Claude** (see
  Mixing, Surf sounds).
- In the Chat, the agent's message has **Open**: it picks the clip, pad or
  plug-in, loops the bars it's for and plays them.

### Agents' edits

**See what an agent changed, and take it back.** When an agent edits the
project (through Togeda's command line), everything it did for one ask is one
message from it in the Comments panel's **Chat**, right under what you asked.
A terminal agent's runs are one message too, until you write again. The message
says what changed in one line ("New track Pad, Bass volume −3 dB."). Only what
is still in the project shows: if the agent tried −6 dB and then settled on
−3 dB, you read −3 dB, and a run that leaves the project as it was shows
nothing. While it works, one quiet line under your ask says what it's on
("Claude is working · adding track Pad…"), with **Stop**. When it's done, that
line becomes its message.

![Claude's message for one ask](images/agent-chat.png)

An edit that changed notes or clips also leaves a pin on its track, and the
message links to it ("Lead, bars 5–8 ›"). A change to a fader or a plug-in has
no pin: it's only in the Chat. **Listen** loops the bars they changed and plays
them (an edit to Main plays from where you are). **Before** and **After** switch
what you hear between the project without the agent's edits and with them, like
two takes: notes, levels, plug-ins and tempo alike, in place and without saving
anything. Flip them while it plays; playback never stops. Changed notes show as
they were too. **Revert** takes the edits back, and the message says
**Reverted**. There's no Keep: what you don't revert stays. **Show Steps**, in
the message's **···** menu or its right-click menu, lists the commands the agent
ran, one a line, for when you want the detail. To keep one sound and revert
another, open its pin: its card has **Revert** for that edit alone.
Edit › **Revert Last Agent Edit** reverts the newest one. Anything you changed
after the agent stays as you left it, and **Cmd+Z** brings the agent's edit
back.

A project an agent made for you shows as one line until you edit it: "Made the
project (12 steps)", not a line for each track and plug-in it added. **Revert** takes the whole project
back to where it started. After your first edit, each agent edit has its own
line again.

An agent's edit never lands in the middle of what you're
doing: while you drag something or type, it waits until you let go.

**Hear it when it's ready.** A track an agent adds plays muted for you while
the agent is still working on it, and a plug-in it adds to one of your tracks
stays off. The track's header says **Muted while Claude works** where its
plug-ins' line was. Both come on
when the agent is done: when its Ask Agent run ends, or once it has sent nothing
for 10 seconds. Nobody else's playback changes and nothing is saved.

**Keep playing while the agent works.** An agent's edit comes into the
project as it plays: playback doesn't stop
and nothing reloads. While it plays, the edit waits for the next bar line,
so it lands on the beat. One that moves things (tempo, signature, sections,
tracks, or where clips sit) waits for the start of the next section. The info
bar says what's coming and from where, such as **Claude: Bass −6 dB, from
bar 17**. When the project is stopped, the edit comes in at once. Once it's in, a short line says what
changed, such as **Claude: New MIDI clip Chords on Keys at bar 1, 22 bars.**: never the commands behind it.

Your project is safe from a bad file. If the project file in its folder
can't be read, or is another project's, Togeda leaves it as it is, says so,
and stops saving there; the window keeps your project as it was.

To ask an agent for a change, select bars on a track and add a comment
("busier here, stay in A minor"). The agent reads it, makes its edit and
answers in the comment's thread under its own name.

**Tell agents what each part is.** A track's **Role** (right-click its
header, or Track › Role) says what it plays: Drums, Bass, Chords, Lead or Pad.
On a Drums track the piano roll names its rows (kick, snare, hat, open hat,
crash…), and agents write drums by those names. Agents read roles too, and the
harmony check leaves drums out.

**Pick from versions.** An agent can offer a few versions as scenes in the
clip launcher beside the timeline (View › Show Clip Launcher). Launch each
one to hear it, and drag the one you like onto the timeline. When it asks a question, it gives you choices
to tap under its reply.

**Keep what you love.** Lock notes so agents leave them alone: right-click
them in the piano roll and choose **Lock Notes for Agents**, or click **Lock
for Agents** in a MIDI clip's settings to lock all of its notes. Locked notes
have a thin frame. An agent can't change, move or delete them, or delete the
clip or track they're on. You still edit them as usual, and the lock stays
with them.

## Moving around

**Get anywhere in a keystroke.**

| | |
|---|---|
| Play or stop (from the insert line or selection, else the playhead) | **Space** |
| Play the selection once | **Option+[** |
| Type a position to go to | **Option+G**, **/** or **Keypad \*** |
| Go to the start | **Return** or **Home**, or click Stop again (or double-click it) |
| One bar back or forward | **,** and **.** |
| Go to section 1 to 9 | **1** to **9** |
| Zoom (stays on the project: out no further than all of it, never past its end) | **Cmd+scroll**, pinch, or **=** and **-** (one pinch goes from the whole project to a few bars) |
| Zoom to the selection, and back | **Z**, then **X** (each **X** goes back one zoom) |
| Zoom the waveforms, not the tracks | **Cmd+Option+]** and **Cmd+Option+[**, or **Option+Shift+scroll** |
| Fit the project in the window | **W** |
| Grab the timeline | hold **Space** and drag, or drag with the middle button |

All of them are in [Keyboard shortcuts](11-shortcuts.md).

**Stop** leaves the playhead exactly where you heard it stop. To have Stop
put it back where play started, press **Control+N** or
choose **Stop Returns to Play Start** in the ruler's right-click menu; the
same again turns it off. Reverbs and delays ring on after Stop at the
level you heard them, through your automation, groups and Main's plug-ins,
and fade out by themselves. A muted or soloed-out track stays silent. Notes
still held let go as they would on a key's release. Press Play, or Stop
again, to cut a tail short. Going somewhere off screen while stopped, with a
section key or a typed position, scrolls the view there.

Click the **Position** display in the toolbar to type where to go, in bars
(`17.2.3`) or time (`1:23.5`). Right-click it to show **Bars and Beats** or
**Minutes and Seconds**.

**The view stays where you put it.** While the project plays, the view
doesn't move: zoom in on a clip and it stays on screen. To have the view
page along with the playhead, turn on **View › Follow Playback**
(**Cmd+Shift+F**). Scroll or zoom while it plays and following pauses, so
the view is yours again; it picks up the next time you press Play.
When the playhead is off screen, a **Playhead** tag at the window's edge
brings it back into view.

**Zoom to the sample.** Past sixteenth notes, the waveform becomes the curve
the samples play, the ruler shows minutes, seconds and milliseconds, and
edits no longer snap to the grid.
Use it to check a click at a clip edge or the start of a fade.
