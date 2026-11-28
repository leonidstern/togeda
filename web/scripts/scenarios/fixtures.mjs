// The scenario fixtures F1 to F10 (perf-test scenarios.md, "Fixtures"),
// made here from sine waves, clicks and noise so every result is measurable.
// Nothing is downloaded. Each is made once into the fixtures folder and its
// truth (hit times, cut frames, time stamps) kept beside it in truth.json.
// The picture (F6) needs ffmpeg; the rest is plain Node.

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const R = 48000;
const VERSION = 7; // bump when a fixture changes, so old folders are made again

/** A WAV (16-bit PCM unless `bits` says 24) from fill(i, c) in -1..1; `stamp` (seconds since midnight) adds a bext chunk. */
export function wav({ seconds, frames = Math.round(seconds * R), ch = 1, bits = 16, rate = R, stamp = null, fill }) {
  const bps = bits / 8, data = frames * ch * bps;
  const bext = stamp === null ? null : (() => {
    const b = Buffer.alloc(8 + 602);
    b.write("bext", 0); b.writeUInt32LE(602, 4);
    b.write("Scenario fixture", 8); b.write("Togeda tests", 8 + 256);
    b.write("2026-10-29", 8 + 320); b.write("12:00:00", 8 + 330);
    const ref = Math.round(stamp * rate);
    b.writeUInt32LE(ref % 2 ** 32, 8 + 338); b.writeUInt32LE(Math.floor(ref / 2 ** 32), 8 + 342);
    b.writeUInt16LE(1, 8 + 346);
    return b;
  })();
  const head = Buffer.alloc(36);
  head.write("RIFF", 0); head.writeUInt32LE(4 + 24 + (bext?.length ?? 0) + 8 + data, 4); head.write("WAVE", 8);
  head.write("fmt ", 12); head.writeUInt32LE(16, 16); head.writeUInt16LE(1, 20); head.writeUInt16LE(ch, 22);
  head.writeUInt32LE(rate, 24); head.writeUInt32LE(rate * ch * bps, 28); head.writeUInt16LE(ch * bps, 32); head.writeUInt16LE(bits, 34);
  const dh = Buffer.alloc(8); dh.write("data", 0); dh.writeUInt32LE(data, 4);
  const body = Buffer.alloc(data);
  for (let i = 0; i < frames; i++) for (let c = 0; c < ch; c++) {
    const v = Math.max(-1, Math.min(1, fill(i, c)));
    const p = (i * ch + c) * bps;
    if (bits === 24) body.writeIntLE(Math.round(v * 8388607), p, 3); else body.writeInt16LE(Math.round(v * 32767), p);
  }
  return Buffer.concat([head, ...(bext ? [bext] : []), dh, body]);
}

// A seeded random, so every folder of fixtures is the same.
function rng(seed) { let s = seed >>> 0; return () => ((s = (s * 1664525 + 1013904223) >>> 0) / 2 ** 32); }
const tone = (hz, i, rate = R) => Math.sin((2 * Math.PI * hz * i) / rate);
const env = (t, a, len) => (t < 0 || t >= len ? 0 : Math.min(1, t / a) * Math.min(1, (len - t) / 0.01));

/** A drum hit's sound at t seconds after it (kick, snare, hat). */
function hit(kind, t, noise) {
  if (t < 0 || t > 0.25) return 0;
  if (kind === "kick") return Math.sin(2 * Math.PI * (55 * t + 90 * (1 - Math.exp(-t * 30)) / 30)) * Math.exp(-t * 14) * 0.9;
  if (kind === "snare") return (noise() * 2 - 1) * Math.exp(-t * 28) * 0.6 + Math.sin(2 * Math.PI * 190 * t) * Math.exp(-t * 20) * 0.3;
  return (noise() * 2 - 1) * Math.exp(-t * 90) * 0.4;
}

const PICTURES = ["F6_Picture_v1.mp4", "F6_Picture_v2.mp4"];

