//! The Export sheet (web arrange/ui/ExportDialog.tsx, design B after the mix engineer review): what to export, the
//! range, the tail, stems for mixing or as heard, plug-ins printed or left out, format, rate and an M4A copy on the
//! left, each with one grey line saying what it does; the file name and the files on the right (stems: a tick per
//! track, All, None, Selected Tracks); the summary and Export at the foot. Export hands the options to the root
//! view, which asks the Togeda app to render (the app writes into the project's Bounced Files).
//! After the app renders, a file that would clip in 16 or 24-bit asks first (Export Clipped, Turn Down and Export,
//! Export as 32-bit Float); a stems folder gets Session info.txt (editor_core session_info) with the project's Notes.
//! Quick copies are asked before it runs (panels/quickwait.rs).
//! Video (editor_core to_share) is For the Editor or To Share. For the Editor: the app renders the mix for the
//! picture's whole length as PCM, then the editor writes a .mov with the picture copied from the original in the
//! project folder's Picture as it is, sample for sample (editor_core movwrite). To Share: a smaller .mp4 made by the
//! Togeda app with AVFoundation on a Mac, the timecode burned in where and as big as this person's timecode overlay;
//! a cut list's is drawn by the app into a .mov. Both checked against a loudness target afterwards.
use crate::kit::ScrollBar;
use super::state::Doc;
use crate::kit::{sheet, theme, Checkbox, FieldEvent, Push, Seg, TextField, Tone};
use gpui::{App, Context, Entity, EventEmitter, SharedString, Subscription, Window, div, prelude::*, px};
use project::Song;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
/// DAWproject export is the agents' only (`togeda export --dawproject`, Leo 2026-12-01); import stays.
pub enum Kind { Stems, Mix, Aaf, Video }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Range { Song, Loop, Selection, Bars }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tail { None, Two, Silent }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format { Int24, Int16, Float32 }

#[derive(Clone, Debug, PartialEq)]
pub struct ExportOpts {
    pub kind: Kind,
    pub range: Range,
    /// The loop's or the typed bars' ticks when `range` is Loop or Bars (the selection is read when it runs).
    pub span: Option<(f64, f64)>,
    pub tail: Tail,
    /// Stems pre-fader at unity (For Mixing) or post-fader and pan (As Heard).
    pub for_mixing: bool,
    pub printed: bool,
    pub format: Format,
    pub rate: u32,
    pub m4a: bool,
    /// Empty: the automatic name.
    pub name: String,
    pub tracks: Vec<String>,
    /// Kind::Video: For the Editor (the picture copied as it is, PCM) or To Share.
    pub for_editor: bool,
    /// To Share (Kind::Video): 1080 or 720 lines, and the timecode burned into every frame.
    pub lines: u32,
    pub burn_in: bool,
    /// A video's loudness target (integrated LUFS), or None for Off (remembered per person).
    pub target: Option<i32>,
    /// Where the save panel said it goes (#905): the file (a stems export's folder) it's moved to once it's kept. None:
    /// it stays in Bounced Files, where the app writes it.
    pub to: Option<std::path::PathBuf>,
    /// Turn Down and Export: a pass's key ("mix" or a track id) and the dB it's lowered by.
    pub gain_db: Vec<(String, f64)>,
}

impl ExportOpts {
    /// What the app is asked to render; `range` in ticks (None: the whole project).
    pub fn job(&self, project: &str, range: Option<(f64, f64)>) -> crate::export_job::Job {
        use crate::export_job::Format as F;
        crate::export_job::Job {
            stems: self.kind == Kind::Stems, range, heard: !self.for_mixing,
            format: match self.format { Format::Int24 => F::Int24, Format::Int16 => F::Int16, Format::Float32 => F::Float32 },
            rate: self.rate, m4a: self.m4a, name: self.name.clone(), tracks: self.tracks.clone(),
            project: project.to_string(),
            // The print copies are loaded just before the app renders (shell.rs run_export).
            prints: vec![],
            tail: match self.tail { Tail::None => 0.0, Tail::Two => 2.0 * 48000.0, Tail::Silent => crate::export_job::TAIL_MAX_SECONDS * 48000.0 },
            until_silent: self.tail == Tail::Silent,
            gain_db: self.gain_db.clone(),
        }
    }
    /// To Share's options; `range` in ticks (the loop or selection), None for the whole picture.
    pub fn share(&self, range: Option<(f64, f64)>) -> editor_core::to_share::Opts {
        // The burn-in sits where this person's timecode overlay does, as big.
        let ov = editor_core::picture_edit::Person::load().overlay;
        let size = match ov.size { editor_core::picture_edit::Size::Small => 0, editor_core::picture_edit::Size::Medium => 1, editor_core::picture_edit::Size::Large => 2 };
        editor_core::to_share::Opts { lines: self.lines, burn_in: self.burn_in, top: ov.top, size, range, name: self.name.clone() }
    }
    pub fn new(song: &Song) -> Self {
        ExportOpts {
            kind: Kind::Stems, range: Range::Song, span: None, tail: Tail::Silent, for_mixing: true, printed: true, format: Format::Int24,
            rate: 48000, m4a: false, name: String::new(), tracks: song.tracks.iter().chain(song.returns.iter()).map(|t| t.id.clone()).collect(), // every track: a mode leaves out its own
            gain_db: vec![], lines: 1080, burn_in: true, to: None,
            for_editor: !editor_core::prefs::get_bool(TO_SHARE).unwrap_or(false) && editor_core::to_share::cut_of(song).is_none(),
            target: editor_core::prefs::get(TARGET).and_then(|v| v.as_i64()).map(|v| v as i32).filter(|v| TARGETS.iter().any(|t| t.0 == *v)),
        }
    }
}

