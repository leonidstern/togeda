//! The Export sheet (web arrange/ui/ExportDialog.tsx, design B after the mix engineer review): what to export, the
//! range, the tail, stems for mixing or as heard, plug-ins printed or left out, format, rate and an M4A copy on the
//! left, each with one grey line saying what it does; the file name and the files on the right (stems: a tick per
//! track, All, None, Selected Tracks); the summary and Export at the foot. Export hands the options to the root
//! view, which asks the Togeda app to render (the app writes into the project's Bounced Files).
//! After the app renders, a file that would clip in 16 or 24-bit asks first (Export Clipped, Turn Down and Export,
//! Export as 32-bit Float); a stems folder gets Session info.txt (editor_core session_info) with the project's Notes,
//! and the mix can go into Project Audio. Quick copies are asked before it runs (panels/quickwait.rs).
//! Video is To Share (editor_core to_share): a smaller .mp4 of the project's picture with the mix as its sound, made by
//! the Togeda app with AVFoundation on a Mac from the original in the project folder's Picture, with the timecode
//! burned in as the picture's overlay (bottom, medium), into Bounced Files; elsewhere the sheet says it is made in the
//! Mac app. Not yet here: For the Editor (the picture copied as it is).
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
    /// Add the mix to Project Audio once it's made (remembered per person, as the web's saved options).
    pub add_mix: bool,
    /// To Share (Kind::Video): 1080 or 720 lines, and the timecode burned into every frame.
    pub lines: u32,
    pub burn_in: bool,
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
        editor_core::to_share::Opts { lines: self.lines, burn_in: self.burn_in, range, name: self.name.clone() }
    }
    pub fn new(song: &Song) -> Self {
        ExportOpts {
            kind: Kind::Stems, range: Range::Song, span: None, tail: Tail::Silent, for_mixing: true, printed: true, format: Format::Int24,
            rate: 48000, m4a: false, name: String::new(), tracks: stem_tracks(song).into_iter().map(|(id, _)| id).collect(),
            add_mix: editor_core::prefs::get_bool(ADD_MIX).unwrap_or(false), gain_db: vec![], lines: 1080, burn_in: true,
        }
    }
}

/// The per-person setting behind Add the mix to Project Audio.
pub const ADD_MIX: &str = "export.addMix";

#[derive(Clone, Debug, PartialEq)]
pub enum ExportEvent { Run(ExportOpts), Cancel }

/// Tracks that can have a stem: audio and MIDI tracks and returns, not groups, VCAs or inactive ones.
pub fn stem_tracks(song: &Song) -> Vec<(String, String)> {
    song.tracks.iter().chain(song.returns.iter()).filter(|t| !t.vca && !t.off).map(|t| (t.id.clone(), t.name.clone())).collect()
}

