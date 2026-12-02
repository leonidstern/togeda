#!/usr/bin/env node
// Writes the token blocks of web/src/theme.css and crates/app/src/kit/theme.rs from design/tokens.json, the one place
// a token's value is written. `--check` writes nothing and fails when a block differs from what tokens.json makes
// (someone edited theme.css or theme.rs by hand). docs/dev/design-system.md.
import { readFileSync, writeFileSync } from "node:fs";

const ROOT = new URL("..", import.meta.url).pathname;
const T = JSON.parse(readFileSync(ROOT + "design/tokens.json", "utf8"));
const entries = (o) => Object.entries(o).filter(([k]) => !k.startsWith("$"));
const val = (v) => (Array.isArray(v) ? v[0] : v);
const note = (v) => (Array.isArray(v) ? v[1] : v && typeof v === "object" ? v.note ?? null : null);
const isRef = (v) => typeof v === "string" && !v.startsWith("#");
const isSoft = (v) => v && typeof v === "object" && !Array.isArray(v) && !v.over;
const isSolid = (v) => v && typeof v === "object" && !Array.isArray(v) && v.over;
const hexOf = (k) => { const v = val(T.color[k]); return isRef(v) ? hexOf(v) : v; };
const rgbOf = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const lay = (rgb, s) => { const to = s.white != null ? 255 : 0, a = s.white ?? s.black; return rgb.map((c) => c + (to - c) * a); };
// A solid twin: the first token's color with each soft token after it laid on top, then its own white/black if any.
const solidHex = (v) => {
  let rgb = rgbOf(hexOf(v.over[0]));
  for (const k of v.over.slice(1)) rgb = lay(rgb, T.color[k]);
  if (v.white != null || v.black != null) rgb = lay(rgb, v);
  return "#" + rgb.map((c) => Math.round(c).toString(16).padStart(2, "0")).join("");
};
const softCss = (s) => `rgb(${s.white != null ? "255 255 255" : "0 0 0"} / ${Math.round((s.white ?? s.black) * 100)}%)`;
const cssColor = (v) => (isSoft(v) ? softCss(v) : isSolid(v) ? solidHex(v) : isRef(val(v)) ? `var(--color-${val(v)})` : val(v));
const RS = (k) => k.toUpperCase().replace(/-/g, "_");
const wrap = (text, pre, width = 116) => {
  const out = [];
  let line = "";
  for (const w of text.split(" ")) {
    if (line && (pre + line + " " + w).length > width) { out.push(pre + line); line = w; } else line = line ? line + " " + w : w;
  }
  return [...out, pre + line].join("\n");
};
const cssNote = (n) => wrap(n + " */", "     ", 80).replace(/^ {5}/, "  /* ");
const shadowCss = (s) => `0 ${s.y}px ${s.blur}px rgba(0, 0, 0, ${s.alpha})` + (s.edge ? `, inset 0 0 0 1px rgba(255, 255, 255, ${s.edge})` : "");

// ---------- theme.css ----------
const css = [];
css.push(cssNote(T.type.$note), "  --text-*: initial;", ...entries(T.type).map(([k, v]) => `  --text-${k}: ${v}px;`), "");
css.push(cssNote(T.radius.$note), "  --radius-*: initial;", ...entries(T.radius).map(([k, v]) => `  --radius-${k}: ${v}px;`), "");
css.push(cssNote(T.shadow.$note), "  --shadow-*: initial;", ...entries(T.shadow).map(([k, s]) => `  --shadow-${k}: ${shadowCss(s)};`), "");
css.push(cssNote(T.height.$note), ...entries(T.height).map(([k, v]) => `  --spacing-${k}: ${v}px;`), "");
css.push(cssNote(T.color.$note));
for (const [k, v] of entries(T.color)) {
  const n = note(v);
  css.push(`  --color-${k}: ${cssColor(v)};${n ? ` /* ${n} */` : ""}`);
}
css.push("", cssNote(T.track.$note));
// A retired slot ({as, was}) is written as the kept color that stands in for it, so old projects' tracks show that.
T.track.list.forEach((e, i) => css.push(Array.isArray(e) ? `  --color-track-${i}: ${e[0]}; /* ${e[1]} */`
  : `  --color-track-${i}: ${T.track.list[e.as][0]}; /* retired ${e.was[1]} ${e.was[0]}: shows as ${T.track.list[e.as][1]} */`));
const cssBlock = css.join("\n");

// ---------- theme.rs ----------
const rs = [];
rs.push(wrap(T.color.$note, "// "));
for (const [k, v] of entries(T.color)) {
  const n = note(v), x = val(v);
  const body = isSoft(v) ? `Col = Col::${v.white != null ? "white" : "black"}(${(v.white ?? v.black)})`
    : `Col = ${isRef(x) ? RS(x) : `Col::solid(0x${(isSolid(v) ? solidHex(v) : x).slice(1)})`}`;
  rs.push(`pub const ${RS(k)}: ${body};${n ? ` // ${n}` : ""}`);
}
rs.push(wrap(T.type.$note, "// "), ...entries(T.type).map(([k, v]) => `pub const T_${RS(k)}: f32 = ${v.toFixed(1)};`), "");
rs.push(wrap(T.height.$note, "// "), ...entries(T.height).map(([k, v]) => `pub const H_${RS(k)}: f32 = ${v.toFixed(1)};`), "");
rs.push(wrap(T.radius.$note, "// "), ...entries(T.radius).map(([k, v]) => `pub const R${k}: f32 = ${v.toFixed(1)};`), "");
rs.push(wrap(T.shadow.$note, "// "), ...entries(T.shadow).map(([k, s]) => `pub const SHADOW_${RS(k)}: (f32, f32, f32) = (${s.y.toFixed(1)}, ${s.blur.toFixed(1)}, ${s.alpha}); // y, blur, alpha`));
const rsBlock = rs.join("\n");

// ---------- write or check ----------
const BEGIN = "tokens.json: begin (made by design/tokens.mjs, don't edit by hand)", END = "tokens.json: end";
const files = [
  ["web/src/theme.css", `  /* ${BEGIN} */`, `  /* ${END} */`, cssBlock],
  ["crates/app/src/kit/theme.rs", `// ${BEGIN}`, `// ${END}`, rsBlock],
];
const check = process.argv.includes("--check");
const wrong = [];
for (const [file, b, e, block] of files) {
  const src = readFileSync(ROOT + file, "utf8");
  const i = src.indexOf(b), j = src.indexOf(e);
  if (i < 0 || j < i) { wrong.push(`${file}: no tokens.json block`); continue; }
  const next = src.slice(0, i + b.length) + "\n" + block + "\n" + src.slice(j);
  if (next === src) continue;
  if (check) wrong.push(`${file}: its token block differs from design/tokens.json (change tokens.json, then run node design/tokens.mjs)`);
  else { writeFileSync(ROOT + file, next); console.log("wrote", file); }
}
if (wrong.length) { console.error(wrong.join("\n")); process.exit(1); }
if (check) console.log("Tokens: theme.css and theme.rs match design/tokens.json.");
