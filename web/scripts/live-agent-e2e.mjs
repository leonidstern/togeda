// Live agent edits (Leo 2026-11-28, "do recs" on live agent edits 0-3), in headless Chromium with the sound
// muted: a project on this computer plays while an agent's edit to its folder file comes in (the window's path,
// main.tsx folderEdits, with the file's bytes handed in as the app would read them):
//
// - playback never stops; only the agent's new changes are imported (no reload);
// - a fader edit is heard from the next bar line (the engine gets it there, not before), a tempo edit from the
//   next section's start, and the info bar names it ("Claude: Bass −6 dB, from bar 3");
// - Before / After on the agent's thread flips what the engine plays while it keeps playing;
// - a corrupt file and another project's file leave the song as it is;
// - a .togeda opened as a new project carries its whole history; a corrupt one opens nothing.
//
// Usage, with the page built and served (local-tests.sh, or `pnpm build && pnpm preview`):
//   node scripts/live-agent-e2e.mjs http://localhost:4173/
import { randomUUID } from "node:crypto";
import { chromium } from "playwright";

const APP = process.argv[2];
if (!APP) throw new Error("usage: live-agent-e2e.mjs <app url>");
let failures = 0;
const ok = (what, cond, detail = "") => { console.log(`${cond ? "ok  " : "FAIL"} ${what}${detail ? ` (${detail})` : ""}`); if (!cond) failures++; };
const until = async (page, f, arg, ms = 30_000) => { try { await page.waitForFunction(f, arg, { timeout: ms }); return true; } catch { return false; } };

