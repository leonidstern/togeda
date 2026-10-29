// Rack and plug-in presets (Leo 2026-10-29: picks A1 B1 C1, design A of the
// UX round, https://claude.ai/artifact/4yeRBLuYPXmaxVgzB8jY7m). Saved to the
// person's account (api presets.rs), so they're in every project on every
// computer; each plug-in's settings go to the account's own storage by hash.
// Loading one copies it into the project (model.placePreset), settings and
// all, so collaborators hear it without the owner's presets. The rack or
// plug-in keeps which preset it came from (model.ts PresetRef) for the
// preset line's name, Changed, Compare and Back To.

import { useSyncExternalStore } from "react";
import * as z from "zod/mini";
import { api, devUser, signedIn } from "../account";
import { checked } from "../replies";
import * as peer from "./peer";
import { fxState, loadFxState, slotState, storeFxState } from "./fxstates";
import { pluginKey } from "./collections";
import { presetOf, samePreset, type FxParamInfo, type Model, type PresetBody, type PresetRef, type Track } from "./model";
import type { BridgeClient } from "./bridge/client";

const entry = z.object({
  id: z.string(), kind: z.enum(["rack", "plugin"]), name: z.string(), plugin: z.nullable(z.string()),
  plugins: z.array(z.object({ name: z.string(), vendor: z.string(), format: z.string() })),
  colors: z._default(z.int(), 0), updatedAt: z.number(),
});
export type PresetEntry = z.output<typeof entry>;
const listReply = z.object({ presets: z.array(entry) });
const oneReply = z.object({ ...entry.shape, body: peer.presetBody });

let list: PresetEntry[] = [];
let loaded = false;
const listeners = new Set<() => void>();
const bodies = new Map<string, PresetBody>();   // id -> body, as last read or saved
const uploaded = new Set<string>();              // settings hashes in the account's storage
const set = (next: PresetEntry[]) => {
  list = next.sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base" }));
  for (const l of listeners) l();
};

/** The person's presets, by name; re-renders when they change. */
export function usePresets(): PresetEntry[] {
  return useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l); }, () => list);
}
export const presets = () => list;
/** Whether the account's list has come (signed out: never). */
export const presetsLoaded = () => loaded;

/** Reads the person's presets once signed in. */
export async function loadPresets() {
  if (!devUser() && !(await signedIn())) return;
  const r = checked(listReply, await api("/v1/presets", { schema: z.unknown() }), "/v1/presets");
  loaded = true;
  set(r.presets);
}

/** Plug-in presets for this plug-in in this format (settings don't load across formats), and how many in the others. */
export function presetsFor(p: { vendor: string; name: string; format: string }) {
  const k = pluginKey(p);
  const mine = list.filter((e) => e.kind === "plugin" && e.plugin === k);
  return { here: mine.filter((e) => e.plugins[0]?.format === p.format), other: mine.filter((e) => e.plugins[0]?.format !== p.format).length };
}
export const rackPresets = () => list.filter((e) => e.kind === "rack");

async function body(id: string): Promise<PresetBody> {
  const have = bodies.get(id);
  if (have) return have;
  const r = checked(oneReply, await api(`/v1/presets/${id}`, { schema: z.unknown() }), "/v1/presets/{id}");
  bodies.set(id, r.body);
  return r.body;
}

function toBytes(b64: string): Uint8Array {
  const bin = atob(b64), out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}
function toBase64(bytes: Uint8Array): string {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}
const hex = (b: ArrayBuffer) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, "0")).join("");

/** Settings into the account's storage; their hash (the same as in any project). */
async function toAccount(b64: string): Promise<string> {
  const bytes = toBytes(b64);
  const hash = hex(await crypto.subtle.digest("SHA-256", bytes as BufferSource));
  if (!uploaded.has(hash)) {
    await api(`/v1/presets/states/${hash}`, { method: "PUT", bytes });
    uploaded.add(hash);
  }
  return hash;
}

/** A preset's settings into the project's storage, from the account's where the project hasn't got them. */
async function toProject(project: string, b: PresetBody) {
  await Promise.all(b.slots.map(async (s) => {
    if (!s.sh) return;
    const b64 = fxState(s.sh) ?? toBase64(new Uint8Array(await api(`/v1/presets/states/${s.sh}`, { raw: true })));
    await storeFxState(project, b64); // once per project and hash
  }));
}

export type PresetHost = { model: Model; bridge: BridgeClient; project: () => string; user: () => string; canEdit?: () => boolean };

