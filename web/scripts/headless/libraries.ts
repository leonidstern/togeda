// Plug-in libraries kept in readable files on this computer (Leo 2026-11-28, "1 map on user request"):
// readers for the vendors whose sound lists Togeda can read (names, folders, tags, descriptions), for
// `togeda library map` (./togeda.ts). Read only; nothing leaves the computer.
import { closeSync, copyFileSync, existsSync, mkdtempSync, openSync, readdirSync, readFileSync, readSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";

export type LibEntry = { name: string; folder: string; tags?: Record<string, string[]>; description?: string; source: "host" | "files"; kind?: "patch" | "multi" | "rack" | "effect" };

/**
 * A sound's attributes as its plug-in's own browser filters them (Leo 2026-11-28, "by category and filters
 * too?"): library, category and subcategory from where it sits, then every tag the library files hold (type,
 * genre, mood, complexity, timbre, sound source, author, keyword, group, model, technique, gender, osc type…),
 * keys in lower case without spaces ("Osc Type" is osctype, also osc).
 */
export function facets(e: LibEntry): Record<string, string[]> {
  const parts = e.folder.split("/"), out: Record<string, string[]> = {};
  const put = (k: string, v: string[]) => { if (v.length) (out[k] ??= []).push(...v); };
  put("library", parts[0] ? [parts[0]] : []);
  put("category", parts[1] ? [parts[1]] : []);
  put("subcategory", parts[2] ? [parts.slice(2).join("/")] : []);
  put("directory", e.folder ? [e.folder] : []);
  if (e.kind) put("kind", [e.kind]);
  for (const [k, v] of Object.entries(e.tags ?? {})) {
    const key = k.toLowerCase().replace(/\s+/g, "");
    put(key, v);
    if (key === "keywords") put("keyword", v);
    if (key === "osctype") put("osc", v);
  }
  return out;
}

/** Facet names a filter flag may use for another (the browser's words). */
const FACET_ALIAS: Record<string, string> = { source: "soundsource", sound: "soundsource", tag: "keyword", tags: "keyword", lib: "library", dir: "directory", subcat: "subcategory", cat: "category" };

/**
 * Sounds by filters and words: filters combine with AND, the values of one filter with OR (a value matches a
 * facet's value that equals it or contains it, any case); words must all appear in the name, folder, tags or
 * description. Best first: words in the name, then exact filter values, then the shorter name.
 */
export function libFind(entries: LibEntry[], filters: Record<string, string[]>, words: string[]): LibEntry[] {
  const want = Object.entries(filters).map(([k, v]) => [FACET_ALIAS[k.toLowerCase()] ?? k.toLowerCase().replace(/[\s_-]+/g, ""), v.map((x) => x.toLowerCase())] as const);
  const w = words.map((x) => x.toLowerCase()).filter(Boolean);
  const scored: { e: LibEntry; score: number }[] = [];
  for (const e of entries) {
    const f = facets(e);
    let score = 0, ok = true;
    for (const [k, vals] of want) {
      const have = (f[k] ?? []).map((x) => x.toLowerCase());
      const exact = vals.some((v) => have.includes(v));
      if (!exact && !vals.some((v) => have.some((h) => h.includes(v)))) { ok = false; break; }
      score += exact ? 2 : 1;
    }
    if (!ok) continue;
    if (w.length) {
      const name = e.name.toLowerCase(), hay = `${name} ${e.folder} ${Object.values(e.tags ?? {}).flat().join(" ")} ${e.description ?? ""}`.toLowerCase();
      if (!w.every((x) => hay.includes(x))) continue;
      score += 3 * w.filter((x) => name.includes(x)).length;
    }
    scored.push({ e, score });
  }
  return scored.sort((a, b) => b.score - a.score || a.e.name.length - b.e.name.length).map((x) => x.e);
}

/**
 * Sounds that suit a vibe (Leo 2026-11-28, vibe measures rec 12: `patch --like <profile>`): in one of `categories`,
 * ranked by how many of the vibe's words their tags carry (moods count most, then timbres, then genres). Each comes
 * with the words it matched, so a pick can say why.
 */
export function libRank(entries: LibEntry[], categories: string[], words: { mood: string[]; timbre: string[]; genre: string[] }): { e: LibEntry; score: number; matched: string[] }[] {
  const cats = categories.map((c) => c.toLowerCase());
  const out: { e: LibEntry; score: number; matched: string[] }[] = [];
  for (const e of entries) {
    const f = facets(e), cat = (f.category ?? []).map((x) => x.toLowerCase());
    if (cats.length && !cat.some((c) => cats.includes(c))) continue;
    const has = (k: string, w: string) => (f[k] ?? []).some((x) => x.toLowerCase() === w.toLowerCase());
    const matched: string[] = [];
    let score = 0;
    for (const [k, wt] of [["mood", 2], ["timbre", 1.5], ["genre", 1]] as const) for (const w of words[k]) if (has(k, w)) { score += wt; matched.push(w); }
    // A pure vibe takes points off sounds tagged the other way (Leo 2026-11-28, "chords are dirty").
    if (words.timbre.includes("Pure")) for (const w of ["Scraped", "Gritty", "Distorted", "Noisy", "Lo-Fi", "Crunchy", "Dissonant", "Overdriven", "Buzzy", "Chaotic"]) if (has("timbre", w)) score -= 1.5;
    if (score > 0) out.push({ e, score, matched });
  }
  return out.sort((a, b) => b.score - a.score || a.e.name.length - b.e.name.length);
}

/** Each filter's values and how many sounds have them, most first. */
export function libFacetValues(entries: LibEntry[]): Map<string, Map<string, number>> {
  const out = new Map<string, Map<string, number>>();
  for (const e of entries) for (const [k, vs] of Object.entries(facets(e))) {
    if (k === "directory" || k === "featuredorder" || k === "imageartisturl") continue;
    const m = out.get(k) ?? new Map<string, number>();
    for (const v of new Set(vs)) m.set(v, (m.get(v) ?? 0) + 1);
    out.set(k, m);
  }
  return out;
}

const unXml = (t: string) => t.replace(/&#(\d+);/g, (_, n) => String.fromCharCode(Number(n))).replace(/&quot;/g, '"').replace(/&apos;/g, "'").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&amp;/g, "&");
/**
 * One Spectrasonics patch's sound (its <SynthEngine> element) from the person's own library files on this Mac, by
 * name (exact, else the first that contains it), for `fx … patch` (Leo 2026-11-28, "load from your Omnisphere
 * library"): read here, put into that plug-in's saved state on this computer, never fetched or sent anywhere.
 */
export function spectrasonicsPatch(product: string, want: string): { name: string; folder: string; engine: string } | null {
  const hit = spectrasonicsFile(product, "Patches", /\.prt_[a-z]+$/, want, (xml) => { const a = xml.indexOf("<SynthEngine"), b = xml.lastIndexOf("</SynthEngine>"); return a < 0 || b < a ? null : xml.slice(a, b + "</SynthEngine>".length); });
  return hit && { name: hit.name, folder: hit.folder, engine: hit.body };
}

/**
 * Every patch's place in the library files (a file table read once per .db, not the patches), by "folder|name" as
 * the mapped library names them, for the sound map: each patch then read alone (spectrasonicsPatchAt).
 */
const patchIndexes = new Map<string, Map<string, { file: string; at: number; size: number }>>();
export function spectrasonicsPatchIndex(product: string): Map<string, { file: string; at: number; size: number }> {
  const had = patchIndexes.get(product);
  if (had) return had;
  const out = new Map<string, { file: string; at: number; size: number }>();
  const roots = [join(homedir(), "Library/Application Support/Spectrasonics/STEAM"), "/Library/Application Support/Spectrasonics/STEAM"];
  const root = roots.map((r) => join(r, product, "Settings Library", "Patches")).find((p) => existsSync(p));
  const walk = (dir: string) => {
    for (const n of readdirSync(dir, { withFileTypes: true })) {
      const p = join(dir, n.name);
      if (n.isDirectory()) { walk(p); continue; }
      if (!n.name.endsWith(".db")) continue;
      // The table only: read until </FileSystem> in 4 MB steps (a .db can be gigabytes).
      const fd = openSync(p, "r");
      try {
        let head = Buffer.alloc(0), end = -1;
        for (let pos = 0; end < 0; pos += 4 << 20) { const b = Buffer.alloc(4 << 20), k = readSync(fd, b, 0, b.length, pos); if (!k) break; head = Buffer.concat([head, b.subarray(0, k)]); end = head.indexOf("</FileSystem>"); }
        if (end < 0 || head.subarray(0, 12).toString() !== "<FileSystem>") continue;
        const bodyAt = end + "</FileSystem>".length + 1, stack: string[] = [];
        for (const m of head.subarray(0, end).toString("utf8").matchAll(/<DIR name="([^"]*)">|<\/DIR>|<FILE name="([^"]*)" offset="(\d+)" size="(\d+)"/g)) {
          if (m[1] !== undefined) { stack.push(m[1]); continue; }
          if (m[0] === "</DIR>") { stack.pop(); continue; }
          if (!m[2] || !/\.prt_[a-z]+$/.test(m[2])) continue;
          out.set(`${unXml([n.name.replace(/\.db$/, ""), ...stack].join("/"))}|${unXml(m[2].replace(/\.prt_[a-z]+$/, ""))}`, { file: p, at: bodyAt + Number(m[3]), size: Number(m[4]) });
        }
      } finally { closeSync(fd); }
    }
  };
  if (root) walk(root);
  patchIndexes.set(product, out);
  return out;
}
/** One patch's <SynthEngine> by its place (spectrasonicsPatchIndex). */
export function spectrasonicsPatchAt(ref: { file: string; at: number; size: number }): string | null {
  const fd = openSync(ref.file, "r");
  try {
    const b = Buffer.alloc(ref.size); readSync(fd, b, 0, ref.size, ref.at);
    const xml = b.toString("utf8"), a = xml.indexOf("<SynthEngine"), z = xml.lastIndexOf("</SynthEngine>");
    return a < 0 || z < a ? null : xml.slice(a, z + "</SynthEngine>".length);
  } finally { closeSync(fd); }
}

/**
 * An Omnisphere FX preset from the person's own library files: a rack (.fxr_rmx: its effect units in order) or
 * one effect's preset (.fxp_rmx, in the folder of its effect), each unit as the <EFFMODULE> a saved state holds.
 * `effect` narrows a preset name to that effect's folder (PRO-Verb's "Ambience").
 */
export function spectrasonicsFx(product: string, kind: "rack" | "effect", want: string, effect?: string): { name: string; folder: string; modules: string[] } | null {
  const hit = spectrasonicsFile(product, join("Presets"), kind === "rack" ? /\.fxr_rmx$/ : /\.fxp_rmx$/, want, (xml) => {
    const mods = [...xml.matchAll(/<(EFFMODULE|SAGEEffect)\b[\s\S]*?<\/\1>/g)].map((x) => x[0].replace(/^<SAGEEffect/, "<EFFMODULE").replace(/<\/SAGEEffect>$/, "</EFFMODULE>").replace(/(<EFFMODULE\b(?![^>]*MixLock)[^>]*?)\s*>/, '$1  MixLock="0" >'));
    return mods.length ? mods.join("\u0000") : null;
  }, effect);
  return hit && { name: hit.name, folder: hit.folder, modules: hit.body.split("\u0000") };
}

function spectrasonicsFile(product: string, under: string, ext: RegExp, want: string, take: (xml: string) => string | null, folderHas?: string): { name: string; folder: string; body: string } | null {
  const roots = [join(homedir(), "Library/Application Support/Spectrasonics/STEAM"), "/Library/Application Support/Spectrasonics/STEAM"];
  const root = roots.map((r) => join(r, product, "Settings Library", under)).find((p) => existsSync(p));
  if (!root) return null;
  const w = want.toLowerCase(), fh = folderHas?.toLowerCase();
  type Hit = { name: string; folder: string; body: string };
  let near: Hit | null = null;
  const walk = (dir: string): Hit | null => {
    for (const n of readdirSync(dir, { withFileTypes: true })) {
      const p = join(dir, n.name);
      if (n.isDirectory()) { const r = walk(p); if (r) return r; continue; }
      if (!n.name.endsWith(".db")) continue;
      const raw = readFileSync(p), end = raw.indexOf("</FileSystem>");
      if (raw.subarray(0, 12).toString() !== "<FileSystem>" || end < 0) continue;
      const head = raw.subarray(0, end).toString("utf8"), bodyAt = end + "</FileSystem>".length + 1, stack: string[] = [];
      for (const m of head.matchAll(/<DIR name="([^"]*)">|<\/DIR>|<FILE name="([^"]*)" offset="(\d+)" size="(\d+)"/g)) {
        if (m[1] !== undefined) { stack.push(m[1]); continue; }
        if (m[0] === "</DIR>") { stack.pop(); continue; }
        if (!m[2] || !ext.test(m[2])) continue;
        const folder = unXml([n.name.replace(/\.db$/, ""), ...stack].join("/"));
        if (fh && !folder.toLowerCase().includes(fh)) continue;
        const name = unXml(m[2].replace(ext, "")), plain = name.replace(/^[A-Z]+ │ /, "").replace(/║.*$/, "").replace(/^\d+\. /, "").toLowerCase();
        const exact = name.toLowerCase() === w || plain === w;
        if (!exact && (near || !name.toLowerCase().includes(w))) continue;
        const body = take(raw.subarray(bodyAt + Number(m[3]), bodyAt + Number(m[3]) + Number(m[4])).toString("utf8"));
        if (!body) continue;
        const hit = { name, folder, body };
        if (exact) return hit;
        near = hit;
      }
    }
    return null;
  };
  return walk(root) ?? near;
}

/** Spectrasonics (Omnisphere, Keyscape, Trilian): STEAM/<product>/Settings Library/**.db, each a file table then the patches. */
function spectrasonicsLibrary(product: string): LibEntry[] {
  const roots = [join(homedir(), "Library/Application Support/Spectrasonics/STEAM"), "/Library/Application Support/Spectrasonics/STEAM"];
  const root = roots.map((r) => join(r, product, "Settings Library")).find((p) => existsSync(p));
  if (!root) return [];
  const out: LibEntry[] = [];
  const walk = (dir: string) => {
    for (const n of readdirSync(dir, { withFileTypes: true })) {
      const p = join(dir, n.name);
      if (n.isDirectory()) walk(p);
      else if (n.name.endsWith(".db")) {
        const raw = readFileSync(p), end = raw.indexOf("</FileSystem>");
        if (raw.subarray(0, 12).toString() !== "<FileSystem>" || end < 0) continue;
        const head = raw.subarray(0, end).toString("utf8"), bodyAt = end + "</FileSystem>".length + 1, stack: string[] = [];
        for (const m of head.matchAll(/<DIR name="([^"]*)">|<\/DIR>|<FILE name="([^"]*)" offset="(\d+)" size="(\d+)"/g)) {
          if (m[1] !== undefined) stack.push(m[1]);
          else if (m[0] === "</DIR>") stack.pop();
          else if (m[2] && /\.(prt|mlt)_[a-z]+$|\.fx[rp]_rmx$/.test(m[2])) {
            const chunk = raw.subarray(bodyAt + Number(m[3]), bodyAt + Number(m[3]) + Math.min(Number(m[4]), 200_000)).toString("utf8");
            const a = /ATTRIB_VALUE_DATA="([^"]*)"/.exec(chunk);
            const tags: Record<string, string[]> = {};
            let description = "";
            for (const kv of a ? a[1].split(";") : []) {
              const i = kv.indexOf("=");
              if (i < 0) continue;
              const k = kv.slice(0, i), v = kv.slice(i + 1);
              if (k.startsWith("_") || k === "size" || k === "URL") continue;
              if (k === "Description") description = unXml(v); else (tags[k] ??= []).push(unXml(v));
            }
            out.push({ name: unXml(m[2].replace(/\.(prt|mlt)_[a-z]+$|\.fx[rp]_rmx$/, "")), folder: unXml([n.name.replace(/\.db$/, ""), ...stack].join("/")), tags, description, source: "files",
              kind: /\.mlt_[a-z]+$/.test(m[2]) ? "multi" : /\.fxr_rmx$/.test(m[2]) ? "rack" : /\.fxp_rmx$/.test(m[2]) ? "effect" : "patch" });
          }
        }
      }
    }
  };
  walk(root);
  return out;
}
/**
 * Arturia (Analog Lab, Pigments, the V Collection, Efx): /Library/Arturia/Presets/db.db3, an SQLite index of every
 * preset (name, instrument, type and subtype, pack, sound designer, characteristics, comment), read from a copy
 * with Node's own SQLite. `product` is the plug-in's name; an instrument's presets go to it (Analog Lab: all).
 */
