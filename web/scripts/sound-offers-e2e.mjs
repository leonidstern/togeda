// Sound options in the page (Leo 2026-11-30, "do recs" 1-6 on the sound options page): a clip with sounds to try
// shows "1 of 3" on its name bar and the ‹ name › line with the list in the Clip View; ‹ › and a row play another
// one for this person only (the project doesn't change; heardModel plays the clip with it in), Back plays what was
// there, Keep puts it in as one Undo step at its matched level, and Undo takes it back out.
// (Audio isn't loaded here: the clips' files are made-up hashes. The CLI side is sound-offers-test.mjs.)
//
// Usage, with the page built and served: node scripts/sound-offers-e2e.mjs http://localhost:4173/ [shots dir]
import { randomUUID } from "node:crypto";
import { mkdirSync } from "node:fs";
import { chromium } from "playwright";
const [APP, SHOTS] = process.argv.slice(2);
if (!APP) throw new Error("usage: sound-offers-e2e.mjs <app url> [shots dir]");
let failures = 0;
const ok = (w, c, d = "") => { console.log(`${c ? "ok  " : "FAIL"} ${w}${d ? ` (${d})` : ""}`); if (!c) failures++; };
if (SHOTS) mkdirSync(SHOTS, { recursive: true });
const browser = await chromium.launch({ args: ["--mute-audio", "--autoplay-policy=no-user-gesture-required"] });
const id = randomUUID();
const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 });
await ctx.addInitScript(([pid]) => { if (sessionStorage.getItem("seeded")) return; sessionStorage.setItem("seeded", "1");
  localStorage.setItem("togeda.localProjects", JSON.stringify([{ id: pid, name: "Sounds", at: Date.now() }])); }, [id]);
const page = await ctx.newPage();
page.on("pageerror", (e) => { failures++; console.log("page error:", e.message); });
await page.goto(`${APP}p/${id}?dev_user=anna`);
await page.waitForFunction(() => window.__arrange?.model?.masterId?.() && window.__arrange.engine.ready, undefined, { timeout: 30000 });

const clipId = await page.evaluate(() => {
  const { model } = window.__arrange, bar = model.ticksPerBarAt(0);
  const h = (c) => c.repeat(64), t = model.addTrack("Hats");
  const c = model.addClip({ track: t, tick: bar * 2, blob: h("a"), frames: 48000 * 4, name: "Hat Loop" }, false);
  model.setClipOffers(c, [
    { id: "orig", name: "Original", by: "", at: 1, b: h("a"), o: 0, wb: null, ch: null, wm: [], db: 0 },
    { id: "o2", name: "Shaker 16ths", by: "Claude", at: 1, why: "softer top, same groove", b: h("b"), o: 0, wb: null, ch: null, db: 4.5 },
    { id: "o3", name: "Closed Hat Tight", by: "Claude", at: 1, why: "drier, shorter tail", credit: "Freesound: Tight Hat by sam, CC0", b: h("c"), o: 0, wb: null, ch: null, db: -2 },
  ], false);
  model.doc.commit();
  return c;
});
await page.evaluate((c) => { const a = window.__arrange; a.browse.selectClips([c]); a.act.setDetail("clip"); }, clipId);
const line = await page.waitForSelector("[data-offers]", { timeout: 5000 }).then(() => true, () => false);
ok("the Clip View shows the sound line for a clip with sounds to try", line);
const read = async () => { await page.waitForTimeout(150); return page.evaluate((c) => {
  const a = window.__arrange, clip = a.model.clipById(c);
  return {
    name: document.querySelector("[data-offer-name]")?.textContent, count: document.querySelector("[data-offer-count]")?.textContent,
    rows: [...document.querySelectorAll("[data-offer]")].map((r) => r.textContent), keep: !!document.querySelector("[data-offer-keep]"),
    blob: clip.blob, gain: clip.gainDb, on: clip.offerOn ?? null, tried: a.st.tryOffer?.id ?? null,
    bar: a.scene().clips.find((x) => x.clipId === c)?.offers ?? null,
  };
}, clipId); };
let r = await read();
ok("it names what plays and counts", r.name === "Original" && r.count === "1 of 3", `${r.name}, ${r.count}`);
ok("the list has every sound with its why and credit", r.rows.length === 3 && /softer top/.test(r.rows[1]) && /Freesound/.test(r.rows[2]), r.rows.join(" | "));
ok("the clip's name bar says 1 of 3", r.bar === "1 of 3", r.bar);
if (SHOTS) await page.locator("[data-offers]").screenshot({ path: `${SHOTS}/clip-offers-kept.png` });

await page.click('button[aria-label="Next sound"]');
r = await read();
ok("› plays the next sound for me only", r.tried === "o2" && r.name === "Shaker 16ths" && r.count === "2 of 3" && r.keep, `${r.tried} ${r.count}`);
ok("the project didn't change", r.blob === "a".repeat(64) && r.gain === 0 && r.on === "orig");
ok("the name bar says it's being tried", r.bar === "2 of 3 (trying)", r.bar);
const heard = await page.evaluate((c) => {
  return window.__arrange.heardModel().clipById(c).blob;
}, clipId);
ok("what I hear has it in", heard === "b".repeat(64), heard.slice(0, 12));
if (SHOTS) await page.locator("[data-offers]").screenshot({ path: `${SHOTS}/clip-offers.png` }); // the guide's docs/guide/images/clip-offers.png

await page.click("[data-offer-back]");
r = await read();
ok("Back plays what was there", r.tried === null && r.name === "Original" && !r.keep);

await page.click('[data-offer="o3"]');
await page.click("[data-offer-keep]");
r = await read();
ok("a row tries it, Keep puts it in at its matched level", r.blob === "c".repeat(64) && r.gain === -2 && r.on === "o3" && r.tried === null, `${r.blob.slice(0, 4)} ${r.gain} dB`);
ok("the line and name bar follow", r.name === "Closed Hat Tight" && r.count === "3 of 3" && r.bar === "3 of 3");
if (SHOTS) await page.screenshot({ path: `${SHOTS}/clip-offers-page.png` });

await page.evaluate(() => window.__arrange.undo.undo());
r = await read();
ok("Undo takes it back out", r.blob === "a".repeat(64) && r.gain === 0 && r.name === "Original", `${r.blob.slice(0, 4)} ${r.gain} dB ${r.name}`);

await browser.close();
console.log(failures ? `\n${failures} failed` : "\nall passed");
process.exit(failures ? 1 : 0);
