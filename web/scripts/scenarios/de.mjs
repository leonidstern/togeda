// Podcast and dialog editor scenarios (DE-01 to DE-05), with Togeda's Pro
// Tools key set, on the F8 podcast: Host and Guest mics, 60 s, each with the
// other's bleed at -30 dB, four "um"s and a 6 s flub on the host.

import { at, clips, db2, exp, focusTimeline, habit, importFiles, locate, measure, open, range, sec2tick, select, sleep, tick2sec, until } from "./lib.mjs";
import { readFileSync } from "node:fs";

/** The two mics on two tracks from 0. Returns { host, guest } track ids and the truth. */
async function podcast(env, page) {
  await importFiles(page, ["F8_Host.wav", "F8_Guest.wav"].map(env.fix.path));
  const cs = await clips(page);
  const t = (n) => cs.find((c) => c.name.includes(n))?.t;
  return { host: t("Host"), guest: t("Guest"), f8: env.fix.F8 };
}
/** Presses a key n times on the timeline. */
async function press(page, key, n) {
  await focusTimeline(page);
  for (let i = 0; i < n; i++) { await page.keyboard.press(key); await sleep(60); }
  await sleep(200);
}
/** Parts of the other person's turns on a mic where only bleed should be: away from the turn's edges, the host's ums and the flub. */
function bleedParts(f8, who) {
  const busy = [...f8.ums, f8.flub].map((x) => [x.s - 0.1, x.e + 0.2]), out = [];
  for (const t of f8.turns.filter((x) => x.who !== who)) {
    let a = t.s + 0.2;
    const e = t.e - 0.2;
    for (const [s, z] of busy.filter(([s, z]) => z > a && s < e).sort((x, y) => x[0] - y[0])) { if (s > a + 0.3) out.push([a, s]); a = Math.max(a, z); }
    if (e > a + 0.3) out.push([a, e]);
  }
  return out;
}
/** The loudest RMS (dBFS) of a stem over some parts. */
async function loudest(page, key, parts) {
  let m = -Infinity;
  for (const [a, b] of parts) m = Math.max(m, await measure(page, "rms", key, a, b));
  return m;
}
/** A number field: click, type, Tab (Enter would apply the whole sheet). */
async function field(page, id, v) {
  await page.click(`#${id}`);
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type(String(v));
  await page.keyboard.press("Tab");
  await sleep(150);
}
/** Where a clip ends, in seconds of the song. */
const lastEnd = (page, t) => page.evaluate((t) => { const m = __arrange.model; return Math.max(...m.clips().filter((c) => c.span.t === t && !c.lane).map((c) => m.ticksToFrames(c.span.s + m.lengthTicks(c)))) / m.rate(); }, t);

