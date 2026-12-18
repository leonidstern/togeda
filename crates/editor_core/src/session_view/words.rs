//! The info bar's words for what the pointer is over in the Session View (web Session.tsx `data-info` and its
//! controls' labels, Launcher.tsx): every strip control, slot, scene, head and button names itself and what a click,
//! a drag and the modifier keys do. Mac key names (Option, Cmd). Nothing here draws.
use super::layout::Part;

/// What a strip shows, as the words need it (Main: name "Main", no label).
#[derive(Clone, Debug, Default)]
pub struct Strip {
    pub name: String,
    /// The column's number or return letter ("" on Main).
    pub label: String,
    pub main: bool,
    pub mute: bool, pub soloed: bool, pub safe: bool, pub armed: bool,
    pub volume: f64, pub pan: f64,
    /// Each send: (return letter, return name, dB, pre-fader).
    pub sends: Vec<(String, String, f64, bool)>,
    pub input: String, pub output: String,
    /// Main's checks (only I hear them).
    pub mono: bool, pub bypass: bool,
    /// A MIDI track: its strip shows its instrument (the first plug-in's name, None: none yet) in the Input's place.
    pub midi: bool, pub instrument: Option<String>,
    /// Cue (G1 of the cue options): the Solo/Cue switch on Cue, this track cued, the Cue volume.
    pub cue_mode: bool, pub cued: bool, pub cue_db: f64,
    /// How the key set in use toggles Solo Safe from S ("Cmd-click S", "Control-click S"; "" when only the track's
    /// menu does, Live's set; #919).
    pub safe_how: &'static str,
}

fn db(v: f64) -> String { if v <= -60.0 { "off (−inf dB)".into() } else { crate::typo::minus(&format!("{v:.1} dB")) } }
fn pan(v: f64) -> String { if v.abs() < 0.005 { "center".into() } else { format!("{} {}", (v.abs() * 50.0).round(), if v < 0.0 { "left" } else { "right" }) } }

