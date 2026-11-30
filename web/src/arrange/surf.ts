// Preset surfing on a plug-in card (Leo 2026-11-30, "surf options for fx/vst presets right away", "in plugins
// itself", "need without map dependencies"; the mocks in project files preset-surf/). The card's ‹ name ▾ › line
// steps through the plug-in's sounds and each one goes straight into the plug-in that plays (the app's setState,
// loadPreset and libraryPatch: no new copy, no gap):
//  - Library: a Spectrasonics plug-in's patches, read by the Mac app from the person's own library files;
//  - Its Presets: the plug-in's own (factory and preset files, as the app lists them);
//  - Mine: the person's saved presets for this plug-in (./presets.ts);
//  - Claude: settings an agent offered for this slot (./offers.ts, `togeda offer`), first when there are any.
// Each step plays only for this person (the bridge client neither saves what the slot reports nor pushes the
// project's settings back while it surfs). Keep puts the sound into the project as one Undo step; Back plays the
// settings from before again. Keep also keeps those settings as the slot's Before surfing ("save state if was
// changed by user so i can return to it"), one per slot, at the top of the list.

import { signal } from "../ui/store";
import { BRIDGE_START } from "./bridge/name";
import { loadFxState, storeFxState } from "./fxstates";
import { presets, presetSettings, presetsFor, type PresetEntry, type PresetHost } from "./presets";
import type { FxParamInfo, FxSlot, PresetRef, SurfWas, Track } from "./model";
import { OFFER_FOLDER, offersAt } from "./offers";
import type { Undo } from "./undo";

export type SurfSource = "claude" | "lib" | "own" | "mine";
export type SurfItem =
  | { src: "lib"; name: string; folder: string }
  | { src: "own"; name: string; folder: string; at: number }
  | { src: "mine"; name: string; folder: string; id: string }
  | { src: "claude"; name: string; folder: string; id: string; why: string }
  | { src: "was"; name: string; folder: string };

/** `swap`: Before surfing kept from an earlier surf plays, so keeping it keeps this surf's start as the new one. */
type Played = { item: SurfItem; data: string; values: Record<string, number>; ref: PresetRef | null; swap?: boolean };
type Surf = {
  /** The slot as the project had it when the surf began. */
  start: SurfWas & { ref: PresetRef | null };
  playing: Played | null;
  /** The steps asked for; only the newest one's answer plays on. */
  seq: number;
  busy: boolean;
  error: string;
};

export type SurfHost = PresetHost & { undo: Undo; toast: (t: string) => void };

/** Re-renders the lines when a surf changes. */
export const surfChanged = signal();
const surfs = new Map<string, Surf>(); // "track|key"
const kk = (t: string, k: string) => `${t}|${k}`;

export const surfOf = (trackId: string, key: string) => surfs.get(kk(trackId, key)) ?? null;

/** Which Spectrasonics product a slot is, when the app can read its library (Audio Units on a Mac only). */
export function productOf(h: PresetHost, s: FxSlot): string | null {
  if (!h.bridge.can.has("library") || s.format.toUpperCase() !== "AU") return null;
  if (!/spectrasonics/i.test(s.vendor) && !/omnisphere|keyscape|trilian/i.test(s.name)) return null;
  return /keyscape/i.test(s.name) ? "Keyscape" : /trilian/i.test(s.name) ? "Trilian" : /omnisphere/i.test(s.name) ? "Omnisphere" : null;
}

// What each source lists, kept per plug-in (Its Presets) or product (Library) for the page's life.
const ownLists = new Map<string, Promise<SurfItem[]>>();
const libLists = new Map<string, Promise<SurfItem[]>>();

/** A source's sounds, in the plug-in's (or the library's) order. */
export function listOf(h: PresetHost, t: Track, s: FxSlot, src: SurfSource): Promise<SurfItem[]> {
  if (src === "claude") {
    return Promise.resolve(offersAt(h.model, { kind: "fx", track: t.id, key: s.key })
      .map((x) => ({ src: "claude" as const, name: x.name, folder: OFFER_FOLDER, id: x.id, why: [x.why, x.by].filter(Boolean).join(" · ") })));
  }
  if (src === "mine") {
    return Promise.resolve(presetsFor(s).here.map((e) => ({ src: "mine" as const, name: e.name, folder: "", id: e.id })));
  }
  if (src === "lib") {
    const product = productOf(h, s);
    if (!product) return Promise.resolve([]);
    let got = libLists.get(product);
    if (!got) {
      got = h.bridge.library(product).then((l) => l.map(([folder, name]) => ({ src: "lib" as const, name, folder })));
      got.catch(() => libLists.delete(product));
      libLists.set(product, got);
    }
    return got;
  }
  let got = ownLists.get(s.plugin);
  if (!got) {
    got = h.bridge.pluginPresets(t.id, s.key).then((l) => {
      // A list that is one name over and over ("ProgramChan", "Default") is a placeholder, not presets.
      if (l.length > 1 && new Set(l.map((x) => x.name)).size === 1) return [];
      return l.map((x, at) => ({ src: "own" as const, name: x.name, folder: x.folder, at }));
    });
    got.catch(() => ownLists.delete(s.plugin));
    ownLists.set(s.plugin, got);
  }
  return got;
}

