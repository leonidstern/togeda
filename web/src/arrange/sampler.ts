// Drum kits and sliced loops through Apple's AUSampler (Leo 2026-11-30, sample cutting pick 5, "do recs"): Togeda
// writes the sampler's whole state itself, one zone a key, each zone one slice file from the project's Audio Files.
//
// What the check on the Mac found (2026-11-30): AUSampler takes an XML plist as its ClassInfo; zones are
// Instrument › Layers[0] › Zones (ID, enabled, "loop enabled" false, min/max/root key, waveform 268435457 + n) and
// "file-references" maps "Sample:<waveform>" to an absolute path. It has no one-shot: a note-off ends the sample
// after the release, so the release (envelope stage 5) is 60 s, its longest, and Togeda writes each note as long as
// its slice. Keys above 120 play out of tune. A missing file throws the whole kit away for a sine, silently.
//
// So the state Togeda keeps holds no paths: each file is `togeda-audio:<sha256>`, and each Mac's app (Bridge's
// chain set-up, SongFolders) or `togeda` (its project folder) puts its own Audio Files path there before the
// sampler gets it, and refuses the slot while a file isn't on that Mac yet. What the sampler hands back is never
// kept (model.ts `kit`).

import { parsePlist, plistXml, textToB64, b64ToText, type PlistDict, type PlistValue } from "./plist";

export const SAMPLER = { id: "AU:aumu:samp:appl", name: "AUSampler", vendor: "Apple", format: "AU" } as const;
/** The first pad's key (C1 in Live's naming, GM's kick) and the highest key that plays in tune. */
export const KIT_FIRST_KEY = 36;
export const KIT_LAST_KEY = 120;
export const KIT_MAX = KIT_LAST_KEY - KIT_FIRST_KEY + 1;
/** A slice file in a kit's state: the app or `togeda` puts the file's path on this Mac in its place. */
export const AUDIO_REF = "togeda-audio:";
const WAVEFORM0 = 268435457; // 0x10000001

export type KitZone = { key: number; hash: string; /** dB on the zone (AUSampler's zone gain). */ gainDb?: number };
/**
 * AUSampler plays a zone 7.3 dB under the file at velocity 127 (measured on the Mac, 2026-11-30: the same on every
 * hit, by peak and RMS); each pad gets it back, so a kit sounds as loud as the audio it came from.
 */
export const KIT_GAIN_DB = 7.3;

const real = (n: number) => ({ real: n });
const stage = (n: number, time: number, curve = 20): PlistDict => ({ curve, stage: n, time: real(time) });

