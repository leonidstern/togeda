#!/usr/bin/env node
// Design system check (docs/dev/design-system.md): fails when the web app or the native GPUI editor styles something
// outside the design system, or when the GPUI tokens leave web/src/theme.css. No dependencies, no build: it reads
// files, so it runs in CI's `changes` job on every push and locally as `node .github/ds-check.mjs`.
//
// A line that must break a rule says why with `ds-ok: <reason>` on it (a window size), or on the line before it with
// `ds-ok-next: <reason>` (a Google logo's own colors inside JSX, where a comment can't go).
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";

const ROOT = new URL("..", import.meta.url).pathname;
const problems = [];
const say = (file, line, rule, text) => problems.push(`${relative(ROOT, file)}:${line}  ${rule}\n    ${text.trim().slice(0, 160)}`);

function walk(dir, ok, out = []) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (name === "node_modules" || name === "target" || name.startsWith(".")) continue;
    if (statSync(p).isDirectory()) walk(p, ok, out);
    else if (ok(p)) out.push(p);
  }
  return out;
}
const lines = (file) => readFileSync(file, "utf8").split("\n");
// Code only: drop // comments (not inside strings, roughly) so a comment may name a value.
const code = (l) => l.replace(/(^|[^:"'])\/\/.*$/, "$1");
// Lines a ds-ok or the line before's ds-ok-next excuses.
const excused = (ls, i) => ls[i].includes("ds-ok:") || (i > 0 && ls[i - 1].includes("ds-ok-next:"));

// ---------- the native editor (GPUI, editor/app/src) ----------
const GPUI = join(ROOT, "editor/app/src");
const THEME_RS = join(GPUI, "kit/theme.rs");
const SCALE_OK = (n) => Number.isFinite(n) && Math.abs(n * 4 - Math.round(n * 4)) < 1e-9; // whole px, Tailwind's steps
const rsRules = [
  ["raw color: use a kit::theme color", /\b0x[0-9a-fA-F]{6}\b|\brgba?\(|\bhsla\(/, (f) => f !== THEME_RS],
  ["raw size: use a kit::theme size or theme::sp(steps)", /(?<![\w:])px\(\s*-?\d/, (f) => !f.startsWith(join(GPUI, "kit/"))],
  ["font weight: Regular or Medium only", /FontWeight::(?!NORMAL\b|MEDIUM\b)\w+/],
  ["font: theme::font_family() / theme::ui_font() only (SF Pro Display on a Mac, Inter elsewhere)", /\bfont(_family)?\(\s*"/, (f) => f !== THEME_RS],
  ["corner: theme::R1 (small parts), theme::R2 (controls), theme::round(d) (dots, avatars)",
    /(\.rounded|Corners::all)\((?!\s*(px\(\s*(theme::)?R[12]\s*\)|(theme::)?round\())/],
  ["corner preset: use .rounded(px(theme::R2)) or R1", /\.rounded_(none|xs|sm|md|lg|xl|2xl|3xl)\(\)/],
  ["shadow preset: use theme::shadow_pop / shadow_sheet / shadow_seg", /\.shadow_(xs|sm|md|lg|xl|2xl)\(\)/],
  ["type preset: use .text_size(px(theme::T_*))", /\.text_(xs|sm|base|lg|xl|2xl|3xl)\(\)/],
  ["spacing preset: use theme::sp(steps)", /\.(p|px|py|pt|pb|pl|pr|m|mx|my|mt|mb|ml|mr|gap|gap_x|gap_y)_(\d|neg|px\b)\w*\(\)/],
  ["word: the main output is Main", /"[^"]*\bMaster\b[^"]*"/],
  ["word: US spelling", /"[^"]*\b([Cc]olour|[Cc]entre|[Cc]ancelled|[Nn]ormalis|[Qq]uantis|[Ss]ynchronis|[Bb]ehaviour)\w*[^"]*"/],
  ["word: the app is Togeda, never Togeda Bridge", /"[^"]*Togeda Bridge[^"]*"/],
];
for (const file of walk(GPUI, (p) => p.endsWith(".rs"))) {
  const ls = lines(file);
  ls.forEach((l, i) => {
    if (excused(ls, i)) return;
    const c = code(l);
    for (const [rule, re, when] of rsRules) if ((!when || when(file)) && re.test(c)) say(file, i + 1, rule, l);
    for (const m of c.matchAll(/\bsp\(\s*([-\d.]+)\s*\)/g)) {
      if (!SCALE_OK(Number(m[1]))) say(file, i + 1, "spacing: sp(steps) must land on whole pixels (steps of 0.25)", l);
    }
  });
}

// ---------- the GPUI tokens against theme.css ----------
const css = readFileSync(join(ROOT, "web/src/theme.css"), "utf8");
const cssVar = (name) => {
  const m = css.match(new RegExp(`--${name}:\\s*([^;]+);`));
  if (!m) return null;
  const v = m[1].trim();
  const ref = v.match(/^var\(--([\w-]+)\)$/);
  return ref ? cssVar(ref[1]) : v;
};
const rs = readFileSync(THEME_RS, "utf8");
const rsConst = (name) => {
  const m = rs.match(new RegExp(`pub const ${name}: \\w+ = ([^;]+);`));
  if (!m) return null;
  const v = m[1].trim();
  return /^[A-Z_0-9]+$/.test(v) ? rsConst(v) : v;
};
const hex = (v) => (v || "").toLowerCase().replace(/^0x/, "#");
const num = (v) => parseFloat(v);
const colors = { line: "LINE", well: "WELL", lane: "LANE", raised: "RAISED", side: "SIDE", panel: "PANEL", seg: "SEG", ctl: "CTL",
  sel: "SEL", text: "TEXT", text2: "TEXT2", text3: "TEXT3", ink: "INK", white: "WHITE", accent: "ACCENT", green: "GREEN",
  yellow: "YELLOW", red: "RED", orange: "ORANGE", "ruler-play": "RULER_PLAY", "ruler-tick": "RULER_TICK",
  "ruler-text": "RULER_TEXT", "sel-time": "SEL_TIME", insert: "INSERT" };
const sizes = { "text-micro": "T_MICRO", "text-xs": "T_XS", "text-sm": "T_SM", "text-base": "T_BASE", "text-title": "T_TITLE",
  "text-display": "T_DISPLAY", "radius-1": "R1", "radius-2": "R2", "spacing-ctl-xs": "H_CTL_XS", "spacing-ctl-sm": "H_CTL_SM",
  "spacing-ctl": "H_CTL", "spacing-ctl-lg": "H_CTL_LG", "spacing-seg": "H_SEG", "spacing-bar": "H_BAR",
  "spacing-toolbar": "H_TOOLBAR", "spacing-ruler": "H_RULER", "spacing-track": "H_TRACK", "spacing-take": "H_TAKE",
  "spacing-main": "H_MAIN", "spacing-picture": "H_PICTURE" };
const parity = (what, a, b) => { if (a !== b) problems.push(`editor/app/src/kit/theme.rs  token drift: ${what} is ${b} here, ${a} in web/src/theme.css`); };
for (const [k, r] of Object.entries(colors)) parity(r, hex(cssVar(`color-${k}`)), hex(rsConst(r)));
for (const [k, r] of Object.entries(sizes)) parity(r, num(cssVar(k)), num(rsConst(r)));
const arr = (src, name) => (src.match(new RegExp(`${name}: \\[u32; \\d+\\] = \\[([^\\]]+)\\]`)) || [, ""])[1]
  .split(",").map((s) => s.trim()).filter(Boolean).map((s) => hex(/^[A-Z_]+$/.test(s) ? rsConst(s) : s));
arr(rs, "PERSON").forEach((v, i) => parity(`PERSON[${i}]`, hex(cssVar(`color-person-${i}`)), v));
arr(readFileSync(join(ROOT, "editor/project/src/lib.rs"), "utf8"), "PALETTE")
  .forEach((v, i) => parity(`project::PALETTE[${i}]`, hex(cssVar(`color-track-${i}`)), v));

// ---------- the web app (web/src) ----------
const WEB = join(ROOT, "web/src");
const webSkip = (p) => /\/(media|sync|check)\//.test(p) || /\/(theme\.css|palette\.ts)$/.test(p) || /\/(trace)\//.test(p);
const webRules = [
  ["font weight: Regular or Medium only", /\bfont-(semibold|bold|extrabold|black)\b|font-weight:\s*([6-9]00|bold)|fontWeight:\s*["']?([6-9]00|bold)/],
  ["corner: rounded-1 or rounded-2 (round only for avatars, dots, radios)", /\brounded(-[trbsexy]{1,2})?-(xs|sm|md|lg|xl|2xl|3xl|4xl)\b|\brounded(-[trbsexy]{1,2})?-\[([3-9]|\d\d+)(\.\d+)?px\]|border-radius:\s*([3-9]|\d\d+)px/],
  ["raw color: use a theme.css token (bg-panel, text-text2, var(--color-…))", /\[#[0-9a-fA-F]{3,8}\]|["'`]#[0-9a-fA-F]{3}([0-9a-fA-F]{3})?([0-9a-fA-F]{2})?["'`]/, (f) => /\.tsx?$/.test(f)],
  ["native control: use the kit (Select, progress bars in kit.tsx)", /<select\b|<progress\b/, (f) => f.endsWith(".tsx")],
];
for (const file of walk(WEB, (p) => /\.(tsx?|css)$/.test(p) && !webSkip(p))) {
  const ls = lines(file);
  ls.forEach((l, i) => {
    if (excused(ls, i)) return;
    const c = file.endsWith(".css") ? l.replace(/\/\*.*?\*\//g, "") : code(l);
    for (const [rule, re, when] of webRules) if ((!when || when(file)) && re.test(c)) say(file, i + 1, rule, l);
  });
}

// ---------- tokens.json makes both token blocks ----------
import { execFileSync } from "node:child_process";
try {
  execFileSync(process.execPath, [join(ROOT, "design/tokens.mjs"), "--check"], { stdio: "pipe" });
} catch (e) {
  problems.push(String(e.stderr || e.message).trim());
}

if (problems.length) {
  console.error(`Design system check: ${problems.length} problem(s). Rules: docs/dev/design-system.md\n`);
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log("Design system check: clean (web/src, editor/app/src, GPUI tokens match theme.css).");
