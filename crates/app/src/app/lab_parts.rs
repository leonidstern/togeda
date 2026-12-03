//! The component lab's timeline parts (step B; Leo 2026-12-02, "do recs" on the lab outline): each part of the
//! arrangement in its states, shot from the real editor with no screen as the guide's pictures are (`Work`, Night
//! Drive, `Shooter` steps) and cut to the part. `lab --shots` adds them to its gallery after the kit's pages, each
//! state with what the window says (`Shooter::state`) as its words.
use super::*;

/// One part's page: its states, each a picture and its words.
pub struct PartPage {
    /// "Timeline parts" (step B) or "Panels, cards and sheets" (step C).
    pub group: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// (state, picture file, words)
    pub cells: Vec<(&'static str, String, Vec<String>)>,
}

/// A state: what it is, the cut in points (x, y, width, height of the 1440x860 window), and the shot.
struct Cell { label: &'static str, cut: (f32, f32, f32, f32), shot: Shot }

fn cell(label: &'static str, cut: (f32, f32, f32, f32), steps: &'static [&'static str]) -> Cell {
    Cell { label, cut, shot: shot("lab", label, None, steps) }
}
impl Cell {
    fn setup(mut self, f: fn(&mut Prep) -> Result<()>) -> Self { self.shot.setup = f; self }
    fn live(mut self, f: fn(&mut Shooter, &Ids) -> Result<()>) -> Self { self.shot.live = f; self }
    fn after(mut self, f: fn(&mut Shooter, &Ids) -> Result<()>) -> Self { self.shot.after = f; self }
}

struct Part { name: &'static str, about: &'static str, cells: Vec<Cell> }

// The window's places in points (guide_shots' `shots` has the same map): the toolbar 0-52, the overview 52-90, the
// sections and ruler 90-145, the headers 280-540, the lanes from 540, the tracks 145-540, the Detail View from 533,
// the info bar 832-860.
const TOOLBAR: (f32, f32, f32, f32) = (0.0, 0.0, 1440.0, 52.0);
const DISPLAYS: (f32, f32, f32, f32) = (570.0, 0.0, 420.0, 52.0);
const RULER: (f32, f32, f32, f32) = (540.0, 52.0, 900.0, 94.0);
const HEADERS: (f32, f32, f32, f32) = (280.0, 145.0, 262.0, 390.0);
const LANES: (f32, f32, f32, f32) = (540.0, 145.0, 900.0, 390.0);
const TRACKS: (f32, f32, f32, f32) = (280.0, 145.0, 1160.0, 390.0);
const INFO: (f32, f32, f32, f32) = (0.0, 830.0, 1440.0, 30.0);

fn parts() -> Vec<Part> {
    vec![
        Part { name: "Toolbar and transport", about: "The toolbar is the title bar: name, Snap and Nudge, the transport, the displays, people and the icon strip.", cells: vec![
            cell("Stopped", TOOLBAR, &[]),
            cell("Loop on", TOOLBAR, &["do:LoopPlayback"]),
            cell("Snap off", TOOLBAR, &["do:SnapToggle"]),
            cell("Ben in the room", TOOLBAR, &[]).live(ben),
        ] },
        Part { name: "Displays", about: "Position, loop, the main counter, tempo and signature.", cells: vec![
            cell("Bars", DISPLAYS, &[]),
            cell("Time", DISPLAYS, &["do:BarsOrTime"]),
        ] },
        Part { name: "Ruler and sections", about: "The overview, section pills and the ruler at different zooms, with the loop brace.", cells: vec![
            cell("Default zoom", RULER, &[]),
            cell("Whole project", RULER, &["do:FitProject"]),
            cell("Zoomed in", RULER, &["do:ZoomIn", "do:ZoomIn", "do:ZoomIn"]),
            cell("Loop on", RULER, &["do:LoopPlayback"]),
        ] },
        Part { name: "Tempo track", about: "Under the ruler once the project has a change: a ramp into the Chorus, a step down, two bars of 7/8.", cells: vec![
            cell("Ramp, step and 7/8", (280.0, 52.0, 1160.0, 190.0), &["do:FitProject"]).setup(tempo_setup),
        ] },
        Part { name: "Track header", about: "Name, record, number, S, inserts, volume and pan, in each state a track takes.", cells: vec![
            cell("Rest", HEADERS, &["move:700,820"]),
            cell("Drums selected", HEADERS, &["click:315,158", "move:700,820"]),
            cell("Drums muted", HEADERS, &["click:315,158", "do:MuteTrack", "move:700,820"]),
            cell("Drums soloed", HEADERS, &["click:315,158", "do:SoloTrack", "move:700,820"]),
            cell("Drums inactive", HEADERS, &["click:315,158", "do:MakeInactive", "move:700,820"]),
            cell("Drums protected", HEADERS, &["click:315,158", "do:ProtectTrack", "move:700,820"]),
            cell("Group, open", HEADERS, &["click:315,158", "shift:310,240", "do:GroupTracks", "move:700,820"]),
            cell("Group, closed", HEADERS, &["move:700,820"]).setup(group_closed_setup),
            cell("Mix group and VCA", HEADERS, &["move:700,820"]).setup(mix_setup),
            cell("MIDI tracks", HEADERS, &["do:FitProject", "move:700,820"]).setup(midi_setup),
            cell("Chat counts (Ben's pin on the Bass)", HEADERS, &["move:700,820"]).setup(comments_setup),
        ] },
        Part { name: "Audio clips", about: "Clips on their tracks as the arrangement draws them (the Waveforms page has each state alone).", cells: vec![
            cell("Rest", LANES, &["move:700,820"]),
            cell("Bass selected", LANES, &["click:900,240", "move:700,820"]),
            cell("Bass muted", LANES, &["click:900,240", "do:MuteClip", "move:700,820"]),
            cell("Bass locked", LANES, &["click:900,240", "do:LockClip", "move:700,820"]),
            cell("Crossfade across an edit", LANES, &["click:929,121", "do:ZoomIn", "do:ZoomIn", "do:ZoomIn", "move:700,820"]).setup(crossfade_setup),
            cell("Whole project", LANES, &["do:FitProject", "move:700,820"]),
        ] },
        Part { name: "Grid at zoom levels", about: "The arrangement's grid as you zoom: bar lines, beat lines once there is room, the zebra every other bar (or every few bars far out).", cells: vec![
            cell("Whole project", LANES, &["do:FitProject", "move:700,820"]),
            cell("Default zoom", LANES, &["move:700,820"]),
            cell("Zoomed in once", LANES, &["do:ZoomIn", "move:700,820"]),
            cell("Zoomed in twice: beat lines", LANES, &["do:ZoomIn", "do:ZoomIn", "move:700,820"]),
            cell("Zoomed in four times", LANES, &["do:ZoomIn", "do:ZoomIn", "do:ZoomIn", "do:ZoomIn", "move:700,820"]),
            cell("Zoomed out twice", LANES, &["do:ZoomOut", "do:ZoomOut", "move:700,820"]),
        ] },
        Part { name: "MIDI clips", about: "Notes in the track color on a dark shade, as strong as their velocity, loop notches.", cells: vec![
            cell("Kick build, hats, bass, chords", TRACKS, &["do:FitProject", "move:700,820"]).setup(midi_setup),
            cell("A MIDI clip selected", TRACKS, &["do:FitProject", "click:685,380", "move:700,820"]).setup(midi_setup),
        ] },
        Part { name: "Piano roll", about: "A MIDI clip's notes in the Clip View (Live's mouse moves): the roll, Draw mode, the lanes bar (Expand went with #615: the Detail View's edge drags taller).", cells: vec![
            cell("Bass line", (250.0, 533.0, 1190.0, 327.0), &["do:FitProject", "click:685,380", "move:700,850"]).setup(midi_setup),
            cell("Draw mode (B)", (250.0, 533.0, 1190.0, 327.0), &["do:FitProject", "click:685,380", "move:900,700", "key:b"]).setup(midi_setup),
            cell("Chords", (250.0, 533.0, 1190.0, 327.0), &["do:FitProject", "click:685,450", "move:700,850"]).setup(midi_setup),
        ] },
        Part { name: "Take lanes", about: "The Vocals' three takes under the track, the parts it plays lit.", cells: vec![
            cell("Takes shown", (280.0, 370.0, 1160.0, 300.0), &["click:500,387", "do:ShowTakes", "move:700,820"]),
        ] },
        Part { name: "Automation", about: "A track's first lane over its own clips (A), volume and pan lines.", cells: vec![
            cell("Lanes shown", TRACKS, &["do:FitProject", "key:a", "move:700,820"]).setup(auto_setup),
            cell("Button above the headers, off", (280.0, 90.0, 262.0, 56.0), &["move:700,820"]),
            cell("Button above the headers, lit", (280.0, 90.0, 262.0, 56.0), &["key:a", "move:700,820"]),
        ] },
        Part { name: "Selection and lines", about: "Selected time over each track color, selected tracks, the insert line.", cells: vec![
            cell("Range over Bass and Keys", TRACKS, &["drag:1000,260,1200,330"]),
            cell("Three tracks selected", TRACKS, &["click:500,215", "shift:500,297", "shift:500,362", "move:700,820"]),
            cell("Insert line", TRACKS, &["click:1100,270", "move:700,820"]),
        ] },
        Part { name: "Overview", about: "The whole project small, the view's box on it.", cells: vec![
            cell("Default zoom", (540.0, 52.0, 900.0, 38.0), &[]),
            cell("Whole project", (540.0, 52.0, 900.0, 38.0), &["do:FitProject"]),
        ] },
        Part { name: "Pins and pin card", about: "A comment on a track is a pin: the author's dot, its card opening in place.", cells: vec![
            cell("Ben's pin on the Bass", LANES, &["move:700,820"]).setup(comments_setup),
            cell("Its card open", (540.0, 100.0, 900.0, 480.0), &["do:ShowComments", "click:809,236", "move:700,820"]).setup(comments_setup),
        ] },
        Part { name: "People", about: "Others in the project: their pointer with their name, their avatar in the toolbar.", cells: vec![
            cell("Ben's pointer on the Vocals", LANES, &[]).live(ben),
        ] },
        Part { name: "Picture", about: "The picture track's row under the ruler: header, filmstrip, cut marks; the floating window.", cells: vec![
            cell("Picture row", (280.0, 52.0, 1160.0, 300.0), &["settle:1500", "move:700,820"]).setup(picture_setup),
            cell("Floating window", (0.0, 0.0, 1440.0, 860.0), &["do:ShowPictureWindow", "settle:1500", "move:700,820"]).setup(picture_setup),
        ] },
        Part { name: "Info bar", about: "What the bar says: the pointer's words, the selection, the right-hand status and icons.", cells: vec![
            cell("Nothing selected", INFO, &["move:700,820"]),
            cell("Bass selected", INFO, &["click:900,240", "move:1100,700"]),
        ] },
        Part { name: "Chat narrowed to a track", about: "The Bass's chat button (or Show Chat for Bass) opens the one Chat narrowed to the Bass: only its messages, the box asks about the Bass, × shows everything.", cells: vec![
            cell("Only the Bass", (900.0, 52.0, 540.0, 780.0), &["move:700,820"]).setup(comments_setup).after(narrow_bass),
            cell("The whole window", (0.0, 0.0, 1440.0, 860.0), &["move:700,820"]).setup(comments_setup).after(narrow_bass),
        ] },
        Part { name: "Update bar", about: "A new version is ready: Restart, never by itself.", cells: vec![
            cell("Ready", (0.0, 0.0, 1440.0, 60.0), &["update:ready"]),
        ] },
    ]
}

/// Step C (Leo 2026-12-02, "do recs" on the lab outline): the panels, cards and sheets, shot the same way.
fn panels() -> Vec<Part> {
    const WIN: (f32, f32, f32, f32) = (0.0, 0.0, 1440.0, 860.0);
    const DETAIL: (f32, f32, f32, f32) = (0.0, 533.0, 1440.0, 327.0);
    const SIDE: (f32, f32, f32, f32) = (1140.0, 52.0, 300.0, 808.0);
    const BROWSER: (f32, f32, f32, f32) = (0.0, 52.0, 280.0, 808.0);
    // The Detail View 40 pt taller (`pick`), cut from its top to the info bar.
    const LOOKS: (f32, f32, f32, f32) = (280.0, 486.0, 1160.0, 344.0);
    vec![
        Part { name: "Browser panel", about: "The left panel: Project Audio, Projects with their alternatives, Tracks, Plug-ins, a search.", cells: vec![
            cell("Project Audio", BROWSER, &["move:700,820"]),
            cell("Projects", BROWSER, &["click:63,127", "move:700,820"]).setup(projects_setup),
            cell("Tracks", BROWSER, &["click:55,157", "move:700,820"]),
            cell("Plug-ins", BROWSER, &["click:50,215", "move:700,820"]),
            cell("Search: bass", BROWSER, &["click:139,80", "type:bass", "move:700,820"]),
        ] },
        Part { name: "Clip View", about: "The Detail View on an audio clip: fields, Warp, Clip FX with versions, the clip's own picture.", cells: vec![
            cell("Bass clip", DETAIL, &["click:27,25", "click:800,240", "move:1100,400"]),
            cell("Vocals take, warped", DETAIL, &["click:27,25", "click:900,340"]),
        ] },
        Part { name: "Plug-in cards and racks", about: "Track View: each insert as a card (CLA-76 bypassed on the Bass), the Vocals' rack open and folded.", cells: vec![
            cell("Bass: a card bypassed", DETAIL, &["click:27,25", "click:55,240", "move:1100,400"]),
            cell("Vocals: a rack", DETAIL, &["click:27,25", "click:55,387", "move:1100,400"]).setup(rack_setup),
            cell("Vocals: a plug-in folded in the rack", DETAIL, &["click:27,25", "click:55,387", "move:1100,400"]).setup(rack_fold_setup),
        ] },
        Part { name: "Plug-in card looks", about: "Plug-in card system (Leo 2026-12-03, CF with CD and CE, AA, AD, AE): the body on its unit grid from the card's look, the Look line, search, Ask Agent for a Look and Edit Look.", cells: vec![
            cell("An EQ in Auto", LOOKS, &["move:1100,400"]).setup(eq_setup).after(pick_drums),
            cell("A card with a Mine look", LOOKS, &["move:1100,400"]).setup(mine_setup).after(mine_look),
            cell("Ask Agent for a Look: the prompt", LOOKS, &["move:1100,400"]).setup(comp_setup).after(ask_prompt),
            cell("Claude's look: Back or Keep", LOOKS, &["move:1100,400"]).setup(comp_setup).after(claude_look),
            cell("Edit Look", LOOKS, &["move:1100,400"]).setup(mine_setup).after(edit_look),
            cell("The looks' list from the foot", (280.0, 300.0, 1160.0, 530.0), &["move:1100,400"]).setup(mine_setup).after(look_list),
            cell("A big synth with search", LOOKS, &["move:1100,400"]).setup(synth_setup).after(synth_search),
            cell("A big synth's pages", LOOKS, &["move:1100,400"]).setup(synth_setup).after(pick_bass),
        ] },
        Part { name: "Session View and mixer", about: "Tab: the clip grid with scenes from the sections, and the mixer strips under it (audio, return, Main).", cells: vec![
            cell("Session View", WIN, &["do:ToggleSessionView", "move:700,820"]).setup(session_setup),
            cell("Mixer strips", (280.0, 238.0, 1160.0, 622.0), &["do:ToggleSessionView", "move:700,820"]).setup(session_setup),
            cell("A VCA's strip", (560.0, 60.0, 880.0, 800.0), &["do:ToggleSessionView", "move:700,820"]).setup(mix_setup),
        ] },
        Part { name: "Chat, Notes, Versions, Undo History", about: "The right panel's tabs: the Chat with a pin's card, the shared Notes, a version's menu, Undo History.", cells: vec![
            cell("Chat", SIDE, &["do:ShowComments", "move:700,820"]).setup(comments_setup),
            cell("Notes", SIDE, &["do:ShowNotes", "move:700,820"]).setup(notes_setup),
            cell("Version History", SIDE, &["do:ShowVersionHistory", "move:700,820"]).setup(version_setup),
            cell("Undo History", SIDE, &["click:900,240", "do:Duplicate", "do:NudgeRight", "do:NudgeRight", "do:MuteClip", "do:Undo", "do:Undo", "do:ShowUndoHistory", "move:1300,200"]),
        ] },
        Part { name: "Audio and MIDI menus", about: "The info bar's Audio and MIDI menus in one frame: Output, Input; Controllers with an activity dot, Map.", cells: vec![
            cell("Audio: Output", (1090.0, 466.0, 342.0, 368.0), &[]).live(audio_out),
            cell("Audio: Input", (1090.0, 494.0, 342.0, 340.0), &[]).live(audio_in),
            cell("MIDI: Controllers", (1006.0, 664.0, 426.0, 170.0), &[]).live(midi_controllers),
            cell("MIDI: Map", WIN, &[]).live(midi_map),
        ] },
        Part { name: "Sheets", about: "Export, Set Start Timecode, Send Feedback and Alternatives as they open over the window.", cells: vec![
            cell("Export", WIN, &["click:700,180", "do:Export", "move:700,820"]),
            cell("Set Start Timecode", (490.0, 66.0, 450.0, 274.0), &["do:SetStartTimecode"]),
            cell("Send Feedback", (480.0, 72.0, 480.0, 444.0), &["do:SendFeedback"]),
            cell("Alternatives", (508.0, 70.0, 424.0, 200.0), &["do:Alternatives"]).setup(|p| p.edit("anna", |d, _| { let _ = editor_core::alternatives::create(d, "Claude cut"); })),
        ] },
        Part { name: "Kits, agent edits, Conform, quick copies, presets", about: "A kit's pad grid, an agent's edit card in the Chat, the Conform sheet, the quick-copy question before an export, a rack's preset line.", cells: vec![
            cell("Kit: the pad grid", DETAIL, &["click:27,25", "click:55,160", "move:1100,400"]).setup(kit_setup),
            cell("Agent edit card", SIDE, &["do:ShowComments", "move:700,820"]).setup(agent_setup),
            cell("Conform", (372.0, 48.0, 496.0, 282.0), &[]).live(conform_sheet),
            cell("Quick copies: wait for the originals?", (406.0, 48.0, 428.0, 136.0), &[]).live(quick_sheet),
            cell("Rack preset line", DETAIL, &["click:27,25", "click:55,387", "move:1100,400"]).setup(rack_setup),
        ] },
        Part { name: "Share, Shortcuts, plug-ins", about: "Share, Keyboard Shortcuts, the plug-in picker from an insert's +, and the Audio menu's Plug-ins tab.", cells: vec![
            cell("Share", WIN, &["do:Share", "move:700,820"]),
            cell("Keyboard Shortcuts", WIN, &["do:KeyboardShortcuts", "move:700,820"]),
            cell("Plug-in picker", WIN, &["click:305,219", "move:700,820"]),
            cell("Audio: Plug-ins", WIN, &[]).live(|sh, _| audio_tab(sh, crate::panels::audio::Tab::Plugins)),
        ] },
    ]
}

fn slug(s: &str) -> String {
    s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>().split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

/// Every part (or those whose name or slug is in `only`) shot into `dir` as `part-<page>-<state>.png`.
pub fn lab_parts(dir: &Path, only: Option<&str>) -> Result<Vec<PartPage>> {
    let want = |n: &str| only.is_none_or(|o| { let o = o.to_lowercase(); o == n.to_lowercase() || o == slug(n) });
    let all = parts().into_iter().map(|p| ("Timeline parts", p)).chain(panels().into_iter().map(|p| ("Panels, cards and sheets", p)));
    let picked: Vec<(&'static str, Part)> = all.filter(|(_, p)| want(p.name)).collect();
    if picked.is_empty() { return Ok(vec![]); }
    let w = Work::new("lab")?;
    std::fs::create_dir_all(dir)?;
    let mut pages = vec![];
    for (group, p) in picked {
        let mut cells = vec![];
        for c in p.cells {
            let t0 = Instant::now();
            let (img, said) = w.take(&c.shot)?;
            let (x, y, cw, ch) = c.cut;
            let (x, y) = ((x * 2.0) as u32, (y * 2.0) as u32);
            let (cw, ch) = (((cw * 2.0) as u32).min(img.width().saturating_sub(x)), ((ch * 2.0) as u32).min(img.height().saturating_sub(y)));
            let img = image::imageops::crop_imm(&img, x, y, cw, ch).to_image();
            let file = format!("part-{}-{}.png", slug(p.name), slug(c.label));
            save_png(&img, &dir.join(&file))?;
            eprintln!("{} {} ms", dir.join(&file).display(), t0.elapsed().as_millis());
            // The window's words, short ones only: what it selected, shows and plays.
            let words = said.into_iter().filter(|(_, v)| !v.is_empty() && v.len() <= 90).map(|(k, v)| format!("{k}: {v}")).take(14).collect();
            cells.push((c.label, file, words));
        }
        pages.push(PartPage { group, name: p.name, about: p.about, cells });
    }
    Ok(pages)
}

/// The Chat narrowed to the Bass, as its header's chat button does.
fn narrow_bass(sh: &mut Shooter, ids: &Ids) -> Result<()> {
    let bass = ids.track("Bass");
    sh.with_timeline(move |t, cx| t.chat_for(&bass, cx))?;
    sh.settle(100);
    Ok(())
}

/// The Drums with a kit Togeda made: an AUSampler holding eight pads (names from their keys, as GM drums).
fn kit_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        let t = ids.track("Drums");
        let fx = project::edit::NewFx { key: "kit1".into(), plugin: "AU:aumu:samp:appl".into(), name: "AUSampler".into(), vendor: "Apple".into(), format: "AU".into(), inst: true };
        d.ed.add_fx(&t, &fx, false);
        let zones: Vec<project::edit::kit::Zone> = [(36, 'a', 0.0), (38, 'b', -2.0), (42, 'c', -6.0), (46, 'd', -8.0), (39, 'e', -3.0), (45, 'f', 0.0), (49, '1', -4.0), (51, '2', -9.0)]
            .iter().map(|(key, h, g)| project::edit::kit::Zone { key: *key, hash: h.to_string().repeat(64), gain_db: *g }).collect();
        if let Ok(st) = project::edit::kit::state(&zones) { d.ed.set_kit(&t, "kit1", &st, true); }
    })
}

/// Claude's run on the Bass (−6 dB), an agent's edit still open in the Chat.
fn agent_setup(p: &mut Prep) -> Result<()> {
    p.edit("claude", |d, ids| {
        d.ed.doc.set_record_timestamp(true);
        d.ed.doc.set_next_commit_message("Claude: mix Bass --volume -6");
        d.ed.set_track(&ids.track("Bass"), project::edit::TrackFields { volume_db: Some(-6.0), ..Default::default() });
    })
}

/// The Conform sheet for a new cut: one shot moved, one longer, one new, one gone.
fn conform_sheet(sh: &mut Shooter, _: &Ids) -> Result<()> {
    use editor_core::picture_conform::{Change, Kind, Report};
    let ch = |kind, at, text: &str| Change { kind, at, text: text.into() };
    let report = Report {
        from_label: "v2".into(), to_label: "v3".into(), to_id: "v3".into(), fps: 24.0, at: 0.0, comparison: Default::default(),
        changes: vec![
            ch(Kind::Moved, 240, "Shot 4 moved 2 s 6 f later: 01:00:10:00 → 01:00:12:06"),
            ch(Kind::Shift, 600, "Shot 7 is 12 frames longer from 01:00:25:00"),
            ch(Kind::Added, 912, "New picture at 01:00:38:00, 3 s"),
            ch(Kind::Removed, 1300, "Gone: 01:00:54:04 to 01:00:56:00 of v2"),
        ],
    };
    sh.with_shell(move |s, window, cx| s.open_conform(report, window, cx))
}

/// Export with two files still playing from their quick copies.
fn quick_sheet(sh: &mut Shooter, _: &Ids) -> Result<()> {
    sh.with_shell(|s, window, cx| s.ask_quick("Export", "Export", "night-drive".into(), vec!["a".repeat(64), "b".repeat(64)], window, cx, Box::new(|_, _, _, _| {})))
}

// ---------- Plug-in card looks ----------

/// A slot's parameters as the plug-in would list them: (id, name, unit, text, steps, value).
fn give_params(d: &mut EditDoc, track: &str, key: &str, list: &[(String, String, String, String, i64, f64)]) {
    let info = serde_json::Value::Array(list.iter().map(|(id, n, u, t, st, _)| {
        let mut o = serde_json::json!({ "id": id, "name": n, "unit": u, "text": t });
        if *st > 0 { o["steps"] = serde_json::json!(st); }
        o
    }).collect());
    let plugin = d.song().tracks.iter().find(|t| t.id == track).and_then(|t| t.fx.iter().find(|s| s.key == key)).map(|s| s.plugin.clone()).unwrap_or_default();
    d.ed.set_fx_window_state(track, key, &plugin, None, &info, &Default::default());
    for (id, _, _, _, _, v) in list { d.ed.set_fx_param(track, key, id, *v, true); }
}
fn ps(v: &[(&str, &str, &str, &str, i64, f64)]) -> Vec<(String, String, String, String, i64, f64)> {
    v.iter().map(|(a, b, c, d, e, f)| (a.to_string(), b.to_string(), c.to_string(), d.to_string(), *e, *f)).collect()
}

/// The Drums' Pro-Q 4 with six bands and its output: Auto draws its curve and the loudest band's knobs.
pub(super) fn eq_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        let t = ids.track("Drums");
        let bands = [("60", "Hz", "+3.0"), ("240", "Hz", "-2.5"), ("1200", "Hz", "+5.5"), ("3.4", "kHz", "-1.0"), ("8.0", "kHz", "+2.0"), ("14", "kHz", "+1.5")];
        let mut list = vec![];
        for (i, (f, u, g)) in bands.iter().enumerate() {
            let n = i + 1;
            list.push((format!("b{n}f"), format!("Band {n} Frequency"), u.to_string(), f.to_string(), 0, 0.2 + i as f64 * 0.12));
            list.push((format!("b{n}g"), format!("Band {n} Gain"), "dB".into(), g.to_string(), 0, 0.5));
            list.push((format!("b{n}q"), format!("Band {n} Q"), String::new(), "0.71".into(), 0, 0.4));
            list.push((format!("b{n}s"), format!("Band {n} Shape"), String::new(), if n == 1 { "Low Shelf".into() } else { "Bell".into() }, 9, 0.25));
            list.push((format!("b{n}u"), format!("Band {n} Used"), String::new(), "On".into(), 2, 1.0));
        }
        list.push(("out".into(), "Output Gain".into(), "dB".into(), "0.0".into(), 0, 0.5));
        list.push(("scale".into(), "Gain Scale".into(), "%".into(), "100".into(), 0, 0.5));
        give_params(d, &t, "drumsx0", &list);
        d.ed.set_fx_look(&t, "drumsx0", Some(Some("eq")), None);
    })
}