/** AUSampler's own default state (read from it on the Mac, 2026-11-30), with these zones and files in it. */
function samplerPlist(zones: KitZone[]): PlistDict {
  const conn = (ID: number, control: number, destination: number, inverse: boolean, range: PlistDict, source: number, transform: number): PlistDict =>
    ({ ID, control, destination, enabled: true, inverse, ...range, source, transform });
  const refs: PlistDict = {};
  zones.forEach((z, i) => { refs[`Sample:${WAVEFORM0 + i}`] = AUDIO_REF + z.hash; });
  return {
    "AU version": real(1),
    Instrument: {
      Layers: [{
        Amplifier: { ID: 0, enabled: true },
        Connections: [
          conn(0, 0, 816840704, false, { scale: real(12800) }, 300, 1),
          conn(1, 0, 1343225856, true, { scale: real(-96) }, 301, 2),
          conn(2, 0, 1343225856, true, { scale: real(-96) }, 7, 2),
          conn(3, 0, 1343225856, true, { scale: real(-96) }, 11, 2),
          conn(4, 0, 1344274432, false, { "max value": real(0.5080000162124634), "min value": real(-0.5080000162124634) }, 10, 1),
          conn(7, 241, 816840704, false, { "max value": real(12800), "min value": real(-12800) }, 224, 1),
          conn(8, 0, 816840704, false, { "max value": real(100), "min value": real(-100) }, 242, 1),
          conn(6, 1, 816840704, false, { "max value": real(50), "min value": real(-50) }, 268435456, 1),
          conn(5, 0, 1343225856, true, { scale: real(-96) }, 536870912, 1),
        ],
        Envelopes: [{
          ID: 0,
          // Stage 5 is the release: its longest, 60 s, so a slice plays to its end (no one-shot in AUSampler).
          Stages: [stage(0, 0), stage(1, 0, 22), stage(2, 0), stage(3, 0), { level: real(1), stage: 4 }, stage(5, 60), stage(6, 0.004999999888241291)],
          enabled: true,
        }],
        Filters: { ID: 0, cutoff: real(20000), enabled: false, resonance: real(-3) },
        ID: 0,
        LFOs: [{ ID: 0, enabled: true }],
        Oscillator: { ID: 0, enabled: true },
        Zones: zones.map((z, i): PlistDict => ({
          ID: i, enabled: true, "loop enabled": false, "max key": z.key, "min key": z.key, "root key": z.key, waveform: WAVEFORM0 + i,
          gain: real(Math.round((KIT_GAIN_DB + (z.gainDb ?? 0)) * 10) / 10),
        })),
      }],
      name: "Togeda Kit",
    },
    "coarse tune": 0,
    data: Uint8Array.from(atob("AAAAAAAAAAAAAAAEAAADhAAAAAAAAAOFAAAAAAAAA4YAAAAAAAADhwAAAAA="), (c) => c.charCodeAt(0)),
    "file-references": refs,
    "fine tune": real(0),
    gain: real(0),
    manufacturer: 1634758764,
    name: "Togeda Kit",
    output: 0,
    pan: real(0),
    subtype: 1935764848,
    type: 1635085685,
    version: 0,
    "voice count": 64,
  };
}

/** A kit's state as the project keeps it (base64 of the XML), keys checked: one zone a key, 36 to 120. */
export function kitState(zones: KitZone[]): string {
  if (!zones.length) throw new Error("A kit needs at least one sound.");
  if (zones.length > KIT_MAX) throw new Error(`A kit holds at most ${KIT_MAX} sounds (keys ${KIT_FIRST_KEY} to ${KIT_LAST_KEY}).`);
  const keys = new Set<number>();
  for (const z of zones) {
    if (!Number.isInteger(z.key) || z.key < 0 || z.key > KIT_LAST_KEY) throw new Error(`Key ${z.key}: a kit's keys go up to ${KIT_LAST_KEY} (higher ones play out of tune).`);
    if (keys.has(z.key)) throw new Error(`Key ${z.key} has two sounds.`);
    if (!/^[0-9a-f]{64}$/.test(z.hash)) throw new Error("A kit's sound is a file of the project.");
    keys.add(z.key);
  }
  return textToB64(plistXml(samplerPlist(zones)));
}

/** The files a kit's state points at (sha256), from its text: what has to be on a Mac before it plays. */
export function kitFiles(xml: string): string[] {
  return [...new Set([...xml.matchAll(new RegExp(`<string>${AUDIO_REF}([0-9a-f]{64})</string>`, "g"))].map((m) => m[1]))];
}

/**
 * The state the sampler gets on this computer: each `togeda-audio:<hash>` with `pathOf(hash)`. Gives the files
 * not here (the slot waits for them rather than playing AUSampler's sine). The same as Bridge's (SongFolders).
 */
export function localKit(state: string, pathOf: (hash: string) => string | null): { state: string; missing: string[] } {
  const xml = b64ToText(state), missing: string[] = [];
  const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  const out = xml.replace(new RegExp(`<string>${AUDIO_REF}([0-9a-f]{64})</string>`, "g"), (all, h: string) => {
    const p = pathOf(h);
    if (!p) { missing.push(h); return all; }
    return `<string>${esc(p)}</string>`;
  });
  return { state: textToB64(out), missing };
}