function arturiaLibrary(product: string): LibEntry[] {
  const src = "/Library/Arturia/Presets/db.db3";
  if (!existsSync(src)) return [];
  const tmp = join(mkdtempSync(join(tmpdir(), "togeda-arturia-")), "db.db3");
  copyFileSync(src, tmp);
  try {
    // eslint-disable-next-line @typescript-eslint/no-require-imports
    const { DatabaseSync } = require("node:sqlite") as { DatabaseSync: new (p: string, o?: object) => { prepare(q: string): { all(...a: unknown[]): Record<string, unknown>[] }; close(): void } };
    const db = new DatabaseSync(tmp, { readOnly: true });
    const all = /analog lab/i.test(product);
    const rows = db.prepare(`select p.key_id id, p.name, p.comment, i.name inst, t.name type, st.name sub, pk.name pack, sd.name designer
      from Preset_Id p join Instruments i on i.key_id = p.instrument_key left join Types_V2 t on t.key_id = p.type_v2
      left join Subtypes_V2 st on st.key_id = p.subtype_v2 left join Packs pk on pk.key_id = p.pack left join Sound_Designers sd on sd.key_id = p.sound_designer
      where p.hide_in_browser = 0`).all();
    const chars = new Map<number, string[]>();
    for (const r of db.prepare("select pc.preset_key k, c.name n from Preset_Characteristics pc join Characteristics c on c.key_id = pc.characteristic_key").all())
      chars.set(Number(r.k), [...chars.get(Number(r.k)) ?? [], String(r.n)]);
    db.close();
    const want = product.toLowerCase().replace(/\s+(v\d*|\d+)$/i, "");
    return rows.filter((r) => all || String(r.inst).toLowerCase().includes(want) || want.includes(String(r.inst).toLowerCase())).map((r) => ({
      name: String(r.name), folder: [r.inst, r.type, r.sub].filter(Boolean).join("/"), source: "files" as const, description: String(r.comment ?? ""),
      tags: { ...(chars.get(Number(r.id))?.length ? { Character: chars.get(Number(r.id))! } : {}), ...(r.pack ? { Pack: [String(r.pack)] } : {}), ...(r.designer ? { Designer: [String(r.designer)] } : {}) },
    }));
  } finally { rmSync(dirname(tmp), { recursive: true, force: true }); }
}

