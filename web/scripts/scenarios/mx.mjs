// Mix engineer scenarios (MX-01 to MX-12), with Togeda's Pro Tools key set.

import { pair, insert, setGain } from "./bridge.mjs";
import { drumKit, heard, quantizeDrums, TPS } from "./drums.mjs";
import { takes } from "./lp.mjs";
import { api, at, clips, command, db2, demo, drag, exp, focusTimeline, habit, heads, importFiles, locate, measure, open, project, range, saved, select, sleep, typeInto, until } from "./lib.mjs";

const BAR = 3840;
const sec120 = (tick) => tick / 1920; // 120 BPM

/** Presses a key n times on the timeline. */
async function press(page, key, n) {
  await focusTimeline(page);
  for (let i = 0; i < n; i++) { await page.keyboard.press(key); await sleep(60); }
  await sleep(150);
}
/** Mutes every track but these (exports of the mix then hear only them). */
const only = (page, keep) => page.evaluate((keep) => { const m = __arrange.model; for (const t of m.tracks()) if (!t.vca && !t.group) m.setTrack(t.id, { mute: !keep.includes(t.id) }); }, keep);
/** The header's right-click menu, then one of its items. */
async function trackMenu(page, id, item) {
  await page.evaluate((id) => __arrange.revealTrack(id), id);
  await page.click(`#headers .th[data-track="${id}"]`, { button: "right", position: { x: 60, y: 8 } });
  await page.getByRole("menuitem", { name: item, exact: true }).click();
}

