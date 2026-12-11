# MIDI controllers

**Get your hands on the mix.** Map the knobs, faders, buttons and pads of
your MIDI controller to volume, pan, sends, mutes, solos, rack macros,
plug-in knobs, clip slots, scenes and transport. With feedback on, buttons
light up and motor faders move to match the screen. Controllers work in
[the Togeda app](03-togeda-app.md) for Mac.

## Connect your controller

**Plug in and play.**

1. Open your project in the Togeda app. See [The Togeda app](03-togeda-app.md).
2. Plug in your controller. It shows up by itself on the **Controllers** tab
   of the **MIDI** menu: click the 5-pin socket icon in the info bar, at the
   bottom right.

A dot beside each controller lights while it sends, so you can tell which
is which. Each controller has two switches there:

- **Use**: Togeda listens to its knobs, faders, buttons and keys. Notes play
  the armed MIDI track.
- **Feedback**: Togeda lights its buttons and moves its motor faders to
  match the screen. For example, the Play button lights while playing.

Turn **Use** off for a controller you play instruments with in another app.
On Windows, a controller another app already has open says **In use by
another app**. Close that app, or turn the controller off there.

![The MIDI menu's Controllers tab](images/midi-menu.png)

## Map a knob, fader or button

**Map anything in three moves.** MIDI Map Mode works as in Live.

1. Press **Cmd+M** (or **Option+M**; Logic keys have none), or click **Map Mode** in the **MIDI**
   menu. Everything you can map gets a blue tint: Play, Stop and Loop, each
   track's number, S, volume and pan, Main's volume, and the knobs of a
   running plug-in. The **Mapping Browser** takes the browser's place.
2. Click a control in Togeda, for example a track's volume. It gets a blue
   outline.
3. Move a knob, fader or button on your controller. The control now shows
   its mapping in small text: its channel and message, such as **1/CC 21**
   or **1/N 36**.
4. Map more, then press **Cmd+M** again or **Esc** to finish.

While Map mode is on, a control flashes a stronger blue when your
controller starts moving it, once, so you can see which knob drives what.

Mapping a control again replaces its old mapping. Each knob, fader or button
on the controller moves one thing. Map mode maps what the Arrangement shows:
pressing **Tab** for Session View ends it.

Play, Stop, Loop and Main's volume follow you into every project: a
selected row of theirs says **all projects**. Everything else you map is
saved in that project.

![MIDI Map Mode: the controls tinted, the Mapping Browser on the left](images/midi-map.png)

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

**Fine-tune every mapping.** The Mapping Browser lists every mapping, like
Live's: **Path** and **Name** (what it moves), **Ch** (the MIDI channel),
**Control** (the CC, note or pitch bend), **Min** and **Max**. Click a row to
select it; press **Delete** to remove it. Under the table the selected row
names its controller, with **Takeover**, **Knob** and **Delete**.

Some things have no control on the screen: **Stop All Clips**, **Previous
Track**, **Next Track**, and the selected track's **Volume**, **Pan**,
**Mute**, **Solo** and sends. They're buttons under the table. Click one,
then move a control.

For knobs and faders:

- **Min** and **Max**: the part of the travel the control covers, in the
  control's own words: dB for a volume (**-12**, **-inf**), **L50** to
  **R50** for a pan, % for a plug-in knob. Click one to type it. Put Min
  above Max to turn it backwards.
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

## Controllers with their own layout

**Your controller knows what you're on.** A controller with a controller
file plays its own layout, with no mapping: the plug-in you select is on its
knobs, its on/off and switches are on its keys, and with steps on, the MIDI
clip you select is on its keys, a step each. Togeda comes with the o11's
file. You or your agent add others as small text files.

**The plug-in on the knobs.** Select a track, or a plug-in in its Device
View, and its settings are on the knobs, in the order sound goes through it:
oscillators, filter, amp, then the rest, with the volume or dry/wet on the
last knob. Switches sit on the key under their part's knob (Filter Type under
Filter Cutoff), and the last key turns the plug-in on and off. A key with an
on/off lights green when it's on. A turn is heard at once and is one Undo
step once you let go, and Touch and Latch record it as they record the mouse.
Left and right go to the plug-in before or after on the track.

**Your map, everywhere.** A map you make for a plug-in (in the o11 app, say)
is kept for you and used for that plug-in in every project and on every
track. Other plug-ins get AutoMap's. Your maps stay on your Mac and never go
into the project, so a collaborator's controller is theirs.

**Steps in the clip.** With steps on (Fn+S on the o11), the keys are the
16 steps of one bar of the MIDI clip you select, or the one under the
playhead on the selected track, as on Push:

- A key turns its step on, at the pitch you used last, or off.
- Its knob moves the step's notes a semitone a step. With Ctrl held it sets
  their velocity, with Alt their length.
- Shift and Alt with a key makes that step the clip loop's last.
- Tab and a key puts a random note near your pitch on the step. Tab, Shift
  and a key does it to every step that's on in the bar.
- Left and right go to the bar before or after.

The keys light green for a step that's on, white where it plays, and in
shades of green for velocity or length while Ctrl or Alt is held. Every
change is the clip's notes, so the piano roll shows it, and each is a named
Undo step. A controller file's keys and knobs never play your instrument or
go into a recording. MIDI Map mode still maps them.

### Add a controller

**One small file.** Put a `.toml` file in **Music › Togeda › Controllers**
and Togeda reads it within two seconds, again each time it changes. A file
with the same name as the o11's replaces it. A file it can't read is named in
the info bar with what's wrong.

```toml
name = "My Pads"
ports = ["My Pads*"]              # the controller's MIDI port names, * for any text
channel = 1                       # 1-16
palette = "on-off"                # key lights: "on-off" (127 lit), or "o11"
[controls]
keys = { notes = "36..51", light = true }
knobs = { cc = "21..36", mode = "relative-64" }   # or absolute, twos-complement, sign-magnitude
touch = { cc = "41..56" }         # optional: 127 touched, 0 let go
held = { ctrl = 103, alt = 104, shift = 107, tab = 108 }
page = { left = 105, right = 106 }
steps = { cc = 102 }              # 127 steps on, 0 off
```

### For companion apps

**Show what Togeda shows.** The o11 app shows the plug-in, its knobs and
the steps on its screen, as it does for Ableton Live and Bitwig, and its maps
come back to Togeda. Togeda connects to the app on 127.0.0.1, port 47012,
and sends one JSON object a line: `hello` (with `"daw": "Togeda"` and a
proof of the key in `~/.config/o11-bridge/live.key`), `device` (the plug-in,
its settings and what's on the knobs and keys), `values` (settings that
moved), `touch`, `steps` and `bye`. It takes `proof`, `map`, `running` and
`hello` back. Any app that listens there with the same messages can do the
same.

## Coming next

**More controllers on the way.** Mackie Control and HUI controllers (Avid S1, Icon, X-Touch and others) with
their fader banks, scribble strips and transport are planned. Grid
controllers such as Launchpad and APC can have their own layout today with a
controller file; until you add one, they work in their plain MIDI mode.
