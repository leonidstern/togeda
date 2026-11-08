// Mix groups and VCAs (Pro Tools): tracks in a mix group that's on move
// their volume (relative), mute, solo and selection together; pan stays on
// its own. A VCA has only a fader: its volume, automation, mute and solo
// move the tracks that follow it, in playback and exports.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/mixgroups-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... mixgroups-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8104";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await sleep(1000);

const browser = await chromium.launch();
const project = randomUUID();
const open = async (user) => {
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 })).newPage();
  page.on("pageerror", (e) => { failed++; console.log("error", user, e.message); });
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}&relay=ws://localhost:${PORT}/v1`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  return page;
};
const page = await open("anna");
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 5, null, { timeout: 30000 });
const mod = process.platform === "darwin" ? "Meta" : "Control";
const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));
const clickHead = async (id, modifiers = []) => {
  const box = await page.locator(`#headers .th[data-track="${id}"]`).boundingBox();
  for (const m of modifiers) await page.keyboard.down(m);
  await page.mouse.click(box.x + box.width - 12, box.y + 6);
  for (const m of modifiers) await page.keyboard.up(m);
};
const sel = () => page.evaluate(() => __arrange.st.trackSel.length > 1 ? __arrange.st.trackSel : [__arrange.st.selectedTrack]);
const tracks = () => page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, { mute: t.mute, vol: t.volumeDb, pan: t.pan }])));
const same = (a, b) => JSON.stringify([...a].sort()) === JSON.stringify([...b].sort());

// 1. A mix group from two selected tracks.
await clickHead(ids.Drums);
await clickHead(ids.Bass, [mod]);
await page.evaluate(() => __arrange.command("new-mix-group"));
await sleep(200);
const mix = await page.evaluate(() => __arrange.model.mixGroups()[0]);
ok("New Mix Group makes a group with both tracks", mix?.name === "Mix 1" && same(await page.evaluate((g) => __arrange.model.mixMembers(g), mix.id), [ids.Drums, ids.Bass]));
ok("the headers say so", (await page.locator(`[data-mix-tag="${ids.Drums}"]`).textContent()) === "Mix group: Mix 1");

// 2. Selection: a click on one selects the group.
await clickHead(ids.Keys);
await clickHead(ids.Drums);
ok("a click on a track in the group selects the group", same(await sel(), [ids.Drums, ids.Bass]), JSON.stringify(await sel()));
await clickHead(ids.Keys);

// 3. Volume moves the group's tracks by as much; mute and solo go with it; pan doesn't.
await page.evaluate((id) => __arrange.model.setTrack(id, { volumeDb: -2 }), ids.Bass);
await page.evaluate((id) => { __arrange.act.volume(id, -3, false); __arrange.act.volume(id, -6, true); }, ids.Drums);
let t = await tracks();
ok("volume on one track moves the group by as much", t.Drums.vol === -6 && t.Bass.vol === -8 && t.Keys.vol === 0, JSON.stringify([t.Drums.vol, t.Bass.vol, t.Keys.vol]));
await page.locator(`[data-mute="${ids.Bass}"]`).first().click();
await sleep(200);
t = await tracks();
ok("mute goes to the group", t.Drums.mute && t.Bass.mute && !t.Keys.mute);
await page.keyboard.press(`${mod}+z`);
await sleep(200);
t = await tracks();
ok("one undo unmutes both", !t.Drums.mute && !t.Bass.mute);
await page.locator(`[data-solo="${ids.Drums}"]`).first().click();
const solo = await page.evaluate(() => [...__arrange.st.solo]);
ok("solo goes to the group", same(solo, [ids.Drums, ids.Bass]), JSON.stringify(solo));
await page.locator(`[data-solo="${ids.Drums}"]`).first().click();
await page.evaluate((id) => __arrange.act.pan(id, 0.5, true), ids.Drums);
t = await tracks();
ok("pan stays on its own track", t.Drums.pan === 0.5 && t.Bass.pan === 0, JSON.stringify([t.Drums.pan, t.Bass.pan]));

// 4. A group that's off doesn't link.
await page.evaluate((g) => __arrange.model.setMixGroup(g, { on: false }), mix.id);
await page.evaluate((id) => __arrange.act.volume(id, -10, true), ids.Drums);
t = await tracks();
ok("with the group off, volume moves one track", t.Drums.vol === -10 && t.Bass.vol === -8);
ok("and the header says it's off", (await page.locator(`[data-mix-tag="${ids.Drums}"]`).textContent()) === "Mix group: Mix 1 (off)");
await page.evaluate((g) => __arrange.model.setMixGroup(g, { on: true }), mix.id);
await page.evaluate(({ a, b }) => { __arrange.model.setTrack(a, { volumeDb: 0, pan: 0 }); __arrange.model.setTrack(b, { volumeDb: 0 }); }, { a: ids.Drums, b: ids.Bass });

