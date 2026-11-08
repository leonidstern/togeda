// DAWproject import end to end: Anna picks a .dawproject in arrange.html.
// Checks the report sheet, the tracks, clips, fades, plug-in, return track,
// send, automation and markers in the model, that the stretched clip comes
// in warped with warp markers and its render has its hits in the right places, that
// Ben (second browser) receives the whole import through the relay, and that
// one Cmd+Z removes it. Then exports the song as a .dawproject and imports
// that file back.
// Usage: RELAY_BIN=services/target/debug/relay DATABASE_URL=... \
//        node web/scripts/dawproject-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)
import { vstpreset, wav, zip } from "./dawproject-fixtures.mjs";

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN || !process.env.DATABASE_URL) {
  throw new Error("usage: RELAY_BIN=... DATABASE_URL=... dawproject-e2e.mjs <app url> [shots dir]");
}
const PORT = process.env.RELAY_PORT ?? "8094";
const RELAY_URL = `ws://localhost:${PORT}/v1`;
const project = randomUUID();
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: ["ignore", "ignore", "inherit"] });
process.on("exit", () => relay.kill());
await sleep(1500);

// ---------- The song: 120 BPM, a plain and a stretched clip, MIDI, a return ----------

// Clicks every half second in a 3 s file at 44.1 kHz.
const click = (t) => (t % 0.5 < 0.002 ? 0.9 : 0.05 * Math.sin(2 * Math.PI * 220 * t));
const song = zip({
  "project.xml": `<?xml version="1.0" encoding="UTF-8"?>
<Project version="1.0">
  <Application name="Bitwig Studio" version="5.3"/>
  <Transport><Tempo unit="bpm" value="120" id="tempo"/><TimeSignature numerator="3" denominator="4"/></Transport>
  <Structure>
    <Track contentType="audio" id="drums" name="Drums" color="#30d158">
      <Channel role="regular" destination="mc" id="dc">
        <Devices><Vst3Plugin deviceID="ABCDEF0123456789ABCDEF0123456789" deviceName="Delay" deviceVendor="Steinberg" deviceRole="audioFX" id="dly">
          <Enabled value="true"/><State path="plugins/delay.vstpreset"/></Vst3Plugin></Devices>
        <Volume unit="linear" value="0.5" id="dv"/><Pan unit="normalized" value="0.75" id="dp"/><Mute value="false"/>
        <Sends><Send destination="rc" type="post"><Volume unit="linear" value="0.25"/></Send></Sends>
      </Channel>
    </Track>
    <Track contentType="notes" id="bass" name="Bass"><Channel role="regular" destination="mc" id="bc"/></Track>
    <Track contentType="audio" id="rev" name="Reverb"><Channel role="effect" destination="mc" id="rc"><Volume unit="linear" value="1"/></Channel></Track>
    <Track contentType="audio notes" id="master" name="Master"><Channel role="master" id="mc"><Volume unit="linear" value="1" id="mv"/></Channel></Track>
  </Structure>
  <Arrangement>
    <Lanes timeUnit="beats">
      <Lanes track="drums">
        <Clips>
          <Clip time="0" duration="4" contentTimeUnit="seconds" playStart="0" fadeTimeUnit="beats" fadeInTime="0.5" name="Plain">
            <Audio duration="3" channels="2" sampleRate="44100"><File path="audio/loop.wav"/></Audio></Clip>
          <Clip time="8" duration="4" contentTimeUnit="beats" playStart="0" name="Stretched">
            <Warps contentTimeUnit="seconds"><Audio duration="3" channels="2" sampleRate="44100"><File path="audio/loop.wav"/></Audio>
              <Warp time="0" contentTime="0"/><Warp time="4" contentTime="1.6"/></Warps></Clip>
        </Clips>
        <Points><Target parameter="dv"/><RealPoint time="0" value="1" interpolation="linear"/><RealPoint time="4" value="0.5"/></Points>
      </Lanes>
      <Lanes track="bass"><Clips><Clip time="0" duration="4"><Notes><Note time="0" duration="1" key="40" vel="0.8"/></Notes></Clip></Clips></Lanes>
    </Lanes>
    <Markers><Marker time="0" name="Intro"/><Marker time="8" name="Drop"/></Markers>
  </Arrangement>
</Project>`,
  "audio/loop.wav": wav(3, 44100, click),
  "plugins/delay.vstpreset": vstpreset("ABCDEF0123456789ABCDEF0123456789", new Uint8Array([1, 2, 3]), new Uint8Array([4])),
}, ["project.xml"]);
const songBytes = Buffer.from(await song.arrayBuffer());