// Muted: nothing plays through the speakers.
const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required", "--mute-audio"] });
try {
  const id = randomUUID();
  const ctx = await browser.newContext();
  await ctx.addInitScript(([pid]) => {
    if (sessionStorage.getItem("seeded")) return;
    sessionStorage.setItem("seeded", "1");
    localStorage.setItem("togeda.localProjects", JSON.stringify([{ id: pid, name: "Live Song", at: Date.now() }]));
  }, [id]);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => console.log("page error:", e.message));
  await page.goto(`${APP}p/${id}?dev_user=anna`);
  ok("the project opens", await until(page, () => window.__arrange?.model?.masterId?.() && window.__arrange.engine.ready));

  // A Bass playing a note every beat for 64 bars at 120 BPM (2 s a bar), a section every 4 bars.
  const bass = await page.evaluate(() => {
    const { model } = window.__arrange, bar = model.ticksPerBarAt(0), beat = bar / 4;
    const t = model.addMidiTrack("Bass");
    model.addMidiClip({ track: t, tick: 0, ticks: bar * 64, name: "Bass", notes: Array.from({ length: 256 }, (_, i) => ({ p: 40, t: i * beat * 0.5, d: beat * 0.4, v: 100 })) });
    for (let i = 1; i < 16; i++) model.addMarker(bar * 4 * i, `Section ${i + 1}`);
    model.doc.commit();
    // Every snapshot the engine gets: where it was and the Bass fader and tempo in it.
    const { engine } = window.__arrange, sync = engine.sync.bind(engine);
    window.__heard = [];
    engine.sync = (m, ...rest) => { window.__heard.push({ at: m.framesToTicks(engine.position()), frame: engine.position(), vol: m.track(t)?.volumeDb, bpm: m.bpm(), playing: engine.playing() }); return sync(m, ...rest); };
    return t;
  });
  const BAR = await page.evaluate(() => window.__arrange.model.ticksPerBarAt(0));

  /** The open project as an agent's copy of its file with one run on it: the bytes of its .togeda. */
  const agentFile = (run) => page.evaluate(([b, r]) => {
    const { model } = window.__arrange, D = model.doc.constructor, M = model.constructor;
    const d = new D(); d.import(model.doc.export({ mode: "snapshot" })); d.setPeerId(BigInt(4000 + Math.floor(Math.random() * 1000)));
    const m = new M(d, "agent");
    d.setNextCommitMessage(r === "fader" ? "Claude: mix Bass --volume -6" : "Claude: tempo 100");
    if (r === "fader") m.setTrack(b, { volumeDb: -6 }); else m.setTempo(100);
    d.commit();
    return [...d.export({ mode: "snapshot" })];
  }, [bass, run]);
  const bring = (bytes) => page.evaluate((b) => { window.__brought = window.__arrange.folderEdit(new Uint8Array(b)); }, bytes);
  const playingAll = () => page.evaluate(() => window.__heard.every((h) => h.playing) && window.__arrange.engine.playing());

  // 1 and 2: a fader edit while playing comes in at the next bar line, without stopping.
  await page.evaluate(() => { window.__arrange.locate(0); window.__arrange.play(); });
  ok("it plays", await until(page, () => window.__arrange.engine.playing() && window.__arrange.engine.position() > 4800, undefined, 15_000));
  await until(page, (bar) => { const a = window.__arrange; return a.model.framesToTicks(a.engine.position()) > bar * 1.25; }, BAR);
  const authors = () => page.evaluate(() => [...window.__arrange.model.doc.oplogVersion().toJSON().keys()]);
  const had = await authors();
  await page.evaluate(() => { window.__heard.length = 0; });
  await bring(await agentFile("fader"));
  // (A version is saved first: with no server to send it to that takes a few seconds here.)
  const said = await until(page, () => /Claude: Bass −6 dB, from bar \d+/.test(document.querySelector("#info-text")?.textContent ?? ""), undefined, 20_000);
  ok("the info bar says what comes and from where", said, await page.evaluate(() => document.querySelector("#info-text")?.textContent));
  ok("the edit comes in", await page.evaluate(async () => (await window.__brought) === true));
  const landed = await page.evaluate(() => window.__arrange.lastLanded());
  await until(page, () => window.__heard.some((h) => h.vol === -6), undefined, 3000);
  const first = await page.evaluate(() => window.__heard.find((h) => h.vol === -6));
  const nextBar = Math.ceil((landed?.queued ?? 0) / BAR) * BAR;
  ok("…at the next bar line", landed && landed.tick === nextBar, `queued at ${(landed?.queued / BAR + 1).toFixed(2)}, lands at bar ${landed?.bar}`);
  ok("the engine hears it from that bar, not before", first && first.at >= nextBar && first.at < nextBar + BAR / 4,
    first ? `first heard at bar ${(first.at / BAR + 1).toFixed(3)}` : "never");
  ok("only before it the old level", await page.evaluate(([b, nb]) => window.__heard.filter((h) => h.at < nb).every((h) => h.vol === 0), [bass, nextBar]));
  ok("playback never stopped", await playingAll());
  const now = await authors();
  ok("only the agent's new changes came in (its one run; nothing reloaded)", now.length === had.length + 1 && had.every((x) => now.includes(x)), `${had.length} → ${now.length} authors`);

  // 3: Before / After on the agent's thread flips what's heard while playing.
  await page.evaluate(() => { const c = window.__arrange.collab(); if (c.panel !== "comments") c.togglePanel("comments"); });
  const thread = await until(page, () => !!document.querySelector('[data-agent-hear="before"]'), undefined, 10_000);
  ok("the agent's edit is a thread with Before / After", thread);
  if (thread) {
    await page.evaluate(() => { window.__heard.length = 0; });
    await page.click('[data-agent-hear="before"]');
    ok("Before plays the project without it", await until(page, (b) => window.__heard.some((h) => h.vol === 0), bass, 3000));
    await page.evaluate(() => { window.__heard.length = 0; });
    await page.click('[data-agent-hear="after"]');
    ok("After plays it again", await until(page, (b) => window.__heard.some((h) => h.vol === -6), bass, 3000));
    ok("…both while playing, the project unchanged", await playingAll() && (await page.evaluate((b) => window.__arrange.model.track(b).volumeDb, bass)) === -6);
  }

  // A tempo edit waits for the next section's start (every 4 bars here), not the next bar.
  await page.evaluate(() => { window.__heard.length = 0; });
  await bring(await agentFile("tempo"));
  ok("a tempo edit comes in", await page.evaluate(async () => (await window.__brought) === true));
  const t = await page.evaluate(() => window.__arrange.lastLanded());
  await until(page, () => window.__heard.some((h) => h.bpm === 100), undefined, 3000);
  const firstT = await page.evaluate(() => window.__heard.find((h) => h.bpm === 100));
  const section = Math.floor((t?.queued ?? 0) / (BAR * 4) + 1) * BAR * 4;
  // In frames: the new tempo moves every bar, so its ticks can't say where it came in. The section's frame at 120 BPM.
  const sectionFrame = section * (48000 * 60) / (120 * (BAR / 4));
  ok("…at the next section's start", t?.tick === section && (t.bar - 1) % 4 === 0 && !!firstT && firstT.frame >= sectionFrame - 1,
    `queued at ${(t?.queued / BAR + 1).toFixed(2)}, lands at bar ${t?.bar}, heard ${firstT ? `${firstT.frame - sectionFrame} frames after it` : "never"}`);
  ok("playback never stopped", await playingAll());

  // A corrupt or foreign file leaves the song as it is.
  const before = await page.evaluate(() => ({ tracks: window.__arrange.model.tracks().map((t) => t.name).join(","), bpm: window.__arrange.model.bpm() }));
  await bring([0x50, 0x4b, 3, 4, 1, 2, 3]);
  ok("a corrupt file isn't taken", (await page.evaluate(async () => await window.__brought)) === false);
  await bring([1, 2, 3, 4, 5, 6, 7, 8]);
  ok("…nor one that isn't a project", (await page.evaluate(async () => await window.__brought)) === false);
  const foreign = await page.evaluate(() => {
    const { model } = window.__arrange, D = model.doc.constructor, M = model.constructor;
    const d = new D(); const m = new M(d, "agent");
    d.setNextCommitMessage("Claude: new Other"); d.getMap("meta").set("bpm", 120); m.addTrack("Audio 1"); d.commit();
    return [...d.export({ mode: "snapshot" })];
  });
  await bring(foreign);
  ok("another project's file isn't merged in", (await page.evaluate(async () => await window.__brought)) === false);
  const after = await page.evaluate(() => ({ tracks: window.__arrange.model.tracks().map((t) => t.name).join(","), bpm: window.__arrange.model.bpm() }));
  ok("the song is as it was", after.tracks === before.tracks && after.bpm === before.bpm, `${after.tracks} at ${after.bpm} BPM`);
  ok("playback never stopped", await playingAll());
  await page.evaluate(() => window.__arrange.stop());

  // Stopped: an edit comes in at once.
  await page.evaluate(() => { window.__heard.length = 0; });
  const quick = Date.now();
  await bring(await agentFile("fader"));
  ok("stopped, it comes in at once", (await page.evaluate(async () => await window.__brought)) === true && Date.now() - quick < 3000);

  // 0: a .togeda opened as a new project carries its whole history; a corrupt one opens nothing.
  const file = await page.evaluate(async () => [...await window.__arrange.songFileBytes()]);
  const count = () => page.evaluate(() => JSON.parse(localStorage.getItem("togeda.localProjects")).length);
  const n0 = await count();
  const failed = await page.evaluate(async () => { try { await window.__arrange.openAsNew(new Uint8Array([0x50, 0x4b, 3, 4, 9, 9]), "Broken"); return false; } catch { return true; } });
  ok("a .togeda that can't be read fails loudly and lists nothing", failed && (await count()) === n0);
  await Promise.all([page.waitForURL((u) => !u.pathname.includes(id), { timeout: 20_000 }), page.evaluate((b) => window.__arrange.openAsNew(new Uint8Array(b), "Copied"), file)]);
  ok("a .togeda opens as a new project", await until(page, () => window.__arrange?.model?.masterId?.()));
  const copy = await page.evaluate(() => ({ tracks: window.__arrange.model.tracks().map((t) => t.name).join(","), bpm: window.__arrange.model.bpm(), roots: [...window.__arrange.model.doc.getAllChanges().values()].flat().filter((c) => !c.deps.length).length }));
  ok("…with its whole history", copy.tracks === after.tracks && copy.bpm === after.bpm && copy.roots === 1, `${copy.tracks} at ${copy.bpm} BPM, ${copy.roots} start`);
  ok("…marked as opened from a file", await page.evaluate(() => JSON.parse(localStorage.getItem("togeda.localProjects")).some((p) => p.seeded && p.name === "Live Song")));
} catch (e) {
  ok(`threw: ${e.message}`, false);
} finally {
  await browser.close();
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