/** FabFilter: ~/Documents/FabFilter/Presets/<plug-in>/**.ffp, its own preset files (names and folders). */
function fabfilterLibrary(product: string): LibEntry[] {
  const root = join(homedir(), "Documents/FabFilter/Presets", product);
  if (!existsSync(root)) return [];
  const out: LibEntry[] = [];
  const walk = (dir: string, rel: string[]) => {
    for (const n of readdirSync(dir, { withFileTypes: true })) {
      if (n.isDirectory()) walk(join(dir, n.name), [...rel, n.name]);
      else if (n.name.endsWith(".ffp")) out.push({ name: n.name.slice(0, -4), folder: [product, ...rel].join("/"), source: "files" });
    }
  };
  walk(root, []);
  return out;
}

/** Readers for plug-ins whose library is readable files, by vendor and name. */
export const LIBRARY_READERS: { match: (vendor: string, name: string) => string | null; read: (product: string) => LibEntry[] }[] = [
  { match: (v, n) => (/spectrasonics/i.test(v) || /omnisphere|keyscape|trilian/i.test(n) ? (/keyscape/i.test(n) ? "Keyscape" : /trilian/i.test(n) ? "Trilian" : "Omnisphere") : null), read: spectrasonicsLibrary },
  { match: (v, n) => (/arturia/i.test(v) || /^(analog lab|pigments|efx |augmented )/i.test(n) ? n : null), read: arturiaLibrary },
  { match: (v, n) => (/fabfilter/i.test(v) ? n.replace(/\s*\((Mono|Stereo|Mono\/Stereo)\)$/i, "") : null), read: fabfilterLibrary },
];
