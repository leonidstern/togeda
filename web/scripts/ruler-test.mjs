// Ruler numbers (src/arrange/rulerMarks.ts): at every zoom the ruler has a
// number on screen or held at its left edge, and zoomed in it numbers beats
// and sixteenths as bars.beats.sixteenths.
// Usage: node web/scripts/ruler-test.mjs

import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/rulerMarks.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "rulerMarks.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.ruler-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { rulerMarks } = await import(tmp.href);
rmSync(tmp);

let fails = 0;
const ok = (cond, what) => { if (!cond) { fails++; console.log("FAIL", what); } };
const PPQ = 960, room = (s) => s.length * 6;
const four = [{ bar: 0, tick: 0, tpb: PPQ * 4, beat: PPQ }];
const W = 900;

// Every zoom from a whole song to a few samples: something to read.
for (let px = 1e-4; px < 200; px *= 1.3) {
  for (const t0 of [0, 1234, PPQ * 4 * 2 + PPQ * 0.3, 1e6]) {
    const { marks, held } = rulerMarks(four, t0, t0 + W / px, px, room);
    ok(marks.length > 0 || held, `px ${px} t0 ${t0}: no number at all`);
    ok(held && held.t <= t0, `px ${px} t0 ${t0}: held ${held?.t} after the left edge`);
    for (let i = 1; i < marks.length; i++) ok((marks[i].t - marks[i - 1].t) * px >= room(marks[i - 1].text), `px ${px}: ${marks[i - 1].text} and ${marks[i].text} overlap`);
  }
}
// Leo's screenshot: sixteenths about 80 px apart, the bar line off screen.
{
  const px = 80 / (PPQ / 4), t0 = PPQ * 4 * 2 + PPQ / 4 + 10; // just past 3.1.2
  const { marks, held } = rulerMarks(four, t0, t0 + W / px, px, room);
  ok(held?.text === "3.1.2", `held ${held?.text}, want 3.1.2`);
  ok(marks[0]?.text === "3.1.3" && marks[1]?.text === "3.1.4" && marks[2]?.text === "3.2", `marks ${marks.slice(0, 3).map((m) => m.text)}`);
}
// Beats when sixteenths don't fit, bars only when beats don't.
{
  const beats = rulerMarks(four, 0, PPQ * 8, 40 / PPQ, room).marks.map((m) => m.text);
  ok(beats.slice(0, 5).join() === "1,1.2,1.3,1.4,2", `beats ${beats.slice(0, 5)}`);
  const bars = rulerMarks(four, 0, PPQ * 4 * 40, 50 / (PPQ * 4), room).marks.map((m) => m.text);
  ok(bars.slice(0, 3).join() === "1,2,3", `bars ${bars.slice(0, 3)}`);
  const few = rulerMarks(four, 0, PPQ * 4 * 400, 10 / (PPQ * 4), room).marks.map((m) => m.text);
  ok(few.slice(0, 3).join() === "1,5,9", `every 4 bars ${few.slice(0, 3)}`);
}
// A 7/8 bar after 4/4 ones numbers its own beats (eighths).
{
  const sigs = [{ bar: 0, tick: 0, tpb: PPQ * 4, beat: PPQ }, { bar: 2, tick: PPQ * 8, tpb: PPQ * 3.5, beat: PPQ / 2 }];
  const m = rulerMarks(sigs, PPQ * 8, PPQ * 12, 60 / (PPQ / 2), room).marks.map((x) => x.text);
  ok(m.slice(0, 3).join() === "3,3.2,3.3", `7/8 ${m.slice(0, 3)}`);
  const late = rulerMarks(sigs, PPQ * 8 + 100, PPQ * 9, 400 / PPQ, room).held;
  ok(late?.text === "3.1.1" || late?.text === "3", `7/8 held ${late?.text}`);
}

if (fails) { console.log(`${fails} failed`); process.exit(1); }
console.log("ruler-test: ok");
