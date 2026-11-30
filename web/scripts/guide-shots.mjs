// Retakes the user guide's Arrangement, Inserts, Clip View, Takes, Export, Share (and the link's preview card),
// Comments, New Comment, Session View, Mixer, Undo History, Audio menu, Notes tab, version menu and Add Track pictures
// (docs/guide/images) on the local stack: Anna's "Night Drive" demo song with
// Ben in it, at 1440x860, 2x. Run after a change to what they show.
// Usage: node web/scripts/guide-shots.mjs http://localhost:4173/ [out dir] (API on :8081)

import { randomUUID } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const APP = process.argv[2] ?? "http://localhost:4173/";
const OUT = process.argv[3] ?? fileURLToPath(new URL("../../docs/guide/images/", import.meta.url));
const API = process.env.API_URL ?? "http://localhost:8081";
// The page's protocol (src/protocol.ts): an older X-Daw gets 426 from the api.
const PROTOCOL = (await readFile(new URL("../src/protocol.ts", import.meta.url), "utf8")).match(/PROTOCOL = (\d+)/)[1];
const api = (user, path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { "X-Dev-User": user, "X-Daw": PROTOCOL, "Content-Type": "application/json" }, body: body && JSON.stringify(body),
});
const project = randomUUID();
const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const open = async (user) => {
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 })).newPage();
  // The guide is written for the Mac: its key names (⌥D, not Alt+D) in the pictures too.
  await page.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
  page.on("pageerror", (e) => console.log(user, "error", e.message));
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  return page;
};

const A = await open("anna");
await A.evaluate(() => { try { localStorage.clear(); } catch { /* fine */ } });
await A.click("#demo");
await A.waitForFunction(() => __arrange.model.tracks().length >= 5);
await api("ben", "/v1/projects");
await api("carl", "/v1/projects");
await api("anna", `/v1/projects/${project}`, "PATCH", { name: "Night Drive" });
await api("anna", `/v1/projects/${project}/members`, "POST", { email: "ben@dev.local", role: "editor" });
await api("anna", `/v1/projects/${project}/members`, "POST", { email: "carl@dev.local", role: "commenter" });
await A.reload();
await A.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
// Plug-ins on the tracks and Main, so the headers show inserts (saved in the
// project; Togeda Bridge needn't run). Each track grows to show all of them.
await A.evaluate(() => {
  const m = __arrange.model, by = (n) => m.tracks().find((t) => t.name === n);
  const add = (t, list) => list.forEach(([name, vendor], i) => m.addFx(t.id, { key: `${t.id.replace(/\W/g, "")}x${i}`, plugin: `guide.${i}`, name, vendor, format: "VST3" }));
  add(by("Drums"), [["Pro-Q 4", "FabFilter"], ["Decapitator", "Soundtoys"]]);
  add(by("Bass"), [["Pro-Q 4", "FabFilter"], ["CLA-76", "Waves"]]);
  add(by("Keys"), [["ValhallaRoom", "Valhalla DSP"]]);
  add(by("Vocals"), [["Pro-Q 4", "FabFilter"], ["CLA-2A", "Waves"], ["EchoBoy", "Soundtoys"], ["ValhallaRoom", "Valhalla DSP"]]);
  add(m.masterTrack(), [["Ozone 11 Maximizer", "iZotope"]]);
  const bass = by("Bass");
  m.setFxBypass(bass.id, bass.fx[1].key, true);
});
const B = await open("ben");
await A.waitForFunction(() => document.querySelectorAll("#people .avatar").length >= 2, null, { timeout: 10000 });