/** F6 (needs ffmpeg): sets truth.F6, to its facts or to { error }; adds the files it made to `files`. */
function pictures(dir, files, truth) {
  delete truth.F6;
  // F6: the picture at 23.976 fps from 00:59:58:00: a white 2-pop frame (and a 1 kHz 1-frame beep) at 00:59:58:00,
  // first frame of action at 01:00:00:00, hard color cuts at known frames; guide audio beeps on each cut. 40 s.
  // v2: 48 frames out at 01:00:20:00 and 24 frames in (black) at 01:00:30:00.
  try {
    const fps = 24000 / 1001;
    const cutsV1 = [0, 1, 48, 168, 360, 528, 720, 912]; // frames from the start (00:59:58:00): 2-pop, black, then scenes
    const total = 960;
    const segs = (cuts, total) => cuts.map((f, k) => [f, (cuts[k + 1] ?? total) - f]);
    const colors = ["white", "black", "0x3d348b", "0xf18701", "0x7678ed", "0xf7b801", "0xf35b04", "0x2a9d8f", "0x264653", "0x9b2226"];
    const make = (name, cuts, total) => {
      const s = segs(cuts, total);
      const v = s.map(([, n], k) => `color=c=${colors[k % colors.length]}:s=320x180:r=24000/1001,trim=end_frame=${n},setpts=PTS-STARTPTS[v${k}]`).join(";");
      const beeps = cuts.filter((f) => f !== 1).map((f) => `between(t,${(f / fps).toFixed(4)},${((f + 1) / fps).toFixed(4)})`).join("+");
      const graph = `${v};${s.map((_, k) => `[v${k}]`).join("")}concat=n=${s.length}:v=1:a=0[v];sine=frequency=1000:sample_rate=48000:duration=${(total / fps).toFixed(4)},volume='if(${beeps},0.7,0)':eval=frame,aformat=channel_layouts=stereo[a]`;
      execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-filter_complex", graph, "-map", "[v]", "-map", "[a]",
        "-c:v", "libvpx-vp9", "-b:v", "200k", "-deadline", "realtime", "-cpu-used", "8", "-c:a", "libopus", "-b:a", "96k", "-shortest", "-timecode", "00:59:58:00", join(dir, name)]);
      files.push(name);
    };
    make("F6_Picture_v1.mp4", cutsV1, total);
    // v2: 48 frames out at frame 528 (01:00:20:00 is frame 528 = 22 s after 00:59:58:00), 24 in at 720 (01:00:30:00) of v1 = 672 of v2.
    const cutsV2 = [0, 1, 48, 168, 360, 528, 672, 696, 888];
    make("F6_Picture_v2.mp4", cutsV2, total - 48 + 24);
    truth.F6 = { fps: "23.976", start: "00:59:58:00", cuts: cutsV1, frames: total, v2: { cuts: cutsV2, frames: total - 24, out: { at: 528, n: 48 }, in: { at: 672, n: 24 } } };
  } catch (e) {
    truth.F6 = { error: `ffmpeg: ${String(e.message ?? e).split("\n")[0]}` };
  }
}

