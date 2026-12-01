# Mixer and Session View: wiring (for the window's root view)

The Session View and the strips read the shared `Entity<Doc>` (panels::state) and this person's `Entity<Mix>`.
The root view owns both and does three things:

1. **Mount** from the view switch (Tab in the Live key set, Cmd+= otherwise):
   `let mix = cx.new(|_| Mix::new());` once, then `cx.new(|cx| SessionView::new(doc.clone(), mix.clone(), cx))`.
   Focus it with `view.read(cx).focus_handle()` when it shows.
2. **Every frame while connected** (where the timeline reads `Live::transport`):
   - `mix.update(cx, |m, cx| m.set_transport(playback::transport(t.playing, t.pos, live.rate as f64, &song), cx))`
   - `mix.update(cx, |m, _| m.set_meters(playback::meters(&session::snapshot_track_ids(&song, &tl), &live.meters.lock().unwrap())))`:
     the snapshot's tracks in order (audio tracks, then groups and VCAs, then returns; Main's level comes last).
3. **Rebuild the snapshot** on `MixEvent::Solo`, `MixEvent::Launch` and `DocEvent::Changed`
   (`cx.subscribe(&mix, ...)`): build the `SnapshotInput` as today, then
   `mix.update(cx, |m, _| playback::apply(m, &song, &mut input))`, then `snapshot::build(&input)` and send it.
   `MixEvent::Live { id }` comes while a fader, pan or send drag is held: app/timeline.rs `live_to_app` sends the held value
   to the app (`nativeLive`, linear, the snapshot track's index); the doc write comes on release and resends.

Launch pieces are made 90 s ahead; `set_transport` emits `MixEvent::Launch` again when they run low, so step 3 keeps
them coming. Launched MIDI clips play their notes (`LaunchPiece::notes`); warped ones are listed in `Built::gaps` for now.

The snapshot carries the whole mix (`session::build_snapshot_with`): group and VCA tracks, returns, sends, each
track's Output and Main's volume, so sends and returns sound in Native.

`MixEvent::Start` comes when a clip or scene is launched while stopped: the root view starts the transport after
sending the launch (Live). `SessionEvent::Files` comes when audio files are dropped on a slot: the root view keeps
them in Audio Files, imports them through the app (`Live::import`; WAV only without it) and writes `place_files`.

## Groups, mix groups and VCAs

A column head's right-click menu (`SessionView::track_items`, main.tsx `trackMenu`'s mixer part) groups the selected
tracks (Cmd+G, Ungroup Cmd+Shift+G), opens or closes a group, moves a track out of its group, puts the selected tracks
in a mix group or under a VCA (New Mix Group, New VCA, turn a mix group on or off, delete it), renames, and deletes
tracks, groups (with their tracks), VCAs and returns. Each is one named Undo step through the `Editor`
(`group_tracks`, `ungroup`, `move_into_group`, `add_mix_group`, `set_mix`, `set_mix_group`, `delete_mix_group`,
`add_vca`, `set_vca`, `delete_track`).

- **Selection**: Cmd-click a head adds or takes out a track, Shift-click takes every column from the first selected;
  `Doc::selected_tracks()` (the page's `st.trackSel`). A track in a mix group that's on selects with its group.
- **Linked moves** (`mixer::targets`): a fader moves every selected track and each one's mix group by the same dB
  (one Undo step on release, live while held), M and S go to the same tracks; pan, sends and Output stay per track.
- **Folds are per person** (`Mix::folds`): a group shows as the project has it (`closed`, how it was made) until you
  open or close it from its chevron or menu; a closed group hides its tracks' columns.
