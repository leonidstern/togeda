//! The Keyboard Shortcuts sheet's mouse gestures (web arrange/ui/Shortcuts.tsx GESTURES, the guide's Mouse table), in
//! Mac words (Cmd, Option, Shift, Control). The keys come from the app's command table.

/// (what you do, how).
pub const GESTURES: &[(&str, &str)] = &[
    ("Grab the timeline", "Hold Space and drag, middle-drag or Option+Cmd+drag"),
    ("Select time (a range)", "Drag in a clip below its name bar, or on empty space"),
    ("Extend the time selection", "Shift+click, or drag its edge or its flag on the bar numbers"),
    ("Move a clip", "Drag its name bar"),
    ("Add or remove a clip", "Shift+click or Cmd+click"),
    ("Copy while dragging", "Option+drag"),
    ("Drag without snapping", "Shift+drag"),
    ("Roll the edit where two clips meet", "Option+drag the edge"),
    ("Slide the audio inside a clip", "Control+Cmd+drag in the clip"),
    ("Stretch a clip (TCE Trim)", "Control+Cmd+drag its edge"),
    ("Zoom", "Cmd+scroll, Option+scroll or pinch"),
    ("Scroll sideways", "Shift+scroll"),
    ("Zoom the waveforms", "Option+Shift+scroll"),
    ("Taller or shorter rows (piano roll)", "Option+scroll, or drag sideways on the keys"),
    ("Select a pitch's notes (piano roll)", "Click its key (Shift+click adds); drag down the keys for a range"),
    ("Set the loop", "Hold on the play strip, then drag"),
    ("Reorder tracks", "Drag a track header"),
    ("Resize the selected tracks", "Option+Shift+drag a track's bottom edge"),
    ("Mute or solo every track", "Option+click M or S"),
    ("Solo Safe (other solos never mute it)", "Cmd+click S (Live keys: the header's menu; Logic keys: Control-click S)"),
    ("Add or rename a section", "Double-click the section strip"),
    ("Move or delete a section", "Drag it, or Option+click it"),
    ("Move a section with its music", "Drag it in the browser's Sections list"),
    ("Copy a section with its music", "Option+drag it in the browser's Sections list"),
    ("Pick several projects", "Cmd+click or Shift+click them in Projects"),
    ("Move picked projects to Trash", "Delete in Projects"),
    ("Draw automation freehand", "Option+drag on a lane"),
    ("Show a clip in Clip View", "Double-click the clip"),
    ("Rename the project", "Double-click its name in the toolbar"),
    ("Next or previous project tab", "Control+Tab / Control+Shift+Tab, or Cmd+1 to Cmd+8 for a tab's place"),
    ("Close a project tab, or bring one back", "Cmd+W (Cmd+Shift+W closes the window), Cmd+Shift+T reopens (Live keys: Cmd+Option+Shift+T); or middle-click a tab"),
    ("Reorder project tabs", "Drag a tab along the row"),
    ("Surf a plug-in's sounds", "Click its sound line's name, then ↑ ↓ play, Return keeps, Esc goes back"),
    ("Change a knob, fader or box", "Drag up or down (Shift or Cmd: fine), or scroll over it"),
    ("Reset a knob, fader or box", "Option+click it"),
    ("Type a value", "Double-click it (a single click never types)"),
    ("More actions", "Right-click or Control-click"),
];

/// The one line under the key set picker (web SETS notes).
pub fn set_note(code: &str) -> &'static str {
    match code {
        "live" => "Tab switches Arrangement and Session View.",
        "logic" => "C is Cycle, Option+V or X switches Arrangement and Session View, ← → select clips.",
        _ => "Tab switches Arrangement and Session View, Option+→ goes to the next hit.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gestures_use_mac_words() {
        assert!(GESTURES.len() > 30);
        for (_, how) in GESTURES { assert!(!how.contains("Alt+") && !how.contains("Ctrl+"), "{how}"); }
        assert!(set_note("logic").starts_with("C is Cycle"));
    }
}