impl ExportOpts {
    /// What the sheet keeps per project between openings (Mac check 2026-12-02: it came back as Stems / Until Silent
    /// every time): the kind, range (not typed bars), tail, stems' mode, prints, format, rate, M4A copy, the picture's
    /// size and burn-in, and the tracks left out of the stems. The name, bars and Turn Down are this export's own.
    pub fn remembered(&self, song: &Song) -> serde_json::Value {
        let all = song.tracks.iter().chain(song.returns.iter()).map(|t| t.id.as_str());
        let off: Vec<&str> = all.filter(|id| !self.tracks.iter().any(|t| t == id)).collect();
        serde_json::json!({
            "kind": match self.kind { Kind::Stems => "stems", Kind::Mix => "mix", Kind::Aaf => "aaf", Kind::Video => "video" },
            "range": match self.range { Range::Loop => "loop", Range::Selection => "selection", Range::Song | Range::Bars => "song" },
            "tail": match self.tail { Tail::None => "none", Tail::Two => "2s", Tail::Silent => "silent" },
            "forMixing": self.for_mixing, "printed": self.printed,
            "format": match self.format { Format::Int24 => "int24", Format::Int16 => "int16", Format::Float32 => "float32" },
            "rate": self.rate, "m4a": self.m4a, "lines": self.lines, "burnIn": self.burn_in, "off": off,
        })
    }
    /// Takes what `remembered` kept; anything missing or not offered now (a Loop with no loop, a Selection with none,
    /// Video without a picture) keeps the sheet's own start.
    pub fn recall(&mut self, v: &serde_json::Value, looped: bool, has_selection: bool, can_video: bool) {
        let s = |k: &str| v.get(k).and_then(|x| x.as_str());
        let b = |k: &str| v.get(k).and_then(|x| x.as_bool());
        match s("kind") {
            Some("mix") => self.kind = Kind::Mix,
            Some("aaf") => self.kind = Kind::Aaf,
            Some("video") if can_video => self.kind = Kind::Video,
            Some("stems") => self.kind = Kind::Stems,
            _ => {}
        }
        match s("range") {
            Some("loop") if looped => self.range = Range::Loop,
            Some("selection") if has_selection => self.range = Range::Selection,
            _ => {}
        }
        match s("tail") { Some("none") => self.tail = Tail::None, Some("2s") => self.tail = Tail::Two, Some("silent") => self.tail = Tail::Silent, _ => {} }
        if let Some(x) = b("forMixing") { self.for_mixing = x; }
        if let Some(x) = b("printed") { self.printed = x; }
        match s("format") { Some("int16") => self.format = Format::Int16, Some("float32") => self.format = Format::Float32, Some("int24") => self.format = Format::Int24, _ => {} }
        if let Some(r) = v.get("rate").and_then(|x| x.as_u64()).filter(|r| [44100, 48000].contains(r)) { self.rate = r as u32; }
        if let Some(x) = b("m4a") { self.m4a = x; }
        if let Some(l) = v.get("lines").and_then(|x| x.as_u64()).filter(|l| [720, 1080].contains(l)) { self.lines = l as u32; }
        if let Some(x) = b("burnIn") { self.burn_in = x; }
        if let Some(off) = v.get("off").and_then(|x| x.as_array()) {
            let off: Vec<&str> = off.iter().filter_map(|x| x.as_str()).collect();
            let kept: Vec<String> = self.tracks.iter().filter(|t| !off.contains(&t.as_str())).cloned().collect();
            if !kept.is_empty() { self.tracks = kept; }  // never none: a stems export needs one
        }
    }
}
/// The per-project key the sheet's choices are kept under (prefs::project_key).
pub const LAST: &str = "export.last";

/// Video's For and Loudness, remembered per person as the web's saved options.
pub const TO_SHARE: &str = "export.toShare";
pub const TARGET: &str = "export.target";

/// Loudness targets for a video's mix (integrated LUFS), as the web's TARGETS.
pub const TARGETS: [(i32, &str, &str); 4] = [(-24, "−24", "ATSC A/85 (US broadcast)"), (-23, "−23", "EBU R128 (European broadcast)"),
    (-16, "−16", "Apple Music and podcasts"), (-14, "−14", "YouTube and streaming")];
/// "−24 LUFS target for ATSC A/85 (US broadcast)"
pub fn goal(v: i32) -> String {
    let t = TARGETS.iter().find(|t| t.0 == v).map_or("", |t| t.2);
    format!("{} LUFS target for {t}", v.to_string().replace('-', "−"))
}
/// The line under a video's loudness: against the target, and how much to turn down when it's louder (rounded to 0.1 dB).
pub fn loudness_verdict(lufs: f64, target: i32) -> (String, Option<f64>) {
    let over = ((lufs - target as f64) * 10.0).round() / 10.0;
    let lu = |v: f64| format!("{:.1} dB", v.abs());
    if over > 0.0 { (format!("{} louder than the {}.", lu(over), goal(target)), Some(over)) }
    else if over < 0.0 { (format!("{} quieter than the {}. Togeda doesn't turn it up or limit it.", lu(over), goal(target)), None) }
    else { (format!("On the {}.", goal(target)), None) }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExportEvent { Run(ExportOpts, String), Cancel }

/// Every track and return (returns with their letter), what the stems are numbered and named from
/// (editor_core export::stem_tracks).
pub fn stem_tracks(song: &Song) -> Vec<(String, String)> { editor_core::export::stem_tracks(song) }

/// The line under each choice: what it does (the web dialog's words).
pub fn kind_line(k: Kind, format: Format) -> &'static str {
    match k {
        Kind::Stems => "A folder in Bounced Files: a WAV per track, all the same length, plus the reference mix.",
        Kind::Mix => if format == Format::Int16 { "One stereo WAV. No limiter, no normalizing; 16-bit is dithered." } else { "One stereo WAV. No limiter, no normalizing, no dither." },
        Kind::Video => "The picture with the Main mix as its sound. The video's own sound is left out.",
        Kind::Aaf => "One .aaf file for Pro Tools, Media Composer, Premiere Pro and Resolve: each track's clips with their audio inside, clip gain, fades and crossfades, volume and pan, and markers. Tracks go dry: plug-ins and sends stay here.",
    }
}
pub fn tail_line(t: Tail, printed: bool) -> &'static str {
    if !printed { return "Only printed plug-ins ring on, so with Left Out every file stops at the end."; }
    match t {
        Tail::Silent => "Reverb and delay ring out after the end until they fall silent, up to 10 s. Every file gets the same tail.",
        Tail::Two => "Two seconds after the end in every file.",
        Tail::None => "Every file stops at the end; reverb and delay are cut off.",
    }
}
pub fn format_line(f: Format) -> &'static str {
    match f {
        Format::Int16 => "WAV files with triangular dither, for CD and players that need 16-bit.",
        Format::Int24 => "WAV files, no dither: for mixing and mastering.",
        Format::Float32 => "WAV files that keep anything above 0 dB.",
    }
}

/// The name the export gets when none is typed: the app's own ("Song - mix.wav", "Song - 120bpm - 48k24 - stems").
pub fn auto_name(project: &str, song: &Song, o: &ExportOpts, range: Option<(f64, f64)>) -> String {
    match o.kind {
        Kind::Aaf => project.to_string(),
        Kind::Video => video_name(project, song, &ExportOpts { name: String::new(), ..o.clone() }, range),
        _ => crate::export_job::auto_name(song, &o.job(project, None)),
    }
}

/// The file (or a stems export's folder) the export writes: the name the save panel starts with (#905).
pub fn file_name(project: &str, song: &Song, o: &ExportOpts, share_range: Option<(f64, f64)>) -> String {
    match o.kind {
        Kind::Aaf => format!("{}.aaf", if o.name.trim().is_empty() { auto_name(project, song, o, None) } else { o.name.trim().to_string() }),
        Kind::Video => video_name(project, song, o, share_range),
        _ => crate::export_job::out_name(song, &o.job(project, None)),
    }
}

/// The extension the save panel's name keeps for this kind ("" for a stems folder).
pub fn file_ext(o: &ExportOpts, name: &str) -> String {
    if o.kind == Kind::Stems { return String::new(); }
    std::path::Path::new(name).extension().map(|x| x.to_string_lossy().to_string()).unwrap_or_default()
}

/// A video's file name: the typed one or the automatic one, .mov for the editor and a cut list, .mp4 To Share.
pub fn video_name(project: &str, song: &Song, o: &ExportOpts, range: Option<(f64, f64)>) -> String {
    use editor_core::to_share as ts;
    if let Some(c) = ts::cut_of(song) { return ts::cut_name(song, project, &c, &o.name); }
    match ts::picture_of(song) {
        Ok(p) if o.for_editor => ts::editor_name(song, project, &p, &o.name),
        Ok(p) => ts::out_name(song, project, &p, &o.share(range)),
        Err(_) => format!("{project}.mov"),
    }
}

