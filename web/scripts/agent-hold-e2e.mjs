// New from an agent, quiet until it's done (Leo 2026-11-30, "when adding new mute it maybe until done", "do recs"):
// a track an agent's run adds plays muted for this person, its header says so, and it plays again once the agent
// has sent nothing for 10 s; nothing is saved muted. (A plug-in it adds is bypassed the same way, through the
// plug-in host: not covered here, no Bridge in this test.)
//
// Usage, with the page built and served: node scripts/agent-hold-e2e.mjs http://localhost:4173/ [shots dir]
import { randomUUID } from "node:crypto";
import { chromium } from "playwright";
const [APP, SHOTS] = process.argv.slice(2);
if (!APP) throw new Error("usage: agent-hold-e2e.mjs <app url> [shots dir]");
let failures = 0;
const ok = (w, c, d = "") => { console.log(`${c ? "ok  " : "FAIL"} ${w}${d ? ` (${d})` : ""}`); if (!c) failures++; };
const browser = await chromium.launch({ args: ["--mute-audio", "--autoplay-policy=no-user-gesture-required"] });
const id = randomUUID();
const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 });
await ctx.addInitScript(([pid]) => { if (sessionStorage.getItem("seeded")) return; sessionStorage.setItem("seeded", "1");
  localStorage.setItem("togeda.localProjects", JSON.stringify([{ id: pid, name: "Held", at: Date.now() }])); }, [id]);
const page = await ctx.newPage();
page.on("pageerror", (e) => console.log("page error:", e.message));
await page.goto(`${APP}p/${id}?dev_user=anna`);
await page.waitForFunction(() => window.__arrange?.model?.masterId?.() && window.__arrange.engine.ready, undefined, { timeout: 30000 });
const bytes = await page.evaluate(() => {
  const { model, engine } = window.__arrange, bar = model.ticksPerBarAt(0);
  const t = model.addMidiTrack("Pad"); model.addMidiClip({ track: t, tick: 0, ticks: bar * 8, name: "Pad", notes: [{ p: 60, t: 0, d: bar, v: 100 }] });
  model.doc.commit();
  const sync = engine.sync.bind(engine); window.__heard = [];
  engine.sync = (m, media, local, ...rest) => { window.__heard.push({ at: Date.now(), held: [...(local.held ?? [])].map((x) => m.track(x)?.name) }); return sync(m, media, local, ...rest); };
  const D = model.doc.constructor, M = model.constructor;
  const d = new D(); d.import(model.doc.export({ mode: "snapshot" })); d.setPeerId(4321n);
  const m = new M(d, "agent");
  const off = d.subscribePreCommit((e) => e.modifier.setMessage("Claude: midi-track Tick"));
  const nt = m.addMidiTrack("Tick"); m.addMidiClip({ track: nt, tick: 0, ticks: bar * 8, name: "Tick", notes: [{ p: 72, t: 0, d: bar / 4, v: 100 }] });
  d.commit(); off();
  return [...d.export({ mode: "snapshot" })];
});
const t0 = Date.now();
await page.evaluate((b) => window.__arrange.folderEdit(new Uint8Array(b)), bytes);
const held = await page.waitForFunction(() => window.__heard.some((h) => h.held.includes("Tick")), undefined, { timeout: 15000 }).then(() => true, () => false);
ok("the new track plays muted while the agent works", held);
const chip = await page.waitForSelector("[data-held]", { timeout: 5000 }).then((e) => e.textContent(), () => null);
ok("its header says so", chip === "Muted while Claude works", chip ?? "none");
if (SHOTS) await page.screenshot({ path: `${SHOTS}/agent-hold.png` });
const back = await page.waitForFunction(() => { const l = window.__heard.at(-1); return l && !l.held.length; }, undefined, { timeout: 20000 }).then(() => true, () => false);
ok("and plays again once the agent is done", back, `${((Date.now() - t0) / 1000).toFixed(1)} s after the run came in`);
ok("the chip is gone", !(await page.$("[data-held]")));
ok("nothing was saved as muted", await page.evaluate(() => window.__arrange.model.tracks().every((t) => !t.mute)));
await browser.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
