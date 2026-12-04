#!/usr/bin/env node
// Writes the token blocks of web/src/theme.css and crates/app/src/kit/theme.rs from design/tokens.json, the one place
// a token's value is written. `--check` writes nothing and fails when a block differs from what tokens.json makes
// (someone edited theme.css or theme.rs by hand). docs/dev/design-system.md.
import { readFileSync, writeFileSync } from "node:fs";
import { hex as okHex, isOk, p3, parse as okParse, inSrgb } from "./oklch.mjs";

const ROOT = new URL("..", import.meta.url).pathname;
const T = JSON.parse(readFileSync(ROOT + "design/tokens.json", "utf8"));
const entries = (o) => Object.entries(o).filter(([k]) => !k.startsWith("$"));
// A solid color is oklch(…) (design/oklch.mjs); a wide one is {oklch, p3, note}: oklch for sRGB, p3 for P3 screens.
const isWide = (v) => v && typeof v === "object" && !Array.isArray(v) && typeof v.oklch === "string";
const val = (v) => (Array.isArray(v) ? v[0] : isWide(v) ? v.oklch : v);
const note = (v) => (Array.isArray(v) ? v[1] : v && typeof v === "object" ? v.note ?? null : null);
const isRef = (v) => typeof v === "string" && !v.startsWith("#") && !isOk(v);
const isTint = (v) => v && typeof v === "object" && !Array.isArray(v) && typeof v.of === "string";
const isSoft = (v) => v && typeof v === "object" && !Array.isArray(v) && !v.over && !isWide(v) && !isTint(v);
const isSolid = (v) => v && typeof v === "object" && !Array.isArray(v) && v.over;
const hexOf = (k) => { const v = val(T.color[k]); return isRef(v) ? hexOf(v) : okHex(v); };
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
const tintCss = (v) => `rgb(${rgbOf(hexOf(v.of)).join(" ")} / ${Math.round(v.a * 100)}%)`;
const cssColor = (v) => (isTint(v) ? tintCss(v) : isSoft(v) ? softCss(v) : isSolid(v) ? solidHex(v) : isRef(val(v)) ? `var(--color-${val(v)})` : okHex(val(v)));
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
css.push(cssNote(T.space.$note), ...entries(T.space).map(([k, v]) => `  --spacing-${k}: ${v}px;`), "");
css.push(cssNote(T.inset.$note), ...entries(T.inset).map(([k, v]) => `  --inset-${k}: ${v}px;`), "");
css.push(cssNote(T.opacity.$note), ...entries(T.opacity).map(([k, v]) => `  --opacity-${k}: ${v};`), "");
css.push(cssNote(T.part.$note), ...entries(T.part).map(([k, v]) => `  --size-${k}: ${v}px;`), "");
css.push(cssNote(T.motion.$note), ...entries(T.motion).map(([k, v]) => `  --motion-${k}: ${v}ms;`), "");
css.push(cssNote(T.layer.$note), ...entries(T.layer).map(([k, v]) => `  --layer-${k}: ${v};`), "");
css.push(cssNote(T["text-style"].$note), ...entries(T["text-style"]).map(([k, v]) => `  --text-style-${k}: ${v.weight} ${T.type[v.size]}px/${v.lead}px;`), "");
css.push(cssNote(T.color.$note));
for (const [k, v] of entries(T.color)) {
  const n = note(v);
  css.push(`  --color-${k}: ${cssColor(v)};${n ? ` /* ${n} */` : ""}`);
}
css.push("", cssNote(T.track.$note));
// A retired slot ({as, was}) is written as the kept color that stands in for it, so old projects' tracks show that.
T.track.list.forEach((e, i) => css.push(Array.isArray(e) ? `  --color-track-${i}: ${okHex(e[0])}; /* ${e[1]} */`
  : `  --color-track-${i}: ${okHex(T.track.list[e.as][0])}; /* retired ${e.was[1]} ${okHex(e.was[0])}: shows as ${T.track.list[e.as][1]} */`));
const cssBlock = css.join("\n");

