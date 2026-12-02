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
enum Sound { Drums, Bass, Keys, Vocal, Pad, Quiet, Loud }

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

fn peaks(s: Sound) -> Peaks {
    static ALL: OnceLock<Vec<(Sound, Peaks)>> = OnceLock::new();
    ALL.get_or_init(|| SOUNDS.iter().map(|(s, _)| (*s, peaks_of(&signal(*s)))).collect())
        .iter().find(|(k, _)| *k == s).map(|(_, p)| p.clone()).unwrap()
}

fn clip(id: &str, name: &str, sound: Option<Sound>) -> Clip {
    Clip {
        id: id.into(), name: name.into(), start_beats: 0.0, len_beats: BEATS, hash: sound.map(|_| format!("lab-{id}")),
        notes: vec![], vel: vec![], repeats: vec![], color: None, mute: false, lock: false, fades: None, gain: vec![],
    }
}

/// What a row draws: the clip, its track's color, and how it sits.
#[derive(Clone)]
struct Shown { c: Clip, color: u32, midi: bool, sound: Option<Sound>, take: bool, folded: bool, handles: bool }

fn shown(c: Clip, color: u32, sound: Option<Sound>) -> Shown { Shown { c, color, midi: false, sound, take: false, folded: false, handles: false } }

fn draw(s: Shown, w: f32, h: f32) -> AnyElement {
    canvas(|_, _, _| (), move |b, _, window, cx| {
        crate::app::paint_lab_clip(&s.c, s.color, s.midi, s.sound.map(peaks), s.take, s.folded, s.handles, b, window, cx)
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
    let mut s = base("long", "Bring Back Tracks from Before Anna's notes, version 3 (the long name)");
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