// Ben points at the Vocals; Anna has the Bass clip selected.
const at = (page, id, dx = 0.4) => page.evaluate(([id, dx]) => {
  const { model, st } = __arrange;
  const c = model.clips().find((x) => x.id === id);
  const row = __arrange.rows().find((r) => r.trackId === c.span.t);
  const cv = document.querySelector("#canvas").getBoundingClientRect();
  const len = model.lengthTicks(c);
  return { x: cv.left + (c.span.s + len * dx - st.scrollTick) * st.pxPerTick, y: cv.top + __arrange.rulerH + row.y - st.scrollY + row.h / 2 };
}, [id, dx]);
const clip = (page, track) => page.evaluate((name) => {
  const t = __arrange.model.tracks().find((x) => x.name === name);
  return __arrange.model.clips().find((c) => c.span.t === t.id)?.id;
}, track);
const vocals = await at(B, await clip(B, "Vocals"), 0.25);
for (let i = 4; i >= 0; i--) { await B.mouse.move(vocals.x - i * 20, vocals.y); await B.waitForTimeout(80); }
const bass = await at(A, await clip(A, "Bass"), 0.3);
await A.mouse.click(bass.x, bass.y);
await A.mouse.move(bass.x, bass.y + 400);
await A.waitForTimeout(1500);
await A.screenshot({ path: `${OUT}arrangement.png` });
const heads = await A.locator("#headers").boundingBox();
await A.screenshot({ path: `${OUT}inserts.png`, clip: { x: heads.x, y: heads.y, width: heads.width, height: Math.min(heads.height, 330) } });
await A.screenshot({ path: `${OUT}clip-view.png`, clip: await A.locator("#bottom").boundingBox() });

// Takes: the Vocals lanes shown, two bars of one take already copied to the
// track at the Chorus, and a range selected on another take, ready to copy.
await A.keyboard.press("Alt+D"); // the Detail View away, so all the lanes show
const takes = await A.evaluate(() => {
  const { model: m, act, st } = __arrange, t = m.tracks().find((x) => x.name === "Vocals");
  act.fold(t.id);
  const chorus = m.sections().find((s) => s.name === "Chorus") ?? m.sections()[1], bar = m.ticksPerBar();
  m.copyToMain(t.id, chorus.start, chorus.start + 2 * bar, t.lanes[1].id);
  st.laneSel = { track: t.id, lane: t.lanes[2 % t.lanes.length].id, s: chorus.start + 2 * bar, e: chorus.start + 3 * bar };
  return t.id;
});
await A.waitForTimeout(600);
const block = await A.evaluate((id) => {
  const rs = __arrange.rows().filter((r) => r.trackId === id), cv = document.querySelector("#canvas").getBoundingClientRect();
  const top = cv.top + __arrange.rulerH + rs[0].y - __arrange.st.scrollY;
  return { y: top, h: rs.at(-1).y + rs.at(-1).h - rs[0].y };
}, takes);
const hx = (await A.locator("#headers").boundingBox()).x;
await A.screenshot({ path: `${OUT}takes.png`, clip: { x: hx, y: block.y - 1, width: 1440 - hx, height: block.h + 2 } });
await A.evaluate((id) => { __arrange.st.laneSel = null; __arrange.act.fold(id); }, takes);
await A.keyboard.press("Alt+D");

