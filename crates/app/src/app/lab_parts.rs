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
        Part { name: "Browser panel", about: "The left panel: Project Audio, Projects, Tracks, Plug-ins, a search.", cells: vec![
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
        Part { name: "Plug-in card looks", about: "Plug-in card system (Leo 2026-12-03, CF with CD and CE, AA, AD, AE): the body on its unit grid from the card's look, the Look menu from the foot, search, Ask Agent for a Look and Edit Look.", cells: vec![
            cell("An EQ in Auto", LOOKS, &["move:1100,400"]).setup(eq_setup).after(pick_drums),
            cell("A card with a Mine look", LOOKS, &["move:1100,400"]).setup(mine_setup).after(mine_look),
            cell("Ask Agent for a Look: the prompt", LOOKS, &["move:1100,400"]).setup(comp_setup).after(ask_prompt),
            cell("Claude's look: Back or Keep", LOOKS, &["move:1100,400"]).setup(comp_setup).after(claude_look),
            cell("Edit Look", LOOKS, &["move:1100,400"]).setup(mine_setup).after(edit_look),
            cell("The Look menu from the foot", LOOKS, &["move:1100,400"]).setup(mine_setup).after(look_list),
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
        Part { name: "Sheets", about: "Export, Set Start Timecode, Send Feedback as they open over the window.", cells: vec![
            cell("Export", WIN, &["click:700,180", "do:Export", "move:700,820"]),
            cell("Set Start Timecode", (490.0, 66.0, 450.0, 274.0), &["do:SetStartTimecode"]),
            cell("Send Feedback", (480.0, 72.0, 480.0, 444.0), &["do:SendFeedback"]),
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
    let all = parts().into_iter().map(|p| ("Timeline parts", p)).chain(panels().into_iter().map(|p| ("Panels, cards and sheets", p)))
        .chain(card_parts().into_iter().map(|p| ("Plug-in card", p)))
        .chain(agent_parts().into_iter().map(|p| ("Agent chat", p)));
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
        p.looks.pop = Some((crate::panels::devices::looks::Pop::Look(t.clone(), "bassx1".into()), (567.0, 518.0)));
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

// ---------- Plug-in card: every element and state (Leo 2026-12-04, "open a lab with design system for plugin card") ----------

/// The Detail View 40 pt taller (`pick`), from its top to the info bar, the whole width.
const CARDS: (f32, f32, f32, f32) = (0.0, 486.0, 1440.0, 344.0);
/// The whole window under the toolbar, for a card's menu that is taller than the Detail View.
const MENU_CUT: (f32, f32, f32, f32) = (0.0, 52.0, 1440.0, 808.0);

/// Every card a page on the plug-in card shows, each as Track View draws it. The app's answers (running, loading,
/// stopped…) come from `DevicePanel::shown`, as the pictures have no Togeda app.
fn card_parts() -> Vec<Part> {
    let c = |label: &'static str| cell(label, CARDS, &["move:1100,400"]);
    vec![
        Part { name: "Card anatomy", about: "One card, every part: title bar, sound line, status line, body, meters, foot.", cells: vec![
            c("Running compressor").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            c("Running EQ with its picture").setup(es).after(|sh, ids| { pick_drums(sh, ids)?; run(sh, ids, "Drums", |_| {}) }),
        ] },
        // Leo 2026-12-04, "plugin looks now all detailed cards i want it to be more graphic on default": the same
        // chain of six (as his: EQ, compressor, delay, reverb, saturation, a big synth) today and in three defaults.
        Part { name: "Graphic cards", about: "The chain's views on one chain like Leo's: Graphic, the default (each plug-in's picture over its top five controls), Detailed, Compact.", cells: vec![
            c("Graphic (default)").setup(graphic_setup).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            c("Detailed").setup(graphic_setup).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {})?; view(sh, editor_core::look::View::Detailed) }),
            c("Compact").setup(graphic_setup).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {})?; view(sh, editor_core::look::View::Compact) }),
        ] },
        Part { name: "Card kinds", about: "Third-party VST3 and AU, a big synth, Togeda's own built-ins, a kit, devices people make.", cells: vec![
            c("Third-party, default knobs").setup(knobs_setup).after(|sh, ids| { pick(sh, ids.track("Keys"))?; run(sh, ids, "Keys", |_| {}) }),
            c("Big synth: pages").setup(ss).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            c("Values a lane plays, in the track's color").setup(auto_cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            c("Claude's corner and where a value was").setup(claude_cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            c("View: Compact").setup(tabs_ss).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {})?; devices_do(sh, |p, _, cx| p.view_for_picture(editor_core::look::View::Compact, cx)) }),
            c("View: Mix").setup(auto_cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {})?; devices_do(sh, |p, _, cx| p.view_for_picture(editor_core::look::View::Mix, cx)) }),
            c("View: Review").setup(claude_cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {})?; devices_do(sh, |p, _, cx| p.view_for_picture(editor_core::look::View::Review, cx)) }),
            c("View: Review on a track Claude left alone").setup(claude_cs).after(|sh, ids| { pick_drums(sh, ids)?; run(sh, ids, "Drums", |_| {})?; devices_do(sh, |p, _, cx| p.view_for_picture(editor_core::look::View::Review, cx)) }),
            // Pick 8: Env Release (turned 9 times), LFO Rate (5) and Filter Drive (2) lead a Top page; the plug-in's pages follow.
            c("Ranked: the ones you use first").setup(tabs_ss).after(|sh, ids| { pick_bass(sh, ids)?; devices_do(sh, |p, _, cx| p.use_for_picture("guide.synth4", "Synth", &[("p52", 9), ("p75", 5), ("p24", 2)], cx))?; run(sh, ids, "Bass", |_| {}) }),
            c("Ranked, Compact: the first five").setup(tabs_ss).after(|sh, ids| { pick_bass(sh, ids)?; devices_do(sh, |p, _, cx| { p.use_for_picture("guide.synth4", "Synth", &[("p52", 9), ("p75", 5), ("p24", 2)], cx); p.view_for_picture(editor_core::look::View::Compact, cx) })?; run(sh, ids, "Bass", |_| {}) }),
            c("Synth: page tabs").setup(tabs_ss).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            c("Big synth: search").setup(ss).after(|sh, ids| { run_first(sh, ids, "Bass")?; synth_search(sh, ids) }),
            c("Built-in: Hardware Insert").setup(gear_setup).after(|sh, ids| pick(sh, ids.track("Keys"))),
            c("Built-in: kit pad grid").setup(ks).after(|sh, ids| { pick_drums(sh, ids)?; run(sh, ids, "Drums", |_| {}) }),
            // Pick 13: an instrument says MIDI in its head (the dot lit while notes sound), one output bar, held notes on its keyboard strip.
            c("Instrument: notes in, sound out").setup(inst_setup).after(|sh, ids| { pick(sh, ids.track("Rhodes"))?; devices_do(sh, |p, _, cx| p.held_for_picture(&[48, 60, 64, 67, 71], cx))?; run(sh, ids, "Rhodes", |_| {}) }),
            // Pick 14: a big synth's tabs are its own groups, Macros first, five then More; each tab brings its display.
            c("Big synth: tabs from its groups, Macros first").setup(big_synth_setup).after(|sh, ids| { pick(sh, ids.track("Rhodes"))?; devices_do(sh, |p, _, cx| p.held_for_picture(&[48, 60, 64, 67], cx))?; run(sh, ids, "Rhodes", |_| {}) }),
            c("Big synth: the Filter tab and its curve").setup(big_synth_setup).after(|sh, ids| { pick(sh, ids.track("Rhodes"))?; devices_do(sh, |p, _, cx| p.page_for_picture("omni", 2, cx))?; run(sh, ids, "Rhodes", |_| {}) }),
            c("Big synth: the Amp tab and its envelope").setup(big_synth_setup).after(|sh, ids| { pick(sh, ids.track("Rhodes"))?; devices_do(sh, |p, _, cx| p.page_for_picture("omni", 3, cx))?; run(sh, ids, "Rhodes", |_| {}) }),
            // Pick 15: a device made with Claude that plays notes: its wave, its few knobs, voices and glide, the keyboard.
            c("Small instrument: your device").setup(midi_setup).after(|sh, ids| { pick(sh, ids.track("Rhodes"))?; device_here(sh, "Little Keys", LITTLE_KEYS, "Instrument")?; devices_do(sh, |p, _, cx| p.held_for_picture(&[55, 62, 67], cx))?; run(sh, ids, "Rhodes", |_| {}) }),
            // Pick 16: a MIDI device's display is its notes: a step sequencer's grid with lane tabs, an arpeggiator's order and
            // held notes; their edge lights a dot per note instead of audio meters.
            c("MIDI device: step sequencer").setup(midi_setup).after(|sh, ids| { pick(sh, ids.track("Rhodes"))?; device_here(sh, "Step Lines", STEP_LINES, "MIDI")?; devices_do(sh, |p, _, cx| { p.held_for_picture(&[51], cx); p.seq_for_picture("", 5, 0, cx) })?; run(sh, ids, "Rhodes", |_| {}) }),
            c("MIDI device: step sequencer, Velocity").setup(midi_setup).after(|sh, ids| { pick(sh, ids.track("Rhodes"))?; device_here(sh, "Step Lines", STEP_LINES, "MIDI")?; devices_do(sh, |p, _, cx| p.seq_for_picture("*", 5, 1, cx))?; run(sh, ids, "Rhodes", |_| {}) }),
            c("MIDI device: arpeggiator").setup(midi_setup).after(|sh, ids| { pick(sh, ids.track("Rhodes"))?; device_here(sh, "Rise", RISE, "MIDI")?; devices_do(sh, |p, _, cx| p.held_for_picture(&[48, 52, 55, 59], cx))?; run(sh, ids, "Rhodes", |_| {}) }),
            // Pick 17: MIDI devices, then the instrument, then effects, "notes → sound" where notes become sound.
            c("Where notes become sound").setup(midi_fx_setup).after(|sh, ids| { pick(sh, ids.track("Rhodes"))?; device_here(sh, "Little Keys", LITTLE_KEYS, "Instrument")?; device_here(sh, "Rise", RISE, "MIDI")?; devices_do(sh, |p, _, cx| p.held_for_picture(&[48, 52, 55], cx))?; run(sh, ids, "Rhodes", |_| {}) }),
            // Pick 18: a modulator draws its motion and names its target; the knob it moves is inked in the track's color.
            c("Modulator: what it moves").setup(midi_setup).after(|sh, ids| { pick(sh, ids.track("Rhodes"))?; device_here(sh, "Little Keys", LITTLE_KEYS, "Instrument")?; device_here(sh, "Sway", SWAY, "Effect")?; devices_do(sh, |p, _, cx| p.map_for_picture("Sway", "sway", "Little Keys", "cutoff", 0.4, cx))?; run(sh, ids, "Rhodes", |_| {}) }),
            c("Modulator: a sidechain ducker").setup(cs).after(|sh, ids| { device_on_bass(sh, ids, "Ducking Delay", DUCKER)?; run(sh, ids, "Bass", |_| {}) }),
            // Pick 19: a kit's pages are tabs, the hit pad is in the track's color, a muted pad's name grey, Listen on the picked pad.
            c("Kit: pages as tabs, a hit pad, Listen").setup(ks).after(|sh, ids| { pick_drums(sh, ids)?; devices_do(sh, |p, _, cx| { p.held_for_picture(&[38], cx); p.mute_pad_for_picture(42, cx) })?; run(sh, ids, "Drums", |_| {}) }),
            // Pick 9: seven plug-ins don't fit the window when the chain opens, so the far cards narrow (top five, one column).
            c("Fit on open: a long chain").setup(long_cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            // Pick 3b: four knobs and nothing else are Live's big knobs; Claude's ask moved two (corner, was ticks).
            c("Big knobs: Claude's corner and where a value was").setup(claude_eq).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            c("Togeda device: version line").setup(cs).after(|sh, ids| { device_on_bass(sh, ids, "Tape Wobble", WOBBLE)?; run(sh, ids, "Bass", |_| {}) }),
            c("Togeda device: sidechain and Map").setup(cs).after(|sh, ids| { device_on_bass(sh, ids, "Ducking Delay", DUCKER)?; run(sh, ids, "Bass", |_| {}) }),
        ] },
        Part { name: "Chat cards", about: "New Device… puts a blank chat card at the end of the chain; Change with Claude opens the same chat beside a device.", cells: vec![
            c("New Device: words typed").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {})?; device_new(sh, ids) }),
            c("New Device: Claude working").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {})?; device_new(sh, ids)?; devices_do(sh, |p, _, cx| p.blank_working_for_picture(cx)) }),
            c("Change with Claude").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; device_change(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
        ] },
        Part { name: "Card states", about: "Selected, off, folded, in a rack, and every line the app says about a plug-in.", cells: vec![
            c("Selected").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {})?; devices_do(sh, |p, _, cx| p.select_for_picture(vec!["bassx1".into()], cx)) }),
            c("Off (bypassed)").setup(bs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            c("Folded").setup(fs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            c("Rack open").setup(rs).after(|sh, ids| { pick(sh, ids.track("Vocals"))?; run(sh, ids, "Vocals", |_| {}) }),
            c("Rack, one plug-in folded").setup(rfs).after(|sh, ids| { pick(sh, ids.track("Vocals"))?; run(sh, ids, "Vocals", |_| {}) }),
            c("Loading").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |s| s.status = "loading".into()) }),
            c("Loading parameters").after(|sh, ids| { pick(sh, ids.track("Keys"))?; run(sh, ids, "Keys", |_| {}) }),
            c("Stopped working, Reload").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |s| s.status = "stopped".into()) }),
            c("Didn't load").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |s| { s.status = "failed".into(); s.error = Some("the plug-in's process ended".into()) }) }),
            c("Not installed").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |s| s.status = "missing".into()) }),
            c("Too many on the track").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |s| s.status = "limit".into()) }),
            c("Asleep (tab behind)").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {})?; asleep(sh, ids, "Bass") }),
            c("Safe mode").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {})?; devices_do(sh, |p, _, cx| { if let Some(s) = p.shown.as_mut() { s.safe = true; } cx.notify() }) }),
            c("Audio engine didn't start").setup(cs).after(pick_bass),
            // Opened at CLA-76's ··· and cut down the whole window under the toolbar, so every item shows (the menu is
            // taller than the Detail View; it keeps inside the window).
            cell("The ··· menu", MENU_CUT, &["move:1100,400"]).setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {})?; devices_do(sh, |p, _, cx| p.menu_for_picture("bassx1", (560.0, 556.0), cx)) }),
        ] },
        Part { name: "Card looks", about: "The body on its unit grid: Auto, Mine, Claude's look to keep or not, Edit Look, the Look menu, Ask Agent for a Look.", cells: vec![
            c("Mine").setup(ms).after(|sh, ids| { mine_look(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            c("Claude's look: Back or Keep").setup(cs).after(|sh, ids| { claude_look(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            c("Edit Look").setup(ms).after(|sh, ids| { edit_look(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            c("Look menu").setup(ms).after(|sh, ids| { look_list(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            c("Ask Agent for a Look").setup(cs).after(|sh, ids| { ask_prompt(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
        ] },
    ]
}

/// Every plug-in on `track` running as the app would say (latency, CPU, levels), `f` changing the last one's status.
fn run(sh: &mut Shooter, ids: &Ids, track: &str, f: fn(&mut applink::msg::SlotStatus)) -> Result<()> {
    let id = if track == "Main" { ids.main.clone().unwrap_or_default() } else { ids.track(track) };
    let song = sh.with_devices(|d, cx| d.doc.read(cx).edit.song())?;
    let Some(t) = song.tracks.iter().chain(song.returns.iter()).find(|t| t.id == id).cloned() else { return Ok(()) };
    let mut shown = crate::panels::devices::Shown::default();
    let n = t.fx.len();
    for (i, s) in t.fx.iter().enumerate() {
        let mut st = applink::msg::SlotStatus { key: s.key.clone(), plugin: s.plugin.clone(), name: None, status: "ok".into(), error: None, warning: None,
            latency: Some(if i % 2 == 0 { 0.0 } else { 64.0 }), editor: None };
        if i + 1 == n || s.key == "bassx1" { f(&mut st); }
        let k = (t.id.clone(), s.key.clone());
        shown.status.insert(k.clone(), st);
        shown.load.insert(k.clone(), 0.008 + i as f64 * 0.006);
        shown.levels.insert(k, (-14.0 + i as f32, -11.0 + i as f32));
    }
    devices_do(sh, move |p, _, cx| { p.shown = Some(shown); cx.notify() })
}
/// The synth (first on the Bass) running before search opens on it.
fn run_first(sh: &mut Shooter, ids: &Ids, track: &str) -> Result<()> { pick_bass(sh, ids)?; run(sh, ids, track, |_| {}) }
fn asleep(sh: &mut Shooter, ids: &Ids, track: &str) -> Result<()> {
    let t = ids.track(track);
    devices_do(sh, move |p, _, cx| {
        if let Some(s) = p.shown.as_mut() { for k in s.status.keys().cloned().collect::<Vec<_>>() { if k.0 == t { s.asleep.insert(k); } } }
        cx.notify()
    })
}

/// The Keys' ValhallaRoom with its eight first parameters (no look: the default knobs).
fn knobs_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        let t = ids.track("Keys");
        give_params(d, &t, "keysx0", &ps(&[("mix", "Mix", "%", "28", 0, 0.28), ("predelay", "Predelay", "ms", "12", 0, 0.1), ("decay", "Decay", "s", "2.4", 0, 0.45),
            ("hicut", "High Cut", "kHz", "8.0", 0, 0.7), ("depth", "Depth", "%", "50", 0, 0.5), ("type", "Reverb Mode", "", "Large Room", 12, 0.3),
            ("early", "Early Size", "ms", "40", 0, 0.35), ("late", "Late Size", "ms", "120", 0, 0.6), ("diffusion", "Diffusion", "%", "80", 0, 0.8)]));
    })
}
/// The Bass's CLA-76 with its parameters, left bypassed as Night Drive has it.
fn bypass_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| { let t = ids.track("Bass"); give_params(d, &t, "bassx1", &comp_params()); d.ed.set_fx_bypass(&t, "bassx1", true); })
}
/// The Bass's CLA-76 on and folded to its strip.
fn fold_setup(p: &mut Prep) -> Result<()> {
    comp_setup(p)?;
    p.edit("anna", |d, ids| { d.ed.set_fx_folded(&ids.track("Bass"), "bassx0", true); })
}
/// A Hardware Insert after the Keys' reverb.
fn gear_setup(p: &mut Prep) -> Result<()> {
    knobs_setup(p)?;
    p.edit("anna", |d, ids| {
        let fx = project::edit::NewFx { key: "gear".into(), plugin: "Hardware:Insert".into(), name: "Hardware Insert".into(), vendor: "Togeda".into(), format: "Togeda".into(), inst: false };
        d.ed.add_fx(&ids.track("Keys"), &fx, true);
    })
}

/// Pick 15: a small instrument made with Claude, a square wave, four knobs and glide.
const LITTLE_KEYS: &str = concat!(
    "name = \"Little Keys\"\nversion = 1\nby = \"Claude\"\nkind = \"instrument\"\nvoices = 6\nabout = \"A square-wave keys sound.\"\n",
    "[params]\ncutoff = { range = [100, 12000], default = 2400, unit = \"Hz\", curve = \"log\" }\nres = { range = [0, 1], default = 0.3 }\n",
    "attack = { range = [1, 2000], default = 8, unit = \"ms\", curve = \"log\" }\nrelease = { range = [5, 4000], default = 400, unit = \"ms\", curve = \"log\" }\n",
    "glide = { range = [0, 500], default = 40, unit = \"ms\" }\n",
    "[blocks]\nosc = { kind = \"osc\", shape = \"square\", freq = \"freq\" }\namp = { kind = \"env\", gate = \"gate\", attack = \"attack\", release = \"release\" }\n",
    "flt = { kind = \"filter\", input = \"osc\", cutoff = \"cutoff\", q = \"0.7 + res * 6 + glide * 0\" }\nout = { kind = \"gain\", input = \"flt * amp * 0.3\" }\n");
/// Pick 16: a step sequencer made with Claude (a [seq] over tables) and an arpeggiator.
const STEP_LINES: &str = concat!(
    "name = \"Step Lines\"\nversion = 1\nby = \"Claude\"\nkind = \"midi\"\nabout = \"Sixteen steps of a minor line.\"\n",
    "[params]\nroot = { range = [24, 72], default = 48, step = 1 }\nswing = { range = [0, 1], default = 0.2 }\n",
    "[tables]\nnotes = [0, 3, 7, 10, 12, 10, 7, 3, 0, 5, 7, 12, 15, 12, 7, 5]\nvel = [1, 0.5, 0.7, 0.5, 0.9, 0.5, 0.7, 0.4, 1, 0.5, 0.7, 0.5, 0.9, 0.6, 0.8, 0.5]\n",
    "[seq]\nrate = 0.25\nsteps = 16\npitch = \"root + notes[step]\"\nvelocity = \"vel[step] * (1 - swing * 0)\"\nwhen = \"step % 8 != 7 || rand < 0.5\"\nlength = \"step % 4 == 0 ? 2 : 0\"\n");
const RISE: &str = concat!(
    "name = \"Rise\"\nversion = 1\nby = \"Claude\"\nkind = \"midi\"\nabout = \"Plays held chords up and down.\"\n",
    "[arp]\norder = \"updown\"\nrate = 0.25\noctaves = 2\n");
/// Pick 18: a modulator made with Claude, a slow triangle LFO out as `wobble`.
const SWAY: &str = concat!(
    "name = \"Sway\"\nversion = 1\nby = \"Claude\"\nkind = \"modulator\"\nabout = \"A slow triangle that sways a knob.\"\n",
    "[params]\nrate = { range = [0.1, 10], default = 0.5, unit = \"Hz\", curve = \"log\" }\n",
    "[blocks]\nl = { kind = \"lfo\", shape = \"tri\", rate = \"rate\" }\n[mods]\nsway = \"l\"\n");
const WOBBLE: &str = concat!(
    "name = \"Tape Wobble\"\nversion = 2\nby = \"Claude\"\nabout = \"A tape-style pitch wobble.\"\n",
    "[params]\ndepth = { range = [0, 1], default = 0.4 }\nspeed = { range = [0.1, 8], unit = \"Hz\", default = 1.2 }\n",
    "[blocks]\nout = { kind = \"mix\", dry = \"0\", wet = \"dly\" }\nlfo = { kind = \"lfo\", shape = \"sine\", rate = 0.8 }\n",
    "dly = { kind = \"delay\", max_ms = 60, time = \"20 + depth * 8 * lfo\", feedback = \"0\" }\n");
const DUCKER: &str = concat!(
    "name = \"Ducking Delay\"\nversion = 3\nby = \"Claude\"\nabout = \"A delay that ducks under the track it hears.\"\n[params]\n",
    "time   = { range = [10, 1000], unit = \"ms\", default = 375, curve = \"log\" }\nwobble = { range = [0, 1], default = 0.2 }\n",
    "duck   = { range = [0, 24], unit = \"dB\", default = 9 }\nmode   = { choices = [\"Clean\", \"Tape\"], default = \"Clean\" }\n[blocks]\n",
    "out = { kind = \"mix\", dry = \"in\", wet = \"sat * db(-duck * env)\" }\nlfo = { kind = \"lfo\", shape = \"sine\", rate = 0.3 }\n",
    "dly = { kind = \"delay\", max_ms = 2000, time = \"time * (1 + wobble * 0.02 * lfo)\", feedback = \"0.35 + 0.1 * out\" }\n",
    "sat = { kind = \"saturate\", input = \"dly\", drive = \"mode == 1 ? 6 : 0\" }\nenv = { kind = \"follower\", input = \"sidechain\", attack = 5, release = 120 }\n",
    "[mods]\nlevel = \"env\"\n");

/// A device kept in My Devices put on the Bass, as a drag from the browser does.
fn device_on_bass(sh: &mut Shooter, ids: &Ids, name: &'static str, src: &'static str) -> Result<()> {
    pick_bass(sh, ids)?;
    device_here(sh, name, src, "Effect")
}

/// A device kept in My Devices put on the picked track (an instrument on a MIDI track, picks 15 to 18).
fn device_here(sh: &mut Shooter, name: &'static str, src: &'static str, category: &str) -> Result<()> {
    let dir = editor_core::devices::dir().ok_or_else(|| anyhow::anyhow!("no home"))?;
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join(format!("{name}.togeda-device")), src)?;
    let desc = applink::msg::PluginDesc {
        id: format!("{}{name}", editor_core::devices::MINE), format: "Togeda".into(), name: name.into(), vendor: "Claude".into(),
        version: "2".into(), category: category.into(), tags: Some("Device".into()),
    };
    sh.with_devices(|d, cx| d.add(&desc, cx).map_err(anyhow::Error::msg))??;
    sh.settle(100);
    Ok(())
}

/// Parameters for Night Drive's other plug-ins, so the cards beside the one a picture is about aren't "Loading parameters…".
fn fill(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        let eq = ps(&[("freq", "Frequency", "Hz", "240", 0, 0.4), ("gain", "Gain", "dB", "-2.5", 0, 0.45), ("q", "Q", "", "0.71", 0, 0.4), ("out", "Output", "dB", "0.0", 0, 0.5)]);
        let la = ps(&[("peak", "Peak Reduction", "", "42", 0, 0.42), ("gain", "Gain", "dB", "+3.0", 0, 0.55), ("mode", "Mode", "", "Compress", 2, 0.0)]);
        let echo = ps(&[("time", "Echo Time", "ms", "375", 0, 0.4), ("fb", "Feedback", "%", "32", 0, 0.32), ("mix", "Mix", "%", "18", 0, 0.18), ("sat", "Saturation", "", "3", 0, 0.3)]);
        let room = ps(&[("mix", "Mix", "%", "22", 0, 0.22), ("decay", "Decay", "s", "1.8", 0, 0.35), ("predelay", "Predelay", "ms", "10", 0, 0.1), ("hicut", "High Cut", "kHz", "9.0", 0, 0.7)]);
        let deca = ps(&[("drive", "Drive", "", "4.2", 0, 0.42), ("tone", "Tone", "", "0.0", 0, 0.5), ("mix", "Mix", "%", "60", 0, 0.6), ("out", "Output", "dB", "-3.0", 0, 0.45)]);
        for (t, k, l) in [("Bass", "bassx0", &eq), ("Drums", "drumsx1", &deca), ("Vocals", "vocalsx0", &eq), ("Vocals", "vocalsx1", &la), ("Vocals", "vocalsx2", &echo), ("Vocals", "vocalsx3", &room)] {
            give_params(d, &ids.track(t), k, l);
        }
    })
}
fn cs(p: &mut Prep) -> Result<()> { comp_setup(p)?; fill(p) }
/// The CLA-76 with a lane on its Input and its Release: their values in the Bass's color.
fn auto_cs(p: &mut Prep) -> Result<()> {
    comp_setup(p)?;
    p.edit("anna", |d, ids| {
        let t = ids.track("Bass");
        for (param, v) in [("input", 0.62), ("release", 0.7)] {
            let put = [project::edit::auto::AutoPut { id: None, tick: 0.0, v, sub: None }, project::edit::auto::AutoPut { id: None, tick: 3840.0, v: v - 0.2, sub: None }];
            d.ed.edit_auto(&t, &format!("fx:bassx1:{param}"), &[], &put);
        }
    })?;
    fill(p)
}
/// Claude's ask turned the compressor's Input and Release up: white corners, and dashed lines where they were.
fn claude_cs(p: &mut Prep) -> Result<()> {
    comp_setup(p)?;
    p.edit("anna", |d, ids| {
        let t = ids.track("Bass");
        d.ed.set_fx_param(&t, "bassx1", "input", 0.35, true);
        d.ed.set_fx_param(&t, "bassx1", "release", 0.3, true);
    })?;
    p.edit("claude", |d, ids| {
        let t = ids.track("Bass");
        d.ed.doc.set_record_timestamp(true);
        d.ed.doc.set_next_commit_message("Claude: fx Bass CLA-76 --input 0.7 --release 0.6");
        d.ed.set_fx_param(&t, "bassx1", "input", 0.7, false);
        d.ed.set_fx_param(&t, "bassx1", "release", 0.6, true);
    })?;
    fill(p)
}
/// Claude's ask turned the Bass's Pro-Q 4 Frequency and Gain: its big knobs get the white corner and the was ticks.
fn claude_eq(p: &mut Prep) -> Result<()> {
    cs(p)?;
    p.edit("claude", |d, ids| {
        let t = ids.track("Bass");
        d.ed.doc.set_record_timestamp(true);
        d.ed.doc.set_next_commit_message("Claude: fx Bass Pro-Q 4 --freq 0.62 --gain 0.3");
        d.ed.set_fx_param(&t, "bassx0", "freq", 0.62, false);
        d.ed.set_fx_param(&t, "bassx0", "gain", 0.3, true);
    })
}
fn ms(p: &mut Prep) -> Result<()> { mine_setup(p)?; fill(p) }
fn rs(p: &mut Prep) -> Result<()> { fill(p)?; rack_setup(p) }
fn rfs(p: &mut Prep) -> Result<()> { fill(p)?; rack_fold_setup(p) }
fn bs(p: &mut Prep) -> Result<()> { bypass_setup(p)?; fill(p) }
fn fs(p: &mut Prep) -> Result<()> { fold_setup(p)?; fill(p) }
fn es(p: &mut Prep) -> Result<()> { eq_setup(p)?; fill(p) }
fn ss(p: &mut Prep) -> Result<()> { synth_setup(p)?; fill(p) }
/// A synth of four sections, 22 parameters each: more than three columns, so pages, whose names fit as tabs.
fn tabs_ss(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        let t = ids.track("Bass");
        let fx = project::edit::NewFx { key: "synth".into(), plugin: "guide.synth4".into(), name: "Synth".into(), vendor: "Togeda".into(), format: "VST3".into(), inst: false };
        d.ed.add_fx(&t, &fx, false);
        d.ed.place_fx(&t, "synth", 0, true);
        let words = ["Cutoff", "Resonance", "Drive", "Level", "Tune", "Attack", "Decay", "Sustain", "Release", "Rate", "Depth"];
        let mut list = vec![];
        for (gi, g) in ["Osc", "Filter", "Env", "LFO"].iter().enumerate() {
            for k in 0..22usize {
                let i = gi * 22 + k;
                let w = words[k % words.len()];
                let name = if k < words.len() { format!("{g} {w}") } else { format!("{g} {w} 2") };
                list.push((format!("p{i}"), name, String::new(), format!("{}", (i * 7) % 100), 0, ((i * 37) % 100) as f64 / 100.0));
            }
        }
        give_params(d, &t, "synth", &list);
    })?;
    fill(p)
}
/// Pick 9: the Bass with seven plug-ins, a big synth last: too long for the window, so cards narrow from the far end.
fn long_cs(p: &mut Prep) -> Result<()> {
    cs(p)?;
    p.edit("anna", |d, ids| {
        let t = ids.track("Bass");
        let echo = ps(&[("time", "Echo Time", "ms", "375", 0, 0.4), ("fb", "Feedback", "%", "32", 0, 0.32), ("mix", "Mix", "%", "18", 0, 0.18), ("sat", "Saturation", "", "3", 0, 0.3), ("hp", "Low Cut", "Hz", "120", 0, 0.2), ("lp", "High Cut", "kHz", "8", 0, 0.7), ("sync", "Sync", "", "On", 2, 1.0)]);
        let room = ps(&[("mix", "Mix", "%", "22", 0, 0.22), ("decay", "Decay", "s", "1.8", 0, 0.35), ("predelay", "Predelay", "ms", "10", 0, 0.1), ("hicut", "High Cut", "kHz", "9.0", 0, 0.7), ("size", "Size", "%", "60", 0, 0.6), ("mode", "Mode", "", "Hall", 2, 0.0)]);
        for (key, name, vendor, list) in [("bassx2", "EchoBoy", "Soundtoys", &echo), ("bassx3", "ValhallaRoom", "Valhalla DSP", &room), ("bassx4", "EchoBoy Jr", "Soundtoys", &echo)] {
            let fx = project::edit::NewFx { key: key.into(), plugin: format!("guide.{key}"), name: name.into(), vendor: vendor.into(), format: "VST3".into(), inst: false };
            d.ed.add_fx(&t, &fx, true);
            give_params(d, &t, key, list);
        }
    })?;
    tabs_ss_last(p)
}
/// The four-section synth at the end of the Bass's chain.
fn tabs_ss_last(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        let t = ids.track("Bass");
        let fx = project::edit::NewFx { key: "synth".into(), plugin: "guide.synth4".into(), name: "Synth".into(), vendor: "Togeda".into(), format: "VST3".into(), inst: false };
        d.ed.add_fx(&t, &fx, true);
        let words = ["Cutoff", "Resonance", "Drive", "Level", "Tune", "Attack", "Decay", "Sustain", "Release", "Rate", "Depth"];
        let mut list = vec![];
        for (gi, g) in ["Osc", "Filter", "Env", "LFO"].iter().enumerate() {
            for k in 0..22usize {
                let i = gi * 22 + k;
                let w = words[k % words.len()];
                let name = if k < words.len() { format!("{g} {w}") } else { format!("{g} {w} 2") };
                list.push((format!("p{i}"), name, String::new(), format!("{}", (i * 7) % 100), 0, ((i * 37) % 100) as f64 / 100.0));
            }
        }
        give_params(d, &t, "synth", &list);
    })
}
/// Pick 13: a MIDI track "Rhodes" with an instrument (Omnisphere, six knobs) first in its chain and an EQ after it.
fn inst_setup(p: &mut Prep) -> Result<()> {
    cs(p)?;
    p.edit("anna", |d, ids| {
        let keys = ids.track("Keys");
        let t = d.ed.add_midi_track("Rhodes", Some(2), Some(&keys));
        let fx = project::edit::NewFx { key: "omni".into(), plugin: "guide.omni".into(), name: "Omnisphere".into(), vendor: "Spectrasonics".into(), format: "AU".into(), inst: true };
        d.ed.add_fx(&t, &fx, true);
        give_params(d, &t, "omni", &ps(&[("cut", "Cutoff", "kHz", "1.8", 0, 0.55), ("res", "Resonance", "%", "32", 0, 0.32), ("env", "Env Amount", "%", "+18", 0, 0.59), ("att", "Attack", "ms", "4", 0, 0.1), ("rel", "Release", "ms", "420", 0, 0.45), ("lvl", "Level", "dB", "-3.0", 0, 0.7)]));
        let eq = project::edit::NewFx { key: "rhodeseq".into(), plugin: "guide.rhodeseq".into(), name: "Pro-Q 4".into(), vendor: "FabFilter".into(), format: "VST3".into(), inst: false };
        d.ed.add_fx(&t, &eq, true);
        give_params(d, &t, "rhodeseq", &ps(&[("freq", "Frequency", "Hz", "240", 0, 0.4), ("gain", "Gain", "dB", "-2.5", 0, 0.45), ("q", "Q", "", "0.71", 0, 0.4), ("out", "Output", "dB", "0.0", 0, 0.5)]));
    })
}
/// An empty MIDI track, Rhodes, under Keys (picks 15 to 18 put devices on it).
fn midi_setup(p: &mut Prep) -> Result<()> {
    cs(p)?;
    p.edit("anna", |d, ids| { let keys = ids.track("Keys"); d.ed.add_midi_track("Rhodes", Some(2), Some(&keys)); })
}

/// Rhodes with a Pro-Q 4 after where its instrument goes (pick 17 puts a MIDI device and an instrument before it).
fn midi_fx_setup(p: &mut Prep) -> Result<()> {
    cs(p)?;
    p.edit("anna", |d, ids| {
        let keys = ids.track("Keys");
        let t = d.ed.add_midi_track("Rhodes", Some(2), Some(&keys));
        let eq = project::edit::NewFx { key: "rhodeseq".into(), plugin: "guide.rhodeseq".into(), name: "Pro-Q 4".into(), vendor: "FabFilter".into(), format: "VST3".into(), inst: false };
        d.ed.add_fx(&t, &eq, true);
        give_params(d, &t, "rhodeseq", &ps(&[("freq", "Frequency", "Hz", "240", 0, 0.4), ("gain", "Gain", "dB", "-2.5", 0, 0.45), ("q", "Q", "", "0.71", 0, 0.4), ("out", "Output", "dB", "0.0", 0, 0.5)]));
    })
}

/// Pick 14: a big synth on Rhodes, its parameters in eight groups by name (Macros last in the plug-in's order).
fn big_synth_setup(p: &mut Prep) -> Result<()> {
    cs(p)?;
    p.edit("anna", |d, ids| {
        let keys = ids.track("Keys");
        let t = d.ed.add_midi_track("Rhodes", Some(2), Some(&keys));
        let fx = project::edit::NewFx { key: "omni".into(), plugin: "guide.omnibig".into(), name: "Omnisphere".into(), vendor: "Spectrasonics".into(), format: "AU".into(), inst: true };
        d.ed.add_fx(&t, &fx, true);
        let groups: [(&str, &[(&str, &str, &str, f64)]); 8] = [
            ("Osc", &[("Shape", "%", "62", 0.62), ("Tune", "st", "0", 0.5), ("Detune", "ct", "+7", 0.56), ("Level", "dB", "-2.0", 0.7), ("Phase", "°", "0", 0.0), ("Sync", "%", "0", 0.0), ("Unison", "", "3", 0.3), ("Spread", "%", "40", 0.4)]),
            ("Filter", &[("Cutoff", "kHz", "1.8", 0.55), ("Resonance", "%", "32", 0.32), ("Env", "%", "+18", 0.59), ("Drive", "%", "12", 0.12), ("Key", "%", "50", 0.5), ("Vel", "%", "20", 0.2), ("Slope", "dB", "24", 0.5), ("Mix", "%", "100", 1.0)]),
            ("Amp", &[("Attack", "ms", "4", 0.1), ("Decay", "ms", "380", 0.4), ("Sustain", "%", "70", 0.7), ("Release", "ms", "420", 0.45), ("Vel", "%", "60", 0.6), ("Pan", "", "C", 0.5), ("Level", "dB", "-3.0", 0.7), ("Width", "%", "100", 1.0)]),
            ("LFO", &[("Rate", "Hz", "2.4", 0.3), ("Depth", "%", "18", 0.18), ("Shape", "", "Sine", 0.0), ("Delay", "ms", "0", 0.0), ("Fade", "ms", "200", 0.2), ("Phase", "°", "90", 0.25)]),
            ("Mod", &[("Wheel", "%", "0", 0.0), ("Aftertouch", "%", "30", 0.3), ("Env 2", "%", "0", 0.0), ("Env 3", "%", "0", 0.0), ("Random", "%", "0", 0.0), ("Pitch Bend", "st", "2", 0.2)]),
            ("FX", &[("Reverb", "%", "24", 0.24), ("Delay", "%", "12", 0.12), ("Chorus", "%", "30", 0.3), ("Drive", "%", "0", 0.0), ("Size", "%", "60", 0.6), ("Time", "ms", "375", 0.4)]),
            ("Arp", &[("Rate", "", "1/16", 0.5), ("Gate", "%", "80", 0.8), ("Swing", "%", "0", 0.0), ("Octaves", "", "2", 0.3), ("Steps", "", "16", 1.0), ("Vel", "%", "100", 1.0)]),
            ("Macros", &[("Bright", "%", "55", 0.55), ("Motion", "%", "30", 0.3), ("Space", "%", "40", 0.4), ("Grit", "%", "10", 0.1)]),
        ];
        let mut list: Vec<(String, String, String, String, i64, f64)> = vec![];
        for (g, items) in groups { for (n, u, txt, v) in items { list.push((format!("{}_{}", g.to_lowercase(), n.to_lowercase().replace(' ', "")), format!("{g} {n}"), u.to_string(), txt.to_string(), 0, *v)); } }
        give_params(d, &t, "omni", &list);
    })
}
fn ks(p: &mut Prep) -> Result<()> { kit_setup(p)?; fill(p) }

// ---------- Graphic cards (the default view) ----------

/// The chain: each plug-in with as many parameters as the real one lists (so Auto draws what Leo sees), the ranked
/// top first.
const GRAPHIC: [(&str, &str, &str, &[(&str, &str, &str, &str)]); 6] = [
    ("g-eq", "Pro-Q 4", "FabFilter", &[("b1f", "Band 1 Frequency", "Hz", "240"), ("b1g", "Band 1 Gain", "dB", "-2.5"), ("b1q", "Band 1 Q", "", "0.71"), ("out", "Output Level", "dB", "0.0")]),
    ("g-comp", "CLA-76", "Waves", &[("input", "Input", "dB", "-24"), ("output", "Output", "dB", "+4.0"), ("attack", "Attack", "", "3"), ("release", "Release", "", "7")]),
    ("g-echo", "EchoBoy", "Soundtoys", &[("time", "Echo Time", "ms", "375"), ("fb", "Feedback", "%", "32"), ("mix", "Mix", "%", "18"), ("sat", "Saturation", "", "3")]),
    ("g-room", "ValhallaRoom", "Valhalla DSP", &[("mix", "Mix", "%", "22"), ("decay", "Decay", "s", "1.8"), ("predelay", "Predelay", "ms", "10"), ("hicut", "High Cut", "kHz", "9.0")]),
    ("g-rad", "Little Radiator", "Soundtoys", &[("drive", "Drive", "", "4.2"), ("tone", "Tone", "", "0.0"), ("mix", "Mix", "%", "60"), ("out", "Output", "dB", "-3.0")]),
    ("g-omni", "Omnisphere", "Spectrasonics", &[("level", "Level", "", "0.75"), ("cutoff", "Filter Cutoff", "", "0.62"), ("res", "Filter Resonance", "", "0.20"), ("attack", "Amp Attack", "", "0.05")]),
];
fn graphic_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        let t = ids.track("Bass");
        // Only this chain: the fixture's two Bass plug-ins out.
        d.ed.remove_units(&t, &["bassx0".to_string(), "bassx1".to_string()]);
        for (key, name, vendor, top) in GRAPHIC {
            let inst = key == "g-omni";
            d.ed.add_fx(&t, &project::edit::NewFx { key: key.into(), plugin: format!("guide.{key}"), name: name.into(), vendor: vendor.into(), format: "VST3".into(), inst }, true);
            // The kind a real one's tags give (the lab's guide plug-ins carry none).
            let kind = match key { "g-eq" => Some("eq"), "g-comp" => Some("dyn"), "g-rad" => Some("sat"), _ => None };
            if kind.is_some() { d.ed.set_fx_look(&t, key, Some(kind), None); }
            // The top four, then the rest a real one lists (40 more: bands, modes, mod).
            let mut list: Vec<(String, String, String, String, i64, f64)> = top.iter().enumerate().map(|(i, (id, n, u, x))| (id.to_string(), n.to_string(), u.to_string(), x.to_string(), 0, 0.3 + i as f64 * 0.1)).collect();
            for i in 0..40 { list.push((format!("p{i}"), format!("{} {}", ["Mod", "Band", "Env", "LFO", "Macro"][i % 5], i / 5 + 1), String::new(), format!("{}", (i * 7) % 100), 0, ((i * 7) % 100) as f64 / 100.0)); }
            give_params(d, &t, key, &list);
        }
    })
}
/// The chain in another view (the view column's buttons).
fn view(sh: &mut Shooter, v: editor_core::look::View) -> Result<()> { devices_do(sh, move |p, _, cx| p.set_view(v, cx)) }