export const scenarios = [
  {
    id: "MX-01", title: "Gain-stage a received multitrack with clip gain",
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      const t = await demo(page);
      const names = ["Drums", "Bass", "Keys", "Vocals", "Guitar"];
      await exp(page, { kind: "stems", mode: "mixing", tracks: names.map((n) => t[n]) }, "a");
      const before = {};
      for (const n of names) before[n] = await measure(page, "peak", `a:${t[n]}`);
      r.note("Clip gain lines are always drawn on clips, so Pro Tools' Ctrl+Shift+- (show clip gain) isn't needed.");
      // Per track: select all its clips (Pro Tools' triple-click), Ctrl+Shift+Up/Down 1 dB at a time.
      let actions = 0, multi = true;
      for (const n of names) {
        const ids = await page.evaluate((id) => __arrange.model.clips().filter((c) => c.span.t === id).map((c) => c.id), t[n]);
        await select(page, ids);
        const steps = Math.round(-10 - before[n]);
        await press(page, steps > 0 ? "Control+Shift+ArrowUp" : "Control+Shift+ArrowDown", Math.abs(steps));
        actions += 1 + Math.abs(steps);
        const gains = await page.evaluate((ids) => ids.map((id) => __arrange.model.clips().find((c) => c.id === id).gainDb), ids);
        if (ids.length > 1 && !gains.every((g) => g === gains[0])) multi = false;
      }
      r.ok("Ctrl+Shift+Up/Down changes every selected clip at once", multi);
      await exp(page, { kind: "stems", mode: "mixing", tracks: names.map((n) => t[n]) }, "b");
      const after = {};
      for (const n of names) after[n] = await measure(page, "peak", `b:${t[n]}`);
      const off = names.filter((n) => Math.abs(after[n] + 10) > 2);
      r.ok("every stem peaks at -10 dBFS (±2)", !off.length, names.map((n) => `${n} ${db2(before[n])} -> ${db2(after[n])}`).join(", "));
      const faders = await page.evaluate(() => __arrange.model.tracks().every((x) => x.volumeDb === 0));
      r.ok("the faders stay at 0 dB", faders);
      r.note(`${(actions / names.length).toFixed(1)} actions a track (Pro Tools: about 3)`);
      const rmsMeter = await page.evaluate(() => /RMS/.test(document.body.innerText));
      if (!rmsMeter) r.missing("An RMS (or VU) meter on tracks", "track meters show peak");
      await select(page, await page.evaluate((id) => __arrange.model.clips().filter((c) => c.span.t === id).map((c) => c.id), t.Bass));
      await habit(page, r, { key: "Control+Shift+b", app: "Pro Tools", means: "Clear Clip Gain", does: () => page.evaluate((id) => __arrange.model.clips().filter((c) => c.span.t === id).every((c) => !c.gainDb), t.Bass) });
      await r.shot(page, "gain");
    },
  },
  {
    id: "MX-02", title: "Comp a vocal with playlists",
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      const { track, lanes } = await takes(env, page);
      await sleep(400);
      await page.evaluate(() => __arrange.command("fit"));
      // Audition one lane alone (Pro Tools: solo the playlist lane).
      await page.click(`[data-audition="${track}/${lanes[2]}"]`);
      const alone = await page.evaluate(() => !!__arrange.st.audition && __arrange.engine.playing());
      await page.evaluate(() => __arrange.stop());
      await page.evaluate(() => { __arrange.st.audition = null; });
      r.ok("a take lane can be heard alone (its play button)", alone);
      // Phrase by phrase, Shift+Option+Up (Copy Selection to Main, as Pro Tools' Copy to Main Playlist).
      const swipes = [[0, BAR, lanes[2]], [BAR, 2 * BAR, lanes[0]], [2 * BAR, 3 * BAR + BAR / 2, lanes[1]], [3 * BAR + BAR / 2, 4 * BAR, lanes[2]]];
      for (const [s, e, lane] of swipes) {
        await drag(page, `${track}/${lane}`, s, e);
        await page.keyboard.press("Shift+Alt+ArrowUp");
        await sleep(200);
      }
      const plan = await page.evaluate((t) => __arrange.model.compPlan(__arrange.model.track(t)).map((p) => ({ ...p, e: Number.isFinite(p.e) ? p.e : null })), track);
      const want = swipes.map(([s, , lane]) => `${s}:${lanes.indexOf(lane) + 1}`).join(" ");
      const got = plan.filter((p) => p.s < 4 * BAR).map((p) => `${p.s}:${lanes.indexOf(p.lane) + 1}`).join(" ");
      r.ok("each phrase plays from its take, with the boundaries where they were dragged", got === want, `${got} (wanted ${want})`);
      await exp(page, { kind: "stems", tracks: [track] }, "c");
      const hz = env.fix.F1.hz, k = `c:${track}`;
      const heardTakes = [];
      for (const [a, b] of [[0.2, 1.4], [2.2, 3.4], [4.2, 5.4], [7.05, 7.45]]) heardTakes.push(await measure(page, "which", k, a, b, hz));
      r.ok("the export plays take 3, 1, 2, 3", JSON.stringify(heardTakes) === "[2,0,1,2]", heardTakes.map((x) => x + 1).join(", "));
      const cl = [];
      for (const s of [4, 6, 7]) cl.push(await measure(page, "click", k, s));
      r.ok("no clicks at the comp boundaries", cl.every((x) => x < 3), cl.map((x) => x.toFixed(1)).join(", "));
      // The second take is no good: double-click it, Delete (Leo 2026-11-03). Main keeps its copies, so the comp plays on.
      const onLane = (lane) => page.evaluate(({ t, lane }) => __arrange.model.clips().filter((c) => c.span.t === t && c.lane === lane).length, { t: track, lane });
      const n1 = await onLane(lanes[1]);
      const p = await at(page, BAR / 2, `${track}/${lanes[1]}`, 0.6);
      await page.mouse.dblclick(p.x, p.y);
      await sleep(200);
      await page.keyboard.press("Delete");
      const takeGone = await until(page, ({ t, lane, n }) => __arrange.model.clips().filter((c) => c.span.t === t && c.lane === lane).length === n - 1, { t: track, lane: lanes[1], n: n1 });
      r.ok("double-click a take, Delete: the take goes", takeGone, `${n1} -> ${await onLane(lanes[1])} clips on take 2`);
      await exp(page, { kind: "stems", tracks: [track] }, "d");
      const still = [];
      for (const [a, b] of [[0.2, 1.4], [2.2, 3.4], [4.2, 5.4], [7.05, 7.45]]) still.push(await measure(page, "which", `d:${track}`, a, b, hz));
      r.ok("the comp still plays take 3, 1, 2, 3 without it", JSON.stringify(still) === "[2,0,1,2]", still.map((x) => x + 1).join(", "));
      await page.keyboard.press("Meta+z");
      r.ok("Cmd+Z brings the take back", await until(page, ({ t, lane, n }) => __arrange.model.clips().filter((c) => c.span.t === t && c.lane === lane).length === n, { t: track, lane: lanes[1], n: n1 }));
      // Pro Tools: select the comp, Cmd+F (Batch Fades); then Ctrl+Cmd+\ (Duplicate Playlist "Comp v1").
      await range(page, 0, 4 * BAR, [track]);
      await habit(page, r, { key: "Meta+f", app: "Pro Tools", means: "Batch Fades on the comp", does: () => page.locator("[role=dialog]").count() });
      if (await page.locator("[role=dialog]").count()) await page.keyboard.press("Escape");
      await habit(page, r, { key: "Control+Meta+Backslash", app: "Pro Tools", means: "Duplicate Playlist", does: () => false });
      r.missing("Named alternate comps (Duplicate Playlist, Comp v1, Comp v2)", "closest is Save Version");
      await r.shot(page, "comp");
    },
  },
  {
    id: "MX-03", title: "Clean a vocal: clip gain rides, fades, Render with Plug-in", needs: ["bridge"], minutes: 5,
    async run(env, r) {
      const { page, project } = await open(env, { keys: "pt" });
      await importFiles(page, [env.fix.path("F5_LeadVox.wav")]);
      const [c0] = await clips(page);
      const tr = c0.t, k = (x) => `${x}:${tr}`;
      await exp(page, { kind: "stems", mode: "mixing", tracks: [tr] }, "a");
      const { words, breaths } = env.fix.F5;
      // Each loud word: select it, Ctrl+Shift+Down x6 (points at its edges, as Pro Tools adds).
      const pts = [];
      for (const [a, b] of [...words, ...breaths]) {
        const n0 = await page.evaluate(() => __arrange.model.clips()[0].gp.length);
        await range(page, Math.round(a * 1920), Math.round(b * 1920), [tr]);
        await press(page, "Control+Shift+ArrowDown", 6);
        pts.push((await page.evaluate(() => __arrange.model.clips()[0].gp.length)) - n0);
      }
      r.ok("a range plus Ctrl+Shift+Down adds the points around it", pts.every((n) => n === 4), `${pts.join(", ")} points each`);
      await exp(page, { kind: "stems", mode: "mixing", tracks: [tr] }, "b");
      const lv = [];
      for (const [a, b] of words) lv.push((await measure(page, "rms", k("b"), a + 0.05, b - 0.05)) - (await measure(page, "rms", k("b"), a - 0.45, a - 0.05)));
      r.ok("each loud word now sits with its neighbors (±1.5 dB)", lv.every((d) => Math.abs(d) <= 1.5), lv.map(db2).join(", ") + " dB");
      const br = [];
      for (const [a, b] of breaths) br.push((await measure(page, "rms", k("b"), a + 0.05, b - 0.05)) - (await measure(page, "rms", k("a"), a + 0.05, b - 0.05)));
      r.ok("the breaths are 6 dB down (±0.5)", br.every((d) => Math.abs(d + 6) <= 0.5), br.map(db2).join(", ") + " dB");
      const cl = [];
      for (const [a, b] of words) cl.push(await measure(page, "click", k("b"), a), await measure(page, "click", k("b"), b));
      r.ok("the gain rides don't click", cl.every((x) => x < 3), `worst ${Math.max(...cl).toFixed(1)}`);
      // Fades: Pro Tools' D and G (Commands Focus) from habit, then Clip View's fade fields.
      await select(page, [c0.id]);
      await habit(page, r, { key: "d", app: "Pro Tools", means: "Fade to start (Commands Focus)", does: () => page.evaluate((id) => __arrange.model.clips().find((c) => c.id === id)?.fades?.[0] > 0, c0.id) });
      await select(page, [c0.id]);
      await sleep(200);
      await typeInto(page, "#fade-in", "10");
      await typeInto(page, "#fade-out", "10");
      // Verse 2 (bars 9-12) on its own clip: Cmd+E on the range; then Render with Plug-in (Option+R), a de-esser (Test Gain at half).
      r.ok("the paired Bridge", await pair(page, env, tr));
      await range(page, 8 * BAR, 12 * BAR, [tr]);
      await focusTimeline(page);
      await page.keyboard.press("Meta+e");
      await sleep(300);
      const v2 = (await clips(page)).find((c) => c.s === 8 * BAR);
      await select(page, [v2.id]);
      await focusTimeline(page);
      // Render with Plug-in: Option+Shift+P in the Pro Tools key set (Option+R is Repeat, #160)
      await page.keyboard.press("Alt+Shift+P");
      await until(page, () => !!document.querySelector("#process #fx-search, #fx-search"));
      await page.click('[data-fx-insert]:has-text("Test Gain")');
      await until(page, () => [...__arrange.bridge.chains.entries()].some(([k, v]) => k.startsWith("process:") && v.slots[0]?.status === "ok"), null, 15000);
      const inst = await page.evaluate(() => [...__arrange.bridge.chains.keys()].find((k) => k.startsWith("process:")));
      await page.evaluate((i) => __arrange.bridge.setParam(i, "p", 0, 0.25), inst);
      await sleep(300);
      // Preview first, as AudioSuite's Preview: the song's playhead stays where it is (Leo 2026-10-31).
      const parked = 20 * BAR;
      await page.evaluate((t) => { __arrange.st.stopTick = t; __arrange.act.invalidate(); }, parked);
      await page.click("#proc-preview");
      const previewing = await until(page, () => !!__arrange.scene().preview, null, 15000);
      const pv1 = await page.evaluate(() => ({ ...__arrange.scene().preview }));
      await sleep(700);
      const pv2 = await page.evaluate(() => ({ ...__arrange.scene().preview }));
      r.ok("Preview plays verse 2 through the plug-in and leaves the playhead", previewing && Math.abs(pv1.s - v2.s) < 2 && (await page.evaluate(() => __arrange.st.stopTick)) === parked, JSON.stringify(pv1));
      r.ok("a line moves over the clip where the preview plays", pv2.tick > pv1.tick && pv2.tick >= pv2.s && pv2.tick <= pv2.e, `${pv1.tick} -> ${pv2.tick}`);
      await page.keyboard.press("Space");
      r.ok("Space ends the preview and plays the song", await until(page, () => __arrange.engine.playing() && !__arrange.scene().preview));
      await page.evaluate(() => __arrange.stop());
      await until(page, () => !__arrange.engine.playing());
      // Pro Tools processes the selected clip; Togeda offers all copies of the recording first.
      if (await page.locator("[data-proc-one]").count()) { r.note("Render with Plug-in starts on All Copies of the recording; This Clip is one click."); await page.click("[data-proc-one]"); }
      await page.click("#proc-run");
      const done = await until(page, (id) => __arrange.model.clips().find((x) => x.id === id)?.pv?.steps.length === 1, v2.id, 30000);
      r.ok("Render with Plug-in renders verse 2's clip", done);
      await until(page, (t) => __arrange.model.clips().filter((c) => c.span.t === t).every((c) => __arrange.media.get(c.blob)), tr, 15000);
      await sleep(1000);
      // Played back with no plug-ins at all: verse 2 is 6 dB down, the rest as it was.
      await exp(page, { kind: "stems", mode: "mixing", tracks: [tr], plugins: "off" }, "p");
      const v2d = (await measure(page, "rms", k("p"), 16.1, 23.9)) - (await measure(page, "rms", k("b"), 16.1, 23.9));
      const restd = (await measure(page, "rms", k("p"), 24.1, 31.9)) - (await measure(page, "rms", k("b"), 24.1, 31.9));
      r.ok("the rendered clip plays processed without the plug-in", Math.abs(v2d + 6.02) < 0.2 && Math.abs(restd) < 0.05, `verse 2 ${db2(v2d)} dB, after it ${db2(restd)} dB`);
      // Handles: the clip trimmed 1 s earlier still has processed audio there.
      await page.evaluate((id) => { const m = __arrange.model, c = m.clips().find((x) => x.id === id); m.setSpan(c.id, { ...c.span, s: c.span.s - 1920, o: c.span.o - 48000, n: c.span.n + 48000 }); }, v2.id);
      await sleep(300);
      await exp(page, { kind: "stems", mode: "mixing", tracks: [tr], plugins: "off" }, "h");
      const hd = (await measure(page, "rms", k("h"), 15.0, 15.5)) - (await measure(page, "rms", k("b"), 15.0, 15.5));
      r.ok("handles: trimmed out 1 s, the clip plays processed audio there", Math.abs(hd + 6.02) < 0.3, `${db2(hd)} dB`);
      // A second person without Bridge hears the same.
      if (!env.media) { r.skip("a second person hears the rendered verse without the plug-in", "no media service (MEDIA_URL) in this run"); await r.shot(page, "cleaned"); return; }
      const ben = (await open(env, { user: "ben", keys: "pt", project })).page;
      await until(ben, ({ id, t }) => __arrange.model.clips().find((x) => x.id === id)?.pv?.steps.length === 1 && __arrange.model.clips().filter((c) => c.span.t === t).every((c) => __arrange.media.get(c.blob)), { id: v2.id, t: tr }, 20000);
      await sleep(1500);
      await exp(ben, { kind: "stems", mode: "mixing", tracks: [tr], plugins: "off" }, "h");
      const benLv = await measure(ben, "rms", `h:${tr}`, 15.0, 23.9), annaLv = await measure(page, "rms", k("h"), 15.0, 23.9);
      r.ok("a second person hears the rendered verse without the plug-in", Math.abs(benLv - annaLv) < 0.1, `${db2(benLv)} vs ${db2(annaLv)} dBFS`);
      r.missing("Handle length you set (Pro Tools' AudioSuite field)", "2 s fixed");
      await r.shot(page, "cleaned");
    },
  },
  {
    id: "MX-04", title: "Tighten drums with Tab to Transient, Separate and crossfades", minutes: 5,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      const { by, tracks } = await drumKit(env, page, r);
      const hits = env.fix.F2.hits;
      // Four late snare hits (later than 10 ms), each followed by another hit.
      const late = hits.map((h, i) => ({ ...h, i })).filter((h) => h.kind === "snare" && h.at - h.grid > 0.01 && hits[h.i + 1]).slice(0, 4);
      await page.evaluate(() => __arrange.act.setNudge("1ms"));
      let tabs = 0, extra = 0;
      const found = [];
      for (const h of late) {
        // Cursor before the hit on all six (a short range), Shift+Tab-style extend to the hit: Shift+Option+Right.
        const s = Math.round((h.grid - 0.1) * TPS);
        await range(page, s, s + 8, tracks);
        await focusTimeline(page);
        // Pressed again while it stops short of the snare (a user sees where it landed on the waveform).
        let at = null;
        for (let k = 0; k < 4; k++) {
          await page.keyboard.press("Shift+Alt+ArrowRight");
          await sleep(150);
          at = await page.evaluate(() => __arrange.st.range?.e);
          tabs++;
          if (Math.abs(at / TPS - h.at) < 0.005) break;
          extra++;
        }
        // From the hit to the next one: Shift+Option+Right again from a range starting at the hit, Cmd+E cuts both ends.
        await range(page, at, at + 8, tracks);
        await page.keyboard.press("Shift+Alt+ArrowRight");
        await sleep(150);
        await page.keyboard.press("Meta+e");
        await sleep(250);
        tabs++;
        // The piece with the hit, on every mic: nudge left 1 ms at a time (ArrowLeft) by how late it is.
        let ids = await page.evaluate(({ at, ts }) => __arrange.model.clips().filter((c) => ts.includes(c.span.t) && !c.lane && Math.abs(c.span.s - at) <= 1).map((c) => c.id), { at, ts: tracks });
        await select(page, ids);
        const ms = Math.round((at / TPS - h.grid) * 1000);
        found.push(((at / TPS - h.at) * 1000).toFixed(1));
        await press(page, ms > 0 ? "ArrowLeft" : "ArrowRight", Math.abs(ms));
        ids = await page.evaluate(() => [...__arrange.st.selection]);
        // Close the gap after it: the next piece's start trimmed back (a drag of its left edge), then F crossfades.
        await page.evaluate(({ ids, ts }) => {
          const m = __arrange.model;
          for (const id of ids) {
            const c = m.clips().find((x) => x.id === id), end = c.span.s + m.lengthTicks(c);
            const next = m.clips().filter((x) => x.span.t === c.span.t && !x.lane && x.span.s > c.span.s).sort((a, b) => a.span.s - b.span.s)[0];
            if (next && next.span.s > end) { const d = next.span.s - end, f = m.ticksToFrames(next.span.s) - m.ticksToFrames(end); m.setSpan(next.id, { ...next.span, s: end, o: next.span.o - f, n: next.span.n + f }); }
          }
        }, { ids, ts: tracks });
      }
      await page.evaluate((ts) => __arrange.st.selection = __arrange.model.clips().filter((c) => ts.includes(c.span.t) && !c.lane).map((c) => c.id), tracks);
      await focusTimeline(page);
      await page.keyboard.press("f");
      await sleep(300);
      r.note(`Go to Next Hit landed ${found.join(", ")} ms after each hit's true start`);
      r.note(`Shift+Option+Right pressed ${tabs} times (${extra} stopped short of the snare); Pro Tools' Tab (Tab to Transient) is also Go to Next Hit in the Pro Tools key set.`);
      await habit(page, r, { key: "Tab", app: "Pro Tools", means: "Tab to Transient", does: () => page.evaluate(() => document.querySelector("#session[hidden]") !== null || !document.querySelector("#session")) });
      const after = await heard(page, late, by.OH_L);
      r.ok("the four hits are on the grid (2 ms, the 1 ms nudge)", after.every((x) => x !== null && Math.abs(x) <= 2), after.map((x) => (x === null ? "lost" : x.toFixed(2))).join(", ") + " ms");
      const mics = [];
      for (const t of tracks) mics.push(await heard(page, late, t));
      r.ok("every mic moved the same (0 ms between mics)", mics.every((m) => m.every((x, i) => x !== null && Math.abs(x - mics[0][i]) < 0.05)));
      const gaps = await page.evaluate((ts) => {
        const m = __arrange.model; let n = 0;
        for (const t of ts) { const cs = m.clips().filter((c) => c.span.t === t && !c.lane).sort((a, b) => a.span.s - b.span.s); for (let i = 1; i < cs.length; i++) if (cs[i].span.s > cs[i - 1].span.s + m.lengthTicks(cs[i - 1]) + 1) n++; }
        return n;
      }, tracks);
      r.ok("no gaps left between the pieces", gaps === 0, `${gaps} gaps`);
      await exp(page, { kind: "stems", mode: "mixing", tracks }, "e");
      const cl = [];
      for (const h of late) cl.push(await measure(page, "click", `e:${by.Snare}`, h.grid - 0.005, 0.01));
      r.ok("no clicks at the edits", cl.every((x) => x < 3), cl.map((x) => x.toFixed(1)).join(", "));
      const sn = await measure(page, "onsets", `e:${by.Snare}`, -30, 0.1);
      const offs = late.map((h) => Math.min(...sn.map((t) => Math.abs(t - h.grid))) * 1000);
      r.ok("the exported snare hits are on the grid (2 ms)", offs.every((x) => x <= 2), offs.map((x) => x.toFixed(2)).join(", ") + " ms");
      await r.shot(page, "tightened");
    },
  },
  {
    id: "MX-05", title: "Quantize multitrack drums (Beat Detective)", minutes: 5,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      // Pro Tools: Cmd+8 opens Beat Detective; Togeda: Quantize Audio from the Edit menu (no key).
      await quantizeDrums(env, page, r, { grid: 240, gridName: "1/16", habitKey: { key: "Meta+8", app: "Pro Tools", means: "Beat Detective" } });
      r.missing("A key for Quantize Audio", "menu only");
    },
  },
  {
    id: "MX-06", title: "Drum bus plus parallel compression on a return", needs: ["bridge"], minutes: 5,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      const t = await demo(page);
      const drums = [t.Drums, t.Bass]; // the Demo Song's rhythm section stands in for the drum mics
      // A "Drum Bus" track; Pro Tools' New Track key from habit first.
      const n0 = await page.evaluate(() => __arrange.model.tracks().length);
      const made = await habit(page, r, { key: "Meta+Shift+n", app: "Pro Tools", means: "New Track", does: () => page.evaluate((n) => __arrange.model.tracks().length === n + 1, n0) });
      if (!made) await command(page, "new-track");
      await sleep(200);
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.type("Drum Bus");
      await page.keyboard.press("Enter");
      await sleep(200);
      const bus = await page.evaluate(() => __arrange.model.tracks().find((x) => x.name === "Drum Bus")?.id);
      r.ok("a new track can be named Drum Bus as it's made", !!bus);
      await heads(page, drums);
      await page.evaluate(({ a, bus }) => __arrange.act.audioTo(a, bus), { a: drums[0], bus });
      const outs = await page.evaluate((ids) => ids.map((id) => __arrange.model.track(id).out), drums);
      r.ok("one Audio To change moves both selected tracks to the bus", outs.every((o) => o === bus));
      // A return "Drum Smash" (Cmd+Option+R), each drum's send at 0 dB.
      await focusTimeline(page);
      await page.keyboard.press("Meta+Alt+r");
      await sleep(300);
      const ret = await page.evaluate(() => __arrange.model.returns()[0]?.id);
      r.ok("Cmd+Option+R adds a return", !!ret);
      await page.evaluate((id) => __arrange.act.rename(id, "Drum Smash"), ret);
      for (const d of drums) await page.evaluate(({ d, ret }) => __arrange.act.send(d, ret, 0, true), { d, ret });
      r.missing("A send set on all selected tracks at once (Pro Tools' Option+Shift)", "one track at a time");
      r.ok("the paired Bridge", await pair(page, env, ret));
      r.ok("a compressor (Test Delay, then Test Gain) runs on the return", await insert(page, ret, ["Test Delay", "Test Gain"]));
      // Each insert's latency on its line (Leo 2026-10-31): Test Delay's 1000 samples are 20.8 ms at 48 kHz, Test Gain has none.
      // On each plug-in's card in the Track View (open from insert()), and on the header's insert lines when the track is tall enough for them.
      // Stopped, the card says "Latency 20.8 ms"; while playing, before its CPU.
      const latOf = (id) => __arrange.model.track(id).fx.map((f) => (document.querySelector(`[data-fx-latency="${f.key}"], [data-fx-cpu="${f.key}"]`)?.textContent ?? "").match(/([\d.]+ ms)/)?.[1] ?? null);
      await until(page, (id) => !!(__arrange.model.track(id).fx[0] && document.querySelector(`[data-fx-latency="${__arrange.model.track(id).fx[0].key}"], [data-fx-cpu="${__arrange.model.track(id).fx[0].key}"]`)?.textContent.includes("ms")), ret, 5000);
      const lat = await page.evaluate(`(${latOf})(${JSON.stringify(ret)})`);
      r.ok("the return's plug-in cards show their latency (20.8 ms, then none)", lat[0] === "20.8 ms" && !lat[1], JSON.stringify(lat));
      // Gain reduction on the card while playing.
      await setGain(page, ret, 0.1, 1);
      await locate(page, 12 * BAR);
      await page.evaluate(() => __arrange.play());
      await sleep(2500);
      const gr = await page.evaluate((id) => { let m = 0; for (const [k, l] of __arrange.bridge.levels) if (k.startsWith(`${id}|`)) for (const x of l) if (x.gr !== null) m = Math.min(m, x.gr); return m; }, ret);
      await page.evaluate(() => __arrange.stop());
      r.ok("gain reduction shows on the compressor", gr < -6, `${db2(gr)} dB`);
      // Compensation: at unity the return is the drums again; in time, dry + return is +6.02 dB; 1000 frames late it isn't.
      await setGain(page, ret, 0.5, 1);
      await only(page, [...drums, bus, ret]);
      await page.evaluate((ret) => __arrange.model.setTrack(ret, { mute: true }), ret);
      await exp(page, { kind: "mix" }, "dry");
      await page.evaluate((ret) => __arrange.model.setTrack(ret, { mute: false }), ret);
      await exp(page, { kind: "mix" }, "both");
      const lift = (await measure(page, "rms", "both:mix", 2, 30)) - (await measure(page, "rms", "dry:mix", 2, 30));
      r.ok("the return lines up with the dry drums (delay compensated: +6.02 dB)", Math.abs(lift - 6.02) < 0.1, `+${db2(lift)} dB`);
      await page.evaluate((bus) => __arrange.model.setTrack(bus, { mute: true }), bus);
      await page.evaluate((ret) => __arrange.model.setTrack(ret, { mute: true }), ret);
      await exp(page, { kind: "mix" }, "bm");
      r.ok("muting Drum Bus silences the drums", (await measure(page, "rms", "bm:mix")) < -100, `${db2(await measure(page, "rms", "bm:mix"))} dB`);
      await habit(page, r, { key: "Meta+Equal", app: "Pro Tools", means: "Mix window", does: () => page.evaluate(() => !!document.querySelector("#session:not([hidden])")) });
      await r.shot(page, "buses");
    },
  },
  {
    id: "MX-07", title: "Automation passes: Latch, Touch, Trim, Write to Selection", minutes: 5,
    async run(env, r) {
      const { page, project } = await open(env, { keys: "pt" });
      const t = await demo(page);
      await exp(page, { kind: "stems", tracks: [t.Vocals] }, "a");
      await page.evaluate(() => __arrange.act.toggleAuto());
      // Latch: ride the vocal +2 dB from bar 13 to bar 15.
      await page.evaluate((id) => __arrange.act.autoMode(id, "latch"), t.Vocals);
      await locate(page, 11.5 * BAR);
      await page.evaluate(() => __arrange.play());
      await until(page, () => __arrange.scene().playhead >= 12 * 3840, null, 6000);
      await page.evaluate((id) => __arrange.act.volume(id, 2, false), t.Vocals);
      const through = await until(page, () => __arrange.scene().playhead >= 14.5 * 3840, null, 8000);
      const stoppedAt = await page.evaluate(() => __arrange.scene().playhead / 3840);
      await page.evaluate((id) => __arrange.act.volume(id, 2, true), t.Vocals);
      // Said on its own, so a run where the playhead stops moving doesn't read as a ride that isn't heard.
      r.ok("playback runs on through the ride (bar 12 to 14.5)", through, through ? "" : `the playhead stopped moving at bar ${(stoppedAt + 1).toFixed(2)}`);
      await page.evaluate(() => __arrange.stop());
      await page.evaluate((id) => __arrange.act.autoMode(id, "read"), t.Vocals);
      await sleep(300);
      const latched = await page.evaluate((id) => __arrange.model.autoLane(id, "vol")?.pts.length ?? 0, t.Vocals);
      r.ok("Latch writes the ride", latched > 1, `${latched} points`);
      r.missing("Send automation in Touch (a reverb send push)", "lanes are volume and pan");
      r.missing("Trim mode", "Read, Touch and Latch only");
      // Write to Selection on bars 21-24 (the "bridge" here; the Demo Song's Outro has no vocal): -4 dB flat.
      await page.evaluate((id) => { __arrange.st.autoSel = { node: id, target: "vol", s: 20 * 3840, e: 24 * 3840, ids: [] }; __arrange.act.invalidate(); }, t.Vocals);
      // Pro Tools: set the fader to -4 with the track stopped, then Write to Selection.
      const outro = async (tag) => {
        await exp(page, { kind: "stems", tracks: [t.Vocals] }, tag);
        const d = [];
        for (const [a, b] of [[20.2, 21], [22, 23], [23, 23.8]]) d.push((await measure(page, "rms", `${tag}:${t.Vocals}`, sec120(a * BAR), sec120(b * BAR))) - (await measure(page, "rms", `a:${t.Vocals}`, sec120(a * BAR), sec120(b * BAR))));
        return d;
      };
      await locate(page, 22 * BAR);
      await page.evaluate((id) => __arrange.act.volume(id, -4, true), t.Vocals);
      await command(page, "write-sel");
      await sleep(300);
      let flat = await outro("b");
      if (!flat.every((d) => Math.abs(d + 4) <= 0.3)) {
        r.missing("Write to Selection of a value set on the fader while stopped (Pro Tools)", `an automated fader can't be set while stopped, so it writes the lane's value (${flat.map(db2).join(", ")} dB)`);
        // Only while the fader is still held is -4 "the value you hear now".
        await page.evaluate((id) => { __arrange.st.autoSel = { node: id, target: "vol", s: 20 * 3840, e: 24 * 3840, ids: [] }; __arrange.act.volume(id, -4, false); }, t.Vocals);
        await command(page, "write-sel");
        await page.evaluate((id) => __arrange.act.dropLive(id), t.Vocals);
        await sleep(300);
        flat = await outro("b");
        r.ok("Write to Selection with the fader held at -4: bars 21-24 are flat at -4 dB", flat.every((d) => Math.abs(d + 4) <= 0.3), flat.map(db2).join(", ") + " dB");
      } else r.ok("Write to Selection: bars 21-24 are flat at -4 dB", true, flat.map(db2).join(", ") + " dB");
      const ride = (await measure(page, "rms", `b:${t.Vocals}`, sec120(13 * BAR), sec120(14 * BAR))) - (await measure(page, "rms", `a:${t.Vocals}`, sec120(13 * BAR), sec120(14 * BAR)));
      r.ok("the Latch ride is still there (+2 dB)", Math.abs(ride - 2) <= 0.3, `${db2(ride)} dB`);
      // A second person sees the passes.
      const t0 = Date.now();
      const ben = (await open(env, { user: "ben", keys: "pt", project })).page;
      const n = await page.evaluate((id) => __arrange.model.autoLane(id, "vol").pts.length, t.Vocals);
      const seen = await until(ben, ({ id, n }) => __arrange.model.autoLane(id, "vol")?.pts.length === n, { id: t.Vocals, n }, 15000);
      r.ok("a second person gets the automation", seen, `${n} points, ${((Date.now() - t0) / 1000).toFixed(1)} s to open and see them`);
      await habit(page, r, { key: "Meta+Alt+t", app: "Pro Tools", means: "Thin Automation", does: () => false });
      await r.shot(page, "automation");
    },
  },
  {
    id: "MX-08", title: "Mix groups and a VCA for drums",
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      const { by, tracks } = await drumKit(env, page, r);
      await heads(page, tracks);
      // Pro Tools: Cmd+G makes a mix/edit group. In Togeda Cmd+G sums the tracks into a group track.
      await habit(page, r, { key: "Meta+g", app: "Pro Tools", means: "Create Group (mix/edit)", does: () => page.evaluate(() => __arrange.model.mixGroups().length > 0) });
      // Cmd+G made a group track (a summing stack): make sure it's gone before the mix group.
      for (let i = 0; i < 3 && (await page.evaluate(() => __arrange.model.tracks().some((t) => t.group))); i++) { await page.evaluate(() => __arrange.command("undo")); await sleep(300); }
      await heads(page, tracks);
      await command(page, "new-mix-group");
      const g = await page.evaluate(() => __arrange.model.mixGroups()[0]);
      if (!g) throw new Error(`New Mix Group made no group: ${await page.evaluate((ts) => { const m = __arrange.model, st = __arrange.st; return JSON.stringify({ selected: st.selectedTrack, sel: st.trackSel.length, ours: ts.filter((id) => st.trackSel.includes(id)).length, tracks: m.tracks().map((t) => t.name + (t.group ? "*" : "")) }); }, tracks)}`);
      r.ok("New Mix Group links the six", !!g && (await page.evaluate((id) => __arrange.model.mixMembers(id).length, g.id)) === 6);
      await page.evaluate((id) => __arrange.model.setMixGroup?.(id, { name: "Drums" }), g.id);
      await page.locator(`[data-mute="${by.Snare}"]`).first().click().catch(async () => { await page.evaluate((id) => __arrange.act.mute(id), by.Snare); });
      await sleep(200);
      r.ok("mute on one mutes all six", await page.evaluate((ts) => ts.every((id) => __arrange.model.track(id).mute), tracks));
      await page.evaluate((id) => __arrange.act.mute(id), by.Snare);
      await page.evaluate((id) => __arrange.act.solo(id), by.Kick);
      r.ok("solo on one solos all six", await page.evaluate((ts) => ts.every((id) => __arrange.st.solo.has(id)), tracks));
      await page.evaluate((id) => __arrange.act.solo(id), by.Kick);
      // A balance and automation on the kick to keep, and a post-fader send from the snare to a return.
      await page.evaluate(({ by }) => { const m = __arrange.model; m.setTrack(by.Hat, { volumeDb: -6 }); m.editAuto(by.Kick, "vol", { put: [{ tick: 0, v: 0 }, { tick: 4 * 3840, v: -3 }] }); }, { by });
      await command(page, "new-return");
      const ret = await page.evaluate(() => __arrange.model.returns()[0].id);
      await page.evaluate(({ s, ret }) => __arrange.act.send(s, ret, 0, true), { s: by.Snare, ret });
      await exp(page, { kind: "stems", tracks: [...tracks, ret] }, "a");
      // A VCA for them; ride it -3 dB. One click on a track in the mix group selects all six (Cmd-clicks would take them out).
      await heads(page, [by.Kick]);
      await command(page, "new-vca");
      const vca = await page.evaluate(() => __arrange.model.tracks().find((x) => x.vca)?.id);
      r.ok("New VCA follows the six", !!vca && (await page.evaluate((v) => __arrange.model.vcaMembers(v).length, vca)) === 6);
      await page.evaluate((v) => __arrange.act.volume(v, -3, true), vca);
      await exp(page, { kind: "stems", tracks: [...tracks, ret] }, "b");
      const d = [];
      for (const id of tracks) d.push((await measure(page, "rms", `b:${id}`)) - (await measure(page, "rms", `a:${id}`)));
      r.ok("the VCA turns every mic down 3 dB, keeping their balance", d.every((x) => Math.abs(x + 3) < 0.05), d.map(db2).join(", "));
      const kick = (await measure(page, "rms", `b:${by.Kick}`, 8, 9)) - (await measure(page, "rms", `a:${by.Kick}`, 8, 9));
      r.ok("and the kick's own automation still plays under it", Math.abs(kick + 3) < 0.05, `${db2(kick)} dB in bar 4`);
      const faders = await page.evaluate(({ by }) => [__arrange.model.track(by.Hat).volumeDb, __arrange.model.track(by.Snare).volumeDb], { by });
      r.ok("their own faders stay put", faders[0] === -6 && faders[1] === 0, faders.join(", "));
      const send = (await measure(page, "rms", `b:${ret}`)) - (await measure(page, "rms", `a:${ret}`));
      r.ok("the snare's post-fader send follows the VCA", Math.abs(send + 3) < 0.1, `${db2(send)} dB`);
      await page.evaluate((id) => __arrange.model.setMixGroup(id, { on: false }), g.id);
      await page.evaluate((id) => __arrange.act.mute(id), by.Snare);
      const lone = await page.evaluate((ts) => ts.filter((id) => __arrange.model.track(id).mute).length, tracks);
      r.ok("the group turns off and on", lone === 1, `${lone} muted with the group off`);
      await r.shot(page, "groups");
    },
  },
  {
    id: "MX-09", title: "Commit an insert chain and Freeze", needs: ["bridge"], minutes: 5,
    async run(env, r) {
      const { page, project } = await open(env, { keys: "pt" });
      const t = await demo(page);
      r.ok("the paired Bridge", await pair(page, env, t.Guitar));
      r.ok("two plug-ins run on the guitar", await insert(page, t.Guitar, ["Test Gain", "Test Delay"]));
      await setGain(page, t.Guitar, 0.25);
      await exp(page, { kind: "stems", tracks: [t.Guitar] }, "p");
      await page.evaluate((id) => __arrange.act.selectTrack?.(id), t.Guitar);
      await habit(page, r, { key: "Alt+Shift+c", app: "Pro Tools", means: "Commit Track", does: () => page.evaluate(() => __arrange.model.tracks().some((x) => x.name.endsWith("Committed"))) });
      const t0 = Date.now();
      await trackMenu(page, t.Guitar, "Commit Track");
      const made = await until(page, () => __arrange.model.clips().some((c) => __arrange.model.track(c.span.t)?.name === "Guitar Committed" && __arrange.media.get(c.blob)), null, 40000);
      r.ok("Commit Track prints the guitar to a new track under it", made, `${((Date.now() - t0) / 1000).toFixed(1)} s`);
      const s = await page.evaluate(() => { const m = __arrange.model, ts = m.tracks(), i = ts.findIndex((y) => y.name === "Guitar"), o = ts[i]; return { id: ts.find((y) => y.name === "Guitar Committed")?.id, under: ts[i + 1]?.name === "Guitar Committed", mute: o.mute, off: o.fx.every((x) => x.bypass) }; });
      r.ok("right under the original, which is muted with its plug-ins off", s.under && s.mute && s.off);
      r.missing("Hide and make inactive the source (Pro Tools' Commit option)", "muted, still shown");
      r.missing("Choose the insert range to commit", "prints the whole chain");
      await sleep(800);
      await exp(page, { kind: "stems", tracks: [s.id], plugins: "off" }, "c");
      const res = await measure(page, "residual", `p:${t.Guitar}`, `c:${s.id}`, 0, true);
      r.ok("the committed track nulls against the printed original (-60 dB)", res <= -60, `residual ${db2(res)} dB`);
      if (!env.media) r.skip("a second person hears the committed sound without Bridge", "no media service (MEDIA_URL) in this run");
      else {
      const ben = (await open(env, { user: "ben", keys: "pt", project })).page;
      await until(ben, (id) => __arrange.model.clips().some((c) => c.span.t === id && __arrange.media.get(c.blob)), s.id, 20000);
      // The printed audio reaches the second person once it's uploaded: a few tries.
      let benLv = -Infinity;
      for (let i = 0; i < 10 && benLv < -100; i++) { await sleep(i ? 2000 : 0); await exp(ben, { kind: "stems", tracks: [s.id], plugins: "off" }, "c"); benLv = await measure(ben, "rms", `c:${s.id}`); }
      const annaLv = await measure(page, "rms", `c:${s.id}`);
      r.ok("a second person hears the committed sound without Bridge", Math.abs(benLv - annaLv) < 0.1, `${db2(benLv)} vs ${db2(annaLv)} dBFS`);
      }
      await focusTimeline(page);
      await page.keyboard.press("Meta+z");
      await sleep(400);
      r.ok("one Cmd+Z undoes the commit", await page.evaluate(() => !__arrange.model.tracks().some((y) => y.name === "Guitar Committed") && !__arrange.model.tracks().find((y) => y.name === "Guitar").mute));
      r.missing("Freeze (a render on the same track, unfrozen to edit)", "Commit Track only");
      r.skip("Bridge CPU before and after", "the headless Bridge's test plug-ins use no CPU");
      await r.shot(page, "committed");
    },
  },
  {
    id: "MX-10", title: "Print the mix and stems to a loudness target, named for delivery", minutes: 6,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      const t = await demo(page);
      // The buses from MX-06: Drums and Bass into a "Rhythm" bus track; a return with sends from Keys and Guitar.
      await command(page, "new-track");
      await page.keyboard.press("ControlOrMeta+a"); await page.keyboard.type("Rhythm"); await page.keyboard.press("Enter");
      await sleep(200);
      const bus = await page.evaluate(() => __arrange.model.tracks().find((x) => x.name === "Rhythm").id);
      for (const id of [t.Drums, t.Bass]) await page.evaluate(({ id, bus }) => __arrange.model.setAudioTo(id, bus), { id, bus });
      await command(page, "new-return");
      const ret = await page.evaluate(() => __arrange.model.returns()[0].id);
      for (const id of [t.Keys, t.Guitar]) await page.evaluate(({ id, ret }) => __arrange.act.send(id, ret, -6, true), { id, ret });
      // Loudness: the song's mix, then Main's fader to -14 LUFS.
      await exp(page, { kind: "mix" }, "s");
      const song = await measure(page, "lufs", "s:mix");
      await page.evaluate((db) => __arrange.model.setMasterVolume(db), Math.round((-14 - song) * 10) / 10);
      // Pro Tools' Bounce Mix key (Cmd+Option+B) opens Export… in the Pro Tools set.
      await habit(page, r, { key: "Meta+Alt+b", app: "Pro Tools", means: "Bounce Mix", does: () => page.locator("[role=dialog]").count() });
      if (await page.locator("[role=dialog]").count()) await page.keyboard.press("Escape");
      const t0 = Date.now();
      const mix = await exp(page, { kind: "mix", format: "int24", tail: "silence", name: "Artist_Song_Mix_v3_24-48" }, "m");
      const secs = (Date.now() - t0) / 1000, len = mix[0].frames / mix[0].rate;
      r.note(`the 24-bit mix took ${secs.toFixed(1)} s for ${len.toFixed(1)} s of song (${(len / secs).toFixed(1)}x real time)`);
      const name = await page.evaluate(() => __sc.last.files.find((f) => f.key === "mix")?.name ?? __sc.last.name);
      r.ok("the typed file name is the file's name", /Artist_Song_Mix_v3_24-48\.wav$/.test(name ?? ""), name);
      const lufs = await measure(page, "lufs", "m:mix"), tp = await measure(page, "truePeak", "m:mix");
      r.ok("the mix is -14 LUFS integrated (±0.5), 24-bit 48 kHz", Math.abs(lufs + 14) <= 0.5 && mix[0].bits === 24 && mix[0].rate === 48000, `${db2(lufs)} LUFS, ${mix[0].bits}-bit ${mix[0].rate} Hz`);
      if (tp <= -1) r.ok("true peak at or under -1 dBTP", true, `${db2(tp)} dBTP`); else r.missing("A limiter on Main for -1 dBTP (needs a Bridge plug-in)", `${db2(tp)} dBTP without one`);
      r.skip("an MP3 copy", "Togeda makes an M4A copy instead (no MP3, LGPL encoders); this browser has no AAC encoder");
      // Stems as heard: the bus, the tracks not in it, the return.
      const stems = [bus, t.Keys, t.Vocals, t.Guitar, ret];
      const files = await exp(page, { kind: "stems", mode: "heard", format: "int24", tracks: stems }, "st");
      const busLv = await measure(page, "rms", `st:${bus}`);
      r.ok("the bus track's stem has the tracks routed into it", busLv > -40, `${db2(busLv)} dBFS`);
      await page.evaluate((keys) => __sc.sum("st:all", keys), stems.map((id) => `st:${id}`));
      const res = await measure(page, "residual", "st:mix", "st:all");
      r.ok("the stems add up to the mix, sample-aligned (-60 dB)", res <= -60, `residual ${db2(res)} dB`);
      const lens = new Set(files.filter((f) => f.key !== "mix").map((f) => f.frames));
      r.ok("every stem starts at bar 1 and has the same length", lens.size === 1, [...lens].join(", "));
      r.note(`stem names: ${files.map((f) => f.name).join(", ")}`);
      r.missing("A name template or prefix for stems (Artist_Song_Drums_v3)", "stems are named NN Track.wav");
      // Instrumental: mute the vocal, export again.
      await page.evaluate((id) => __arrange.model.setTrack(id, { mute: true }), t.Vocals);
      await exp(page, { kind: "mix", format: "int24", name: "Artist_Song_Instrumental_v3_24-48" }, "i");
      await page.evaluate(() => __sc.sum("vi", ["i:mix", `st:${__arrange.model.tracks().find((x) => x.name === "Vocals").id}`]));
      const ires = await measure(page, "residual", "st:mix", "vi");
      r.ok("the instrumental plus the vocal stem is the mix (-60 dB): track mute counts in exports", ires <= -60, `residual ${db2(ires)} dB`);
      const info = await page.evaluate(() => { const f = __sc.last.files.find((x) => /info/i.test(x.name)); return f ? f.data.text() : __sc.last.info ?? null; });
      if (info !== null) r.ok("Session info.txt lists the loudness", /LUFS/.test(info ?? ""));
      else r.skip("Session info.txt lists the plug-ins", "the zip's info file isn't in the test export");
      await r.shot(page, "delivered");
    },
  },
  {
    id: "MX-11", title: "Bring back a track deleted after Mix v3 (Bring Back Tracks)", needs: ["api"], minutes: 4,
    async run(env, r) {
      const id = await project(env, "Night Drive");
      const { page } = await open(env, { keys: "pt", project: id });
      const t = await demo(page);
      await saved(page);
      await exp(page, { kind: "stems", mode: "mixing", tracks: [t.Keys] }, "v3");
      const keysLv = await measure(page, "rms", `v3:${t.Keys}`);
      const keysClips = await page.evaluate((k) => __arrange.model.clips().filter((c) => c.span.t === k && !c.lane).length, t.Keys);
      // Mix v3 goes to the client (a named version, as History's Save Version does).
      const v3 = (await api(env, "anna", `/v1/projects/${id}/versions`, "POST", { kind: "named", name: "Mix v3" }))?.id;
      r.ok("Mix v3 is saved as a version", !!v3);
      // Later the Keys go and the Bass comes down; then the client wants the Keys back.
      await page.evaluate(({ k, b }) => { __arrange.model.deleteTrack(k); __arrange.model.setTrack(b, { volumeDb: -9 }); }, { k: t.Keys, b: t.Bass });
      await saved(page);
      await page.evaluate(() => { const c = __arrange.collab(); if (c.panel !== "history") c.togglePanel("history"); c.setHistoryTab("versions"); });
      await page.click(`[data-version-more="${v3}"]`);
      await page.click(`[data-version-bring="${v3}"]`);
      const listed = await until(page, () => document.querySelectorAll("#track-pick [data-pick]").length >= 3, null, 15000);
      r.ok("the version's ··· menu offers Bring Back Tracks…, with its tracks", listed);
      if (!listed) { await r.shot(page, "picker"); return; }
      const since = await page.evaluate(() => Object.fromEntries([...document.querySelectorAll("#track-pick [data-pick]")].map((e) => [e.textContent.replace(/(deleted since|changed since|same as now).*/, "").trim(), e.textContent.match(/deleted since|changed since|same as now/)?.[0]])));
      r.ok("it says what changed since: Keys deleted, Bass changed", since.Keys === "deleted since" && since.Bass === "changed since", JSON.stringify(since));
      r.ok("and ticks only the deleted one", (await page.textContent("#track-pick [data-act=go]")).trim() === "Bring Back 1 Track", await page.textContent("#track-pick [data-act=go]"));
      await r.shot(page, "picker");
      await page.click("#track-pick [data-act=go]");
      const back = await until(page, (n) => __arrange.model.tracks().some((x) => x.name === "Keys" && __arrange.model.clips().filter((c) => c.span.t === x.id && !c.lane).length === n), keysClips, 15000);
      r.ok("the Keys come back with their clips", back);
      r.ok("the rest stays as it is now (Bass at -9 dB)", (await page.evaluate((b) => __arrange.model.track(b).volumeDb, t.Bass)) === -9);
      const keys = await page.evaluate(() => __arrange.model.tracks().find((x) => x.name === "Keys")?.id);
      await until(page, () => __arrange.model.clips().every((c) => !c.blob || __arrange.media.get(c.blob)), null, 30000);
      await exp(page, { kind: "stems", mode: "mixing", tracks: [keys] }, "back");
      const backLv = await measure(page, "rms", `back:${keys}`);
      r.ok("and sound as in Mix v3 (±0.1 dB)", Math.abs(backLv - keysLv) <= 0.1, `${db2(backLv)} vs ${db2(keysLv)} dBFS`);
      await r.shot(page, "back");
      await page.mouse.move(5, 5);
      await page.keyboard.press("Meta+z");
      r.ok("one Cmd+Z takes them away again", await until(page, () => !__arrange.model.tracks().some((x) => x.name === "Keys")));
    },
  },
  {
    id: "MX-12", title: "Typed automation values, a Hold, and automation that follows the clips", minutes: 4,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      const t = await demo(page);
      const bar = BAR, bass = t.Bass;
      const c0 = await page.evaluate((b) => { const m = __arrange.model, c = m.clips().filter((x) => x.span.t === b && !x.lane).sort((x, y) => x.span.s - y.span.s)[0]; return { id: c.id, s: c.span.s, len: m.lengthTicks(c) }; }, bass);
      const pts = () => page.evaluate((b) => (__arrange.model.autoLane(b, "vol")?.pts ?? []).map((p) => [p.tick, Math.round(p.v * 10) / 10, p.sub]), bass);
      // Exports as heard (For Mixing stems leave the fader and its automation out).
      await exp(page, { kind: "stems", tracks: [bass] }, "a");
      // Two volume points drawn over the clip (a dip into the next phrase).
      const s1 = c0.s + Math.round(c0.len * 0.2), s2 = c0.s + Math.round(c0.len * 0.8);
      await page.evaluate(({ b, s1, s2 }) => __arrange.model.editAuto(b, "vol", { put: [{ tick: s1, v: -6 }, { tick: s2, v: -18 }] }), { b: bass, s1, s2 });
      await page.evaluate(() => { if (!__arrange.st.autoShow) __arrange.act.toggleAuto(); });
      await page.evaluate((b) => __arrange.revealTrack(b), bass);
      // Pro Tools: select the point and type its value; here the Detail View's point fields (Leo 2026-10-31).
      const first = await page.evaluate((b) => __arrange.model.autoLane(b, "vol").pts.find((p) => p.v === -6).id, bass);
      await page.evaluate(({ b, id }) => { __arrange.st.autoSel = { node: b, target: "vol", s: 0, e: 0, ids: [id] }; __arrange.act.invalidate(false); }, { b: bass, id: first });
      const panel = await until(page, () => !!document.querySelector("#point-value"));
      r.ok("the selected point's Time and Value show in the Detail View", panel && (await page.inputValue("#point-value")).includes("-6.0"));
      await page.fill("#point-value", "-9");
      await page.press("#point-value", "Enter");
      await sleep(200);
      const b1 = Math.ceil(s1 / bar); // the next bar line after the point
      await page.fill("#point-time", `${b1 + 1}.1.1`);
      await page.press("#point-time", "Enter");
      await sleep(200);
      const typed = await pts();
      r.ok("typed: -9 dB on bar " + (b1 + 1), typed.some(([tk, v]) => tk === b1 * bar && v === -9), JSON.stringify(typed));
      await page.click("#point-hold");
      await sleep(300);
      // Measured: with Hold the level stays at -9 dB until the next point, instead of ramping to -18.
      await exp(page, { kind: "stems", tracks: [bass] }, "h");
      const from = sec120(b1 * bar) + 0.1, to = sec120(s2) - 0.1;
      const vol0 = await page.evaluate((b) => __arrange.model.track(b).volumeDb ?? 0, bass); // the fader before the points
      const held = (await measure(page, "rms", `h:${bass}`, from, to)) - (await measure(page, "rms", `a:${bass}`, from, to));
      r.ok("Hold keeps -9 dB until the next point (±0.3 dB, measured)", Math.abs(held - (-9 - vol0)) <= 0.3, `${db2(held)} dB against the fader at ${vol0} dB, over ${(to - from).toFixed(1)} s`);
      // Pro Tools' Automation Follows Edit is on there by default; here it is off until turned on (Leo's pick).
      const followsOff = !(await page.evaluate(() => __arrange.st.autoFollows));
      r.note(followsOff ? "Automation Follows Edit is off by default (Pro Tools has it on)" : "Automation Follows Edit was already on");
      await command(page, "auto-follows");
      r.ok("Options › Automation Follows Edit turns on", await page.evaluate(() => __arrange.st.autoFollows));
      const before = await pts();
      await select(page, [c0.id]);
      await page.evaluate(() => { __arrange.st.autoSel = null; __arrange.st.nudge = "1"; });
      await command(page, "nudge-right");
      await sleep(300);
      const after = await pts();
      // Every point over the clip goes a bar later (Pro Tools also leaves anchor points where the clip was).
      const movedAll = before.every(([tk, v, sub]) => after.some(([t2, v2, s2]) => t2 === tk + bar && v2 === v && s2 === sub));
      r.ok("nudging the clip a bar moves its points a bar too", movedAll, `${JSON.stringify(before)} -> ${JSON.stringify(after)}`);
      await page.mouse.move(5, 5);
      await page.keyboard.press("Meta+z");
      await sleep(300);
      r.ok("one Cmd+Z puts clip and points back", JSON.stringify(await pts()) === JSON.stringify(before) && (await page.evaluate((id) => __arrange.model.clipById(id).span.s, c0.id)) === c0.s);
      await r.shot(page, "automation");
    },
  },
];