// ---------- themes ----------
// A theme's seeds → every color token (A1 of the themes page, Leo 2026-12-04). Soft tokens keep their steps with the
// theme's ink (white in a dark theme, black in a light one) times `steps`; the solid twins are laid over its page.
const ok = (l, c, h) => `oklch(${l.toFixed(2)}% ${c.toFixed(4)} ${h.toFixed(1)})`;
const TOKS = entries(T.color);
// The kept track colors moved by a theme's [lightness, chroma] (hue kept), chroma eased until it fits sRGB.
const moveTrack = (s, [dl, kc]) => {
  const [L, C, H] = okParse(s);
  let l = Math.min(95, Math.max(5, L * 100 + dl)), c = C * kc;
  while (c > 0 && !inSrgb(ok(l, c, H))) c -= 0.002;
  return okHex(ok(l, Math.max(0, c), H));
};
function themeCols(th) {
  const dark = th.mode !== "light", k = th.steps;
  const soft = {}, solid = {};
  const page = ok(th.page, th.tint, th.hue);
  for (const [key, v] of TOKS) if (isSoft(v) && (key.startsWith("line-") || v.keep)) {
    // Lines keep their own ink (a dark line stays dark in a dark theme); a light theme has its own strengths.
    const s = dark ? v : v.light ?? v;
    soft[key] = s.white != null ? { white: s.white } : { black: s.black };
  } else if (isSoft(v)) {
    const a = v.white ?? v.black, isFg = key === "fg" || key === "fg-2" || key === "fg-3";
    const amt = isFg ? th.fg[["fg", "fg-2", "fg-3"].indexOf(key)] : key === "sunk" ? (dark ? a : 0.06 * k) : Math.min(1, a * k);
    soft[key] = key === "sunk" ? { black: +amt.toFixed(3) } : dark ? { white: +amt.toFixed(3) } : { black: +amt.toFixed(3) };
  }
  const plain = {
    // The edge: black under Graphite's page and darker ones, a deep grey of the page under lighter ones (Mid Grey
    // read as black lines: Leo 2026-12-04).
    edge: dark ? ok(th.page <= 23 ? Math.max(0, th.page - 22.73) : th.page * 0.6, th.tint * 0.5, th.hue) : ok(th.page - 26, th.tint, th.hue),
    page, float: ok(th.float, th.tint, th.hue), white: dark ? "oklch(100.00% 0 0.0)" : ok(16, th.tint, th.hue),
    label: th.label ?? val(T.color.label), "on-accent": th["on-accent"] ?? val(T.color["on-accent"]),
    well: ok(dark ? Math.max(0, th.page - 5) : Math.min(100, th.page + 3.5), th.tint, th.hue), accent: th.accent, "sel-time": th.sel,
    insert: dark ? val(T.color.insert) : "oklch(62.00% 0.1300 230.0)",
  };
  for (const w of ["level", "fade-handle", "warning", "danger"]) if (th[w]) plain[w] = th[w];
  // A seed past sRGB eases its chroma until it fits (the hand-written tokens are refused instead).
  for (const [w, x] of Object.entries(plain)) {
    let [L, C, H] = okParse(x);
    while (C > 0 && !inSrgb(ok(L * 100, C, H))) C -= 0.002;
    plain[w] = ok(L * 100, Math.max(0, C), H);
  }
  const hexIn = (key) => {
    if (plain[key]) return okHex(plain[key]);
    const v = T.color[key];
    return isRef(val(v)) ? hexIn(val(v)) : okHex(val(v));
  };
  const layOf = (key) => soft[key] ?? T.color[key];
  const solidIn = (v) => {
    let rgb = rgbOf(hexIn(v.over[0]));
    for (const key of v.over.slice(1)) rgb = lay(rgb, layOf(key));
    const own = { ...v };
    if (own.white != null && !dark) { own.black = own.white; delete own.white; }
    if (own.white != null || own.black != null) rgb = lay(rgb, own);
    return "#" + rgb.map((c) => Math.round(c).toString(16).padStart(2, "0")).join("");
  };
  return TOKS.map(([key, v]) => {
    const f = (n) => (Number.isInteger(n) ? n.toFixed(1) : String(n));
    if (isTint(v)) return `Col::solid(0x${hexIn(v.of).slice(1)}).alpha(${f(v.a)})`;
    if (isSoft(v)) return `Col::${soft[key].white != null ? "white" : "black"}(${f(soft[key].white ?? soft[key].black)})`;
    if (isSolid(v)) return `Col::solid(0x${solidIn(v).slice(1)})`;
    if (plain[key]) return `Col::solid(0x${okHex(plain[key]).slice(1)})`;
    const x = val(v);
    if (isRef(x)) return `Col::solid(0x${hexIn(x).slice(1)})`;
    return `Col::solid(0x${okHex(x).slice(1)})${isWide(v) ? `.wide([${p3(v.p3).map((c) => c.toFixed(4)).join(", ")}])` : ""}`;
  });
}

