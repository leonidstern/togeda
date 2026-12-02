# MIDI controllers

**Get your hands on the mix.** Map the knobs, faders, buttons and pads of
your MIDI controller to volume, pan, sends, mutes, solos, rack macros,
plug-in knobs, clip slots, scenes and transport. With feedback on, buttons
light up and motor faders move to match the screen. Controllers work in
[the Togeda app](03-togeda-app.md), on Mac and Windows.

## Connect your controller

**Plug in and play.**

1. Open your project in the Togeda app. See [The Togeda app](03-togeda-app.md).
2. Plug in your controller. It shows up by itself under **MIDI Controllers**
   in the **Audio** menu at the top right.

Each controller has two switches there:

- **Use**: Togeda listens to its knobs, faders and buttons.
- **Feedback**: Togeda lights its buttons and moves its motor faders to
  match the screen. For example, the Play button lights while playing.

Turn **Use** off for a controller you play instruments with in another app.
On Windows, a controller another app already has open says **In use by
another app**. Close that app, or turn the controller off there.

![MIDI Controllers in the Audio menu](images/midi-ports.png)

## Map a knob, fader or button

**Map anything in three moves.**

1. Click the **MIDI Map Mode** icon, a 5-pin socket, in the info bar, or
   press **Option+M**. Everything you can map gets a blue tint, and the MIDI
   Map panel opens on the right.
2. Click a control in Togeda, for example a track's volume.
3. Move a knob, fader or button on your controller. The control now shows
   what it's mapped to, such as **CC 7** or **C3**.
4. Map more, or press **Esc** or click the icon again to finish.

Mapping a control again replaces its old mapping. Each knob, fader or button
on the controller moves one thing.

Play, Stop, Loop and Main's volume follow you into every project. Their
mappings say **all projects**. Everything else you map is saved in that
project.

![MIDI Map mode](images/midi-map.png)

## Your mappings are yours

**Your controller, your setup.** Mappings belong to you, not to the project.
A collaborator with their own controller makes their own, and your
controller never moves theirs. Your mappings follow you to another computer
when you sign in.

Moving a control on your controller is the same as moving it with the mouse.
Everyone in the project sees it, and in **Touch** or **Latch** it writes
automation. Undo takes back
the moves, not the mappings.

People with view access can map Play, Stop, Loop and Main's volume only.

With Togeda open in two tabs, your controller follows the tab you last
clicked in.

## Mapping settings

**Fine-tune every mapping.** The panel lists every mapping, like Live's
mapping browser: **Control** (what
it moves, with the controller's name under it), **MIDI** (the CC or note and
its channel), **Min** and **Max**, and **Delete** to remove it. For knobs and
faders:

- **Min** and **Max**: the part of the travel the control covers, in %.
  Put Min above Max to turn it backwards.
- **Takeover**: what happens when the control isn't where the value is, such
  as after you moved it with the mouse or switched projects.
  **Pickup** waits until the control passes the value, then follows it.
  **Scale** moves toward the control so both meet at the end of its travel.
  **None** jumps to the control right away.
- **Knob**: **Auto** tells endless knobs (encoders) from knobs with an end
  stop, after a few turns. If it guesses wrong, pick the kind your
  controller's manual names: **Absolute**, or **Relative** (Two's Complement,
  Binary Offset or Signed Bit).

A pad or key, a MIDI note, mapped to a volume, pan or knob switches it
between Min and Max. 14-bit faders, which send two CCs (n and n+32), are
detected while mapping.

## Play and record MIDI

**Play it in, keep the take.** Keys, pads, the mod wheel, pitch bend and
sustain play the instrument of the MIDI track you've armed (its red dot), or
the selected MIDI track when nothing is armed. Anything mapped to a control
in Togeda stays a control.

To record:

1. Select a MIDI track, or click its red dot (**Record Enable**).
2. Press **Record** (R or F9), play, then **Stop**.

The take lands where you heard it, on whole bars: notes, plus pitch bend and
every controller as [lanes under the piano roll](05-arrangement.md). Recorded
inside a MIDI clip, it goes into that clip with its notes.

**Never lose an idea.** Played something good without pressing Record? Choose
**Capture MIDI** (Cmd+Shift+C). Played along with the song, it lands where
you played it. Played while stopped, it starts on the playhead's bar at the
project's tempo.

**Play anytime.** In the Togeda app the instrument also plays while the
project is stopped, at your interface's buffer size. While the project
plays, it sounds a moment behind your keys, because plug-ins work a little
ahead of what you hear: about 0.1 s for the track you play. The take is still placed where you
played it.

**Stop a stuck note.** A note that keeps sounding, or a tail that won't end?
Choose **Transport › Panic (All Notes Off)** (Cmd+Shift+., as Pro Tools' All
MIDI Notes Off). Every instrument lets go of every note and every plug-in's
tail is cut at once; the project keeps playing.

## Coming next

**More controllers on the way.** Mackie Control and HUI controllers (Avid S1, Icon, X-Touch and others) with
their fader banks, scribble strips and transport, and grid controllers such
as Launchpad and APC for the clip slots, are planned. Until then, these work
in their plain MIDI mode.
