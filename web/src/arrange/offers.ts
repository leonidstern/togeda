// Sound options (Leo 2026-11-30, "do recs" 1-6 on the sound options page, project files sound-options/): an agent
// offers a few sounds for one place and you step through them while the song plays, then Keep one. No track,
// scene or project copies. Three places, one list each (model.ts SoundOffer):
//  - a plug-in slot: settings (the card's sound line, ./surf.ts source "claude");
//  - a kit pad: a file for that pad (ui/Kit.tsx);
//  - a clip: other audio for the same spot, the original first (ui/Offers.tsx in the Clip View; "2 of 4" on its
//    name bar). Its place, length on the timeline, fades and name stay; only the audio changes.
// Each step plays only for you (main.tsx heardModel: the project with that option in, unsaved); Keep writes it as
// one Undo step, Back plays what was there. Clip and pad options carry a level (`db`) against the original that
// `togeda offer` measured, so they play equally loud (rec 4); Keep keeps that level.
// Agents write them with `togeda offer`.

import { Model, type FxSlot, type SoundOffer, type Track } from "./model";
import { kitPads } from "./kitTracks";


export type OfferPlace =
  | { kind: "clip"; clip: string }
  | { kind: "pad"; track: string; key: string; pad: number }
  | { kind: "fx"; track: string; key: string };

const slotOf = (m: Model, track: string, key: string): { t: Track; s: FxSlot } | null => {
  const t = m.track(track) ?? (m.masterTrack()?.id === track ? m.masterTrack() : null);
  const s = t?.fx.find((x) => x.key === key);
  return t && s ? { t, s } : null;
};

/** The options at a place, in order (a clip's and a pad's original first). */
export function offersAt(m: Model, p: OfferPlace): SoundOffer[] {
  if (p.kind === "clip") return m.clipById(p.clip)?.offers ?? [];
  const at = slotOf(m, p.track, p.key);
  const all = at?.s.offers ?? [];
  return p.kind === "pad" ? all.filter((x) => x.pad === p.pad) : all.filter((x) => x.pad === undefined);
}

/**
 * A place from words, as `togeda offer` and the agent card read them: `#<clip id or name>`, `<track>/<plug-in>`
 * (its number, name or key) or `<kit track>/<pad>` (its name or key). Tracks by name or number.
 */
export function findPlace(m: Model, ref: string): OfferPlace | null {
  if (ref.startsWith("#")) {
    const want = ref.slice(1), c = m.clipById(want) ?? m.clips().find((x) => x.name === want);
    return c ? { kind: "clip", clip: c.id } : null;
  }
  const cut = ref.lastIndexOf("/");
  if (cut <= 0) return null;
  const tn = ref.slice(0, cut).trim(), what = ref.slice(cut + 1).trim(), low = what.toLowerCase();
  const all = [...m.tracks(), ...m.returns()];
  const t = all.find((x) => x.id === tn) ?? all.find((x) => x.name.toLowerCase() === tn.toLowerCase()) ?? (/^\d+$/.test(tn) ? m.tracks()[Number(tn) - 1] : undefined)
    ?? (tn.toLowerCase() === "main" ? m.masterTrack() ?? undefined : undefined);
  if (!t) return null;
  const kit = t.fx.find((x) => x.kit);
  if (kit) {
    const pads = kitPads(m, t.id, kit);
    const pad = pads.find((p) => p.name.toLowerCase() === low) ?? (/^\d+$/.test(what) ? pads.find((p) => p.key === Number(what)) : undefined);
    if (pad) return { kind: "pad", track: t.id, key: kit.key, pad: pad.key };
  }
  const s = (/^\d+$/.test(what) ? t.fx[Number(what) - 1] : undefined) ?? t.fx.find((x) => x.key === what)
    ?? t.fx.find((x) => x.name.toLowerCase() === low) ?? t.fx.find((x) => x.name.toLowerCase().startsWith(low));
  return s ? { kind: "fx", track: t.id, key: s.key } : null;
}

/** The ticks a place's options were offered for: their `bars`, else the clip's own. */
export function barsOf(m: Model, p: OfferPlace): [number, number] | null {
  const given = offersAt(m, p).find((x) => x.bars)?.bars;
  if (given) return given;
  const c = p.kind === "clip" ? m.clipById(p.clip) : null;
  return c ? [c.span.s, c.span.s + m.lengthTicks(c)] : null;
}
