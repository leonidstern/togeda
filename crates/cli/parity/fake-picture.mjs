#!/usr/bin/env node
// A stand-in togeda-picture for the parity run (run.mjs passes it as TOGEDA_PICTURE; the Mac job passes the real tool).
// It answers what the real one prints, from made-up numbers: a "video" is a small JSON file
//   {"w":1920,"h":1080,"fps":25,"dur":12.5,"tc":3600,"cuts":[3.5,7.25],"bright":[0.5,0.3,0.7],"move":[0.01,0.05,0.002]}
// (any other file reads as 1280x720, 24 fps, 10 s, no cuts). Stills, sheets and renders are small text files.
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";

const argv = process.argv.slice(2);
const out = (v) => { process.stdout.write(`${JSON.stringify(v)}\n`); };
const touch = (p, text = "x") => { mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, text); return p; };
const info = (file) => {
  let j = {};
  try { j = JSON.parse(readFileSync(file, "utf8")); } catch { /* plain file */ }
  return { w: 1280, h: 720, fps: 24, dur: 10, tc: 0, cuts: [], bright: [], move: [], ...j };
};
const r3 = (x) => Math.round(x * 1000) / 1000;

if (argv[0] === "--cut" || argv[0] === "--video") {
  const rest = argv.slice(2);
  const at = (f) => { const i = rest.indexOf(f); return i < 0 ? null : rest[i + 1]; };
  if (rest.includes("--stills")) {
    const i = rest.indexOf("--stills"), made = [];
    for (let k = i + 1; k < rest.length && !rest[k].startsWith("-"); k++) { const p = rest[k].slice(rest[k].indexOf("=") + 1); made.push(touch(p, `still ${rest[k]}`)); }
    out({ stills: made });
  } else if (at("--sheet")) { touch(at("--sheet"), `sheet ${at("--at")} ${at("--labels")} ${at("--cols")}`); out({ sheet: at("--sheet") }); }
  else if (at("--luma")) {
    const ts = at("--luma").split(",").map(Number);
    out({ frame: ts.map((t, k) => (t < 0.3 ? 0.01 : k % 7 === 5 ? 0.9 : 0.5)), shots: ts.map((t) => (t < 0.3 ? 0.01 : 0.45)) });
  } else if (at("--render")) {
    const segs = JSON.parse(readFileSync(at("--segments"), "utf8"));
    touch(at("--render"), `render ${segs.length}`);
    out({ rendered: segs.length });
  } else out({ error: "--cut needs --stills, --sheet, --luma or --render" });
} else if (argv[0] === "--proxy") {
  touch(argv[2], "proxy");
  out({ proxy: argv[2] });
} else if (argv[0] === "--share") {
  touch(argv[2], "share");
  out({ secs: 1 });
} else if (argv.includes("--pin")) {
  const made = [];
  for (let i = 0; i < argv.length; i++) if (argv[i] === "--pin") { made.push(touch(argv[i + 6], `pin ${argv.slice(i + 1, i + 6)}`)); i += 6; }
  out({ pins: made });
} else if (!argv[0] || !existsSync(argv[0])) {
  process.stderr.write("usage: togeda-picture <video> [--frames <dir>] [--no-cuts] [--prints <file>] [--pin …]\n");
  process.exit(1);
} else {
  const file = argv[0], v = info(file);
  if (v.broken) { out({ error: "no picture in it" }); process.exit(2); }
  const flag = (f) => { const i = argv.indexOf(f); return i < 0 ? null : argv[i + 1]; };
  const noCuts = argv.includes("--no-cuts") && !flag("--prints");
  const cuts = noCuts ? [] : v.cuts;
  if (flag("--prints")) {
    // Per frame: its second (float64) and 144 brightness bytes (16x9), the picture's brightness a shot at a time.
    const n = Math.round(v.dur * v.fps), rec = 152, b = Buffer.alloc(n * rec);
    const bounds = [0, ...cuts, v.dur + 1];
    for (let i = 0; i < n; i++) {
      const t = i / v.fps, s = bounds.findIndex((x, k) => t >= x && t < bounds[k + 1]);
      b.writeDoubleLE(t, i * rec);
      for (let k = 0; k < 144; k++) b[i * rec + 8 + k] = Math.min(255, Math.round(255 * (v.bright[s] ?? 0.5)) + (i % 2 ? Math.round(255 * (v.move[s] ?? 0.01)) : 0));
    }
    writeFileSync(flag("--prints"), b);
  }
  const frames = [];
  if (flag("--frames")) {
    const dir = flag("--frames"), when = [0.04, ...cuts.map((t) => t + 0.1)];
    when.forEach((t, i) => { frames.push(touch(join(dir, `shot-${String(i).padStart(2, "0")}-${Math.min(t, Math.max(0, v.dur - 0.05)).toFixed(2).padStart(7, "0")}s.jpg`), `shot ${i}`)); });
  }
  out({ name: basename(file), size: statSync(file).size, w: v.w, h: v.h, fps: Number(v.fps.toFixed(3)), dur: Number(v.dur.toFixed(3)), tc: Number(v.tc.toFixed(3)), cuts: cuts.map((t) => r3(t)), frames });
}
