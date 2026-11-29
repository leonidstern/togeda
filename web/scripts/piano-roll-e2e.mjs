// The piano roll (Leo 2026-11-28, stage 1): New MIDI Track, a MIDI clip from
// a double-click, notes added, moved, lengthened, copied, box-selected,
// transposed, deleted and back with Undo, velocity from the lane, the loop,
// and the test tone in an export where the notes are (silence where none).
// Usage: RELAY_BIN=services/target/release/relay \
//        node web/scripts/piano-roll-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs";

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... piano-roll-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8101";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await sleep(1000);

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: SHOTS ? 2 : 1 })).newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
const mod = process.platform === "darwin" ? "Meta" : "Control";
const PPQ = await page.evaluate(() => __arrange.model.ticksPerBar() / 4);
const bar = PPQ * 4;

// 1. New MIDI Track, then a one-bar clip from a double-click on it.
await page.evaluate(() => __arrange.command("new-midi-track"));
await page.keyboard.press("Enter");
const track = await page.evaluate(() => __arrange.model.tracks().find((t) => t.midi)?.id);
ok("New MIDI Track makes a MIDI track", !!track);
const rowAt = (tick) => page.evaluate(({ track, tick }) => {
  const { st } = __arrange, r = __arrange.rows().find((x) => x.kind === "track" && x.trackId === track);
  const cv = document.querySelector("#canvas").getBoundingClientRect();
  return { x: cv.left + (tick - st.scrollTick) * st.pxPerTick, y: cv.top + __arrange.rulerH + r.y - st.scrollY + r.h / 2 };
}, { track, tick });
let p = await rowAt(bar + PPQ / 2);
await page.mouse.dblclick(p.x, p.y);
await sleep(300);
const clip = await page.evaluate((t) => __arrange.model.clips().find((c) => c.span.t === t)?.id, track);
const clipOf = () => page.evaluate((id) => { const c = __arrange.model.clipById(id); return c && { s: c.span.s, len: Math.round(__arrange.model.lengthTicks(c)), notes: c.notes, ml: c.ml ?? null }; }, clip);
let c = await clipOf();
ok("a double-click on a MIDI track makes a one-bar MIDI clip on the bar", !!c && c.s === bar && c.len === bar && c.notes.length === 0, JSON.stringify(c));
ok("the Clip View shows the piano roll", await page.locator("#piano-roll").isVisible());

// The roll's geometry, read from its data and size (KEYS 44, RULER 24, ROW 10, VEL 52 in ui/PianoRoll.tsx).
const roll = async () => {
  const el = page.locator("#piano-roll");
  const box = await el.boundingBox();
  const [v0, v1] = (await el.getAttribute("data-view")).split(":").map(Number), top = Number(await el.getAttribute("data-top"));
  const fpt = await page.evaluate(() => __arrange.model.midiFramesPerTick());
  const cc = await page.evaluate((id) => __arrange.model.clipById(id).span, clip);
  const shift = cc.s - cc.o / fpt;
  return {
    box, top, shift,
    x: (srcTick) => box.x + 44 + ((srcTick + shift - v0) / (v1 - v0)) * (box.width - 44),
    y: (pitch) => box.y + 24 + (top - pitch) * 10 + 5,
    vel: () => box.y + box.height - 26,
  };
};
let r = await roll();
const notes = async () => (await clipOf()).notes;

// 2. Double-click the grid: a note, a sixteenth long (the grid's Bar snap falls back to 1/16).
const pitch0 = r.top - 4;
await page.mouse.dblclick(r.x(PPQ + 20), r.y(pitch0));
await sleep(200);
let n = await notes();
ok("a double-click adds a note on the grid at that pitch", n.length === 1 && n[0].p === pitch0 && n[0].t % (PPQ / 4) === 0, JSON.stringify(n));
if (SHOTS) await page.locator("#bottom").screenshot({ path: join(SHOTS, "roll-1-note.png") }).catch(() => {});

// 3. Drag it a beat later and two rows up.
const first = n[0];
r = await roll();
ok("adding a note doesn't scroll the keys", r.top === (await page.evaluate(() => Number(document.querySelector("#piano-roll").dataset.top))));
await page.mouse.move(r.x(first.t + first.d / 3), r.y(first.p));
await page.mouse.down();
await page.mouse.move(r.x(first.t + first.d / 3 + PPQ), r.y(first.p + 2), { steps: 6 });
await page.mouse.up();
await sleep(150);
n = await notes();
ok("dragging a note moves it on the grid and by rows", n.length === 1 && n[0].t === first.t + PPQ && n[0].p === first.p + 2, JSON.stringify(n));

// 4. Drag its right edge: longer, snapped.
const moved = n[0];
r = await roll();
await page.mouse.move(r.x(moved.t + moved.d) - 2, r.y(moved.p));
await page.mouse.down();
await page.mouse.move(r.x(moved.t + moved.d + PPQ) - 2, r.y(moved.p), { steps: 6 });
await page.mouse.up();
await sleep(150);
n = await notes();
ok("dragging the right edge makes it longer, on the grid", n[0].d === moved.d + PPQ, `${moved.d} -> ${n[0].d}`);

// 5. Option-drag copies.
const long = n[0];
r = await roll();
await page.mouse.move(r.x(long.t + long.d / 2), r.y(long.p));
await page.keyboard.down("Alt");
await page.mouse.down();
await page.mouse.move(r.x(long.t + long.d / 2 + bar / 2), r.y(long.p - 3), { steps: 6 });
await page.mouse.up();
await page.keyboard.up("Alt");
await sleep(150);
n = await notes();
ok("Option-drag copies the note", n.length === 2 && n.some((x) => x.id === long.id && x.t === long.t) && n.some((x) => x.id !== long.id && x.t === long.t + bar / 2 && x.p === long.p - 3), JSON.stringify(n));

// 6. Box-select both, Up transposes, Delete removes, Cmd+Z brings them back.
r = await roll();
await page.mouse.move(r.x(0) + 2, r.box.y + 27);
await page.mouse.down();
await page.mouse.move(r.box.x + r.box.width - 10, r.y(Math.min(...n.map((x) => x.p)) - 1), { steps: 6 });
await page.mouse.up();
ok("a box over the grid selects both notes", (await page.locator("#piano-roll").getAttribute("data-selected")) === "2");
await page.keyboard.press("ArrowUp");
await sleep(150);
const up = await notes();
ok("Up moves the selected notes a semitone", up.every((x) => n.find((y) => y.id === x.id).p + 1 === x.p), JSON.stringify(up.map((x) => x.p)));
await page.keyboard.press("Delete");
await sleep(150);
ok("Delete removes the selected notes (not the clip)", (await notes()).length === 0 && (await clipOf()) !== null);
await page.keyboard.press(`${mod}+z`);
await sleep(300);
ok("Undo brings them back in one step", (await notes()).length === 2, String((await notes()).length));