// Export and Share over the Drums clip.
const drums = await at(A, await clip(A, "Drums"), 0.3);
await A.mouse.click(drums.x, drums.y);
await A.mouse.move(drums.x, drums.y + 600);
await A.click("#export");
await A.waitForTimeout(600);
await A.screenshot({ path: `${OUT}export.png` });
await A.click('#export-dialog [data-act="close"]');
// The project link on, so Share shows it (/p/night-drive/<code>) and draws its preview card.
await api("anna", `/v1/projects/${project}/link`, "PUT", { mode: "comment" });
// A new role makes the relay rejoin everyone in the project: wait until it's saved again.
await A.waitForTimeout(1000);
await A.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await A.click("#share");
await A.waitForFunction(() => /carl@dev\.local/.test(document.querySelector("[role=dialog]")?.textContent ?? "")
  && /\/p\/night-drive\//.test(document.querySelector("[role=dialog] [data-link-url]")?.textContent ?? ""), null, { timeout: 10000 });
// The link as people get it from studio.togeda.app, not this test server.
await A.evaluate(() => { const b = document.querySelector("[role=dialog] [data-link-url]"); b.textContent = b.textContent.replace(location.origin, "https://studio.togeda.app"); });
await A.waitForTimeout(300);
await A.screenshot({ path: `${OUT}share.png` });
await A.keyboard.press("Escape");
// The card a chat app shows for the link (needs the api with the media edge).
{
  const code = (await (await api("anna", `/v1/projects/${project}`)).json()).link?.code;
  for (let i = 0; i < 40; i++) {
    const card = await fetch(`${API}/v1/links/${code}/card.png`);
    if (card.ok) { await writeFile(`${OUT}share-card.png`, Buffer.from(await card.arrayBuffer())); break; }
    await A.waitForTimeout(250);
  }
}
await A.waitForTimeout(300);

// Comments: Ben drags across the Bass for a range and names Anna, adds a
// whole-song comment; Anna sees both as new.
const bs = await at(B, await clip(B, "Bass"), 0.3), be = await at(B, await clip(B, "Bass"), 0.42);
await B.keyboard.press("c");
await B.mouse.move(bs.x, bs.y);
await B.mouse.down();
await B.mouse.move(be.x, bs.y, { steps: 8 });
await B.mouse.up();
await B.click("#draft-body");
await B.keyboard.type("The bass gets muddy under the vocal here. @an");
await B.keyboard.press("Enter");
await B.keyboard.type("can you try a cut around 250 Hz?");
await B.click("[data-post]");
await B.keyboard.press("c");
await B.click("[data-song-comment]");
await B.fill("#chat-body", "Great mix overall. The chorus finally lifts.");
await B.click("[data-chat-send]");
// Both came in (the Chat opens with them, and what's in it is read then).
await A.waitForFunction(() => document.querySelector("#comments-new")?.textContent === "2", null, { timeout: 10000 });
await A.click("#comments-toggle");
// People who joined a dev project after the page loaded need the people list again.
await A.evaluate(() => __arrange.collab().reloadInfo());
// The Chat with Ben's line and Anna's answer quoting it, and his pin on the Bass with its card open in place.
await A.click("#comments-tab-chat");
await A.evaluate(async () => { const c = __arrange.collab(); await c.reply(c.threads().find((t) => t.anchor.k === "song").id, "Thanks! The new bridge helps too."); });
await A.click("[data-lane-pin]");
await A.mouse.move(700, 820);
await A.waitForTimeout(800);
await A.screenshot({ path: `${OUT}comments.png` });
await A.click("#pin-card [data-close-pin]");
// New Comment… with the Bass clip selected: the box at the panel's foot, its pin on the clip.
await A.mouse.click(bass.x, bass.y);
await A.click("#comments-tab-pins");
await A.click("[data-new-comment]");
await A.waitForSelector("#new-comment");
await A.keyboard.type("Could we double this bass line an octave up?");
await A.waitForTimeout(400);
const nc = await A.locator("#panel").boundingBox();
await A.screenshot({ path: `${OUT}new-comment.png`, clip: { x: nc.x - 260, y: nc.y, width: nc.width + 260, height: nc.height } });
await A.keyboard.press("Escape");
await A.click("#comments-toggle");

// Session View (Tab) with one return: its clips and mixer (the top 580 px),
// then the mixer's strips on their own.
await A.evaluate(() => __arrange.model.addReturn());
await A.evaluate(async (v) => { const b = () => document.querySelector("button[data-view]"); if (b()?.dataset.view !== v) b()?.click(); while (b()?.dataset.view !== v) await new Promise((r) => setTimeout(r, 20)); }, "session");
await A.getByRole("button", { name: "Make Scenes from Sections" }).click();
await A.waitForTimeout(1500);
await A.screenshot({ path: `${OUT}session-view.png`, clip: { x: 0, y: 0, width: 1440, height: 580 } });
const box = await A.evaluate(() => {
  const r = document.querySelector("#session [data-strip]").parentElement.getBoundingClientRect();
  return { x: r.left, y: r.top, width: Math.min(r.width, innerWidth - r.left), height: r.height };
});
await A.screenshot({ path: `${OUT}mixer.png`, clip: box });

// Undo History (History panel, Undo tab) in a fresh tab: a few edits on the Bass clip and
// a tempo change, the last two undone, the pointer on a step.
await A.reload();
await A.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await A.evaluate(async () => { const b = () => document.querySelector("button[data-view]"); if (b()?.dataset.view === "session") b().click(); while (b()?.dataset.view === "session") await new Promise((r) => setTimeout(r, 20)); });
await A.waitForTimeout(800);
const bass2 = await at(A, await clip(A, "Bass"), 0.3);
await A.mouse.click(bass2.x, bass2.y);
for (const id of ["duplicate", "nudge-right", "nudge-right", "clip-mute"]) { await A.evaluate((id) => __arrange.command(id), id); await A.waitForTimeout(300); }
await A.evaluate(() => __arrange.act.setTempo(96));
await A.waitForTimeout(300);
await A.evaluate(() => { __arrange.command("undo"); __arrange.command("undo"); });
await A.evaluate(() => __arrange.command("undo-history"));
await A.waitForSelector("#undo-list [data-step]");
await A.hover("#undo-list .undo-step:not(.redo):not(.now) >> nth=0");
await A.waitForTimeout(600);
await A.screenshot({ path: `${OUT}undo-history.png` });

// Audio menu while Togeda Bridge runs: three dropouts heard (the ruler marks
// them) and the heaviest plug-ins, one asleep. Bridge's stats are set by hand.
await A.keyboard.press("Escape");
await A.evaluate(() => {
  const { model, bridge, drops } = __arrange, by = (n) => model.tracks().find((t) => t.name === n);
  const bar = model.ticksPerBar(), vox = by("Vocals"), drums = by("Drums"), keys = by("Keys");
  bridge.state = "ready";
  // Bridge has every plug-in the song uses, so nothing reads Missing (ui/MissingBar.tsx).
  bridge.plugins = [...new Map(model.allTracks().concat(model.masterTrack() ?? []).flatMap((t) => t.fx).map((f) => [f.plugin, { id: f.plugin, format: f.format, name: f.name, vendor: f.vendor, version: "", category: "" }])).values()];
  bridge.scanning = false;
  for (const t of [vox, drums, keys]) bridge.chains.set(t.id, { stream: 0, latency: 0, slots: t.fx.map((f) => ({ key: f.key, plugin: f.plugin, name: f.name, status: "ok" })) });
  const load = [[vox, 3, 0.212], [vox, 1, 0.064], [drums, 1, 0.047], [vox, 0, 0.021], [keys, 0, 0]];
  for (const [t, i, l] of load) bridge.slotLoad.set(`${t.id}|${t.fx[i].key}`, l);
  bridge.asleep.add(`${keys.id}|${keys.fx[0].key}`);
  drops.clear();
  drops.add({ tick: 9 * bar, cause: "output", n: 2 }, Date.now() - 60000);
  drops.add({ tick: 17 * bar, cause: "plugins", track: vox.id, plugin: "ValhallaRoom" });
  bridge.change("ready");  // private in TS: tells the panels
});
await A.click("#audio-toggle");
await A.waitForSelector("#audio-drops");
await A.waitForTimeout(600);
await A.screenshot({ path: `${OUT}audio-menu.png`, clip: await A.locator("#audio-menu").boundingBox() });

// The Notes tab, and a version's ··· menu (QoL package 1, Leo 2026-10-29).
await A.keyboard.press("Escape");
await api("anna", `/v1/projects/${project}/versions`, "POST", { kind: "named", name: "Mix for Carl" });
await A.evaluate(() => {
  const c = __arrange.collab();
  if (c.panel !== "comments") c.togglePanel("comments");
  c.setCommentsTab("notes");
  c.setNotes("Delivery: −14 LUFS, true peak −1 dBTP, 48 kHz 24-bit WAV\nMics: SM7B on the vocal, a pair of 414s on the guitar\nLyrics v3 are in the Vocals comment\n\nTo do\n- Ben: the bass at bar 13\n- Anna: comp the second verse");
});
await A.mouse.move(700, 820);
await A.waitForTimeout(600);
await A.screenshot({ path: `${OUT}notes-tab.png`, clip: await A.locator("#panel").boundingBox() });
await A.evaluate(() => { const c = __arrange.collab(); c.setCommentsTab("comments"); c.togglePanel("history"); c.setHistoryTab("versions"); });
await A.waitForSelector("[data-version-more]");
await A.click("[data-version-more] >> nth=0");
await A.waitForTimeout(500);
await A.screenshot({ path: `${OUT}version-menu.png`, clip: await A.locator("#panel").boundingBox() });

// + Audio and + MIDI over the headers, a MIDI track (its MIDI chip) under an audio one (Leo 2026-11-28).
await A.keyboard.press("Escape");
await A.evaluate(() => { const c = __arrange.collab(); if (c.panel) c.togglePanel(c.panel); });
await A.evaluate(() => { const { model, st } = __arrange; st.selectedTrack = model.tracks()[0].id; }); // the new track goes under the first one, near the buttons
await A.click("#add-midi-track");
await A.keyboard.press("Enter"); // keeps "MIDI 1"
await A.mouse.move(700, 820);
await A.waitForTimeout(800);
const top = await A.locator("#headers").boundingBox();
await A.screenshot({ path: `${OUT}add-tracks.png`, clip: { x: top.x, y: top.y, width: top.width, height: Math.min(top.height, 300) } });
await browser.close();
console.log("saved to", OUT);
