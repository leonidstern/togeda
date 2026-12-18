# Session View

**Jam with your clips.** Session View is a grid of clips you start and stop
while the project plays. Try out arrangements, play
over the parts of a song, or audition ideas without touching the timeline.

Press **Tab** to open it, or **Cmd+=**, or click the view icon at the bottom right. The track selected in
Arrangement is selected here too, its column lit a step, and the other way round.

Each column is a track and each row a **scene**. Under each column is that
track's mixer: this is Togeda's mixer (see [Mixing](08-mixing.md)). With
more tracks than fit, scroll sideways. The **Scenes** column stays on the
right, as wide as a track's: each scene is a color bar with its play button
and name, like a clip, and Main's strip sits under it. Main's **solo/cue**
switch turns each track's **S** into a headphone, to cue tracks in your
headphones while the speakers keep the mix (see [Cue](08-mixing.md#cue)).

Session View always shows at least eight scene rows; an empty row becomes a
scene the moment you put something in it.

![Session View](images/session-view.png)

## Fill the grid

**Load up your ideas.**

- Drop audio from the browser, or a clip from the arrangement, on a slot.
  A MIDI track's slots hold MIDI clips; audio goes on audio tracks. Each clip
  is a thin bar in its track's color with its name, so many scenes fit.
- Double-click an empty slot on a MIDI track to make an empty one-bar MIDI
  clip there. **Insert MIDI Clip** (Cmd+Shift+M) does the same in
  the selected slot, and so does the slot's right-click menu.
- **Make Scenes from Sections** builds one scene per section of the
  arrangement, so you can jam over the parts of your song.
- **Add Scene** adds an empty row. Double-click a scene or clip name to rename
  it.
- Click a clip to see it in **Clip View** at the bottom. This also brings the
  Detail View back if you hid it. A MIDI clip opens in the piano roll: draw
  and edit its notes, set its **Length** and **Loop**, and launch its scene to
  hear them.
- Each track is one column from its name, over a thin line in its color, down
  to its fader. Empty slots fill
  the grid down to the mixer. Drop audio or a clip on the empty slots below
  the last scene to add a scene for it.
- Drag clips in the arrangement and press **Tab** while dragging to carry
  them here: let go over a slot and each track's clips go into its column
  and the scenes below, the next track's into the next column.
- Drop a plug-in from the browser, or an insert card, on any part of a
  column to put it at the end of that track's chain (Main's column too).
  **Option** copies a card instead of moving it.
- Drag a clip to another slot to move it. Drop it on another clip and the two
  swap places. Hold Option to copy it there instead, which
  replaces the clip in that slot.

## Launch

**Play it live, in time.**

- Click a clip's triangle to start it. It starts on the next bar. Change
  this with the **Launch** pop-up at the top. A scene's triangle, in the **Main**
  column, starts its whole row.
- A playing clip fills its slot from the left as it plays, so you see how far
  into its loop it is. A clip waiting to start blinks, and a thin line in the
  playing clip shows the moment it takes over. A scene's triangle lights while
  all its clips play.
- Under each playing track, the **Stop** row shows a small pie of the loop
  played so far, or the bars left ("−3") when the clip doesn't loop. Click it
  to select the clip that's playing.
- **Stop All Clips** stops them. Each track's **Stop** button sits just above
  its mixer strip. The small square in an empty slot also stops that track.
- A track playing a Session clip stops playing its arrangement clips. **Back
  to Arrangement** puts it back. It shows under Main's name here, and on its
  own line above the track headers in the arrangement.
- While a Session clip plays, the arrangement's loop waits: its brace turns
  grey and says "waits for Session clips". Once the clips stop, the loop
  runs again, and the tracks they played stay silent in the arrangement
  until you click **Back to Arrangement**.

## Scenes beside the timeline

**Audition versions without leaving the arrangement.** Choose **View › Show
Clip Launcher** and the clip launcher sits between the track headers and the
timeline: one column per scene, a small strip per track at the
top of its row. It stays hidden until you ask for it.
When an agent posts several versions of a part as scenes, you play each one
against the song and keep the one you like.

![The clip launcher beside the timeline](images/clip-launcher.png)

- Click a scene's **Launch** to play its clips on their tracks. Click a
  cell's triangle, or double-click the cell, to play just that one. Those
  tracks' arrangement clips grey out while the scene plays over them.
- **Back to Arrangement**, above the track headers, brings the arrangement
  back.
- Drag a scene's head onto the timeline to put all its clips there, each on
  its own track, at the bar you drop it on. Drag one cell to put just that
  clip there. Each is one loop long and replaces what was under it. One
  **Undo** takes it back.
- **Copy Scene to Arrangement at Playhead**, in a scene's right-click menu,
  does the same without dragging.
- **View › Show Clip Launcher** again hides it. Both are yours alone.

**Jam without changing the project.** What you launch plays only for you.
Changes to the clips and scenes themselves are saved like everything else.

A **DAWproject** or Live Set import adds the other DAW's clip launcher scenes and their
clips after yours.

**Tab** or **Cmd+=** goes back to the arrangement.