pub struct ExportSheet {
    doc: Entity<Doc>,
    pub opts: ExportOpts,
    name: Entity<TextField>,
    /// The loop's ticks, when there is a loop.
    looped: Option<(f64, f64)>,
    has_selection: bool,
    /// Bars' first and last bar (1-based), typed.
    bar_fields: (Entity<TextField>, Entity<TextField>),
    bars: (i64, i64),
    /// The Togeda app can write To Share (the Mac's AVFoundation, ffmpeg on Linux); else the sheet says where it is made.
    can_video: bool,
    /// The Range area's tallest height drawn: it keeps that room, so a shorter line (Bars' fields) doesn't make the
    /// sheet shorter and jump (Leo 2026-12-05, pick 5 of the monkey's real-project round).
    range_h: std::rc::Rc<std::cell::Cell<f32>>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<ExportEvent> for ExportSheet {}

/// The range the Export sheet starts on (#934), as in Live: Selection when time is selected, else Loop when there is
/// a loop brace, else what was recalled.
pub fn start_range(recalled: Range, looped: bool, has_selection: bool) -> Range {
    if has_selection { Range::Selection } else if looped { Range::Loop } else { recalled }
}

impl ExportSheet {
    pub fn new(doc: Entity<Doc>, looped: Option<(f64, f64)>, has_selection: bool, can_video: bool, cx: &mut Context<Self>) -> Self {
        let mut opts = ExportOpts::new(&doc.read(cx).song);
        {
            let e = &doc.read(cx).edit;
            if let Some(v) = editor_core::prefs::get_project(LAST, e.project_id(), &e.path) { opts.recall(&v, looped.is_some(), has_selection, can_video); }
        }
        opts.range = start_range(opts.range, looped.is_some(), has_selection);
        let auto = auto_name(doc.read(cx).name(), &doc.read(cx).song, &opts, None);
        // The file is named after the project to start with, ready to change (#905); the save panel asks where.
        opts.name = doc.read(cx).name().to_string();
        let start = opts.name.clone();
        let name = cx.new(|cx| { let mut f = TextField::new(auto, cx).light(); f.set_text(start, cx); f });
        // Bars starts as the whole project's bars.
        let last = ((editor_core::export::bar_at(&doc.read(cx).song, editor_core::export::song_end_tick(&doc.read(cx).song)) - 1e-9).ceil() as i64).max(1);
        let bar_field = |n: i64, cx: &mut Context<Self>| cx.new(|cx| { let mut f = TextField::number(cx).light(); f.set_text(n.to_string(), cx); f });
        let bar_fields = (bar_field(1, cx), bar_field(last, cx));
        let mut subs = vec![cx.subscribe(&name, |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Changed(s) => this.opts.name = s.clone(),
                FieldEvent::Submit(_) => this.run(cx),
                FieldEvent::Cancel => cx.emit(ExportEvent::Cancel),
            }
            cx.notify();
        })];
        for (i, f) in [bar_fields.0.clone(), bar_fields.1.clone()].into_iter().enumerate() {
            subs.push(cx.subscribe(&f, move |this: &mut Self, _, ev: &FieldEvent, cx| match ev {
                FieldEvent::Changed(t) => if let Ok(n) = t.trim().parse::<i64>() && n >= 1 {
                    if i == 0 { this.bars.0 = n } else { this.bars.1 = n }
                    let (s, e) = this.bars;
                    let span = editor_core::export::bars_span(&this.doc.read(cx).song, s, e);
                    this.set(|o| { o.range = Range::Bars; o.span = Some(span) }, cx);
                },
                FieldEvent::Submit(_) => this.run(cx),
                FieldEvent::Cancel => cx.emit(ExportEvent::Cancel),
            }));
        }
        ExportSheet { doc, opts, name, looped, has_selection, bar_fields, bars: (1, last), can_video, range_h: Default::default(), _subs: subs }
    }
    /// The loop's or the selection's ticks when the range is Loop or Selection; None for the whole project.
    fn range_ticks(&self, cx: &Context<Self>) -> Option<(f64, f64)> {
        match self.opts.range {
            Range::Song => None,
            Range::Loop => self.looped,
            Range::Selection => self.doc.read(cx).range.as_ref().map(|r| (r.s, r.e)),
            Range::Bars => self.opts.span,
        }
    }
    /// To Share's range: the loop or selection; a cut list and For the Editor are always the whole picture.
    fn video_range(&self, cx: &Context<Self>) -> Option<(f64, f64)> {
        // Bars isn't offered for a video: its Range row says Whole Picture then.
        if self.opts.for_editor || self.opts.range == Range::Bars || editor_core::to_share::cut_of(&self.doc.read(cx).song).is_some() { None } else { self.range_ticks(cx) }
    }
    /// Why Video can't run now: no encoder here, no picture, or a range outside it.
    fn video_blocked(&self, cx: &Context<Self>) -> Option<String> {
        if self.opts.kind != Kind::Video { return None; }
        video_blocked(&self.doc.read(cx).song, &self.opts, self.video_range(cx), self.can_video)
    }
    /// The choices kept for this project's next Export (each change, so closing the sheet keeps them too).
    fn keep(&self, cx: &Context<Self>) {
        let d = self.doc.read(cx);
        editor_core::prefs::set(&editor_core::prefs::project_key(LAST, d.edit.project_id(), &d.edit.path), self.opts.remembered(&d.song));
    }
    fn run(&mut self, cx: &mut Context<Self>) {
        if self.opts.kind == Kind::Stems && self.opts.tracks.is_empty() { return; }
        if self.video_blocked(cx).is_some() { return; }
        cx.emit(ExportEvent::Run(self.opts.clone(), self.file_name(cx)));
    }
    /// What the export will be called, as the sheet shows it under Files: the save panel's starting name.
    pub fn file_name(&self, cx: &Context<Self>) -> String {
        let d = self.doc.read(cx);
        file_name(d.name(), &d.song, &self.opts, self.video_range(cx))
    }
    fn set(&mut self, f: impl FnOnce(&mut ExportOpts), cx: &mut Context<Self>) {
        f(&mut self.opts);
        self.keep(cx);
        let range = if self.opts.kind == Kind::Video { self.video_range(cx) } else { self.range_ticks(cx) };
        let auto = auto_name(self.doc.read(cx).name(), &self.doc.read(cx).song, &self.opts, range);
        self.name.update(cx, |n, cx| { n.placeholder = auto.into(); cx.notify(); });
        cx.notify();
    }
    /// Video's rows, as the web dialog's: For, the picture's size (To Share), the range, the sound, the loudness target
    /// and the burn-in (To Share).
    fn video_rows(&self, mut left: gpui::Div, song: &Song, lw: f32, cx: &mut Context<Self>) -> gpui::Div {
        use editor_core::to_share as ts;
        let o = &self.opts;
        let cut = ts::cut_of(song);
        let pic = ts::picture_of(song).ok();
        let editor = o.for_editor && cut.is_none();
        let fors: &[(&'static str, &'static str)] = if cut.is_some() { &[("share", "To Share")] } else { &[("editor", "For the Editor"), ("share", "To Share")] };
        left = left.child(sheet::field_row("For", lw, self.seg("for", if editor { "editor" } else { "share" }, fors, cx, |o, v| {
            o.for_editor = v == "editor";
            editor_core::prefs::set(TO_SHARE, serde_json::Value::Bool(!o.for_editor));
        }), Some(if editor { "A .mov the editor drops into the timeline: your picture copied frame for frame, not re-encoded, with the mix as PCM." }
            else { "A smaller .mp4 that plays anywhere, for a director or client. Made on this computer." }.into())));
        if !editor {
            let line = match (&cut, &pic) {
                (Some(c), _) => format!("H.264 at {}×{}, the cut list's own size.", c.w, c.h),
                (None, Some(p)) => {
                    let (w, h) = ts::share_size(p.w, p.h, o.lines);
                    format!("H.264 at {w}×{h}{}, {:.1} Mbps. Made from your original.", if h < o.lines { ", the picture's own size" } else { "" }, (ts::bitrate(w, h, p) as f64 / 1e5).round() / 10.0)
                }
                _ => "H.264.".into(),
            };
            let small = pic.as_ref().is_some_and(|p| p.h <= 720);
            let items: &[(&'static str, &'static str)] = if cut.is_some() { &[("own", "Its Own Size")] } else if small { &[("720", "720p")] } else { &[("1080", "1080p"), ("720", "720p")] };
            let v = if cut.is_some() { "own" } else if small || o.lines == 720 { "720" } else { "1080" };
            left = left.child(sheet::field_row("Picture", lw, self.seg("lines", v, items, cx, |o, v| { if v != "own" { o.lines = if v == "720" { 720 } else { 1080 } } }), Some(line.into())));
        }
        // The range: To Share of a video takes the loop or selection, in whole frames; the rest is the whole picture.
        let tc_at = |p: &ts::Pic, f: i64| togeda_video::timecode::frames_to_tc(p.tc + f, togeda_video::timecode::Rate { fps: p.fps, df: p.df });
        if editor || cut.is_some() {
            let line = match (&cut, &pic) {
                (Some(c), _) => format!("{} from its first frame, where it starts in the project.", clock(c.dur)),
                (None, Some(p)) => format!("{} to {} ({}), from the picture's first frame, where it starts in the project. A copied picture can only be cut on a keyframe, so the editor's file is always the whole picture.",
                    tc_at(p, 0), tc_at(p, (p.dur * p.fps).round() as i64), clock(p.dur)),
                _ => String::new(),
            };
            left = left.child(sheet::field_row("Range", lw, self.seg("vrange", "picture", &[("picture", "Whole Picture")], cx, |_, _| {}), Some(line.into())));
        } else {
            let range_v = match o.range { Range::Song | Range::Bars => "song", Range::Loop => "loop", Range::Selection => "selection" };
            let mut items: Vec<(&'static str, &'static str)> = vec![("song", "Whole Picture")];
            if self.looped.is_some() { items.push(("loop", "Loop")); }
            if self.has_selection { items.push(("selection", "Selection")); }
            let line = pic.as_ref().map(|p| match ts::frames(song, p, self.video_range(cx)) {
                Some(f) => format!("{} to {} ({}){}, whole frames of the picture.", tc_at(p, f.first), tc_at(p, f.first + f.count), clock(f.count as f64 / p.fps),
                    match o.range { Range::Loop => ": the loop", Range::Selection => ": the selection", Range::Song | Range::Bars => "" }),
                None => "Nothing of the picture is in it.".into(),
            });
            left = left.child(sheet::field_row("Range", lw, self.seg("range", range_v, &items, cx, |o, v| {
                o.range = match v { "loop" => Range::Loop, "selection" => Range::Selection, _ => Range::Song };
                o.span = None;
            }), line.map(Into::into)));
        }
        left = if editor {
            left.child(sheet::field_row("Format", lw, self.seg("format", if o.format == Format::Int16 { "int16" } else { "int24" }, &[("int24", "24-bit"), ("int16", "16-bit")], cx, |o, v| {
                o.format = if v == "int16" { Format::Int16 } else { Format::Int24 };
            }), Some(format!("Stereo PCM at 48 kHz, the rate for video{}.", if o.format == Format::Int16 { ", with triangular dither" } else { ", no dither" }).into())))
        } else {
            left.child(sheet::field_row("Sound", lw, self.seg("sound", "aac", &[("aac", "AAC 256 kbps")], cx, |_, _| {}), Some("The Main mix, stereo, 48 kHz.".into())))
        };
        let tv: &'static str = match o.target { Some(-24) => "-24", Some(-23) => "-23", Some(-16) => "-16", Some(-14) => "-14", _ => "off" };
        let mut items: Vec<(&'static str, &'static str)> = vec![("off", "Off")];
        for (v, l, _) in TARGETS { items.push((match v { -24 => "-24", -23 => "-23", -16 => "-16", _ => "-14" }, l)); }
        left = left.child(sheet::field_row("Loudness", lw, self.seg("target", tv, &items, cx, |o, v| {
            o.target = v.parse().ok();
            editor_core::prefs::set(TARGET, o.target.map_or(serde_json::Value::Null, |t| t.into()));
        }), Some(match o.target {
            None => "No target; the loudness is shown after the export. Targets in LUFS: −24 ATSC A/85 (US broadcast), −23 EBU R128 (European broadcast), −16 Apple, −14 YouTube and streaming.".to_string(),
            Some(t) => format!("Measured on the export and compared with the {}. Togeda never pushes it up or limits it; if it's louder, you can turn it down and export again.", goal(t)),
        }.into())));
        if !editor && cut.is_none() {
            let ov = editor_core::picture_edit::Person::load().overlay;
            let view = cx.entity().downgrade();
            left = left.child(sheet::field_row("Timecode", lw, Checkbox::new("burn", "Burn in timecode", o.burn_in).on_toggle(move |on, _, cx| {
                view.update(cx, |this, cx| this.set(|o| o.burn_in = on, cx)).ok();
            }), Some(if o.burn_in {
                format!("White on a dark box at the {} of every frame ({}, as your timecode overlay), so reviewers can name the exact frame.", if ov.top { "top" } else { "bottom" }, ov.size.name())
            } else { "A clean picture, nothing drawn on it.".into() }.into())));
        }
        left
    }
    /// A Seg whose change runs `f` on the options.
    fn seg(&self, id: &'static str, value: &str, items: &[(&'static str, &'static str)], cx: &mut Context<Self>, f: fn(&mut ExportOpts, &str)) -> Seg {
        let view = cx.entity().downgrade();
        let mut s = Seg::new(id, value.to_string()).fill();
        for (v, l) in items { s = s.item(*v, *l); }
        s.on_change(move |v: &SharedString, _, cx: &mut App| {
            let v = v.to_string();
            view.update(cx, |this, cx| this.set(|o| f(o, &v), cx)).ok();
        })
    }
}