/** The sources this slot offers, in the list's order. */
export function sourcesOf(h: PresetHost, s: FxSlot): SurfSource[] {
  const offered = s.offers?.some((x) => x.pad === undefined) ? ["claude" as const] : [];
  return [...offered, ...(productOf(h, s) ? ["lib" as const] : []), "own", "mine"];
}

/** The slot's Before surfing, as a list line (null when there is none). */
export function wasItem(trackId: string, s: FxSlot): SurfItem | null {
  const sf = surfOf(trackId, s.key);
  // The one kept from an earlier surf, else where this surf began, else (before a surf starts, so the list's lines
  // don't move when the first step starts one) the sound as it is now.
  const was = s.was ?? (sf ? sf.start : { sh: s.stateHash, st: s.state, name: s.preset?.name ?? null });
  if (!was.sh && !was.st) return null;
  return { src: "was", name: "Before surfing", folder: was.name ?? "" };
}

const sameItem = (a: SurfItem | null | undefined, b: SurfItem | null | undefined) =>
  !!a && !!b && a.src === b.src && a.name === b.name && a.folder === b.folder;
/** Whether `item` is what the slot plays now (the surf's, else the kept sound). */
export function isPlaying(trackId: string, s: FxSlot, item: SurfItem): boolean {
  const sf = surfOf(trackId, s.key);
  if (sf?.playing) return sameItem(sf.playing.item, item);
  if (sf) return false;
  const ref = s.preset;
  if (!ref) return false;
  return item.src === "mine" ? item.id === ref.id : !!ref.factory && item.src !== "was" && item.name === ref.name && (ref.folder ?? "") === item.folder;
}

/** The name the line shows: what plays while surfing, else the kept sound, else none. */
export function shownName(trackId: string, s: FxSlot): string | null {
  const sf = surfOf(trackId, s.key);
  return sf?.playing ? sf.playing.item.name : s.preset?.name ?? null;
}

/** Plays a sound in the slot, for this person only (a surf starts with the first step). */
export async function play(h: SurfHost, t: Track, s: FxSlot, item: SurfItem): Promise<void> {
  if (!(h.canEdit?.() ?? true)) return;
  if (h.bridge.state !== "ready") return h.toast(`Surfing presets needs ${BRIDGE_START}: it plays the plug-ins.`);
  const k = kk(t.id, s.key);
  let sf = surfs.get(k);
  // Before surfing kept from an earlier surf (with the slot), else this surf's own start.
  const stored = item.src === "was" && s.was ? s.was : null;
  if (!sf) {
    sf = { start: { sh: s.stateHash, st: s.stateHash ? null : s.state, p: { ...s.params }, name: s.preset?.name ?? null, ref: s.preset }, playing: null, seq: 0, busy: false, error: "" };
    surfs.set(k, sf);
    h.bridge.surf(t.id, s.key, true);
  }
  const n = ++sf.seq;
  sf.busy = true;
  sf.error = "";
  surfChanged.bump();
  try {
    let got: Played;
    if (item.src === "own") {
      const r = await h.bridge.loadPluginPreset(t.id, s.key, item.at);
      got = { item, data: r.data, values: values(r.params), ref: { id: null, name: item.name, by: h.user(), factory: true, base: null, ...(item.folder ? { folder: item.folder } : {}) } };
    } else if (item.src === "lib") {
      const product = productOf(h, s);
      if (!product) throw new Error(`${s.name}'s library isn't readable here.`);
      const r = await h.bridge.loadLibraryPatch(t.id, s.key, product, item.folder, item.name);
      got = { item, data: r.data, values: values(r.params), ref: { id: null, name: item.name, by: h.user(), factory: true, base: null, folder: item.folder } };
    } else if (item.src === "claude") {
      const x = offersAt(h.model, { kind: "fx", track: t.id, key: s.key }).find((o) => o.id === item.id);
      const data = x ? x.st ?? (x.sh ? await loadFxState(h.project(), x.sh) : null) : null;
      if (!x || !data) throw new Error(`“${item.name}” has no settings here.`);
      if (n !== sf.seq) return;
      h.bridge.playSettings(t.id, s.key, data, x.p ?? {});
      got = { item, data, values: x.p ?? {}, ref: { id: null, name: item.name, by: h.user(), factory: true, base: null, folder: OFFER_FOLDER } };
    } else if (item.src === "mine") {
      const e: PresetEntry | undefined = presets().find((x) => x.id === item.id);
      const r = e ? await presetSettings(h, e) : null;
      if (!e || !r) throw new Error(`“${item.name}” has no settings to load.`);
      if (n !== sf.seq) return;
      h.bridge.playSettings(t.id, s.key, r.data, r.values);
      got = { item, data: r.data, values: r.values, ref: { id: e.id, name: e.name, by: h.user(), base: r.body } };
    } else {
      const was = stored ?? sf.start;
      const data = was.st ?? (was.sh ? await loadFxState(h.project(), was.sh) : null);
      if (!data) throw new Error("The settings from before surfing aren't here.");
      if (n !== sf.seq) return;
      h.bridge.playSettings(t.id, s.key, data, was.p);
      const ref = stored ? (stored.name ? { id: null, name: stored.name, by: h.user(), factory: true, base: null } : null) : sf.start.ref;
      got = { item, data, values: was.p, ref, swap: !!stored };
    }
    if (n !== sf.seq || surfs.get(k) !== sf) return;
    sf.playing = got;
  } catch (e) {
    if (n === sf.seq) sf.error = e instanceof Error ? e.message : String(e);
    h.toast(sf.error || String(e));
  } finally {
    if (n === sf.seq) sf.busy = false;
    surfChanged.bump();
  }
}