// ---------- Browsers ----------

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
async function open(user) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { failed++; console.log(`[${user}] error`, e.message); });
  page.on("console", (m) => { if (m.type() === "error" && !/Failed to load resource|ERR_CONNECTION_REFUSED|upload|token/i.test(m.text())) console.log(`[${user}] console`, m.text()); });
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}&relay=${RELAY_URL}`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  return page;
}
const A = await open("anna");
const starter = await A.evaluate(() => __arrange.model.tracks().length); // a new project's empty tracks
const t0 = Date.now();
await A.setInputFiles("#file", { name: "Song.dawproject", mimeType: "application/octet-stream", buffer: songBytes });
await A.waitForSelector("#import-report", { timeout: 60000 });
console.log(`import took ${Date.now() - t0} ms`);
const report = await A.$eval("#import-report", (el) => el.innerText);
ok("report lists what came in", /1 audio track, 1 return track, 2 clips, 1 plug-in, 1 automation lane, 2 markers/.test(report), report);
ok("report names the skipped MIDI track", /Bass \(1 note\)/.test(report));
ok("report says the stretched clip comes in warped", /Drums: 1 stretched clip at 80% speed comes in warped/.test(report), report);
if (SHOTS) await A.screenshot({ path: `${SHOTS}/dawproject-report.png` });

const state = (p) => p.evaluate(async () => {
  const m = __arrange.model;
  const tracks = m.tracks();
  // Plug-in settings: from the bucket by hash when the api stores them, else inline.
  const saved = new Map();
  for (const f of tracks.flatMap((t) => t.fx)) saved.set(f.key, f.stateHash ? await __arrange.fxState(f.stateHash) : f.state);
  const nodes = m.tree.roots().map((n) => Object.fromEntries(n.data.keys().map((k) => [k, n.data.get(k)])));
  const pts = m.doc.getMap("autoPts");
  return {
    bpm: m.bpm(), sig: m.sig(),
    tracks: tracks.map((t) => ({ id: t.id, name: t.name, volumeDb: t.volumeDb, pan: t.pan, color: t.color, fx: t.fx.map((f) => [f.plugin, saved.get(f.key)]) })),
    clips: m.clips().map((c) => ({ track: c.span.t, s: c.span.s, o: c.span.o, n: c.span.n, name: c.name, blob: c.blob, fades: c.fades, warp: c.warp, wb: c.wb, wm: c.wm })),
    returns: nodes.filter((n) => n.kind === "return").map((n) => n.name),
    sends: nodes.flatMap((n) => Object.keys(n).filter((k) => k.startsWith("send:")).map((k) => n[k])),
    lanes: nodes.flatMap((n) => Object.keys(n).filter((k) => k.startsWith("auto:"))),
    points: pts.keys().map((k) => pts.get(k)).sort((a, b) => a[1] - b[1] || a[3] - b[3]),
    markers: m.markers().map((x) => [x.tick, x.name]),
  };
});
const a = await state(A);
ok("tempo and signature from the file", a.bpm === 120 && a.sig.join("/") === "3/4", `${a.bpm} ${a.sig}`);
ok("the empty starter tracks made way", starter > 0 && a.tracks.length === 1, `${starter} before`);
ok("one audio track, colour and mix", a.tracks.length === 1 && a.tracks[0].name === "Drums" && Math.abs(a.tracks[0].volumeDb + 6.0206) < 1e-3 && a.tracks[0].pan === 0.5 && a.tracks[0].color === 5,
  JSON.stringify(a.tracks));
ok("VST3 slot with DBV3 settings", a.tracks[0]?.fx[0]?.[0] === "VST3:ABCDEF0123456789ABCDEF0123456789" && atob(a.tracks[0].fx[0][1]).startsWith("DBV3"));
const plain = a.clips.find((c) => c.name === "Plain"), stretched = a.clips.find((c) => c.name === "Stretched");
ok("plain clip: 2 s from the start, half-beat fade-in", plain && plain.s === 0 && plain.o === 0 && plain.n === 96000 && plain.fades?.[0] === 12000, JSON.stringify(plain));
ok("stretched clip: beat 8, warped from 1.6 s of the same file at 150 BPM, two markers", stretched && stretched.s === 8 * 960 && stretched.o === 0 && stretched.n === 76800
  && stretched.blob === plain?.blob && stretched.warp?.on && stretched.wb === 150 && JSON.stringify(stretched.wm) === JSON.stringify([{ f: 0, b: 0 }, { f: 76800, b: 4 }]), JSON.stringify(stretched));
ok("return track and send saved", a.returns.join() === "Reverb" && a.sends.length === 1 && Math.abs(a.sends[0][0] + 12.04) < 0.01 && a.sends[0][1] === false, JSON.stringify(a.sends));
ok("volume lane with a ramp", a.lanes.includes("auto:vol") && a.points.length === 2 && a.points[0][1] === 0 && a.points[0][2] === 0 && a.points[1][1] === 3840 && Math.abs(a.points[1][2] + 6.0206) < 1e-3,
  JSON.stringify(a.points));
ok("markers", JSON.stringify(a.markers) === JSON.stringify([[0, "Intro"], [7680, "Drop"]]), JSON.stringify(a.markers));

// The warped clip plays a render at the project tempo: the 0.5 s clicks of the source land every 0.625 s.
const hits = await A.evaluate(async () => {
  const m = __arrange.model, e = __arrange.engine, media = __arrange.media, c = m.clips().find((x) => x.name === "Stretched");
  await media.ensure(c.blob);
  for (let i = 0; i < 100; i++) {
    const p = e.warps.play(media, c, m.bpm());
    const r = p && media.get(p.key);
    if (r && p.key !== c.blob) {
      const ch = r.channels[0], out = [];
      for (let k = 1; k < r.frames; k++) if (Math.abs(ch[k]) > 0.5 && (!out.length || k - out[out.length - 1] > 4800)) out.push(k);
      return { frames: r.frames, hits: out.map((k) => +(k / 48000).toFixed(3)) };
    }
    await new Promise((d) => setTimeout(d, 200));
  }
  return null;
});
ok("the render is the whole 3 s file at 80% speed", hits && Math.abs(hits.frames - 180000) <= 2, JSON.stringify(hits?.frames));
ok("its hits are 25% further apart", hits && hits.hits.length === 6 && hits.hits.every((t, i) => Math.abs(t - i * 0.625) < 0.015), JSON.stringify(hits?.hits));

// Export it again as a .dawproject (read back at the end).
await A.keyboard.press("Escape");
await A.waitForSelector("#import-report", { state: "detached" });
await A.click("#export");
await A.click('#export-dialog [data-group="kind"] [data-v="project"]');
const download = A.waitForEvent("download", { timeout: 60000 });
await A.click('#export-dialog [data-act="go"]');
await A.waitForSelector("#export-dialog .ok", { timeout: 60000 });
const exported = await readFile(await (await download).path());
const summary = await A.evaluate(() => window.__lastExport);
ok("export: a .dawproject with the clips' audio file and the plug-in", (await download).suggestedFilename().endsWith(".dawproject") && summary.files === 1 && summary.plugins === 1 && summary.lanes === 1,
  JSON.stringify(summary));
if (SHOTS) await A.locator("#export-dialog").screenshot({ path: `${SHOTS}/dawproject-export.png` });
await A.click('#export-dialog [data-act="close"]');

// Ben sees all of it; one undo takes it away for both.
const B = await open("ben");
const b = await state(B);
ok("Ben receives the import", JSON.stringify(b.clips.map((c) => [c.s, c.n])) === JSON.stringify(a.clips.map((c) => [c.s, c.n])) && b.points.length === 2 && b.returns.length === 1);
await A.keyboard.press("Escape");
await A.waitForSelector("#import-report", { state: "detached" });
if (SHOTS) { await sleep(500); await A.screenshot({ path: `${SHOTS}/dawproject-arrange.png` }); }
await A.click("#canvas", { position: { x: 600, y: 200 } });
await A.keyboard.press(process.platform === "darwin" ? "Meta+z" : "Control+z");
const undone = await A.waitForFunction((n) => __arrange.model.tracks().length === n && __arrange.model.clips().length === 0 && __arrange.model.markers().length === 0 && __arrange.model.bpm() === 120,
  starter, { timeout: 5000 }).then(() => true, () => false);
ok("one Cmd+Z removes the whole import and brings the starter tracks back", undone, JSON.stringify(await A.evaluate(() => [__arrange.model.tracks().length, __arrange.model.clips().length])));
const gone = await B.waitForFunction(() => __arrange.model.clips().length === 0, null, { timeout: 5000 }).then(() => true, () => false);
ok("and Ben sees it go", gone);

// The exported file imports back to the same song.
await A.setInputFiles("#file", { name: "Again.dawproject", mimeType: "application/octet-stream", buffer: exported });
await A.waitForSelector("#import-report", { timeout: 60000 });
const again = await state(A);
const same = (x, y) => Math.abs(x - y) < 1e-6;
ok("round trip: track, mix and plug-in settings", again.tracks.length === 1 && again.tracks[0].name === "Drums" && same(again.tracks[0].volumeDb, a.tracks[0].volumeDb)
  && same(again.tracks[0].pan, a.tracks[0].pan) && again.tracks[0].color === a.tracks[0].color && JSON.stringify(again.tracks[0].fx) === JSON.stringify(a.tracks[0].fx), JSON.stringify(again.tracks));
ok("round trip: clips in place with their fades and warp markers", JSON.stringify(again.clips.map((c) => [c.s, c.o, c.n, c.fades?.[0] ?? 0, c.wb, c.wm])) === JSON.stringify(a.clips.map((c) => [c.s, c.o, c.n, c.fades?.[0] ?? 0, c.wb, c.wm])),
  JSON.stringify(again.clips));
ok("round trip: return, send, markers, tempo", again.returns.join() === "Reverb" && again.sends.length === 1 && same(again.sends[0][0], a.sends[0][0])
  && JSON.stringify(again.markers) === JSON.stringify(a.markers) && again.bpm === 120 && again.sig.join("/") === "3/4");
ok("round trip: the volume ramp keeps its ends", again.lanes.includes("auto:vol") && same(again.points[0][2], 0) && same(again.points.at(-1)[2], a.points.at(-1)[2]) && again.points.at(-1)[1] === 3840,
  JSON.stringify(again.points));

await browser.close();
console.log(failed ? `${failed} failed` : "dawproject e2e passed");
process.exit(failed ? 1 : 0);