fn comp_params() -> Vec<(String, String, String, String, i64, f64)> {
    ps(&[("input", "Input", "dB", "-24", 0, 0.62), ("output", "Output", "dB", "+4.0", 0, 0.5), ("attack", "Attack", "", "3", 0, 0.3),
        ("release", "Release", "", "7", 0, 0.7), ("ratio", "Ratio", "", "4:1", 4, 0.0), ("gr", "Gain Reduction", "dB", "-6.2", 0, 0.35)])
}
/// The Bass's CLA-76 on, with its six parameters.
pub(super) fn comp_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        let t = ids.track("Bass");
        d.ed.set_fx_bypass(&t, "bassx1", false);
        give_params(d, &t, "bassx1", &comp_params());
    })
}
/// The CLA-76 with Anna's own look for it (Mine): a large Input, the gain reduction meter, Output and Ratio.
pub(super) fn mine_setup(p: &mut Prep) -> Result<()> { comp_setup(p) }
/// Anna's look file for the CLA-76 (written once the window is open: the shot's home is fresh until then).
fn write_mine() -> Result<()> {
    let dir = editor_core::look::dir().ok_or_else(|| anyhow::anyhow!("no home"))?;
    let look = editor_core::look::parse("name = \"Big Input\"\nsize = [3, 3]\n[[slot]]\nat = [0, 0, 2, 2]\ncontrol = \"large-knob\"\nparam = \"input\"\n[[slot]]\nat = [2, 0, 1, 2]\ncontrol = \"meter\"\nparam = \"gr\"\nsquash = true\n[[slot]]\nat = [0, 2]\ncontrol = \"knob\"\nparam = \"output\"\n[[slot]]\nat = [1, 2.25, 2, 0.5]\ncontrol = \"menu\"\nparam = \"ratio\"\n").map_err(anyhow::Error::msg)?;
    editor_core::look::write_mine(&dir, &editor_core::look::key_of("guide.bassx1", "CLA-76"), &look)?;
    Ok(())
}
fn mine_look(sh: &mut Shooter, ids: &Ids) -> Result<()> {
    pick_bass(sh, ids)?;
    write_mine()?;
    devices_do(sh, |p, _, cx| { p.looks.forget_mine(); cx.notify() })
}