// ---------- theme.rs ----------
const rs = [];
rs.push(wrap(T.color.$note, "// "));
TOKS.forEach(([k, v], i) => {
  const n = note(v), x = val(v);
  const body = isTint(v) ? `Col = Col::solid(0x${hexOf(v.of).slice(1)}).alpha(${v.a}).at(${i + 1})` : isSoft(v) ? `Col = Col::${v.white != null ? "white" : "black"}(${(v.white ?? v.black)}).at(${i + 1})`
    : `Col = ${isRef(x) ? RS(x) : `Col::solid(0x${(isSolid(v) ? solidHex(v) : okHex(x)).slice(1)})${isWide(v) ? `.wide([${p3(v.p3).map((c) => c.toFixed(4)).join(", ")}])` : ""}.at(${i + 1})`}`;
  rs.push(`pub const ${RS(k)}: ${body};${n ? ` // ${n}` : ""}`);
});
rs.push(`/// How many color tokens there are (each theme's \`cols\`).\npub const COLOR_TOKENS: usize = ${TOKS.length};`);
rs.push(wrap(T.themes.$note, "/// "));
rs.push("pub const THEMES: &[Theme] = &[");
for (const [key, th] of entries(T.themes)) {
  const use = { ...T["track-use"], ...(th["track-use"] ?? {}) }, uses = `ink: ${use.ink}, picked: ${use.picked}`;
  if (!th.mode) { rs.push(`    Theme { key: "${key}", name: "${th.name}", light: false, cols: &[], tracks: &[], ${uses} },`); continue; }
  // A theme's own track colors (`palette`, the kept slots in order) or the kept ones moved by `track`.
  const kept = T.track.list.filter(Array.isArray).map((e, i) => [okHex(e[0]), th.palette ? moveTrack(th.palette[i], [0, 1]) : moveTrack(e[0], th.track)]);
  rs.push(`    Theme { key: "${key}", name: "${th.name}", light: ${th.mode === "light"}, cols: &[`);
  for (const c of themeCols(th)) rs.push(`        ${c},`);
  rs.push(`    ], tracks: &[${kept.map(([a, b]) => `(0x${a.slice(1)}, 0x${b.slice(1)})`).join(", ")}], ${uses} },`);
}
rs.push("];");
// Each written color's oklch(…) as tokens.json has it, and the wide (P3) one where there is one: the lab shows them.
rs.push("/// Each color token written in OKLCH, by its name in tokens.json: (name, oklch, wide oklch or \"\").");
rs.push("pub const OKLCH: &[(&str, &str, &str)] = &[");
for (const [k, v] of entries(T.color)) if (!isTint(v) && !isSoft(v) && isOk(val(v))) rs.push(`    ("${k}", "${val(v)}", "${isWide(v) ? v.p3 : ""}"),`);
rs.push("];");
rs.push(wrap(T.type.$note, "// "), ...entries(T.type).map(([k, v]) => `pub const T_${RS(k)}: f32 = ${v.toFixed(1)};`), "");
rs.push(wrap(T.height.$note, "// "), ...entries(T.height).map(([k, v]) => `pub const H_${RS(k)}: f32 = ${v.toFixed(1)};`), "");
rs.push(wrap(T.radius.$note, "// "), ...entries(T.radius).map(([k, v]) => `pub const R${k}: f32 = ${v.toFixed(1)};`), "");
rs.push(wrap(T.shadow.$note, "// "), ...entries(T.shadow).map(([k, s]) => `pub const SHADOW_${RS(k)}: (f32, f32, f32) = (${s.y.toFixed(1)}, ${s.blur.toFixed(1)}, ${s.alpha}); // y, blur, alpha`), "");
const fl = (n) => (Number.isInteger(n) ? n.toFixed(1) : String(n));
rs.push(wrap(T.opacity.$note, "// "), ...entries(T.opacity).map(([k, v]) => `pub const O_${RS(k)}: f32 = ${fl(v)};`), "");
rs.push(wrap(T["text-style"].$note, "// "), ...entries(T["text-style"]).map(([k, v]) => `pub const TS_${RS(k)}: TextStyle = TextStyle { size: T_${RS(v.size)}, medium: ${v.weight >= 500}, lead: ${fl(v.lead)} };`), "");
rs.push(wrap(T.space.$note, "// "), ...entries(T.space).map(([k, v]) => `pub const SPACE_${RS(k)}: f32 = ${fl(v)};`), "");
rs.push(wrap(T.inset.$note, "// "), ...entries(T.inset).map(([k, v]) => `pub const INSET_${RS(k)}: f32 = ${fl(v)};`), "");
rs.push(wrap(T.part.$note, "// "), ...entries(T.part).map(([k, v]) => `pub const P_${RS(k)}: f32 = ${fl(v)};`), "");
rs.push(wrap(T.motion.$note, "// "), ...entries(T.motion).map(([k, v]) => `pub const M_${RS(k)}: std::time::Duration = std::time::Duration::from_millis(${v});`), "");
rs.push(wrap(T.layer.$note, "// "), ...entries(T.layer).map(([k, v]) => `pub const Z_${RS(k)}: usize = ${v};`));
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