// 7. Velocity: dragging a stem down lowers it.
n = await notes();
const v0 = n[0].v;
r = await roll();
await page.mouse.move(r.x(n[0].t) + 1, r.vel());
await page.mouse.down();
await page.mouse.move(r.x(n[0].t) + 1, r.vel() + 15, { steps: 5 });
await page.mouse.up();
await sleep(150);
const after = (await notes()).find((x) => x.id === n[0].id);
ok("dragging a velocity stem down lowers its velocity", after.v < v0, `${v0} -> ${after.v}`);

// 8. Loop: on, the clip's notes repeat; the brace sits on the ruler.
await page.click("#midi-loop");
await sleep(200);
c = await clipOf();
ok("Loop on sets the clip's loop", !!c.ml && c.ml[1] > 0, JSON.stringify(c.ml));
await page.click("#midi-loop");
await sleep(200);

// 9. The test tone: an export of the mix is loud where the notes are and silent before the clip.
const rms = await page.evaluate(async ({ bar }) => {
  const { files } = await __arrange.exportRender({ kind: "mix", mode: "heard", format: "float32", range: "song", plugins: "printed", tracks: [], notes: "", gainDb: new Map() });
  const f = files.find((x) => x.key === "mix");
  const b = await f.data.arrayBuffer(), v = new DataView(b);
  let o = 12;
  while (String.fromCharCode(v.getUint8(o), v.getUint8(o + 1), v.getUint8(o + 2), v.getUint8(o + 3)) !== "data") o += 8 + v.getUint32(o + 4, true);
  const x = new Float32Array(b.slice(o + 8, o + 8 + v.getUint32(o + 4, true)));
  const m = __arrange.model, notes = m.clips().find((c) => c.notes).notes, c = m.clips().find((c) => c.notes);
  const shift = c.span.s - c.span.o / m.midiFramesPerTick();
  const frame = (t) => Math.round(m.ticksToFrames(t)) * 2; // stereo
  const level = (a, z) => { let s = 0, k = 0; for (let i = Math.max(0, a); i < Math.min(x.length, z); i++) { s += x[i] * x[i]; k++; } return 20 * Math.log10(Math.sqrt(s / Math.max(1, k)) || 1e-9); };
  const n0 = notes[0];
  return { during: level(frame(n0.t + shift + n0.d / 4), frame(n0.t + shift + n0.d / 2)), before: level(frame(bar / 4), frame(bar / 2)), frames: x.length / 2 };
}, { bar });
ok("the export plays the test tone where a note is", rms.during > -30, rms.during.toFixed(1));
ok("…and nothing before the clip", rms.before < -100, rms.before.toFixed(1));

// 10. The timeline draws the notes in the clip.
const drawn = await page.evaluate((id) => __arrange.scene().clips.find((x) => x.clipId === id)?.notes?.length ?? 0, clip);
const inside = (await notes()).filter((x) => x.t < bar).length; // the copy went past the clip's end: kept, not heard or drawn (Live)
ok("the clip on the timeline draws the notes inside it", drawn === inside && inside === 1, `${drawn} of ${inside}`);
if (SHOTS) {
  await page.locator("#piano-roll").click({ position: { x: 5, y: 5 } }).catch(() => {});
  await page.screenshot({ path: join(SHOTS, "roll-window.png") });
}

// 11. An agent's edit arrives (another peer's commit named "Claude: …"): the bar lists it, Revert takes it back, Cmd+Z brings it again.
await page.evaluate((id) => {
  const m = __arrange.model, fork = m.doc.fork();
  const claude = new m.constructor(fork, "claude");
  fork.setNextCommitMessage("Claude: Add Notes on MIDI 1");
  claude.editNotes(id, { put: [{ p: 40, t: 0, d: 480, v: 100 }, { p: 47, t: 480, d: 480, v: 100 }] });
  m.doc.import(fork.export({ mode: "update", from: m.doc.oplogVersion() }));
}, clip);
await page.evaluate(() => { const col = __arrange.collab(); if (col.panel !== "comments") col.togglePanel("comments"); __arrange.act.invalidate(); });
await sleep(500);
const agentCard = page.locator('[data-open-thread^="ag:"]').first();
const barText = await agentCard.innerText().catch(() => "");
ok("the Comments panel shows the agent's edit as a thread: who, what and where", barText.includes("Claude") && barText.includes("Add Notes on MIDI 1") && barText.includes("MIDI 1, bar 2"), barText.replace(/\n/g, " | "));
const tints = await page.evaluate(() => __arrange.scene().tints ?? []);
ok("the bar it changed is tinted on the timeline", tints.length === 1 && tints[0].s === bar && tints[0].e === 2 * bar, JSON.stringify(tints));
if (SHOTS) await page.screenshot({ path: join(SHOTS, "agent-bar.png") });
// Listen loops the bars it changed; Before plays (and draws) them as they were, After as they are, nothing saved.
await page.locator("[data-agent-listen]").first().click();
await sleep(400);
const lp = await page.evaluate(() => ({ loop: __arrange.st.loop, playing: __arrange.engine.playing() }));
ok("Listen loops the agent's bars (bar 2) and plays", lp.loop.on && lp.loop.s === bar && lp.loop.e === 2 * bar && lp.playing, JSON.stringify(lp));
const drawnNow = () => page.evaluate((id) => __arrange.scene().clips.find((x) => x.clipId === id)?.notes?.length ?? 0, clip);
const afterCount = await drawnNow();
await page.locator('[data-agent-hear="before"]').first().click();
await sleep(300);
const beforeCount = await drawnNow();
ok("Before plays and shows the clip without the agent's notes", beforeCount === afterCount - 2, `${afterCount} -> ${beforeCount}`);
ok("…and saves nothing", (await notes()).length === (await page.evaluate((id) => __arrange.model.clipById(id).notes.length, clip)));
await page.locator('[data-agent-hear="after"]').first().click();
await sleep(300);
ok("After brings the agent's notes back in", (await drawnNow()) === afterCount);
await page.evaluate(() => __arrange.stop());
const before = (await notes()).length;
await page.locator("[data-agent-revert]").first().click();
await sleep(300);
ok("Revert takes the agent's notes out, and its thread goes", (await notes()).length === before - 2 && (await page.locator('[data-open-thread^="ag:"]').count()) === 0, `${before} -> ${(await notes()).length}`);
await page.locator("#piano-roll canvas").focus();
await page.keyboard.press(`${mod}+z`);
await sleep(300);
ok("Cmd+Z brings the agent's edit back", (await notes()).length === before, String((await notes()).length));

