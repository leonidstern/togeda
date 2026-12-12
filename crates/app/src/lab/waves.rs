//! The Waveforms page (Leo 2026-12-02, a pin on the lab: "show waveforms"): clips drawn by the arrangement's own
//! painter (`app::paint_lab_clip`, app/draw.rs), from peaks of sounds made up here at 120 BPM, so the page shows
//! what the timeline draws: the track colors, the clip's states and the heights a track takes.
use super::{Lab, say, section};
use crate::kit::theme;
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, canvas, div, px};
use project::{Clip, PeakLevel, Peaks, Shape};
use std::sync::OnceLock;

const RATE: u32 = 48_000;
const BEAT: usize = 24_000; // frames a beat at 120 BPM
const BEATS: f64 = 8.0;

/// The made-up sounds, by name: what each clip plays.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sound { Drums, Bass, Keys, Vocal, Pad, Quiet, Loud }

const SOUNDS: [(Sound, &str); 7] = [
    (Sound::Drums, "Drums"), (Sound::Bass, "Bass"), (Sound::Keys, "Keys"), (Sound::Vocal, "Vocal"), (Sound::Pad, "Pad"),
    (Sound::Quiet, "Room mic, −18 dB"), (Sound::Loud, "Drum bus, clipped"),
];

fn noise(n: &mut u32) -> f32 { *n ^= *n << 13; *n ^= *n >> 17; *n ^= *n << 5; *n as f32 / u32::MAX as f32 * 2.0 - 1.0 }

/// Eight beats of a sound, one channel.
fn signal(s: Sound) -> Vec<f32> {
    let len = BEAT * BEATS as usize;
    let tau = std::f32::consts::TAU;
    let mut n = 0x9E37_79B9u32 ^ s as u32;
    let drums = |i: usize, n: &mut u32| {
        let (b, t) = (i / BEAT, (i % BEAT) as f32 / RATE as f32);
        let kick = (tau * (50.0 * t + 70.0 * 0.03 * (1.0 - (-t / 0.03).exp()))).sin() * (-t / 0.12).exp();
        let snare = if b % 2 == 1 { noise(n) * 0.7 * (-t / 0.08).exp() } else { 0.0 };
        let h = ((i % (BEAT / 2)) as f32) / RATE as f32;
        kick * 0.9 + snare + noise(n) * 0.25 * (-h / 0.02).exp()
    };
    (0..len).map(|i| {
        let t = i as f32 / RATE as f32;
        match s {
            Sound::Drums => drums(i, &mut n),
            Sound::Quiet => drums(i, &mut n) * 0.126,
            Sound::Loud => (drums(i, &mut n) * 4.0).tanh(),
            Sound::Bass => {
                let u = (i % (BEAT / 2)) as f32 / RATE as f32;
                let env = (u / 0.005).min(1.0) * (0.55 + 0.45 * (-u / 0.08).exp()) * (1.0 - (u / 0.25).powi(8)).max(0.0);
                let f = [55.0, 55.0, 65.4, 49.0][(i / (BEAT * 2)) % 4];
                (tau * f * t).sin() * env * 0.75
            }
            Sound::Keys => {
                let u = (i % (BEAT * 2)) as f32 / RATE as f32;
                let chord: f32 = [261.6f32, 329.6, 392.0].iter().map(|f| (tau * f * t).sin()).sum();
                chord / 3.0 * 0.7 * (-u / 0.5).exp() * (u / 0.003).min(1.0)
            }
            Sound::Vocal => {
                let b = i as f32 / BEAT as f32;
                let on = (b < 3.4) || (4.5..7.2).contains(&b);
                if !on { return noise(&mut n) * 0.004; }
                let syl = (tau * 2.6 * t).sin().abs().sqrt() * (0.6 + 0.4 * (tau * 0.4 * t).sin());
                ((tau * 220.0 * t).sin() * 0.8 + noise(&mut n) * 0.2) * syl * 0.7
            }
            Sound::Pad => {
                let swell = (std::f32::consts::PI * t / (len as f32 / RATE as f32)).sin();
                ((tau * 110.0 * t).sin() + (tau * 164.8 * t).sin() * 0.6) / 1.6 * swell * 0.55
            }
        }
    }).collect()
}

/// Peaks as the app keeps them: coarse to fine, (min, max) × 127 per block.
fn peaks_of(x: &[f32]) -> Peaks {
    let levels = [16_384u32, 2_048, 256].iter().map(|&per| {
        let data: Vec<(i8, i8)> = x.chunks(per as usize).map(|c| {
            let (lo, hi) = c.iter().fold((1f32, -1f32), |(l, h), v| (l.min(*v), h.max(*v)));
            ((lo.clamp(-1.0, 1.0) * 127.0) as i8, (hi.clamp(-1.0, 1.0) * 127.0) as i8)
        }).collect();
        PeakLevel { frames_per_peak: per, count: data.len() as u32, data }
    }).collect();
    Peaks { rate: RATE, channels: 1, frames: x.len() as u64, levels }
}

pub(super) fn peaks(s: Sound) -> Peaks {
    static ALL: OnceLock<Vec<(Sound, Peaks)>> = OnceLock::new();
    ALL.get_or_init(|| SOUNDS.iter().map(|(s, _)| (*s, peaks_of(&signal(*s)))).collect())
        .iter().find(|(k, _)| *k == s).map(|(_, p)| p.clone()).unwrap()
}

pub(super) fn clip(id: &str, name: &str, sound: Option<Sound>) -> Clip {
    Clip {
        id: id.into(), name: name.into(), start_beats: 0.0, len_beats: BEATS, hash: sound.map(|_| format!("lab-{id}")),
        notes: vec![], vel: vec![], note_keys: vec![], pitch: (0, 0), repeats: vec![], color: None, mute: false, lock: false, fades: None, gain: vec![], xfade: None, xf_tail: false,
    }
}

/// What a row draws: the clip, its track's color, and how it sits.
#[derive(Clone)]
pub(super) struct Shown { c: Clip, color: u32, midi: bool, sound: Option<Sound>, take: bool, folded: bool, handles: bool }

pub(super) fn shown(c: Clip, color: u32, sound: Option<Sound>) -> Shown { Shown { c, color, midi: false, sound, take: false, folded: false, handles: false } }

pub(super) fn draw(s: Shown, w: f32, h: f32) -> AnyElement { draw_look(s, w, h, 0.75, 1.0) }

/// `draw` with another waveform ink and Waveform Zoom (the lab's render variants).
pub(super) fn draw_look(s: Shown, w: f32, h: f32, ink: f32, zoom: f32) -> AnyElement {
    canvas(|_, _, _| (), move |b, _, window, cx| {
        crate::app::with_lab_look(ink, zoom, || crate::app::paint_lab_clip(&s.c, s.color, s.midi, s.sound.map(peaks), s.take, s.folded, s.handles, b, window, cx))
    }).w(px(w)).h(px(h)).flex_none().into_any_element()
}

