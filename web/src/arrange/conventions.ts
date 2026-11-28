// Project Conventions (Leo 2026-11-28, option 23 of the routines page): rules
// someone on the project writes, shared with everyone in it. Nothing watches
// the person or guesses: a track rule says "tracks named DX… get Sky, Output
// DX Stem, Time", and delivery says how stems are named and what loudness the
// mix must meet. Kept in the song's meta `conventions` (read with defaults,
// no migration). The page (main.tsx's watcher), Project Settings › Conventions
// and the headless `togeda` command line all use the functions here.
//
// When a convention fills a track:
// - when this person adds or renames a track (never on a collaborator's or
//   an agent's edit brought in: whoever adds it applies it, once);
// - only values still at their default: a color, Output or timebase the
//   person set by hand (the track's `own` list) is never touched;
// - once: a track a convention already filled (`conv`) isn't filled again
//   by a later rename. Apply to Existing Tracks is the person's own ask.

import type { Model, Timebase, Track } from "./model";
import { COLOR_NAMES } from "../palette";
import { safeName } from "./safeName";

export type TrackRule = {
  id: string;
  /** Who wrote it (a display name). */
  by: string;
  /** Name prefixes, any case, matched as whole words ("DX" matches "DX 1", "DX_Boom", "dx2", never "DXtra"). */
  match: string[];
  /** For every new track instead of names (applied when a track is added, not on a rename). */
  all?: boolean;
  set: { color?: number; out?: string; tb?: Timebase };
};

export type Conventions = {
  tracks: TrackRule[];
  /** Stem file names: <stem> (the track's name), <project>, <version>, <n> (01, 02…). "" = Togeda's "01 Kick.wav". */
  stemNames: string;
  /** The delivery's version number for <version>. */
  version: number;
  /** Loudness target for the mix: integrated LUFS and the highest true peak (dBTP); null = none. */
  lufs: number | null;
  truePeak: number | null;
  /** Save Version before each export. */
  saveVersion: boolean;
  /** Stems are only the stem tracks (the Outputs the track rules name, such as DX Stem), as heard: Export and `togeda bounce --stems`. */
  stemsOnly: boolean;
};

const NO_CONVENTIONS: Conventions = { tracks: [], stemNames: "", version: 1, lufs: null, truePeak: null, saveVersion: false, stemsOnly: false };

const num = (v: unknown, lo: number, hi: number): number | null => (typeof v === "number" && Number.isFinite(v) ? Math.min(hi, Math.max(lo, v)) : null);

function readRule(v: unknown): TrackRule | null {
  if (!v || typeof v !== "object") return null;
  const r = v as Record<string, unknown>, s = (r.set ?? {}) as Record<string, unknown>;
  if (typeof r.id !== "string") return null;
  const match = Array.isArray(r.match) ? r.match.filter((x): x is string => typeof x === "string" && !!x.trim()).map((x) => x.trim()).slice(0, 16) : [];
  const all = r.all === true;
  if (!match.length && !all) return null;
  const set: TrackRule["set"] = {};
  if (typeof s.color === "number" && s.color >= 0 && s.color < 12) set.color = Math.round(s.color);
  if (typeof s.out === "string" && s.out.trim()) set.out = s.out.trim().slice(0, 64);
  if (s.tb === "bars" || s.tb === "time") set.tb = s.tb;
  return { id: r.id, by: typeof r.by === "string" ? r.by.slice(0, 64) : "", match, ...(all ? { all } : {}), set };
}

/** The project's conventions, with defaults for anything missing or unreadable. */
export function readConventions(model: Pick<Model, "meta">): Conventions {
  const v = model.meta.get("conventions") as Record<string, unknown> | undefined;
  if (!v || typeof v !== "object") return { ...NO_CONVENTIONS, tracks: [] };
  return {
    tracks: Array.isArray(v.tracks) ? v.tracks.map(readRule).filter((r): r is TrackRule => !!r).slice(0, 64) : [],
    stemNames: typeof v.stemNames === "string" ? v.stemNames.slice(0, 120) : "",
    version: Math.round(num(v.version, 1, 9999) ?? 1),
    lufs: num(v.lufs, -70, 0),
    truePeak: num(v.truePeak, -20, 3),
    saveVersion: v.saveVersion === true,
    stemsOnly: v.stemsOnly === true,
  };
}

