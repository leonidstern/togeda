#!/usr/bin/env node
// Design system check (docs/dev/design-system.md): fails when the web app or the native GPUI editor styles something
// outside the design system, or when the GPUI tokens leave web/src/theme.css. No dependencies, no build: it reads
// files, so it runs in CI's `changes` job on every push and locally as `node .github/ds-check.mjs`.
//
// A line that must break a rule says why with `ds-ok: <reason>` on it (a window size), or on the line before it with
// `ds-ok-next: <reason>` (a Google logo's own colors inside JSX, where a comment can't go).
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { hex as okHex } from "../design/oklch.mjs";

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

// ---------- the native editor (GPUI, crates/app/src) ----------
const GPUI = join(ROOT, "crates/app/src");
const THEME_RS = join(GPUI, "kit/theme.rs");
const SCALE_OK = (n) => Number.isFinite(n) && Math.abs(n * 4 - Math.round(n * 4)) < 1e-9; // whole px, Tailwind's steps
const rsRules = [
  ["raw color: use a kit::theme color", /\b0x[0-9a-fA-F]{6}\b|\brgba?\(|\bhsla\(/, (f) => f !== THEME_RS],
  ["raw size: use a kit::theme size or theme::sp(steps)", /(?<![\w:])px\(\s*-?\d/, (f) => !f.startsWith(join(GPUI, "kit/"))],
  // One weight (Leo 2026-12-04, "idk if we even need bold fonts, lets add weight only with color"): emphasis by color, FG_2 → FG.
  ["font weight: Regular only; emphasis by color (FG_2 → FG)", /FontWeight::(?!NORMAL\b)\w+/, (f) => !f.includes("/lab/")],
  ["font: theme::font_family() / theme::ui_font() only (Inter)", /\bfont(_family)?\(\s*"/, (f) => f !== THEME_RS],
  ["type: a window root sets .ui_type() (Inter and tabular digits), never its own font_family", /\.font_family\(/, (f) => f !== THEME_RS],
  ["type: font features come from theme::features() on every text (tabular digits, Leo 2026-12-03)", /\.font_features\(|\bFontFeatures\(/, (f) => f !== THEME_RS],
  ["number sign: a format's + flag writes a hyphen for minus; use editor_core::typo::signed", /\{[\w.]*:(.?[<^>])?\+/],
  ["font: no other font named in a string (Inter only, Leo 2026-12-02)", /"[^"\n]*(-apple-system|BlinkMacSystemFont|Helvetica|SF Pro|\.SystemUIFont|DejaVu)/, (f) => f !== THEME_RS],
  ["corner: theme::R1 (small parts), theme::R2 (controls), theme::round(d) (dots, avatars)",
    /(\.rounded|Corners::all)\((?!\s*(px\(\s*(theme::)?R[12]\s*\)|(theme::)?round\())/],
  ["corner preset: use .rounded(px(theme::R2)) or R1", /\.rounded_(none|xs|sm|md|lg|xl|2xl|3xl)\(\)/],
  ["shadow preset: use theme::shadow_pop / shadow_sheet", /\.shadow_(xs|sm|md|lg|xl|2xl)\(\)/],
  ["type preset: use .text_size(px(theme::T_*))", /\.text_(xs|sm|base|lg|xl|2xl|3xl)\(\)/],
  ["spacing preset: use theme::sp(steps)", /\.(p|px|py|pt|pb|pl|pr|m|mx|my|mt|mb|ml|mr|gap|gap_x|gap_y)_(\d|neg|px\b)\w*\(\)/],
  // The line system (Leo 2026-12-04, "do recs and everything 1pt"): every line is 1 pt, in a line token, through
  // kit::line; black or white at a chosen opacity isn't a line color.
  ["line: 1 pt only (kit::line)", /\.border(_[tblrxy])?_[2-9]\(\)/],
  ["line: a border takes kit::line's colors (edge_color, outline, clear, edge), the accent, warning or danger", /\.border_color\((?!\s*(crate::kit::)?(line|groove)::|\s*theme::c\(theme::(ACCENT|WARNING|DANGER|LINE_[A-Z_]+)\)|\s*if\b)/, (f) => !f.startsWith(join(GPUI, "kit/")) && !f.startsWith(join(GPUI, "lab/"))],
  ["line: no device-pixel lines outside kit::line (everything 1 pt)", /1\.0 \/ window\.scale_factor\(\)/, (f) => !f.startsWith(join(GPUI, "kit/")) && !f.startsWith(join(GPUI, "lab/"))],
  // Semantic tokens (Leo 2026-12-04, "do all" on the semantic tokens page): screens use roles, never a number.
  ["role: a color at a chosen opacity isn't a token; use a role (hover, pressed, accent-wash, scrim, halo…) or theme::O_*", /theme::ca\([^,]+, [0-9]/, (f) => !f.startsWith(join(GPUI, "kit/")) && !f.startsWith(join(GPUI, "lab/"))],
  ["role: dim with theme::O_DISABLED, O_DIM, O_QUIET or O_HOVER", /\.opacity\([0-9]/, (f) => !f.startsWith(join(GPUI, "kit/")) && !f.startsWith(join(GPUI, "lab/"))],
  ["text style: a line height is a text style's lead (theme::TS_*)", /line_height\(px\([0-9]/, (f) => !f.startsWith(join(GPUI, "kit/")) && !f.startsWith(join(GPUI, "lab/"))],
  ["part: knob sizes are theme::P_KNOB*", /const [A-Z_]*KNOB[A-Z_]*: f32 = [0-9]/, (f) => !f.startsWith(join(GPUI, "lab/")) && !f.endsWith("kit/theme.rs")],
  ["part: icon sizes are theme::ICON or ICON_LG", /\b(glyph|turned)\([^;]*?, [0-9]+\)/, (f) => !f.startsWith(join(GPUI, "lab/"))],
  ["motion: a kit control's timing is a motion token (theme::M_*)", /(?<!t0 \+ )Duration::from_millis\([0-9]/, (f) => f.startsWith(join(GPUI, "kit/")) && !f.endsWith("theme.rs")],
  // Four sizes in the app (Leo 2026-12-04, "text size a)"): 8, 10, 11, 13; sm, title and display are the web pages' only.
  ["type: the app's sizes are T_NANO, T_MICRO, T_XS and T_BASE", /\bT_(SM|TITLE|DISPLAY)\b/, (f) => !f.endsWith("kit/theme.rs")],
  ["layer: what draws over what is a layer token (theme::Z_*)", /with_priority\([0-9]/, (f) => !f.startsWith(join(GPUI, "lab/"))],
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
      const n = Number(m[1]);
      if (!SCALE_OK(n) || (n !== 0.25 && Math.abs(n * 2 - Math.round(n * 2)) > 1e-9)) say(file, i + 1, "spacing: sp(steps) on the 2 px grid (steps of 0.5; 0.25 only for a 1 px hairline)", l);
    }
  });
}

// Words the editor's logic writes for the screen (crates/editor_core) take the true minus sign too.
for (const file of walk(join(ROOT, "crates/editor_core/src"), (p) => p.endsWith(".rs"))) {
  const ls = lines(file);
  ls.forEach((l, i) => { if (!excused(ls, i) && /\{[\w.]*:(.?[<^>])?\+/.test(code(l))) say(file, i + 1, "number sign: a format's + flag writes a hyphen for minus; use typo::signed", l); });
}

// ---------- insets: one per kind of box, set in the kit container ----------
// Leo 2026-12-04 (margin system, "do it"): a box's padding is its kind's inset (tokens `inset`: sheet, panel, pop, card),
// written once in its container; screens never pad those boxes. Each container is found by an anchor, and its own
// chain (up to its first child or the function's end) may pad only with its INSET_* (a card's bars: across only, their
// height is their own). An INSET_* elsewhere is misuse.
{
  const BOXES = [
    ["crates/app/src/kit/sheet.rs", '.id("sheet")', "SHEET"],
    ["crates/app/src/panels/app_settings.rs", '.id("app-settings")', "SHEET"],
    ["crates/app/src/app/timeline_float.rs", ".role(gpui::Role::Dialog)", "PANEL"],
    ["crates/app/src/panels/side.rs", 'div().id("side-head")', "PANEL"],
    ["crates/app/src/panels/side.rs", 'div().id("side-tabs")', "PANEL"],
    ["crates/app/src/panels/side.rs", '.id("chat")\n', "PANEL"],
    ["crates/app/src/panels/side.rs", 'div().id("chat-box")', "PANEL"],
    ["crates/app/src/panels/audio.rs", "pub fn pop(", "POP"],
    ["crates/app/src/panels/pin_card.rs", '.id("pin-card")', "POP"],
    ["crates/app/src/panels/devices.rs", '.id("fx-picker")', "POP"],
    ["crates/app/src/panels/devices_card.rs", "// Lighter panels P-b (Leo 2026-12-03): the line over the foot", "CARD", "x"],
    ["crates/app/src/panels/devices_card.rs", ".children(said.map(|w| div()", "CARD", "x"],
    // The picture's Track View cards and the picture window's title row (Leo 2026-12-05, picture track B and D3).
    ["crates/app/src/app/picture_view.rs", ".child(div().flex_1().min_h_0().flex().flex_col().gap(px(theme::SPACE_TIGHT))", "CARD", "x"],
    ["crates/app/src/picture.rs", "        let mut bar = div()", "PANEL", "x"],
  ];
  const lineOf = (src, i) => src.slice(0, i).split("\n").length;
  for (const [file, anchor, kind, axes] of BOXES) {
    const src = readFileSync(join(ROOT, file), "utf8"), a = src.indexOf(anchor);
    if (a < 0) { problems.push(`${file}  insets: the ${kind.toLowerCase()} container ${JSON.stringify(anchor)} is gone; update .github/ds-check.mjs BOXES`); continue; }
    const ends = [src.indexOf(".child(", a + anchor.length), src.indexOf(".children(", a + anchor.length), src.indexOf("\n}\n", a)].filter((i) => i > 0);
    const chain = src.slice(a, Math.min(...ends));
    for (const m of chain.matchAll(/\.(p|px|py|pt|pb|pl|pr)\(((?:[^()]|\([^()]*\))*)\)/g))
      if (!(axes === "x" && /^p[ytb]$/.test(m[1])) && !m[2].includes(`INSET_${kind}`)) say(join(ROOT, file), lineOf(src, a + m.index), "insets", `a ${kind.toLowerCase()} pads with its inset only: ${m[0]} → .${m[1]}(px(theme::INSET_${kind}))`);
  }
  const home = { SHEET: ["kit/sheet.rs", "panels/app_settings.rs"], PANEL: ["app/timeline_float.rs", "panels/side.rs", "picture.rs"], POP: ["panels/audio.rs", "panels/pin_card.rs", "panels/devices.rs"], CARD: ["panels/devices_card.rs", "app/picture_view.rs"] };
  for (const file of walk(GPUI, (p) => p.endsWith(".rs"))) {
    const rel = relative(GPUI, file);
    if (rel === "kit/theme.rs" || rel.startsWith("lab/")) continue;
    readFileSync(file, "utf8").split("\n").forEach((l, i) => {
      for (const m of l.matchAll(/INSET_([A-Z]+)/g)) if (home[m[1]] && !home[m[1]].includes(rel)) say(file, i + 1, "insets", `INSET_${m[1]} belongs to ${home[m[1]].join(", ")}: ${l}`);
    });
  }
}

// ---------- the GPUI track palette against theme.css ----------
// Every other token is written into both apps by design/tokens.mjs (checked below); project::PALETTE lives in the
// project crate, so it is compared here.
const css = readFileSync(join(ROOT, "web/src/theme.css"), "utf8");
const hex = (v) => (v || "").toLowerCase().replace(/^0x/, "#");
const palette = (readFileSync(join(ROOT, "crates/project/src/lib.rs"), "utf8").match(/PALETTE: \[u32; \d+\] = \[([^\]]+)\]/) || [, ""])[1]
  .split(",").map((s) => s.trim()).filter(Boolean).map(hex);
palette.forEach((v, i) => {
  const m = css.match(new RegExp(`--color-track-${i}:\\s*([^;]+);`));
  if (!m || hex(m[1].trim()) !== v) problems.push(`crates/project/src/lib.rs  token drift: PALETTE[${i}] is ${v}, ${m ? m[1].trim() : "missing"} in web/src/theme.css`);
});

// ---------- one label color on every track color ----------
// Leo 2026-12-01 ("remove colors that needed diff font color"): every kept track color carries the page's dark text at
// 4.5:1 or better, so no clip needs a second label color. A retired slot ({as, was} in tokens.json) shows as a kept one;
// the kept slots are the ones the menus offer and new tracks take (palette.ts KEPT, project::KEPT).
{
  const T = JSON.parse(readFileSync(join(ROOT, "design/tokens.json"), "utf8"));
  const lum = (c) => { const n = parseInt(okHex(c).slice(1), 16); return [16, 8, 0].map((s) => (n >> s) & 255).map((v) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)).reduce((a, v, i) => a + v * [0.2126, 0.7152, 0.0722][i], 0); };
  const page = lum(T.color.page[0]);
  const kept = [];
  T.track.list.forEach((e, i) => {
    if (!Array.isArray(e)) {
      if (!Array.isArray(T.track.list[e.as])) problems.push(`design/tokens.json  track ${i} is retired as ${e.as}, which is not a kept color`);
      return;
    }
    kept.push(i);
    const ratio = (lum(e[0]) + 0.05) / (page + 0.05);
    if (ratio < 4.5) problems.push(`design/tokens.json  track ${i} ${okHex(e[0])} (${e[1]}): page text on it is ${ratio.toFixed(2)}:1, under 4.5:1; every track color takes the same dark label`);
  });
  // A theme's own track colors (`palette`): one per kept slot, its label at 4.5:1 or better on each (Leo 2026-12-04).
  for (const [key, th] of Object.entries(T.themes)) if (th.palette) {
    if (th.palette.length !== kept.length) problems.push(`design/tokens.json  theme ${key}: palette has ${th.palette.length} colors, the kept slots are ${kept.length}`);
    const lab = lum(th.label ?? T.color.label[0]);
    th.palette.forEach((c, i) => {
      const [a, b] = [lum(c), lab].sort((x, y) => y - x), ratio = (a + 0.05) / (b + 0.05);
      if (ratio < 4.5) problems.push(`design/tokens.json  theme ${key} palette ${i} ${okHex(c)}: its label on it is ${ratio.toFixed(2)}:1, under 4.5:1`);
    });
  }
  const list = (file, re) => ((readFileSync(join(ROOT, file), "utf8").match(re) || [, ""])[1]).split(",").map((s) => s.trim()).filter(Boolean).map(Number);
  for (const [file, re] of [["web/src/palette.ts", /export const KEPT = \[([^\]]*)\]/], ["crates/project/src/lib.rs", /pub const KEPT: \[i64; \d+\] = \[([^\]]*)\]/]]) {
    if (list(file, re).join() !== kept.join()) problems.push(`${file}  KEPT is [${list(file, re)}], design/tokens.json keeps [${kept}]`);
  }
}

// ---------- the web app (web/src) ----------
const WEB = join(ROOT, "web/src");
const webSkip = (p) => /\/(media|sync|check)\//.test(p) || /\/(theme\.css|palette\.ts)$/.test(p) || /\/(trace)\//.test(p);
const webRules = [
  // One weight on the web pages too (Leo 2026-12-04, "do it" on the ds-update page, rec 4).
  ["font weight: Regular only; emphasis by color", /\bfont-(medium|semibold|bold|extrabold|black)\b|font-weight:\s*([5-9]00|bold)|fontWeight:\s*["']?([5-9]00|bold)/],
  ["corner: rounded-1 or rounded-2 (round only for avatars, dots, radios)", /\brounded(-[trbsexy]{1,2})?-(xs|sm|md|lg|xl|2xl|3xl|4xl)\b|\brounded(-[trbsexy]{1,2})?-\[([3-9]|\d\d+)(\.\d+)?px\]|border-radius:\s*([3-9]|\d\d+)px/],
  ["raw color: use a theme.css token (bg-panel, text-text2, var(--color-…))", /\[#[0-9a-fA-F]{3,8}\]|["'`]#[0-9a-fA-F]{3}([0-9a-fA-F]{3})?([0-9a-fA-F]{2})?["'`]/, (f) => /\.tsx?$/.test(f)],
  ["spacing: a Tailwind step (p-1.5, gap-px), not p-[6px]", /(^|[^-\w])-?(p|px|py|pt|pb|pl|pr|ps|pe|m|mx|my|mt|mb|ml|mr|ms|me|gap|gap-x|gap-y|space-x|space-y)-\[-?[\d.]+px\]/, (f) => /\.tsx?$/.test(f)],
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
console.log("Design system check: clean (web/src, crates/app/src, GPUI tokens match theme.css).");