/// Why a video can't be made: For the Editor needs a video file in the project folder's Picture (checked when it
/// runs) and copies it whole, so a cut list has none; To Share needs the app's encoder and the range on the picture.
pub fn video_blocked(song: &Song, o: &ExportOpts, range: Option<(f64, f64)>, can_video: bool) -> Option<String> {
    use editor_core::to_share as ts;
    if ts::cut_of(song).is_some() {
        if o.for_editor { return Some("For the Editor copies a video file as it is, and a cut list has none: use To Share.".into()); }
        return (!can_video).then(|| "A cut list's video is made in the Togeda app on a Mac.".into());
    }
    if o.for_editor { return ts::picture_of(song).err(); }
    if !can_video { return Some("To Share is made in the Togeda app on a Mac.".into()); }
    ts::blocked(song, &o.share(range))
}

/// What the video will be, as the web dialog's file card: picture, sound, timecode and length.
fn video_card(song: &Song, o: &ExportOpts, range: Option<(f64, f64)>) -> gpui::Div {
    use editor_core::to_share as ts;
    let mut rows: Vec<(&'static str, gpui::AnyElement)> = vec![];
    let text = |s: String| div().child(s).into_any_element();
    let mb = |bytes: f64| if bytes >= 1e9 { format!("{:.1} GB", bytes / 1e9) } else { format!("{} MB", (bytes / 1e6).round().max(1.0)) };
    let rate = |fps: f64, df: bool| format!("{} fps{}", (fps * 1000.0).round() / 1000.0, if df { " drop frame" } else { "" });
    match (ts::cut_of(song), ts::picture_of(song)) {
        (Some(c), _) => {
            rows.push(("Picture", text(format!("H.264 · {}×{} · {} · drawn from {}", c.w, c.h, rate(c.fps, false), c.name))));
            rows.push(("Sound", text("Main · stereo · AAC 256 kbps".into())));
            rows.push(("Length", text(clock(c.dur))));
        }
        (None, Ok(p)) if o.for_editor => {
            rows.push(("Picture", text(format!("{} · {}×{} · {}, copied as is", p.name, p.w, p.h, rate(p.fps, p.df)))));
            rows.push(("Sound", text(format!("Main · stereo · 48 kHz {}-bit PCM", if o.format == Format::Int16 { 16 } else { 24 }))));
            rows.push(("Timecode", text(togeda_video::timecode::frames_to_tc(p.tc, togeda_video::timecode::Rate { fps: p.fps, df: p.df }))));
            let pcm = p.dur * 48000.0 * 2.0 * if o.format == Format::Int16 { 2.0 } else { 3.0 };
            rows.push(("Length", text(format!("{}{}", clock(p.dur), if p.size > 0.0 { format!(" · about {}", mb(p.size + pcm)) } else { String::new() }))));
        }
        (None, Ok(p)) => {
            let (w, h) = ts::share_size(p.w, p.h, o.lines);
            let bits = ts::bitrate(w, h, &p);
            rows.push(("Picture", text(format!("H.264 · {w}×{h} · {} · {:.1} Mbps", rate(p.fps, p.df), (bits as f64 / 1e5).round() / 10.0))));
            rows.push(("Sound", text("Main · stereo · AAC 256 kbps".into())));
            let f = ts::frames(song, &p, range);
            let tc = |n: i64| togeda_video::timecode::frames_to_tc(p.tc + n, togeda_video::timecode::Rate { fps: p.fps, df: p.df });
            rows.push(("Timecode", match f {
                Some(f) if o.burn_in => div().child(div().px(theme::sp(1.5)).bg(theme::c(theme::ON_PICTURE)).text_color(theme::c(theme::WHITE)).child(tc(f.first))).into_any_element(),
                Some(f) => text(format!("{}, not drawn on the picture", tc(f.first))),
                None => text("–".into()),
            }));
            let secs = f.map_or(0.0, |f| f.count as f64 / p.fps);
            rows.push(("Length", text(format!("{} · about {}", clock(secs), mb((bits + ts::SHARE_AUDIO) as f64 / 8.0 * secs)))));
        }
        _ => {}
    }
    let mut grid = div().flex().flex_col().gap(theme::sp(1.)).px(theme::sp(2.)).py(theme::sp(1.5)).mt(theme::sp(0.5)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_2)).text_size(px(theme::T_XS)); // P-g: a fill-1 row as the files'
    for (k, v) in rows {
        grid = grid.child(div().flex().gap(theme::sp(2.)).child(div().w(px(theme::P_LABEL)).flex_none().text_color(theme::c(theme::FG_2)).child(k)).child(div().flex_1().min_w_0().child(v)));
    }
    grid
}