const hasConventions = (c: Conventions) => c.tracks.length > 0 || !!c.stemNames || c.lufs !== null || c.truePeak !== null || c.saveVersion || c.stemsOnly;

/** Writes them (one commit); none left removes the key. The caller makes it an Undo step. */
export function writeConventions(model: Model, c: Conventions) {
  if (!hasConventions(c)) { if (model.meta.get("conventions") !== undefined) model.meta.delete("conventions"); }
  else model.meta.set("conventions", JSON.parse(JSON.stringify(c)));
  model.doc.commit();
}

export const newRuleId = () => Math.random().toString(36).slice(2, 10);

// ---------- Matching ----------

/** "DX" matches "DX", "DX 1", "dx_boom", "DX2"; not "DXtra" (a letter right after it). */
export function prefixMatches(name: string, prefix: string): boolean {
  const n = name.trim().toLowerCase(), p = prefix.trim().toLowerCase();
  if (!p || !n.startsWith(p)) return false;
  if (n.length === p.length) return true;
  const next = n[p.length], last = p[p.length - 1];
  return !/\p{L}/u.test(last) || !/\p{L}/u.test(next);
}

/** The first rule for a track name (rules in their order: the first wins). `added`: a new track, where "new tracks" rules count too. */
export function ruleFor(c: Conventions, name: string, added: boolean): TrackRule | null {
  const n = name.trim().toLowerCase();
  // A rule's own Output track ("DX Stem" for DX) isn't one of the tracks it routes.
  return c.tracks.find((r) => r.set.out?.toLowerCase() !== n && (r.match.some((p) => prefixMatches(name, p)) || (added && r.all))) ?? null;
}

/** "DX" (its first prefix) or "New Tracks": a rule as the toast and Undo name it. */
export const ruleLabel = (r: TrackRule) => r.match[0] ?? "New Tracks";

// ---------- Filling tracks ----------

type Fill = { track: string; name: string; rule: TrackRule; set: { color?: number; out?: string | null; tb?: Timebase };
  /** The Output the rule names that no track or return has. */
  missingOut?: string };

/** The track or return an Output name means (any case), not the track itself. */
function outputByName(model: Model, name: string, self: string): Track | null {
  const n = name.trim().toLowerCase();
  return [...model.tracks(), ...model.returns()].find((t) => t.id !== self && !t.vca && t.name.trim().toLowerCase() === n) ?? null;
}

/**
 * What `rule` would fill on track `id`: values still at their default
 * (not set by hand; `again` also replaces what a convention set before).
 * Output and timebase stay as they are on a protected track (its name and
 * color are free, Leo 19b). null when nothing changes.
 */
export function fillFor(model: Model, id: string, rule: TrackRule, again = false): Fill | null {
  const t = model.track(id);
  if (!t || t.kind !== "audio" || t.vca) return null;
  const own = model.ownFields(id), byRule = again && model.conventionOf(id) !== null, locked = !!model.protectedBy(id);
  const set: Fill["set"] = {};
  let missingOut: string | undefined;
  if (rule.set.color !== undefined && !own.has("color") && t.color !== rule.set.color) set.color = rule.set.color;
  if (rule.set.out && !own.has("out") && !locked && (t.out === null || byRule)) {
    const to = outputByName(model, rule.set.out, id);
    if (!to) missingOut = rule.set.out;
    else if (to.id !== t.out && !t.group) set.out = to.id;
  }
  if (rule.set.tb && !own.has("tb") && !locked && (!model.timebaseChosen(id) || byRule) && t.timebase !== rule.set.tb) set.tb = rule.set.tb;
  if (!Object.keys(set).length && !missingOut) return null;
  return { track: id, name: t.name, rule, set, ...(missingOut ? { missingOut } : {}) };
}

/** Writes the fills (the caller wraps them in one Undo step, `stepName`). */
export function applyFills(model: Model, fills: Fill[]) {
  for (const f of fills) if (Object.keys(f.set).length) model.applyConvention(f.track, f.rule.id, f.set);
}

