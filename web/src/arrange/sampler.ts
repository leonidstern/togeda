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

import { parsePlist, b64ToText, type PlistDict, type PlistValue } from "./plist";

/** A slice file in a kit's state: the app or `togeda` puts the file's path on this Mac in its place. */
const AUDIO_REF = "togeda-audio:";

export type KitZone = { key: number; hash: string; /** dB on the zone (AUSampler's zone gain). */ gainDb?: number };
/**
 * AUSampler plays a zone 7.3 dB under the file at velocity 127 (measured on the Mac, 2026-11-30: the same on every
 * hit, by peak and RMS); each pad gets it back, so a kit sounds as loud as the audio it came from.
 */
const KIT_GAIN_DB = 7.3;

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

