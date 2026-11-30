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
import { api, ApiError, devUser, signedIn, supabase } from "../account";
import { getKept, putKept } from "../kept";
import { sendOrKeep } from "../outbox";
import { inApp } from "../app";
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
/** A body is good for one revision of its preset (the list's `updatedAt`): another computer's overwrite makes it stale. */
type KeptBody = { at: number; body: PresetBody };
const bodies = new Map<string, KeptBody>();   // id -> body, as last read or saved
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

// Presets work with no network (Leo 2026-11-08, plan item 11 pick 3): the
// list, each body and each settings file read or saved here are kept on this
// computer (../kept.ts, per account), saves and changes go up through the
// outbox (../outbox.ts) with the id made here.

/** Whose presets this page keeps: the signed-in account (or the dev user). */
async function who(): Promise<string> {
  const dev = devUser();
  if (dev) return `dev:${dev}`;
  const { data } = (await supabase()?.auth.getSession()) ?? { data: { session: null } };
  return data.session?.user.id ?? (inApp ? "local" : ""); // the Togeda window before any sign-in
}
async function keepList() {
  const w = await who();
  if (w) await putKept(`presets:${w}`, list);
}

/** Reads the person's presets once signed in (offline: the ones kept here). */
export async function loadPresets() {
  if (!devUser() && !(await signedIn())) {
    // The Togeda window needs no account: presets saved here wait for sign-in in the outbox.
    if (inApp) { loaded = true; set((await getKept<PresetEntry[]>("presets:local")) ?? []); }
    return;
  }
  try {
    const r = checked(listReply, await api("/v1/presets", { schema: z.unknown() }), "/v1/presets");
    loaded = true;
    set(r.presets);
    void keepList();
  } catch (e) {
    if (e instanceof ApiError && e.status === 401) throw e;
    const kept = await getKept<PresetEntry[]>(`presets:${await who()}`);
    if (!kept) throw e;
    loaded = true;
    set(kept);
  }
}

/** Plug-in presets for this plug-in in this format (settings don't load across formats), and how many in the others. */
export function presetsFor(p: { vendor: string; name: string; format: string }) {
  const k = pluginKey(p);
  const mine = list.filter((e) => e.kind === "plugin" && e.plugin === k);
  return { here: mine.filter((e) => e.plugins[0]?.format === p.format), other: mine.filter((e) => e.plugins[0]?.format !== p.format).length };
}
export const rackPresets = () => list.filter((e) => e.kind === "rack");

async function body(e: PresetEntry): Promise<PresetBody> {
  const id = e.id;
  const have = bodies.get(id) ?? await getKept<KeptBody | PresetBody>(`preset:${id}`).then((k) => (k && "at" in k && "body" in k ? k : null));
  if (have && have.at === e.updatedAt) { bodies.set(id, have); return have.body; }
  try {
    const r = checked(oneReply, await api(`/v1/presets/${id}`, { schema: z.unknown() }), "/v1/presets/{id}");
    const got: KeptBody = { at: e.updatedAt, body: r.body };
    bodies.set(id, got);
    void putKept(`preset:${id}`, got);
    return r.body;
  } catch (err) {
    // Offline: the copy kept for an older revision is better than none (an unrevised one from before this was kept counts too).
    const old = have ?? await getKept<PresetBody>(`preset:${id}`).then((k) => (k && !("at" in k) ? { at: 0, body: k } : null));
    if (old) return old.body;
    throw err;
  }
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
    void putKept(`state:${hash}`, b64);
    await sendOrKeep({ kind: "preset", method: "PUT", path: `/v1/presets/states/${hash}`, bytes, what: "Save a preset's plug-in settings" });
    uploaded.add(hash);
  }
  return hash;
}

/** A preset's settings into the project's storage, from the account's where the project hasn't got them. */
async function toProject(project: string, b: PresetBody) {
  await Promise.all(b.slots.map(async (s) => {
    if (!s.sh) return;
    let b64 = fxState(s.sh) ?? (await getKept<string>(`state:${s.sh}`));
    if (!b64) {
      b64 = toBase64(new Uint8Array(await api(`/v1/presets/states/${s.sh}`, { raw: true })));
      void putKept(`state:${s.sh}`, b64);
    }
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
  // The id is made here, so a preset saved with no network is used at once and goes up as it is.
  const id = over?.id ?? crypto.randomUUID();
  await sendOrKeep(over
    ? { kind: "preset", method: "PUT", path: `/v1/presets/${id}`, body: req, what: `Save preset “${req.name}”` }
    : { kind: "preset", method: "POST", path: "/v1/presets", body: { ...req, id }, what: `Save preset “${req.name}”` });
  const saved: PresetEntry = { id, kind, name: req.name, plugin: req.plugin, plugins: req.plugins, colors: over ? over.colors : colors & 31, updatedAt: Date.now() };
  bodies.set(id, { at: saved.updatedAt, body: b });
  void putKept(`preset:${id}`, { at: saved.updatedAt, body: b } satisfies KeptBody);
  set([...list.filter((e) => e.id !== id), saved]);
  void keepList();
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
  const saved = await body(e);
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

/** Puts a preset in the colored collections (a bit each), or takes it out. */
export async function setPresetColors(e: PresetEntry, colors: number) {
  set(list.map((x) => (x.id === e.id ? { ...x, colors } : x)));
  void keepList();
  await sendOrKeep({ kind: "preset", method: "PATCH", path: `/v1/presets/${e.id}`, body: { colors }, what: `Change the collections of “${e.name}”` });
}
export async function renamePreset(e: PresetEntry, name: string) {
  set(list.map((x) => (x.id === e.id ? { ...x, name: name.trim().slice(0, 64) } : x)));
  void keepList();
  await sendOrKeep({ kind: "preset", method: "PATCH", path: `/v1/presets/${e.id}`, body: { name }, what: `Rename preset “${e.name}”` });
}
export async function deletePreset(e: PresetEntry) {
  set(list.filter((x) => x.id !== e.id));
  bodies.delete(e.id);
  void keepList();
  await sendOrKeep({ kind: "preset", method: "DELETE", path: `/v1/presets/${e.id}`, what: `Delete preset “${e.name}”` });
}

/**
 * One of the person's plug-in presets as settings for the plug-in that plays (preset surfing, ./surf.ts): its
 * settings (into the project's storage too, for Keep), its kept values, and the body a PresetRef keeps. Null for a rack preset or one without settings.
 */
export async function presetSettings(h: PresetHost, e: PresetEntry): Promise<{ data: string; values: Record<string, number>; body: PresetBody } | null> {
  const b = await body(e);
  const s = b.slots[0];
  if (b.rack || b.slots.length !== 1 || !s.sh) return null;
  await toProject(h.project(), b);
  const data = await loadFxState(h.project(), s.sh);
  if (!data) return null;
  return { data, values: s.params, body: b };
}