/** Fills for tracks this person just added or renamed: the first matching rule each, once per track. */
export function fillsForNew(model: Model, c: Conventions, ids: { id: string; added: boolean }[]): Fill[] {
  if (!c.tracks.length) return [];
  const out: Fill[] = [];
  for (const { id, added } of ids) {
    const t = model.track(id);
    if (!t) continue;
    // Filled once: only a "new tracks" fill gives way to a name's rule when the track is renamed (New Track, then its name).
    const was = model.conventionOf(id);
    const before = was !== null ? c.tracks.find((r) => r.id === was) : null;
    if (was !== null && !(before?.all && !added)) continue;
    const r = ruleFor(c, t.name, added && was === null);
    if (!r || r.id === was) continue;
    const f = fillFor(model, id, r, was !== null);
    if (f) out.push(f);
  }
  return out;
}

/** Apply to Existing Tracks (the person's ask): every track whose name matches, values not set by hand. */
export function fillsForAll(model: Model, c: Conventions, only?: TrackRule): Fill[] {
  const out: Fill[] = [];
  for (const t of model.tracks()) {
    const r = ruleFor(c, t.name, false);
    if (!r || (only && r.id !== only.id)) continue;
    const f = fillFor(model, t.id, r, true);
    if (f) out.push(f);
  }
  return out;
}

/** The Undo step's name: "Convention: DX", "Conventions: DX, MX". */
export function stepName(fills: Fill[]): string {
  const rules = [...new Map(fills.map((f) => [f.rule.id, f.rule])).values()];
  return `${rules.length > 1 ? "Conventions" : "Convention"}: ${rules.map(ruleLabel).join(", ")}`;
}

const setWords = (model: Model, s: Fill["set"]) => [
  s.color !== undefined ? `Colored ${COLOR_NAMES[s.color]}` : "",
  s.out !== undefined ? `Output ${s.out === null ? "Main" : model.track(s.out)?.name ?? model.returns().find((r) => r.id === s.out)?.name ?? "?"}` : "",
  s.tb ? (s.tb === "time" ? "Time" : "Bars") : "",
].filter(Boolean).join(", ");

/**
 * The toast: "Colored Sky, Output DX Stem (DX convention)" for one track,
 * "DX convention on 12 tracks: Colored Sky, Output DX Stem" for more, one
 * line per batch (40 files dropped give one toast).
 */
export function fillsText(model: Model, fills: Fill[]): string {
  const done = fills.filter((f) => Object.keys(f.set).length);
  const missing = [...new Set(fills.map((f) => f.missingOut).filter(Boolean))];
  const miss = missing.length ? ` No track named ${missing.join(" or ")} for its Output.` : "";
  if (!done.length) return `${fills[0] ? `${ruleLabel(fills[0].rule)} convention:` : ""}${miss}`.trim();
  const rules = [...new Map(done.map((f) => [f.rule.id, f.rule])).values()];
  if (done.length === 1) return `${done[0].name}: ${setWords(model, done[0].set)} (${ruleLabel(done[0].rule)} convention).${miss}`;
  if (rules.length === 1) return `${ruleLabel(rules[0])} convention on ${done.length} tracks: ${setWords(model, done[0].set)}.${miss}`;
  return `Conventions on ${done.length} tracks: ${rules.map((r) => `${ruleLabel(r)} on ${done.filter((f) => f.rule.id === r.id).length}`).join(", ")}.${miss}`;
}

/** What a rule does, in words ("Sky, Output DX Stem, Time"). */
export function ruleWords(r: TrackRule): string {
  return [r.set.color !== undefined ? COLOR_NAMES[r.set.color] : "", r.set.out ? `Output ${r.set.out}` : "", r.set.tb ? (r.set.tb === "time" ? "Time" : "Bars") : ""]
    .filter(Boolean).join(", ") || "Nothing yet";
}

/** Make from Selected Track: the track's first word as the prefix, its color, Output and timebase. */
export function ruleFromTrack(model: Model, id: string, by: string): TrackRule | null {
  const t = model.track(id);
  if (!t || t.kind !== "audio") return null;
  const word = t.name.trim().match(/^[\p{L}]+|^[^\s_\-.]+/u)?.[0] ?? t.name.trim();
  const out = t.out ? model.track(t.out)?.name ?? model.returns().find((r) => r.id === t.out)?.name : undefined;
  return { id: newRuleId(), by, match: [word], set: { color: t.color, ...(out ? { out } : {}), tb: t.timebase } };
}

// ---------- Delivery ----------