export const scenarios = [
  {
    id: "DE-01", title: "Strip Silence to remove bleed on a multi-mic podcast", minutes: 4,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      const { host, guest, f8 } = await podcast(env, page);
      const tracks = [host, guest];
      await exp(page, { kind: "stems", mode: "mixing", tracks }, "a");
      const t0 = Date.now();
      await range(page, 0, await sec2tick(page, f8.seconds), tracks);
      await habit(page, r, { key: "Meta+u", app: "Pro Tools", means: "Strip Silence", does: () => page.locator("#strip-panel").count() });
      await page.waitForSelector("#strip-panel");
      // Pro Tools' settings from the brief first: at -45 dB the bleed (about -36 dBFS) still counts as sound.
      for (const [id, v] of [["strip-db", -45], ["strip-silence", 300], ["strip-pre", 50], ["strip-post", 150]]) await field(page, id, v);
      const at45 = await page.locator("#strip-result").innerText();
      r.note(`At -45 dB: ${at45}`);
      // So the editor raises the threshold while watching the preview, as on a real podcast with this much bleed.
      await field(page, "strip-db", -30);
      const at30 = await page.locator("#strip-result").innerText();
      r.note(`At -30 dB: ${at30}`);
      await page.click("#strip-go");
      await until(page, () => !document.querySelector("#strip-panel"), null, 3000);
      if (await page.locator("#strip-panel").count()) await page.click("#strip-close");
      const after = await clips(page);
      r.ok("Strip leaves the talking parts as clips on both mics", after.filter((c) => c.t === host).length >= 5 && after.filter((c) => c.t === guest).length >= 5,
        `${after.filter((c) => c.t === host).length} host clips, ${after.filter((c) => c.t === guest).length} guest clips`);
      // Batch Fades (Cmd+F) on all the new clips: 5 ms in and out.
      await select(page, after.map((c) => c.id));
      await focusTimeline(page);
      await page.keyboard.press("Meta+f");
      await page.waitForSelector("#fades-ok");
      await field(page, "fades-in-ms", 5);
      await field(page, "fades-out-ms", 5);
      await page.click("#fades-ok");
      await page.waitForSelector("#fades-ok", { state: "detached" }).catch(() => {});
      await sleep(300);
      const T = (Date.now() - t0) / 1000;
      const faded = await page.evaluate(() => __arrange.model.clips().filter((c) => !c.lane).map((c) => c.fades ? [c.fades[0], c.fades[1]] : [0, 0]));
      const five = faded.filter(([a, b]) => Math.abs(a - 240) <= 1 && Math.abs(b - 240) <= 1).length;
      r.ok("Cmd+F gives every clip a 5 ms fade in and out", five === faded.length, `${five} of ${faded.length} clips`);
      await exp(page, { kind: "stems", mode: "mixing", tracks }, "b");
      const hb = [await loudest(page, `a:${host}`, bleedParts(f8, 0)), await loudest(page, `b:${host}`, bleedParts(f8, 0))];
      const gb = [await loudest(page, `a:${guest}`, bleedParts(f8, 1)), await loudest(page, `b:${guest}`, bleedParts(f8, 1))];
      r.ok("the guest's bleed in the host mic is gone (below -90 dBFS)", hb[1] < -90, `${db2(hb[0])} -> ${db2(hb[1])} dBFS RMS`);
      r.ok("and the host's bleed in the guest mic", gb[1] < -90, `${db2(gb[0])} -> ${db2(gb[1])} dBFS RMS`);
      // The words stay whole: each host turn's first 50 ms (the Start Pad keeps the attack) and its body.
      const turns = f8.turns.filter((x) => x.who === 0 && x.s > 1.5);
      let worst = 0;
      for (const tn of turns) for (const [a, b] of [[tn.s, tn.s + 0.05], [tn.s + 0.5, tn.e - 0.5]]) worst = Math.max(worst, Math.abs((await measure(page, "rms", `b:${host}`, a, b)) - (await measure(page, "rms", `a:${host}`, a, b))));
      r.ok("the host's words are untouched, attacks included (0.2 dB)", worst <= 0.2, `worst ${db2(worst)} dB`);
      r.note(`Strip Silence and 5 ms fades on 60 s of 2 mics took ${T.toFixed(1)} s and about 8 actions (Pro Tools: about 6, 1 min for a whole episode)`);
      await r.shot(page, "stripped");
    },
  },
  {
    id: "DE-02", title: "Cut \"um\"s and a flub across all mics", minutes: 4,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      const { host, guest, f8 } = await podcast(env, page);
      const tracks = [host, guest];
      const before = [await lastEnd(page, host), await lastEnd(page, guest)];
      await habit(page, r, { key: "F1", app: "Pro Tools", means: "Shuffle mode", does: async () => false });
      r.missing("Shuffle mode and Shuffle lock", "Delete Time on a range closes up the song instead; a plain Delete leaves a gap");
      // Each um and the flub, last first, so the earlier times stay put: a range across both mics, then Delete Time (Cmd+Shift+Delete).
      const cuts = [...f8.ums, f8.flub].sort((a, b) => b.s - a.s);
      const t0 = Date.now();
      for (const c of cuts) {
        await range(page, await sec2tick(page, c.s), await sec2tick(page, c.e), tracks);
        await focusTimeline(page);
        await page.keyboard.press("Meta+Shift+Delete");
        await sleep(250);
      }
      const T = (Date.now() - t0) / 1000;
      const gone = cuts.reduce((a, c) => a + (c.e - c.s), 0);
      const after = [await lastEnd(page, host), await lastEnd(page, guest)];
      const offs = after.map((x, i) => (before[i] - x - gone) * 1000);
      r.ok(`the episode is ${gone.toFixed(1)} s shorter on both mics (±10 ms)`, offs.every((x) => Math.abs(x) <= 10), offs.map((x) => `${x.toFixed(1)} ms`).join(", "));
      // Sync: the two mics are cut at the same places, from the same source frames.
      const pieces = await page.evaluate((ts) => ts.map((t) => __arrange.model.clips().filter((c) => c.span.t === t && !c.lane).map((c) => `${c.span.s}/${c.span.o}/${c.span.n}`).sort().join(",")), tracks);
      r.ok("the mics stay in sync (same cuts, 0 samples)", pieces[0] === pieces[1], `${pieces[0].split(",").length} pieces a mic`);
      // Where the edits are now, in seconds of the shorter song.
      const edits = [...f8.ums, f8.flub].sort((a, b) => a.s - b.s).map((c, i, all) => c.s - all.slice(0, i).reduce((a, x) => a + (x.e - x.s), 0));
      const clicks = async (tag) => { await exp(page, { kind: "stems", mode: "mixing", tracks }, tag); const out = []; for (const at of edits) out.push(Math.max(await measure(page, "click", `${tag}:${host}`, at), await measure(page, "click", `${tag}:${guest}`, at))); return out; };
      const raw = await clicks("d");
      const clicky = raw.filter((x) => x > 2).length;
      r.note(`After Delete Time: ${clicky} of ${edits.length} edits click (jump ratios ${raw.map((x) => x.toFixed(1)).join(", ")})`);
      if (clicky) {
        // Pro Tools: F on each edit (Commands Focus). Here: select all and F crossfades every edit, 10 ms ending at it.
        await select(page, (await clips(page)).map((c) => c.id));
        await focusTimeline(page);
        await page.keyboard.press("f");
        await sleep(300);
      }
      const fixed = await clicks("e");
      r.ok("no edit clicks (after one F on all the clips if needed)", fixed.every((x) => x <= 2), fixed.map((x) => x.toFixed(1)).join(", "));
      // Listen across the first edit: select a second either side of it, Space (Leo 2026-11-03: play starts at the selected time's start).
      const from = await sec2tick(page, Math.max(0, edits[0] - 1));
      await page.evaluate(() => __arrange.locate(0));
      await range(page, from, await sec2tick(page, edits[0] + 1), tracks);
      await focusTimeline(page);
      await page.keyboard.press("Space");
      const played = await until(page, () => __arrange.engine.playing());
      const startedAt = await page.evaluate(() => __arrange.st.stopTick);
      await sleep(500);
      const pos = await page.evaluate(() => __arrange.model.framesToTicks(__arrange.engine.position()));
      r.ok("Space plays from the selected time's start, not the playhead", played && startedAt === from && pos > from, `started at ${(await tick2sec(page, startedAt)).toFixed(2)} s, edit at ${edits[0].toFixed(2)} s`);
      await page.keyboard.press("Space");
      await until(page, () => !__arrange.engine.playing());
      r.ok("Stop goes back to where play started", (await page.evaluate(() => __arrange.st.stopTick)) === from);
      r.note(`${cuts.length} edits took ${T.toFixed(1)} s, 2 actions each (Pro Tools: about 4 each)`);
      r.missing("Play around the edit (Pro Tools' 7 and 9: play from the edit's start or end)", "click the play strip");
      await r.shot(page, "cut");
    },
  },
  {
    id: "DE-03", title: "Level the episode: clip gain, batch fades, nudge by value", minutes: 4,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      const { host, guest, f8 } = await podcast(env, page);
      // The intro sting: a short clip on its own track at 2 s (late; it should start at 1.88 s).
      await importFiles(page, [env.fix.path("F7_Footstep.wav")]);
      const sting = (await clips(page)).find((c) => c.name.includes("Footstep"));
      await page.evaluate(({ id, s }) => { const m = __arrange.model, c = m.clips().find((x) => x.id === id); m.setSpan(id, { ...c.span, s }); }, { id: sting.id, s: await sec2tick(page, 2) });
      const tracks = [host, guest];
      await exp(page, { kind: "stems", mode: "mixing", tracks }, "a");
      const t0 = Date.now();
      // The quiet guest: all their clips, Ctrl+Shift+Up x4.
      await select(page, (await clips(page)).filter((c) => c.t === guest).map((c) => c.id));
      await press(page, "Control+Shift+ArrowUp", 4);
      // The host's laugh (their third turn) down 6 dB: a range on it, Ctrl+Shift+Down x6.
      const laugh = f8.turns.filter((x) => x.who === 0)[2];
      await range(page, await sec2tick(page, laugh.s), await sec2tick(page, laugh.e), [host]);
      await press(page, "Control+Shift+ArrowDown", 6);
      // The sting 120 ms earlier: Nudge 10 ms in the toolbar, then keypad minus x12.
      await page.click("#nudge");
      await page.getByRole("option", { name: "10 ms", exact: true }).click();
      await select(page, [sting.id]);
      await press(page, "NumpadSubtract", 12);
      // Batch Fades on everything: Cmd+A, Cmd+F, 5 ms in and out.
      await focusTimeline(page);
      await page.keyboard.press("Meta+a");
      await sleep(150);
      await page.keyboard.press("Meta+f");
      await page.waitForSelector("#fades-ok");
      await field(page, "fades-in-ms", 5);
      await field(page, "fades-out-ms", 5);
      await page.click("#fades-ok");
      await page.waitForSelector("#fades-ok", { state: "detached" }).catch(() => {});
      await sleep(300);
      const T = (Date.now() - t0) / 1000;
      await exp(page, { kind: "stems", mode: "mixing", tracks }, "b");
      const gTurns = f8.turns.filter((x) => x.who === 1).map((x) => [x.s + 0.3, x.e - 0.3]);
      let gUp = 0;
      for (const [a, b] of gTurns) gUp += (await measure(page, "rms", `b:${guest}`, a, b)) - (await measure(page, "rms", `a:${guest}`, a, b));
      gUp /= gTurns.length;
      r.ok("the guest is up 4 dB (±0.2), measured on the export", Math.abs(gUp - 4) <= 0.2, `${db2(gUp)} dB`);
      const inner = [laugh.s + 0.3, laugh.e - 0.3];
      const down = (await measure(page, "rms", `b:${host}`, ...inner)) - (await measure(page, "rms", `a:${host}`, ...inner));
      const other = f8.turns.filter((x) => x.who === 0)[3];
      const rest = (await measure(page, "rms", `b:${host}`, other.s + 0.3, other.e - 0.3)) - (await measure(page, "rms", `a:${host}`, other.s + 0.3, other.e - 0.3));
      r.ok("the laugh is down 6 dB (±0.2) and the host's next turn untouched", Math.abs(down + 6) <= 0.2 && Math.abs(rest) <= 0.1, `${db2(down)} dB, next turn ${db2(rest)} dB`);
      const moved = ((await tick2sec(page, (await clips(page)).find((c) => c.id === sting.id).s)) - 2) * 1000;
      r.ok("keypad minus x12 at 10 ms moves the sting exactly 120 ms earlier (±0.5 ms)", Math.abs(moved + 120) <= 0.5, `${moved.toFixed(2)} ms`);
      const faded = await page.evaluate(() => __arrange.model.clips().filter((c) => !c.lane).map((c) => c.fades ? [c.fades[0], c.fades[1]] : [0, 0]));
      const five = faded.filter(([a, b]) => Math.abs(a - 240) <= 1 && Math.abs(b - 240) <= 1).length;
      r.ok("Cmd+A, Cmd+F: every clip edge has a 5 ms fade", five === faded.length, `${five} of ${faded.length} clips`);
      // The sting is too hot: its Clip View's −6 then +1 buttons (Leo 2026-10-31), 5 dB down, measured on its own export.
      await exp(page, { kind: "stems", mode: "mixing", tracks: [sting.t] }, "s0");
      await select(page, [sting.id]);
      await page.waitForSelector("[data-gain-step='-6']");
      await page.click("[data-gain-step='-6']");
      await page.click("[data-gain-step='1']");
      await sleep(300);
      const sg = await page.evaluate((id) => __arrange.model.clipById(id).gainDb, sting.id);
      await exp(page, { kind: "stems", mode: "mixing", tracks: [sting.t] }, "s1");
      const sd = (await measure(page, "peak", `s1:${sting.t}`)) - (await measure(page, "peak", `s0:${sting.t}`));
      r.ok("−6 and +1: the sting is 5 dB down (±0.1), measured", Math.abs(sd + 5) <= 0.1, `gain ${sg} dB, export ${db2(sd)} dB`);
      r.note(`Gain, nudge and fades took ${T.toFixed(1)} s and about 30 key presses (Pro Tools: about 15 actions)`);
      await r.shot(page, "levelled");
    },
  },
  {
    id: "DE-04", title: "Mark and navigate a long episode with sections", minutes: 4,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      const { host } = await podcast(env, page);
      // Play, and press keypad Enter at 15 moments while listening (every 3 s from 2 s).
      await page.evaluate(() => {
        window.__keyHeard = [];
        addEventListener("keydown", () => { const a = __arrange.engine.audioStatus(), late = ((a.baseMs ?? 0) + (a.outputMs ?? 0)) / 1000; window.__keyHeard.push([__arrange.engine.position() / __arrange.model.rate() - late, late]); }, true);
        __arrange.play();
      });
      await until(page, () => __arrange.engine.playing(), null, 5000);
      const want = [], lag = [];
      let out = 0;
      for (let k = 0; k < 15; k++) {
        const at = 2 + 3 * k;
        await page.waitForFunction((at) => __arrange.engine.position() / __arrange.model.rate() >= at, at, { timeout: 15000, polling: 5 });
        // When the person hears it: the engine's position less the output latency, read as the key goes down.
        await page.keyboard.press("NumpadEnter");
        const heard = await page.evaluate(() => window.__keyHeard.pop());
        want.push(heard[0]);
        out = heard[1];
      }
      await sleep(300);
      const stillPlaying = await page.evaluate(() => __arrange.engine.playing());
      await page.evaluate(() => __arrange.stop());
      const marks = await page.evaluate(() => __arrange.model.markers().map((m) => ({ id: m.id, name: m.name, s: __arrange.model.ticksToFrames(m.tick) / __arrange.model.rate() })).sort((a, b) => a.s - b.s));
      r.ok("15 sections dropped while playing, without stopping", marks.length === 15 && stillPlaying, `${marks.length} sections, ${stillPlaying ? "still playing" : "playback stopped"}`);
      for (const [k, m] of marks.entries()) if (want[k] !== undefined) lag.push((m.s - want[k]) * 1000);
      const worst = Math.max(...lag.map(Math.abs));
      r.ok("each lands where it was heard (within 25 ms)", lag.length === 15 && worst <= 25,
        `mean ${(lag.reduce((a, b) => a + b, 0) / Math.max(1, lag.length)).toFixed(1)} ms late, worst ${worst.toFixed(1)} ms; output latency here ${(out * 1000).toFixed(0)} ms (sections go at the engine's position, not the heard one)`);
      // Name 5: double-click a section's name on the ruler, type, Enter.
      const names = ["Intro", "Topic: tour", "Ad 1", "Topic: gear", "Ad 2"];
      for (const [k, n] of names.entries()) {
        const m = marks[k * 3];
        if (!m) break;
        await page.evaluate((id) => { const a = __arrange, t = a.model.markers().find((x) => x.id === id).tick; a.st.scrollTick = Math.max(0, t - 200 / a.st.pxPerTick); a.act.invalidate(); }, m.id);
        await sleep(150);
        const p = await page.evaluate((id) => { const a = __arrange, st = a.st, t = a.model.markers().find((x) => x.id === id).tick, cv = document.querySelector("#canvas").getBoundingClientRect(); return { x: cv.left + (t - st.scrollTick) * st.pxPerTick + 12, y: cv.top + 9 }; }, m.id);
        await page.mouse.dblclick(p.x, p.y);
        await page.waitForSelector("#inline-edit", { timeout: 3000 }).catch(() => {});
        if (!(await page.locator("#inline-edit").count())) continue;
        await page.keyboard.press("ControlOrMeta+a");
        await page.keyboard.type(n);
        await page.keyboard.press("Enter");
        await sleep(200);
      }
      const named = await page.evaluate(() => __arrange.model.markers().map((m) => m.name));
      r.ok("5 sections renamed in place (double-click its name)", names.every((n) => named.includes(n)), names.filter((n) => !named.includes(n)).join(", ") || "all 5");
      // Recall by number: keys 1 to 9 go to the first nine.
      const go = async (key) => { await focusTimeline(page); await page.keyboard.press(key); await sleep(150); return page.evaluate(() => __arrange.model.ticksToFrames(__arrange.st.stopTick ?? 0) / __arrange.model.rate()); };
      const s4 = await go("4"), s9 = await go("9");
      r.ok("keys 4 and 9 jump to sections 4 and 9", Math.abs(s4 - marks[3].s) < 0.01 && Math.abs(s9 - marks[8].s) < 0.01, `${s4.toFixed(2)} s, ${s9.toFixed(2)} s`);
      r.missing("Recall sections 10 to 15 by number (Pro Tools' . 12 .)", "number keys reach the first 9 only");
      r.missing("Export the section list with times (Pro Tools' Export Session Info as Text)", "only comments export as .csv or .mid");
      void host;
      await r.shot(page, "marked");
    },
  },
  {
    id: "DE-05", title: "Paste a riser copied in the Finder onto the track under the mouse (Cmd+V)", minutes: 3,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      const { host, guest } = await podcast(env, page);
      const sfx = await page.evaluate(() => __arrange.model.addTrack("SFX"));
      await sleep(300);
      const before = await page.evaluate((ts) => ts.map((t) => __arrange.model.clips().filter((c) => c.span.t === t).length), [host, guest]);
      // The playhead at 30 s, the mouse resting on the SFX track; the file was copied in the Finder (Cmd+C).
      const at30 = await sec2tick(page, 30);
      await locate(page, at30);
      const p = await at(page, at30 + 3840, sfx, 0.6);
      await page.mouse.move(p.x, p.y);
      // A test can't put a file on the real clipboard: Cmd+V, then the paste event the browser sends with the file in it.
      const bytes = readFileSync(env.fix.path("13_FX_Riser.wav")).toString("base64");
      const field = await page.evaluate(async (b64) => {
        document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "v", code: "KeyV", metaKey: true, bubbles: true }));
        const el = document.activeElement, dt = new DataTransfer();
        dt.items.add(new File([Uint8Array.from(atob(b64), (c) => c.charCodeAt(0))], "Riser.wav", { type: "audio/wav" }));
        el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
        return el?.id ?? "";
      }, bytes);
      r.note(`Cmd+V took the keyboard to #${field}`);
      const landed = await until(page, () => __arrange.model.clips().some((c) => c.name === "Riser"), null, 15000);
      const k = await page.evaluate(() => { const c = __arrange.model.clips().find((x) => x.name === "Riser"); return c && { t: c.span.t, s: c.span.s }; });
      r.ok("the file lands on the track under the mouse", landed && k?.t === sfx, JSON.stringify(k));
      r.ok("at the playhead (30 s), not where the mouse is", k?.s === at30, k ? `${(await tick2sec(page, k.s)).toFixed(3)} s` : "");
      r.ok("the toast says where it went", /Pasted Riser on SFX at /.test(await page.textContent("#toast").catch(() => "")), await page.textContent("#toast").catch(() => ""));
      const after = await page.evaluate((ts) => ts.map((t) => __arrange.model.clips().filter((c) => c.span.t === t).length), [host, guest]);
      r.ok("the mics are untouched", JSON.stringify(after) === JSON.stringify(before));
      await until(page, () => __arrange.model.clips().every((c) => !c.blob || __arrange.media.get(c.blob)), null, 20000);
      await exp(page, { kind: "stems", mode: "mixing", tracks: [sfx] }, "s");
      const hit = await measure(page, "peak", `s:${sfx}`, 30, 30.3), quiet = await measure(page, "peak", `s:${sfx}`, 28, 29.9);
      r.ok("the export has the riser at 30 s and nothing before it", hit > -12 && quiet < -80, `${db2(hit)} dBFS at 30 s, ${db2(quiet)} before`);
      const steps = await page.evaluate(() => __arrange.undo.steps().undo.map((x) => x.name));
      r.ok("one undo step, Paste Audio", steps.filter((x) => x === "Paste Audio").length === 1, steps.slice(-3).join(", "));
      await r.shot(page, "pasted");
    },
  },
];