/**
 * A rack (`rack:<id>`) or slot as it is now: settings fresh from Togeda
 * Bridge when the plug-in runs here (with every parameter's value), else as
 * saved in the project. Settings land in the project's storage too.
 */
async function current(h: PresetHost, t: Track, unit: string): Promise<PresetBody> {
  const got = presetOf(t, unit);
  if (!got) throw new Error("It isn't on the track any more.");
  const project = h.project();
  const slots = await Promise.all(got.slots.map(async (s, i) => {
    const p = got.body.slots[i];
    const running = h.bridge.state === "ready" && h.bridge.chains.get(t.id)?.slots.find((x) => x.key === s.key)?.status === "ok";
    const fresh = running ? await h.bridge.slotState(t.id, s.key).catch(() => null) : null;
    const b64 = fresh?.data || (await slotState(project, s));
    const sh = b64 ? await storeFxState(project, b64).catch(() => null) : null;
    const params = fresh ? { ...s.params, ...Object.fromEntries(fresh.params.map((x) => [x.id, Math.max(0, Math.min(1, x.v))])) } : p.params;
    const info: FxParamInfo[] | null = fresh?.params.length ? fresh.params.map(({ id, name, unit, text }) => ({ id, name, unit, text })) : p.info;
    return { ...p, sh: sh ?? p.sh, params, info };
  }));
  return { ...got.body, slots };
}

/**
 * Saves a rack (`rack:<id>`) or slot as a preset: new (`over` null), or over
 * one of the person's own. The rack or slot then shows it as its preset.
 */
export async function savePreset(h: PresetHost, trackId: string, unit: string, name: string, colors: number, over: PresetEntry | null): Promise<PresetEntry> {
  const t = h.model.fxTracks().find((x) => x.id === trackId);
  if (!t) throw new Error("The track isn't there any more.");
  const b = await current(h, t, unit);
  // the project's settings by hash are the same bytes in the account
  const project = h.project();
  for (const s of b.slots) if (s.sh) { const b64 = await loadFxState(project, s.sh); if (b64) await toAccount(b64); }
  const kind = b.rack ? "rack" : "plugin";
  const first = b.slots[0];
  const req = {
    kind, name: name.trim().slice(0, 64), plugin: kind === "plugin" ? pluginKey(first) : null,
    plugins: b.slots.map(({ name, vendor, format }) => ({ name, vendor, format })), body: b, colors,
  };
  let id = over?.id ?? null;
  if (id) await api(`/v1/presets/${id}`, { method: "PUT", body: req });
  else id = checked(z.object({ id: z.string() }), await api("/v1/presets", { method: "POST", body: req, schema: z.unknown() }), "/v1/presets").id;
  bodies.set(id, b);
  const saved: PresetEntry = { id, kind, name: req.name, plugin: req.plugin, plugins: req.plugins, colors: over ? over.colors : colors & 31, updatedAt: Date.now() };
  set([...list.filter((e) => e.id !== id), saved]);
  // view-only: saved to the account, but the project isn't mine to mark
  if (h.canEdit?.() ?? true) {
    h.model.setPresetRef(trackId, unit, { id, name: saved.name, by: h.user(), base: b });
    if (b.rack) h.model.setRack(trackId, unit.slice(5), { name: saved.name }); // as in Live
  }
  return saved;
}

/**
 * Loads one of the person's presets into a chain, as one undo step: at
 * `index`, or in place of `replace` (a slot or `rack:<id>`). The new unit.
 */
export async function loadPreset(h: PresetHost, e: PresetEntry, trackId: string, index: number, replace: string | null): Promise<string | null> {
  const saved = await body(e.id);
  await toProject(h.project(), saved);
  // a rack takes the preset's name, as in Live
  const b = saved.rack ? { ...saved, rack: { ...saved.rack, name: e.name } } : saved;
  return h.model.placePreset(trackId, b, index, replace, { id: e.id, name: e.name, by: h.user(), base: b });
}

/** Where a unit starts in its chain, or -1. */
export function unitIndex(t: Track, unit: string): number {
  return t.fx.findIndex((s) => (unit.startsWith("rack:") ? s.rack === unit.slice(5) : s.key === unit));
}

/** A rack's or slot's preset, and whether it differs from it now (for everyone: it compares with the copy in the project). */
export function presetState(t: Track, unit: string): { ref: PresetRef | null; changed: boolean } {
  const ref = unit.startsWith("rack:") ? t.racks.find((r) => r.id === unit.slice(5))?.preset ?? null : t.fx.find((s) => s.key === unit)?.preset ?? null;
  const now = ref?.base ? presetOf(t, unit) : null;
  return { ref, changed: !!ref?.base && !!now && !samePreset(now.body, ref.base) };
}