/// Selects a track for Track View, as a click on its header does.
/// The Detail View dragged 40 pt taller than it starts (a person's own height): the cards' chrome and a 3-unit body
/// with the "Plays without it" line these shots always have (no Togeda app here).
fn pick(sh: &mut Shooter, id: String) -> Result<()> {
    sh.with_shell(move |s, _, cx| {
        s.set_detail_h(editor_core::detail::HEIGHT + 40.0, false, cx);
        if let Some(d) = s.devices() { let doc = d.read(cx).doc.clone(); doc.update(cx, |d, cx| d.select_track(Some(id), cx)); }
    })?;
    sh.settle(100);
    Ok(())
}
pub(super) fn pick_drums(sh: &mut Shooter, ids: &Ids) -> Result<()> { pick(sh, ids.track("Drums")) }
fn pick_bass(sh: &mut Shooter, ids: &Ids) -> Result<()> { pick(sh, ids.track("Bass")) }
fn devices_do(sh: &mut Shooter, f: impl FnOnce(&mut crate::panels::devices::DevicePanel, &mut gpui::Window, &mut gpui::Context<crate::panels::devices::DevicePanel>) + 'static) -> Result<()> {
    sh.with_shell(move |s, w, cx| { if let Some(d) = s.devices() { d.update(cx, |p, cx| f(p, w, cx)); } })?;
    sh.settle(100);
    Ok(())
}
fn ask_prompt(sh: &mut Shooter, ids: &Ids) -> Result<()> {
    pick_bass(sh, ids)?;
    let t = ids.track("Bass");
    devices_do(sh, move |p, w, cx| {
        p.open_ask(&t, "bassx1", w, cx);
        if let Some(a) = p.looks.ask.as_ref() { a.field.update(cx, |f, cx| f.set_text("Big Input knob with the gain reduction meter beside it, Output and Ratio small under it", cx)); }
    })
}
pub(super) fn claude_look(sh: &mut Shooter, ids: &Ids) -> Result<()> {
    pick_bass(sh, ids)?;
    let t = ids.track("Bass");
    devices_do(sh, move |p, _, cx| {
        let l = editor_core::look::parse("size = [3, 3]\n[[slot]]\nat = [0, 0, 2, 2]\ncontrol = \"large-knob\"\nparam = \"input\"\n[[slot]]\nat = [2, 0, 1, 2]\ncontrol = \"meter\"\nparam = \"gr\"\nsquash = true\n[[slot]]\nat = [0, 2]\ncontrol = \"knob\"\nparam = \"output\"\n[[slot]]\nat = [1, 2.25, 2, 0.5]\ncontrol = \"menu\"\nparam = \"ratio\"\n").ok();
        p.looks.trying.insert((t.clone(), "bassx1".into()), crate::panels::devices::looks::Trying { look: l, source: editor_core::look::Source::Claude, label: "Claude's look".into() });
        cx.notify();
    })
}
pub(super) fn edit_look(sh: &mut Shooter, ids: &Ids) -> Result<()> {
    pick_bass(sh, ids)?;
    mine_look(sh, ids)?;
    let t = ids.track("Bass");
    devices_do(sh, move |p, _, cx| {
        p.open_edit(&t, "bassx1", cx);
        if let Some(e) = p.looks.edit.as_mut() { e.picked = Some(0); }
        cx.notify();
    })
}
pub(super) fn look_list(sh: &mut Shooter, ids: &Ids) -> Result<()> {
    pick_bass(sh, ids)?;
    mine_look(sh, ids)?;
    let t = ids.track("Bass");
    devices_do(sh, move |p, _, cx| {
        let dir = editor_core::look::dir();
        if let Some(d) = dir {
            for n in ["XY Pad", "Filter Only"] {
                let mut l = editor_core::look::Look { name: Some(n.into()), w: 2.0, ..Default::default() };
                l.slots.push(editor_core::look::Slot::new(editor_core::look::Kind::Knob, [0.0, 0.0, 1.0, 1.0], Some("input")));
                let _ = editor_core::look::save_named(&d, &editor_core::look::key_of("guide.bassx1", "CLA-76"), &l);
            }
        }
        p.looks.pop = Some((crate::panels::devices::looks::Pop::Line(t.clone(), "bassx1".into()), (640.0, 520.0)));
        cx.notify();
    })
}
/// A synth with 1,204 parameters in front of the Bass's chain.
pub(super) fn synth_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        let t = ids.track("Bass");
        let fx = project::edit::NewFx { key: "synth".into(), plugin: "guide.synth".into(), name: "Synth".into(), vendor: "Togeda".into(), format: "VST3".into(), inst: false };
        d.ed.add_fx(&t, &fx, false);
        d.ed.place_fx(&t, "synth", 0, true);
        let groups = ["Osc A", "Osc B", "Filter A", "Filter B", "Env 1", "Env 2", "LFO 1", "LFO 2", "Mod", "FX"];
        let words = ["Cutoff", "Resonance", "Drive", "Level", "Pan", "Tune", "Attack", "Decay", "Sustain", "Release", "Rate", "Depth"];
        let mut list = vec![];
        for i in 0..1204usize {
            let g = groups[(i / 12) % groups.len()];
            let w = words[i % words.len()];
            let n = i / (12 * groups.len());
            let name = if n == 0 { format!("{g} {w}") } else { format!("{g} {w} {}", n + 1) };
            list.push((format!("p{i}"), name, String::new(), format!("{}", (i * 7) % 100), if w == "Pan" { 3 } else { 0 }, ((i * 37) % 100) as f64 / 100.0));
        }
        give_params(d, &t, "synth", &list);
        d.ed.set_fx_look(&t, "synth", None, Some(Some(&["p0".to_string(), "p12".to_string(), "p3".to_string(), "p130".to_string()])));
    })
}
pub(super) fn synth_search(sh: &mut Shooter, ids: &Ids) -> Result<()> {
    pick_bass(sh, ids)?;
    let t = ids.track("Bass");
    devices_do(sh, move |p, w, cx| {
        p.open_search(&t, "synth", w, cx);
        if let Some(q) = p.looks.search.as_mut() { q.query = "cutoff".into(); let f = q.field.clone(); f.update(cx, |f, cx| f.set_text("cutoff", cx)); }
        cx.notify();
    })
}