// 12. An agent's edit waits while you drag a note (pick 24): untilFree resolves only once the drag ends.
r = await roll();
const vis = (await notes()).filter((x) => x.p <= r.top && x.p > r.top - 12 && x.t < bar).sort((a, b) => a.t - b.t)[0];
await page.mouse.move(r.x(vis.t + vis.d / 2), r.y(vis.p));
await page.mouse.down();
await page.mouse.move(r.x(vis.t + vis.d / 2) + 30, r.y(vis.p), { steps: 3 });
await page.evaluate(() => { window.__free = false; __arrange.untilFree().then(() => { window.__free = true; }); });
await sleep(600);
const heldWhileDragging = !(await page.evaluate(() => window.__free));
await page.mouse.up();
await sleep(400);
ok("an agent's edit waits while a note is dragged, then comes in", heldWhileDragging && (await page.evaluate(() => window.__free)), `${heldWhileDragging} ${await page.evaluate(() => [window.__free, document.activeElement?.tagName])}`);

// 13. A/B/C takes on an agent's reply: tapping B plays it in place (the clip shows its notes, nothing saved); Keep writes it.
const tk = await page.evaluate(({ id, bar }) => {
  const m = __arrange.model, c = m.clipById(id), col = __arrange.collab(), doc = col.commentsDoc();
  const o = c.span.o / m.midiFramesPerTick(), cid = "t" + Date.now();
  const LoroMap = doc.getMap("comments").constructor;
  const th = doc.getMap("comments").setContainer(cid, new LoroMap());
  th.set("author", "agent:Leo"); th.set("at", Date.now()); th.set("body", "Busier here"); th.set("mentions", []);
  th.set("anchor", { k: "time", s: c.span.s, e: c.span.s + bar, track: c.span.t }); th.set("resolved", null); th.set("editedAt", null); th.set("deleted", null);
  const reps = th.setContainer("replies", new LoroMap());
  const take = (p) => [[p, o, 240, 100], [p + 7, o + 480, 240, 100], [p + 12, o + 960, 240, 100]];
  reps.set("r" + Date.now(), { author: "agent:Claude", at: Date.now(), body: "2 takes", mentions: [], deleted: null,
    takes: { clip: id, s: o, e: o + bar, list: [{ label: "A", notes: take(45) }, { label: "B", notes: take(50) }] } });
  doc.commit();
  if (col.panel !== "comments") col.togglePanel("comments");
  col.openThread = cid;
  __arrange.act.invalidate();
  return cid;
}, { id: clip, bar });
await sleep(500);
const takeB = page.locator('[data-take="B"]').first();
const seen = await takeB.isVisible().catch(() => false);
ok("the agent's reply shows its takes A and B", seen);
if (seen) {
  const saved = (await notes()).length;
  await takeB.click();
  await sleep(400);
  const drawn = await page.evaluate((id) => __arrange.scene().clips.find((x) => x.clipId === id)?.notes?.map((n) => n.p) ?? [], clip);
  ok("tapping B plays it in place: the clip shows B's notes", drawn.includes(50) && drawn.includes(57) && drawn.includes(62), JSON.stringify(drawn));
  ok("…and nothing is saved yet", (await notes()).length === saved);
  if (SHOTS) await page.screenshot({ path: join(SHOTS, "takes.png") });
  await page.locator("[data-take-keep]").click();
  await sleep(500);
  const kept = await notes();
  ok("Keep B writes B's notes into those bars", [50, 57, 62].every((p) => kept.some((n) => n.p === p)) && !kept.some((n) => n.t < bar && ![50, 57, 62].includes(n.p)), JSON.stringify(kept.map((n) => [n.p, n.t])));
  const said = await page.evaluate((cid) => __arrange.collab().threads().find((t) => t.id === cid)?.replies.some((r) => r.body === "Kept B."), tk);
  ok("…and says so in the thread", !!said);
  // Alternatives (pick 58): the original and take A stay on the clip; Use brings the original back.
  await page.evaluate((id) => { __arrange.st.selection = [id]; __arrange.act.invalidate(); }, clip);
  await sleep(300);
  await page.click('[data-midi-tab="clip"]');
  await sleep(200);
  const alts = await page.locator("[data-alt-use]").evaluateAll((els) => els.map((e) => e.getAttribute("data-alt-use")));
  ok("keeping B leaves the original and take A as alternatives", alts.includes("Original") && alts.includes("Take A"), JSON.stringify(alts));
  await page.click('[data-alt-use="Original"]');
  await sleep(300);
  const back = await notes();
  ok("Use on the original puts it back; B is kept as an alternative", !back.some((n) => n.t < bar && [50, 57, 62].includes(n.p)) && (await page.locator('[data-alt-use="Before Original"]').count()) === 1, JSON.stringify(back.map((n) => [n.p, n.t])));
}

// 14. Lock for agents (pick 15): right-click a note › Lock Note for Agents; an agent's edit then leaves it; the clip's button locks them all.
{
  r = await roll();
  const ln = (await notes()).filter((x) => x.p <= r.top && x.p > r.top - 12 && x.t < bar).sort((a, b) => a.t - b.t)[0];
  if (ln) {
    await page.mouse.click(r.x(ln.t + ln.d / 2), r.y(ln.p), { button: "right" });
    await page.getByRole("menuitem", { name: /Lock Note/ }).click();
    await sleep(300);
    ok("right-click › Lock Note for Agents locks it", (await notes()).find((x) => x.id === ln.id)?.lk === true);
    const kept = await page.evaluate(({ id, nid }) => { const m = __arrange.model; m.editNotes(id, { remove: [nid] }, true, "agent"); return m.clipById(id).notes.some((x) => x.id === nid); }, { id: clip, nid: ln.id });
    ok("an agent's delete leaves the locked note", kept);
  } else ok("a note in view to lock", false);
  await page.click("#midi-agent-lock");
  await sleep(300);
  ok("Lock for Agents locks the whole clip", (await page.evaluate((id) => __arrange.model.clipById(id).nl === true, clip)));
  if (SHOTS) await page.screenshot({ path: join(SHOTS, "locked.png") });
}

