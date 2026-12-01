#!/usr/bin/env node
// One-time rename to the semantic tokens (Leo 2026-12-01, tokens options 2 and 5): the nine greys, text colors and
// status colors get the names of what they're for, in the web app (web/src) and the GPUI editor (crates/app/src).
// Run it on a branch made before the rename, after merging main: `node design/rename-tokens.mjs`. It edits files in
// place and is safe to run twice. Rules per line:
//   - a floating surface (a line with shadow-pop/shadow-sheet, a Dialog, popPanel, deferred(), a menu or sheet in the
//     GPUI kit) takes `float` for the old panel grey: menus, pop-ups and sheets stay solid (hard);
//   - a part drawn over other content (absolute, fixed, sticky on the web; painted in GPUI: draw.rs, session_view
//     paint, kit meter/knob/toggle) takes the solid twins of the soft fills, so nothing shows through;
//   - everything else takes the soft fills: white at 4, 8, 12, 20 %.
import { readFileSync, writeFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

const ROOT = new URL("..", import.meta.url).pathname;
const SOFT = { line: "edge", well: "sunk", lane: "page", raised: "fill-1", side: "fill-1", panel: "fill-2", seg: "fill-2",
  ctl: "fill-3", sel: "fill-4", text: "fg", text2: "fg-2", text3: "fg-3", green: "level", yellow: "warning", red: "danger",
  orange: "warning" };
const SOLID = { ...SOFT, raised: "fill-1-solid", side: "fill-1-solid", panel: "fill-2-solid", seg: "fill-2-twice-solid",
  ctl: "fill-3-solid", sel: "fill-4-solid" };
const FLOAT = { ...SOFT, panel: "float" };
const OLD = Object.keys(SOFT).sort((a, b) => b.length - a.length).join("|");

function walk(dir, ok, out = []) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (name === "node_modules" || name === "target" || name.startsWith(".")) continue;
    if (statSync(p).isDirectory()) walk(p, ok, out);
    else if (ok(p)) out.push(p);
  }
  return out;
}
const pick = (line, floatRe, overRe) => (floatRe.test(line) ? FLOAT : overRe.test(line) ? SOLID : SOFT);
let changed = 0;
const edit = (file, fn) => {
  const src = readFileSync(file, "utf8");
  const next = src.split("\n").map(fn).join("\n");
  if (next !== src) { writeFileSync(file, next); changed++; }
};

// ---------- web ----------
const UTIL = new RegExp(`(?<![\\w-])((?:[\\w\\[\\]&=-]+:)*!?(?:bg|text|border(?:-[trblxyse])?|fill|stroke|outline|ring|ring-offset|divide|from|to|via|accent|caret|decoration|placeholder))-(${OLD})(?![\\w-])`, "g");
const VAR = new RegExp(`--color-(${OLD})(?![\\w-])`, "g");
const webFloat = /shadow-pop|shadow-sheet|popPanel|<Dialog|<Popover|<Modal/;
const webOver = /\b(absolute|fixed|sticky)\b/;
const webFiles = walk(join(ROOT, "web/src"), (p) => /\.(tsx?|css|html)$/.test(p) && !/\/(theme\.css|palette\.ts)$/.test(p))
  .concat(walk(join(ROOT, "web"), (p) => /web\/[^/]+\.html$/.test(p)));
for (const f of webFiles) edit(f, (l) => {
  const m = pick(l, webFloat, webOver);
  return l.replace(UTIL, (_, pre, old) => `${pre}-${m[old]}`).replace(VAR, (_, old) => `--color-${m[old]}`);
});
// theme.css outside its generated block (body, scrollbars, the dev pages' styles).
{
  const f = join(ROOT, "web/src/theme.css");
  const src = readFileSync(f, "utf8");
  const [a, rest] = src.split("/* tokens.json: begin");
  const [block, b] = rest.split("/* tokens.json: end */");
  const fix = (s) => s.replace(VAR, (_, old) => `--color-${SOFT[old]}`).replace(UTIL, (_, pre, old) => `${pre}-${SOFT[old]}`);
  const next = fix(a) + "/* tokens.json: begin" + block + "/* tokens.json: end */" + fix(b);
  if (next !== src) { writeFileSync(f, next); changed++; }
}

// ---------- GPUI ----------
const UP = (k) => k.toUpperCase().replace(/-/g, "_");
const RS = new RegExp(`\\btheme::(${Object.keys(SOFT).map(UP).sort((a, b) => b.length - a.length).join("|")})\\b`, "g");
const painted = /\/(draw\.rs|session_view\/paint\.rs|kit\/(meter|knob|toggle)\.rs)$/;
const floating = /\/kit\/(menu|sheet)\.rs$/;
for (const f of walk(join(ROOT, "crates/app/src"), (p) => p.endsWith(".rs") && !p.endsWith("kit/theme.rs"))) {
  edit(f, (l) => {
    const m = floating.test(f) || /shadow_pop|shadow_sheet|deferred\(/.test(l) ? FLOAT : painted.test(f) ? SOLID : SOFT;
    // mix() and other u32 helpers take a token's `.rgb` (tokens are theme::Col since the rename).
    return l.replace(RS, (_, old) => `theme::${UP(m[old.toLowerCase()])}`)
      .replace(/\bmix\(([^,()]+), theme::([A-Z_0-9]+),/g, "mix($1, theme::$2.rgb,").replace(/\bmix\(theme::([A-Z_0-9]+),/g, "mix(theme::$1.rgb,")
      .replace(/\.rgb\.rgb\b/g, ".rgb");
  });
}
console.log(`Renamed tokens in ${changed} files.`);
