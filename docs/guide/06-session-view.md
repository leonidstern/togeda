# Session View

Session View is a grid of clips you start and stop while the project plays, as
in Ableton Live. Use it to jam over the parts of a song, try arrangements, or
audition ideas without touching the timeline. Press **Cmd+=** (or click the view icon at the bottom right:
horizontal lines in the arrangement, vertical in Session) to open it, as Pro Tools' Mix window. With
[Live keys](11-shortcuts.md#key-sets-pro-tools-live-logic-cubase-studio-one-or-reaper) it's **Tab**, as in Live, and with Logic keys **Option+V** or **X**.

Each column is a track, each row a **scene**. Under each column is that
track's mixer; this is Togeda's mixer (see [Mixing](08-mixing.md)). With more
tracks than fit, scroll sideways: the scene names in the **Main** column stay
on the right.

![Session View](images/session-view.png)

## Fill the grid

- Drop audio from the browser, or a clip from the arrangement, on a slot.
- **Make Scenes from Sections** builds one scene per section of the
  arrangement, so you can jam over the parts of your song.
- **Add Scene** adds an empty row. Double-click a scene or clip name to rename
  it.
- Click a clip to see it in **Clip View** at the bottom; this also brings the
  Detail View back if you hid it.
- Each track is one column from its name down to its fader: empty slots fill
  the grid down to the mixer. Drop audio or a clip on the empty slots below
  the last scene to add a scene for it.
- Drag a clip to another slot to move it. Drop it on another clip and the two
  swap places; hold Option (Alt on Windows) to copy it there instead, which
  replaces the clip in that slot.

## Launch

- Click a clip's triangle to start it. It starts on the next bar; change this
  with the **Launch** pop-up at the top. A scene's triangle, in the **Main**
  column, starts its whole row.
- **Stop All Clips** stops them. Each track's **Stop** button sits just above
  its mixer strip; the small square in an empty slot also stops that track.
- A track playing a Session clip stops playing its arrangement clips. **Back
  to Arrangement** puts it back: it shows under Main's name here and on its own
  line above the track headers in the arrangement.

Launching is personal: what you launch plays in your browser only, so each
person can jam on their own. Changes to the clips and scenes themselves are
shared like everything else.

Scenes and their clips travel with **DAWproject** files: an import adds the
other DAW's clip launcher scenes after yours, and an export writes yours.

**Cmd+=** (Live keys: **Tab**, Logic keys: **Option+V** or **X**) goes back to the arrangement.
