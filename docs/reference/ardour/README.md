# Ardour source map

Where each feature lives in Ardour's source, so a thread can read the right
files straight away. Ardour main at commit cc2b139 (2026-10-28),
https://github.com/Ardour/ardour (file URL: `https://github.com/Ardour/ardour/blob/master/<path>`).

**Ardour is GPL-2.0+.** Togeda only takes permissive code (CLAUDE.md), so
Ardour is reading material: learn the behavior, never copy or translate code.
This map lists paths and class names only. Also GPL inside the tree:
`libs/aaf` (LibAAF) and `libs/ptformat`.

Layout: `libs/ardour` is the engine and session model (no GUI),
`libs/temporal` is time and the tempo map, `libs/pbd` is the base (undo,
signals, state), `gtk2_ardour` is the GUI (editor, mixer, dialogs),
`libs/canvas` + `libs/waveview` draw the timeline. In `libs/<x>`, headers are
in `libs/<x>/<x>/`. `FILES.md` lists every file with its classes; the editor
interaction files are described one by one in
`/mnt/project-files/browser-daw/ardour-details/files-read.md` (thread "Study
Ardour micro-interactions").

## Features

Engine paths are `libs/ardour/` unless shown; GUI paths are `gtk2_ardour/`.

| Feature | Engine / model | GUI | Notes |
|---|---|---|---|
| Session, save/load, snapshots | `session.cc`, `session_state.cc`, `session_transport.cc` | `editor_snapshots.cc`, `session_option_editor.cc` | XML session file written by `Stateful::get_state` (`libs/pbd/stateful.cc`) |
| Tracks and buses | `route.cc`, `track.cc`, `audio_track.cc`, `midi_track.cc` | `route_time_axis.cc`, `audio_time_axis.cc`, `route_ui.cc` | A Route owns an ordered processor list |
| Signal flow / processors | `processor.cc`, `amp.cc`, `delivery.cc`, `io.cc`, `polarity_processor.cc` | `processor_box.cc` | Fader is `Amp` + `GainControl` (`gain_control.cc`) |
| Process graph, threading | `graph.cc`, `graphnode.cc`, `audioengine.cc`, `port_manager.cc` | | Parallel DSP across routes |
| Latency compensation | `latent.cc`, `port_manager.cc`, `route.cc` | | `Latent` base for processors |
| Disk I/O, butler | `disk_reader.cc`, `disk_writer.cc`, `butler.cc` | | Read-ahead buffers outside the RT thread |
| Audio backends | `libs/backends/{coreaudio,alsa,jack,portaudio,pulseaudio,dummy}` | `engine_dialog.cc` | |
| Regions | `region.cc`, `audioregion.cc`, `midi_region.cc`, `region_factory.cc` | `region_view.cc`, `audio_region_view.cc`, `region_editor.cc`, `audio_region_editor.cc` | Non-destructive slice of a Source |
| Playlists, layering, takes | `playlist.cc`, `audio_playlist.cc`, `playlist_factory.cc` | `playlist_selector.cc`, `editor_ops.cc` | Layering modes and overlap rules |
| Fades and crossfades | `audioregion.cc` (fade in/out curves, shapes) | `audio_region_view.cc`, `crossfade_edit.h` (older crossfade editor) | Fade shapes as gain curves on the region |
| Region gain envelope | `audioregion.cc` (envelope `AutomationList`) | `audio_region_view.cc`, `automation_line.cc` | Ardour's clip gain line |
| Region FX (clip plug-ins) | `region_fx_plugin.cc` | `region_fx_line.cc`, `region_fx_properties_box.cc` | Plug-ins on a region, like Clip FX |
| Sources and audio files | `source.cc`, `audiofilesource.cc`, `sndfilesource.cc`, `source_factory.cc` | | `broadcast_info.cc` reads/writes BWF bext |
| Import | `import.cc`, `import_pt.cc` | `editor_audio_import.cc`, `sfdb_ui.cc`, `ardour_ui_aaf.cc` | Pro Tools sessions via `libs/ptformat`, AAF via `libs/aaf` |
| Export and stems | `export_handler.cc`, `export_graph_builder.cc`, `export_*.cc`, `libs/audiographer` | `export_dialog.cc`, `editor_export_audio.cc` | Loudness analysis: `analysis_graph.cc`, `lufs_meter.cc`, `loudness_dialog.cc` |
| Plug-ins | `plugin_insert.cc`, `lv2_plugin.cc`, `vst3_plugin.cc`, `audio_unit.cc`, `luaproc.cc` | `plugin_ui.cc`, `generic_pluginui.cc`, `plugin_selector.cc` | `plugin_manager.cc` scans |
| Sends, returns, aux | `send.cc`, `internal_send.cc`, `internal_return.cc`, `return.cc` | `send_ui.cc`, `mixer_strip.cc` | Aux sends are `InternalSend` |
| VCAs | `vca.cc`, `vca_manager.cc`, `slavable.cc`, `slavable_automation_control.cc` | `vca_master_strip.cc` | Masters scale slaves' gain |
| Route groups (mix/edit) | `route_group.cc` | `route_group_dialog.cc`, `group_tabs.cc`, `editor_group_tabs.cc` | Shared gain, mute, solo, selection |
| Mixer, metering | `meter.cc`, `monitor_processor.cc`, `mixer_scene.cc` | `mixer_ui.cc`, `mixer_strip.cc`, `gain_meter.cc`, `level_meter.cc`, `meterbridge.cc` | Mixer scenes recall settings |
| Panning | `panner.cc`, `panner_manager.cc`, `libs/panners` | `panner_ui.cc` | |
| Automation | `automation_list.cc`, `automation_control.cc`, `automation_watch.cc` | `automation_line.cc`, `automation_time_axis.cc` | Modes Manual/Play/Write/Touch/Latch in `AutoState` |
| Tempo map, meter, BBT | `libs/temporal/tempo.cc`, `libs/temporal/timeline.cc`, `libs/temporal/beats.cc`, `libs/temporal/superclock.cc` | `editor_tempodisplay.cc`, `tempo_dialog.cc` | Audio time vs music time per object (`timepos_t`) |
| Markers, ranges, sections | `location.cc` | `editor_markers.cc`, `marker.cc`, `location_ui.cc`, `editor_sections.cc` | Arrangement sections are ranges |
| Snap and grid | | `editor.cc` (`snap_to*`), `editor_rulers.cc`, `rc_option_editor.cc` | |
| Editing ops (cut, ripple, nudge, split) | `playlist.cc`, `region.cc` | `editor_ops.cc`, `editor_selection.cc`, `editor_keys.cc` | Ripple modes in the editor |
| Mouse drags and tools | | `editor_drag.cc`, `editor_mouse.cc`, `editor_canvas_events.cc`, `verbose_cursor.cc` | See ardour-details notes |
| Waveforms and timeline canvas | `libs/waveview/wave_view.cc`, `libs/canvas` | `editor_canvas.cc`, `editor_cursors.cc`, `editor_summary.cc`, `mini_timeline.cc` | Peak files and cached waveform images |
| Strip Silence | `strip_silence.cc` | `strip_silence_dialog.cc` | |
| Transients, Rhythm Ferret | `transient_detector.cc`, `onset_detector.cc` | `rhythm_ferret.cc` | Split at transients |
| Time stretch | `rb_effect.cc`, `st_stretch.cc`, `sp_stretch.cc`, `midi_stretch.cc` | `time_fx_dialog.cc`, `editor_timefx.cc` | Rubber Band (GPL), SoundTouch, StaffPad |
| Quantize (MIDI) | `quantize.cc` | `quantize_dialog.cc` | |
| MIDI editing | `midi_model.cc`, `midi_region.cc`, `libs/evoral` | `midi_region_view.cc`, `note.cc`, `pianoroll.cc`, `step_editor.cc`, `velocity_ghost_region.cc` | |
| Clip launching (cues) | `triggerbox.cc` | `trigger_page.cc`, `triggerbox_ui.cc`, `cuebox_ui.cc`, `trigger_ui.cc`, `cue_editor.cc` | Ardour's Session View equivalent |
| Undo/redo | `libs/pbd/undo.cc`, `libs/pbd/command.cc`, `session_command.cc` | `editor_ops.cc` (`begin_reversible_command`) | Memento commands store before/after state |
| Selection | `selection.cc` | `editor_selection.cc`, `selection.cc` | |
| Keyboard shortcuts | | `ardour.keys.in`, `*.bindings`, `keyeditor.cc`, `ardour_ui_keys.cc` | |
| Control surfaces, MIDI learn | `libs/ctrl-interface`, `libs/surfaces/*` | | Generic MIDI learn: `libs/surfaces/generic_midi` |
| Video | | `video_timeline.cc`, `video_monitor.cc`, `video_image_frame.cc` | Uses an external video server |
| Lua scripting | `luabindings.cc`, `luascripting.cc` | `luainstance.cc` | `share/scripts` holds example scripts |
