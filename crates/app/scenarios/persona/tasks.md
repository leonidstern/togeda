# Persona tasks (agentic UI testing options 4 and 14)

Real tasks a long-time Pro Tools or Logic user does every day, on the Demo Song (Drums, Bass, Keys, Vocals with three
takes, Guitar; sections Intro, Verse, Chorus, Verse 2, Outro). The persona gets only the **ask**, cold: no steps, no
Togeda words it wouldn't know. Each task is scored against its **shortest** path (steps from the scenarios, checked
by `score.mjs --verify`), and is done when every **done** line holds (`session.sh check <task>`). **daw** is what that
person expects from their own DAW, so a finding can say where Togeda differs.

Format, one block a task (score.mjs reads it): `## <id> <title>`, then `persona:`, `ask:`, `done:` (one or more,
`expect:` steps), `shortest:` (steps separated by ` ; `), `daw:`.

## comp Comp a vocal from its takes
persona: Pro Tools
ask: The vocal has three takes. Use the third take for bars 5 to 9 in the comp.
done: expect:last_step=Copy to Main
done: expect:comps~16.00-32.00 Take 3
shortest: click:@track:Vocals ; do:ShowTakes ; drag:@take:Vocals/3|9>@take:Vocals/3|5 ; key:shift-alt-up
daw: Pro Tools shows takes as playlists under the track; a range on one goes to the main playlist with Copy Selection to Main Playlist.

## split Cut the bass at bar 9 and drop the rest
persona: Pro Tools
ask: Cut the bass part at bar 9 and delete everything of it after that.
done: expect:clips=7
done: expect:undo_steps=2
done: expect:track_clips~Bass 16.00-32.00
shortest: click:@lane:Bass|9 ; do:Split ; click:@lane:Bass|12 ; key:backspace
daw: Pro Tools: click with the Selector at bar 9, Separate Clip (B), select the right part, Delete.

## repeat Repeat the guitar three times
persona: Pro Tools
ask: Repeat the guitar part three more times right after itself.
done: expect:clips=10
shortest: click:@clip:Guitar ; do:Repeat ; type:3 ; key:enter
daw: Pro Tools: Repeat (Option+R) asks how many times.

## loop Loop bars 5 to 13
persona: Logic
ask: Loop the eight bars starting at bar 5 so they play over and over.
done: expect:loop=on 16.00-48.00
shortest: drag:@lane:Vocals|5>@lane:Vocals|13 ; key:l
daw: Logic: drag in the ruler's cycle area, or select and press Cycle (C).

## section Add a section called Bridge at bar 3
persona: Logic
ask: Mark bar 3 as a new section named Bridge.
done: expect:sections~Bridge@8.00
shortest: do:GoToStart ; do:ForwardOneBar ; do:ForwardOneBar ; do:AddSection ; type:Bridge ; key:enter
daw: Logic: Create Marker (Option+') at the playhead, then rename it; or an arrangement marker.

## group Put the bass and keys in a group
persona: Logic
ask: Put the bass and the keys in one group so you can fold them together.
done: expect:groups=Group 1: Bass, Keys
shortest: click:@track:Bass ; shift:@track:Keys ; key:cmd-g
daw: Logic: select the tracks, Create Track Stack (Shift+Cmd+D), folder stack.

## gain Turn two clips down 6 dB
persona: Pro Tools
ask: Turn the bass clip and the guitar clip down by 6 dB, without touching their faders.
done: expect:selected_clip_gains=-6, -6
shortest: click:@clip:Bass ; cmd:@clip:Guitar ; click:@−6
daw: Pro Tools: Clip Gain, per clip, with the clip gain line or Ctrl+Shift+↓ in 1 dB steps.

## deltime Take bars 5 to 9 out of the song
persona: Pro Tools
ask: Remove bars 5 to 9 from the whole song, closing the gap on every track.
done: expect:sections~Chorus@32.00
shortest: drag:@lane:Vocals|5>@lane:Vocals|9 ; do:DeleteTime
daw: Pro Tools: select the time on all tracks and Cut Time (from the Event > Time Operations window).

## midi A new MIDI track under the keys
persona: Logic
ask: Make a new software-instrument track right under the keys.
done: expect:track_names=Drums, Bass, Keys, MIDI 1, Vocals, Guitar
shortest: click:@track:Keys ; key:cmd-alt-shift-t
daw: Logic: New Software Instrument Track (Option+Cmd+S), added under the selected track.

## dup Duplicate the guitar part
persona: Logic
ask: Put a copy of the guitar part straight after it.
done: expect:clips=8
done: expect:selected_clip_starts=112.00
shortest: click:@clip:Guitar ; key:cmd-d
daw: Logic: Repeat Regions once (Cmd+R) or Option-drag; Pro Tools: Duplicate (Cmd+D).

## mute Mute the drums
persona: Pro Tools
ask: Mute the drums.
done: expect:muted_tracks=Drums
shortest: click:@track:Drums ; key:shift-m
daw: Pro Tools: the M button, or Shift+M on the selected tracks.
