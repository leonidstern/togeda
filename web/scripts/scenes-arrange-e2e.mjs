// Scenes in the arrangement (Leo 2026-11-28, Bitwig/Logic style): the clip
// launcher, once shown (View › Show Clip Launcher; hidden by default since
// 2026-11-30), sits between the track headers and the timeline on the same rows;
// launching a scene plays its MIDI clips over the arrangement, greys those
// tracks' clips and lights Back to Arrangement; a scene or a cell dragged onto
// the timeline becomes arrangement clips with the same notes. Run on a copy
// of a real score: agents post variant scenes, you audition and keep one.
// It reads only the score's song (SCORE, default ~/Music/Togeda/labit demo
// score) and works on a new project made from it, so the file is never written.
// Usage: RELAY_BIN=services/target/debug/relay [SCORE=<.togeda>] \
//        node web/scripts/scenes-arrange-e2e.mjs http://localhost:4173/ [screenshot dir]
import { spawn, execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { existsSync, mkdirSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs";
const APP = process.argv[2], SHOTS = process.argv[3];
const FILE = process.env.SCORE ?? join(homedir(), "Music/Togeda/labit demo score/labit demo score.togeda");
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... [SCORE=<.togeda>] scenes-arrange-e2e.mjs <app url> [screenshot dir]");
if (!existsSync(FILE)) { console.log(`SKIP no score at ${FILE} (set SCORE)`); process.exit(0); }
if (SHOTS) mkdirSync(SHOTS, { recursive: true });
const PORT = process.env.RELAY_PORT ?? "8131";
let failed = 0;
const ok = (name, cond, detail = "") => { if (!cond) failed++; console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await sleep(1000);

// The score's history, as the window would open it (openFile.ts seed).
const song = [...execFileSync("unzip", ["-p", FILE, "song.loro"], { maxBuffer: 1 << 28 })];
const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const page = await (await browser.newContext({ viewport: { width: 1600, height: 900 }, deviceScaleFactor: SHOTS ? 2 : 1 })).newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
const project = randomUUID();
await page.goto(`${APP}engine/daw_engine.js`);
await page.evaluate(async ({ store, bytes }) => {
  const db = await new Promise((ok, err) => {
    const r = indexedDB.open(store, 1);
    r.onupgradeneeded = () => { r.result.createObjectStore("kv"); r.result.createObjectStore("log", { autoIncrement: true }); };
    r.onsuccess = () => ok(r.result); r.onerror = () => err(r.error);
  });
  const tx = db.transaction("kv", "readwrite");
  tx.objectStore("kv").put(new Uint8Array(bytes), "snap");
  await new Promise((ok) => { tx.oncomplete = ok; });
  db.close();
  localStorage.clear();
}, { store: `daw-${project}`, bytes: song });
await page.goto(`${APP}arrange.html?project=${project}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved" && __arrange.model.tracks().length > 1, null, { timeout: 30000 });
const shot = async (name) => { if (SHOTS) await page.screenshot({ path: join(SHOTS, name) }); };

const info = await page.evaluate(() => {
  const m = __arrange.model;
  return { tracks: m.tracks().map((t) => ({ id: t.id, name: t.name, midi: !!t.midi, clips: m.clips().filter((c) => c.span.t === t.id && c.notes).length })), bar: m.ticksPerBar() };
});
const midi = info.tracks.filter((t) => t.midi && t.clips);
ok("the score opened with its MIDI tracks", midi.length >= 2, info.tracks.map((t) => `${t.name}${t.midi ? "*" : ""}:${t.clips}`).join(" "));
ok("no clip launcher while there are no scenes", !(await page.$("#launcher")));

// An agent's variants: the score's sections as scenes, then a variant up a fifth and a sparse one.
const made = await page.evaluate(() => {
  const s = __arrange.session.data, m = __arrange.model;
  const n = s.fromSections();
  const first = s.scenes()[0];
  for (const [name, f] of [["Up a fifth", (x) => ({ ...x, p: Math.min(127, x.p + 7) })], ["Sparse", (x, i) => (i % 2 ? null : x)]]) {
    const sc = s.addScene(name);
    for (const c of s.sceneClips(first.id)) {
      const fpt = m.midiFramesPerTick();
      if (!c.notes) continue;
      s.addMidiClip({ track: c.track, scene: sc, ticks: c.n / fpt, name: `${c.name} ${name}`, len: c.len,
        notes: c.notes.map((x, i) => f({ ...x, t: x.t - c.o / fpt }, i)).filter(Boolean) });
    }
  }
  __arrange.act.invalidate();
  return { n, scenes: s.scenes().map((x) => x.name), clips: s.clips().filter((c) => c.notes).length };
});
ok("scenes made from the score's sections hold its MIDI clips", made.n >= 1 && made.clips >= midi.length * 3, JSON.stringify(made));
// Session View stays in Session View (Leo 2026-11-30): the launcher shows only after View › Show Clip Launcher.
await sleep(500);
ok("no clip launcher in the arrangement until you ask for it", !(await page.$("#launcher")));
await page.evaluate(() => { __arrange.st.launcher = true; __arrange.act.setView("session"); __arrange.act.setView("arrange"); });
await page.waitForSelector("#launcher");
const heads = await page.$$eval("#launcher-heads [data-launch-scene]", (els) => els.length);
ok("the clip launcher shows beside the timeline, a column per scene", heads === made.scenes.length, `${heads}`);

// Same rows as the headers.
const t0 = midi[0];
const align = await page.evaluate((t) => {
  const h = document.querySelector(`#header-rows [data-track="${t}"]`)?.getBoundingClientRect();
  const c = document.querySelector(`#launcher [data-launch-cell^="${t}/"]`)?.getBoundingClientRect();
  const tl = document.querySelector("#timeline").getBoundingClientRect(), l = document.querySelector("#launcher").getBoundingClientRect();
  return { h: h && [h.top, h.bottom], c: c && [c.top, c.bottom], between: l.left >= document.querySelector("#headers").getBoundingClientRect().right - 1 && l.right <= tl.left + 1 };
}, t0.id);
ok("its cells are small strips at the top of the tracks' rows", !!align.h && !!align.c && Math.abs(align.h[0] - align.c[0]) <= 3 && align.c[1] - align.c[0] <= 21, JSON.stringify(align));
ok("between the headers and the timeline", align.between);
ok("no notes drawn in the cells", (await page.$$("#launcher svg[data-notes]")).length === 0);
await shot("1-launcher.png");

// Launch the variant: its tracks go off the arrangement, their clips grey, Back to Arrangement shows.
const variant = made.scenes.indexOf("Up a fifth");
const sceneIds = await page.evaluate(() => __arrange.session.data.scenes().map((x) => x.id));
await page.evaluate(() => { __arrange.act.locate(0); });
await page.click(`[data-launch-scene-play="${sceneIds[variant]}"]`);
await page.waitForFunction(() => __arrange.engine.playing(), null, { timeout: 5000 });
await sleep(1500);
const over = await page.evaluate((ids) => ({ over: ids.map((t) => __arrange.session.overridden(t)),
  grey: __arrange.scene().clips.filter((c) => ids.includes(__arrange.rows()[c.row]?.trackId)).every((c) => c.muted),
  back: !!document.querySelector("[data-back-to-arrangement]"),
  lit: document.querySelectorAll('#launcher [data-state="playing"]').length }), midi.map((t) => t.id));
ok("launching a scene takes its tracks off the arrangement", over.over.every(Boolean), JSON.stringify(over.over));
ok("their arrangement clips grey out", over.grey);
ok("Back to Arrangement shows", over.back);
ok("the playing cells light up", over.lit >= midi.length, `${over.lit}`);
await shot("2-scene-playing.png");
await page.click("[data-back-to-arrangement]");
await sleep(400);
ok("Back to Arrangement puts the arrangement back", await page.evaluate((ids) => ids.every((t) => !__arrange.session.overridden(t)), midi.map((t) => t.id)));
await page.evaluate(() => __arrange.act.stop());

// A launched MIDI clip sounds (a MIDI track with no instrument: the engine's test tone), past the score's end.
const probe = await page.evaluate(() => {
  const m = __arrange.model, s = __arrange.session.data;
  const t = m.addMidiTrack("Probe");
  const sc = s.scenes()[0].id;
  s.addMidiClip({ track: t, scene: sc, ticks: m.ticksPerBar(), name: "Probe", notes: [{ p: 69, t: 0, d: m.ticksPerBar(), v: 120 }] });
  __arrange.act.invalidate();
  return { t, sc, end: m.songEndTick() };
});
await sleep(300);
await page.evaluate((p) => { __arrange.act.locate(p.end + 8 * 3840); __arrange.session.launch(p.t, p.sc); }, probe);
await sleep(300);
const peak = await page.evaluate(async () => { let m = 0; const end = performance.now() + 1200; while (performance.now() < end) { m = Math.max(m, __arrange.engine.peak(null)); await new Promise((r) => setTimeout(r, 5)); } return m; });
ok("a launched MIDI clip plays its notes", peak > 0.05, peak.toFixed(3));
await page.evaluate(() => { __arrange.session.backToArrangement(); __arrange.act.stop(); });
await page.evaluate((t) => { __arrange.model.deleteTrack?.(t); __arrange.act.invalidate(); }, probe.t);

// Drag the sparse scene onto the timeline after the score's end.
const dropAt = async (from, track, tick) => {
  const box = await page.evaluate(({ track, tick }) => {
    const r = __arrange.rows().find((x) => x.kind === "track" && x.trackId === track);
    const tl = document.querySelector("#timeline").getBoundingClientRect();
    const st = __arrange.st;
    return { x: tl.left + (tick - st.scrollTick) * st.pxPerTick, y: tl.top + 56 + r.y - st.scrollY + r.h / 2 };
  }, { track, tick });
  const src = await page.locator(from).boundingBox();
  await page.mouse.move(src.x + src.width / 2, src.y + src.height / 2);
  await page.dragAndDrop(from, "#canvas", { targetPosition: { x: box.x - (await page.locator("#canvas").boundingBox()).x, y: box.y - (await page.locator("#canvas").boundingBox()).y } });
  await sleep(500);
};
const sparse = sceneIds[made.scenes.indexOf("Sparse")];
const tickPx = await page.evaluate(() => [__arrange.st.scrollTick, __arrange.st.pxPerTick]);
ok("test reads the view", Number.isFinite(tickPx[0]) && tickPx[1] > 0, JSON.stringify(tickPx));
const target = await page.evaluate(() => { const m = __arrange.model, st = __arrange.st, w = document.querySelector("#timeline").clientWidth;
  return Math.round((st.scrollTick + (w * 0.6) / st.pxPerTick) / m.ticksPerBar()) * m.ticksPerBar(); });
const before = await page.evaluate(() => __arrange.model.clips().length);
await dropAt(`[data-launch-scene="${sparse}"]`, t0.id, target);
const placed = await page.evaluate(({ scene, before }) => {
  const m = __arrange.model, s = __arrange.session.data;
  const want = s.sceneClips(scene);
  const sel = __arrange.st.selection.map((k) => m.clipById(k)).filter(Boolean);
  return { n: m.clips().length - before, sel: sel.map((c) => ({ t: c.span.t, s: c.span.s, notes: c.notes?.length ?? 0 })),
    want: want.map((c) => ({ t: c.track, notes: c.notes?.length ?? 0 })) };
}, { scene: sparse, before });
const starts = new Set(placed.sel.map((c) => c.s));
ok("a scene dropped on the timeline: a clip per track, selected", placed.sel.length === placed.want.length && placed.sel.length > 0, JSON.stringify(placed).slice(0, 300));
ok("all at the drop's bar", starts.size === 1 && Math.abs([...starts][0] - target) <= info.bar, `${[...starts]} vs ${target}`);
ok("each on its own track", placed.want.every((w) => placed.sel.some((c) => c.t === w.t)));
await shot("3-scene-dropped.png");
await page.keyboard.press(process.platform === "darwin" ? "Meta+z" : "Control+z");
await sleep(400);
ok("one Undo takes the drop back", await page.evaluate((b) => __arrange.model.clips().length === b, before));

// One cell onto its track.
const cell = await page.evaluate(({ t, sc }) => __arrange.session.data.at(t, sc)?.id, { t: t0.id, sc: sceneIds[variant] });
await dropAt(`[data-launch-cell="${t0.id}/${sceneIds[variant]}"]`, t0.id, target);
const one = await page.evaluate((id) => {
  const m = __arrange.model, c = m.clipById(__arrange.st.selection[0] ?? ""), sc = __arrange.session.data.clips().find((x) => x.id === id);
  return c && { t: c.span.t, len: Math.round(m.lengthTicks(c)), want: sc.len, notes: c.notes?.length ?? 0 };
}, cell);
ok("a cell dropped on its track: one clip, one loop long, with notes", !!one && one.t === t0.id && one.len === one.want && one.notes > 0, JSON.stringify(one));

await browser.close();
console.log(failed ? `\n${failed} failed` : "\nall passed");
process.exit(failed ? 1 : 0);