// 15. Live ideas: Scale, Fold, Draw mode, Chance lane, the note tools.
{
  // A fresh clip on bar 6, out of the way of what came before.
  const nc = await page.evaluate(({ track, bar }) => { const id = __arrange.model.addMidiClip({ track, tick: 5 * bar, ticks: bar }); __arrange.st.selection = [id]; __arrange.st.noteSel = { clip: "", ids: [] }; __arrange.act.invalidate(); return id; }, { track, bar });
  await sleep(400);
  const nnotes = () => page.evaluate((id) => __arrange.model.clipById(id).notes, nc);
  // The panel's Notes tab has the tools (Clip has Start, End, Loop, Lock).
  await page.click('[data-midi-tab="notes"]');
  // Scale: A minor from the two pop-ups.
  await page.click("#scale-root");
  await page.getByRole("option", { name: "A", exact: true }).click();
  await page.click("#scale-mode");
  await page.getByRole("option", { name: "Minor", exact: true }).click();
  await sleep(200);
  ok("the Scale pop-ups set the project's scale", JSON.stringify(await page.evaluate(() => __arrange.model.scale())) === JSON.stringify({ root: 9, mode: "minor" }));
  await page.click('[data-fold="scale"]');
  await sleep(200);
  ok("Fold › Scale shows only the scale's rows", Number(await page.locator("#piano-roll").getAttribute("data-rows")) === 75, await page.locator("#piano-roll").getAttribute("data-rows"));
  await page.click('[data-fold="off"]');
  // Draw mode: B in the roll, then a drag across four 16ths draws four notes on one row.
  await page.locator("#piano-roll canvas").focus();
  await page.keyboard.press("b");
  ok("B turns on Draw mode in the roll (not Split)", (await page.locator("#piano-roll").getAttribute("data-draw")) === "1");
  const fpt = await page.evaluate(() => __arrange.model.midiFramesPerTick());
  const rr = await (async () => {
    const el = page.locator("#piano-roll"), b = await el.boundingBox();
    const [v0, v1] = (await el.getAttribute("data-view")).split(":").map(Number), top = Number(await el.getAttribute("data-top"));
    const sp = await page.evaluate((id) => __arrange.model.clipById(id).span, nc), sh = sp.s - sp.o / fpt;
    return { b, top, x: (t) => b.x + 44 + ((t + sh - v0) / (v1 - v0)) * (b.width - 44), y: (row) => b.y + 24 + row * 10 + 5, vel: () => b.y + b.height - 26 };
  })();
  const o0 = await page.evaluate((id) => __arrange.model.clipById(id).span.o / __arrange.model.midiFramesPerTick(), nc);
  await page.mouse.move(rr.x(o0 + 20), rr.y(3));
  await page.mouse.down();
  await page.mouse.move(rr.x(o0 + PPQ - 20), rr.y(3), { steps: 8 });
  await page.mouse.up();
  await sleep(300);
  let dn = await nnotes();
  ok("a drag in Draw mode draws a note per 16th on one row", dn.length === 4 && new Set(dn.map((n) => n.p)).size === 1 && dn.every((n) => n.d === PPQ / 4), JSON.stringify(dn.map((n) => [n.p, n.t - o0])));
  await page.keyboard.press("b");
  // Chance lane: pick it from the lane's name, then drag the first stem down.
  await page.mouse.click(rr.b.x + 10, rr.vel());
  await page.click('[data-menu="lane-chance"]');
  await sleep(100);
  const first = dn.sort((a, b) => a.t - b.t)[0];
  await page.mouse.move(rr.x(first.t) + 1, rr.vel() - 10);
  await page.mouse.down();
  await page.mouse.move(rr.x(first.t) + 1, rr.vel() + 8, { steps: 4 });
  await page.mouse.up();
  await sleep(200);
  dn = await nnotes();
  ok("the Chance lane sets a note's chance", (dn.find((n) => n.id === first.id)?.c ?? 1) < 1, JSON.stringify(dn.find((n) => n.id === first.id)));
  // Controller lanes (pick 2): Pitch Bend from the lane's menu; a drag draws a line, a point drags, Clear clears.
  await page.mouse.click(rr.b.x + 10, rr.vel());
  await page.click('[data-menu="lane-cc-pb"]');
  await sleep(100);
  const laneY = (v) => rr.b.y + rr.b.height - 4 - 42 * v;
  const t0 = Math.min(...dn.map((n) => n.t)), t1 = t0 + PPQ;
  await page.mouse.move(rr.x(t0), laneY(0.5));
  await page.mouse.down();
  await page.mouse.move(rr.x(t1), laneY(1), { steps: 12 });
  await page.mouse.up();
  await sleep(200);
  const pb = () => page.evaluate((id) => __arrange.model.clipById(id).cc?.pb ?? null, nc);
  let line = await pb();
  ok("a drag in the Pitch Bend lane draws a line, thinned to a few points", !!line && line.length >= 2 && line.length <= 4 && line[0][1] < 0.6 && line[line.length - 1][1] > 0.9, JSON.stringify(line));
  if (SHOTS) await page.locator("#piano-roll").screenshot({ path: join(SHOTS, "roll-pitch-bend.png") });
  const last = line[line.length - 1];
  await page.mouse.move(rr.x(last[0]), laneY(last[1]));
  await page.mouse.down();
  await page.mouse.move(rr.x(last[0]), laneY(0.25), { steps: 4 });
  await page.mouse.up();
  await sleep(200);
  line = await pb();
  ok("dragging a point moves it", Math.abs(line[line.length - 1][1] - 0.25) < 0.05, JSON.stringify(line));
  await page.mouse.click(rr.x(t0) + 30, laneY(0.5), { button: "right" });
  await page.click('[data-menu="cc-clear"]');
  await sleep(200);
  ok("Clear Pitch Bend takes the lane out", (await pb()) === null);
  await page.keyboard.press(`${mod}+z`);
  await sleep(200);
  ok("…and Undo brings it back", ((await pb())?.length ?? 0) >= 2);
  await page.mouse.click(rr.b.x + 10, rr.vel());
  await page.click('[data-menu="lane-vel"]');
  // Quantize: an off-grid note, selected, then Apply.
  await page.evaluate(({ id, o0 }) => { const m = __arrange.model; const [nid] = m.editNotes(id, { put: [{ p: 60, t: o0 + 1000, d: 200, v: 90 }] }); __arrange.st.noteSel = { clip: id, ids: [nid] }; __arrange.act.invalidate(); }, { id: nc, o0 });
  await sleep(300);
  await page.click('[data-midi-tab="tools"]');
  await page.click("[data-tool-apply]");
  await sleep(300);
  const qn = (await nnotes()).find((n) => n.p === 60);
  ok("Quantize on the selected note puts it on the 16th grid", qn && (qn.t - o0) % (PPQ / 4) === 0 && qn.t - o0 === 960, JSON.stringify(qn));
  if (SHOTS) await page.screenshot({ path: join(SHOTS, "live-ideas.png") });
}