/// A strip part's words.
pub fn strip(part: Part, s: &Strip) -> String {
    let n = &s.name;
    match part {
        Part::Activator => format!("{} Option-click: every track.",
            if s.mute { format!("{n} is off (muted). Click to turn it on.") } else { format!("{n} is on (track {}). Click to turn it off.", s.label) }),
        Part::Solo if s.cue_mode => format!("{} Cmd-click: cue only {n}. Option-click: {}.",
            if s.cued { format!("{n} is cued: you hear it on Cue Out before its fader. Click to stop cueing it.") } else { format!("Cue {n}: hear it on Cue Out before its fader; Main stays as it is.") },
            if s.cued { "stop cueing every track" } else { "cue every track" }),
        Part::Solo => {
            // The key set's way to Solo Safe (#919): Pro Tools' Cmd-click, Logic's Control-click, Live's track menu.
            let how = if s.safe_how.is_empty() { "the track's menu (Solo Safe)" } else { s.safe_how };
            let state = match (s.safe, s.soloed) {
                (true, on) => format!("{n} is Solo Safe: it plays through other tracks' solo; {how} to turn it off. Click to {} it.", if on { "unsolo" } else { "solo" }),
                (false, true) => format!("{n} is soloed, for you only. Click to unsolo it."),
                (false, false) => format!("Solo {n}: only you hear it."),
            };
            let safe = if s.safe { String::new() } else { format!(" Solo Safe (other solos never mute it): {how}.") };
            format!("{state} Option-click: {}.{safe}", if s.soloed { "unsolo every track" } else { "solo every track" })
        }
        Part::Volume | Part::Fader => format!("{n} volume: {}. Drag to change it (Shift: fine), double-click to type, Option-click for 0 dB.", db(s.volume)),
        Part::Pan => format!("{n} pan: {}. Drag to change it (Shift: fine), double-click to type, Option-click to center.", pan(s.pan)),
        Part::Peak => "Peak level: the loudest since the last reset. Click to reset.".into(),
        Part::Send(i) => match s.sends.get(i) {
            Some((l, r, d, _)) => format!("Send {l} ({r}) of {n}: {}. Drag to change it, double-click to type, Option-click to turn it off.", if *d <= -60.0 { "off".to_string() } else { crate::typo::minus(&format!("{d:.1} dB")) }),
            None => String::new(),
        },
        Part::SendPre(i) => match s.sends.get(i) {
            Some((l, _, _, pre)) => format!("Send {l} is {}. Click to switch.", if *pre { "pre-fader: it doesn't follow the volume" } else { "post-fader: it follows the volume" }),
            None => String::new(),
        },
        Part::Input if s.midi => match &s.instrument {
            Some(i) => format!("{n}'s instrument: {i}. Click to open or close its window."),
            None => format!("{n} has no instrument. Click to add one."),
        },
        Part::Input => format!("{n}'s Input: {}. Click to choose where it records from.", s.input),
        Part::Output => format!("{n}'s Output: {}. Click to choose where it plays.", s.output),
        Part::Arm => if s.armed { format!("{n} is armed: Record records on it. Click to disarm it.") } else { format!("Arm {n}: Record records on it (one track at a time).") },
        Part::Mono => if s.mono { "Mono is on: you hear Main in mono, to check the mix. Only you hear it.".into() } else { "Mono: hear Main in mono, to check the mix. Only you hear it.".into() },
        Part::Bypass => if s.bypass { "Every plug-in is bypassed: you hear the project dry. Only you hear it.".into() } else { "Bypass all plug-ins: hear the project dry for a before and after. Only you hear it.".into() },
        Part::Name => "Main: the project's output.".into(),
        Part::Notes => format!("{n}'s notes as they play, by velocity: it has no instrument, so it makes no sound. Add one with + instrument, or send it to a MIDI port with Out."),
        Part::Channel => format!("{n}'s MIDI channel: 1. The notes go out on it once Out names a MIDI port."),
        Part::LastNote => format!("{n}'s last note played: its name and velocity."),
        Part::Sends => format!("{n}'s sends: one knob per return. Scroll for more when there are more returns than show."),
        Part::CueSwitch => if s.cue_mode { "Cue: each track's S cues it on Cue Out (Audio menu), before its fader. Click solo to solo again.".into() }
            else { "Solo: each track's S solos it, for you only. Click cue to cue tracks on Cue Out instead.".into() },
        Part::CueVol => format!("Cue volume: {}. What Cue Out plays, cued tracks and previews. Drag to change it, double-click to type, Option-click for 0 dB.", db(s.cue_db)),
    }
}