/** A kit's zones back from its state (kitState's own XML): key, file and level, in key order; [] when it isn't one. */
export function kitZones(state: string | null | undefined): KitZone[] {
  if (!state) return [];
  try {
    const root = parsePlist(b64ToText(state)) as PlistDict;
    const refs = (root["file-references"] ?? {}) as PlistDict;
    const layer = (((root.Instrument as PlistDict)?.Layers as PlistDict[]) ?? [])[0];
    const num = (v: PlistValue | undefined) => (typeof v === "number" ? v : v && typeof v === "object" && "real" in v ? (v as { real: number }).real : 0);
    return ((layer?.Zones as PlistDict[]) ?? []).flatMap((z) => {
      const ref = refs[`Sample:${num(z.waveform)}`];
      const hash = typeof ref === "string" && ref.startsWith(AUDIO_REF) ? ref.slice(AUDIO_REF.length) : "";
      if (!/^[0-9a-f]{64}$/.test(hash)) return [];
      return [{ key: num(z["min key"]), hash, gainDb: Math.round((num(z.gain) - KIT_GAIN_DB) * 10) / 10 }];
    }).sort((a, b) => a.key - b.key);
  } catch { return []; }
}

/** Whether a slot plays a Togeda kit (AUSampler with Togeda's state). */
export const isKit = (s: { plugin: string; kit?: boolean }) => s.plugin === SAMPLER.id && !!s.kit;

/**
 * A pad's file: a 24-bit PCM WAV at 48 kHz. Not 32-bit float: AUSampler streams float WAVs with gaps from about
 * 0.43 s on (measured on the Mac, 2026-11-30, in Togeda's host and in AVAudioEngine alike; 16 and 24-bit play whole).
 */
export function padWav(chs: Float32Array[], rate = 48000): Uint8Array {
  const k = chs.length, n = chs[0].length, data = n * 3 * k, b = new Uint8Array(44 + data), v = new DataView(b.buffer);
  const tag = (o: number, s: string) => { for (let i = 0; i < 4; i++) b[o + i] = s.charCodeAt(i); };
  tag(0, "RIFF"); v.setUint32(4, 36 + data, true); tag(8, "WAVE");
  tag(12, "fmt "); v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, k, true);
  v.setUint32(24, rate, true); v.setUint32(28, rate * 3 * k, true); v.setUint16(32, 3 * k, true); v.setUint16(34, 24, true);
  tag(36, "data"); v.setUint32(40, data, true);
  for (let i = 0, o = 44; i < n; i++) for (let c = 0; c < k; c++, o += 3) {
    const x = Math.max(-1, Math.min(1, chs[c][i])), q = Math.round(x < 0 ? x * 0x800000 : x * 0x7fffff) & 0xffffff;
    b[o] = q & 0xff; b[o + 1] = (q >> 8) & 0xff; b[o + 2] = (q >> 16) & 0xff;
  }
  return b;
}

/** A pad's fades: 2 ms at 48 kHz. Pads cut inside sound crossfade over it, so back to back they play the audio whole. */
export const PAD_FADE = 96;

/**
 * A piece's audio as its pad plays it, from the clip's file `src` (channels): from its cut, faded in over
 * PAD_FADE (not at the file's start: a hit right there), and on past its end cut by PAD_FADE, faded out there,
 * so the next pad's fade-in and this fade-out cross at the cut (the slice check, 2026-11-30: pads that each faded
 * inside their own cut left a 4 ms dip at every cut inside sound). At its clip's end it fades out inside.
 */
export function padSlice(src: Float32Array[], p: { clip: { span: { o: number; n: number } }; a: number; b: number }): Float32Array[] {
  const n = src[0]?.length ?? 0, a = Math.max(0, Math.min(n, p.a)), end = Math.min(n, p.clip.span.o + p.clip.span.n);
  const b0 = Math.max(a, Math.min(n, p.b)), on = b0 < end && b0 + PAD_FADE <= n, b = on ? b0 + PAD_FADE : b0;
  const fin = a > 0 ? Math.min(PAD_FADE, Math.floor((b0 - a) / 4)) : 0, fout = on ? PAD_FADE : Math.min(PAD_FADE, Math.floor((b0 - a) / 4));
  return src.map((ch) => {
    const r = ch.slice(a, b);
    for (let k = 0; k < fin; k++) r[k] *= k / fin;
    for (let k = 0; k < fout; k++) r[r.length - 1 - k] *= (k + (on ? 1 : 0)) / fout; // with the next pad's k / fin: 1 all through
    return r;
  });
}