const values = (params: (FxParamInfo & { v: number })[]) => Object.fromEntries(params.map((p) => [p.id, Math.max(0, Math.min(1, p.v))]));

/**
 * Keep: the sound that plays goes into the project as one Undo step ("Load Preset “Name”"), with any change made
 * in its window meanwhile; the settings from before become the slot's Before surfing.
 */
export async function keep(h: SurfHost, t: Track, s: FxSlot): Promise<void> {
  const k = kk(t.id, s.key), sf = surfs.get(k);
  if (!sf) return;
  const played = sf.playing;
  if (!played) return back(h, t, s);
  // Its settings now: the step's, or newer from its own window.
  const fresh = await h.bridge.slotState(t.id, s.key).catch(() => null);
  if (surfs.get(k) !== sf) return; // ended meanwhile
  const data = fresh?.data || played.data;
  const params: (FxParamInfo & { v: number })[] = fresh?.params ?? (s.info ?? []).map((i) => ({ ...i, v: played.values[i.id] ?? s.params[i.id] ?? 0 }));
  const hash = await storeFxState(h.project(), data).catch(() => null);
  if (surfs.get(k) !== sf) return;
  surfs.delete(k);
  const { ref: _ref, ...start } = sf.start;
  // Back to this surf's own start keeps the Before surfing it had; anything else (an earlier Before surfing too, so
  // the two swap) keeps where this surf began.
  const was = played.item.src === "was" && !played.swap ? undefined : start.sh || start.st ? start : undefined;
  h.undo.step(`Load Preset “${played.item.src === "was" ? played.ref?.name ?? "Before surfing" : played.item.name}”`, () => {
    h.model.setSurfed(t.id, s.key, played.ref, was);
    if (hash) h.model.setFxStateHash(t.id, s.key, s.plugin, hash, params);
    else h.model.setFxState(t.id, s.key, s.plugin, data, params);
    h.model.doc.commit();
  });
  h.bridge.surf(t.id, s.key, false, data);
  surfChanged.bump();
}

/** Back: the settings from before the surf play again, and the project never changed. */
export async function back(h: PresetHost, t: Track, s: FxSlot): Promise<void> {
  const k = kk(t.id, s.key), sf = surfs.get(k);
  if (!sf) return;
  surfs.delete(k);
  const data = sf.start.st ?? (sf.start.sh ? await loadFxState(h.project(), sf.start.sh) : null);
  if (data) h.bridge.playSettings(t.id, s.key, data, sf.start.p);
  else h.bridge.reload(t.id, s.key); // it had no settings: only a new copy has the plug-in's own defaults
  h.bridge.surf(t.id, s.key, false, data ?? undefined);
  surfChanged.bump();
}

/** The next or previous sound in `list` from what plays (‹ ›), or the first. */
export function stepFrom(trackId: string, s: FxSlot, list: SurfItem[], dir: 1 | -1): SurfItem | null {
  if (!list.length) return null;
  const at = list.findIndex((x) => isPlaying(trackId, s, x));
  return list[at < 0 ? (dir > 0 ? 0 : list.length - 1) : (at + dir + list.length) % list.length];
}

/** The slots surfing now. */
export function surfing(): { track: string; key: string }[] {
  return [...surfs.keys()].map((x) => { const [track, key] = x.split("|"); return { track, key }; });
}