/// "1:05" or "1:02:05", as the web's clock.
fn clock(secs: f64) -> String {
    let s = secs.max(0.0).round() as i64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

impl Render for ExportSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let o = self.opts.clone();
        let song = self.doc.read(cx).song.clone();
        let project_name = self.doc.read(cx).name().to_string();
        let selected_track = self.doc.read(cx).selected_track.clone();
        let fx = song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter()).any(|t| !t.fx.is_empty());
        let as_file = matches!(o.kind, Kind::Aaf);
        let stems = o.kind == Kind::Stems;
        let video = o.kind == Kind::Video;
        let blocked = self.video_blocked(cx);
        let share_range = self.video_range(cx);
        let lw = 64.0;
        let kind_v = match o.kind { Kind::Stems => "stems", Kind::Mix => "mix", Kind::Aaf => "aaf", Kind::Video => "video" };
        let mut left = div().flex().flex_col().gap(theme::sp(2.)).flex_1().min_w_0();
        let has_pic = song.picture.video.is_some();
        let kinds: &[(&'static str, &'static str)] = if has_pic { &[("stems", "Stems"), ("mix", "Mix"), ("video", "Video"), ("aaf", "AAF")] }
            else { &[("stems", "Stems"), ("mix", "Mix"), ("aaf", "AAF")] };
        left = left.child(sheet::field_row("Export", lw,
            self.seg("kind", kind_v, kinds, cx, |o, v| {
                o.kind = match v { "mix" => Kind::Mix, "aaf" => Kind::Aaf, "video" => Kind::Video, _ => Kind::Stems };
            }),
            Some(kind_line(o.kind, o.format).into())));
        if video { left = self.video_rows(left, &song, lw, cx); }
        // Why the video can't be made now (a short line in the warning color).
        if let Some(why) = blocked.clone() {
            left = left.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::WARNING)).child(why));
        }
        if !as_file && !video {
            // Whole Project, Loop, Selection, Bars as the web's: the ones that can't be picked now grey, and a line
            // that says what goes out, how long, and why one is grey.
            let range_v = match o.range { Range::Song => "song", Range::Loop => "loop", Range::Selection => "selection", Range::Bars => "bars" };
            let (looped, bars) = (self.looped, editor_core::export::bars_span(&song, self.bars.0, self.bars.1));
            let view = cx.entity().downgrade();
            let seg = Seg::new("range", range_v).fill() // as tall as the sheet's other choices (review, comment 11)
                .item("song", "Whole Project")
                .item_off("loop", "Loop", looped.is_none())
                .item_off("selection", "Selection", !self.has_selection)
                .item("bars", "Bars")
                .on_change(move |v: &SharedString, _, cx: &mut App| {
                    let v = v.to_string();
                    view.update(cx, |this, cx| this.set(|o| {
                        o.range = match v.as_str() { "loop" => Range::Loop, "selection" => Range::Selection, "bars" => Range::Bars, _ => Range::Song };
                        o.span = match o.range { Range::Loop => looped, Range::Bars => Some(bars), _ => None };
                    }, cx)).ok();
                });
            let span = match o.range { Range::Selection => self.doc.read(cx).range.as_ref().map(|r| (r.s, r.e)), Range::Loop => looped, _ => o.span };
            let line = editor_core::export::range_line(&song, range_v, span, looped.is_some(), self.has_selection);
            let keep = self.range_h.clone();
            let measure = gpui::canvas(move |b, _, _| { let h = f32::from(b.size.height); if h > keep.get() + 0.5 { keep.set(h); } }, |_, _, _, _| ())
                .absolute().top_0().left_0().size_full();
            let mut area = div().relative().flex().flex_col().gap(theme::sp(2.)).min_h(px(self.range_h.get())).child(measure)
                .child(sheet::field_row("Range", lw, seg, (o.range != Range::Bars).then_some(line.clone())));
            if o.range == Range::Bars {
                area = area.child(div().pl(px(lw + 10.)).flex().items_center().gap(theme::sp(1.5)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                    .child("Bars").child(div().w(px(theme::P_NUM)).child(self.bar_fields.0.clone()))
                    .child("to").child(div().w(px(theme::P_NUM)).child(self.bar_fields.1.clone()))
                    .child(line));
            }
            left = left.child(area);
            if fx && !video {
                let tail_v = match o.tail { Tail::None => "none", Tail::Two => "2s", Tail::Silent => "silent" };
                left = left.child(sheet::field_row("Tail", lw, self.seg("tail", tail_v, &[("none", "None"), ("2s", "2 s"), ("silent", "Until Silent")], cx, |o, v| {
                    o.tail = match v { "none" => Tail::None, "2s" => Tail::Two, _ => Tail::Silent };
                }), Some(tail_line(o.tail, o.printed).into())));
            }
        }
        if stems {
            left = left.child(sheet::field_row("Stems", lw, self.seg("mode", if o.for_mixing { "mixing" } else { "heard" }, &[("mixing", "For Mixing"), ("heard", "As Heard")], cx, |o, v| {
                o.for_mixing = v == "mixing";
            }), Some(if o.for_mixing { "Pre-fader and pre-pan at unity gain, for the engineer. Mono tracks stay mono." } else { "Post-fader and post-pan, always stereo: the stems add up to the mix." }.into())));
        }
        if !as_file && fx {
            left = left.child(sheet::field_row("Plug-ins", lw, self.seg("plugins", if o.printed { "printed" } else { "off" }, &[("printed", "Printed"), ("off", "Left Out")], cx, |o, v| {
                o.printed = v == "printed";
            }), Some(if o.printed { "Through the Togeda app first, as fast as the plug-ins go." } else { "Every file is dry, as if the plug-ins were off." }.into())));
        }
        let fmt_v = match o.format { Format::Int24 => "int24", Format::Int16 => "int16", Format::Float32 => "float32" };
        let fmt_items: &[(&'static str, &'static str)] = match o.kind {
            Kind::Aaf => &[("int24", "24-bit WAV")],
            _ => &[("int24", "24-bit"), ("int16", "16-bit"), ("float32", "32-bit Float")],
        };
        if !video { left = left.child(sheet::field_row("Format", lw, self.seg("format", fmt_v, fmt_items, cx, |o, v| {
            o.format = match v { "int16" => Format::Int16, "float32" => Format::Float32, _ => Format::Int24 };
        }), Some(match o.kind {
            Kind::Aaf => "48 kHz, the project rate, a mono file per channel inside the .aaf, as Pro Tools keeps them.".to_string(),
            _ => format_line(o.format).to_string(),
        }))); }
        if !as_file && !video {
            let v = match o.rate { 44100 => "44100", 88200 => "88200", 96000 => "96000", _ => "48000" };
            let engine = crate::audio::saved_rate();
            let line = if o.rate == engine { "The engine rate, no resampling.".to_string() } else {
                format!("Resampled from the engine's {}.", crate::audio::khz(engine as f64))
            };
            left = left.child(sheet::field_row("Rate", lw, self.seg("rate", v, &[("44100", "44.1 kHz"), ("48000", "48 kHz"), ("88200", "88.2 kHz"), ("96000", "96 kHz")], cx, |o, v| {
                o.rate = v.parse().unwrap_or(48000);
            }), Some(line.into())));
            let view = cx.entity().downgrade();
            left = left.child(sheet::field_row("Copy", lw, Checkbox::new("m4a", "M4A of the mix (AAC 256 kbps)", o.m4a).on_toggle(move |on, _, cx| {
                view.update(cx, |this, cx| this.set(|o| o.m4a = on, cx)).ok();
            }), Some(if stems { "A small file for listening on a phone, in the folder as 00 Reference Mix.m4a." } else { "A small file for listening on a phone, saved next to the WAV." }.into())));
        }

        // Right: the file name and the files.
        // The tracks that get a stem in this mode (As Heard leaves out one inside a group's or another track's stem,
        // For Mixing one others play into with no clips of its own), named as the export writes them.
        let named = crate::export_job::stem_files(&song, !o.for_mixing);
        let all: Vec<(String, String)> = named.iter().filter_map(|(id, _)| song.tracks.iter().chain(song.returns.iter()).find(|t| &t.id == id).map(|t| (id.clone(), t.name.clone()))).collect();
        let file_names: std::collections::HashMap<String, String> = named.into_iter().collect();
        let picked = all.iter().filter(|(id, _)| o.tracks.contains(id)).count();
        let out_name = file_name(&project_name, &song, &o, share_range);
        // A track's plug-ins as the web's plugLine: printed, or "Left out: …"; bypassed ones named as off.
        let printing = o.printed;
        let list = |v: &[&str]| match v.len() { 0 => String::new(), 1 => v[0].to_string(), n => format!("{} and {}", v[..n - 1].join(", "), v[n - 1]) };
        let plug_line = |t: &project::types::Track| -> String {
            let live: Vec<&str> = t.fx.iter().filter(|s| !s.bypass).map(|s| s.name.as_str()).collect();
            let off: Vec<&str> = t.fx.iter().filter(|s| s.bypass).map(|s| s.name.as_str()).collect();
            if live.is_empty() {
                return if off.is_empty() { "No plug-ins".into() } else { format!("{} {} off", list(&off), if off.len() > 1 { "are" } else { "is" }) };
            }
            let l = list(&live);
            (if printing { l } else { format!("Left out: {l}") }) + &if off.is_empty() { String::new() } else { format!(" ({} off)", list(&off)) }
        };
        let main_line = match &song.main {
            Some(m) if m.fx.iter().any(|s| !s.bypass) => format!("Main: {}", plug_line(m)),
            _ => "Main: no plug-ins".to_string(),
        };
        let any_fx = song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter()).any(|t| !t.fx.is_empty());
        // A file row as a stem's: the same height, and among the stems its name stands where theirs do, past the
        // checkbox column (sasa's bold themes review, comment 11: the Reference Mix sat out of line with the stems).
        let file_row = |name: String, meta: String, line: Option<String>| {
            let lead = theme::sp(if stems { 6. } else { 0. });
            div().flex().flex_col().px(theme::sp(2.)).py(theme::sp(0.5)).mt(theme::sp(0.5)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_2))
                .child(div().flex().items_center().gap(theme::sp(2.))
                    .child(crate::targets::mark(div().id("file-name").flex_1().min_w_0().pl(lead).text_size(px(theme::T_XS)), "Reference Mix name", "words").child(name))
                    .child(div().flex_none().whitespace_nowrap().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(meta)))
                .when_some(line, |d, l| d.child(div().pl(lead).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(l)))
        };
        // Lighter panels P-g (Leo 2026-12-03): no dark well; each file a fill-1 row, 2 px apart with no line, as H6's
        // plug-in rows (was lines of fill-1 between them in the page's dark).
        let mut files = div().id("export-files").flex().flex_col().max_h(theme::sp(67.)).overflow_y_scroll();
        if stems {
            let (v1, v2, v3) = (cx.entity().downgrade(), cx.entity().downgrade(), cx.entity().downgrade());
            let ids: Vec<String> = all.iter().map(|(id, _)| id.clone()).collect();
            let sel = selected_track.clone();
            files = files
                .child(
                    div().flex().items_center().justify_between().h(theme::sp(6.)).px(theme::sp(2.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
                        .child(format!("{picked} of {} tracks", all.len()))
                        .child(div().flex().gap(theme::sp(1.))
                            .child(Push::new("all", "All").text().on_click({ let ids = ids.clone(); move |_, _, cx| { let ids = ids.clone(); v1.update(cx, |t, cx| t.set(|o| o.tracks = ids, cx)).ok(); } }))
                            .child(Push::new("none", "None").text().on_click(move |_, _, cx| { v2.update(cx, |t, cx| t.set(|o| o.tracks.clear(), cx)).ok(); }))
                            .child(Push::new("sel", "Selected Tracks").text().disabled(sel.is_none()).on_click(move |_, _, cx| {
                                let s = sel.clone();
                                v3.update(cx, |t, cx| t.set(|o| o.tracks = s.into_iter().collect(), cx)).ok();
                            }))),
                )
                .child(file_row("00 Reference Mix.wav".into(), "Stereo".into(), printing.then(|| main_line.clone())));
            for (i, (id, name)) in all.iter().enumerate() {
                let on = o.tracks.contains(id);
                let view = cx.entity().downgrade();
                let id2 = id.clone();
                let t = song.tracks.iter().chain(song.returns.iter()).find(|t| &t.id == id);
                // Mono only for a mixing stem of mono audio with nothing printed on it, as the web's stemCh.
                // A clip's `ch` is the one channel it plays; a whole file's channels aren't known here (counted stereo).
                let mono = t.is_some_and(|t| editor_core::session_info::stem_mono(&song, id, o.for_mixing, printing && t.fx.iter().any(|s| !s.bypass), &|_| None));
                let meta = [t.is_some_and(|t| t.kind == "return").then_some("Return"), t.is_some_and(|t| t.mute).then_some("Muted"),
                    (on || t.is_some_and(|t| !t.mute)).then_some(if mono { "Mono" } else { "Stereo" })]
                    .into_iter().flatten().collect::<Vec<_>>().join(" · ");
                let line = if any_fx { t.map(|t| plug_line(t)) } else { None };
                files = files.child(
                    div().flex().flex_col().px(theme::sp(2.)).py(theme::sp(0.5)).mt(theme::sp(0.5)).rounded(px(theme::R1)).bg(theme::c(theme::FILL_2)).child(
                    div().flex().items_center().gap(theme::sp(2.))
                        .child(div().flex_1().min_w_0().child(Checkbox::new(("stem", i), file_names.get(id).cloned().unwrap_or_else(|| format!("{:02} {name}.wav", i + 1)), on).on_toggle(move |v, _, cx| {
                            let id = id2.clone();
                            view.update(cx, |t, cx| t.set(|o| { if v { if !o.tracks.contains(&id) { o.tracks.push(id) } } else { o.tracks.retain(|x| x != &id) } }, cx)).ok();
                        })))
                        .child(div().flex_none().whitespace_nowrap().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(meta)))
                    .when_some(line, |d, l| d.child(div().pl(theme::sp(6.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(l))),
                );
            }
        } else {
            let line = match o.kind {
                Kind::Mix => Some(if printing { format!("Every track's plug-ins; {main_line}") } else { "Plug-ins left out".into() }),
                Kind::Aaf => Some("Every track's clips and audio, fades, clip gain, volume and pan".into()),
                Kind::Video => Some(if printing { format!("Every track's plug-ins; {main_line}") } else { "Plug-ins left out".into() }),
                Kind::Stems => None,
            };
            let meta = match o.kind {
                Kind::Mix => "Stereo".to_string(),
                Kind::Aaf => "AAF".to_string(),
                Kind::Video => if o.for_editor && editor_core::to_share::cut_of(&song).is_none() { "QuickTime".into() } else { "H.264".into() },
                Kind::Stems => String::new(),
            };
            files = files.child(file_row(out_name.clone(), meta, line));
            if video { files = files.child(video_card(&song, &o, share_range)); }
        }
        let right = div().flex().flex_col().gap(theme::sp(1.5)).flex_1().min_w_0()
            .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("File name"))
            .child(self.name.clone())
            .child(files.scroll_bar(format!("export-files-{}", cx.entity_id())))
            .when(stems, |d| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(if song.notes.trim().is_empty() {
                "Notes for the engineer go in the Notes tab in Comments; Session info.txt includes them."
            } else { "Session info.txt includes the project's Notes (the Notes tab in Comments)." })));

        let n_files = if stems { picked + 1 } else { 1 } + usize::from(o.m4a && !as_file && !video);
        let _ = share_range;
        let can_go = !(stems && o.tracks.is_empty()) && blocked.is_none();
        sheet::sheet("Export", theme::P_SHEET_LG,
            div().flex().flex_col().gap(theme::sp(3.))
                .child(div().flex().gap(theme::sp(3.)).child(left).child(right))
                .child(
                    div().flex().items_center().gap(theme::sp(2.))
                        .child(div().flex_1())
                        .child(Push::new("cancel", "Cancel").on_click(cx.listener(|_, _, _, cx| cx.emit(ExportEvent::Cancel))))
                        .child(Push::new("go", if as_file { "Export".to_string() } else { format!("Export {n_files} File{}", if n_files == 1 { "" } else { "s" }) }).tone(Tone::Main).disabled(!can_go).on_click(cx.listener(|this, _, _, cx| this.run(cx)))),
                ),
        )
    }
}

