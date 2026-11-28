// Timecode for the picture track (src/arrange/timecode.ts): labels at every
// rate, drop frame, typed timecodes, and the picture's frame at a song time.
// Usage: node web/scripts/timecode-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/timecode.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "timecode.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.timecode-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { RATES, framesToTc, tcToFrames, nearestRate, rateId, rateLabel, frameAt, timeOfFrame, tcAt, timeOfTc, lengthToFrames, framesToLength } = await import(tmp.href);
rmSync(tmp);

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const rate = (id) => RATES.find((r) => r.id === id).rate;
const eq = (name, got, want) => ok(name, got === want, `${got}${got === want ? "" : ` (want ${want})`}`);

eq("24 fps one hour", framesToTc(24 * 3600, rate("24")), "01:00:00:00");
eq("23.976 counts 24 a second", framesToTc(24 * 60 + 23, rate("23.976")), "00:01:00:23");
eq("25 fps", framesToTc(25 * 61 + 3, rate("25")), "00:01:01:03");
// 29.97 drop frame: 00:00:59;29 is followed by 00:01:00;02, and minute 10 keeps 00 and 01.
const df = rate("29.97df");
eq("drop frame before the first minute", framesToTc(1799, df), "00:00:59;29");
eq("drop frame skips 00 and 01", framesToTc(1800, df), "00:01:00;02");
eq("drop frame minute 10 keeps 00", framesToTc(17982, df), "00:10:00;00");
eq("drop frame one hour of frames", framesToTc(107892, df), "01:00:00;00");
eq("59.94 drop skips 00 to 03", framesToTc(3600, rate("59.94df")), "00:01:00;04");
eq("non-drop 29.97 one hour of frames is behind", framesToTc(107892, rate("29.97")), "00:59:56:12");
eq("negative wraps from 24 hours", framesToTc(-1, rate("25")), "23:59:59:24");

// Typed timecodes round-trip at every rate, and bad ones are refused.
let roundTrip = true;
for (const r of RATES) for (const f of [0, 1, 1799, 1800, 17982, 107892, 2000000]) {
  const back = tcToFrames(framesToTc(f, r.rate), r.rate);
  if (back !== f) { roundTrip = false; console.log(`  ${r.id} ${f} -> ${framesToTc(f, r.rate)} -> ${back}`); }
}
ok("labels round-trip at every rate", roundTrip);
eq("short forms fill from the left", tcToFrames("1:00", rate("24")), 24);
eq("dots work as separators", tcToFrames("01.00.00.00", rate("25")), 25 * 3600);
ok("frame past the rate is refused", tcToFrames("00:00:00:24", rate("24")) === null);
ok("letters are refused", tcToFrames("1h", rate("24")) === null);

eq("23.98 from a file is 23.976", rateId(nearestRate(23.98)), "23.976");
eq("29.97 drop from a file", rateId(nearestRate(29.97, true)), "29.97df");
eq("25 can't be drop frame", rateId(nearestRate(25, true)), "25");

// A picture starting at 01:00:00:00, 2 s into the song, 23.976.
const p = { rate: rate("23.976"), tc: 24 * 3600, at: 2, offset: 0 };
eq("first frame at its start", frameAt(p, 2), 0);
eq("one frame later", frameAt(p, 2 + 1001 / 24000), 1);
eq("timecode two seconds of picture in", tcAt(p, 2 + 48 * 1001 / 24000), "01:00:02:00");
ok("frame start round-trips", frameAt(p, timeOfFrame(p, 500)) === 500);
ok("a timecode before the song is null", timeOfTc(p, 24 * 3600 - 100) === null);
ok("a timecode finds its time", Math.abs(timeOfTc(p, 24 * 3600 + 24) - (2 + 24 * 1001 / 24000)) < 1e-9);
// A picture that starts at 23:59:59:23 runs on past midnight: the next frame's label is 00:00:00:00 and maps back.
{
  const q = { rate: rate("24"), tc: 24 * 86400 - 1, at: 0, offset: 0 };
  ok("the frame after 23:59:59:23 is labelled 00:00:00:00", tcAt(q, 1 / 24 + 1e-6) === "00:00:00:00");
  ok("that label maps back across the wrap", Math.abs(timeOfTc(q, 0, 100) - 1 / 24) < 1e-9, String(timeOfTc(q, 0, 100)));
  ok("with no length a label before the start stays null", timeOfTc(q, 0) === null);
}
ok("a rate that isn't listed shows its own number", rateLabel({ fps: 48, df: false }) === "48 fps", rateLabel({ fps: 48, df: false }));
ok("a listed rate keeps its label", rateLabel(rate("29.97df")) === "29.97 fps Drop");
const late = { ...p, offset: 2 };
eq("offset shows the picture later", frameAt(late, 2 + 2 * 1001 / 24000), 0);

// Song positions are whole samples: a frame start at 29.97 (1601.6 samples at
// 48 kHz) or 23.976 at 44.1 kHz lands up to half a sample early, and must
// still read as that frame, not the one before.
for (const [id, sr] of [["29.97", 48000], ["59.94", 48000], ["23.976", 44100], ["25", 48000]]) {
  const q = { rate: rate(id), tc: 0, at: 0, offset: 0 };
  let early = 0;
  for (let f = 0; f < 2000; f++) if (frameAt(q, Math.round(timeOfFrame(q, f) * sr) / sr) !== f) early++;
  eq(`${id} at ${sr} Hz: a frame at a whole sample reads as that frame`, early, 0);
}
// Labels drop frame skips don't exist: refused, not read as the frame before.
ok("a dropped label is refused", tcToFrames("00:01:00;00", df) === null && tcToFrames("00:01:00;01", df) === null);
eq("the label after it is fine", tcToFrames("00:01:00;02", df), 1800);
eq("minute 10 keeps its 00", tcToFrames("00:10:00;00", df), 17982);
ok("59.94 drop refuses 00 to 03", tcToFrames("00:01:00;03", rate("59.94df")) === null && tcToFrames("00:01:00;04", rate("59.94df")) === 3600);

// The Spot sync point: frames with hundredths, or milliseconds.
const r24 = rate("23.976");
eq("a sync point with subframes", lengthToFrames("00:00:00:12.40", r24), 12.4);
eq("a sync point in milliseconds", Math.round(lengthToFrames("500 ms", r24) * 1000) / 1000, Math.round(0.5 * r24.fps * 1000) / 1000);
eq("a sync point in whole frames", lengthToFrames("00:00:00:12", r24), 12);
ok("a bad sync point", lengthToFrames("12 frames", r24) === null);
eq("a length with subframes", framesToLength(12.4, r24), "00:00:00:12.40");
eq("a length on a frame", framesToLength(36, r24), "00:00:01:12");
eq("subframes that round up to a frame", framesToLength(11.999, r24), "00:00:00:12");

if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("all passed");
