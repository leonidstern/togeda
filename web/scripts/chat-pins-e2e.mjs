// Chat and pins (Leo 2026-11-30, "do recs" 1-5 of the chat page): the Comments panel opens on Chat, where an agent's
// runs from a terminal are one entry (what changed, a link to the pin it left, Revert All and Keep All) and Send
// posts a comment on the whole project; an edit that changed clips is a pin on its track whose card opens in place;
// the Pins tab counts and lists the pins.
//
// Usage, with the page built and served: node scripts/chat-pins-e2e.mjs http://localhost:4173/ [shots dir]
import { randomUUID } from "node:crypto";
import { chromium } from "playwright";
const [APP, SHOTS] = process.argv.slice(2);
if (!APP) throw new Error("usage: chat-pins-e2e.mjs <app url> [shots dir]");
let failures = 0;
const ok = (w, c, d = "") => { console.log(`${c ? "ok  " : "FAIL"} ${w}${d ? ` (${d})` : ""}`); if (!c) failures++; };
const until = async (page, f, arg, ms = 10_000) => { try { await page.waitForFunction(f, arg, { timeout: ms }); return true; } catch { return false; } };
const browser = await chromium.launch({ args: ["--mute-audio", "--autoplay-policy=no-user-gesture-required"] });
const id = randomUUID();
const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: SHOTS ? 2 : 1 });
await ctx.addInitScript(([pid]) => { if (sessionStorage.getItem("seeded")) return; sessionStorage.setItem("seeded", "1");
  localStorage.setItem("togeda.localProjects", JSON.stringify([{ id: pid, name: "Chat", at: Date.now() }])); }, [id]);