// 16. QoL from Live's manual: Shift+→ length, Cmd+D duplicate, 0 deactivate, Cmd-drag velocity, Invert, Note Stretch.
{
  const cid = await page.evaluate((track) => __arrange.model.clips().filter((c) => c.span.t === track).sort((a, b) => b.span.s - a.span.s)[0].id, track);
  const ns = () => page.evaluate((id) => __arrange.model.clipById(id).notes, cid);
  const sel = (ids) => page.evaluate(({ id, ids }) => { __arrange.st.noteSel = { clip: id, ids }; __arrange.act.invalidate(); __arrange.ui?.bump?.(); }, { id: cid, ids });
  let n0 = (await ns()).filter((n) => !n.off && n.p !== 60).sort((a, b) => a.t - b.t);
  await sel([n0[0].id]);
  await sleep(300);
  await page.locator("#piano-roll canvas").focus();
  await page.keyboard.press("Shift+ArrowRight");
  await sleep(200);
  ok("Shift+→ makes the selected note a grid step longer", (await ns()).find((n) => n.id === n0[0].id).d === n0[0].d + PPQ / 4);
  const before = (await ns()).length;
  await page.keyboard.press(`${mod}+d`);
  await sleep(200);
  ok("Cmd+D duplicates the selected note right after it (not the clip or track)", (await ns()).length === before + 1 && (await page.evaluate(() => __arrange.model.tracks().length)) === 2);
  await page.keyboard.press("0");
  await sleep(200);
  ok("0 deactivates the selected note", (await ns()).some((n) => n.off));
  await page.keyboard.press("0");
  await sleep(200);
  // Cmd-drag on a note: velocity.
  const el = page.locator("#piano-roll"), b = await el.boundingBox();
  const [v0, v1] = (await el.getAttribute("data-view")).split(":").map(Number), top = Number(await el.getAttribute("data-top"));
  const fpt = await page.evaluate(() => __arrange.model.midiFramesPerTick());
  const sp = await page.evaluate((id) => __arrange.model.clipById(id).span, cid), sh = sp.s - sp.o / fpt;
  const X = (t) => b.x + 44 + ((t + sh - v0) / (v1 - v0)) * (b.width - 44);
  const target = (await ns()).find((n) => n.id === n0[1]?.id) ?? n0[0];
  const ty = b.y + 24 + (top - target.p) * 10 + 5;
  await page.mouse.move(X(target.t + target.d / 2), ty);
  await page.keyboard.down(mod === "Meta" ? "Meta" : "Control");
  await page.mouse.down();
  await page.mouse.move(X(target.t + target.d / 2), ty + 20, { steps: 4 });
  await page.mouse.up();
  await page.keyboard.up(mod === "Meta" ? "Meta" : "Control");
  await sleep(200);
  const tv = (await ns()).find((n) => n.id === target.id);
  ok("Cmd-drag down on a note lowers its velocity, in place", tv.v < target.v && tv.t === target.t && tv.p === target.p, `${target.v} -> ${tv.v}`);
  // Invert on all four drawn notes (same pitch: unchanged), then a Pitch and Time button on two pitches.
  const two = (await ns()).filter((n) => !n.off).slice(0, 2);
  await page.evaluate(({ id, a, b }) => { const m = __arrange.model; m.editNotes(id, { put: [{ ...a, p: 60 }, { ...b, p: 67 }] }); }, { id: cid, a: two[0], b: two[1] });
  await sel(two.map((n) => n.id));
  await sleep(200);
  await page.click('[data-midi-tab="notes"]');
  await page.click('[data-util="Invert"]');
  await sleep(200);
  const inv = (await ns()).filter((n) => two.some((x) => x.id === n.id));
  ok("Invert swaps the two selected notes' pitches", inv.find((n) => n.id === two[0].id).p === 67 && inv.find((n) => n.id === two[1].id).p === 60);
  // Note Stretch: drag the end marker of the two-note selection one beat right.
  const ss = Math.min(...inv.map((n) => n.t)), se = Math.max(...inv.map((n) => n.t + n.d));
  await page.mouse.move(X(se), b.y + 19);
  await page.mouse.down();
  await page.mouse.move(X(se + (se - ss)), b.y + 19, { steps: 6 });
  await sleep(100);
  // While dragging, the marker is drawn where the pointer is (Leo 2026-11-28, "should be visible while moving").
  const blue = await page.evaluate(({ x, y }) => {
    const cv = document.querySelector("#piano-roll canvas"), r = cv.getBoundingClientRect(), k = cv.width / r.width;
    const [R, G, B] = cv.getContext("2d").getImageData(Math.round((x - r.left) * k), Math.round((y - r.top) * k), 1, 1).data;
    return B > 180 && R < 80;
  }, { x: X(se + (se - ss)), y: b.y + 24 - 6 });
  await page.mouse.up();
  ok("the Note Stretch marker moves with the drag", blue);
  await sleep(200);
  const st2 = (await ns()).filter((n) => two.some((x) => x.id === n.id));
  ok("dragging the Note Stretch marker stretches the selection", Math.max(...st2.map((n) => n.t + n.d)) - Math.min(...st2.map((n) => n.t)) > (se - ss) * 1.5, JSON.stringify(st2.map((n) => [n.t, n.d])));
}

