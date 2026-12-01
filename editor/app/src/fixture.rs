//! A small made-up project on disk, written the way the page writes one (web/src/arrange/songFile.ts: a zip with
//! `togeda.json` and `song.loro`, next to an `Audio Files` folder), for tests and screenshots.
//! Three audio tracks play two generated WAV files, one MIDI track holds a riff.
use anyhow::Result;
use loro::{ExportMode, LoroDoc, LoroMap, LoroValue, TreeParentId};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const RATE: u32 = 48000;
pub const BPM: f64 = 120.0;
const PPQ: f64 = 960.0;

pub struct Fixture {
    pub folder: PathBuf,
    pub togeda: PathBuf,
    /// (file name, sha256) of each generated sound.
    pub sounds: Vec<(String, String)>,
}

/// A 16-bit stereo WAV: `secs` seconds of a chord, every beat a decaying hit (so the waveform has a shape).
fn wav(secs: f64, freqs: &[f64], amp: f64) -> Vec<u8> {
    let frames = (secs * RATE as f64) as usize;
    let mut b = Vec::with_capacity(44 + frames * 4);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + frames as u32 * 4).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 4).to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(frames as u32 * 4).to_le_bytes());
    let beat = RATE as f64 * 60.0 / BPM;
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        let phase = (i as f64 % beat) / beat;
        let env = 0.25 + 0.75 * (-3.0 * phase).exp();
        let bar = (i as f64 / (beat * 4.0)) as u32;
        let swell = 0.6 + 0.4 * ((bar % 3) as f64 / 2.0);
        let v: f64 = freqs.iter().map(|f| (2.0 * std::f64::consts::PI * f * t).sin()).sum::<f64>() / freqs.len() as f64;
        let s = (amp * env * swell * v * 32767.0).round() as i16;
        b.extend_from_slice(&s.to_le_bytes());
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

fn val<T: Into<LoroValue>>(v: T) -> LoroValue {
    v.into()
}
fn span(t: &str, s: f64, n: f64) -> LoroValue {
    let m: HashMap<String, LoroValue> = [("t", val(t)), ("s", val(s)), ("o", val(0.0)), ("n", val(n))].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    LoroValue::from(m)
}

pub fn make_project(root: &Path, name: &str) -> Result<Fixture> {
    let folder = root.join(name);
    let audio = folder.join("Audio Files");
    std::fs::create_dir_all(&audio)?;
    std::fs::create_dir_all(folder.join("Bounced Files"))?;
    let files = [("Chords.wav", wav(16.0, &[220.0, 277.18, 329.63], 0.7)), ("Bass.wav", wav(16.0, &[55.0, 110.0], 0.8))];
    let mut sounds = vec![];
    for (n, b) in &files {
        std::fs::write(audio.join(n), b)?;
        sounds.push((n.to_string(), hex::encode(Sha256::digest(b))));
    }
    let (chords, bass) = (sounds[0].1.clone(), sounds[1].1.clone());

    let doc = LoroDoc::new();
    doc.set_peer_id(1)?;
    let tree = doc.get_tree("structure");
    let clips = doc.get_map("clips");
    let meta = doc.get_map("meta");
    meta.insert("bpm", BPM)?;
    meta.insert("rate", RATE as f64)?;
    let mut ids = vec![];
    for (i, (n, midi)) in [("Chords", false), ("Pad", false), ("Bass", false), ("Lead", true)].into_iter().enumerate() {
        let id = tree.create(TreeParentId::Root)?;
        let d = tree.get_meta(id)?;
        let sid = id.to_string();
        d.insert("id", sid.as_str())?;
        d.insert("kind", "audio")?;
        d.insert("name", n)?;
        d.insert("color", project::next_color(i as usize))?;
        d.insert("volumeDb", if n == "Pad" { -6.0 } else { 0.0 })?;
        d.insert("pan", 0.0)?;
        d.insert("mute", false)?;
        if midi {
            d.insert("midi", true)?;
        }
        ids.push(sid);
    }
    doc.commit();
    let beat_frames = RATE as f64 * 60.0 / BPM;
    let mut ct = 0.0;
    let audio_clip = |t: &str, name: &str, hash: &str, beat: f64, beats: f64, ct: &mut f64| -> Result<()> {
        let m = clips.insert_container(format!("c{}", *ct as i64).as_str(), LoroMap::new())?;
        m.insert("kind", "audio")?;
        m.insert("span", span(t, beat * PPQ, (beats * beat_frames).round()))?;
        m.insert("name", name)?;
        m.insert("blob", hash)?;
        m.insert("gainDb", 0.0)?;
        m.insert("ct", *ct)?;
        m.insert("deleted", LoroValue::Null)?;
        *ct += 1.0;
        Ok(())
    };
    audio_clip(&ids[0], "Chords A", &chords, 0.0, 16.0, &mut ct)?;
    audio_clip(&ids[0], "Chords B", &chords, 16.0, 8.0, &mut ct)?;
    audio_clip(&ids[1], "Pad", &chords, 8.0, 16.0, &mut ct)?;
    audio_clip(&ids[2], "Bass 1", &bass, 4.0, 12.0, &mut ct)?;
    audio_clip(&ids[2], "Bass 2", &bass, 20.0, 4.0, &mut ct)?;
    // The riff: a MIDI clip is a steady 120 BPM source (model.ts), notes `n:<id>` = [pitch, tick, length, velocity].
    for (k, start) in [0.0, 8.0].into_iter().enumerate() {
        let m = clips.insert_container(format!("m{k}").as_str(), LoroMap::new())?;
        m.insert("kind", "audio")?;
        m.insert("midi", true)?;
        m.insert("wb", 120.0)?;
        m.insert("span", span(&ids[3], start * PPQ, (8.0 * RATE as f64 * 60.0 / 120.0).round()))?;
        m.insert("name", format!("Riff {}", k + 1).as_str())?;
        m.insert("blob", LoroValue::Null)?;
        m.insert("gainDb", 0.0)?;
        m.insert("ct", ct)?;
        m.insert("deleted", LoroValue::Null)?;
        ct += 1.0;
        for (j, p) in [60, 64, 67, 72, 67, 64, 62, 65].into_iter().enumerate() {
            let v: Vec<LoroValue> = vec![val(p as i64), val(j as f64 * PPQ), val(PPQ), val(100i64)];
            m.insert(format!("n:{k}{j}").as_str(), LoroValue::from(v))?;
        }
    }
    doc.commit();
    let snap = doc.export(ExportMode::Snapshot)?;

    let togeda = folder.join(format!("{name}.togeda"));
    let mut z = zip::ZipWriter::new(std::fs::File::create(&togeda)?);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    z.start_file("togeda.json", opts)?;
    z.write_all(serde_json_info(name).as_bytes())?;
    z.start_file("song.loro", opts)?;
    z.write_all(&snap)?;
    z.finish()?;
    Ok(Fixture { folder, togeda, sounds })
}

fn serde_json_info(name: &str) -> String {
    format!(r#"{{"format":1,"project":"00000000-0000-4000-8000-0000000000a2","name":"{name}","at":0}}"#)
}
