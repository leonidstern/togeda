//! The component lab's timeline parts (step B; Leo 2026-12-02, "do recs" on the lab outline): each part of the
//! arrangement in its states, shot from the real editor with no screen as the guide's pictures are (`Work`, Night
//! Drive, `Shooter` steps) and cut to the part. `lab --shots` adds them to its gallery after the kit's pages, each
//! state with what the window says (`Shooter::state`) as its words.
use super::*;

/// One part's page: its states, each a picture and its words.
pub struct PartPage {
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
        Part { name: "Plan row", about: "The person's intent for Claude: vibe words, marks, the tension line, a locked stretch.", cells: vec![
            cell("Words, marks, a lock", (280.0, 52.0, 1160.0, 230.0), &["do:FitProject"]).setup(plan_setup),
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
        Part { name: "MIDI clips", about: "Notes in the track color on a dark shade, as strong as their velocity, loop notches.", cells: vec![
            cell("Kick build, hats, bass, chords", TRACKS, &["do:FitProject", "move:700,820"]).setup(midi_setup),
            cell("A MIDI clip selected", TRACKS, &["do:FitProject", "click:685,380", "move:700,820"]).setup(midi_setup),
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

fn slug(s: &str) -> String {
    s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>().split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

/// Every part (or those whose name or slug is in `only`) shot into `dir` as `part-<page>-<state>.png`.
pub fn lab_parts(dir: &Path, only: Option<&str>) -> Result<Vec<PartPage>> {
    let want = |n: &str| only.is_none_or(|o| { let o = o.to_lowercase(); o == n.to_lowercase() || o == slug(n) });
    let picked: Vec<Part> = parts().into_iter().filter(|p| want(p.name)).collect();
    if picked.is_empty() { return Ok(vec![]); }
    let w = Work::new("lab")?;
    std::fs::create_dir_all(dir)?;
    let mut pages = vec![];
    for p in picked {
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
        pages.push(PartPage { name: p.name, about: p.about, cells });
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
