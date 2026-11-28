// Project Conventions for agents (Leo 2026-11-28, option 23 of the routines
// page): `togeda conventions <project>` lists, adds and removes the project's
// rules (the same meta `conventions` the window's Project Settings ›
// Conventions edits), `--check` lists what doesn't follow them, and the
// track, import and rename commands fill new or renamed tracks with the same
// function the window uses (../../src/arrange/conventions.ts). An agent's
// edits come into the open window as a collaborator's would: the window
// doesn't apply them again or show a toast for them.

import { existsSync, readdirSync, statSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { COLOR_NAMES } from "../../src/palette";
import type { Model, Timebase } from "../../src/arrange/model";
import {
  applyFills, checkTracks, fillsForAll, fillsForNew, fillsText, newRuleId, readConventions, ruleLabel, ruleWords, stemNamesFor, stemTracks, writeConventions,
  type Conventions, type TrackRule,
} from "../../src/arrange/conventions";

type Host = { model: Model; dir: string; name: string; readOnly?: boolean; agent?: string };
type Args = { pos: string[]; flags: Record<string, string | true> };

/** Tracks an agent just added or renamed get the project's conventions; the line it says, or "". */
export function applyConventions(model: Model, ids: { id: string; added: boolean }[]): string {
  const fills = fillsForNew(model, readConventions(model), ids);
  if (!fills.length) return "";
  applyFills(model, fills);
  return fillsText(model, fills);
}

/** "Stems: only the stem tracks": those tracks (null when it's off or no track is a rule's Output). */
export function conventionStemTracks(model: Model) {
  const c = readConventions(model);
  const t = c.stemsOnly ? stemTracks(model, c) : [];
  return t.length ? t : null;
}

/** Stem file names by the project's convention (null: none, Togeda's own names). */
export function conventionStemNames(model: Model, tracks: { id: string; name: string }[], project: string): Map<string, string> | null {
  const c = readConventions(model);
  return c.stemNames ? stemNamesFor(tracks, c, project) : null;
}

const color = (v: string): number => {
  const n = Number(v);
  const i = Number.isInteger(n) ? n : COLOR_NAMES.findIndex((x) => x.toLowerCase() === v.toLowerCase());
  if (!(i >= 0 && i < 12)) throw new Error(`--color: a color name (${COLOR_NAMES.join(", ")}) or 0-11, not "${v}"`);
  return i;
};
const minus = (x: number) => String(x).replace("-", "−");

/**
 * `togeda guide <project>` (Leo 2026-11-28): the project's part of the guide, after the skill: its
 * conventions in words and as JSON, and its shared Notes, so an agent reads one project-specific page.
 */
export function projectGuide(o: Host): string {
  const c = readConventions(o.model), notes = o.model.notes().trim();
  return [`## This project: ${o.name}`, "",
    "### Its conventions (`togeda conventions <p> --check` when you're done)", "", lines(c), "", "```json", JSON.stringify(listing(c, o)), "```", "",
    "### Its Notes (written by the people on it)", "", notes || "(none)"].join("\n");
}

function listing(c: Conventions, o: Host) {
  const m = o.model, all = [...m.tracks(), ...m.returns()];
  const nameOf = (id: string | null) => (id ? all.find((t) => t.id === id)?.name ?? "?" : "Main");
  return {
    // What the project is now, for an agent (and the conventions bench) to compare with the rules.
    trackState: m.tracks().filter((t) => !t.vca).map((t) => ({ name: t.name, color: COLOR_NAMES[t.color], output: nameOf(t.out), timebase: t.timebase,
      convention: c.tracks.find((r) => r.id === m.conventionOf(t.id)) ? ruleLabel(c.tracks.find((r) => r.id === m.conventionOf(t.id))!) : null })),
    // The stems an export makes: every track's, or only the stem tracks' ("Stems: only the stem tracks").
    stemFiles: (() => {
      const stems = c.stemsOnly && stemTracks(m, c).length ? new Set(stemTracks(m, c).map((t) => t.id)) : null;
      const names = c.stemNames ? stemNamesFor(all, c, o.name) : null;
      return Object.fromEntries(all.filter((t) => !stems || stems.has(t.id)).map((t) => [t.name, names?.get(t.id) ?? null]));
    })(),
    tracks: c.tracks.map((r, i) => ({ n: i + 1, id: r.id, by: r.by, match: r.all ? "new tracks" : r.match, color: r.set.color !== undefined ? COLOR_NAMES[r.set.color] : null,
      output: r.set.out ?? null, timebase: r.set.tb ?? null })),
    delivery: { stemNames: c.stemNames || null, version: c.version, lufs: c.lufs, truePeak: c.truePeak, saveVersionBeforeExport: c.saveVersion, stemsOnly: c.stemsOnly },
  };
}

function lines(c: Conventions): string {
  const out = c.tracks.map((r, i) => `${i + 1}. ${r.all ? "New tracks" : `Tracks named ${r.match.join(", ")}…`}: ${ruleWords(r)}${r.by ? `  (by ${r.by})` : ""}  ${r.id}`);
  if (!out.length) out.push("no track conventions");
  out.push(`stems: ${c.stemNames || "Togeda's own names (01 Kick.wav)"}${c.stemNames ? `  version ${c.version}` : ""}`);
  out.push(`loudness: ${c.lufs !== null ? `${minus(c.lufs)} LUFS` : "no target"}${c.truePeak !== null ? `, true peak at most ${minus(c.truePeak)} dBTP` : ""}`);
  out.push(`stems: ${c.stemsOnly ? "only the stem tracks, as heard" : "every track"}`);
  out.push(`save version before export: ${c.saveVersion ? "on" : "off"}`);
  return out.join("\n");
}

/** The newest folder or file in Bounced Files whose name matches. */
function newest(dir: string, test: (n: string, isDir: boolean) => boolean): string | null {
  const b = join(dir, "Bounced Files");
  if (!existsSync(b)) return null;
  const all = readdirSync(b).map((n) => ({ n, s: statSync(join(b, n)) })).filter((x) => test(x.n, x.s.isDirectory())).sort((x, y) => y.s.mtimeMs - x.s.mtimeMs);
  return all[0] ? join(b, all[0].n) : null;
}

/** --check: what doesn't follow the conventions (tracks; the newest stems' names; the newest mix's loudness, measured with `measure`). */
function check(o: Host, a: Args, measure: (file: string) => { lufs: number | null; truePeak: number | null }) {
  const c = readConventions(o.model);
  const problems = checkTracks(o.model, c);
  const looked: string[] = [];
  const stems = c.stemsOnly ? stemTracks(o.model, c) : [];
  if (c.stemNames || stems.length) {
    const dir = a.flags.stems ? resolve(String(a.flags.stems)) : newest(o.dir, (n, d) => d && / stems$/.test(n));
    if (dir && existsSync(dir)) {
      const all = [...o.model.tracks(), ...o.model.returns()];
      const names = c.stemNames ? stemNamesFor(all, c, o.name) : null;
      const have = readdirSync(dir).filter((n) => /\.wav$/i.test(n) && !/reference mix/i.test(n));
      looked.push(`stems in ${basename(dir)}`);
      if (names) {
        const want = new Set(names.values());
        for (const n of have) if (!want.has(n)) problems.push(`stem ${n}: not named by ${c.stemNames}`);
      }
      // "Stems: only the stem tracks": one file per stem track, nothing else.
      if (stems.length) {
        const ofStem = (t: { id: string; name: string }) => names?.get(t.id) ?? have.find((n) => n.replace(/\.wav$/i, "").endsWith(t.name));
        for (const t of stems) { const f = ofStem(t); if (!f || !have.includes(f)) problems.push(`stem for ${t.name}: missing`); }
        const wanted = new Set(stems.map(ofStem).filter(Boolean));
        for (const n of have) if (!wanted.has(n)) problems.push(`stem ${n}: not a stem track (only ${stems.map((t) => t.name).join(", ")})`);
      }
    }
  }
  if (c.lufs !== null || c.truePeak !== null) {
    const mix = a.flags.mix ? resolve(String(a.flags.mix)) : newest(o.dir, (n, d) => !d && / - mix\.wav$/i.test(n));
    if (mix && existsSync(mix)) {
      const l = measure(mix);
      looked.push(`mix ${basename(mix)}`);
      if (c.lufs !== null && l.lufs !== null && Math.abs(l.lufs - c.lufs) > 1)
        problems.push(`mix ${basename(mix)}: ${minus(Math.round(l.lufs * 10) / 10)} LUFS, the target is ${minus(c.lufs)} (±1 LU)`);
      if (c.truePeak !== null && l.truePeak !== null && l.truePeak > c.truePeak + 0.05)
        problems.push(`mix ${basename(mix)}: true peak ${minus(Math.round(l.truePeak * 10) / 10)} dBTP, above ${minus(c.truePeak)}`);
    }
  }
  return { ok: problems.length === 0, problems, checked: ["tracks", ...looked] };
}

export const conventionsOp = (measure: (file: string) => { lufs: number | null; truePeak: number | null }) => ({
  usage: "conventions <project> [add <prefixes,…> [--color c] [--output <track>] [--timebase bars|time] | new-tracks … | remove <n|id> | stems <pattern> [--version n] | stems-only on|off | loudness <lufs> [--true-peak dBTP] | save-version on|off | apply | --check [--stems dir] [--mix wav]]",
  write: true,
  help: "the project's conventions (Project Settings › Conventions): list, add, remove; --check lists what doesn't follow them",
  run: (o: Host, a: Args) => {
    const [sub, ...rest] = a.pos;
    const m = o.model, c = readConventions(m);
    const by = String(a.flags.by ?? o.agent ?? process.env.TOGEDA_AGENT ?? "agent");
    if (a.flags.check) { o.readOnly = true; return check(o, a, measure); }
    if (!sub || sub === "list") { o.readOnly = true; return { ...listing(c, o), summary: lines(c).split("\n") }; }
    const set = (): TrackRule["set"] => {
      const s: TrackRule["set"] = {};
      if (typeof a.flags.color === "string") s.color = color(a.flags.color);
      if (typeof a.flags.output === "string") s.out = a.flags.output;
      if (typeof a.flags.timebase === "string") {
        if (a.flags.timebase !== "bars" && a.flags.timebase !== "time") throw new Error("--timebase: bars or time");
        s.tb = a.flags.timebase as Timebase;
      }
      if (!Object.keys(s).length) throw new Error("say what it sets: --color, --output and/or --timebase");
      return s;
    };
    if (sub === "add" || sub === "new-tracks") {
      const match = sub === "add" ? rest.join(" ").split(",").map((x) => x.trim()).filter(Boolean) : [];
      if (sub === "add" && !match.length) throw new Error("conventions add <prefixes>: the words track names start with, such as DX or \"DX, Dialog\"");
      const r: TrackRule = { id: newRuleId(), by, match, ...(sub === "new-tracks" ? { all: true } : {}), set: set() };
      writeConventions(m, { ...c, tracks: [...c.tracks, r] });
      return `${c.tracks.length + 1}. ${r.all ? "New tracks" : r.match.join(", ")}: ${ruleWords(r)}`;
    }
    if (sub === "remove") {
      const key = rest[0] ?? "";
      const i = /^\d+$/.test(key) ? Number(key) - 1 : c.tracks.findIndex((r) => r.id === key || r.match.some((p) => p.toLowerCase() === key.toLowerCase()));
      const r = c.tracks[i];
      if (!r) throw new Error(`no convention ${key}: togeda conventions <project> lists them`);
      writeConventions(m, { ...c, tracks: c.tracks.filter((x) => x !== r) });
      return `removed ${ruleLabel(r)} (tracks keep their color, Output and timebase)`;
    }
    if (sub === "stems") {
      const v = a.flags.version !== undefined ? Number(a.flags.version) : c.version;
      if (!Number.isInteger(v) || v < 1) throw new Error("--version: a whole number from 1");
      writeConventions(m, { ...c, stemNames: rest.join(" ").trim(), version: v });
      return rest.length ? `stems named ${rest.join(" ")} (version ${v})` : "stems named by Togeda (01 Kick.wav)";
    }
    if (sub === "loudness") {
      const l = rest[0] === "off" || rest[0] === undefined ? null : Number(String(rest[0]).replace("−", "-"));
      const p = a.flags["true-peak"] !== undefined ? Number(String(a.flags["true-peak"]).replace("−", "-")) : rest[0] === "off" ? null : c.truePeak;
      if (l !== null && !(l <= 0 && l >= -70)) throw new Error("loudness: integrated LUFS, such as -24, or off");
      if (p !== null && !(p <= 3 && p >= -20)) throw new Error("--true-peak: dBTP, such as -2");
      writeConventions(m, { ...c, lufs: l, truePeak: p });
      return l === null && p === null ? "no loudness target" : `loudness target ${l !== null ? `${minus(l)} LUFS` : ""}${p !== null ? `, true peak ${minus(p)} dBTP` : ""}`;
    }
    if (sub === "stems-only") {
      writeConventions(m, { ...c, stemsOnly: rest[0] !== "off" });
      const st = stemTracks(m, { ...c, stemsOnly: true });
      return rest[0] !== "off" ? `stems: only the stem tracks (${st.map((t) => t.name).join(", ") || "none yet: name a track as a rule's --output"})` : "stems: every track";
    }
    if (sub === "save-version") {
      writeConventions(m, { ...c, saveVersion: rest[0] !== "off" });
      return `save version before export: ${rest[0] !== "off" ? "on" : "off"}`;
    }
    if (sub === "apply") {
      const fills = fillsForAll(m, c);
      if (!fills.some((f) => Object.keys(f.set).length)) { o.readOnly = true; return "every track already follows the conventions"; }
      applyFills(m, fills);
      return fillsText(m, fills);
    }
    throw new Error(`conventions: list, add, new-tracks, remove, stems, stems-only, loudness, save-version, apply or --check, not "${sub}"`);
  },
});