/** The stem tracks: the tracks and returns the track rules name as their Output (DX Stem, MX Stem…), in project order. */
export function stemTracks(model: Model, c: Conventions): Track[] {
  const names = new Set(c.tracks.map((r) => r.set.out?.trim().toLowerCase()).filter(Boolean));
  return [...model.tracks(), ...model.returns()].filter((t) => !t.vca && names.has(t.name.trim().toLowerCase()));
}

/** A stem's file name from the pattern ("EP104_<stem>_v<version>.wav"); "" uses Togeda's own. */
export function stemFileName(pattern: string, v: { stem: string; project: string; version: number; n: number; width: number }): string {
  const filled = pattern
    .replace(/<stem>|<track>/gi, safeName(v.stem))
    .replace(/<project>/gi, safeName(v.project, "Project"))
    .replace(/<version>/gi, String(v.version))
    .replace(/<n>/gi, String(v.n).padStart(v.width, "0"));
  const base = safeName(filled.replace(/\.wav$/i, ""), safeName(v.stem));
  return `${base}.wav`;
}

/** Stem names from the pattern for tracks in order; duplicates get " 2", " 3". */
export function stemNamesFor(tracks: { id: string; name: string }[], c: Pick<Conventions, "stemNames" | "version">, project = ""): Map<string, string> {
  const width = Math.max(2, String(tracks.length).length);
  const seen = new Map<string, number>();
  const out = new Map<string, string>();
  tracks.forEach((t, i) => {
    let name = stemFileName(c.stemNames, { stem: t.name, project, version: c.version, n: i + 1, width });
    const key = name.toLowerCase(), k = (seen.get(key) ?? 0) + 1;
    seen.set(key, k);
    if (k > 1) name = name.replace(/\.wav$/i, ` ${k}.wav`);
    out.set(t.id, name);
  });
  return out;
}

/** Where the mix misses the loudness target, as a line ("1.8 LU louder than the project's −24 LUFS"), or null. LUFS within ±1 LU counts. */
export function loudnessMiss(c: Pick<Conventions, "lufs" | "truePeak">, l: { lufs: number; truePeak: number }): string | null {
  const minus = (x: number) => String(Math.round(x * 10) / 10).replace("-", "−");
  const out: string[] = [];
  if (c.lufs !== null && Number.isFinite(l.lufs) && Math.abs(l.lufs - c.lufs) > 1) {
    const d = Math.round(Math.abs(l.lufs - c.lufs) * 10) / 10;
    out.push(`${d} LU ${l.lufs > c.lufs ? "louder" : "quieter"} than the project's ${minus(c.lufs)} LUFS`);
  }
  if (c.truePeak !== null && Number.isFinite(l.truePeak) && l.truePeak > c.truePeak + 0.05)
    out.push(`true peak ${minus(l.truePeak)} dBTP, above its ${minus(c.truePeak)} dBTP`);
  if (!out.length) return null;
  const s = out.join("; ");
  return `${s[0].toUpperCase()}${s.slice(1)}.`;
}

// ---------- Check (togeda conventions --check) ----------

/** What doesn't follow the track rules: a track named for a rule with another color, Output or timebase. */
export function checkTracks(model: Model, c: Conventions): string[] {
  const out: string[] = [];
  for (const t of model.tracks()) {
    if (t.kind !== "audio" || t.vca) continue;
    const r = ruleFor(c, t.name, false);
    if (!r) continue;
    const why: string[] = [];
    if (r.set.color !== undefined && t.color !== r.set.color) why.push(`color ${COLOR_NAMES[t.color]}, not ${COLOR_NAMES[r.set.color]}`);
    if (r.set.out && !t.group) {
      const to = outputByName(model, r.set.out, t.id);
      const now = t.out ? model.track(t.out)?.name ?? model.returns().find((x) => x.id === t.out)?.name ?? "?" : "Main";
      if (!to) why.push(`Output ${now}: no track named ${r.set.out}`);
      else if (t.out !== to.id) why.push(`Output ${now}, not ${to.name}`);
    }
    if (r.set.tb && t.timebase !== r.set.tb) why.push(`${t.timebase === "time" ? "Time" : "Bars"}, not ${r.set.tb === "time" ? "Time" : "Bars"}`);
    if (why.length) out.push(`${t.name} (${ruleLabel(r)} convention): ${why.join("; ")}`);
  }
  return out;
}