// ---------- Agent chat: every place the person and an agent talk, in each state (Leo 2026-12-07) ----------

/// The Chat, the timeline while Claude works, the Ask Agent menus and the plug-in cards' agent parts, one board.
fn agent_parts() -> Vec<Part> {
    const SIDE: (f32, f32, f32, f32) = (1160.0, 52.0, 280.0, 481.0);
    const LOW: (f32, f32, f32, f32) = (0.0, 440.0, 1440.0, 420.0);
    const WIN: (f32, f32, f32, f32) = (0.0, 0.0, 1440.0, 860.0);
    let chat = |label: &'static str| cell(label, SIDE, &["move:700,820"]);
    let card = |label: &'static str| cell(label, LOW, &["move:1100,400"]);
    vec![
        Part { name: "Chat", about: "The right panel's Chat: people and Claude in one list, the box with Send and Ask Agent (Answer Claude while Claude's answer is the newest).", cells: vec![
            chat("Empty").after(|sh, _| open_chat(sh)),
            chat("Words typed, Ask Agent ready").after(|sh, _| { open_chat(sh)?; sh.type_text("Make the bass sit lower and add a pad under the chorus")?; sh.hover(700.0, 820.0) }),
            chat("People talking").setup(comments_setup).after(|sh, _| open_chat(sh)),
            chat("Asked: Claude is working…").setup(ask_setup).after(|sh, ids| { open_chat(sh)?; working(sh, ids) }),
            chat("Working, saying what it's on").setup(ask_progress_setup).after(|sh, ids| { open_chat(sh)?; working(sh, ids) }),
            Cell { shot: shot("lab", "Two asks waiting their turn", None, &["move:700,820"]).size(1440.0, 1300.0), ..cell("Two asks waiting their turn", (1160.0, 52.0, 280.0, 870.0), &[]) }.setup(queue_setup).after(|sh, ids| { open_chat(sh)?; queued(sh, ids) }),
            chat("Muted while Claude works").setup(muted_setup).after(|sh, ids| { open_chat(sh)?; working(sh, ids)?; on_doc(sh, |d, cx| { d.agents_on(cx); d.held_for_test("Claude"); }) }),
            chat("The agent stopped").setup(ask_setup).after(|sh, ids| { open_chat(sh)?; failed(sh, ids) }),
            chat("Claude's message: Listen, Before, Revert").setup(agent_chat_setup).after(|sh, _| open_chat(sh)),
            chat("Reverted").setup(agent_chat_setup).after(|sh, ids| { open_chat(sh)?; reverted(sh, ids) }),
            chat("Claude asks back: Answer Claude").setup(question_setup).after(|sh, _| open_chat(sh)),
            Cell { shot: shot("lab", "Long messages", None, &["move:700,820"]).size(1440.0, 1500.0), ..cell("Long messages", (1160.0, 52.0, 280.0, 1070.0), &[]) }.setup(long_setup).after(|sh, _| open_chat(sh)),
            chat("One run, no ask (a terminal agent)").setup(agent_setup).after(|sh, _| open_chat(sh)),
            chat("Narrowed to the Bass").setup(agent_chat_setup).after(narrow_bass),
        ] },
        Part { name: "Timeline while Claude works", about: "What the arrangement shows of an agent: its mark on the header it works on, the wash where a run just came in, a mix box it just set.", cells: vec![
            cell("Claude at work on the Bass", WIN, &["motion:work@Bass", "move:700,820"]),
            cell("A run just came in on the Bass", WIN, &["motion:agent@Bass", "move:700,820"]),
            cell("Claude just set the Bass's volume", WIN, &["motion:box@vol:Bass", "move:700,820"]),
            cell("Working, with the Chat open", WIN, &["motion:work@Bass", "move:700,820"]).setup(ask_progress_setup).after(|sh, ids| { open_chat(sh)?; working(sh, ids) }),
        ] },
        Part { name: "Ask Agent menus", about: "Ask Agent… ends the right-click menus, on that place: a clip, a track's header.", cells: vec![
            cell("Clip right-click", WIN, &["right:900,240"]),
            cell("Track header right-click", WIN, &["right:420,240"]),
        ] },
        Part { name: "Plug-in cards with Claude", about: "New Device… and Change with Claude as chat cards in the chain, Ask Agent for a Look, Claude's look to keep or not, the values Claude set.", cells: vec![
            card("New Device: words typed").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {})?; device_new(sh, ids) }),
            card("New Device: Claude working").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {})?; device_new(sh, ids)?; devices_do(sh, |p, _, cx| p.blank_working_for_picture(cx)) }),
            card("Change with Claude").setup(cs).after(|sh, ids| { pick_bass(sh, ids)?; device_change(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            card("Ask Agent for a Look").setup(cs).after(|sh, ids| { ask_prompt(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            card("Claude's look: Back or Keep").setup(cs).after(|sh, ids| { claude_look(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
            card("Values Claude set: its corner and where a value was").setup(claude_eq).after(|sh, ids| { pick_bass(sh, ids)?; run(sh, ids, "Bass", |_| {}) }),
        ] },
    ]
}

/// Work on the window's Doc (the agent's state no step reaches: there is no Claude Code here).
fn on_doc(sh: &mut Shooter, f: impl FnOnce(&mut crate::panels::Doc, &mut gpui::Context<crate::panels::Doc>) + 'static) -> Result<()> {
    sh.with_shell(move |s, _, cx| { if let Some(d) = s.doc() { d.update(cx, |d, cx| { f(d, cx); cx.notify(); }); } })?;
    sh.settle(150);
    Ok(())
}
/// The side panel on the Chat (shown, never toggled: the panel may already be open from the last shot's prefs).
fn open_chat(sh: &mut Shooter) -> Result<()> {
    sh.with_shell(|s, _, cx| s.show_tab("chat", cx))?;
    sh.settle(150);
    Ok(())
}
/// The newest thread Anna started (the ask).
fn ask_of(d: &crate::panels::Doc) -> Option<String> {
    d.own_threads().iter().filter(|t| t.author == "anna").max_by(|a, b| a.at.total_cmp(&b.at)).map(|t| t.id.clone())
}
fn working(sh: &mut Shooter, _: &Ids) -> Result<()> {
    on_doc(sh, |d, _| { if let Some(t) = ask_of(d) { d.agent.working.insert(t, std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false))); } })
}
fn failed(sh: &mut Shooter, _: &Ids) -> Result<()> {
    on_doc(sh, |d, _| { if let Some(t) = ask_of(d) { d.agent.failed.insert(t, "Claude Code isn't signed in. Run claude in Terminal once, then ask again.".into()); } })
}
fn newest_group(d: &mut crate::panels::Doc) -> Option<crate::panels::agent_state::EditGroup> { d.agent_groups().first().cloned() }
fn reverted(sh: &mut Shooter, _: &Ids) -> Result<()> {
    on_doc(sh, |d, cx| { d.agents_on(cx); if let Some(g) = newest_group(d) { let ids: Vec<String> = g.edits.iter().map(|e| e.id.clone()).collect(); d.revert_edits(&ids, cx); } })
}

/// Anna asks Claude about the bass; nothing back yet.
fn ask_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        d.ed.add_comment(&json!({"k": "time", "s": bar(8.0), "e": bar(16.0), "track": ids.track("Bass")}), "Make the bass sit lower and add a pad under the chorus.", &[], None);
    })
}
/// Three asks: the first works on the Bass, a second on the Bass and one on the whole project wait (the queue).
fn queue_setup(p: &mut Prep) -> Result<()> {
    p.edit("anna", |d, ids| {
        d.ed.add_comment(&json!({"k": "time", "s": bar(8.0), "e": bar(16.0), "track": ids.track("Bass")}), "Make the bass sit lower in the chorus.", &[], None);
    })?;
    std::thread::sleep(std::time::Duration::from_millis(1100));
    p.edit("anna", |d, ids| {
        d.ed.add_comment(&json!({"k": "time", "s": 0, "e": null, "track": ids.track("Bass"), "piece": {"k": "track"}}), "And give it a bit more groove.", &[], None);
    })?;
    std::thread::sleep(std::time::Duration::from_millis(1100));
    p.edit("anna", |d, _| { d.ed.add_comment(&json!({"k": "song"}), "Then bring the whole mix up 1 dB.", &[], None); })
}
/// The oldest ask works, the others wait in order.
fn queued(sh: &mut Shooter, _: &Ids) -> Result<()> {
    on_doc(sh, |d, _| {
        let mut ts: Vec<(f64, String, String)> = d.edit.ed.threads().into_iter().map(|t| (t.at, t.id, t.body)).collect();
        ts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut it = ts.into_iter();
        if let Some((_, t, _)) = it.next() { d.agent.working.insert(t, std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false))); }
        for (_, t, body) in it { d.agent.queue.push((t, body)); }
    })
}
/// The ask, and the line Claude says it is on.
fn ask_progress_setup(p: &mut Prep) -> Result<()> {
    let mut ask = None;
    p.edit("anna", |d, ids| {
        ask = d.ed.add_comment(&json!({"k": "time", "s": bar(8.0), "e": bar(16.0), "track": ids.track("Bass")}), "Make the bass sit lower and add a pad under the chorus.", &[], None);
    })?;
    let Some(ask) = ask else { return Ok(()) };
    p.edit("anna", |d, _| { let _ = d.ed.agent_progress("Claude", &ask, "adding track Pad under the chorus"); })
}
/// Claude answers the ask with a question: the box says Answer Claude.
fn question_setup(p: &mut Prep) -> Result<()> {
    let mut ask = None;
    p.edit("anna", |d, _| {
        ask = d.ed.add_comment(&json!({"k": "song"}), "Add a pad under the chorus.", &[], None);
    })?;
    let Some(ask) = ask else { return Ok(()) };
    std::thread::sleep(std::time::Duration::from_millis(1100));
    p.edit("agent:Claude", |d, _| { d.ed.reply(&ask, "Which pad: warm strings, or a glassy synth like the one in the bridge?", &[]); })
}
/// A long ask and a long answer: every word shows, wrapped.
fn long_setup(p: &mut Prep) -> Result<()> {
    let mut ask = None;
    p.edit("anna", |d, ids| {
        ask = d.ed.add_comment(&json!({"k": "time", "s": bar(8.0), "e": bar(16.0), "track": ids.track("Vocals")}),
            "The second verse vocal feels buried once the drums come back in at bar 9. Can you bring it forward without making it harsh, keep the breaths in, and check the reverb tail isn't stepping on the snare? Mona's mix notes from Friday say the low mids around 300 Hz are where it gets cloudy.", &[], None);
    })?;
    let Some(ask) = ask else { return Ok(()) };
    std::thread::sleep(std::time::Duration::from_millis(1100));
    p.edit("agent:Claude", |d, _| {
        d.ed.reply(&ask, "Vocals up 1.5 dB from bar 9 to bar 16, a 2 dB cut at 310 Hz on the Pro-Q 4, and the ValhallaRoom's decay from 2.4 s to 1.6 s so the tail clears before the next snare. The breaths are untouched. If it's still buried under the chorus drums, I can duck the Drums 1 dB under the vocal with a sidechain instead of pushing the vocal further.", &[]);
    })
}

/// The ask, and Claude's first run on it (a Pad track) while it is still at work: no answer yet.
fn muted_setup(p: &mut Prep) -> Result<()> {
    let mut ask = None;
    p.edit("anna", |d, ids| {
        ask = d.ed.add_comment(&json!({"k": "time", "s": bar(8.0), "e": bar(16.0), "track": ids.track("Bass")}), "Make the bass sit lower and add a pad under the chorus.", &[], None);
    })?;
    let Some(ask) = ask else { return Ok(()) };
    p.edit("claude", |d, _| {
        d.ed.doc.set_record_timestamp(true);
        let msg = format!("Claude: track Pad (re: comment {ask})");
        let _s = d.ed.doc.subscribe_pre_commit(Box::new(move |c| { c.modifier.set_message(&msg); true }));
        d.ed.add_track("Pad", None, None);
    })
}