/// The line under each choice: what it does (the web dialog's words).
pub fn kind_line(k: Kind, format: Format) -> &'static str {
    match k {
        Kind::Stems => "A folder in Bounced Files: a WAV per track, all the same length, plus the reference mix.",
        Kind::Mix => if format == Format::Int16 { "One stereo WAV. No limiter, no normalizing; 16-bit is dithered." } else { "One stereo WAV. No limiter, no normalizing, no dither." },
        Kind::Video => "A smaller .mp4 of the picture with the mix as its sound, for a director or client.",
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
        Kind::Video => match editor_core::to_share::picture_of(song) {
            Ok(p) => editor_core::to_share::out_name(song, project, &p, &editor_core::to_share::Opts { name: String::new(), ..o.share(range) }),
            Err(_) => format!("{project}.mp4"),
        },
        _ => crate::export_job::auto_name(song, &o.job(project, None)),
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
    /// The Togeda app can write To Share (the Mac's AVFoundation); else the sheet says where it is made.
    can_video: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<ExportEvent> for ExportSheet {}

impl ExportSheet {
    pub fn new(doc: Entity<Doc>, looped: Option<(f64, f64)>, has_selection: bool, can_video: bool, cx: &mut Context<Self>) -> Self {
        let opts = ExportOpts::new(&doc.read(cx).song);
        let auto = auto_name(doc.read(cx).name(), &doc.read(cx).song, &opts, None);
        let name = cx.new(|cx| TextField::new(auto, cx));
        // Bars starts as the whole project's bars.
        let last = ((editor_core::export::bar_at(&doc.read(cx).song, editor_core::export::song_end_tick(&doc.read(cx).song)) - 1e-9).ceil() as i64).max(1);
        let bar_field = |n: i64, cx: &mut Context<Self>| cx.new(|cx| { let mut f = TextField::new("", cx); f.set_text(n.to_string(), cx); f });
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
        ExportSheet { doc, opts, name, looped, has_selection, bar_fields, bars: (1, last), can_video, _subs: subs }
    }
    /// The selection's ticks when the range is Selection (To Share's frames and file name follow it).
    fn range_ticks(&self, cx: &Context<Self>) -> Option<(f64, f64)> {
        if self.opts.range != Range::Selection { return None; }
        self.doc.read(cx).range.as_ref().map(|r| (r.s, r.e))
    }
    /// Why Video can't run now: no encoder here, no picture, or a range outside it.
    fn video_blocked(&self, cx: &Context<Self>) -> Option<String> {
        if self.opts.kind != Kind::Video { return None; }
        if !self.can_video { return Some("To Share is made in the Togeda app on a Mac.".into()); }
        editor_core::to_share::blocked(&self.doc.read(cx).song, &self.opts.share(self.range_ticks(cx)))
    }
    fn run(&mut self, cx: &mut Context<Self>) {
        if self.opts.kind == Kind::Stems && self.opts.tracks.is_empty() { return; }
        if self.video_blocked(cx).is_some() { return; }
        cx.emit(ExportEvent::Run(self.opts.clone()));
    }
    fn set(&mut self, f: impl FnOnce(&mut ExportOpts), cx: &mut Context<Self>) {
        f(&mut self.opts);
        let auto = auto_name(self.doc.read(cx).name(), &self.doc.read(cx).song, &self.opts, self.range_ticks(cx));
        self.name.update(cx, |n, cx| { n.placeholder = auto.into(); cx.notify(); });
        cx.notify();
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
        let share_range = self.range_ticks(cx);
        let lw = 64.0;
        let kind_v = match o.kind { Kind::Stems => "stems", Kind::Mix => "mix", Kind::Aaf => "aaf", Kind::Video => "video" };
        let mut left = div().flex().flex_col().gap(theme::sp(2.)).flex_1().min_w_0();
        left = left.child(sheet::field_row("Export", lw,
            self.seg("kind", kind_v, &[("stems", "Stems"), ("mix", "Mix"), ("aaf", "AAF"), ("video", "Video")], cx, |o, v| {
                o.kind = match v { "mix" => Kind::Mix, "aaf" => Kind::Aaf, "video" => Kind::Video, _ => Kind::Stems };
            }),
            Some(if video { editor_core::to_share::line(&song, &o.share(share_range)) } else { kind_line(o.kind, o.format).into() }.into())));
        // Why To Share can't be made now (a short line in the warning color).
        if let Some(why) = blocked.clone() {
            left = left.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::WARNING)).child(why));
        }
        if !as_file {
            // Whole Project, Loop, Selection, Bars as the web's: the ones that can't be picked now grey, and a line
            // that says what goes out, how long, and why one is grey.
            let range_v = match o.range { Range::Song => "song", Range::Loop => "loop", Range::Selection => "selection", Range::Bars => "bars" };
            let (looped, bars) = (self.looped, editor_core::export::bars_span(&song, self.bars.0, self.bars.1));
            let view = cx.entity().downgrade();
            let seg = Seg::new("range", range_v).fill().small()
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
            let span = match o.range { Range::Selection => self.doc.read(cx).range.as_ref().map(|r| (r.s, r.e)), _ => o.span };
            let line = editor_core::export::range_line(&song, range_v, span, looped.is_some(), self.has_selection);
            left = left.child(sheet::field_row("Range", lw, seg, (o.range != Range::Bars).then_some(line.clone())));
            if o.range == Range::Bars {
                left = left.child(div().pl(px(lw + 10.)).flex().items_center().gap(theme::sp(1.5)).text_size(px(theme::T_SM)).text_color(theme::c(theme::FG_2))
                    .child("Bars").child(div().w(theme::sp(14.)).child(self.bar_fields.0.clone()))
                    .child("to").child(div().w(theme::sp(14.)).child(self.bar_fields.1.clone()))
                    .child(line));
            }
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
        if video {
            left = left.child(sheet::field_row("Size", lw, self.seg("lines", if o.lines == 720 { "720" } else { "1080" }, &[("1080", "1080 lines"), ("720", "720 lines")], cx, |o, v| {
                o.lines = if v == "720" { 720 } else { 1080 };
            }), Some("Never more than the original has. The sound is the Main mix, stereo, AAC 256 kbps.".into())));
            let view = cx.entity().downgrade();
            left = left.child(sheet::field_row("Timecode", lw, Checkbox::new("burn", "Burn in timecode", o.burn_in).on_toggle(move |on, _, cx| {
                view.update(cx, |this, cx| this.set(|o| o.burn_in = on, cx)).ok();
            }), Some(if o.burn_in { "White on a dark box at the bottom of every frame, so reviewers can name the exact frame." } else { "A clean picture, nothing drawn on it." }.into())));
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
            left = left.child(sheet::field_row("Rate", lw, self.seg("rate", if o.rate == 44100 { "44100" } else { "48000" }, &[("48000", "48 kHz"), ("44100", "44.1 kHz")], cx, |o, v| {
                o.rate = if v == "44100" { 44100 } else { 48000 };
            }), Some(if o.rate == 48000 { "The project rate, no resampling." } else { "Resampled from 48 kHz, flat to 20 kHz. For CD and music services that ask for 44.1 kHz." }.into())));
            let view = cx.entity().downgrade();
            left = left.child(sheet::field_row("Copy", lw, Checkbox::new("m4a", "M4A of the mix (AAC 256 kbps)", o.m4a).on_toggle(move |on, _, cx| {
                view.update(cx, |this, cx| this.set(|o| o.m4a = on, cx)).ok();
            }), Some(if stems { "A small file for listening on a phone, in the folder as 00 Reference Mix.m4a." } else { "A small file for listening on a phone, saved next to the WAV." }.into())));
        }

        // Right: the file name and the files.
        let all = stem_tracks(&song);
        let picked = o.tracks.len();
        let out_name = match o.kind {
            Kind::Aaf => format!("{}.aaf", if o.name.trim().is_empty() { auto_name(&project_name, &song, &o, None) } else { o.name.trim().to_string() }),
            Kind::Video => match editor_core::to_share::picture_of(&song) {
                Ok(p) => editor_core::to_share::out_name(&song, &project_name, &p, &o.share(share_range)),
                Err(_) => format!("{project_name}.mp4"),
            },
            _ => crate::export_job::out_name(&song, &o.job(&project_name, None)),
        };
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
        let file_row = |name: String, meta: String, line: Option<String>| {
            div().flex().flex_col().px(theme::sp(2.)).py(theme::sp(1.)).border_t_1().border_color(theme::c(theme::FILL_1))
                .child(div().flex().items_center().gap(theme::sp(2.))
                    .child(div().flex_1().min_w_0().text_size(px(theme::T_SM)).child(name))
                    .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(meta)))
                .when_some(line, |d, l| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(l)))
        };
        let mut files = div().id("export-files").flex().flex_col().rounded(px(theme::R2)).bg(theme::c(theme::PAGE)).max_h(theme::sp(67.)).overflow_y_scroll();
        if stems {
            let (v1, v2, v3) = (cx.entity().downgrade(), cx.entity().downgrade(), cx.entity().downgrade());
            let ids: Vec<String> = all.iter().map(|(id, _)| id.clone()).collect();
            let sel = selected_track.clone();
            files = files
                .child(
                    div().flex().items_center().justify_between().h(theme::sp(6.5)).px(theme::sp(2.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2))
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
                let mono = o.for_mixing && t.is_some_and(|t| !(printing && t.fx.iter().any(|s| !s.bypass))) && {
                    let mut chs = song.clips.iter().filter(|c| &c.span.t == id && !c.midi).map(|c| c.ch.unwrap_or(2));
                    chs.next().is_some_and(|f| f == 1) && chs.all(|c| c == 1)
                };
                let meta = [t.is_some_and(|t| t.kind == "return").then_some("Return"), t.is_some_and(|t| t.mute).then_some("Muted"),
                    (on || t.is_some_and(|t| !t.mute)).then_some(if mono { "Mono" } else { "Stereo" })]
                    .into_iter().flatten().collect::<Vec<_>>().join(" · ");
                let line = if any_fx { t.map(|t| plug_line(t)) } else { None };
                files = files.child(
                    div().flex().flex_col().px(theme::sp(2.)).py(theme::sp(0.5)).border_t_1().border_color(theme::c(theme::FILL_1)).child(
                    div().flex().items_center().gap(theme::sp(2.))
                        .child(div().flex_1().child(Checkbox::new(("stem", i), format!("{:02} {name}.wav", i + 1), on).on_toggle(move |v, _, cx| {
                            let id = id2.clone();
                            view.update(cx, |t, cx| t.set(|o| { if v { if !o.tracks.contains(&id) { o.tracks.push(id) } } else { o.tracks.retain(|x| x != &id) } }, cx)).ok();
                        })))
                        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(meta)))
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
            let meta = match (o.kind, editor_core::to_share::picture_of(&song)) {
                (Kind::Mix, _) => "Stereo".to_string(),
                (Kind::Aaf, _) => "AAF".to_string(),
                (Kind::Video, Ok(p)) => { let (w, h) = editor_core::to_share::share_size(p.w, p.h, o.lines); format!("{w}x{h}") }
                _ => String::new(),
            };
            files = files.child(file_row(out_name.clone(), meta, line));
        }
        let right = div().flex().flex_col().gap(theme::sp(1.5)).flex_1().min_w_0()
            .child(div().text_size(px(theme::T_SM)).text_color(theme::c(theme::FG_2)).child("File name"))
            .child(self.name.clone())
            .child(files)
            .when(stems, |d| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(if song.notes.trim().is_empty() {
                "Notes for the engineer go in the Notes tab in Comments; Session info.txt includes them."
            } else { "Session info.txt includes the project's Notes (the Notes tab in Comments)." })));

        let n_files = if stems { picked + 1 } else { 1 } + usize::from(o.m4a && !as_file && !video);
        let can_go = !(stems && o.tracks.is_empty()) && blocked.is_none();
        sheet::sheet("Export", 780.0,
            div().flex().flex_col().gap(theme::sp(3.))
                .child(div().flex().gap(theme::sp(3.5)).child(left).child(right))
                .child(
                    div().flex().items_center().gap(theme::sp(2.))
                        .child(div().flex_1().min_w_0().when(!as_file && !video, |d| d.child(Checkbox::new("add-mix", "Add the mix to Project Audio", o.add_mix)
                            .on_toggle({ let view = cx.entity().downgrade(); move |on, _, cx| {
                                editor_core::prefs::set(ADD_MIX, serde_json::Value::Bool(on));
                                view.update(cx, |this, cx| this.set(|o| o.add_mix = on, cx)).ok();
                            } }))))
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
                    .when_some(token, |d, t| d.child(Push::new("reveal", "Show in Finder").on_click(cx.listener(move |_, _, _, cx| cx.emit(StatusEvent::Reveal(t.clone()))))))
                    .child(Push::new("done", "Done").tone(Tone::Main).on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::Close))))),
            Status::Clipped { title, lines, note, float } => div().flex().flex_col().gap(theme::sp(2.5))
                .child(div().flex().flex_col().gap(theme::sp(1.)).text_color(theme::c(theme::WARNING))
                    .child(div().font_weight(gpui::FontWeight::MEDIUM).child(title))
                    .children(lines.into_iter().map(|l| div().child(l))))
                .child(div().text_color(theme::c(theme::FG_2)).child(note))
                .child(foot.flex_wrap()
                    .child(Push::new("keep-clipped", "Export Clipped").on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::KeepClipped))))
                    .child(Push::new("turn-down", "Turn Down and Export").on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::TurnDown))))
                    .when(float, |d| d.child(Push::new("float", "Export as 32-bit Float").tone(Tone::Main).on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::Float)))))),
            Status::Measured(rows) => div().flex().flex_col().gap(theme::sp(2.5))
                .child(div().flex().flex_col().gap(theme::sp(1.)).children(rows.into_iter().map(|(k, v)| div().flex().gap(theme::sp(3.))
                    .child(div().w(theme::sp(28.)).flex_none().text_color(theme::c(theme::FG_2)).child(k)).child(v))))
                .child(foot.child(Push::new("done", "Done").tone(Tone::Main).on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::Close))))),
            Status::Failed(why) => div().flex().flex_col().gap(theme::sp(2.5))
                .child(div().text_color(theme::c(theme::WARNING)).child(why))
                .child(foot.child(Push::new("done", "Done").tone(Tone::Main).on_click(cx.listener(|_, _, _, cx| cx.emit(StatusEvent::Close))))),
        };
        let title = match (&self.status, self.measure) {
            (Status::Running(_), false) => "Exporting",
            (Status::Running(_), true) => "Measuring Loudness",
            (Status::Failed(_), false) => "Export Stopped",
            (Status::Failed(_), true) => "Measure Stopped",
            (Status::Done { .. }, _) => "Exported",
            (Status::Clipped { .. }, _) => "Export Would Clip",
            (Status::Measured(_), _) => "Loudness",
        };
        div().size_full().track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| if ev.keystroke.key == "escape" {
                cx.emit(if matches!(this.status, Status::Running(_)) { StatusEvent::Cancel } else { StatusEvent::Close })
            }))
            .child(sheet::sheet(title, 440.0, body))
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
}