/// The grid's words (heads, slots, scenes, Stop buttons).
pub enum Spot<'a> {
    /// A column head: the track's name, whether it is a group (its chevron folds it).
    Head { name: &'a str, group: bool },
    AddReturn,
    AddTrack,
    /// Main's head: `overriding` while launched clips play over the arrangement.
    MainHead { overriding: bool },
    /// A slot on `track`: its clip's name, or empty; `midi`: the track's slots hold MIDI clips.
    Slot { track: &'a str, clip: Option<&'a str>, midi: bool },
    /// The slot under the last scene (makes a scene).
    NewSceneSlot { track: &'a str },
    /// A column that holds no clips (a return, a group, a VCA).
    Blank { track: &'a str },
    Scene { name: &'a str },
    AddScene,
    Stop { track: &'a str },
    StopAll,
    Grip,
    /// The Stop row's arrangement button: a track's (None: Main's, every track), `off`: off its arrangement now.
    Arrangement { track: Option<&'a str>, off: bool },
    /// The edge of a column (or Main's) that sizes it.
    Width { name: &'a str },
}

pub fn grid(s: &Spot) -> String {
    match s {
        Spot::Head { name, group } => format!("{name}: click to select the track (Shift or Cmd: more) · double-click to rename · right-click for its menu{}",
            if *group { " · the arrow opens or closes the group, for you" } else { "" }),
        Spot::AddReturn => "New return track (up to 4)".into(),
        Spot::AddTrack => "New audio track, after the last one (Track › New MIDI Track for a MIDI one)".into(),
        Spot::MainHead { overriding: true } => "Main · launched clips play over the arrangement: click for Back to Arrangement".into(),
        Spot::MainHead { .. } => "Main: scenes are in this column, Main's strip under them".into(),
        Spot::Slot { track, clip: Some(c), .. } => format!("{c}, {track}: ▶ launches it over the arrangement · drag it to another slot to move it, Option-drag to copy · double-click the name to rename · right-click for more"),
        Spot::Slot { track, clip: None, midi } => format!("Empty slot, {track}: the square stops {track}'s launched clip · {} · right-click for more",
            if *midi { "MIDI clips go here" } else { "drop audio files or a clip here" }),
        Spot::NewSceneSlot { track } => format!("Below the scenes, {track}: drop a clip or audio files here for a new scene"),
        Spot::Blank { track } => format!("{track} holds no clips"),
        Spot::Scene { name } => format!("Scene {name}: ▶ launches it on its tracks over the arrangement · double-click to rename · right-click for more"),
        Spot::AddScene => "Add Scene: a new empty row of slots".into(),
        Spot::Stop { track } => format!("Stop {track}: its launched clip stops, the arrangement plays again"),
        Spot::StopAll => "Stop All Clips: every launched clip stops".into(),
        Spot::Grip => "Resize the mixer: drag up or down · double-click: compact or full".into(),
        Spot::Arrangement { track: Some(t), off: true } => format!("{t} plays a launched clip: click and it plays the arrangement again"),
        Spot::Arrangement { track: Some(t), off: false } => format!("{t} plays the arrangement"),
        Spot::Arrangement { track: None, off: true } => "Back to Arrangement: every track plays the arrangement again".into(),
        Spot::Arrangement { track: None, off: false } => "Every track plays the arrangement".into(),
        Spot::Width { name } => format!("Resize {name}'s column: drag left or right · double-click: back to its standard width"),
    }
}

/// The drag readout while a strip value moves.
pub fn dragging(part: Part, name: &str, v: f64) -> String {
    match part {
        Part::Pan => format!("{name} pan: {} · Shift: fine", pan(v)),
        Part::Send(_) => format!("{name} send: {} · Shift: fine", if v <= -60.0 { "off".to_string() } else { crate::typo::minus(&format!("{v:.1} dB")) }),
        _ => format!("{name} volume: {} · Shift: fine", db(v)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_words_say_state_and_keys() {
        let s = Strip { name: "Bass".into(), label: "2".into(), volume: -6.0, pan: -0.5, sends: vec![("A".into(), "Reverb".into(), -60.0, true)], ..Default::default() };
        assert_eq!(strip(Part::Activator, &s), "Bass is on (track 2). Click to turn it off. Option-click: every track.");
        assert!(strip(Part::Solo, &s).starts_with("Solo Bass: only you hear it."));
        // #919: the key set's way to Solo Safe; Live's set has no click for it, so the words never say Cmd-click there.
        assert!(strip(Part::Solo, &s).ends_with("Solo Safe (other solos never mute it): the track's menu (Solo Safe)."), "{}", strip(Part::Solo, &s));
        let pt = Strip { safe: true, safe_how: "Cmd-click S", ..s.clone() };
        assert!(strip(Part::Solo, &pt).starts_with("Bass is Solo Safe: it plays through other tracks' solo; Cmd-click S to turn it off. Click to solo it."));
        assert!(strip(Part::Volume, &s).contains("−6.0 dB"));
        assert!(strip(Part::Pan, &s).contains("25 left"));
        assert!(strip(Part::Send(0), &s).starts_with("Send A (Reverb) of Bass: off."));
        assert!(strip(Part::SendPre(0), &s).contains("pre-fader"));
        assert_eq!(strip(Part::Send(3), &s), "");
        let muted = Strip { mute: true, armed: true, ..s };
        assert!(strip(Part::Activator, &muted).starts_with("Bass is off (muted)."));
        assert!(strip(Part::Arm, &muted).contains("Click to disarm"));
    }

    #[test]
    fn grid_words_name_the_slot() {
        assert!(grid(&Spot::Slot { track: "Keys", clip: Some("Riff"), midi: true }).starts_with("Riff, Keys: ▶ launches it"));
        assert!(grid(&Spot::Slot { track: "Keys", clip: None, midi: true }).contains("MIDI clips go here"));
        assert!(grid(&Spot::Head { name: "Drums", group: true }).contains("opens or closes the group"));
        assert_eq!(dragging(Part::Fader, "Bass", -70.0), "Bass volume: off (−inf dB) · Shift: fine");
    }
}