// 5. A VCA for Keys and Vocals.
await clickHead(ids.Keys);
await clickHead(ids.Vocals, [mod]);
await page.evaluate(() => __arrange.command("new-vca"));
await sleep(300);
const vca = await page.evaluate(() => __arrange.model.tracks().find((t) => t.vca)?.id);
ok("New VCA makes a VCA track", !!vca);
const order = await page.evaluate(() => __arrange.model.tracks().map((t) => t.name));
ok("after the last of its tracks", order.indexOf("VCA 1") === order.indexOf("Vocals") + 1, JSON.stringify(order));
ok("Keys and Vocals follow it", same(await page.evaluate((v) => __arrange.model.vcaMembers(v), vca), [ids.Keys, ids.Vocals]));
ok("its header shows a fader and no pan or plug-ins", (await page.locator(`#headers .th[data-track="${vca}"] [data-group-count]`).textContent()) === "VCA · 2 tracks"
  && await page.locator(`#headers .th[data-track="${vca}"] [id^="hpan-"]`).count() === 0
  && !(await page.locator(`#headers .th[data-track="${vca}"]`).textContent()).includes("Add Plug-in"));
ok("Keys says it follows it", (await page.locator(`[data-vca-tag="${ids.Keys}"]`).textContent()) === "VCA: VCA 1");
ok("a VCA can't be an Out", !(await page.evaluate(({ a, v }) => __arrange.model.canRoute(a, v), { a: ids.Drums, v: vca })));
if (SHOTS) {
  await page.screenshot({ path: join(SHOTS, "mix-groups.png"), clip: { x: 280, y: 100, width: 620, height: 380 } });
  await page.keyboard.press(`${mod}+Equal`);
  await page.waitForSelector("#session:not([hidden])");
  await sleep(300);
  await page.screenshot({ path: join(SHOTS, "vca-strip.png"), clip: { x: 280, y: 40, width: 700, height: 680 } });
  await page.keyboard.press(`${mod}+Equal`);
}

// 6. What it does to the sound: As Heard stems of Keys (RMS in dB).
const keys = (kind = "stems") => page.evaluate(async ({ id, kind }) => {
  const { files } = await __arrange.exportRender({ kind, mode: "heard", format: "float32", range: "song", plugins: "printed",
    tracks: [id], notes: "", gainDb: new Map() });
  const f = files.find((x) => x.key === (kind === "mix" ? "mix" : id));
  const b = await f.data.arrayBuffer(), v = new DataView(b);
  let o = 12;
  while (String.fromCharCode(v.getUint8(o), v.getUint8(o + 1), v.getUint8(o + 2), v.getUint8(o + 3)) !== "data") o += 8 + v.getUint32(o + 4, true);
  const x = new Float32Array(b.slice(o + 8, o + 8 + v.getUint32(o + 4, true)));
  let s = 0;
  for (let i = 0; i < x.length; i++) s += x[i] * x[i];
  return 20 * Math.log10(Math.sqrt(s / x.length) || 1e-9);
}, { id: ids.Keys, kind });
const at0 = await keys();
await page.evaluate((v) => __arrange.model.setTrack(v, { volumeDb: -12 }), vca);
const at12 = await keys();
ok("the VCA's fader turns its tracks down by as much", Math.abs(at0 - at12 - 12) < 0.05, `${at0.toFixed(2)} -> ${at12.toFixed(2)}`);
ok("their own faders stay", (await tracks()).Keys.vol === 0);
// A stem plays even when its track is muted, so mute is checked in the mix, with the other tracks muted.
const others = [ids.Drums, ids.Bass, ids.Guitar];
await page.evaluate(({ v, others }) => { const m = __arrange.model; m.setTrack(v, { volumeDb: 0 }); for (const x of others) m.setTrack(x, { mute: true }); }, { v: vca, others });
const heard = await keys("mix");
await page.evaluate((v) => __arrange.model.setTrack(v, { mute: true }), vca);
const muted = await keys("mix");
ok("muting the VCA mutes its tracks", heard > -60 && muted < -150, `${heard.toFixed(1)} -> ${muted.toFixed(1)}`);
await page.evaluate(({ v, others }) => { const m = __arrange.model; m.setTrack(v, { mute: false }); for (const x of others) m.setTrack(x, { mute: false }); }, { v: vca, others });
await page.evaluate((v) => __arrange.model.editAuto(v, "vol", { put: [{ tick: 0, v: -60 }] }), vca);
ok("its volume automation moves them too", (await keys()) < -150);
await page.evaluate((v) => { const m = __arrange.model; m.editAuto(v, "vol", { remove: m.autoLane(v, "vol").pts.map((p) => p.id) }); }, vca);
await page.locator(`[data-solo="${vca}"]`).first().click();
const vsolo = await page.evaluate(() => [...__arrange.st.solo]);
ok("solo on the VCA solos its tracks (in the engine)", vsolo.includes(vca));
await page.locator(`[data-solo="${vca}"]`).first().click();

// 7. A second person sees the same groups; deleting the mix group keeps the tracks.
const ben = await open("ben");
await ben.waitForFunction(() => __arrange.model.mixGroups().length === 1 && __arrange.model.tracks().some((t) => t.vca), null, { timeout: 10000 }).catch(() => {});
ok("a second person sees the mix group and the VCA", await ben.evaluate(({ a, b }) => __arrange.model.track(a)?.mix && __arrange.model.track(b)?.vcaOf, { a: ids.Drums, b: ids.Keys }));
await page.evaluate((g) => __arrange.model.deleteMixGroup(g), mix.id);
t = await tracks();
ok("Delete Mix Group keeps its tracks, in no group", !!t.Drums && !(await page.evaluate((id) => __arrange.model.track(id).mix, ids.Drums)));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
