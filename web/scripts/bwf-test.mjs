// Broadcast WAV time stamps (src/arrange/bwf.ts): the bext chunk Togeda
// writes, where it goes in a WAV, and reading the time stamp back.
// Usage: node web/scripts/bwf-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/bwf.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "bwf.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.bwf-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { bextChunk, withChunk, stampFromFile } = await import(tmp.href);
rmSync(tmp);

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};

/** A 24-bit stereo WAV header for n frames, as clipWav writes it, optionally with a chunk before fmt. */
const header = (rate, n, extra = null) => {
  const pre = extra ? extra.length : 0, b = new Uint8Array(44 + pre), v = new DataView(b.buffer);
  const tag = (o, s) => { for (let i = 0; i < 4; i++) b[o + i] = s.charCodeAt(i); };
  tag(0, "RIFF"); v.setUint32(4, 36 + pre + n * 6, true); tag(8, "WAVE");
  if (extra) b.set(extra, 12);
  const f = 12 + pre;
  tag(f, "fmt "); v.setUint32(f + 4, 16, true); v.setUint16(f + 8, 1, true); v.setUint16(f + 10, 2, true);
  v.setUint32(f + 12, rate, true); v.setUint32(f + 16, rate * 6, true); v.setUint16(f + 20, 6, true); v.setUint16(f + 22, 24, true);
  tag(f + 24, "data"); v.setUint32(f + 28, n * 6, true);
  return b;
};
const text = (b, at, n) => new TextDecoder().decode(b.subarray(at, at + n)).replace(/\0+$/, "");

const now = new Date(2026, 9, 28, 21, 5, 9);
const chunk = bextChunk({ at: 3603.6, rate: 48000, description: "Drums Committed", channels: 2, bits: 24, now });
const cv = new DataView(chunk.buffer);
ok("the chunk is bext, even-sized", text(chunk, 0, 4) === "bext" && cv.getUint32(4, true) === chunk.length - 8 && chunk.length % 2 === 0);
ok("description and originator", text(chunk, 8, 256) === "Drums Committed" && text(chunk, 8 + 256, 32) === "Togeda");
ok("origination date and time", text(chunk, 8 + 320, 10) === "2026-10-28" && text(chunk, 8 + 330, 8) === "21:05:09", `${text(chunk, 8 + 320, 10)} ${text(chunk, 8 + 330, 8)}`);
const ref = cv.getUint32(8 + 338, true) + cv.getUint32(8 + 342, true) * 2 ** 32;
ok("time reference in samples since midnight", ref === Math.round(3603.6 * 48000), String(ref));
ok("version 1", cv.getUint16(8 + 346, true) === 1);
ok("coding history", text(chunk, 8 + 602, chunk.length - 610).startsWith("A=PCM,F=48000,W=24,M=stereo,T=Togeda"), text(chunk, 8 + 602, 60));
const late = new DataView(bextChunk({ at: 86399.5, rate: 192000, description: "", channels: 1, bits: 32, float: true, now }).buffer);
ok("a time reference past 2^32 samples uses the high word", late.getUint32(8 + 342, true) === 3 && late.getUint32(8 + 338, true) + 3 * 2 ** 32 === 86399.5 * 192000);
const long = new DataView(bextChunk({ at: 0, rate: 48000, description: "a" + "é".repeat(200), channels: 2, bits: 24, now }).buffer);
ok("a long name is cut at a whole character", long.getUint8(8 + 255) === 0 && long.getUint8(8 + 254) === 0xa9);

const head = header(48000, 100);
const wav = withChunk(head, chunk);
const wv = new DataView(wav.buffer);
ok("the chunk goes in before data", text(wav, 36, 4) === "bext" && text(wav, 36 + chunk.length, 4) === "data");
ok("the RIFF size grows by the chunk", wv.getUint32(4, true) === 36 + 600 + chunk.length);
const file = new Blob([wav, new Uint8Array(600)]);
const read = await stampFromFile(file);
ok("the time stamp reads back", Math.abs(read - 3603.6) < 1 / 48000, String(read));

// Another app's WAV: an odd-sized chunk (padded) before fmt, bext after, 44.1 kHz.
const odd = new Uint8Array(8 + 3 + 1); odd.set([0x4a, 0x55, 0x4e, 0x4b], 0); new DataView(odd.buffer).setUint32(4, 3, true);
const other = withChunk(header(44100, 10, odd), bextChunk({ at: 7200, rate: 44100, description: "Take 3", channels: 2, bits: 24, now }));
ok("a padded chunk before fmt, at 44.1 kHz", (await stampFromFile(new Blob([other, new Uint8Array(60)]))) === 7200);
ok("a WAV without bext has no time stamp", (await stampFromFile(new Blob([head, new Uint8Array(600)]))) === null);
ok("not a WAV: no time stamp", (await stampFromFile(new Blob([new TextEncoder().encode("ID3 not a wave file at all")]))) === null);
ok("not RIFF: header left as it was", withChunk(new Uint8Array(20), chunk).length === 20);

console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
