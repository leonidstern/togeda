// The Fades dialog's settings (Pro Tools' Fades dialog, Leo's pick 5,
// 2026-10-28) and the presets people save from it. Presets are saved to the
// account (user_metadata.togedaFades) so they follow the user to another
// browser, and in this browser for when signed out.

import { devUser, supabase } from "../account";
import type { FadeShape } from "./model";
import { appState } from "../appState";

/** Where a crossfade sits on the edit: Pro Tools' pre-splice, centered and post-splice. */
export type XfPlace = "before" | "center" | "after";
/** Equal power or equal gain, or Togeda's pick: equal gain across a cut in one recording, equal power elsewhere. */
export type XfLink = "auto" | "eqp" | "lin";
export type FadeSettings = {
  fin: { on: boolean; ms: number; shape: FadeShape };
  fout: { on: boolean; ms: number; shape: FadeShape };
  xf: { on: boolean; ms: number; place: XfPlace; link: XfLink };
};
export type FadePreset = { name: string; v: FadeSettings };

/** The shapes the dialog offers: the engine's linear, equal power and bend (model.ts FadeShape). */
export const FADE_SHAPES: { id: string; label: string; shape: FadeShape }[] = [
  { id: "lin", label: "Linear", shape: "lin" },
  { id: "eqp", label: "Equal Power", shape: "eqp" },
  { id: "fast", label: "Fast Start", shape: 0.5 },
  { id: "slow", label: "Slow Start", shape: -0.5 },
];
export const shapeId = (s: FadeShape) => FADE_SHAPES.find((x) => x.shape === s)?.id ?? "curve";

const STORE = "togeda.fades";
const MAX_PRESETS = 24;
const isShape = (v: unknown) => v === "lin" || v === "eqp" || (typeof v === "number" && v >= -1 && v <= 1);
const ms = (v: unknown) => typeof v === "number" && Number.isFinite(v) && v >= 0 && v <= 60_000;
function validSettings(v: unknown): v is FadeSettings {
  const o = v as FadeSettings | null;
  return !!o && typeof o === "object"
    && !!o.fin && typeof o.fin.on === "boolean" && ms(o.fin.ms) && isShape(o.fin.shape)
    && !!o.fout && typeof o.fout.on === "boolean" && ms(o.fout.ms) && isShape(o.fout.shape)
    && !!o.xf && typeof o.xf.on === "boolean" && ms(o.xf.ms) && ["before", "center", "after"].includes(o.xf.place) && ["auto", "eqp", "lin"].includes(o.xf.link);
}
function validList(v: unknown): FadePreset[] {
  if (!Array.isArray(v)) return [];
  return v.filter((p): p is FadePreset => !!p && typeof p.name === "string" && p.name.length > 0 && p.name.length <= 40 && validSettings(p.v)).slice(0, MAX_PRESETS);
}

/** This browser's presets, known before the account answers. */
export function localPresets(): FadePreset[] {
  try { return validList(JSON.parse(appState.getItem(STORE) ?? "[]")); } catch { return []; }
}
/** The account's presets, or null when it has none (or no account). */
export async function accountPresets(): Promise<FadePreset[] | null> {
  const sb = devUser() ? null : supabase();
  if (!sb) return null;
  const { data } = await sb.auth.getUser();
  const v = (data.user?.user_metadata as { togedaFades?: unknown } | undefined)?.togedaFades;
  return Array.isArray(v) ? validList(v) : null;
}
export function savePresets(list: FadePreset[]) {
  const v = validList(list);
  try { appState.setItem(STORE, JSON.stringify(v)); } catch { /* private window */ }
  const sb = devUser() ? null : supabase();
  if (sb) void sb.auth.updateUser({ data: { togedaFades: v } });
}

/** What the Fades sheet (ui/FadesSheet.tsx) asks of the page (main.tsx). */
export type FadesApi = {
  /** Open with: how many clips and edits the selection has, whether it is a range, and the settings to start from. */
  info(): { clips: number; edits: number; range: boolean; start: FadeSettings } | null;
  close(): void;
  /** Applies the settings to the selection (one undo step); returns what it did, or why it couldn't. */
  apply(v: FadeSettings): { ok: boolean; text: string };
  presets(): FadePreset[];
  savePreset(name: string, v: FadeSettings): void;
  deletePreset(name: string): void;
};