// Compare, as Pro Tools': the preset as loaded, and back to the edits. The
// edits wait here (this page only) under the unit the preset came back as.
const comparing = new Map<string, PresetBody>(); // "track|unit" -> the edits
export const isComparing = (trackId: string, unit: string) => comparing.has(`${trackId}|${unit}`);

/** Back To the preset as loaded (or last saved): `keepEdits` is Compare. */
export function backToPreset(h: PresetHost, t: Track, unit: string, keepEdits: boolean): string | null {
  const back = comparing.get(`${t.id}|${unit}`);
  const { ref } = presetState(t, unit);
  if (back && keepEdits) {
    comparing.delete(`${t.id}|${unit}`);
    return h.model.placePreset(t.id, back, unitIndex(t, unit), unit, ref);
  }
  if (!ref?.base) return null;
  const edits = presetOf(t, unit)?.body;
  const now = h.model.placePreset(t.id, ref.base, unitIndex(t, unit), unit, ref);
  if (keepEdits && edits && now) comparing.set(`${t.id}|${now}`, edits);
  return now;
}

/** Copies a rack or slot to another chain (Option-drag) or moves it there, as one undo step. */
export function copyUnit(h: PresetHost, from: Track, unit: string, to: string, index: number, move: boolean): string | null {
  const got = presetOf(from, unit);
  if (!got) return null;
  // inline settings (projects from before hashes) go with the copy as they were
  const ref = unit.startsWith("rack:") ? from.racks.find((r) => r.id === unit.slice(5))?.preset ?? null : got.slots[0].preset;
  const now = h.model.placePreset(to, got.body, index, null, ref, got.slots.map((s) => s.state));
  if (now && move) h.model.removeUnits(from.id, [unit]);
  return now;
}

// ---------- A plug-in's own presets, through Togeda Bridge ----------

export type FactoryPreset = { name: string; folder: string; file: boolean };
const factory = new Map<string, Promise<FactoryPreset[]>>(); // plug-in id -> its list (the same in every slot)

/** The presets a running plug-in offers (its own, then files); empty when it doesn't run here. */
export function factoryPresets(bridge: BridgeClient, t: Track, key: string, plugin: string): Promise<FactoryPreset[]> {
  let p = factory.get(plugin);
  if (!p) {
    p = bridge.presetList(t.id, key).catch(() => { factory.delete(plugin); return []; });
    factory.set(plugin, p);
  }
  return p;
}
/** Forgets the lists (Rescan Plug-ins: preset files may have come or gone). */
export const forgetFactoryPresets = () => factory.clear();

/**
 * Loads a plug-in's own preset into a running slot: the plug-in loads it,
 * its settings and every value go into the project as one undo step, and
 * the slot shows it as its preset.
 */
export async function loadFactoryPreset(h: PresetHost, t: Track, key: string, i: number, name: string) {
  const r = await h.bridge.loadPreset(t.id, key, i);
  const sh = await storeFxState(h.project(), r.data).catch(() => null);
  const s = t.fx.find((x) => x.key === key);
  if (!s) return;
  const params = Object.fromEntries(r.params.map((p) => [p.id, Math.max(0, Math.min(1, p.v))]));
  const base: PresetBody = { v: 1, slots: [{ plugin: s.plugin, name: s.name, vendor: s.vendor, format: s.format, bypass: s.bypass, sh,
    params, info: null, look: s.look }], rack: null };
  h.model.setFactoryPreset(t.id, key, sh, r.data, params, { id: null, name, by: h.user(), factory: true, base });
}

/** Puts a preset in the colored collections (a bit each), or takes it out. */
export async function setPresetColors(e: PresetEntry, colors: number) {
  set(list.map((x) => (x.id === e.id ? { ...x, colors } : x)));
  await api(`/v1/presets/${e.id}`, { method: "PATCH", body: { colors } });
}
export async function renamePreset(e: PresetEntry, name: string) {
  set(list.map((x) => (x.id === e.id ? { ...x, name: name.trim().slice(0, 64) } : x)));
  await api(`/v1/presets/${e.id}`, { method: "PATCH", body: { name } });
}
export async function deletePreset(e: PresetEntry) {
  set(list.filter((x) => x.id !== e.id));
  bodies.delete(e.id);
  await api(`/v1/presets/${e.id}`, { method: "DELETE" });
}
