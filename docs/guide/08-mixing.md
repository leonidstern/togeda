# Mixing

**Mix together, in one place.** Volume and pan, up to four returns with pre-
or post-fader sends, routing, automation with Touch and Latch, plug-in racks
with macros, and Commit Track. On Main, check mono, bypass every plug-in,
and watch LUFS and true peak.

## Mixer

**A full mixer, under your clips.** The mixer is in **Session View**, under
the clip columns, as in Ableton Live. Press **Tab**, as in Live, or **Cmd+=**,
the Mix window key in Pro Tools.

Each strip has the Out pop-up, a knob for each send, the peak level, volume,
pan, fader and meter, the track number (turns the track on and off) and
**S** for solo. Drag the line above the mixer to resize it. When it's short,
it folds into compact boxes. In Arrangement View, each track header has the
same number, **S**, volume and pan boxes, and lists the track's plug-ins
under its name. See [Inserts](05-arrangement.md#inserts).

When you solo a track, the strips it silences dim, so you see at a glance
what you're hearing. Solo wins over the track number: a soloed track plays
even when it's turned off, and so does the group it plays into, so you can
solo one sound inside a group you've switched off. A volume or pan box with automation is drawn in the
accent color, its fader too, and when Claude changes a box, it lights in
Claude's color for a moment.

Each meter holds a thin line at its last peak for a moment, then lets it
fall, so you can read how loud a hit was after it's gone.

**See what a MIDI track plays.** A MIDI track's strip shows its instrument
where an audio track has **In**, or **+ Instrument** when it has none yet.
Under **Out** is its MIDI channel (**Ch**). Where an audio track shows its
peak and volume, it shows the last note heard, name over velocity, and its
meter is the notes' level, from 1 to 127, in the track's color.

Main's strip has **Mono**, **Bypass** and the solo/cue switch at its top,
and its Cue volume knob where a track has pan (see [Cue](#cue)).

**Every control works the same way.**

- Drag up or down. Hold **Shift** or **Cmd** for fine steps.
- Scroll over it. A scroll that starts elsewhere, or goes sideways, scrolls
  past it.
- Double-click or **Option**-click it to reset: 0 dB, center, or a send off.
- Click a number box to type a value.
- **Esc** during a drag puts the value back.

A drag, a run of wheel turns, or a turn in a plug-in's own window is one
undo step.

![Mixer](images/mixer.png)

### Several tracks at once

**Change ten tracks as easily as one.** **Cmd**-click track headers, or the
track names above the Session View columns, to select several tracks.
**Shift**-click selects every track from the last one you clicked. Then a
change on any of them goes to all of them, as in Logic:

- **Out**: every selected track plays into the same track or return. A track
  that would make a feedback loop keeps its Out, and a message says so.
- The track number (on and off) and **S** (solo).
- **Volume** and **pan** move by the same amount on each track, so the balance
  between them stays. A track at -inf stays there.

It's one undo step. A plain click on a header selects just that track again.
Track View shows the track you clicked last.

![Three tracks selected](images/tracks-selected.png)

## Checking the mix on Main

**Check your mix before it leaves.** **Main** is where every track ends up:
the last row in Arrangement View, and the last strip in Session View. With
more tracks than fit, it stays at the bottom of the view. Its header is laid
out like a track's, with Mono and Bypass on the right, the volume under them,
and Main's plug-ins under its name. Next to its volume:

- **Mono** folds the mix to mono, to hear what cancels or gets lost on a
  phone or a club system.
- **Bypass** turns off every plug-in in the project, so you can hear the mix
  before and after them.
- The **loudness** readout, next to the name in Arrangement View, shows the
  integrated loudness since you pressed Play, in LUFS, and the highest true
  peak (**TP**) in dB. Session View's Main strip also shows the last 3
  seconds (**short**). TP turns red above −1 dB. Click the readout to reset
  it.
- **Measure Loudness…**, in the right-click menu of a range or empty space,
  measures without playing. It makes the mix of the range, the selected
  clips, the loop or the whole project, as an export would. Then it shows
  the integrated loudness, true peak, loudness range and sample peak. It
  changes nothing.

  ![Measure Loudness](images/measure-loudness.png)

Mono and Bypass change only what you hear. Nobody else in the project hears
them, and exports ignore them.

![Main with Mono, Bypass, the solo/cue switch and loudness](images/main-checks.png)

## Cue

**Check a track in your headphones while the room hears the mix.** Cue works
as in Ableton Live. Switch **solo** to **cue** on Main, and each track's
**S** turns into a headphone. A cued track plays on **Cue Out**, a second
pair of outputs on your interface, after its plug-ins and before its fader
(PFL). Main doesn't change, so the speakers keep playing the mix.

To cue a track:

1. In the Audio menu's **Output** tab, set **Cue Out** to an output pair of
   your interface, such as **3/4**. Plug your headphones into that pair.
2. Click **cue** on Main's **solo/cue** switch: it's under **Bypass**, on
   Main's strip in Session View and in Main's header in Arrangement View.
3. Click a track's headphone. **Cmd**-click cues only that track.
   **Option**-click cues every track, or none.

To set how loud Cue Out plays, drag the Cue knob on Main's strip in
Session View, where a track has pan. The meter next to it shows what Cue Out plays.
Double-click or **Option**-click it for 0 dB.

- Cue is yours only, like solo. Nobody else in the project hears it.
- Exports, prints, takes and Main's meters never include Cue Out.
- The switch and the cue volume are kept on this Mac.
- With **Cue Out** off, cueing a track does nothing you can hear.

![The mixer in Cue mode: the Vocals cued, Main's switch on cue](images/cue-mixer.png)

![Main's strip in Cue mode: the solo/cue switch and the Cue volume](images/cue-main.png)

## Automation

**Make your mix move.** Automation changes a track's volume or pan, or
Main's volume, over time. Press **A**, or click the **Automation** icon (a line through points) above
the track headers; it lights while automation shows. Each track's automation line shows over its own clips, and
Main's on Main, as in Live and Logic. No track changes height and nothing
moves.

The first pop-up under the track's name picks **Volume** or **Pan**. To see
both at once, right-click the line and pick **Show Pan in Own Lane** (or
Volume). That lane opens under the track. **Hide This Lane**, in its own
right-click menu, closes it again, and its points stay.

**Automate any plug-in.** Every parameter of a track's plug-ins can have
its own lane, as in Pro Tools. Right-click the line and pick **Show Plug-in
Lane**, then the plug-in and the parameter. Its lane opens under the track,
and you draw and edit it like Volume. A plug-in lane goes from 0 to 100%
of the parameter's range. Once it has points, the first pop-up lists it
too, so it can sit on the track itself. The lane plays while you listen,
and in every export, Commit Track and Render, through Togeda's plug-in
host, a step every 128 samples. Main's plug-ins have lanes too.

![A plug-in's Gain lane drawn on its track](images/automation-plugin.png)

On the track, a clip's name bar still moves and trims the clip; the rest of
the track edits the line.

- **Click the line** to add a point there. **Drag the line** between two
  points to move that stretch up or down. Both points keep their time. The
  line brightens under the pointer when a click would grab it.
- **Option-drag** to draw the line freehand, as with Pro Tools' Pencil. The
  pointer becomes a crosshair. What you draw replaces the line under
  it, and the line before and after stays as it was. Togeda keeps only the
  points the shape needs, and one **Cmd+Z** takes the whole stroke back.
- **Drag a point** to move it. Hold **Shift** or **Cmd** for fine moves. The
  info bar shows the new value and the change, such as **Volume -3.0 dB
  (+2.5 dB)**. A volume point stops at **0 dB** on the way through; hold
  **Shift** to go past it.
- **Click above or below the line** to add a point at that height.
- **Double-click** a point, or **Option-click** it, to remove it.
- **Drag across empty space** to select a time range. **Delete** removes the
  points in it. Inside the range, drag sideways to move its points, or up and
  down to raise or lower the whole stretch. Points at the range's edges keep
  the line outside it where it was. Drag the range's left or right edge to
  change just that end.
- **Write Current Volume to Selection**, in the line's right-click menu, puts
  the value you hear now flat across the range, as in Pro Tools.
- **Click a point**, or Shift-click for more, and the Clip View shows its
  **Time** and **Value** to type. With several points, a new time moves them
  all and keeps their spacing, and a new value sets them all.
- **Hold** keeps a point's value until the next point, then the line jumps
  there, as a step. Turn it on in the Clip View or with **Hold Until Next
  Point** in the lane's right-click menu.
- **Automation Follows Edit**, in **Edit** › **Automation**, works as in Pro
  Tools. When it's on, moving or copying clips takes the volume and pan
  automation under them along, to their new time and track. **Cmd+D** on a
  selected range copies the range's automation with it. It's off at first,
  so automation stays on the timeline when clips move. It's your own
  setting, and Togeda remembers it.

![A point's Time, Value and Hold in the Clip View](images/automation-point.png)

**Ride the faders.** The second pop-up is the track's automation mode:

- **Read** plays the lane. Moving the volume or pan while it plays is heard
  only until you let go.
- **Touch** and **Latch** record what you move while playing. Touch returns to
  the old line when you let go. Latch keeps your last value until you press
  Stop.
- **Off** stops the lane, for everyone, and the track plays at its volume and
  pan again. A plug-in goes back to its own setting.

Touch and Latch record plug-in lanes too: turn the plug-in's knob in Track
View, or in its own window, while playing. While you hold it, its lane lets
go of it, as in Pro Tools. A plug-in parameter records once it has a lane,
shown or with points.

Touch and Latch write where you hear the music, after your speakers' delay.
If someone else draws points in the same stretch while you record a pass,
your pass wins there.

Touch and Latch are yours alone. Others see the points you write. While a
lane plays, the track's volume and pan boxes follow it in blue.

The mix and **As Heard** stems include automation. **For Mixing** stems leave
it out, so the engineer gets the raw tracks. A DAWproject import
keeps volume, pan, Main and plug-in parameter lanes, and imported plug-in
lanes play.

![Automation on the tracks](images/automation.png)

## Sends and returns

**One reverb for the whole band.** **+ Return** after the last column in
Session View, or **Cmd+Option+R** (Live keys: also **Cmd+Option+T**), adds a return track, up to four (A to D).
Each track then has a send knob for each return, up to three to a row. The letter under a knob
switches that send pre-fader (lit) or post-fader. Put a reverb or delay on the return through [the Togeda
app](03-togeda-app.md). New projects start with no returns. With four, **+ Return** goes away.

![Session View with four returns: two rows of send knobs on each strip](images/session-sends.png)

## Routing

**Send any track anywhere.** The **Out** pop-up at the top of a mixer strip sends a track to another track
or a return instead of Main, for example to put several tracks through one
plug-in. Solo keeps the path open, as in Ableton Live.

## Group tracks

**Bus a section with one keystroke.** A group track sums the tracks inside it, like a summing stack in Logic or a
group track in Live: one fader, pan, plug-ins and sends for all of them.

- Select the tracks (**Cmd**-click their headers) and press **Cmd+G**, or
  right-click one of them and pick **Group 3 Tracks**, with three selected.
  The group takes the place of the first track, in its color, with the tracks
  inside it in order.
- The tracks inside play into the group, so their Out shows no line. Give one
  an Out of its own to send it somewhere else. The group plays to Main, or
  wherever its own Out says. Groups can hold groups.
- Click the arrow by the group's name to close it. Its tracks are hidden, in
  Session View too, and their clips show dimmed on the group's lane. Click it
  again to open it. Closing is yours alone. Others keep their own view.
  A group an agent makes for a pile of similar sounds (Whoosh A to D in
  Whooshes) starts closed for everyone; open it as any other.
- Drag a track between the tracks of an open group to put it in, or out of
  the group to take it out. **Move Out of Group** in its menu does the same.
- A group holds no clips of its own. Soloing a track keeps its group playing.
- **Cmd+Shift+G**, or **Ungroup Tracks** in its menu, puts the tracks back
  where the group was and removes the group. **Delete Group and Its Tracks**
  deletes all of them. **Cmd+Z** brings them back.

In **Track View**, Cmd+G still groups the selected plug-ins into a rack.

DAWproject imports keep groups. A group from Bitwig, Cubase or Studio
One comes in as a group with its tracks inside.

![A group track, open](images/group-tracks.png)

![The same group, closed](images/group-closed.png)

## Mix groups and VCAs

**Move a whole section together.** A **mix group** links tracks without
summing them, like a mix group in Pro Tools. While it's on, moving the
volume of one moves the others by as much, mute and solo go to all of them,
and clicking one selects them all. Pan and
Out stay each track's own.

- Select the tracks, right-click one and pick **Mix Group > New Mix Group from
  3 Tracks**. A line under each track's plug-ins says **Mix group: Mix 1**.
- The same menu adds a track to a group or takes it out, or all of them with
  several selected. It also turns the group off and on, and the line
  then says **(off)**. Deleting the group keeps the tracks.

A **VCA** is a fader with no audio, like a VCA Master in Pro Tools or a VCA in
Logic. It turns the tracks that follow it up or down by as much as it moves,
on top of their own faders, so you can ride a whole section and keep its
balance.

- Select the tracks, right-click one and pick **VCA > New VCA for 3 Tracks**.
  The VCA comes after the last of them, and their line says **VCA: VCA 1**.
  The same menu makes another track follow a VCA, or stop following it.
- A VCA has volume, mute and solo, and a volume automation lane. Muting or
  soloing it mutes or solos its tracks. It has no clips, Out, sends, pan or
  plug-ins, and it can't be inside a group track.
- **As Heard** stems and the mix include it. **For Mixing** stems leave it
  out, as they leave out faders.

Mix groups and VCAs are saved in the project, so everyone works with the same
ones.

![Two tracks in a mix group, two following a VCA](images/mix-groups.png)

![A VCA's strip in Session View: a fader, mute and solo](images/vca-strip.png)

## Plug-ins and racks

**Your chain, front and center.** Select a track and choose **Track** at the
top left of the Detail View, or **Show in Track View** in the header's
right-click menu. **Track View** shows its plug-ins as cards with knobs, left
to right. The track's header lists the same plug-ins by name. See
[Inserts](05-arrangement.md#inserts).

![Track View with a rack](images/rack.png)

- Drag plug-ins in from the browser's **Plug-ins** section, or use **+ Add
  Plug-in** at the end. The **+** in each gap between cards adds one right
  there. Drag a card to reorder.
- **Pick from the browser, as in Bitwig.** Every **+**, **+ Add Plug-in** and
  **Swap…** opens the browser on **Plug-ins**, with the search ready for you to type. The line over the
  list says where your pick goes, such as **Insert on Bass before Pro-Q 3**, and in
  Track View the **+** in that gap turns blue. A pick for the end of the chain
  also lights **+ Add Plug-in**, in Track View and on the track's header, and a
  plug-in you **Swap…** is tinted blue in both places. Double-click a
  plug-in or one of its sounds, or press **Return** for the first one in the
  list. **Cancel**, **Esc** or the same **+** again stops. Your filters,
  collections and **›** sounds all work while you pick. If the browser was
  hidden, it hides again once you're done.
- Click a card to select it, **Shift**-click to add more. **Delete** removes
  them.
- The power button turns a plug-in off: the whole card greys and says
  **Off**. The swap button replaces it with another plug-in in the same place.
- **A|B** in a card's head compares two settings: B is a copy you can change,
  and a click goes back to A. A rack has the same **A|B**.
- The wrench by the arrow at the left of every card's head is **Plug-in
  Window**, as in Live: it shows the plug-in's own window, lights blue while
  the window is open, and a second click hides it.
- The head also opens the card's **Look**. On a narrow card it's in the
  **···** menu.
- While playing, each card shows its CPU in a line at its foot. A card that says **Asleep:
  silent** is resting on silence. See [Audio settings](#audio-settings).
- Click the arrow by a plug-in's name, or double-click its title bar, to
  **fold** it to a narrow strip with its name and preset written up the side,
  as in Live. Double-click the strip, or click its arrow, to open it again.
- **Cmd+G** groups the selected plug-ins into a **rack**. **Cmd+Shift+G**
  ungroups.

![A folded plug-in in a rack](images/rack-fold.png)

### Racks

**Eight macros, endless sounds.** A rack looks like Live's: the title bar with its name,
[preset](#presets) and three small buttons, **Macros**, **Devices** and **Map**.

- **Macros** shows the rack's macros in one column, only the ones in use.
  **+ Macro** adds the next one, up to eight. Double-click a macro's name to
  rename it.
- **Map** (while the macros show) links controls to a macro: pick the macro,
  then click any plug-in knob in the rack or move a control in its Plug-in
  Window. One macro can turn several controls at once. Click a mapped knob
  again to unmap it.
- **Devices** shows or hides the rack's plug-ins.
- Hide both, click the arrow by the rack's name, or double-click its title
  bar, and the rack folds to a strip with its name and preset. Click
  **Macros** or **Devices** on a folded rack to open it with that view.

![A rack in Map mode with one macro](images/rack-map.png)

### Presets

**Your best sounds, in every project.** Save a rack or a single plug-in with its settings as a **preset**, and load it
on any track in any of your projects, as in Pro Tools and Logic. Presets are
saved to your account, so they follow you to any computer.

![A rack's preset in its title bar](images/presets-line.png)

A rack's preset sits in its title bar, after the name, or under it when the
rack is narrow:

- **‹** and **›** step through your rack presets. The name opens the preset
  menu.
- **Compare** lights once you change anything after loading or saving. Click
  it to hear the preset as it was, and again to go back to your changes.
- The arrow at the right saves it. Name it, pick any collections (click a
  color to put it in, and again to take it out), then choose **Save
  Preset**.
  Saving under a name you already have replaces that preset. A saved rack takes
  the preset's name.

![Save Rack Preset](images/presets-save.png)

The rack's preset menu lists your rack presets, then **Save**, **Save as New
Preset…**, **Rename Preset…**, **Delete Preset…** and **Back to** the preset
as loaded.

A plug-in card's **···** menu has **Load Preset**, with your presets for that
plug-in in its format, and **Save Preset…**, which saves the plug-in and its
settings the same way.

![A plug-in's ··· menu with its presets](images/presets-menu.png)

#### Surf sounds

**Hear every sound while it plays.** The sound's name sits in each plug-in
card's title bar, under the plug-in's name. It steps through the plug-in's
sounds and plays each one at once, with no gap, while the project plays. Only
you hear them until you keep one. While you surf, the sound line opens under
the title with **Keep** and **Back**.

![Surfing a plug-in's sounds](images/surf-list.png)

- **‹** and **›** play the previous and next sound. The name opens the list.
  On a narrow card the title keeps one line: the sound, **Previous Sound**,
  **Next Sound** and **Swap…** are in its **···** and right-click menus.
- The list shows **Its Presets** (the plug-in's own presets and preset files,
  FabFilter's, Valhalla's, SSL's, Eventide's and UADx's own files included)
  and **Mine** (your presets for it). Omnisphere, Keyscape and Trilian in the
  Togeda app on a Mac also show **Library**: every patch in your own library,
  by folder, read straight from its files.
- Type to search. **↑** and **↓** play the next sound, **Return** keeps it,
  **Esc** goes back, and a click outside keeps it.
- **Keep** puts the sound into the project for everyone, as one Undo step.
  **Back** plays the sound from before, and the project never changed.
- **Before surfing**, at the top of the list, is the plug-in as it was when
  you started, your own changes included. It stays after you keep another
  sound, so you can always go back to it.
- **Claude**, at the top when an agent offered sounds for this plug-in, lists
  them with a line on why each one. Step through them like any other sound and
  keep the one you like.

- A rack preset keeps every plug-in's settings and the macros with their
  names, values and mappings. A preset never holds the track's volume, sends
  or automation.
- In the browser's **Plug-ins** list, **Racks** lists your rack presets on
  top, and a plug-in's **›** shows its presets under **Mine**. Drag one onto a
  track, into Track View or onto the inserts, or double-click it to add it to
  the selected track. Right-click one to put it in a collection, rename or
  delete it. Keys **1** to **5** and **0** work as for plug-ins.
- An insert's right-click menu has **Load Preset** and **Save Preset…** too,
  as the card's **···** does.
- **No gap, no lost notes.** A preset of the same plug-in goes into the
  plug-in that's playing, as in Pro Tools and Logic, so the sound changes
  while the project plays and held notes keep sounding. A preset of another
  plug-in, or a rack, loads beside it, and the old one plays on until the new
  one is ready; a new instrument picks up the notes already held.
- Loading a preset copies it into the project, so everyone in the project
  hears it, with or without your presets. Deleting a preset leaves tracks
  that use it as they are.
- Drag a rack or plug-in from one track's inserts or Track View to another's
  to move it. Hold **Option** to copy it.

![Rack presets in the browser](images/presets-browser.png)

Select the **Main** track, the last header, for its Track View. Plug-ins
there, such as a compressor or limiter, work on the whole mix. Exports print
them into the mix. See [Export](09-export.md).

### Devices you describe

**Ask for the effect you hear in your head.** Tell Claude what you want, in
Chat or with **Ask Agent…** ("a delay that ducks under the vocal, with a
Wobble knob"), and Claude builds it as a **device**: an effect made of
Togeda's own building blocks, with the knobs it needs. It plays like any
plug-in, and you turn its knobs on its card.

![A New Device card: a chat with Claude on a track](images/device-new.png)

To build a device:

1. In the browser's **Plug-ins**, find **New Device…** at the top of the list (clear the search and click
   **All** in each filter you picked first).
2. Double-click it, or drag it onto a track. A blank **New
   Device** card goes at the end of the track's chain.
3. The card is a chat with Claude. Claude asks what the device should do:
   type it and press **Send** (or Return). Your message and Claude's
   answers show in the card, and in the Chat on that track.
4. Say more any time Claude isn't working: it goes on where it was.
5. When Claude is done, the device's own card takes the blank card's place.
   Press **×** or Esc to take a blank card away.

- A device lives inside the project. Everyone you share with hears it, with
  nothing to install.
- Ask for a change and Claude makes the next version. Your knob settings stay,
  and Undo goes back to the version before. The line under a device's name
  says which version plays and who made it.

To change a device with Claude:

1. Press **Change with Claude** on the line under the device's name. A chat
   opens right beside the device.
2. Say what should change ("add a Mix knob", "a softer top end") and press
   **Send**. The message also goes in the Chat on that device.
3. Claude writes the next version and answers in the chat. Ask for the next
   change in the same box; press **×** or Esc when you're done.

![Change with Claude: a chat beside the device](images/device-change.png)

- A device that came in with someone's project can go in your own library:
  **Save to My Devices** in its card's **···** menu. A newer version you
  already keep is never replaced by an older one.
- Devices you keep go in **My Devices** (Music/Togeda/Devices), listed by name
  among the browser's **Plug-ins** (or search for the name), with the maker you
  or Claude gave them. Drag one onto a track like any plug-in.
- A device can't open files, reach the network or play louder than +12 dBFS,
  so a device someone sends you is safe to try.
- Ask for a sound and Claude builds an **instrument** device: it goes first
  on a MIDI track and plays its notes, a voice per note, with velocity, pitch
  bend and the sustain pedal.
- A device that listens to another track, such as a ducker that dips under
  the kick, has a **Sidechain** button on its card: pick the track it hears,
  or **None**. Exports and Commit Track hear it the same way.
- A device can move other plug-ins' knobs, like an LFO on a filter. Ask
  Claude for it, and the card names what each of its outputs moves. A
  **modulator** device passes the sound through untouched and only moves
  knobs, following the notes you play on that track.
- A device can carry its own samples, so a granular pad or a sampled hit
  plays for everyone you share with. Its card can show a meter, a scope or an
  XY pad that moves two knobs at once.
- An instrument device answers an MPE controller: pressure and slide per note.
- A **MIDI device** changes the notes before they reach the instrument:
  chords from one key, echoes, a strum, an arpeggio, notes that play only
  some of the time. It sits first on a MIDI track; turn it off and the notes
  pass as you played them.

#### Look inside a device

**See how it works.** A device has no window of its own: its card's
**Show Plug-In Window** (the wrench) opens its **Inside** window instead.
Its blocks stand left to right in the order they run, joined by cords, and
each block's inputs are written out as math you can read ("Time × (1 +
Wobble × 0.02 × lfo)"). A dashed cord is feedback through a delay. The
knobs turn the device right there; to change its blocks, ask Claude.

![The Inside window of a ducking delay while playing, its delay picked](images/device-inside.png)

- The knobs on the left are the device's own: drag one up or down (Shift
  for fine steps, Option-click for its default), and the card turns with it.
  Each drag is one Undo step. The blocks that read the knob light up.
- While the project plays, cords thicken with the level going through them,
  and each input shows what its math works out to right now ("1840 ms").
- LFOs, followers, envelopes, delays, saturate, filters and mixes draw a
  small picture: the LFO's wave with a dot where it is, the delay's echoes
  fading by the feedback, saturate's curve, the filter's response at its
  cutoff, how much of a mix is dry and wet.
- Click a block to see its inputs and its output as scopes at the window's
  foot, with **Listen Here** (hear the device as if it ended at that block),
  **Bypass Block** (it passes its input on, or goes silent when it has
  none) and **Ask Claude about …**. They're in the block's right-click menu
  too. Only you hear Listen Here and Bypass Block, only while the window is
  open, and exports and Commit Track never do. Blocks that only move others,
  such as an LFO, can't be heard alone.
- **Ask Claude about …** on a block opens **Change with Claude** beside the
  device, its box starting with that block's name.
- The window shows the version that plays: when Claude writes the next one,
  it draws itself again.

### Commit Track

**Share the sound, not the plug-ins.** **Commit Track** in a track's
right-click menu prints the track through its
plug-ins to a new audio track right under it, called "*name* Committed", as
in Pro Tools. Use it to share a sound with collaborators who don't have the
same plug-ins, or to save CPU.

![Commit Track in the track menu](images/commit-track.png)

- The new track takes over the volume, pan, sends, Output and volume and pan
  automation. Reverb and delay tails ring out after the last clip.
- The original stays, muted and with its plug-ins off, so you can go back.
- **Cmd+Z** undoes the whole Commit in one step.
- To commit several tracks at once, select them and choose **Commit N
  Tracks**. In the Togeda app they print side by side, four at a time, and
  **Cmd+Z** undoes them all in one step.
- It needs the Togeda app connected. A track that other tracks play into
  through their Output can't be committed. Commit those tracks first.
- Commit Track and Export take turns: while one runs, the other asks you to
  try again when it's done. Reload asks first while a Commit runs.
- A file still playing from its [quick
  copy](02-working-together.md#quick-copies) makes Commit Track ask first:
  **Commit When Ready** waits for the original.
- If someone edits the track while it commits, the Commit stops and asks you
  to commit it again, so the new track always sounds like the track now.
- In the Togeda app, Commit Track, Render with Plug-in and Consolidate are
  made by the app itself, straight into the project's **Audio Files**, the
  same sample for sample. Outboard gear still prints in real
  time.

### Render a plug-in onto a clip

**Print a plug-in onto one clip.** **Render with Plug-in…**, under
**Process** in a clip's right-click menu, works like AudioSuite in Pro
Tools. Press **Option+Shift+P**, or **Option+R** with the other key sets. It
opens the plug-in list in the **Clip FX** column of the Clip View. The
plug-in is rendered onto the clip's audio, so everyone hears it, with or
without the plug-in or the Togeda app. Use it for dialogue cleanup, such as
a de-noiser or de-esser, or any plug-in you want on one clip and not the
whole track.

![The Clip FX column in the Clip View](images/process-clip.png)

At the top, **Version** shows what the clip plays now. Preview and Render
start from it. Below the line:

1. Pick a plug-in. **Plug-in Window** opens it to set it up.
2. **Preview**, lit yellow while on, loops the clip through it while you
   change its settings. Only you hear it. It plays again a moment after each
   change. With a time selection inside the clip, it loops only that part.
   A yellow line moves over the clip where the preview plays, and your
   playhead stays where it was. Play, Space or Stop end the preview, as in
   Pro Tools.
3. **Render** prints it as a new version. The clip's name now says which
   plug-ins play, such as "Bass (Test Gain)".

The line at the bottom says what's going on: loading, previewing, or that a
render will drop later versions.

- Rendering includes **Handles 2 s** before and after the clip, so you can
  still trim and fade it. At the end of the recording, a reverb or delay
  rings out past it until it falls silent, up to 10 s. You can drag the
  clip's end out over that tail. **End** in the clip's panel says so when it
  stops at the end of the audio. To make a clip longer than that, pick **Original**
  in the **Version** menu, trim it, then pick version 1 and **Edit
  Settings…**. The versions render again for its new length.
- Clips split or copied from one recording share their versions. Render
  works on **All Copies**, or on **This Clip**, which then gets its own
  versions.
- The **Version** menu lists the Original and each render with who made it
  and when. Picking one plays it at once, for everyone. **Edit Settings…**
  opens the version's plug-in with its saved settings. **Render** renders it
  and the versions after it again. **Delete** takes the version out and
  renders the ones after it again. Editing a version needs its plug-in in
  your Togeda app.
- Rendering on an earlier version deletes the versions after it. **Delete
  Unused** does that on purpose. **Cmd+Z** undoes each Render, version
  switch, Edit Settings or Delete in one step, and the original is always
  kept.
- Exports, stems and Commit Track use the version playing.
- Tools that only work in a DAW's offline or ARA mode, such as VocALign,
  Revoice Pro or CEDAR Retouch, and AAX-only plug-ins can't be used. A clip
  plug-in runs the way it plays live.

### Pictures and meters

**See what your plug-ins do.** Many plug-ins get a picture of what they do above their four main knobs:

- **EQ**: its curve. Click a dot to pick a band. An EQ whose settings don't
  say its bands gets a curve **measured** from the sound going in and out
  while it plays.
- **Compressor or gate**: its curve.
- **Delay**: its repeats. **Reverb**: its tail.
- **Filter**: its curve, with a dot at the cutoff.
- **Saturation**: how it bends the sound, soft or hard.
- **Chorus, flanger, phaser, tremolo, auto-pan**: the LFO at its rate and
  depth.
- **Bitcrusher**: a wave and the steps it's cut into.
- **Stereo width**: an arc as wide as the sound.
- **De-noiser** (RX, dxRevive, CEDAR DNS and others): what it takes out of
  the sound, measured while it plays.
- **De-esser or de-plosive**: the band it works on.

**approx.** in the title bar means the picture is a sketch from the plug-in's
settings.

**One line says what's wrong.** When a plug-in is loading, stopped working or
isn't on this Mac, the card says so where its preset line goes, so no card
grows. When something holds every card at once (the audio engine didn't
start, or safe mode), one note at the start of the chain says it.

To choose for yourself, pick **Configure…** in a card's **…** menu:

- **Picture**: **Automatic** (what Togeda found), **No picture**, or any of
  the kinds above. If the plug-in's controls don't fit the kind you pick, the
  card says so and shows knobs only.
- **Knobs**: tick up to eight controls to **pin**, in the order you tick them.
  Pinned knobs stay on the card whatever its look, with a blue dot.
- **Automatic** goes back to Togeda's picture and no pins. **Done** closes it.

Your choice is saved in the project, so everyone sees the same card.

![Configure](images/configure.png)

![Device pictures](images/device-pictures.png)

**Meters that move with the music.** While a plug-in runs in your Togeda app and
its card is on screen:

- A thin bar under the **+** between the cards shows the level there: before
  the first plug-in what goes into it, between two what comes out of one and
  into the next, and after the last what comes out of the chain. It stays as
  an empty well while nothing plays. An instrument has no bar before it, since
  notes go in.
- A dot on a compressor's or gate's curve shows where the signal sits now. On
  a gate the dot turns green while the gate is open; the line marks its
  threshold.
- An EQ or filter shows what comes out, faint behind its curve.
- A saturator's dot shows where the signal's peaks sit on its curve, and how
  much louder or quieter it comes out.
- A chorus's or tremolo's dot runs along its LFO.
- A stereo width device's needle shows how the output's left and right
  relate. Far left is mono, and toward the right is wider. Past the top it
  turns orange: left and right start to cancel, which sounds thin in mono.
- A de-noiser shows what comes out, with what it took out shaded in orange
  above it, and how many dB it removes at most.
- A de-esser shows how much it squashes its band now (**GR ≈** when worked
  out from the sound going in and out).
- A compressor shows how much it squashes in an orange bar hanging from the
  top. **GR** is the plug-in's own figure. **GR ≈** is worked out from the
  levels in and out, for plug-ins that don't report it.

![Device meters while playing](images/device-meters.png)

Plug-ins need the Togeda app on each listener's computer. Without it, a track
plays dry.

### Card looks

**Every plug-in, one clear card.** A plug-in's card lays its controls out on a
grid, the same way for a three-knob gate and a synth with a thousand
parameters. Only Togeda's own controls go on it: rows, blocks, knobs, large
knobs, switches, menus, value fields, meters, XY pads, the plug-in's picture
and a kit's pads. So every card looks like Togeda, whoever made it.

![An EQ's card in Auto](images/card-auto.png)

- The grid's square is one knob, and a look is three squares tall and one to
  six wide. Controls snap to a quarter square.
- **Auto** builds the card from what the plug-in says about its parameters, in
  **blocks**: names that start alike ("Band 2 …", "Env …") make a block with
  that title, and every parameter is a **row** in it, its name on the left
  and its value on the right edge. Blocks stack in columns and the last one
  in each column reaches the card's foot, so a taller Detail View shows more
  rows. A device uses its own groups.
- An EQ, compressor, reverb or other plug-in Togeda can draw gets its
  picture in a block of its own, drawn in the track's color on black, with
  the knobs it wants as rows under it. Readouts sit in the picture's top-left corner.
- Three steps of grey keep it readable: the card, its blocks a step darker,
  and black wells for rows and pictures. Values and knobs are white and grey;
  a value turns blue only while you hold it.

**Values you drag, as in Live.** Every value on a card works the same way.

- Drag a value up or down to change it. Hold **Shift** to drag finely.
- Double-click it, or **Option**-click it, for its default.
- Click a value, then press the arrow keys to step it.
- A row fills to its value, so you read levels at a glance. Pan and ranges
  across zero, such as Gain, fill from the middle.
- A value an automation lane plays, or a macro or device turns, is in the
  track's color, so you see what moves by itself.
- A row with two steps switches on a click. Three or four short choices show
  side by side: click one. A row with more steps opens a menu of them.
- A block's mode sits in its title line, on the right: click it for the
  choices. A block of switches is a column of buttons, two to a line.
- **A** and **B** in a card's title compare two settings. Click **B** to try
  a copy you can change, then switch back and forth; each switch is one Undo
  step. On a narrow card, use **Compare** in its **···** menu.
- More than fits goes on pages. When their names fit, each page is a tab:
  click one. Otherwise **‹** and **›** on the page line step through them, and
  its name lists them.
- On a big plug-in, the magnifier in the title bar searches every parameter.
  Matches show as values you drag up or down. Click the ring by one to pin it
  to the card. **Esc** closes the search.
- The foot says where the card's look comes from: **Auto**, **Mine**,
  **Device**, **Kit** or **Claude**.

A card shows the first look it finds: yours, then the one a device brings in
its file, then Auto. Pins stay on top of any look.

**Small plug-ins, big knobs.** A plug-in with up to six knobs and nothing else
gets big knobs across its card, as Live's small devices do: up to three side
by side, four to six in two columns, each value under its knob.

**What Claude changed, at a glance.** A value Claude's newest ask set has a
small white corner. Where it stood before shows as small marks: at the row's
edges, or a tick outside a knob's ring. Click a row's marks to go back.

**The controls you use come first.** In Auto, each card ranks its controls:
your pins, then what Claude changed, then what a lane plays, then the ones you
turn most, then the plug-in's own order. A big plug-in's first page is
**Top**, and a narrow card shows the first five.

- Togeda learns what you turn only on cards in Auto, and only on this Mac.
- The order is made when a track's chain opens and stays while it's open, so
  a control you can see never moves.
- **Forget What I Use** in the card's **···** menu starts that plug-in over.

**A view for what you're doing.** The switch on the right of the Detail
View's bar changes every card at once:

- **Graphic** (the start): each plug-in's picture, its EQ curve, delay
  taps or reverb tail, with five controls under it (pinned, changed and
  most-used first). The rest
  is a search away. A plug-in without a picture shows its top four as big
  knobs.
- **Detailed**: every control on the card, in its groups.
- **Compact**: every card one column, the first five of its ranking. The rest
  is a search away (**Search Parameters…** in the **···** menu).
- **Mix**: the level controls and meters.
- **Review**: only what Claude's newest ask changed. The plug-ins it didn't
  touch are counted at the end. On a track Claude's newest ask didn't
  change, Review is dimmed and the cards show as Graphic.

**Long chains fit.** When you open a track whose chain is wider than the
panel, the cards at the far end go narrow until it fits. A card you selected
or a look of your own keeps its width. This happens only when the chain
opens; after that it scrolls.

**Instruments show notes in, sound out.** An instrument's card says **MIDI**
in its head, with a dot that lights in the track's color with each note. Its
meter on the right edge is one bar, the sound coming out. A small keyboard at
the foot of the card lights the notes being played right now; hover it to
read their names.

**Big synths have tabs.** An instrument with many parameters gets a tab for
each of its own groups, with **Macros** first. Five tabs show; **More** lists
the rest. Each tab brings what helps on it: the notes being played on
Macros, the filter curve on Filter, the envelope on Amp, the wave on Osc.

**Small instruments are four cells.** An instrument you made with Claude
shows its wave, its few knobs, how many voices it plays at once, and its
glide as a number you drag. The keyboard at its foot lights the notes it
plays.

**MIDI devices show their notes.** A step sequencer shows its steps as a
grid: each note where it plays, the playing step a lighter column. Tabs above
switch what the grid shows: **Notes**, **Velocity**, **Chance** (how often a
step plays) and **Length**. An arpeggiator shows its order and the notes
it's holding. On the right edge a dot lights for each note, in place of
the level meters.

**Where notes become sound.** On a MIDI track the chain runs MIDI devices
first, then the instrument, then effects. A thin **notes → sound** mark
stands between the last MIDI device and the instrument. A MIDI device always
stays ahead of it: drop one later in the chain and it goes back before the
instrument.

**Modulators show what they move.** A device that moves other knobs, such as
an LFO or a sidechain ducker, draws its motion. Under the motion it names
each target, like **→ Little Keys · Cutoff**. The knob it moves gets a ring
in the track's color, so you can see the link from both ends.

**Kits are pads.** A drum kit's card is its pads, 4 by 4. A pad lights in
the track's color when it plays, and a muted pad's name goes grey. There's a
tab for each page of 16 pads that holds sounds; **‹** and **›** reach the
empty pages. Click a pad to pick it: beside the pads are its **M**, **S**,
**Level**, and **Listen**, which plays the pad once so only you hear it.

**Your looks, one click away.** Click **Look: …** in the card's foot for the
Look menu. The same menu is **Look** in the card's **···** menu and when you
right-click the card.

![The Look menu, opened from the card's foot](images/card-look-menu.png)

- Pick a look: **Auto** or one of yours under **Mine**. A check marks the one
  on the card.
- A look you pick is a try. **Keep** in the foot makes it yours for this
  plug-in, in every project. **Back** goes back.
- **Save Look…** names the look on the card (in the foot) and keeps it in your
  looks.
- Your looks are files in Music/Togeda/Looks, one per plug-in.

**Ask for the card you want.** Pick **Ask Agent for a Look…** in the Look menu
and say what you want:
"a big Peak Reduction knob with the meter beside it". Claude builds the look
from your words and the plug-in's parameters, and the card shows it at once.

![Claude's look on a card](images/card-claude-look.png)

- **Keep** makes it yours. **Back** goes back to the look from before.
- Claude can only write a look file, and only Togeda's controls on the grid.
  Togeda checks the file before it shows it.

**Arrange it by hand.** **Edit Look** in the Look menu shows the grid.

![Edit Look](images/card-edit-look.png)

1. Drag a control to move it. Drag its corner to make it bigger or smaller.
2. Click a parameter in the list beside the card to put it on the card, in the
   picked control or in a free place.
3. Pick a control, then what it should be: a knob, a large knob, a field, a
   meter, a switch or a menu, as its parameter allows. **Remove** takes it off.
4. Type a change in the line at the bottom and Claude makes it.
5. **Done** keeps the look as yours. **Revert** goes back to how it started.

When a plug-in update or a device's new version drops a parameter, its place
on the card stays, and Auto puts a parameter no other control holds there. The
foot says so. If nothing fits, the place shows dashed with the missing name
until you or Claude fill it.

![Search on a big synth](images/card-search.png)

## Audio settings

**Low latency, no surprises.** **Audio** in the info bar opens
the Audio menu, in three tabs, as in Live, Logic and Bitwig:

- **Output**: **Output Device**, **Cue Out**, **Engine Rate**, **Buffer
  Size** and the latency they make, and the dropouts heard while playing. Dropouts while
  nothing plays don't count.
- **Input**: the **Hardware Interface**, **Calibrate** and **Input
  Monitoring**.
- **Plug-ins**: how many Togeda found, **Rescan**, this project's switches,
  the plug-ins it misses and the heaviest ones.

The menu opens on the tab you used last. MIDI has its own menu, the socket
icon next to it (see [MIDI controllers](10-midi-controllers.md)).

![The Audio menu's Output tab: the device, Engine Rate and Buffer Size](images/audio-menu.png)

### Cue Out

**Your headphones get their own mix.** **Cue Out** is a pair of outputs
of your Output Device, such as **3/4** on your interface, for what you cue
([Cue](#cue)). It starts **Off**. On an output with only two channels, like
the Mac's speakers, it's off and says **needs a second output pair**.

To send previews and the Click to your headphones only:

1. Set **Cue Out** to a pair.
2. Tick **Preview to Cue** for previews in My Library and sound surfing on a
   plug-in card, and **Click to Cue** for the Click.

They then play only on Cue Out, so the speakers keep the mix. With Cue Out
off, they play on Main as before. Cue Out and the ticks are kept on this
Mac.

![The Audio menu's Output tab with Cue Out on 3/4, Preview to Cue ticked](images/audio-cue.png)

### Native playback (Togeda app)

**Play straight to your sound output.** The Togeda app
plays your project in the app itself, straight to your computer's sound
output: Core Audio on a Mac. There's nothing to set up.

**Pick where Togeda plays.** **Output Device** starts on **System Output**:
Togeda follows the output you pick in System Settings › Sound. Pick your
interface or headphones under **Output Device** instead and Togeda keeps
playing through them,
whatever the Mac's other sounds use. The pick is kept for this Mac. When the
device you picked isn't connected, Togeda plays through the system's output
and the menu says so; plug it back in and Togeda moves back to it.

- If Native can't start (no sound output, say), the Audio menu says why, with
  **Try Native**, and the info bar says it too. Togeda keeps trying on its own
  until the app answers.
- The microphone records in Native too: the app takes it straight from your
  Mac's input, and **Calibrate** beeps out of your speakers into it.

Native plays the audio in the project's folder, Music › Togeda › (project
name) › Audio Files. A file Togeda hasn't copied there yet plays silent, and
Togeda says so. It's there within a minute.

- Plug-ins run in the Togeda app, lined up exactly, and their windows and
  knobs work as always.
- **Hear your tweaks right away.** The track you've selected, the one your
  MIDI controller plays and any track with a plug-in window open play live,
  as Logic's live track: a knob, a preset or a note there is heard about
  0.1 s later instead of 0.3 s. The other tracks keep a safe lead so heavy
  sessions don't drop out. A track that drops out goes back to the safe lead
  until you select it again. It reaches the plug-ins your track plays into: move a fader into a return's
  reverb or a limiter on Main and you hear it right away, smoothly.
- **Tails ring on.** Jump or change the loop while the project plays and
  reverbs, delays and held notes carry on instead of cutting off. With no
  plug-in on Main, tracks without plug-ins play from the new place at once;
  with one, the project waits a moment for Main's plug-ins, as before.
- **No clicks.** Adding or removing a plug-in fades it in or out, and an
  edit under the playhead (a deleted clip, a clip gain change) crossfades.
- Main's loudness meter and Mono work too.
- Warped clips and Session View clips play as well. The app makes each
  warped clip's audio itself. A clip you just changed plays at once,
  stretched live while its new audio is made.
- Long files play from disk. The app keeps a decoded copy of each in its own
  folder, at most 4 GB, and the copies used longest ago go first. It reads a
  few seconds ahead of the playhead.
- The picture's guide audio plays like any other track.
- Recording works too: from another track, or from your interface's inputs
  (see below).

**Dial in your latency.** **Buffer Size** is Pro Tools' H/W Buffer Size.
It's in the Audio menu, and in
**Audio › Buffer Size** on the menu bar: 64, 128, 256 (to start), 512,
1024 or 2048 samples.

- A smaller buffer answers sooner: Play, faders, plug-in knobs and MIDI
  controllers.
- A larger one leaves more room for plug-ins. Pick it if you hear clicks.
- Sizes your output can't use aren't offered.
- Bluetooth headphones and AirPlay speakers keep the size macOS sets, so
  the rest of your Mac's sound plays on smoothly. The Audio menu says so.
- Togeda remembers your size on this computer.

**Play at the rate you work in.** **Engine Rate** sets the rate Togeda,
your plug-ins and your interface run at: 44.1, 48 (to start), 88.2 or
96 kHz. It's in the Audio menu, and in **Audio › Engine Rate** on the menu
bar. It belongs to this computer, as in Ableton Live, not to the project:

- Your projects don't change. Files at any rate play at the engine's rate.
- The engine starts again at the new rate, where you were.
- When the output runs at another rate, the Audio menu says so and macOS
  converts. Bluetooth headphones and AirPlay speakers always keep their own
  rate.
- When you quit, your interface goes back to the rate it ran at before.
- Exports and Commit Track take the engine's rate; pick the file's rate in
  Export.
- Your interface, the microphone and outboard gear run at it too. Calibrate
  once for each rate you use: Togeda keeps the round trip per rate.

The Audio menu shows the latency it makes, the output device, and the
dropouts the app heard while playing: the computer running out of time,
plug-ins coming back late, and long files not read in time.

**Unplug without losing your place.** If your interface or headphones go
away while Togeda plays, playback waits right where it was, and the project
and any take you're recording are kept. Togeda moves on to the Mac's output
(or back to the device you picked) as soon as there is one and says what it plays through ("Now playing
through MacBook Pro Speakers"). After the Mac sleeps, playback picks up where
it stopped. Exports don't use the output, so they finish either way.

**Low Latency on Windows.** Windows shares your output with every other app
by default, and so does Togeda. Turn on **Low Latency (Exclusive)** in the
Audio menu to give the output to Togeda alone, as a DAW's exclusive mode
does:

- Smaller Buffer Sizes open up, down to what your output allows.
- Other apps go quiet while Togeda has the output. Turn it off to hear them
  again.
- When the output can't do it, Togeda plays shared and says why: another
  app has it to itself, Windows' Sound settings don't allow it (the
  output's **Advanced** tab, **Exclusive Mode**), or the output can't run
  at 48 kHz.
- Togeda remembers it on this PC. It starts off.

### Record from your interface

**Record your gear and your mics, right on time.** In Native, a track's
**Input** can be your interface's own inputs: **In 1-2**, **In 3-4** and so
on, in stereo. The Togeda app plays and records on the interface's own
clock, so a take lands where you played it, to the sample.

To record from your interface:

1. Pick the interface under **Hardware Interface** on the Audio menu's
   **Input** tab, and
   pick it under **Output Device** on the **Output** tab too (or leave that on
   **System Output** and set your Mac's sound output to it).
2. Set a track's **Input** to the pair your mic or gear is plugged into.
3. Click its red dot (**Record Enable**), then **Record**.

**Calibrate once.** Under **Recording Latency** on the Audio menu's **Input** tab, in Native, **Calibrate** measures your
interface's round trip, from a sound going out to it coming back in:

1. Connect a cable from **Out 1-2** to **In 1-2**.
2. Click **Calibrate**. Togeda plays a click and listens for it.

Togeda keeps the number for this interface at this buffer size, and moves
every take back by it. Until you calibrate it uses an estimate, and the
Audio menu says so.

**Hear yourself through Togeda.** With **Input Monitoring** on (it is, to
start), the armed track's input plays through its fader and pan to Main
while you're stopped, playing or recording. Its plug-ins don't run on it
yet. To hear yourself with no delay at all, turn it off and use your
interface's direct monitoring.

- The microphone (your computer's own input) records too, in Native, on
  your Mac's own clock. Its **Calibrate** beeps once out of your speakers and
  listens for it, so turn them up a little and keep the room quiet.

![The Audio menu's Input tab](images/audio-input.png)

![In 1-2 to In 7-8 in a track's Input](images/input-pairs.png)

### Dropouts

**Find out why it clicked.** Every dropout you hear while playing gets a **yellow mark** in the ruler's
bar numbers and a line in the Audio menu that says where and why, as Ardour
marks xruns:

- **Dropout · Bass: Omnisphere**: the plug-in behind it, named with its
  track. Togeda notes which plug-in took longest on each track, so when a
  track's plug-ins come back late, or the Mac runs out of time while one
  plug-in takes half a cycle or more, you see who. Freeze it with **Commit
  Track**, or raise **Buffer Size**.
- **The computer was too busy to keep up**: the output ran late and no
  plug-in was to blame. Close other apps or raise **Buffer Size**.
- **Plug-ins came back late**: a track played without its plug-ins for a
  moment.
- **Audio wasn't read from disk in time**: a long file came in late.

Click a line to move the playhead there and play the spot again. Dropouts
close together count as one line. **Clear** empties the list and the marks.
They stay in your tab, not in the project.

### Plug-ins

**See what's using your CPU.** With the Togeda app running, the Audio menu's
**Plug-ins** tab lists the **heaviest plug-ins** while playing, as a share of one core,
like Ableton's Performance Impact. Click one to open its track in Track View.

- **Sleep silent plug-ins** (on): a plug-in with a second of silence going in
  and coming out rests until sound comes, as with Pro Tools' Dynamic Plug-in
  Processing. A reverb or delay stays awake until its tail dies away. Turn
  it off if a plug-in makes sound on its own, like noise or tape hiss.
- **Safe mode: plug-ins off** (under **This Project**) opens the project without
  loading its plug-ins. If the Togeda app closes twice in a row while loading a
  project's plug-ins, or quits unexpectedly once while loading them or
  playing, Togeda turns this on by itself for this session, and a bar names
  the plug-in that was loading. Choose **Keep Off** or **Load Plug-ins**.
  **Audio › Reopen with Plug-ins Off** turns it on by hand.
- **Find the plug-in that crashes.** In safe mode, bring plug-ins back one
  track at a time: **Load Next** on the bar (or **Load Next Track** in the
  Audio menu) loads Main's first, then the returns, then the tracks. A
  track's menu has **Load Plug-ins on This Track** to pick one yourself. If
  Togeda closes, the track that was loading is the one to look at; when every
  track is back, safe mode ends.