/// A labeled row: the words on the left, the clip on a lane of the page's color.
fn row(lab: &mut Lab, group: &str, label: &str, s: Shown, h: f32) -> AnyElement {
    say(lab, format!("Waveforms · {group} · {label}"));
    let w = theme::H_TRACK * 9.0;
    div().flex().items_center().gap(theme::sp(4.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(0.5))
        .child(div().w(px(theme::H_TRACK * 2.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(label.to_string()))
        .child(draw(s, w, h))
        .into_any_element()
}

pub fn waveforms(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let th = theme::H_TRACK - 2.0; // a clip on a track of the default height, as draw_all: a pixel above and below
    let track = |k: usize| theme::TRACK[project::KEPT[k % project::KEPT.len()] as usize];

    let mut colors = div().flex().flex_col();
    for (k, (s, name)) in SOUNDS.iter().enumerate() {
        colors = colors.child(row(lab, "Sounds", name, shown(clip(&format!("s{k}"), name, Some(*s)), track(k), Some(*s)), th));
    }

    let base = |id: &str, name: &str| shown(clip(id, name, Some(Sound::Drums)), track(0), Some(Sound::Drums));
    let mut st = div().flex().flex_col();
    st = st.child(row(lab, "States", "Plain", base("p", "Drums"), th));
    let mut s = base("f", "Drums"); s.c.fades = Some(([1.0, 2.0], [Shape::Lin, Shape::Eqp]));
    st = st.child(row(lab, "States", "Fades: in straight, out equal power", s, th));
    let mut s = base("fh", "Drums"); s.c.fades = Some(([1.5, 1.5], [Shape::Bend(0.5), Shape::Bend(-0.5)])); s.handles = true;
    st = st.child(row(lab, "States", "Fades bent, with handles (selected)", s, th));
    let mut s = base("g", "Drums"); s.c.gain = vec![(1.0, 0.0), (3.0, -12.0), (5.0, -12.0), (7.0, 3.0)];
    st = st.child(row(lab, "States", "Gain line", s, th));
    let mut s = base("m", "Drums"); s.c.mute = true;
    st = st.child(row(lab, "States", "Muted", s, th));
    let mut s = base("c", "Drums"); s.c.color = Some(track(3));
    st = st.child(row(lab, "States", "Own clip color", s, th));
    let mut s = base("t", "Take 2"); s.take = true;
    st = st.child(row(lab, "States", "Take on its lane", s, th));
    let mut s = base("fo", "Drums"); s.take = true; s.folded = true;
    st = st.child(row(lab, "States", "In a closed group's row", s, th));
    st = st.child(row(lab, "States", "Audio not here yet", shown(clip("n", "Drums", None), track(0), None), th));
    let s = base("long", "Bring Back Tracks from Before Anna's notes, version 3 (the long name)");
    st = st.child(row(lab, "States", "Long name", s, th));
    let mut midi = shown(clip("midi", "Chords", None), track(1), None);
    midi.midi = true;
    midi.c.notes = (0..8).flat_map(|b| [(60u8, b as f64, 0.9), (64, b as f64, 0.9), (67, b as f64 + 0.5, 0.4)]).collect();
    midi.c.vel = (0..24).map(|k| [100u8, 70, 40][k % 3]).collect();
    midi.c.repeats = vec![4.0];
    st = st.child(row(lab, "States", "MIDI clip, beside audio", midi, th));

    let mut hs = div().flex().flex_col();
    for (name, h) in [("take lane", crate::rows::LANE_H), ("track", theme::H_TRACK), ("track × 2", theme::H_TRACK * 2.0), ("track × 3", theme::H_TRACK * 3.0)] {
        hs = hs.child(row(lab, "Heights", &format!("{name} · {h} px"), shown(clip(&format!("h{h}"), "Vocal", Some(Sound::Vocal)), track(3), Some(Sound::Vocal)), h - 2.0));
    }

    div().flex().flex_col()
        .child(section("The sounds, in the track colors: a darker waveform on the clip's color", colors))
        .child(section("States", st))
        .child(section("Track heights", hs))
        .into_any_element()
}

// ---------- Options (Leo 2026-12-02, a pin on the Waveforms page: "propose different zoom options and another
// contrast+colors for waveforms, give several swatches so i can pick"). A try drawn here from the same made-up
// sounds, not the arrangement's painter: Z1 and C1 are what it draws today, the rest are proposals.

/// How tall a column is drawn from its peak (and RMS, both 0..1 of full scale).
#[derive(Clone, Copy)]
pub(super) enum Zoom { Linear(f32), Db, Norm, Rect, RectDb }
/// How the waveform is inked on the clip.
#[derive(Clone, Copy)]
pub(super) enum Ink {
    /// The clip in its color, the waves the color mixed toward black by this much (today: 0.55).
    Dark(f32),
    /// As Dark, with the RMS inside the peak darker still (Logic).
    Rms(f32, f32),
    /// The page's dark grey for every wave, whatever the color.
    Page,
    /// A dark body (the color toward the page by 0.7, as MIDI clips), the waves in the color itself.
    Inverse,
    /// A dark body, the waves light (the color toward white by 0.4), the RMS in the color.
    InverseRms,
}

pub(super) fn mix_col(a: u32, b: u32, t: f32) -> gpui::Hsla {
    let ch = |s: u32| ((a >> s) & 255) as f32 * (1.0 - t) + ((b >> s) & 255) as f32 * t;
    theme::c((ch(16) as u32) << 16 | (ch(8) as u32) << 8 | ch(0) as u32)
}

/// Columns 2 px wide over `w`: (peak low, peak high, RMS) of the sound's samples under each.
fn columns(s: Sound, w: f32) -> Vec<(f32, f32, f32)> { columns_in(s, w, 0.0, 1.0) }

/// As `columns`, over the part of the sound from `a` to `b` (shares of its length): a zoomed-in view.
fn columns_in(s: Sound, w: f32, a: f32, b: f32) -> Vec<(f32, f32, f32)> {
    static SIG: OnceLock<Vec<(Sound, Vec<f32>)>> = OnceLock::new();
    let all = SIG.get_or_init(|| SOUNDS.iter().map(|(s, _)| (*s, signal(*s))).collect());
    let x = &all.iter().find(|(k, _)| *k == s).unwrap().1;
    let x = &x[(a * x.len() as f32) as usize..(b * x.len() as f32) as usize];
    let n = (w / 2.0).floor().max(1.0) as usize;
    let per = x.len() / n;
    x.chunks(per.max(1)).take(n).map(|c| {
        let (lo, hi) = c.iter().fold((0f32, 0f32), |(l, h), v| (l.min(*v), h.max(*v)));
        let rms = (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt();
        (lo.clamp(-1.0, 1.0), hi.clamp(-1.0, 1.0), rms.min(1.0))
    }).collect()
}

fn db(v: f32) -> f32 { if v <= 0.0 { 0.0 } else { ((20.0 * v.log10() + 48.0) / 48.0).clamp(0.0, 1.0) } }

pub(super) fn paint_try(s: Sound, color: u32, zoom: Zoom, ink: Ink, b: gpui::Bounds<gpui::Pixels>, window: &mut Window) { paint_try_in(s, color, zoom, ink, (0.0, 1.0), b, window) }

fn paint_try_in(s: Sound, color: u32, zoom: Zoom, ink: Ink, span: (f32, f32), b: gpui::Bounds<gpui::Pixels>, window: &mut Window) {
    use gpui::{Corners, Edges, BorderStyle, fill, quad, transparent_black, point, size};
    let (x0, y0, w, h) = (f32::from(b.origin.x) + 1.0, f32::from(b.origin.y), f32::from(b.size.width) - 1.0, f32::from(b.size.height));
    let r = |x: f32, y: f32, w: f32, h: f32| gpui::Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    let dark_body = matches!(ink, Ink::Inverse | Ink::InverseRms);
    let body = if dark_body { mix_col(color, theme::PAGE.rgb, 0.7) } else { theme::c(color) };
    window.paint_quad(quad(r(x0, y0, w, h), Corners::all(px(theme::R2)), body, Edges::default(), transparent_black(), BorderStyle::default()));
    let head = editor_core::edit::NAME_H;
    window.paint_quad(fill(r(x0, y0, w, head), theme::c(color)));
    let (peak_ink, rms_ink) = match ink {
        Ink::Dark(t) => (mix_col(color, theme::track_ink_to(), t), None),
        Ink::Rms(t, u) => (mix_col(color, theme::track_ink_to(), t), Some(mix_col(color, theme::track_ink_to(), u))),
        Ink::Page => (theme::c(theme::PAGE), None),
        Ink::Inverse => (theme::c(color), None),
        Ink::InverseRms => (mix_col(color, theme::WHITE.rgb, 0.4), Some(theme::c(color))),
    };
    let (by, bh) = (y0 + head, h - head);
    let mid = by + bh * 0.5;
    let amp = bh * 0.5 - 2.0;
    let bottom = by + bh - 2.0;
    for (k, (lo, hi, rms)) in columns_in(s, w, span.0, span.1).into_iter().enumerate() {
        let x = x0 + k as f32 * 2.0;
        let pk = lo.abs().max(hi);
        // (top, bottom) of the peak and of the RMS, in px.
        let (p, q) = match zoom {
            Zoom::Linear(z) => ((mid - (hi * z).clamp(-1.0, 1.0) * amp, mid - (lo * z).clamp(-1.0, 1.0) * amp), (mid - (rms * z).min(1.0) * amp, mid + (rms * z).min(1.0) * amp)),
            Zoom::Db => ((mid - db(hi.max(0.0)) * amp, mid + db(-lo.min(0.0)) * amp), (mid - db(rms) * amp, mid + db(rms) * amp)),
            Zoom::Norm => { let g = 1.0 / peak_of(s); ((mid - (hi * g).min(1.0) * amp, mid - (lo * g).max(-1.0) * amp), (mid - (rms * g).min(1.0) * amp, mid + (rms * g).min(1.0) * amp)) }
            Zoom::Rect => ((bottom - pk * (bh - 4.0), bottom), (bottom - rms * (bh - 4.0), bottom)),
            Zoom::RectDb => ((bottom - db(pk) * (bh - 4.0), bottom), (bottom - db(rms) * (bh - 4.0), bottom)),
        };
        window.paint_quad(fill(r(x, p.0, 1.5, (p.1 - p.0).max(1.0)), peak_ink));
        if let Some(ri) = rms_ink { window.paint_quad(fill(r(x, q.0, 1.5, (q.1 - q.0).max(1.0)), ri)); }
    }
}

fn peak_of(s: Sound) -> f32 {
    columns(s, 2000.0).iter().fold(0.01f32, |m, (lo, hi, _)| m.max(lo.abs()).max(*hi))
}

/// One option's row: its name, then Drums, Bass, Vocal and the quiet room mic in four track colors.
fn try_row(lab: &mut Lab, group: &str, label: &str, zoom: Zoom, ink: Ink) -> AnyElement {
    say(lab, format!("Waveform options · {group} · {label}"));
    let track = |k: usize| theme::TRACK[project::KEPT[k % project::KEPT.len()] as usize];
    let h = theme::H_TRACK - 2.0;
    let w = theme::H_TRACK * 2.6;
    let mut r = div().flex().items_center().gap(theme::sp(2.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(0.5))
        .child(div().w(px(theme::H_TRACK * 2.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()));
    for (k, (s, name)) in [(Sound::Drums, "Drums"), (Sound::Bass, "Bass"), (Sound::Vocal, "Vocal"), (Sound::Quiet, "Room mic")].into_iter().enumerate() {
        let color = track([0, 1, 3, 4][k]);
        r = r.child(div().relative().w(px(w)).h(px(h)).flex_none()
            .child(canvas(|_, _, _| (), move |b, _, window, _| paint_try(s, color, zoom, ink, b, window)).size_full())
            .child(div().absolute().top(theme::sp(0.5)).left(theme::sp(2.5)).text_size(px(theme::T_XS)).text_color(theme::c(theme::PAGE)).child(name)));
    }
    r.into_any_element()
}

pub fn waveform_options(lab: &mut Lab, _: &mut Window, _: &mut Context<Lab>) -> AnyElement {
    let now = Ink::Dark(0.55);
    let zooms = div().flex().flex_col()
        .child(try_row(lab, "Zoom", "Z1 · now: real height", Zoom::Linear(1.0), now))
        .child(try_row(lab, "Zoom", "Z2 · Waveform Zoom ×2", Zoom::Linear(2.0), now))
        .child(try_row(lab, "Zoom", "Z3 · dB scale, −48 dB floor (Pro Tools Log)", Zoom::Db, now))
        .child(try_row(lab, "Zoom", "Z4 · each clip to its own peak (Logic, Normalize)", Zoom::Norm, now))
        .child(try_row(lab, "Zoom", "Z5 · rectified, from the bottom (Pro Tools)", Zoom::Rect, now))
        .child(try_row(lab, "Zoom", "Z6 · rectified in dB", Zoom::RectDb, now));
    let inks = div().flex().flex_col()
        .child(try_row(lab, "Color", "C1 · now: color 55 % to black", Zoom::Linear(1.0), now))
        .child(try_row(lab, "Color", "C2 · stronger: 75 % to black", Zoom::Linear(1.0), Ink::Dark(0.75)))
        .child(try_row(lab, "Color", "C3 · softer: 35 % to black", Zoom::Linear(1.0), Ink::Dark(0.35)))
        .child(try_row(lab, "Color", "C4 · peak + RMS inside (Logic)", Zoom::Linear(1.0), Ink::Rms(0.4, 0.75)))
        .child(try_row(lab, "Color", "C5 · page grey on every color", Zoom::Linear(1.0), Ink::Page))
        .child(try_row(lab, "Color", "C6 · dark clip, waves in the color", Zoom::Linear(1.0), Ink::Inverse))
        .child(try_row(lab, "Color", "C7 · dark clip, light peak + RMS in the color", Zoom::Linear(1.0), Ink::InverseRms));
    let both = div().flex().flex_col()
        .child(try_row(lab, "Together", "Z3 + C4", Zoom::Db, Ink::Rms(0.4, 0.75)))
        .child(try_row(lab, "Together", "Z3 + C7", Zoom::Db, Ink::InverseRms))
        .child(try_row(lab, "Together", "Z5 + C4", Zoom::Rect, Ink::Rms(0.4, 0.75)));
    // At the timeline's zooms (Leo, a pin on the Audio clips part: "show options on different zooms how to draw
    // waveform"): the whole project, the default zoom and one beat close up.
    let styles: [(&str, Zoom, Ink); 4] = [("Now (Z1 + C1)", Zoom::Linear(1.0), now), ("Z3 + C4", Zoom::Db, Ink::Rms(0.4, 0.75)),
        ("Z5 + C4", Zoom::Rect, Ink::Rms(0.4, 0.75)), ("Z3 + C7", Zoom::Db, Ink::InverseRms)];
    let mut widths = div().flex().flex_col();
    for (label, zoom, ink) in styles { widths = widths.child(zoom_row(lab, label, zoom, ink)); }
    let drawing = waveform_drawing(lab);
    let names = clip_names(lab);
    let midi = midi_looks(lab);
    let marks = loop_marks(lab);
    div().flex().flex_col()
        .child(section("Clip loop mark: what the mark at a clip's top right looks like (Bass, then Drums looped twice)", marks))
        .child(section("MIDI clips on the timeline", midi))
        .child(section("Clip names: where and how the name sits (today's filled waveform)", names))
        .child(section("How the waveform is drawn: whole project · default zoom · one beat close up (Drums, then Vocal)", drawing))
        .child(section("Zoom: how tall a sound is drawn (same colors as now)", zooms))
        .child(section("Contrast and colors (real height)", inks))
        .child(section("Some together", both))
        .child(section("At the timeline's zooms: whole project · default · one beat close up (Drums, then Vocal)", widths))
        .child(section("The loop corner at a clip's end (Bass): L1 is today's", loop_corners(lab)))
        .into_any_element()
}

/// A style at three widths of the timeline: the whole project (a clip of 8 beats in 64 px), the default zoom (in
/// 170 px) and one beat close up (in 210 px), for the Drums and the Vocal.
fn zoom_row(lab: &mut Lab, label: &str, zoom: Zoom, ink: Ink) -> AnyElement {
    say(lab, format!("Waveform options · At zooms · {label}"));
    let track = |k: usize| theme::TRACK[project::KEPT[k % project::KEPT.len()] as usize];
    let h = theme::H_TRACK - 2.0;
    let mut r = div().flex().items_center().gap(theme::sp(2.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(0.5))
        .child(div().w(px(theme::H_TRACK * 2.0)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()));
    for (s, k) in [(Sound::Drums, 0usize), (Sound::Vocal, 3)] {
        let color = track(k);
        for (w, span) in [(64.0f32, (0.0f32, 1.0f32)), (170.0, (0.0, 1.0)), (210.0, (0.25, 0.375))] {
            r = r.child(div().w(px(w)).h(px(h)).flex_none()
                .child(canvas(|_, _, _| (), move |b, _, window, _| paint_try_in(s, color, zoom, ink, span, b, window)).size_full()));
        }
    }
    r.into_any_element()
}

/// Ways to mark where a clip can be looped from (its top-right corner), on the Bass.
#[derive(Clone, Copy)]
enum Corner { Now, None, Notch, Tick, Selected, Dotted }

fn loop_corners(lab: &mut Lab) -> AnyElement {
    let opts = [
        (Corner::Now, "L1 · now: a bar and the loop arrow"),
        (Corner::None, "L2 · nothing drawn: the pointer and info bar show it at the corner"),
        (Corner::Notch, "L3 · a small notch cut in the corner (Logic's loop pointer)"),
        (Corner::Tick, "L4 · the bar only, no arrow"),
        (Corner::Selected, "L5 · the arrow only on a selected clip"),
        (Corner::Dotted, "L6 · a dotted line down the clip's end"),
    ];
    let mut col = div().flex().flex_col();
    for (c, label) in opts {
        say(lab, format!("Waveform options · Loop corner · {label}"));
        let color = theme::TRACK[project::KEPT[1] as usize];
        let h = theme::H_TRACK - 2.0;
        let mut r = div().flex().items_center().gap(theme::sp(2.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(0.5))
            .child(div().w(px(theme::H_TRACK * 4.0)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label));
        for selected in [false, true] {
            if !selected && matches!(c, Corner::Now | Corner::None | Corner::Notch | Corner::Tick | Corner::Dotted) {}
            r = r.child(div().relative().w(px(theme::H_TRACK * 3.75)).h(px(h)).flex_none()
                .child(canvas(|_, _, _| (), move |b, _, window, _| paint_corner(c, color, selected, b, window)).size_full())
                .child(div().absolute().top(theme::sp(0.5)).left(theme::sp(2.5)).text_size(px(theme::T_XS)).text_color(theme::c(theme::PAGE)).child(if selected { "Bass (selected)" } else { "Bass" })));
        }
        col = col.child(r);
    }
    col.into_any_element()
}

fn paint_corner(c: Corner, color: u32, selected: bool, b: gpui::Bounds<gpui::Pixels>, window: &mut Window) {
    use gpui::{fill, point, size};
    paint_try(Sound::Bass, color, Zoom::Linear(1.0), Ink::Dark(0.55), b, window);
    let (x0, y0, w, h) = (f32::from(b.origin.x) + 1.0, f32::from(b.origin.y), f32::from(b.size.width) - 1.0, f32::from(b.size.height));
    let x1 = x0 + w;
    let head = editor_core::edit::NAME_H;
    let r = |x: f32, y: f32, w: f32, h: f32| gpui::Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    if selected {
        // The selected clip's outline, as the arrangement draws it.
        for (x, y, ww, hh) in [(x0, y0, w, 1.0), (x0, y0 + h - 1.0, w, 1.0), (x0, y0, 1.0, h), (x1 - 1.0, y0, 1.0, h)] {
            window.paint_quad(fill(r(x, y, ww, hh), theme::c(theme::WHITE)));
        }
    }
    let ink = theme::PAGE;
    match c {
        Corner::Now => crate::app::paint_loop_corner(window, x1, y0, ink),
        Corner::None => {}
        Corner::Notch => {
            let mut pb = gpui::PathBuilder::fill();
            pb.move_to(point(px(x1 - 7.0), px(y0)));
            pb.line_to(point(px(x1), px(y0)));
            pb.line_to(point(px(x1), px(y0 + 7.0)));
            pb.close();
            if let Ok(p) = pb.build() { window.paint_path(p, theme::c(ink)); }
        }
        Corner::Tick => window.paint_quad(fill(r(x1 - editor_core::edit::LOOP_GRAB, y0 + 3.0, theme::LINE_W, head - 6.0), theme::ca(ink, 0.5))),
        Corner::Selected => if selected { crate::app::paint_loop_corner(window, x1, y0, ink) },
        Corner::Dotted => {
            let mut y = y0 + 2.0;
            while y < y0 + h - 2.0 { window.paint_quad(fill(r(x1 - 2.0, y, 1.0, 2.0), theme::ca(ink, 0.6))); y += 4.0; }
        }
    }
}

// ---------- How the waveform itself is drawn (Leo 2026-12-02, "different waveform algo of how they shows"): the same
// sounds through other drawing methods, each at the timeline's three zooms. W1 is today's (2 px columns of the peak).

#[derive(Clone, Copy)]
pub(super) enum Algo { Bars, Solid, Envelope, PeakRms, Outline, Rms, CenterLine }

pub(super) fn paint_algo(s: Sound, color: u32, algo: Algo, span: (f32, f32), b: gpui::Bounds<gpui::Pixels>, window: &mut Window) {
    use gpui::{Corners, Edges, BorderStyle, fill, quad, transparent_black, point, size};
    let (x0, y0, w, h) = (f32::from(b.origin.x) + 1.0, f32::from(b.origin.y), f32::from(b.size.width) - 1.0, f32::from(b.size.height));
    let r = |x: f32, y: f32, w: f32, h: f32| gpui::Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    window.paint_quad(quad(r(x0, y0, w, h), Corners::all(px(theme::R2)), theme::c(color), Edges::default(), transparent_black(), BorderStyle::default()));
    let head = editor_core::edit::NAME_H;
    let (by, bh) = (y0 + head, h - head);
    let mid = by + bh * 0.5;
    let amp = bh * 0.5 - 2.0;
    let dark = mix_col(color, theme::EDGE.rgb, 0.55);
    let darker = mix_col(color, theme::EDGE.rgb, 0.8);
    let step = match algo { Algo::Bars => 2.0, _ => 1.0 };
    let cols = columns_in(s, w * 2.0 / step, span.0, span.1); // columns_in makes one per 2 px of its width
    let xs = |k: usize| x0 + k as f32 * step;
    match algo {
        Algo::Bars => for (k, (lo, hi, _)) in cols.iter().enumerate() {
            let (t, bt) = (mid - hi * amp, mid - lo * amp);
            window.paint_quad(fill(r(xs(k), t, 1.5, (bt - t).max(1.0)), dark));
        },
        Algo::Solid => for (k, (lo, hi, _)) in cols.iter().enumerate() {
            let (t, bt) = (mid - hi * amp, mid - lo * amp);
            window.paint_quad(fill(r(xs(k), t, 1.0, (bt - t).max(1.0)), dark));
        },
        Algo::PeakRms => for (k, (lo, hi, rms)) in cols.iter().enumerate() {
            let (t, bt) = (mid - hi * amp, mid - lo * amp);
            window.paint_quad(fill(r(xs(k), t, 1.0, (bt - t).max(1.0)), dark));
            window.paint_quad(fill(r(xs(k), mid - rms * amp, 1.0, (2.0 * rms * amp).max(1.0)), darker));
        },
        Algo::Rms => for (k, (_, _, rms)) in cols.iter().enumerate() {
            let v = (rms * 1.4).min(1.0);
            window.paint_quad(fill(r(xs(k), mid - v * amp, 1.0, (2.0 * v * amp).max(1.0)), dark));
        },
        Algo::Envelope | Algo::Outline => {
            // The peaks smoothed over 3 columns, as one closed shape (filled) or its edge (a line).
            let sm = |k: usize, f: &dyn Fn(&(f32, f32, f32)) -> f32| {
                let a = k.saturating_sub(1); let z = (k + 1).min(cols.len() - 1);
                (f(&cols[a]) + f(&cols[k]) + f(&cols[z])) / 3.0
            };
            let top: Vec<_> = (0..cols.len()).map(|k| point(px(xs(k)), px(mid - sm(k, &|c| c.1) * amp))).collect();
            let bot: Vec<_> = (0..cols.len()).rev().map(|k| point(px(xs(k)), px(mid - sm(k, &|c| c.0) * amp))).collect();
            if matches!(algo, Algo::Envelope) {
                let mut pb = gpui::PathBuilder::fill();
                for (i, p) in top.iter().chain(bot.iter()).enumerate() { if i == 0 { pb.move_to(*p) } else { pb.line_to(*p) } }
                pb.close();
                if let Ok(p) = pb.build() { window.paint_path(p, dark); }
            } else {
                for line in [&top, &bot] {
                    let mut pb = gpui::PathBuilder::stroke(px(theme::LINE_W));
                    for (i, p) in line.iter().enumerate() { if i == 0 { pb.move_to(*p) } else { pb.line_to(*p) } }
                    if let Ok(p) = pb.build() { window.paint_path(p, darker); }
                }
            }
        }
        Algo::CenterLine => {
            window.paint_quad(fill(r(x0, mid, w, 1.0), theme::ca(theme::EDGE, 0.35)));
            for (k, (lo, hi, _)) in cols.iter().enumerate().step_by(2) {
                let (t, bt) = (mid - hi * amp, mid - lo * amp);
                window.paint_quad(fill(r(xs(k), t, 1.0, (bt - t).max(1.0)), dark));
            }
        }
    }
    window.paint_quad(fill(r(x0, y0, w, head), theme::c(color)));
}

fn algo_row(lab: &mut Lab, label: &str, algo: Algo) -> AnyElement {
    say(lab, format!("Waveform options · Drawing · {label}"));
    let track = |k: usize| theme::TRACK[project::KEPT[k % project::KEPT.len()] as usize];
    let h = theme::H_TRACK - 2.0;
    let mut r = div().flex().items_center().gap(theme::sp(2.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(0.5))
        .child(div().w(px(theme::H_TRACK * 2.0)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()));
    for (s, k, name) in [(Sound::Drums, 0usize, "Drums"), (Sound::Vocal, 3, "Vocal")] {
        let color = track(k);
        for (w, span) in [(56.0f32, (0.0f32, 1.0f32)), (150.0, (0.0, 1.0)), (190.0, (0.25, 0.375))] {
            r = r.child(div().relative().w(px(w)).h(px(h)).flex_none()
                .child(canvas(|_, _, _| (), move |b, _, window, _| paint_algo(s, color, algo, span, b, window)).size_full())
                .child(div().absolute().top(theme::sp(0.5)).left(theme::sp(1.)).text_size(px(theme::T_XS)).text_color(theme::c(theme::PAGE)).child(name)));
        }
    }
    r.into_any_element()
}

pub(super) fn waveform_drawing(lab: &mut Lab) -> AnyElement {
    div().flex().flex_col()
        .child(algo_row(lab, "W1 · now: 2 px bars of the peak, gaps between", Algo::Bars))
        .child(algo_row(lab, "W2 · solid: 1 px columns, no gaps", Algo::Solid))
        .child(algo_row(lab, "W3 · filled outline: the peaks as one smooth shape", Algo::Envelope))
        .child(algo_row(lab, "W4 · peak and RMS (Logic)", Algo::PeakRms))
        .child(algo_row(lab, "W5 · the outline only, a line", Algo::Outline))
        .child(algo_row(lab, "W6 · RMS only: the body of the sound, no spikes", Algo::Rms))
        .child(algo_row(lab, "W7 · thin columns on a center line (Pro Tools)", Algo::CenterLine))
        .into_any_element()
}

// ---------- Clip names (Leo 2026-12-02, on the Vocals' take: "propose different name positions maybe opacity or
// size, it looks weird to me like this"), over today's filled waveform (W3). N1 is today's.

#[derive(Clone, Copy)]
enum NameLook { Now, Small, Faint, Bar, Inside, Bottom, Fade(f32, bool) }

fn paint_named(s: Sound, color: u32, name: &'static str, look: NameLook, b: gpui::Bounds<gpui::Pixels>, window: &mut Window, cx: &mut gpui::App) {
    use gpui::{fill, point, size};
    paint_algo(s, color, Algo::Envelope, (0.0, 1.0), b, window);
    let (x0, y0, w, h) = (f32::from(b.origin.x) + 1.0, f32::from(b.origin.y), f32::from(b.size.width) - 1.0, f32::from(b.size.height));
    let r = |x: f32, y: f32, w: f32, h: f32| gpui::Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    let ink = theme::PAGE;
    let head = editor_core::edit::NAME_H;
    match look {
        NameLook::Now => crate::app::lab_text(window, cx, name, x0 + 4.0, y0 + 1.0, theme::T_XS, theme::c(ink)),
        NameLook::Small => crate::app::lab_text(window, cx, name, x0 + 4.0, y0 + 2.0, theme::T_MICRO, theme::c(ink)),
        NameLook::Faint => crate::app::lab_text(window, cx, name, x0 + 4.0, y0 + 1.0, theme::T_XS, theme::ca(ink, 0.6)),
        NameLook::Bar => {
            window.paint_quad(fill(r(x0, y0, w, head), mix_col(color, theme::EDGE.rgb, 0.18)));
            crate::app::lab_text(window, cx, name, x0 + 4.0, y0 + 1.0, theme::T_XS, theme::c(ink));
        }
        NameLook::Inside => crate::app::lab_text(window, cx, name, x0 + 6.0, y0 + head + (h - head) / 2.0 - 8.0, theme::T_XS, theme::ca(ink, 0.75)),
        NameLook::Fade(a, small) => crate::app::lab_text(window, cx, name, x0 + 4.0, y0 + if small { 2.0 } else { 1.0 }, if small { theme::T_MICRO } else { theme::T_XS }, theme::ca(ink, a)),
        NameLook::Bottom => crate::app::lab_text(window, cx, name, x0 + 4.0, y0 + h - 15.0, theme::T_XS, theme::ca(ink, 0.8)),
    }
}

pub(super) fn clip_names(lab: &mut Lab) -> AnyElement {
    let track = |k: usize| theme::TRACK[project::KEPT[k % project::KEPT.len()] as usize];
    let looks = [
        (NameLook::Now, "N1 · now: top left, 11 px, the dark ink"),
        (NameLook::Small, "N2 · smaller, 10 px"),
        (NameLook::Faint, "N3 · the same, at 60 %"),
        (NameLook::Fade(0.4, false), "N3a · at 40 %"),
        (NameLook::Fade(0.5, false), "N3b · at 50 %"),
        (NameLook::Fade(0.75, false), "N3c · at 75 %"),
        (NameLook::Fade(0.6, true), "N3d · 60 % and 10 px"),
        (NameLook::Fade(0.45, true), "N3e · 45 % and 10 px"),
        (NameLook::Bar, "N4 · on a slightly darker name bar (Logic)"),
        (NameLook::Inside, "N5 · inside the clip, left, over the wave"),
        (NameLook::Bottom, "N6 · at the bottom left"),
    ];
    let mut col = div().flex().flex_col();
    for (look, label) in looks {
        say(lab, format!("Waveform options · Clip names · {label}"));
        let h = theme::H_TRACK * 1.25;
        let mut r = div().flex().items_center().gap(theme::sp(2.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(0.5))
            .child(div().w(px(theme::H_TRACK * 2.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label));
        for (s, k, name) in [(Sound::Vocal, 1usize, "Take 2 · Anna"), (Sound::Drums, 0, "Drums"), (Sound::Bass, 4, "Bass")] {
            let color = track(k);
            r = r.child(canvas(|_, _, _| (), move |b, _, window, cx| paint_named(s, color, name, look, b, window, cx)).w(px(theme::H_TRACK * 3.5)).h(px(h)).flex_none());
        }
        col = col.child(r);
    }
    col.into_any_element()
}

// ---------- MIDI clips on the timeline (Leo 2026-12-02, a pin on the MIDI clips part: "show options pls"). M1 is
// today's: a dark shade of the track color, the notes in the color as strong as their velocity.

#[derive(Clone, Copy)]
enum MidiLook { Now, Light, Outline, Thin, Solid, Lines, Pill, Tall, Strength, White }

fn paint_midi_try(color: u32, look: MidiLook, b: gpui::Bounds<gpui::Pixels>, window: &mut Window, cx: &mut gpui::App) {
    use gpui::{Corners, Edges, BorderStyle, fill, quad, transparent_black, point, size};
    let (x0, y0, w, h) = (f32::from(b.origin.x) + 1.0, f32::from(b.origin.y), f32::from(b.size.width) - 1.0, f32::from(b.size.height));
    let r = |x: f32, y: f32, w: f32, h: f32| gpui::Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    let head = editor_core::edit::NAME_H;
    let body = match look { MidiLook::Light | MidiLook::Solid | MidiLook::Pill | MidiLook::Tall | MidiLook::Strength | MidiLook::White => theme::c(color), _ => mix_col(color, theme::PAGE.rgb, 0.7) };
    window.paint_quad(quad(r(x0, y0, w, h), Corners::all(px(theme::R2)), body, Edges::default(), transparent_black(), BorderStyle::default()));
    window.paint_quad(fill(r(x0, y0, w, head), theme::c(color)));
    crate::app::lab_text(window, cx, "Bass line", x0 + 4.0, y0 + 1.0, theme::T_XS, theme::c(theme::PAGE));
    // The bass line: (beat, pitch row from the top, length, velocity 0..1).
    let notes = [(0.0, 5, 1.4, 1.0), (1.5, 5, 0.4, 0.6), (2.0, 2, 0.9, 0.8), (3.0, 3, 0.9, 0.5), (4.0, 7, 1.4, 1.0), (5.5, 7, 0.4, 0.6),
        (6.0, 6, 0.9, 0.7), (7.0, 5, 0.9, 0.9), (8.0, 2, 1.4, 1.0), (9.5, 2, 0.4, 0.5), (10.0, 1, 0.9, 0.8), (11.0, 0, 0.9, 0.7),
        (12.0, 6, 1.4, 1.0), (13.5, 6, 0.4, 0.6), (14.0, 4, 0.9, 0.8), (15.0, 1, 0.9, 0.9)];
    let (top, bot) = (y0 + head + 3.0, y0 + h - 3.0);
    let rows = 8.0;
    let rh = ((bot - top) / rows).min(if matches!(look, MidiLook::Tall | MidiLook::Pill) { 12.0 } else { 8.0 });
    let first = top + (bot - top - rows * rh) / 2.0;
    let bw = w / 16.0;
    let note_ink = |v: f32| match look {
        MidiLook::Now => gpui::Hsla { a: 0.2 + 0.8 * v * v, ..mix_col(color, theme::WHITE.rgb, 0.15) },
        MidiLook::Light | MidiLook::Solid | MidiLook::Pill | MidiLook::Tall => mix_col(color, theme::track_ink_to(), 0.6),
        MidiLook::Strength => gpui::Hsla { a: 0.25 + 0.75 * v * v, ..mix_col(color, theme::track_ink_to(), 0.65) },
        MidiLook::White => gpui::Hsla { a: 0.85, ..theme::c(theme::WHITE) },
        _ => mix_col(color, theme::WHITE.rgb, 0.15),
    };
    if matches!(look, MidiLook::Lines) {
        for k in 0..=rows as i32 { window.paint_quad(fill(r(x0, first + k as f32 * rh, w, 1.0), theme::ca(theme::WHITE, 0.05))); }
    }
    for (beat, row, len, v) in notes {
        let (nx, ny, nw) = (x0 + beat as f32 * bw, first + row as f32 * rh, len as f32 * bw - 1.0);
        match look {
            MidiLook::Outline => window.paint_quad(quad(r(nx, ny, nw, rh - 1.0), Corners::all(px(theme::R1)), transparent_black(), Edges::all(px(theme::LINE_W)), note_ink(v), BorderStyle::default())),
            MidiLook::Pill => window.paint_quad(quad(r(nx, ny, nw, rh - 2.0), Corners::all(theme::round(rh - 2.0)), note_ink(v), Edges::default(), transparent_black(), BorderStyle::default())),
            MidiLook::Thin => window.paint_quad(fill(r(nx, ny + rh / 2.0 - 1.0, nw, 2.0), note_ink(v))),
            _ => window.paint_quad(fill(r(nx, ny, nw, rh - 1.0), note_ink(v))),
        }
    }
}

pub(super) fn midi_looks(lab: &mut Lab) -> AnyElement {
    let track = |k: usize| theme::TRACK[project::KEPT[k % project::KEPT.len()] as usize];
    let looks = [
        (MidiLook::Now, "M1 · now: dark shade, notes in the color, strength by velocity"),
        (MidiLook::Light, "M2 · the track color, dark notes (as audio clips)"),
        (MidiLook::Pill, "M2a · M2, notes as rounded pills, taller"),
        (MidiLook::Tall, "M2b · M2, taller notes"),
        (MidiLook::Strength, "M2c · M2, notes as strong as their velocity"),
        (MidiLook::White, "M2d · the track color, white notes"),
        (MidiLook::Outline, "M4 · dark shade, notes as outlines"),
        (MidiLook::Thin, "M5 · dark shade, notes as thin lines"),
        (MidiLook::Lines, "M6 · M1 with faint pitch rows"),
    ];
    let mut col = div().flex().flex_col();
    for (look, label) in looks {
        say(lab, format!("Waveform options · MIDI clips · {label}"));
        let h = theme::H_TRACK * 1.25;
        let mut r = div().flex().items_center().gap(theme::sp(2.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(0.5))
            .child(div().w(px(theme::H_TRACK * 2.5)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label));
        for k in [1usize, 0, 4] {
            let color = track(k);
            r = r.child(canvas(|_, _, _| (), move |b, _, window, cx| paint_midi_try(color, look, b, window, cx)).w(px(theme::H_TRACK * 3.5)).h(px(h)).flex_none());
        }
        col = col.child(r);
    }
    col.into_any_element()
}

// ---------- The clip's loop mark (Leo 2026-12-02, on the little circular arrow at a clip's top right: "did we change
// this loop designs? show options"). Real clips from the arrangement's painter (`paint_real`); LC1 is what it draws
// today (app/draw.rs `paint_loop_corner`). The older "loop corner" section (L1-L6) tried where the mark sits and when
// it shows; these try what it looks like.

/// A real clip as the arrangement paints it, with this waveform ink (0.75 today), for options drawn over or round it.
pub(super) fn paint_real(c: &Clip, color: u32, sound: Sound, ink: f32, b: gpui::Bounds<gpui::Pixels>, window: &mut Window, cx: &mut gpui::App) {
    crate::app::with_lab_look(ink, 1.0, || crate::app::paint_lab_clip(c, color, false, Some(peaks(sound)), false, false, false, b, window, cx));
}

#[derive(Clone, Copy, PartialEq)]
enum Mark { Now, Cycle, Arrows, Notch, Hover, Count }

fn rect(x: f32, y: f32, w: f32, h: f32) -> gpui::Bounds<gpui::Pixels> { gpui::Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(w), px(h))) }

/// Paints today's mark over with the name bar's color, so another can go in its place.
fn hide_mark(window: &mut Window, x1: f32, y0: f32, color: u32) {
    use editor_core::edit::{LOOP_GRAB, NAME_H};
    window.paint_quad(gpui::fill(rect(x1 - LOOP_GRAB - 1.0, y0 + 1.0, LOOP_GRAB - 1.0, NAME_H - 2.0), theme::c(color))); // ds-ok: inside the clip's 2 px corner
}

/// A stroked line through `pts`.
fn stroke(window: &mut Window, pts: &[(f32, f32)], ink: gpui::Hsla) {
    let mut pb = gpui::PathBuilder::stroke(px(theme::LINE_W));
    for (i, (x, y)) in pts.iter().enumerate() { let p = gpui::point(px(*x), px(*y)); if i == 0 { pb.move_to(p) } else { pb.line_to(p) } }
    if let Ok(p) = pb.build() { window.paint_path(p, ink); }
}

/// The mark at a clip's right end `x1` (top `y0`): the hairline and the drawing, as `paint_loop_corner` places them.
fn paint_mark(m: Mark, window: &mut Window, cx: &mut gpui::App, x1: f32, y0: f32, color: u32, looped: bool) {
    use editor_core::edit::{LOOP_GRAB, NAME_H};
    let ink = theme::ca(theme::PAGE, 0.85); // ds-ok: today's arrow ink
    let (mx, my) = (x1 - LOOP_GRAB / 2.0, y0 + NAME_H / 2.0);
    let hairline = |window: &mut Window| window.paint_quad(gpui::fill(rect(x1 - LOOP_GRAB, y0 + 3.0, theme::LINE_W, NAME_H - 6.0), theme::ca(theme::PAGE, 0.25))); // ds-ok: today's hairline
    match m {
        Mark::Now => {}
        Mark::Cycle => {
            // Logic's Cycle (the toolbar's loop-16): a rounded loop with a chevron on its top line, 10 x 6 here.
            hide_mark(window, x1, y0, color);
            hairline(window);
            let (hw, rad) = (5.0f32, 3.0f32); // ds-ok: Cycle at the name bar's size
            let (l, r) = (mx - hw + rad, mx + hw - rad);
            let mut pts = vec![(l, my - rad), (r, my - rad)];
            for i in 1..=12 { let a = (-90.0 + i as f32 * 15.0f32).to_radians(); pts.push((r + rad * a.cos(), my + rad * a.sin())); } // ds-ok: a half circle in 12 steps
            pts.push((l, my + rad));
            for i in 1..=12 { let a = (90.0 + i as f32 * 15.0f32).to_radians(); pts.push((l + rad * a.cos(), my + rad * a.sin())); } // ds-ok: a half circle in 12 steps
            stroke(window, &pts, ink);
            stroke(window, &[(mx - 0.5, my - rad - 1.5), (mx + 1.0, my - rad), (mx - 0.5, my - rad + 1.5)], ink); // ds-ok: the icon's chevron, scaled
        }
        Mark::Arrows => {
            // Two small arrows, one each way (the common repeat sign).
            hide_mark(window, x1, y0, color);
            hairline(window);
            let (a, b) = (mx - 4.0, mx + 4.0); // ds-ok: 8 px arrows
            stroke(window, &[(a, my - 2.0), (b, my - 2.0)], ink); // ds-ok: 2 px above the middle
            stroke(window, &[(b - 2.0, my - 4.0), (b, my - 2.0), (b - 2.0, my)], ink); // ds-ok: a 2 px head
            stroke(window, &[(b, my + 2.0), (a, my + 2.0)], ink); // ds-ok: 2 px below the middle
            stroke(window, &[(a + 2.0, my), (a, my + 2.0), (a + 2.0, my + 4.0)], ink); // ds-ok: a 2 px head
        }
        Mark::Notch => {
            // No corner drawing: a notch in the top edge where the loop starts over (at the end, and at each repeat).
            hide_mark(window, x1, y0, color);
            let notch = |window: &mut Window, x: f32| {
                let mut pb = gpui::PathBuilder::fill();
                pb.move_to(gpui::point(px(x - 3.0), px(y0))); // ds-ok: a notch 6 px wide, 4 deep
                pb.line_to(gpui::point(px(x + 3.0), px(y0))); // ds-ok: a notch 6 px wide
                pb.line_to(gpui::point(px(x), px(y0 + 4.0))); // ds-ok: 4 px deep
                pb.close();
                if let Ok(p) = pb.build() { window.paint_path(p, ink); }
            };
            notch(window, x1 - 4.0); // ds-ok: clear of the 2 px corner
        }
        Mark::Hover => if !looped { hide_mark(window, x1, y0, color) },
        Mark::Count => {
            hide_mark(window, x1, y0, color);
            let words = if looped { "×2" } else { "∞" };
            let w = if looped { 12.0 } else { 9.0 }; // ds-ok: the words' width at 10 px
            crate::app::lab_text(window, cx, words, x1 - w - 4.0, y0 + 2.0, theme::T_MICRO, theme::ca(theme::PAGE, 0.6)); // ds-ok: as the name, a little stronger
        }
    }
}

/// One option: the Bass as one clip, then the Drums looped twice (two passes, one clip).
fn paint_marked(m: Mark, window: &mut Window, cx: &mut gpui::App, b: gpui::Bounds<gpui::Pixels>, gap: f32, plain_w: f32) {
    let track = |k: usize| theme::TRACK[project::KEPT[k % project::KEPT.len()] as usize];
    let (x0, y0, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
    let (bass, drums) = (track(1), track(5));
    paint_real(&clip("lm-b", "Bass", Some(Sound::Bass)), bass, Sound::Bass, 0.75, rect(x0, y0, plain_w, h), window, cx); // ds-ok: today's ink
    paint_mark(m, window, cx, x0 + plain_w, y0, bass, false);
    // The looped clip: the same 8 beats twice; the seam's gap and the second pass's name painted over, as one clip.
    let (lx, lw) = (x0 + plain_w + gap, w - plain_w - gap);
    let half = (lw / 2.0).floor();
    let name = if m == Mark::Hover { "Drums · looped · pointer over it" } else { "Drums · looped" };
    let c = clip("lm-d", name, Some(Sound::Drums));
    paint_real(&c, drums, Sound::Drums, 0.75, rect(lx, y0, half, h), window, cx); // ds-ok: today's ink
    paint_real(&c, drums, Sound::Drums, 0.75, rect(lx + half, y0, lw - half, h), window, cx); // ds-ok: today's ink
    let seam = lx + half;
    hide_mark(window, seam, y0, drums); // the first pass's end is no clip end
    let head = editor_core::edit::NAME_H;
    window.paint_quad(gpui::fill(rect(seam - 2.0, y0, lw - half - editor_core::edit::LOOP_GRAB, head), theme::c(drums))); // ds-ok: over the 2 px corners
    window.paint_quad(gpui::fill(rect(seam, y0, 1.0, h), theme::c(drums))); // ds-ok: the 1 px gap between clips
    window.paint_quad(gpui::fill(rect(seam - 2.0, y0 + h - 2.0, 4.0, 2.0), theme::c(drums))); // ds-ok: the 2 px corners
    if m == Mark::Notch {
        let mut pb = gpui::PathBuilder::fill();
        pb.move_to(gpui::point(px(seam - 3.0), px(y0))); // ds-ok: the same notch at the repeat
        pb.line_to(gpui::point(px(seam + 3.0), px(y0))); // ds-ok: 6 px wide
        pb.line_to(gpui::point(px(seam), px(y0 + 4.0))); // ds-ok: 4 px deep
        pb.close();
        if let Ok(p) = pb.build() { window.paint_path(p, theme::ca(theme::PAGE, 0.85)); } // ds-ok: today's arrow ink
    }
    paint_mark(m, window, cx, x0 + w, y0, drums, true);
}

fn loop_marks(lab: &mut Lab) -> AnyElement {
    let opts = [
        (Mark::Now, "LC1 · now: a hairline and a circular arrow"),
        (Mark::Cycle, "LC2 · Logic's Cycle, as the toolbar's loop button (rec)"),
        (Mark::Arrows, "LC3 · two small arrows, one each way"),
        (Mark::Notch, "LC4 · no icon: a notch in the top edge where the loop starts over"),
        (Mark::Hover, "LC5 · the mark only while the pointer is over the clip or it is selected"),
        (Mark::Count, "LC6 · ∞ on a clip that can loop, the count (×2) on a looped one"),
    ];
    let mut col = div().flex().flex_col();
    for (m, label) in opts {
        say(lab, format!("Waveform options · Clip loop mark · {label}"));
        let (plain_w, gap) = (theme::H_TRACK * 3.75, theme::H_TRACK * 0.25);
        let w = plain_w + gap + theme::H_TRACK * 6.0;
        col = col.child(div().flex().items_center().gap(theme::sp(2.)).border_b_1().border_color(theme::c(theme::FILL_2)).py(theme::sp(0.5))
            .child(div().w(px(theme::H_TRACK * 4.0)).flex_none().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label))
            .child(canvas(|_, _, _| (), move |b, _, window, cx| paint_marked(m, window, cx, b, gap, plain_w)).w(px(w)).h(px(theme::H_TRACK - 2.0)).flex_none()));
    }
    col.into_any_element()
}