const page = await ctx.newPage();
page.on("pageerror", (e) => console.log("page error:", e.message));
await page.goto(`${APP}p/${id}?dev_user=anna`);
await page.waitForFunction(() => window.__arrange?.model?.masterId?.() && window.__arrange.engine.ready, undefined, { timeout: 30000 });
const tracks = await page.evaluate(() => {
  const { model } = window.__arrange, bar = model.ticksPerBarAt(0);
  const pad = model.addMidiTrack("Pad"), lead = model.addMidiTrack("Lead");
  model.addMidiClip({ track: pad, tick: 0, ticks: bar * 8, name: "Pad", notes: [{ p: 60, t: 0, d: bar, v: 100 }] });
  model.doc.commit();
  return { pad, lead };
});
/** One run of Claude's from a terminal, as the app brings it in from the project's folder. */
const run = (kind) => page.evaluate(async ([k, t]) => {
  const { model } = window.__arrange, D = model.doc.constructor, M = model.constructor, bar = model.ticksPerBarAt(0);
  const d = new D(); d.import(model.doc.export({ mode: "snapshot" })); d.setPeerId(4321n);
  const m = new M(d, "agent");
  const off = d.subscribePreCommit((e) => e.modifier.setMessage(k === "track" ? "Claude: track add Tick v2 --midi" : k === "clip" ? "Claude: midi Lead --at 5" : "Claude: mix Pad --volume -6"));
  if (k === "track") { const nt = m.addMidiTrack("Tick v2"); m.addMidiClip({ track: nt, tick: 0, ticks: bar * 8, name: "Tick", notes: [{ p: 72, t: 0, d: bar / 2, v: 100 }] }); }
  else if (k === "clip") m.addMidiClip({ track: t.lead, tick: bar * 4, ticks: bar * 4, name: "Lead", notes: [{ p: 72, t: 0, d: bar / 2, v: 100 }] });
  else m.setTrack(t.pad, { volumeDb: -6 });
  d.commit(); off();
  return window.__arrange.folderEdit(new Uint8Array(d.export({ mode: "snapshot" })));
}, [kind, tracks]);
ok("two runs come in", (await run("clip")) && (await run("fader")));
await page.evaluate(() => { const c = window.__arrange.collab(); if (c.panel !== "comments") c.togglePanel("comments"); });
ok("the panel opens on Chat", await until(page, () => document.querySelector("#comments-tab-chat")?.getAttribute("aria-pressed") === "true"));
ok("the runs are one entry", await until(page, () => document.querySelectorAll("[data-agent-runs]").length === 1));
const entry = await page.textContent("[data-agent-runs]").catch(() => "");
ok("…saying what changed on each track", /New MIDI clip on Lead at bar 5/.test(entry) && /Pad volume −6 dB/.test(entry) && /2 runs/.test(entry), entry.slice(0, 160));
ok("…with Revert All and Keep All", !!(await page.$("[data-agent-runs] [data-agent-revert]")) && /Revert All/.test(entry) && /Keep All/.test(entry));
ok("the clip edit left one pin, on its track", (await page.$$("[data-lane-pin]")).length === 1);
ok("the Pins tab counts it", (await page.textContent("#comments-tab-pins")) === "Pins · 1");
const link = await page.textContent("[data-pin-link]").catch(() => "");
ok("the entry links to it", /Lead, bars 5–8 ›/.test(link), link);
await page.click("[data-pin-link]");
ok("the link opens its card beside the pin", await until(page, () => !!document.querySelector("#pin-card [data-agent-revert]")));
ok("…and the card leads back to the Chat", /Claude's edits in the Chat/.test(await page.textContent("#pin-card")));
if (SHOTS) await page.screenshot({ path: `${SHOTS}/chat-pins.png` });
await page.click("#pin-card [data-close-pin]");
ok("Close puts the card away", await until(page, () => !document.querySelector("#pin-card")));

await page.fill("#chat-body", "Love the new lead");
await page.click("[data-chat-send]");
ok("Send posts to the whole project", await until(page, () => window.__arrange.collab().threads().some((t) => t.anchor.k === "song" && t.body === "Love the new lead")));
ok("…and it shows as the newest message, on the right", await until(page, () => { const l = [...document.querySelectorAll("#chat-list [data-chat-msg]")].at(-1);
  return !!l && /Love the new lead/.test(l.textContent) && l.hasAttribute("data-mine") && !l.querySelector("[data-answered]"); }));
// The agent answers it (as `togeda reply` does): its own message under it, quoting what it answers, and yours ticked.
await page.evaluate(async () => {
  const c = window.__arrange.collab(), t = c.threads().find((x) => x.body === "Love the new lead"), me = c.myId;
  c.myId = () => "agent:claude";
  try { await c.reply(t.id, "Thanks! I can brighten it a little more if you like."); } finally { c.myId = me; }
});
ok("an answer is its own message, quoting what it answers", await until(page, () => { const l = [...document.querySelectorAll("#chat-list [data-chat-msg]")].at(-1);
  return !!l && !l.hasAttribute("data-mine") && /Claude/.test(l.textContent) && /brighten/.test(l.textContent) && /Love the new lead/.test(l.querySelector(".quote")?.textContent ?? ""); }));
if (SHOTS) await page.locator("#panel").screenshot({ path: `${SHOTS}/chat-answer.png` });
ok("…and yours is ticked as answered", await until(page, () => [...document.querySelectorAll("#chat-list [data-mine]")].some((m) => /Love the new lead/.test(m.textContent) && !!m.querySelector("[data-answered]"))));
ok("…and the box answers the agent while its answer is the newest", await page.evaluate(() => window.__arrange.collab().chatAnswering()?.body === "Love the new lead"));
ok("…not as a pin", (await page.$$("[data-lane-pin], #pins [data-thread]")).length === 1);
if (SHOTS) await page.locator("#panel").screenshot({ path: `${SHOTS}/chat-panel.png` });

await page.click("#comments-tab-pins");
ok("Pins lists the pin", await until(page, () => document.querySelectorAll("#panel [data-open-thread]").length === 1));
await page.click("#comments-tab-chat");
await page.click("[data-agent-runs] [data-agent-revert]");
ok("Revert All takes back both runs", await until(page, (t) => { const m = window.__arrange.model; return m.track(t.pad).volumeDb === 0 && !m.clips().some((c) => c.span.t === t.lead); }, tracks));
ok("…and the entry and the pin go", await until(page, () => !document.querySelector("[data-agent-runs]") && !document.querySelector("[data-lane-pin]")));
// A track the agent adds is new as a whole: its clips keep their own color, no tint over them (Leo, "why its all green").
ok("a track the agent adds comes in", await run("track"));
ok("…with no agent tint over its clips", await until(page, () => window.__arrange.model.tracks().some((t) => t.name === "Tick v2") && !(window.__arrange.scene().tints ?? []).length),
  JSON.stringify(await page.evaluate(() => window.__arrange.scene().tints)));
await browser.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
