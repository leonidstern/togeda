# First-click tasks (agentic UI testing option 15)

Can a Pro Tools or Logic user find where to start? For each task an agent sees only the starting picture and the ask,
and says where it would click first. `first-click.mjs score` compares that point with where the right control is.
One picture can mislead (persona rounds, option 14, cover it better); this is the cheap check that things can be found.

Format, one block a task (first-click.mjs reads it): `## <id>`, then `ask:` (what the person wants, in their words, no
Togeda names), `setup:` (steps before the picture, ` ; ` between them, optional), `right:` (target names, ` | ` between
them; a name also matches its parts, `clip:Guitar` takes `clip:Guitar|body`), `daw:` (where that DAW has it).

## play
ask: Play the song from where it is.
right: Play
daw: Pro Tools and Logic: the transport's Play button (or Space).

## loop
ask: Make the song keep playing the same part over and over.
right: Loop | ruler:loop
daw: Logic: the Cycle button in the control bar; Pro Tools: Loop Playback in the transport.

## solo
ask: Listen to the bass on its own.
right: Solo Bass
daw: The S button on the track's header or channel strip.

## mute
ask: Silence the keys.
right: Mute Keys
daw: The M button on the track's header or channel strip.

## volume
ask: Turn the bass down.
right: Bass volume
daw: The track's volume fader or the header's volume slider.

## pan
ask: Move the guitar over to the left speaker.
right: Guitar pan
daw: The track's pan knob.

## arm
ask: Get the vocal track ready to record on.
right: Record Enable Vocals
daw: The red Record Enable button on the track header.

## select
ask: Select the guitar part.
right: clip:Guitar
daw: Click the clip (Logic: the region; Pro Tools: with the Grabber).

## export
ask: Bounce the whole song to a WAV file.
right: Export
daw: Pro Tools: File › Bounce Mix; Logic: File › Bounce › Project or Section.

## history
ask: Go back to a version of the song you saved earlier.
right: History
daw: Pro Tools: File › Restore from Backup or session copies; Logic: File › Revert to › a saved version.

## share
ask: Send the song to someone so they can listen to it.
right: Share
daw: Pro Tools: Share (cloud collaboration); Logic: File › Share.

## import
ask: Bring an audio file from your computer into the song.
right: Import
daw: Pro Tools: File › Import › Audio; Logic: File › Import › Audio File, or drag from the Finder.

## snap
ask: Turn snapping to the grid off.
right: Snap: Medium
daw: Logic: the Snap menu in the tracks area; Pro Tools: Slip mode instead of Grid.

## clip-gain
ask: Make this bass clip 6 dB quieter.
setup: click:@clip:Bass
right: −6 | Gain
daw: Pro Tools: Clip Gain on the clip or its fader; Logic: the region's Gain in the inspector.

## reverse
ask: Make this clip play backwards.
setup: click:@clip:Bass
right: Reverse
daw: Pro Tools: AudioSuite › Reverse; Logic: the region's Reverse in the inspector.
