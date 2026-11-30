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
// Agents write them with `togeda offer` (web/scripts/headless/togeda.ts).

import { Model, type Clip, type FxParamInfo, type FxSlot, type PresetRef, type SoundOffer, type Track } from "./model";
import { kitState, kitZones } from "./sampler";
import { kitPads } from "./kitTracks";

/** At most this many options a place, besides the original. */
export const MAX_OFFERS = 8;
/** Plug-in settings an agent offered show as this folder on the card's line (surf.ts). */
export const OFFER_FOLDER = "Claude";

export type OfferPlace =
  | { kind: "clip"; clip: string }
  | { kind: "pad"; track: string; key: string; pad: number }
  | { kind: "fx"; track: string; key: string };

export const placeKey = (p: OfferPlace) => p.kind === "clip" ? `clip:${p.clip}` : p.kind === "pad" ? `pad:${p.track}/${p.key}/${p.pad}` : `fx:${p.track}/${p.key}`;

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

/** The option that plays now: a clip's `offerOn`, a pad's `padOn`; for a plug-in, the one its preset names. */
export function onAt(m: Model, p: OfferPlace): string | null {
  const list = offersAt(m, p);
  if (!list.length) return null;
  if (p.kind === "clip") return m.clipById(p.clip)?.offerOn ?? list[0].id;
  const at = slotOf(m, p.track, p.key);
  if (p.kind === "pad") {
    const id = at?.s.padOn?.[String(p.pad)];
    return id && list.some((x) => x.id === id) ? id : list[0].id;
  }
  const ref = at?.s.preset;
  return ref?.factory && ref.folder === OFFER_FOLDER ? list.find((x) => x.name === ref.name)?.id ?? null : null;
}

/** The fields a clip gets for option `x`, from what it plays now (`on`): trims since carry over, in x's own frames. */
export function clipAudioFor(c: Clip, on: SoundOffer | undefined, x: SoundOffer) {
  // Warped: a beat of `on` is wb_on frames-per-beat apart from x's, so trims and length scale by the tempos.
  const warped = !!c.warp?.on;
  const wbOn = on?.wb ?? c.wb, wbX = x.wb ?? c.wb;
  const r = warped && wbOn && wbX ? wbOn / wbX : 1;
  const d = on ? c.span.o - (on.o ?? 0) : 0; // trimmed since it was offered, in on's frames
  return {
    id: x.id, blob: x.b!, o: Math.max(0, (x.o ?? 0) + d * r), n: c.span.n * r,
    wb: x.wb ?? c.wb, ch: x.ch ?? null, wm: x.wm ?? [],
    gainDb: Math.round((c.gainDb - (on?.db ?? 0) + (x.db ?? 0)) * 10) / 10,
  };
}

/**
 * Puts option `id` in at a place, for a person's own hearing (a fork) or for good (Keep, `togeda offer --keep`).
 * A plug-in's settings come from `state` (its option's inline or stored settings, read by the caller). No commit
 * for clips and pads; plug-in settings commit as setFxState does. Returns what changed, or null.
 */
export function useOffer(m: Model, p: OfferPlace, id: string, state?: string | null): string | null {
  const list = offersAt(m, p), x = list.find((o) => o.id === id);
  if (!x) return null;
  const onId = onAt(m, p), on = list.find((o) => o.id === onId);
  if (p.kind === "clip") {
    const c = m.clipById(p.clip);
    if (!c || !x.b) return null;
    m.setOfferAudio(c.id, clipAudioFor(c, on, x));
    return `${c.name}: ${x.name}`;
  }
  const at = slotOf(m, p.track, p.key);
  if (!at) return null;
  if (p.kind === "pad") {
    const zones = kitZones(at.s.state), z = zones.find((q) => q.key === p.pad);
    if (!z || !x.b) return null;
    z.hash = x.b;
    z.gainDb = Math.max(-60, Math.min(12, Math.round(((z.gainDb ?? 0) - (on?.db ?? 0) + (x.db ?? 0)) * 10) / 10));
    m.setPadOn(p.track, p.key, p.pad, x.id);
    m.setKit(p.track, p.key, kitState(zones), false);
    return `${at.t.name} pad ${p.pad}: ${x.name}`;
  }
  const data = state ?? x.st ?? null;
  const params: (FxParamInfo & { v: number })[] = (at.s.info ?? []).map((i) => ({ ...i, v: x.p?.[i.id] ?? at.s.params[i.id] ?? 0 }));
  const ref: PresetRef = { id: null, name: x.name, by: m.user, factory: true, base: null, folder: OFFER_FOLDER };
  m.setSurfed(p.track, p.key, ref, undefined);
  if (x.sh && !data) m.setFxStateHash(p.track, p.key, at.s.plugin, x.sh, params);
  else if (data) m.setFxState(p.track, p.key, at.s.plugin, data, params);
  else return null;
  return `${at.s.name}: ${x.name}`;
}

/** What a place is called in words ("Hat Loop", "Drums Kit pad 38", "Keys Omnisphere"). */
export function placeName(m: Model, p: OfferPlace): string {
  if (p.kind === "clip") return m.clipById(p.clip)?.name || "a clip";
  const at = slotOf(m, p.track, p.key);
  return p.kind === "pad" ? `${at?.t.name ?? "a kit"} pad ${p.pad}` : `${at?.t.name ?? "a track"} ${at?.s.name ?? "plug-in"}`;
}

/** Every place in the project with options, for the CLI's list and the agent card's Open. */
export function placesWithOffers(m: Model): OfferPlace[] {
  const out: OfferPlace[] = [];
  for (const t of [...m.tracks(), ...m.returns()]) for (const s of t.fx) {
    if (!s.offers?.length) continue;
    if (s.offers.some((x) => x.pad === undefined)) out.push({ kind: "fx", track: t.id, key: s.key });
    for (const pad of [...new Set(s.offers.flatMap((x) => (x.pad === undefined ? [] : [x.pad])))]) out.push({ kind: "pad", track: t.id, key: s.key, pad });
  }
  for (const c of m.clips()) if (c.offers?.length) out.push({ kind: "clip", clip: c.id });
  return out;
}

/** The project as one person hears it while stepping through a clip's or pad's options: `id` in, never saved. */
export function withOffer(base: Model, p: OfferPlace, id: string): Model {
  const fork = base.doc.fork();
  const m = new Model(fork as never, base.user);
  useOffer(m, p, id);
  fork.commit();
  return m;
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