// 17. Quantize to a groove (pick 55): a groove kept in the project, picked in Tools › Quantize.
{
  const cid = await page.evaluate((track) => __arrange.model.clips().filter((c) => c.span.t === track).sort((a, b) => b.span.s - a.span.s)[0].id, track);
  const nid = await page.evaluate(({ id }) => {
    const m = __arrange.model, off = Array(16).fill(0), acc = Array(16).fill(0);
    off[1] = 0.5; acc[1] = 1;
    m.saveGroove({ name: "Late 2", offsets: off, accents: acc });
    const c = m.clipById(id), o = c.span.o / m.midiFramesPerTick();
    const [n] = m.editNotes(id, { put: [{ p: 48, t: o + 245, d: 100, v: 60 }] });
    __arrange.st.noteSel = { clip: id, ids: [n] }; __arrange.act.invalidate();
    return n;
  }, { id: cid });
  await sleep(300);
  await page.click('[data-midi-tab="tools"]');
  await page.click("#note-tool");
  await page.getByRole("option", { name: "Quantize", exact: true }).click();
  await page.click("#tool-groove");
  await page.getByRole("option", { name: "Late 2", exact: true }).click();
  await sleep(200);
  await page.click("[data-tool-apply]");
  await sleep(300);
  const gq = await page.evaluate(({ id, nid }) => { const m = __arrange.model, c = m.clipById(id); return { n: c.notes.find((x) => x.id === nid), o: c.span.o / m.midiFramesPerTick() }; }, { id: cid, nid });
  ok("Quantize › Groove puts the note where the groove plays that 16th (half a 16th late) and leans its velocity to the accent", gq.n.t - gq.o === 240 + 120 && gq.n.v > 60, JSON.stringify(gq));
}

// 18. A .mid through Import (pick 52), and Z / X in the roll (pick 39).
{
  // A tiny .mid by hand: format 0, 96 ticks a beat, C3 then E3, a beat each.
  const trk = [0x00, 0xff, 0x03, 4, ...Buffer.from("Riff"), 0x00, 0x90, 60, 100, 96, 0x80, 60, 0, 0x00, 0x90, 64, 90, 96, 0x80, 64, 0, 0x00, 0xff, 0x2f, 0x00];
  const mid = Buffer.from([...Buffer.from("MThd"), 0, 0, 0, 6, 0, 0, 0, 1, 0, 96, ...Buffer.from("MTrk"), 0, 0, 0, trk.length, ...trk]);
  const tracksBefore = await page.evaluate(() => __arrange.model.tracks().length);
  await page.setInputFiles("#file", { name: "riff.mid", mimeType: "audio/midi", buffer: mid });
  await sleep(800);
  const riff = await page.evaluate(() => { const m = __arrange.model, t = m.tracks().find((x) => x.name === "Riff"); const c = t && m.clips().find((x) => x.span.t === t.id); return t ? { midi: !!t.midi, notes: c?.notes?.map((n) => [n.p, n.t - c.span.o / m.midiFramesPerTick()]) } : null; });
  ok("importing a .mid makes a MIDI track with its notes", (await page.evaluate(() => __arrange.model.tracks().length)) === tracksBefore + 1 && riff?.midi && JSON.stringify(riff.notes) === `[[60,0],[64,${PPQ}]]`, JSON.stringify(riff));
  // Z zooms the roll to the selected notes; X goes back.
  const rid = await page.evaluate(() => { const m = __arrange.model, t = m.tracks().find((x) => x.name === "Riff"), c = m.clips().find((x) => x.span.t === t.id); __arrange.st.selection = [c.id]; __arrange.st.noteSel = { clip: c.id, ids: [c.notes[0].id] }; __arrange.act.invalidate(); return c.id; });
  await sleep(400);
  const span0 = (await page.locator("#piano-roll").getAttribute("data-view")).split(":").map(Number);
  await page.locator("#piano-roll canvas").focus();
  await page.keyboard.press("z");
  await sleep(200);
  const span1 = (await page.locator("#piano-roll").getAttribute("data-view")).split(":").map(Number);
  await page.keyboard.press("x");
  await sleep(200);
  const span2 = (await page.locator("#piano-roll").getAttribute("data-view")).split(":").map(Number);
  ok("Z zooms the roll in to the selected note, X back", span1[1] - span1[0] < (span0[1] - span0[0]) / 2 && span2.join() === span0.join(), `${span0} → ${span1} → ${span2}`);
  void rid;
}

// 19. Multi-clip editing (pick 14, Live's): two MIDI clips on two tracks selected → one roll, the focused one edits.
{
  const pair = await page.evaluate(() => {
    const m = __arrange.model, riff = m.tracks().find((t) => t.name === "Riff"), mid = m.tracks().find((t) => t.name !== "Riff" && t.midi);
    const a = m.clips().find((c) => c.span.t === riff.id), b = m.clips().filter((c) => c.span.t === mid.id && c.notes)[0];
    __arrange.st.selection = [a.id, b.id]; __arrange.st.rollFocus = null; __arrange.act.invalidate();
    return [a.id, b.id];
  });
  await sleep(500);
  const chips = await page.locator("[data-roll-clip]").count();
  ok("two selected MIDI clips show in one roll, named over the ruler", chips === 2, String(chips));
  const focused0 = await page.locator('[data-roll-clip][aria-pressed="true"]').getAttribute("data-roll-clip");
  const other = pair.find((x) => x !== focused0);
  await page.click(`[data-roll-clip="${other}"]`);
  await sleep(300);
  ok("clicking the other clip's name focuses it", (await page.locator('[data-roll-clip][aria-pressed="true"]').getAttribute("data-roll-clip")) === other);
  if (SHOTS) await page.screenshot({ path: join(SHOTS, "multi-clip.png") });
}