/** Makes every fixture into `dir` (skipped when they're already there). Returns paths and truth. */
export function fixtures(dir) {
  mkdirSync(dir, { recursive: true });
  const truthFile = join(dir, "truth.json");
  if (existsSync(truthFile)) {
    const t = JSON.parse(readFileSync(truthFile, "utf8"));
    if (t.version === VERSION && t.files.every((f) => existsSync(join(dir, f)))) {
      // The audio is kept; the picture is tried again until both files were made (no ffmpeg last time, or v2 failed).
      if (!t.F6 || t.F6.error || !PICTURES.every((f) => existsSync(join(dir, f)))) {
        const files = t.files.filter((f) => !PICTURES.includes(f));
        pictures(dir, files, t);
        t.files = files;
        writeFileSync(truthFile, JSON.stringify(t, null, 1));
      }
      return { dir, ...t, path: (f) => join(dir, f) };
    }
  }
  const files = [], truth = { version: VERSION };
  const put = (name, buf) => { writeFileSync(join(dir, name), buf); files.push(name); };

  // F1: 3 vocal takes of the same 16 bars at 120 BPM (32 s), a different note per take, so the chosen take is audible.
  truth.F1 = { bpm: 120, bars: 16, hz: [330, 440, 550] };
  truth.F1.hz.forEach((hz, k) => put(`F1_Vocal_Take${k + 1}.wav`, wav({ seconds: 32, fill: (i) => {
    const t = i / R, phrase = t % 2; // a 1.5 s phrase every bar, a breath between
    return phrase < 1.5 ? tone(hz, i) * 0.4 * env(phrase, 0.02, 1.5) : 0;
  } })));

  // F2: drums at 100 BPM, 8 bars (19.2 s), one hit per 8th; each hit off the grid by ±10-25 ms, the same on every mic.
  {
    const bpm = 100, eighth = 30 / bpm, n = 64, rnd = rng(2);
    const hits = Array.from({ length: n }, (_, k) => {
      const err = (10 + rnd() * 15) / 1000 * (rnd() < 0.5 ? -1 : 1);
      return { grid: k * eighth, at: Math.max(0, k * eighth + (k ? err : 0)), kind: k % 4 === 0 ? "kick" : k % 4 === 2 ? "snare" : "hat" };
    });
    truth.F2 = { bpm, bars: 8, hits };
    const mics = { Kick: ["kick"], Snare: ["snare"], Hat: ["hat"], "OH L": ["kick", "snare", "hat"], "OH R": ["kick", "snare", "hat"], Room: ["kick", "snare", "hat"] };
    for (const [mic, kinds] of Object.entries(mics)) {
      const noise = rng([...mic].reduce((a, c) => a * 31 + c.charCodeAt(0), 7)), gain = mic === "Room" ? 0.5 : mic.startsWith("OH") ? 0.7 : 1;
      const x = new Float32Array(Math.round(19.2 * R));
      for (const h of hits) {
        if (!kinds.includes(h.kind)) continue;
        const s = Math.round(h.at * R);
        for (let i = 0; i < 0.25 * R && s + i < x.length; i++) x[s + i] += hit(h.kind, i / R, noise) * gain;
      }
      put(`F2_${mic.replace(" ", "_")}.wav`, wav({ frames: x.length, fill: (i) => x[i] }));
    }
  }

  // F5 lead vocal (MX-03): 16 bars at 120 BPM, a 1.5 s phrase each bar at -12 dBFS RMS; three loud words (+6 dB,
  // 0.5 s from 0.5 s into bars 3, 7 and 11) and two loud breaths (noise, 0.3 s from 1.6 s into bars 5 and 9).
  {
    const words = [2, 6, 10].map((b) => [b * 2 + 0.5, b * 2 + 1]), breaths = [4, 8].map((b) => [b * 2 + 1.6, b * 2 + 1.9]);
    truth.F5 = { words, breaths };
    const noise = rng(5);
    put("F5_LeadVox.wav", wav({ seconds: 32, fill: (i) => {
      const t = i / R, phrase = t % 2, loud = words.some(([a, b]) => t >= a && t < b) ? 2 : 1;
      if (phrase < 1.5) return tone(220, i) * 0.35 * loud * env(phrase, 0.02, 1.5);
      const br = breaths.find(([a, b]) => t >= a && t < b);
      return br ? (noise() * 2 - 1) * 0.12 * env(t - br[0], 0.01, 0.3) : 0;
    } }));
  }

  // F3: loops. Drums at 90 BPM (4 bars), synth at 128 (2 bars), bass at 100 with no tempo in its name (4 bars), a 45 s loop at 120.
  {
    const clickLoop = (bpm, bars, hz) => (i) => { const beat = 60 / bpm, t = (i / R) % beat; return t < 0.04 ? tone(hz, i) * (1 - t / 0.04) * 0.8 : 0; };
    put("Drums_90bpm.wav", wav({ seconds: (4 * 4 * 60) / 90, fill: clickLoop(90, 4, 120) }));
    put("Synth_128.wav", wav({ seconds: (2 * 4 * 60) / 128, fill: clickLoop(128, 2, 880) }));
    put("BassLine.wav", wav({ seconds: (4 * 4 * 60) / 100, fill: clickLoop(100, 4, 60) }));
    put("Pad_120bpm_long.wav", wav({ seconds: 45, fill: clickLoop(120, 22.5, 300) }));
    truth.F3 = { drums: 90, synth: 128, bass: 100, long: 120 };
  }

  // F7: SFX as BWF, stamped at 01:00:10:00 and on (seconds since midnight). The door's impact is 180 ms in.
  {
    const door = 3610, steps = [3612, 3612.5, 3613, 3613.5];
    put("F7_Door_Slam.wav", wav({ seconds: 1, stamp: door, fill: (i) => { const t = i / R - 0.18; return t >= 0 ? Math.sin(2 * Math.PI * 70 * t) * Math.exp(-t * 12) * 0.9 : (i / R > 0.1 ? 0.02 * tone(2000, i) : 0); } }));
    put("F7_Footstep.wav", wav({ seconds: 0.3, stamp: steps[0], fill: (i) => { const t = i / R - 0.02; return t >= 0 ? Math.sin(2 * Math.PI * 140 * t) * Math.exp(-t * 40) * 0.7 : 0; } }));
    put("F7_Whoosh.wav", wav({ seconds: 1.5, stamp: 3615, fill: (i) => tone(400 + 600 * (i / R), i) * 0.3 * env(i / R, 0.5, 1.5) }));
    truth.F7 = { door, impact: 0.18, steps, whoosh: 3615 };
  }

  // F8: a 2-mic podcast, 60 s: host and guest take turns (speech as pitched bursts), bleed of the other at -30 dB,
  // 4 "um"s (0.4 s, 150 Hz hum) and one flubbed sentence of 6 s on the host; pauses between turns.
  {
    const turns = [], rnd = rng(8);
    let t = 1;
    while (t < 56) { const who = turns.length % 2, len = 3 + rnd() * 3; turns.push({ who, s: t, e: t + len }); t += len + 0.6 + rnd() * 0.8; }
    const ums = [8.2, 21.7, 34.1, 47.3].map((s) => ({ s, e: s + 0.4 }));
    const flub = { s: 26, e: 32 };
    truth.F8 = { seconds: 60, turns, ums, flub, bleedDb: -30 };
    const speech = (who, i) => { const tt = i / R; const on = turns.some((x) => x.who === who && tt >= x.s && tt < x.e && !(who === 0 && tt >= flub.s && tt < flub.e));
      const um = who === 0 && ums.some((u) => tt >= u.s && tt < u.e);
      const fl = who === 0 && tt >= flub.s && tt < flub.e;
      return (on ? tone(who ? 220 : 160, i) * (0.5 + 0.3 * Math.sin(2 * Math.PI * 4 * tt)) * 0.6 : 0) + (um ? tone(150, i) * 0.3 : 0) + (fl ? tone(180, i) * 0.5 : 0); };
    for (const [who, name] of [[0, "Host"], [1, "Guest"]]) {
      const own = who === 1 ? 0.5 : 1; // the guest is quiet: DE-03 brings them up
      put(`F8_${name}.wav`, wav({ seconds: 60, fill: (i) => speech(who, i) * own + speech(1 - who, i) * 10 ** (-30 / 20) }));
    }
  }

  // F9: stems "from Pro Tools": 12 of 40 s, all from 0, plus a 12 s riser. Each starts with a click at 0 so its start can be measured.
  {
    const names = ["Kick", "Snare", "Hats", "Toms", "OH", "Room", "Bass", "Gtr_L", "Gtr_R", "Keys", "Pad", "Vox"];
    names.forEach((n, k) => put(`${String(k + 1).padStart(2, "0")}_${n}.wav`, wav({ seconds: 40, fill: (i) => (i < 48 ? 0.9 : tone(80 + 40 * k, i) * 0.2) })));
    put("13_FX_Riser.wav", wav({ seconds: 12, fill: (i) => (i < 48 ? 0.9 : tone(200 + 60 * (i / R), i) * 0.25) }));
    truth.F9 = { bpm: 94, stems: 13, seconds: 40, riser: 12 };
  }

  // The composer's cue 1M1 (CP-03): a 38 s pad laid at frame 48 of the picture, with its final hit (a low boom) on v1 frame 912.
  {
    const fps = 24000 / 1001, hitAt = (912 - 48) / fps;
    put("F6_Cue_1M1.wav", wav({ seconds: 38, fill: (i) => { const t = i / R, h = t - hitAt;
      return (tone(220, i) + tone(330, i)) * 0.12 * env(t, 0.5, 38) + (h >= 0 ? Math.sin(2 * Math.PI * 60 * h) * Math.exp(-h * 6) * 0.8 : 0); } }));
    truth.cue = { at: 48, hit: hitAt };
  }

  pictures(dir, files, truth);

  truth.files = files;
  writeFileSync(truthFile, JSON.stringify(truth, null, 1));
  return { dir, ...truth, path: (f) => join(dir, f) };
}
