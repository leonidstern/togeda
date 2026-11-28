// Plug-in libraries kept in readable files on this computer (Leo 2026-11-28, "1 map on user request"):
// readers for the vendors whose sound lists Togeda can read (names, folders, tags, descriptions), for
// `togeda library map` (./togeda.ts). Read only; nothing leaves the computer.
import { copyFileSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";

export type LibEntry = { name: string; folder: string; tags?: Record<string, string[]>; description?: string; source: "host" | "files" };

const unXml = (t: string) => t.replace(/&#(\d+);/g, (_, n) => String.fromCharCode(Number(n))).replace(/&quot;/g, '"').replace(/&apos;/g, "'").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&amp;/g, "&");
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
          else if (m[2] && /\.(prt|mlt)_omn$|\.(prt|mlt)_[a-z]+$/.test(m[2])) {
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
            out.push({ name: unXml(m[2].replace(/\.(prt|mlt)_[a-z]+$/, "")), folder: unXml([n.name.replace(/\.db$/, ""), ...stack].join("/")), tags, description, source: "files" });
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