// 20. Bitwig ideas: Snap to Key (66), Repeats (63), Clip Aliases (69), Spread (70).
{
  const nc = await page.evaluate(({ track, bar }) => { const id = __arrange.model.addMidiClip({ track, tick: 8 * bar, ticks: bar }); __arrange.st.selection = [id]; __arrange.st.noteSel = { clip: "", ids: [] }; __arrange.st.rollFocus = null; __arrange.act.invalidate(); return id; }, { track, bar });
  await sleep(500);
  const nn = () => page.evaluate((id) => __arrange.model.clipById(id).notes, nc);
  const el = page.locator("#piano-roll"), b = await el.boundingBox();
  const [v0, v1] = (await el.getAttribute("data-view")).split(":").map(Number), top = Number(await el.getAttribute("data-top"));
  const fpt = await page.evaluate(() => __arrange.model.midiFramesPerTick());
  const sp = await page.evaluate((id) => __arrange.model.clipById(id).span, nc), sh = sp.s - sp.o / fpt, o0 = sp.o / fpt;
  const x = (t) => b.x + 44 + ((t + sh - v0) / (v1 - v0)) * (b.width - 44), y = (row) => b.y + 24 + row * 10 + 5;
  // Three rows in a row: A minor never has three semitones running, so a note off the key had to snap.
  // (New notes take the last length used, 1¼ beats here: the clicks keep clear of them.)
  for (let i = 0; i < 3; i++) { await page.mouse.dblclick(x(o0 + i * 1300 + 20), y(4 + i)); await sleep(150); }
  let ns = await nn();
  const inKey = (p) => [9, 11, 0, 2, 4, 5, 7].includes(p % 12);
  ok("Snap to Key: notes added on three neighbouring rows all land in A minor", ns.length === 3 && ns.every((n) => inKey(n.p)), JSON.stringify(ns.map((n) => n.p)));
  // Repeats: select one note, Notes tab › Repeats 4×.
  await page.evaluate(({ id, nid }) => { __arrange.st.noteSel = { clip: id, ids: [nid] }; __arrange.act.invalidate(); }, { id: nc, nid: ns[0].id });
  await sleep(200);
  await page.click('[data-midi-tab="notes"]');
  await page.click("#op-repeats");
  await page.getByRole("option", { name: "4×", exact: true }).click();
  await sleep(200);
  ns = await nn();
  ok("Repeats 4× on the selected note", ns.find((n) => n.op?.rp === 4), JSON.stringify(ns.map((n) => n.op)));
  // Duplicate as Alias, then an edit in the copy shows in the original.
  await page.evaluate((id) => { __arrange.st.selection = [id]; __arrange.st.noteSel = { clip: "", ids: [] }; __arrange.command("duplicate-alias"); }, nc);
  await sleep(300);
  const al = await page.evaluate((id) => __arrange.model.aliasesOf(id), nc);
  ok("Duplicate as Alias makes a linked copy", al.length === 1);
  await page.evaluate(({ id }) => __arrange.model.editNotes(id, { put: [{ p: 69, t: 0, d: 240, v: 90 }] }), { id: al[0] });
  ok("…a note added to the copy is in the original", (await nn()).some((n) => n.p === 69));
  await page.click('[data-midi-tab="clip"]');
  ok("the Clip tab says it's an alias", await page.locator("[data-alias]").count() === 1);
  // Spread: Tools › Spread, Width 0: every velocity the same.
  await page.evaluate((id) => { const m = __arrange.model, c = m.clipById(id); m.editNotes(id, { put: c.notes.map((n, i) => ({ ...n, v: 30 + i * 20 })) }); __arrange.st.selection = [id]; __arrange.act.invalidate(); }, nc);
  await sleep(200);
  await page.click('[data-midi-tab="tools"]');
  await page.click("#note-tool");
  await page.getByRole("option", { name: "Spread", exact: true }).click();
  await page.fill("#tool-width", "0");
  await page.keyboard.press("Enter");
  await page.click("[data-tool-apply]");
  await sleep(300);
  const vs = new Set((await nn()).map((n) => n.v));
  ok("Spread at 0% gives every note the same velocity", vs.size === 1, JSON.stringify([...vs]));
  if (SHOTS) await page.screenshot({ path: join(SHOTS, "bitwig-ideas.png") });
}

// 22. A selected track in the Clip View (Leo 2026-11-28, "select track as well as clips to follow playhead"): its
// clip under the playhead, then the next as the playhead reaches it; an audio track's too.
{
  const ft = await page.evaluate(({ bar }) => {
    const m = __arrange.model, t = m.addMidiTrack("Follow");
    m.addMidiClip({ track: t, tick: 30 * bar, ticks: bar, name: "First", notes: [{ p: 60, t: 0, d: 960, v: 100 }] });
    m.addMidiClip({ track: t, tick: 31 * bar, ticks: bar, name: "Second", notes: [{ p: 64, t: 0, d: 960, v: 100 }] });
    __arrange.st.selection = []; __arrange.act.locate(30 * bar + 10); __arrange.act.invalidate();
    return t;
  }, { bar });
  // Its name opens the Track View (as in Live); Clip shows its clips.
  await page.click(`.th[data-track="${ft}"] .name`);
  await page.click("#detail-clip");
  await sleep(300);
  const shown = () => page.locator("#piano-roll canvas").getAttribute("aria-label").catch(() => null);
  const sel = await page.evaluate(() => __arrange.st.selection.length);
  ok("a selected MIDI track's clip under the playhead shows in the Clip View's piano roll", sel === 0 && (await shown())?.includes("of First"), `${await shown()}`);
  ok("…and says it follows the playhead", await page.getByText("follows the playhead").isVisible());
  await page.evaluate(() => __arrange.act.play());
  const moved = await page.waitForFunction(() => document.querySelector("#piano-roll canvas")?.getAttribute("aria-label")?.includes("of Second"), null, { timeout: 5000 }).then(() => true, () => false);
  await page.evaluate(() => __arrange.act.stop());
  ok("playing on, the roll moves to the next clip as the playhead reaches it", moved, `${await shown()}`);
  // An audio track: its clip in the audio clip editor.
  const audio = await page.evaluate(() => __arrange.model.tracks().find((t) => !t.midi && t.kind === "audio")?.id);
  const hasAudio = await page.evaluate((id) => __arrange.model.clips().some((c) => c.span.t === id), audio);
  if (hasAudio) {
    await page.click(`.th[data-track="${audio}"] .name`);
    await page.click("#detail-clip");
    await sleep(300);
    ok("an audio track's clip shows in the Clip View too", !(await page.locator("#piano-roll").isVisible()) && await page.getByText("follows the playhead").isVisible());
  }
  if (SHOTS) await page.screenshot({ path: join(SHOTS, "track-follows.png") });
}

