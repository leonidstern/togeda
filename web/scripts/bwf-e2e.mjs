// BWF time stamps end to end (gap plan step 1): Anna sets the song's Start
// Timecode to 01:00:00:00 in Project Settings, drops WAVs stamped by a field
// recorder (they land at their recorded time; one without a stamp lands at
// the song's start), moves one and puts it back with Spot to Original Time
// Stamp, drops a file stamped hours later (it keeps the drop position and
// the toast says how to place it), and exports two bars of the mix: the WAV
// carries a bext time stamp at its first sample. Ben (second browser) sees
// the start timecode. The Project Settings screenshot is the guide's
// project-settings.png.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/bwf-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)
import { transformWithEsbuild } from "vite";

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... bwf-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8106";
const RELAY_URL = `ws://localhost:${PORT}/v1`;
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await sleep(1000);

// The recorder's files, stamped with our own writer (bwf-test.mjs checks it against the spec).
const src = readFileSync(new URL("../src/arrange/bwf.ts", import.meta.url), "utf8");
const tmp = new URL("./.bwf-e2e.mjs", import.meta.url);
writeFileSync(tmp, (await transformWithEsbuild(src, "bwf.ts", { loader: "ts", format: "esm" })).code);
const { bextChunk, withChunk } = await import(tmp.href);
rmSync(tmp);
/** A 48 kHz 16-bit mono WAV of a decaying tone, `sec` long, stamped at `at` seconds since midnight (null: no stamp). */
const wav = (name, sec, at) => {
  const n = Math.round(sec * 48000), b = Buffer.alloc(44 + n * 2);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 2, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(48000, 24); b.writeUInt32LE(96000, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(Math.sin(i / 20) * Math.exp(-i / 24000) * 16000), 44 + i * 2);
  const buffer = at === null ? b : Buffer.concat([withChunk(new Uint8Array(b.subarray(0, 44)), bextChunk({ at, rate: 48000, description: name, channels: 1, bits: 16 })), b.subarray(44)]);
  return { name, mimeType: "audio/wav", buffer: Buffer.from(buffer) };
};
const bextRef = (b) => {
  const at = b.indexOf("bext");
  return at < 0 ? null : { ref: b.readUInt32LE(at + 8 + 338) + b.readUInt32LE(at + 8 + 342) * 2 ** 32, by: b.subarray(at + 8 + 256, at + 8 + 288).toString().replace(/\0+$/, ""),
    beforeData: at < b.indexOf("data") };
};

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const project = randomUUID();
async function open(user) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2, acceptDownloads: true });
  await ctx.addInitScript(() => { delete window.showOpenFilePicker; delete window.showSaveFilePicker; });
  await ctx.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { failed++; console.log(`[${user}] error`, e.message); });
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}&relay=${RELAY_URL}`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  return page;
}
const A = await open("anna");
const toast = () => A.textContent("#toast").catch(() => "");

// ---------- Project Settings: 01:00:00:00 ----------
await A.evaluate(() => __arrange.command("project-settings"));
await A.waitForSelector("#start-tc");
await A.fill("#start-tc", "01:00:00:00");
if (SHOTS) { await sleep(300); await A.locator("#project-settings").screenshot({ path: `${SHOTS}/project-settings.png` }); }
await A.click("#settings-ok");
await A.waitForSelector("#project-settings", { state: "detached" });
ok("the song starts at 01:00:00:00 (3600 s from midnight)", (await A.evaluate(() => __arrange.model.startSeconds())) === 3600);

// ---------- Drop stamped files: they land at their recorded time ----------
// 120 BPM: a second is 1920 ticks. Add Files puts files without a stamp at the song's start.
await A.setInputFiles("#file", [wav("Boom 1.wav", 1, 3602), wav("Boom 2.wav", 1, 3605.5), wav("Room.wav", 1, null)]);
await A.waitForFunction(() => __arrange.model.clips().length === 3, null, { timeout: 30000 });
const at = () => A.evaluate(() => Object.fromEntries(__arrange.model.clips().map((c) => [c.name, c.span.s])));
let pos = await at();
ok("stamped files land at their time from the song's start", pos["Boom 1"] === 2 * 1920 && pos["Boom 2"] === 5.5 * 1920, JSON.stringify(pos));
ok("a file without a stamp lands where Add Files puts it", pos["Room"] === 0, JSON.stringify(pos));
ok("the toast says where they went", /Placed 2 files at their time stamps, from 01:00:02:00/.test(await toast()), await toast());
const stamps = await A.evaluate(() => Object.fromEntries(__arrange.model.files().map((f) => [f.name, f.stamp ?? null])));
ok("the files keep their stamps", stamps["Boom 1"] === 3602 && stamps["Room"] === null, JSON.stringify(stamps));

// ---------- Spot to Original Time Stamp ----------
await A.evaluate(() => {
  const a = __arrange.model.clips().find((c) => c.name === "Boom 1");
  __arrange.model.setSpan(a.id, { ...a.span, s: 1920 * 10 });
  __arrange.st.selection = [a.id];
});
await A.evaluate(() => __arrange.command("spot-stamp"));
pos = await at();
ok("Spot to Original Time Stamp puts a moved clip back", pos["Boom 1"] === 2 * 1920, JSON.stringify(pos));

// ---------- A file stamped hours later keeps the drop position ----------
await A.setInputFiles("#file", [wav("Far.wav", 1, 5 * 3600)]);
await A.waitForFunction(() => __arrange.model.clips().length === 4, null, { timeout: 30000 });
pos = await at();
ok("a stamp an hour or more after the start lands where it was added", pos["Far"] === 0, JSON.stringify(pos));
ok("and the toast says how to place it", /05:00:00:00.*Project Settings to 05:00:00:00, then choose Spot to Original Time Stamp/.test(await toast()), await toast());

// ---------- Ben sees the start timecode ----------
const B = await open("ben");
ok("Ben's song starts at 01:00:00:00 too", (await B.evaluate(() => __arrange.model.startSeconds())) === 3600);

// ---------- Export: the mix from bar 2 carries 01:00:02:00 ----------
await A.click("#export");
await A.click('#export-dialog [data-group="kind"] [data-v="mix"]');
await A.click('#export-dialog [data-group="range"] [data-v="bars"]');
await A.fill('#export-dialog [data-bar="start"]', "2");
await A.press('#export-dialog [data-bar="start"]', "Enter");
await A.fill('#export-dialog [data-bar="end"]', "4");
await A.press('#export-dialog [data-bar="end"]', "Enter");
const dl = A.waitForEvent("download", { timeout: 60000 });
await A.click('#export-dialog [data-act="go"]');
const done = await A.waitForSelector('#export-dialog [data-act="float"], #export-dialog .ok', { timeout: 60000 });
if (await done.getAttribute("data-act")) await done.click();
const mix = await readFile(await (await dl).path());
const bx = bextRef(mix);
ok("the mix has a bext chunk before its data, by Togeda", !!bx && bx.beforeData && bx.by === "Togeda", JSON.stringify(bx));
ok("its time stamp is bar 2: 01:00:02:00", bx?.ref === 3602 * 48000, String(bx?.ref));
await A.click('#export-dialog [data-act="close"]');

// ---------- Undo takes the start timecode back off ----------
await A.evaluate(() => { for (let i = 0; i < 20 && __arrange.model.startSeconds() !== 0; i++) __arrange.sync.undo.undo(); });
ok("undo can take the start timecode back", (await A.evaluate(() => __arrange.model.startSeconds())) === 0);

await browser.close();
console.log(failed ? `${failed} failed` : "bwf e2e passed");
process.exit(failed ? 1 : 0);
