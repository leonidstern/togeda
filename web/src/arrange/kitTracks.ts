// A kit track's pads, as Togeda made them (Leo 2026-11-30, sound groups; the kit card's grid): its AUSampler zones
// named by the track each pad came from (`kitFrom`). Made and changed in the Togeda app (editor_core) and by
// `togeda kit`; the browser only reads them, for an agent's sound offers on a pad (./offers.ts).

import type { Model } from "./model";
import { kitZones } from "./sampler";

export type KitPad = { key: number; hash: string; gainDb: number; name: string; from: string | null };

/**
 * A kit's pads, from its state (sampler.ts kitZones): named as Combine into Kit named them (`kitFrom`), else by
 * their file ("Loop Kick" in "Loop Kit" → "Kick").
 */
export function kitPads(m: Model, trackId: string, slot: { state?: string | null }): KitPad[] {
  const t = m.track(trackId), from = m.kitSources(trackId), files = m.files();
  const base = (t?.name ?? "").replace(/ Kit$/, "");
  return kitZones(slot.state).map((z) => {
    const src = from.find((k) => k.key === z.key);
    const file = files.find((f) => f.hash === z.hash)?.name.replace(/\.wav$/i, "") ?? `Pad ${z.key}`;
    const name = src?.name ?? (base && file.startsWith(`${base} `) ? file.slice(base.length + 1) : file);
    return { key: z.key, hash: z.hash, gainDb: z.gainDb ?? 0, name, from: src ? src.track : null };
  });
}