// 23. The roll's layout recs (Leo 2026-11-29, 71-76): taller rows, ruler zoom, a key selects its notes, two lanes
// and their size, typed values, Expand.
{
  const nc = await page.evaluate(({ track, bar }) => {
    const m = __arrange.model, id = m.addMidiClip({ track, tick: 40 * bar, ticks: bar, name: "Layout",
      notes: [{ p: 60, t: 0, d: 240, v: 100 }, { p: 64, t: 0, d: 240, v: 80 }, { p: 60, t: 480, d: 240, v: 90 }, { p: 67, t: 960, d: 240, v: 70 }] });
    __arrange.st.selection = [id]; __arrange.st.noteSel = { clip: "", ids: [] }; __arrange.st.rollFocus = null; __arrange.st.fx = false; __arrange.act.invalidate();
    return id;
  }, { track, bar });
  await sleep(500);
  const el = page.locator("#piano-roll"), nn = () => page.evaluate((id) => __arrange.model.clipById(id).notes, nc);
  let b = await el.boundingBox();
  // 71: Option+scroll makes the rows taller.
  const row0 = Number(await el.getAttribute("data-row"));
  await page.mouse.move(b.x + b.width / 2, b.y + 80);
  await page.keyboard.down("Alt");
  for (let i = 0; i < 4; i++) { await page.mouse.wheel(0, -40); await sleep(40); }
  await page.keyboard.up("Alt");
  await sleep(150);
  const row1 = Number(await el.getAttribute("data-row"));
  ok("Option+scroll makes the roll's rows taller", row1 === row0 + 4, `${row0} -> ${row1}`);
  // 73: drag down on the ruler zooms in.
  const w0 = (await el.getAttribute("data-view")).split(":").map(Number);
  await page.mouse.move(b.x + 44 + (b.width - 44) / 2, b.y + 12);
  await page.mouse.down();
  await page.mouse.move(b.x + 44 + (b.width - 44) / 2, b.y + 92, { steps: 6 });
  await page.mouse.up();
  await sleep(150);
  const w1 = (await el.getAttribute("data-view")).split(":").map(Number);
  ok("dragging down on the ruler zooms in", w1[1] - w1[0] < (w0[1] - w0[0]) * 0.6, `${w0[1] - w0[0]} -> ${w1[1] - w1[0]}`);
  await page.locator("#piano-roll canvas").focus();
  await page.keyboard.press("z"); // back to all the notes
  await sleep(150);
  // 76: a click on C3's key selects both C3s.
  b = await el.boundingBox();
  const top = Number(await el.getAttribute("data-top")), row = Number(await el.getAttribute("data-row"));
  await page.mouse.click(b.x + 36, b.y + 24 + (top - 60) * row + row / 2);
  await sleep(150);
  let sel = await page.evaluate(() => __arrange.st.noteSel.ids);
  const c3 = (await nn()).filter((n) => n.p === 60).map((n) => n.id);
  ok("a click on a key selects every note of that pitch", sel.length === 2 && c3.every((id) => sel.includes(id)), JSON.stringify(sel));
  // 74: Mod Wheel on the lanes' bar: two lanes; again: one; the bar's free part sizes them.
  await page.click('#roll-lanes [data-lane="cc:1"]');
  await sleep(150);
  ok("the lanes' bar shows a second lane", (await page.locator("#roll-lanes").getAttribute("data-lanes")) === "vel cc:1");
  const lh0 = await page.evaluate(() => __arrange.st.rollLaneH);
  const bar0 = await page.locator("#roll-lanes").boundingBox();
  await page.mouse.move(bar0.x + bar0.width - 30, bar0.y + bar0.height / 2);
  await page.mouse.down();
  await page.mouse.move(bar0.x + bar0.width - 30, bar0.y - 40, { steps: 5 });
  await page.mouse.up();
  ok("dragging the bar up makes the lanes taller", (await page.evaluate(() => __arrange.st.rollLaneH)) > lh0);
  // No toast left over from earlier steps in the shot.
  if (SHOTS) await page.evaluate(() => { const t = document.getElementById("toast"); if (t) t.style.visibility = "hidden"; });
  if (SHOTS) await page.locator("#bottom").screenshot({ path: join(SHOTS, "roll-layout.png") }).catch(() => {});
  await page.click('#roll-lanes [data-lane="cc:1"]');
  await page.locator("#roll-lanes").dblclick({ position: { x: bar0.width - 30, y: 10 } });
  await sleep(150);
  ok("…and hides it again; a double-click sets the standard height", (await page.locator("#roll-lanes").getAttribute("data-lanes")) === "vel" && (await page.evaluate(() => __arrange.st.rollLaneH)) === 52);
  // 75: typed velocity goes to both selected notes; a drag moves them by as much.
  await page.click('[data-midi-tab="notes"]');
  ok("the Notes tab shows the selected notes' values", (await page.locator("#note-values").getAttribute("data-count")) === "2" && (await page.inputValue("#note-velocity")) === "Mixed");
  await page.click("#note-velocity");
  await page.fill("#note-velocity", "64");
  await page.keyboard.press("Enter");
  await sleep(200);
  let vs = (await nn()).filter((n) => c3.includes(n.id)).map((n) => n.v);
  ok("a typed Velocity goes to every selected note", vs.every((v) => v === 64), JSON.stringify(vs));
  await page.keyboard.press("ArrowUp");
  await sleep(700);
  vs = (await nn()).filter((n) => c3.includes(n.id)).map((n) => n.v);
  ok("↑ in the field raises them all by one", vs.every((v) => v === 65), JSON.stringify(vs));
  await page.keyboard.press("Escape");
  await page.click("#note-pitch");
  await page.fill("#note-pitch", "D3");
  await page.keyboard.press("Enter");
  await sleep(200);
  ok("a typed Pitch (D3) moves both notes there", (await nn()).filter((n) => c3.includes(n.id)).every((n) => n.p === 62));
  await page.keyboard.press("Escape");
  // 72: Expand gives the Clip View the tracks' room.
  const h0 = (await page.locator("#bottom").boundingBox()).height;
  await page.click("#detail-expand");
  await sleep(300);
  const h1 = (await page.locator("#bottom").boundingBox()).height;
  ok("Expand makes the Clip View much taller", h1 > h0 * 1.8, `${h0} -> ${h1}`);
  if (SHOTS) await page.screenshot({ path: join(SHOTS, "roll-expanded.png") });
  await page.keyboard.press("Alt+Shift+KeyE");
  await sleep(300);
  ok("Option+Shift+E collapses it again", Math.abs((await page.locator("#bottom").boundingBox()).height - h0) < 2);
}

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
