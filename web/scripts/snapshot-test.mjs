// The engine snapshot bytes (src/arrange/snapshot.ts, ENG-123): the writer
// still makes exactly native/tests/engine/snapshot_v1.bin, which the native
// snapshot_test reads back field by field, so page and engine agree on the
// layout (native/include/daw/snapshot_io.h).
// Usage: node web/scripts/snapshot-test.mjs [--write]

import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/snapshot.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "snapshot.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.snapshot-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { SnapshotWriter } = await import(tmp.href);
rmSync(tmp);

let fails = 0;
const check = (ok, what) => { console.log(`${ok ? "ok  " : "FAIL"} ${what}`); if (!ok) fails++; };

// The song snapshot_test.cpp expects.
const song = (w) => {
  w.begin(3, 2);
  w.track(0, 0.5, -0.25, false, true, -1);
  w.track(1, 1, 0, true, false, 3);
  w.track(2, 0.25, 0.5, false, false, -1);
  w.vca(0, 0.75);
  w.ret(2, 1);
  w.send(0, 1, 0.375, true);
  w.out(1, 0);
  const vol = [[0, 0.8], [48000, 0.5]];
  w.auto(0, 0, 2, (k) => vol[k]);
  w.auto(-1, 0, 1, () => [100, 0.625]);
  w.master(0.875);
  w.masterLink(-1);
  const env = [[1000, -6], [2000, 3]];
  const e = w.env(2, (k) => env[k]);
  w.clip(0, 48000, 96000, 4, 120, -1, 0.5, 480, 960, 2, -0.5, 7, e, 3, 5, 77);
  w.clip(1, 0, 2 ** 33, 0, 0, 1, 1, 0, 0, 0.25, 0, 1);
  // A note an instrument plays (track 1) and a controller change for it (a CC 1 on track 0).
  w.note(1, 24000, 4800, 0.0125, 0.5, 60, 100, true);
  w.ctrl(0, 12000, 0xb0, 1, 64);
  return e;
};

const w = new SnapshotWriter();
check(song(w) === 0, "the first gain line is number 0");
const bytes = w.bytes();
check(new TextDecoder().decode(bytes.subarray(0, 4)) === "ESN1", "starts with ESN1");
check(bytes[4] === 1 && bytes[5] === 0, "version 1");
// begin 8 + 3 tracks 18 + vca 8 + return 8 + send 13 + out 8 + lanes 9+24, 9+12 + master 4 + link 4 + env 4+24 + 2 clips 81 + note 35 + ctrl 15, each with a 5-byte head
const size = 8 + (5 + 8) + 3 * (5 + 18) + (5 + 8) * 3 + (5 + 13) + (5 + 33) + (5 + 21) + (5 + 4) * 2 + (5 + 28) + 2 * (5 + 81) + (5 + 35) + (5 + 15);
check(bytes.length === size, `size ${bytes.length} (${size} expected)`);

// Writing again in the same writer starts over and gives the same bytes.
song(w);
check(Buffer.compare(Buffer.from(w.bytes()), Buffer.from(bytes)) === 0, "a second snapshot in the same writer is the same");

// A big song grows the buffer and keeps what was written.
const big = new SnapshotWriter();
big.begin(1, 10000);
for (let i = 0; i < 10000; i++) big.clip(0, i * 100, 100, 0, 0, -1, 1, 0, 0, 0, 0, i);
const dv = new DataView(big.bytes().buffer);
check(big.bytes().length === 8 + 13 + 10000 * 86, "10,000 clips: every record there");
check(dv.getFloat64(8 + 13 + 9999 * 86 + 5 + 4, true) === 999900, "the last clip's start survives the buffer growing");

const fixture = new URL("../../native/tests/engine/snapshot_v1.bin", import.meta.url);
if (process.argv.includes("--write")) writeFileSync(fixture, bytes);
check(Buffer.compare(readFileSync(fixture), Buffer.from(bytes)) === 0, "same bytes as native/tests/engine/snapshot_v1.bin");

if (fails) { console.log(`${fails} failed`); process.exit(1); }
console.log("all passed");