/// The export while the app renders it, then how it ended (the web dialog's progress and done steps).
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Running(f64),
    Done { line: String, token: Option<String> },
    /// A 16 or 24-bit file would clip: the title, a line per file and what the answers do (the files wait in Bounced
    /// Files until Export Clipped keeps them; the other two answers make them again).
    Clipped { title: String, lines: Vec<String>, note: String, float: bool },
    Measured(Vec<(&'static str, String)>),
    /// A video made: where it went, its loudness, the line against the target and, when it's louder, by how much (Turn
    /// Down and Export Again lowers the mix by exactly that, held in ExportStatus).
    Video { line: String, rows: Vec<(&'static str, String)>, verdict: Option<String>, over: Option<f64>, token: Option<String> },
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum StatusEvent { Cancel, Close, Reveal(String), KeepClipped, TurnDown, Float }

/// An export (or Measure Loudness, `measure`) the app is making: its progress and how it ended.
pub struct ExportStatus {
    pub status: Status,
    /// A clipping export waiting for its answer: what was asked, the job and what the app wrote.
    pub held: Option<(ExportOpts, crate::export_job::Job, crate::export_job::Done, Vec<String>)>,
    measure: bool,
    focus: gpui::FocusHandle,
}
impl EventEmitter<StatusEvent> for ExportStatus {}

impl ExportStatus {
    pub fn new(measure: bool, cx: &mut Context<Self>) -> Self { ExportStatus { status: Status::Running(0.0), held: None, measure, focus: cx.focus_handle() } }
    pub fn focus_handle(&self) -> &gpui::FocusHandle { &self.focus }
    pub fn set(&mut self, s: Status, cx: &mut Context<Self>) { if self.status != s { self.status = s; cx.notify(); } }
}

impl Render for ExportStatus {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let foot = div().flex().justify_end().gap(theme::sp(2.));
        let body = match self.status.clone() {
            Status::Running(p) => div().flex().flex_col().gap(theme::sp(2.5))
                .child(div().text_color(theme::c(theme::FG_2)).child(format!("{} in the Togeda app: {:.0}%", if self.measure { "Measuring" } else { "Rendering" }, p * 100.0)))
                .child(div().h(px(theme::LINE_W * 2.)).w_full().bg(theme::c(theme::FILL_2))
                    .child(div().h_full().w(gpui::relative(p.clamp(0.0, 1.0) as f32)).bg(theme::c(theme::ACCENT))))
                .child(foot.child(Push::new("cancel", "Cancel").on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::Cancel))))),
            Status::Done { line, token } => div().flex().flex_col().gap(theme::sp(2.5))
                .child(div().child(line))
                .child(foot
                    .when_some(token, |d, t| d.child(Push::new("reveal", crate::kit::menu::os_words("Show in Finder".into())).on_click(cx.listener(move |_, _, _, cx| cx.emit(StatusEvent::Reveal(t.clone()))))))
                    .child(Push::new("done", "Done").tone(Tone::Main).on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::Close))))),
            Status::Clipped { title, lines, note, float } => div().flex().flex_col().gap(theme::sp(2.5))
                .child(div().flex().flex_col().gap(theme::sp(1.)).text_color(theme::c(theme::WARNING))
                    .child(div().font_weight(gpui::FontWeight::NORMAL).child(title))
                    .children(lines.into_iter().map(|l| div().child(l))))
                .child(div().text_color(theme::c(theme::FG_2)).child(note))
                .child(foot.flex_wrap()
                    .child(Push::new("keep-clipped", "Export Clipped").on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::KeepClipped))))
                    .child(Push::new("turn-down", "Turn Down and Export").on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::TurnDown))))
                    .when(float, |d| d.child(Push::new("float", "Export as 32-bit Float").tone(Tone::Main).on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::Float)))))),
            Status::Measured(rows) => div().flex().flex_col().gap(theme::sp(2.5))
                .child(div().flex().flex_col().gap(theme::sp(1.)).children(rows.into_iter().map(|(k, v)| div().flex().gap(theme::sp(3.))
                    .child(div().w(px(theme::P_LABEL_LG)).flex_none().text_color(theme::c(theme::FG_2)).child(k)).child(v))))
                .child(foot.child(Push::new("done", "Done").tone(Tone::Main).on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::Close))))),
            Status::Video { line, rows, verdict, over, token } => div().flex().flex_col().gap(theme::sp(2.5))
                .child(div().child(line))
                .child(div().flex().flex_col().gap(theme::sp(1.)).children(rows.into_iter().map(|(k, v)| div().flex().gap(theme::sp(3.))
                    .child(div().w(px(theme::P_LABEL_LG)).flex_none().text_color(theme::c(theme::FG_2)).child(k)).child(v))))
                .when_some(verdict, |d, v| d.child(div().text_color(theme::c(if over.is_some() { theme::WARNING } else { theme::FG_2 })).child(v)))
                .child(foot.flex_wrap()
                    .when_some(over, |d, x| d.child(Push::new("target", format!("Turn Down {x:.1} dB and Export Again")).on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::TurnDown)))))
                    .when_some(token, |d, t| d.child(Push::new("reveal", crate::kit::menu::os_words("Show in Finder".into())).on_click(cx.listener(move |_, _, _, cx| cx.emit(StatusEvent::Reveal(t.clone()))))))
                    .child(Push::new("done", "Done").tone(Tone::Main).on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::Close))))),
            Status::Failed(why) => div().flex().flex_col().gap(theme::sp(2.5))
                .child(div().text_color(theme::c(theme::WARNING)).child(why))
                .child(foot.child(Push::new("done", "Done").tone(Tone::Main).on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::Close))))),
        };
        let title = match (&self.status, self.measure) {
            (Status::Running(_), false) => "Exporting",
            (Status::Running(_), true) => "Measuring Loudness",
            (Status::Failed(_), false) => "Export Stopped",
            (Status::Failed(_), true) => "Measure Stopped",
            (Status::Done { .. } | Status::Video { .. }, _) => "Exported",
            (Status::Clipped { .. }, _) => "Export Would Clip",
            (Status::Measured(_), _) => "Loudness",
        };
        div().size_full().track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| if ev.keystroke.key == "escape" {
                cx.emit(if matches!(this.status, Status::Running(_)) { StatusEvent::Cancel } else { StatusEvent::Close })
            }))
            .child(sheet::sheet(title, theme::P_SHEET, body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_lines() {
        assert!(kind_line(Kind::Mix, Format::Int16).contains("dithered"));
        assert!(tail_line(Tail::Silent, false).contains("Left Out"));
    }

    /// #905: the file name starts as the project's (typed in, ready to change, not a grey hint), and that is the name
    /// the save panel starts with: "<project>.wav" for a mix, the folder "<project>" for stems.
    #[gpui::test]
    fn the_file_name_starts_as_the_projects(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
        cx.update(|cx| crate::kit::init(cx));
        let doc = cx.new(|_| crate::panels::Doc::open(&file, "t").unwrap());
        let sheet = cx.new(|cx| ExportSheet::new(doc.clone(), None, false, false, cx));
        sheet.update(cx, |s, cx| {
            assert_eq!(s.opts.name, "Night Drive");
            assert_eq!(s.name.read(cx).text(), "Night Drive", "typed in the field");
            s.opts.kind = Kind::Mix;
            assert_eq!(s.file_name(cx), "Night Drive.wav");
            assert_eq!(file_ext(&s.opts, &s.file_name(cx)), "wav");
            s.opts.kind = Kind::Stems;
            assert_eq!(s.file_name(cx), "Night Drive");
            assert_eq!(file_ext(&s.opts, &s.file_name(cx)), "");
            s.opts.kind = Kind::Aaf;
            assert_eq!(s.file_name(cx), "Night Drive.aaf");
        });
    }

    #[test]
    fn choices_come_back_next_time() {
        let dir = tempfile::tempdir().unwrap();
        let file = editor_core::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        let song = editor_core::edit::EditDoc::open(&file, "t").unwrap().song();
        let fresh = ExportOpts::new(&song);
        assert!(fresh.tracks.len() >= 2, "the demo has tracks");
        let mut o = fresh.clone();
        o.kind = Kind::Mix;
        o.tail = Tail::None;
        o.range = Range::Loop;
        o.format = Format::Int16;
        o.rate = 44100;
        o.m4a = true;
        o.for_mixing = false;
        let left_out = o.tracks.remove(0);
        let kept = o.remembered(&song);
        // Through the prefs file's JSON and back.
        let kept: serde_json::Value = serde_json::from_str(&kept.to_string()).unwrap();
        let mut back = ExportOpts::new(&song);
        back.recall(&kept, true, false, false);
        assert_eq!((back.kind, back.tail, back.range, back.format, back.rate, back.m4a, back.for_mixing), (Kind::Mix, Tail::None, Range::Loop, Format::Int16, 44100, true, false));
        assert!(!back.tracks.contains(&left_out) && back.tracks.len() == fresh.tracks.len() - 1);
        // A Loop with no loop now, Video with no picture: the sheet's own start.
        let mut v = kept.clone();
        v["kind"] = "video".into();
        let mut none = ExportOpts::new(&song);
        none.recall(&v, false, false, false);
        assert_eq!((none.kind, none.range), (Kind::Stems, Range::Song));
        // Every track left out: the stems keep them all (an export needs one).
        let mut all_off = kept.clone();
        all_off["off"] = serde_json::Value::Array(fresh.tracks.iter().map(|t| t.clone().into()).collect());
        let mut a = ExportOpts::new(&song);
        a.recall(&all_off, true, true, true);
        assert_eq!(a.tracks, fresh.tracks);
    }

    #[test]
    fn start_range_follows_selection_then_loop() {
        assert_eq!(start_range(Range::Song, true, true), Range::Selection);
        assert_eq!(start_range(Range::Song, false, true), Range::Selection);
        assert_eq!(start_range(Range::Song, true, false), Range::Loop);
        assert_eq!(start_range(Range::Song, false, false), Range::Song);
        assert_eq!(start_range(Range::Bars, false, false), Range::Bars);
    }
}
