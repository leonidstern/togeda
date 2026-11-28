// Logic producer scenarios (LP-01 to LP-10), with Togeda's Logic key set.

import { pair, insert, setGain } from "./bridge.mjs";
import { quantizeDrums } from "./drums.mjs";
import { at, clips, command, db2, demo, drag, exp, focusTimeline, habit, heads, ids, importFiles, locate, measure, open, project, range, saved, select, settle, sleep, typeInto, until } from "./lib.mjs";

const BAR = 3840; // 4/4, 960 per quarter

/** One "Lead Vox" track with the three F1 takes as take lanes (recording is hidden, so the takes are made here). */
export async function takes(env, page) {
  await importFiles(page, [1, 2, 3].map((k) => env.fix.path(`F1_Vocal_Take${k}.wav`)));
  return page.evaluate(() => {
    const a = __arrange, m = a.model, cs = m.clips().filter((c) => c.name.startsWith("F1_")).sort((x, y) => x.name.localeCompare(y.name));
    const t = cs[0].span.t;
    m.setTrack(t, { name: "Lead Vox" });
    const lanes = cs.map((c, i) => m.addLane(t, { name: `Take ${i + 1}`, by: a.sync.user, src: "F1" }, false));
    cs.forEach((c, i) => m.addClip({ track: t, tick: 0, blob: c.blob, frames: c.span.n, name: `Take ${i + 1}`, lane: lanes[i] }, false));
    m.softDelete(cs.map((c) => c.id));
    for (const x of m.tracks()) if (x.id !== t) m.deleteTrack(x.id);
    a.act.fold(t); // Show Takes
    return { track: t, lanes };
  });
}

export const scenarios = [
  {
    id: "LP-01", title: "Comp a lead vocal from takes (Quick Swipe)",
    async run(env, r) {
      const { page } = await open(env, { keys: "logic" });
      const { track, lanes } = await takes(env, page);
      await sleep(400);
      // Logic: C loops the verse (Cycle).
      await habit(page, r, { key: "c", app: "Logic", means: "Cycle on/off", does: () => page.evaluate(() => __arrange.st.loop.on || __arrange.st.loop.e > __arrange.st.loop.s) });
      await page.evaluate(() => __arrange.command("fit"));
      await sleep(300);
      // Swipe: phrase 1 from take 3, phrase 2 from take 1, then from mid bar 3 (a boundary inside a bar) take 2.
      const swipes = [[0, BAR, lanes[2]], [BAR, 2 * BAR, lanes[0]], [2 * BAR + BAR / 4, 3 * BAR, lanes[1]]];
      for (const [s, e, lane] of swipes) {
        await drag(page, `${track}/${lane}`, s, e);
        await page.keyboard.press("Alt+Shift+ArrowUp"); // Copy Selection to Main
        await sleep(200);
      }
      const plan = await page.evaluate((t) => __arrange.model.compPlan(__arrange.model.track(t)).map((p) => ({ ...p, e: Number.isFinite(p.e) ? p.e : null })), track);
      const laneAt = (tick) => plan.find((p) => tick >= p.s && (p.e === null || tick < p.e))?.lane;
      r.ok("each swipe plays from the take it was dragged on", laneAt(BAR / 2) === lanes[2] && laneAt(1.5 * BAR) === lanes[0] && laneAt(2.6 * BAR) === lanes[1],
        plan.map((p) => `${p.s}-${p.e}:${lanes.indexOf(p.lane) + 1}`).join(" "));
      const mid = plan.find((p) => p.lane === lanes[1] && p.s > 2 * BAR);
      r.ok("a comp boundary can sit inside a bar", mid?.s === 2 * BAR + BAR / 4, `boundary at tick ${mid?.s}`);
      // Hear it: the stem's note in each phrase is the chosen take's (330, 440, 550 Hz).
      await exp(page, { kind: "stems", tracks: [track] }, "c");
      const hz = env.fix.F1.hz, k = `c:${track}`;
      const heard = [];
      for (const [a, b] of [[0.2, 1.4], [2.2, 3.4], [4.6, 5.4]]) heard.push(await measure(page, "which", k, a, b, hz));
      r.ok("the comp plays take 3, then 1, then 2", JSON.stringify(heard) === "[2,0,1]", `heard takes ${heard.map((x) => x + 1).join(", ")}`);
      const clicksAt = [];
      for (const t of [2, 4.5]) clicksAt.push(await measure(page, "click", k, t));
      r.ok("no click where the comp switches takes", clicksAt.every((x) => x < 3), clicksAt.map((x) => x.toFixed(1)).join(", "));
      r.missing("Several named comps to switch between (Duplicate Comp)", "closest is Save Version");
      // Flatten: Consolidate the comp into one clip.
      await range(page, 0, 4 * BAR, [track]);
      await command(page, "consolidate");
      const flat = await until(page, (t) => __arrange.model.clips().some((c) => c.span.t === t && !c.lane && __arrange.media.get(c.blob)), track, 5000);
      if (flat) r.ok("Consolidate flattens the comp into one clip on the track", true);
      else r.missing("Flatten a comp into one clip (Flatten and Merge)", await page.evaluate(() => document.querySelector("#toast")?.textContent?.trim() ?? ""));
      await r.shot(page, "comp");
    },
  },
  {
    id: "LP-02", title: "Build a song from loops with Smart Tempo",
    async run(env, r) {
      const { page } = await open(env, { keys: "logic" });
      await importFiles(page, ["Drums_90bpm.wav", "Synth_128.wav", "BassLine.wav", "Pad_120bpm_long.wav"].map(env.fix.path));
      await until(page, () => __arrange.model.clips().filter((c) => c.warp?.on).length >= 3, null, 10000);
      const got = await page.evaluate(() => __arrange.model.clips().map((c) => ({ id: c.id, name: c.name, t: c.span.t, on: !!c.warp?.on, wb: c.wb, bars: __arrange.model.lengthTicks(c) / 3840 })));
      const by = (n) => got.find((c) => c.name.startsWith(n));
      const tempos = { Drums_90bpm: 90, Synth_128: 128, BassLine: 100 };
      for (const [n, bpm] of Object.entries(tempos)) {
        const c = by(n);
        r.ok(`${n} comes in warped at ${bpm} BPM`, c?.on && Math.abs(c.wb - bpm) < 0.5, c ? `${c.wb} BPM, ${c.bars.toFixed(2)} bars` : "missing");
      }
      r.ok("the 45 s loop comes in at its own speed", !by("Pad_120bpm_long").on);
      await page.evaluate((id) => __arrange.act.warp(id, true), by("Pad_120bpm_long").id);
      const padWarped = await until(page, (id) => { const c = __arrange.model.clips().find((x) => x.id === id); return c?.warp?.on && c.wb; }, by("Pad_120bpm_long").id, 20000);
      const pad = await page.evaluate((id) => __arrange.model.clips().find((x) => x.id === id)?.wb, by("Pad_120bpm_long").id);
      r.ok("Warp on the long loop finds 120 BPM", padWarped && Math.abs(pad - 120) < 0.5, `${pad} BPM`);
      // 16 bars: Cmd+D on the drums (three times), the loop corner on the others.
      await select(page, [by("Drums_90bpm").id]);
      await focusTimeline(page);
      for (let i = 0; i < 3; i++) { await page.keyboard.press("Meta+d"); await sleep(150); }
      r.note("Logic's Cmd+R (Repeat) is the browser's reload, so it isn't pressed; Togeda uses Cmd+D and the loop corner.");
      await page.evaluate((list) => { for (const id of list) __arrange.model.loopClip(id, 16 * 3840); }, [by("Synth_128").id, by("BassLine").id]);
      await sleep(300);
      const ends = await page.evaluate(() => { const m = __arrange.model, out = {}; for (const c of m.clips()) { const n = m.track(c.span.t).name; out[n] = Math.max(out[n] ?? 0, c.span.s + m.lengthTicks(c)); } return out; });
      const filled = ["Drums_90bpm", "Synth_128", "BassLine"].every((n) => Math.abs(ends[n] - 16 * BAR) <= 2);
      r.ok("the three loops run to bar 17", filled, Object.entries(ends).map(([n, e]) => `${n} ${(e / BAR).toFixed(2)}`).join(", "));
      // Tempo 110, typed in the toolbar.
      await typeInto(page, "#bpm", "110");
      const dialog = await page.locator("[role=dialog]").count();
      r.ok("typing 110 sets the tempo without a confirm dialog", (await page.evaluate(() => __arrange.model.bpm())) === 110 && !dialog, `${await page.evaluate(() => __arrange.model.bpm())} BPM, dialogs ${dialog}`);
      await until(page, () => !__arrange.engine.warps.working(), null, 30000);
      await sleep(500);
      const beat = 60 / 110;
      await exp(page, { kind: "stems", tracks: [by("Drums_90bpm").t, by("BassLine").t] }, "l");
      const dOn = await measure(page, "onsets", `l:${by("Drums_90bpm").t}`, -20, 0.2);
      const bOn = await measure(page, "onsets", `l:${by("BassLine").t}`, -20, 0.2);
      const off = (list) => list.slice(0, 32).map((t) => Math.abs(t - Math.round(t / beat) * beat) * 1000);
      const worst = (x) => Math.max(0, ...x);
      r.ok("at 110 BPM the drum loop's hits land on the beat (10 ms)", dOn.length >= 28 && worst(off(dOn)) <= 10, `${dOn.length} hits, worst ${worst(off(dOn)).toFixed(1)} ms`);
      r.ok("and the bass loop's too: no flam between them", bOn.length >= 28 && worst(off(bOn)) <= 10, `${bOn.length} hits, worst ${worst(off(bOn)).toFixed(1)} ms`);
      // Pitch: the synth loop's 880 Hz click, inside one click (Re-Pitch would make it 880 x 110/128 = 756 Hz).
      await exp(page, { kind: "stems", tracks: [by("Synth_128").t] }, "p");
      const sOn = (await measure(page, "onsets", `p:${by("Synth_128").t}`, -20, 0.2))[1];
      const pitch = [await measure(page, "tone", `p:${by("Synth_128").t}`, sOn + 0.002, sOn + 0.032, 880), await measure(page, "tone", `p:${by("Synth_128").t}`, sOn + 0.002, sOn + 0.032, 756)];
      r.ok("the pitch stays (the 880 Hz click is still 880 Hz)", pitch[0] > pitch[1] + 6, `${db2(pitch[0])} vs ${db2(pitch[1])} dB`);
      await r.shot(page, "loops");
    },
  },
  {
    id: "LP-03", title: "Tighten live multitrack drums (Flex Time)", minutes: 5,
    async run(env, r) {
      const { page } = await open(env, { keys: "logic" });
      // Logic: select the regions, Q to quantize (Togeda: Quantize Audio on a range over all six).
      await quantizeDrums(env, page, r, { grid: 480, gridName: "1/8", habitKey: { key: "q", app: "Logic", means: "Quantize" } });
      r.missing("Quantize strength on a group with transient markers you can fix (Flex)", "Quantize Audio has strength, but no per-hit marker edit");
    },
  },
  {
    id: "LP-04", title: "Arrange with sections, Cut and Insert Time",
    async run(env, r) {
      const { page } = await open(env, { keys: "logic" });
      const t = await demo(page);
      // Two automation points to follow: Bass at bar 25 (in Chorus 2) and bar 31 (in the Outro); the loop on the Outro.
      await page.evaluate(({ id }) => __arrange.model.editAuto(id, "vol", { put: [{ tick: 24 * 3840 + 3840, v: -6 }, { tick: 30 * 3840, v: -3 }] }), { id: t.Bass });
      await page.evaluate(() => __arrange.act.setLoop(28 * 3840, 32 * 3840));
      // Add "Chorus 2" at bar 25 with the Logic key (Option+'), typing its name.
      await locate(page, 24 * BAR);
      await focusTimeline(page);
      await page.keyboard.press("Alt+Quote");
      await sleep(300);
      const editing = await page.evaluate(() => !!__arrange.st.inlineEdit);
      if (editing) { await page.keyboard.press("ControlOrMeta+a"); await page.keyboard.type("Chorus 2"); await page.keyboard.press("Enter"); }
      await sleep(200);
      const names = () => page.evaluate(() => __arrange.model.sections().map((s) => `${s.name}@${s.start / 3840}`));
      r.ok("Option+' adds a section at the playhead and its name can be typed", (await names()).includes("Chorus 2@24"), (await names()).join(" "));
      const all = Object.values(await ids(page)).filter((id) => id !== (t.Main ?? ""));
      const tracks = await page.evaluate(() => __arrange.model.tracks().map((x) => x.id));
      // Logic moves automation with its regions; Togeda's Automation Follows Edit is off until turned on (Leo 2026-10-31).
      if (!(await page.evaluate(() => __arrange.st.autoFollows))) { await command(page, "auto-follows"); r.note("Turned on Automation Follows Edit (Logic moves automation with regions by default)"); }
      // A third chorus: make room after Chorus 2 (Insert Silence over the Outro's first 4 bars), then Cmd+D on Chorus 2.
      await range(page, 28 * BAR, 32 * BAR, tracks);
      await focusTimeline(page);
      await page.keyboard.press("Meta+i");
      await sleep(300);
      await range(page, 24 * BAR, 28 * BAR, tracks);
      await page.keyboard.press("Meta+d");
      await sleep(300);
      const copied = await page.evaluate(() => __arrange.model.clips().filter((c) => !c.lane && c.span.s >= 28 * 3840 && c.span.s < 32 * 3840).length);
      r.ok("Insert Silence and Cmd+D copy Chorus 2's clips into the new bars", copied >= 3, `${copied} clips in bars 29-32`);
      const third = (await names()).find((n) => n.endsWith("@28"));
      if (third) r.ok("the copy is a section of its own", true, third); else r.missing("Copying a range makes it a section (Logic's arrangement marker copy)", "added by hand");
      if (!third) await page.evaluate(() => __arrange.model.addMarker(28 * 3840, "Chorus 3"));
      const autoCopied = await page.evaluate((id) => __arrange.model.autoLane(id, "vol")?.pts.some((p) => p.tick === 29 * 3840), t.Bass);
      if (autoCopied) r.ok("automation copies with the clips", true); else r.missing("Automation copies with a range (Cmd+D)", "only clips are copied");
      // Delete half of Verse 2 (bars 23-24) with Logic's Delete and Move (Ctrl+Cmd+X).
      await range(page, 22 * BAR, 24 * BAR, tracks);
      await focusTimeline(page);
      await page.keyboard.press("Control+Meta+x");
      await sleep(300);
      // Two empty bars before the Outro (now at bar 31): Insert Silence.
      const outro = await page.evaluate(() => __arrange.model.sections().find((s) => s.name === "Outro").start);
      await range(page, outro, outro + 2 * BAR, tracks);
      await page.keyboard.press("Meta+i");
      await sleep(300);
      const end = await page.evaluate(() => __arrange.model.songEndTick() / 3840);
      r.ok("the song is 32 + 4 - 2 + 2 = 36 bars", Math.abs(end - 36) < 0.01, `${end} bars`);
      const want = ["Intro@0", "Verse@4", "Chorus@12", "Verse 2@20", "Chorus 2@22", "Chorus 3@26", "Outro@32"];
      r.ok("sections keep their names and move with the song", JSON.stringify(await names()) === JSON.stringify(want), (await names()).join(" "));
      const pts = await page.evaluate((id) => __arrange.model.autoLane(id, "vol").pts.map((p) => p.tick / 3840).sort((a, b) => a - b), t.Bass);
      r.ok("automation moves with the edits (bar 25 -> 23, bar 31 -> 35)", pts.includes(23) && pts.includes(34), pts.join(", "));
      const loop = await page.evaluate(() => [__arrange.st.loop.s / 3840, __arrange.st.loop.e / 3840]);
      r.ok("the loop follows the Outro", loop[0] === 32 && loop[1] === 36, loop.join("-"));
      await page.evaluate(() => __arrange.command("fit"));
      await r.shot(page, "arranged");
    },
  },
  {
    id: "LP-05", title: "Split, join, clip gain and fades",
    async run(env, r) {
      const { page } = await open(env, { keys: "logic" });
      await importFiles(page, [env.fix.path("F1_Vocal_Take1.wav")]);
      const [c0] = await clips(page);
      await exp(page, { kind: "stems", mode: "mixing", tracks: [c0.t] }, "a");
      await select(page, [c0.id]);
      // Around the loud phrase in bar 5: 0.5 s and 1.0 s into it.
      const s = 4 * BAR + BAR / 4, e = 4 * BAR + BAR / 2;
      await locate(page, s);
      await habit(page, r, { key: "Meta+t", app: "Logic", means: "Split at Playhead", does: async () => (await clips(page)).length === 2 });
      await select(page, [c0.id]);
      await focusTimeline(page);
      await page.keyboard.press("Meta+e");
      await sleep(200);
      await locate(page, e);
      await select(page, (await clips(page)).map((c) => c.id));
      await page.keyboard.press("Meta+e");
      await sleep(200);
      const pieces = await clips(page);
      r.ok("Cmd+E twice cuts the phrase out", pieces.length === 3, pieces.map((c) => c.s).join(", "));
      const middle = pieces.find((c) => c.s === s);
      await select(page, [middle.id]);
      await sleep(200);
      await typeInto(page, "#clip-gain", "-3");
      await typeInto(page, "#fade-in", "10");
      await typeInto(page, "#fade-out", "10");
      const set = await page.evaluate((id) => { const c = __arrange.model.clips().find((x) => x.id === id); return { g: c.gainDb, f: c.fades }; }, middle.id);
      r.ok("Clip View sets the gain and both fades", set.g === -3 && set.f?.[0] === 480 && set.f?.[1] === 480, JSON.stringify(set));
      await exp(page, { kind: "stems", mode: "mixing", tracks: [c0.t] }, "b");
      const k = (x) => `${x}:${c0.t}`;
      const sec = (tick) => tick / 1920; // 120 BPM: 1920 ticks a second
      const d = (await measure(page, "rms", k("b"), sec(s) + 0.05, sec(e) - 0.05)) - (await measure(page, "rms", k("a"), sec(s) + 0.05, sec(e) - 0.05));
      r.ok("the phrase is 3 dB down in the export (±0.1)", Math.abs(d + 3) <= 0.1, `${db2(d)} dB`);
      const cl = [await measure(page, "click", k("b"), sec(s)), await measure(page, "click", k("b"), sec(e))];
      r.ok("no click at the two cuts", cl.every((x) => x < 3), cl.map((x) => x.toFixed(1)).join(", "));
      // An accidental split at bar 11, then Logic's Cmd+J (Join; Heal in Togeda).
      await locate(page, 10 * BAR + 100);
      const last = (await clips(page)).at(-1);
      await select(page, [last.id]);
      await focusTimeline(page);
      await page.keyboard.press("Meta+e");
      await sleep(200);
      const n = (await clips(page)).length;
      await select(page, (await clips(page)).filter((c) => c.s > s).map((c) => c.id));
      await focusTimeline(page);
      await page.keyboard.press("Meta+j");
      await sleep(200);
      r.ok("Cmd+J joins the accidental split", n === 4 && (await clips(page)).length === 3, `${n} -> ${(await clips(page)).length} clips`);
      await select(page, [middle.id]);
      await habit(page, r, { key: "z", app: "Logic", means: "Zoom to selection (toggle)", does: () => page.evaluate(() => __arrange.st.pxPerTick > 0.3) });
      await habit(page, r, { key: "Control+z", app: "Logic", means: "Zoom back (toggle)", does: () => page.evaluate(() => __arrange.st.pxPerTick < 0.3) });
      await r.shot(page, "edited");
    },
  },
  {
    id: "LP-06", title: "Summing stack for backing vocals with a bus compressor", needs: ["bridge"],
    async run(env, r) {
      const { page } = await open(env, { keys: "logic" });
      const t = await demo(page);
      const bgv = [t.Keys, t.Vocals, t.Guitar];
      // Select the three (click, Cmd-click), then Logic's Shift+Cmd+D (Create Track Stack).
      await heads(page, bgv);
      const grouped = () => page.evaluate(() => __arrange.model.tracks().find((x) => x.group)?.id);
      await habit(page, r, { key: "Meta+Shift+d", app: "Logic", means: "Create Track Stack", does: grouped });
      if (!(await grouped())) { await heads(page, bgv); await page.keyboard.press("Meta+g"); await sleep(300); }
      const g = await grouped();
      r.ok("Cmd+G sums the three in a group track", !!g && (await page.evaluate((g) => __arrange.model.tracks().filter((x) => x.parent === g).length, g)) === 3);
      await page.evaluate((g) => __arrange.act.rename(g, "BGV"), g);
      r.ok("the paired Bridge", await pair(page, env, g));
      r.ok("a compressor (Test Gain) runs on the group", await insert(page, g, ["Test Gain"]));
      await setGain(page, g, 0.25);
      await exp(page, { kind: "stems", tracks: [g] }, "a");
      await page.evaluate((g) => __arrange.act.volume(g, -2, true), g);
      await exp(page, { kind: "stems", tracks: [g] }, "b");
      const d = (await measure(page, "rms", `b:${g}`)) - (await measure(page, "rms", `a:${g}`));
      r.ok("the group's fader turns the sum down 2 dB", Math.abs(d + 2) < 0.05, `${db2(d)} dB`);
      // Gain reduction on the card while playing (Track View open on the group).
      await page.click(`.th[data-track="${g}"] .name`);
      await locate(page, 12 * BAR);
      await page.evaluate(() => __arrange.play());
      await sleep(2500);
      const gr = await page.evaluate((g) => { let m = 0; for (const [k, l] of __arrange.bridge.levels) if (k.startsWith(`${g}|`)) for (const x of l) if (x.gr !== null) m = Math.min(m, x.gr); return m; }, g);
      await page.evaluate(() => __arrange.stop());
      r.ok("the compressor shows gain reduction", gr < -1, `${db2(gr)} dB`);
      // Mute the group: the three are silent in the mix.
      await page.evaluate(({ g, others }) => { const m = __arrange.model; m.setTrack(g, { mute: true }); for (const x of others) m.setTrack(x, { mute: true }); }, { g, others: [t.Drums, t.Bass] });
      await exp(page, { kind: "mix" }, "m");
      r.ok("muting the group silences all three", (await measure(page, "rms", "m:mix")) < -100, `${db2(await measure(page, "rms", "m:mix"))} dB`);
      await page.evaluate(({ g, others }) => { const m = __arrange.model; m.setTrack(g, { mute: false }); for (const x of others) m.setTrack(x, { mute: false }); }, { g, others: [t.Drums, t.Bass] });
      await page.click(`[data-group-fold="${g}"]`);
      await sleep(200);
      const shown = await page.evaluate(() => [...document.querySelectorAll("#headers .th[data-track]")].map((e) => e.dataset.track));
      r.ok("the group folds to one row", shown.includes(g) && !bgv.some((x) => shown.includes(x)));
      await r.shot(page, "stack");
    },
  },
  {
    id: "LP-07", title: "Bounce in Place and Freeze an amp-sim guitar", needs: ["bridge"],
    async run(env, r) {
      const { page } = await open(env, { keys: "logic" });
      const t = await demo(page);
      r.ok("the paired Bridge", await pair(page, env, t.Guitar));
      r.ok("an amp sim (Test Gain) runs on the guitar", await insert(page, t.Guitar, ["Test Gain"]));
      await setGain(page, t.Guitar, 0.25);
      await exp(page, { kind: "stems", tracks: [t.Guitar] }, "p");
      await select(page, (await clips(page, "Guitar")).map((c) => c.id));
      await habit(page, r, { key: "Control+b", app: "Logic", means: "Bounce Regions in Place", does: () => page.evaluate(() => __arrange.model.tracks().some((x) => x.name.endsWith("Committed"))) });
      // Commit Track from the header's menu.
      await page.click(`#headers .th[data-track="${t.Guitar}"]`, { button: "right", position: { x: 60, y: 8 } });
      await page.getByRole("menuitem", { name: "Commit Track" }).click();
      const made = await until(page, () => __arrange.model.tracks().some((x) => x.name === "Guitar Committed") && __arrange.model.clips().some((c) => __arrange.model.track(c.span.t)?.name === "Guitar Committed" && __arrange.media.get(c.blob)), null, 40000);
      r.ok("Commit Track makes Guitar Committed under the guitar", made);
      const c = await page.evaluate(() => { const m = __arrange.model, x = m.tracks().find((y) => y.name === "Guitar Committed"), o = m.tracks().find((y) => y.name === "Guitar"); return { id: x?.id, mute: o.mute, off: o.fx.every((s) => s.bypass) }; });
      r.ok("the original is muted with its plug-ins off", c.mute && c.off);
      await sleep(800);
      await exp(page, { kind: "stems", tracks: [c.id], plugins: "off" }, "c");
      const res = await measure(page, "residual", `p:${t.Guitar}`, `c:${c.id}`, 0, true);
      r.ok("the committed track nulls against the printed original (-60 dB)", res <= -60, `residual ${db2(res)} dB`);
      const len = await page.evaluate(() => ({ a: __sc.seconds(Object.keys(__sc.store).find((k) => k.startsWith("p:") && !k.endsWith(":mix"))), b: __sc.seconds(Object.keys(__sc.store).find((k) => k.startsWith("c:") && !k.endsWith(":mix"))) }));
      r.note(`stems ${len.a.toFixed(2)} s and ${len.b.toFixed(2)} s long (the tail is in the committed clip)`);
      await focusTimeline(page);
      await page.keyboard.press("Meta+z");
      await sleep(400);
      const undone = await page.evaluate(() => { const m = __arrange.model, o = m.tracks().find((y) => y.name === "Guitar"); return !m.tracks().some((y) => y.name === "Guitar Committed") && !o.mute; });
      r.ok("one Cmd+Z undoes the commit", undone);
      r.missing("Freeze: a render on the same track with its plug-ins kept live", "Commit Track only");
      await r.shot(page, "committed");
    },
  },
  {
    id: "LP-08", title: "Latch vocal rides, then bounce to a loudness target", minutes: 5,
    async run(env, r) {
      const { page } = await open(env, { keys: "logic" });
      const t = await demo(page);
      await exp(page, { kind: "stems", tracks: [t.Vocals] }, "a");
      // A: automation; the vocal's lane on Latch; ride +2 dB from the Chorus (bar 13) on, stop at bar 15.
      await focusTimeline(page);
      await page.keyboard.press("a");
      await page.evaluate((id) => __arrange.act.autoMode(id, "latch"), t.Vocals);
      await locate(page, 11.5 * BAR);
      await page.evaluate(() => __arrange.play());
      await page.waitForFunction(() => __arrange.engine.position?.() >= 0 || true);
      await until(page, () => __arrange.st && __arrange.scene().playhead >= 12 * 3840, null, 6000);
      await page.evaluate((id) => __arrange.act.volume(id, 2, false), t.Vocals);
      const through = await until(page, () => __arrange.scene().playhead >= 14.5 * 3840, null, 8000);
      const stoppedAt = await page.evaluate(() => __arrange.scene().playhead / 3840);
      await page.evaluate((id) => __arrange.act.volume(id, 2, true), t.Vocals);
      // Said on its own, so a run where the playhead stops moving doesn't read as a ride that isn't heard.
      r.ok("playback runs on through the ride (bar 12 to 14.5)", through, through ? "" : `the playhead stopped moving at bar ${(stoppedAt + 1).toFixed(2)}`);
      await page.evaluate(() => __arrange.stop());
      await page.evaluate((id) => __arrange.act.autoMode(id, "read"), t.Vocals);
      await sleep(300);
      const pts = await page.evaluate((id) => __arrange.model.autoLane(id, "vol")?.pts.map((p) => [p.tick, +p.v.toFixed(2)]) ?? [], t.Vocals);
      r.ok("Latch writes the ride", pts.some(([, v]) => Math.abs(v - 2) < 0.05), `${pts.length} points`);
      await exp(page, { kind: "stems", tracks: [t.Vocals] }, "b");
      const sec = (b) => (b * BAR) / 1920;
      const d = (await measure(page, "rms", `b:${t.Vocals}`, sec(13), sec(14))) - (await measure(page, "rms", `a:${t.Vocals}`, sec(13), sec(14)));
      r.ok("the ride is heard in the export (+2 dB in the chorus)", Math.abs(d - 2) <= 0.3, `${db2(d)} dB; points ${JSON.stringify(pts.map(([tk, v]) => [+(tk / BAR).toFixed(2), v]))}`);
      r.missing("Write mode", "Latch and Touch only");
      // Loudness: Main's readout while playing 8 s vs the export of the same bars.
      await page.evaluate(() => __arrange.engine.loudness(true));
      await locate(page, 16 * BAR);
      await page.evaluate(() => __arrange.play());
      await until(page, () => __arrange.scene().playhead >= 20 * 3840, null, 15000);
      const live = await page.evaluate(() => __arrange.engine.loudness(false));
      await page.evaluate(() => __arrange.stop());
      await exp(page, { kind: "mix", range: "bars", bars: [16 * BAR, 20 * BAR] }, "l");
      const off = await measure(page, "lufs", "l:mix");
      const liveI = live?.integrated ?? live?.i ?? NaN;
      r.ok("Main's loudness readout matches the export (1 LU)", Math.abs(liveI - off) <= 1, `readout ${db2(liveI)}, export ${db2(off)} LUFS`);
      // To -14 LUFS with Main's fader (no limiter by default), then print 24-bit WAV + M4A.
      await exp(page, { kind: "mix" }, "s");
      const song = await measure(page, "lufs", "s:mix");
      await page.evaluate((db) => __arrange.model.setMasterVolume(db), -14 - song);
      const files = await exp(page, { kind: "mix", format: "int24" }, "f");
      const lufs = await measure(page, "lufs", "f:mix"), tp = await measure(page, "truePeak", "f:mix");
      r.ok("the 24-bit mix measures -14 LUFS (±0.5) after Main's fader", Math.abs(lufs + 14) <= 0.5 && files.find((f) => f.key === "mix")?.bits === 24, `${db2(lufs)} LUFS`);
      const m4a = await page.evaluate(async () => { try { await __sc.export({ kind: "mix", format: "int24", m4a: true }, "m"); return __sc.last.m4a ? "ok" : "none"; } catch (e) { return String(e.message ?? e); } });
      if (/AudioEncoder|codec/i.test(m4a)) r.skip("an M4A copy comes with it", "this browser has no AAC encoder (run with Chrome)");
      else r.ok("an M4A copy comes with it", m4a === "ok", m4a);
      if (tp <= -1) r.ok("true peak at or under -1 dBTP", true, `${db2(tp)} dBTP`); else r.missing("A limiter on Main for -1 dBTP (needs a Bridge plug-in)", `${db2(tp)} dBTP without one`);
    },
  },
  {
    id: "LP-09", title: "Send the chorus drums and bass as their own project for a remix (Save as New Project)", needs: ["api"], minutes: 4,
    async run(env, r) {
      const night = await project(env, "Night Drive");
      const { page } = await open(env, { keys: "logic", project: night });
      const t = await demo(page);
      await saved(page);
      // The chorus is bars 13 to 20 (ticks 12 to 20 bars in).
      const s = 12 * BAR, e = 20 * BAR, from = s / 1920 + 0.1, to = e / 1920 - 0.1;
      await exp(page, { kind: "stems", mode: "mixing", tracks: [t.Drums, t.Bass] }, "src");
      const srcLv = [await measure(page, "rms", `src:${t.Drums}`, from, to), await measure(page, "rms", `src:${t.Bass}`, from, to)];
      await page.evaluate(({ d, b, s, e }) => { const st = __arrange.st; st.selectedTrack = d; st.trackSel = [d, b]; st.range = { s, e, tracks: [d, b] }; __arrange.act.invalidate(); }, { d: t.Drums, b: t.Bass, s, e });
      await page.click(`.th[data-track="${t.Drums}"] .name`, { button: "right" });
      await page.click("[data-menu=save-as-project]");
      const sheet = await until(page, () => /Drums and Bass/.test(document.querySelector("#save-as-project")?.textContent ?? ""));
      r.ok("the track menu's Save as New Project… names the two tracks", sheet, (await page.textContent("#save-as-project").catch(() => "")).slice(0, 120));
      if (!sheet) { await r.shot(page, "sheet"); return; }
      r.ok("Only the selection is ticked, named in bars", await page.isChecked("#save-as-project [data-only-range] input") && /bars 13 to 20/.test(await page.textContent("#save-as-project [data-only-range]")), await page.textContent("#save-as-project [data-only-range]"));
      await page.fill("#save-as-name", "Night Drive chorus (remix)");
      await r.shot(page, "sheet");
      await page.click("#save-as-project [data-act=create]");
      const opened = await until(page, (n) => !location.href.includes(n), night, 30000);
      await until(page, () => window.__arrange?.status().joined, null, 30000);
      r.ok("it opens the new project", opened);
      const cut = await until(page, ({ s, e }) => { const m = __arrange.model; return m.tracks().map((x) => x.name).sort().join(",") === "Bass,Drums" && m.clips().length > 0 && m.clips().every((c) => c.span.s >= s && c.span.s + m.lengthTicks(c) <= e + 1); }, { s, e }, 30000);
      r.ok("with only Drums and Bass, cut to the chorus at its own bars", cut, JSON.stringify(await page.evaluate(() => __arrange.model.tracks().map((x) => x.name))));
      const here = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((x) => [x.name, x.id])));
      await until(page, () => __arrange.scene().clips.every((c) => !c.pending && c.wave), null, 30000);
      await exp(page, { kind: "stems", mode: "mixing", tracks: [here.Drums, here.Bass] }, "dst");
      const dstLv = [await measure(page, "rms", `dst:${here.Drums}`, from, to), await measure(page, "rms", `dst:${here.Bass}`, from, to)];
      r.ok("the chorus sounds as in the song (±0.1 dB)", dstLv.every((x, i) => Math.abs(x - srcLv[i]) <= 0.1), dstLv.map((x, i) => `${db2(x)} vs ${db2(srcLv[i])}`).join(", "));
      await r.shot(page, "remix");
    },
  },
  {
    id: "LP-10", title: "Slip the bass inside its region and stretch it to fill a bar", minutes: 3,
    async run(env, r) {
      const { page } = await open(env, { keys: "logic" });
      const t = await demo(page);
      const bass = t.Bass;
      const c0 = await page.evaluate((b) => __arrange.model.clips().find((c) => c.span.t === b && !c.lane).id, bass);
      // A 4-bar bass region cut from bar 2 of its audio, so the audio can slide both ways.
      await page.evaluate(({ id, b }) => { const m = __arrange.model, c = m.clipById(id), f = Math.round(m.srcPerTick(c) * b); m.setSpan(id, { ...c.span, o: f, n: 4 * f }); }, { id: c0, b: BAR });
      await page.evaluate((id) => __arrange.revealTrack(id), bass);
      await sleep(300);
      const now = () => page.evaluate((id) => { const m = __arrange.model, c = m.clipById(id); return { ...c.span, len: m.lengthTicks(c), on: !!c.warp?.on, wb: c.wb }; }, c0);
      const s0 = await now();
      const mid = s0.s + s0.len / 2;
      const dragWith = async (mods, a, b) => {
        for (const k of mods) await page.keyboard.down(k);
        await page.mouse.move(a.x, a.y); await page.mouse.down(); await page.mouse.move(b.x, b.y, { steps: 8 });
        const info = await page.evaluate(() => document.querySelector("#info-text")?.textContent ?? "");
        await page.mouse.up();
        for (const k of [...mods].reverse()) await page.keyboard.up(k);
        await sleep(200);
        return info;
      };
      // Logic's slip is Option+Cmd-drag: what does it do here?
      const count = () => page.evaluate(() => __arrange.model.clips().length);
      const n0 = await count();
      const habitSlip = await dragWith(["Alt", "Meta"], await at(page, mid, bass, 0.6), await at(page, mid + BAR / 2, bass, 0.6));
      const h = await now(), n1 = await count();
      r.note(`Logic's Option+Cmd-drag: ${h.o !== s0.o ? "slipped the audio" : n1 !== n0 ? "copied the region" : h.s !== s0.s ? "moved the region" : "no edit"}${habitSlip ? ` ("${habitSlip.slice(0, 60)}")` : ""}`);
      if (h.s !== s0.s || h.o !== s0.o || h.t !== s0.t || n1 !== n0) { await page.mouse.move(5, 5); await page.keyboard.press("Meta+z"); await sleep(300); }
      await page.evaluate((id) => __arrange.revealTrack(id), bass);
      // Togeda: Control+Cmd-drag inside the clip slips the audio (Leo 2026-10-31).
      const slipInfo = await dragWith(["Control", "Meta"], await at(page, mid, bass, 0.6), await at(page, mid - BAR / 2, bass, 0.6));
      const s1 = await now();
      r.ok("Control+Cmd-drag slips the audio inside the region", s1.o !== s0.o, `offset ${s0.o} -> ${s1.o} frames`);
      r.ok("the region keeps its place and length", s1.s === s0.s && s1.n === s0.n && s1.t === s0.t);
      r.ok("the info bar says what the drag does", /inside the clip/.test(slipInfo), slipInfo);
      await page.mouse.move(5, 5);
      await page.keyboard.press("Meta+z");
      await sleep(300);
      r.ok("one Cmd+Z puts the audio back", (await now()).o === s0.o);
      // The bar after the region is silent; stretch the region's end into it (Logic: Option-drag the end; Togeda: Control+Cmd on the edge).
      const end = s0.s + s0.len;
      await exp(page, { kind: "stems", mode: "mixing", tracks: [bass] }, "a");
      const e1 = await at(page, end, bass, 0.6), e2 = await at(page, end + BAR, bass, 0.6);
      const stretchInfo = await dragWith(["Control", "Meta"], { x: e1.x - 2, y: e1.y }, { x: e2.x - 2, y: e2.y });
      const s2 = await now();
      r.ok("Control+Cmd on the end stretches the region a bar longer, the start stays", Math.abs(s2.len - (s0.len + BAR)) <= BAR / 32 && s2.s === s0.s, `${(s0.len / BAR).toFixed(2)} -> ${(s2.len / BAR).toFixed(2)} bars`);
      r.ok("the same audio, warped to fit, and the info bar shows the stretch", s2.o === s0.o && s2.n === s0.n && s2.on && /Stretch to \d/.test(stretchInfo), stretchInfo);
      const gap = [end / 1920 + 0.1, (end + BAR) / 1920 - 0.1];
      const was = await measure(page, "rms", `a:${bass}`, ...gap);
      // The stretched audio is rendered in the background: up to 15 s for it.
      let is = -Infinity, waited = 0;
      for (; waited < 15 && is <= -40; waited++) {
        await until(page, () => !__arrange.engine.warps.working(), null, 30000);
        await exp(page, { kind: "stems", mode: "mixing", tracks: [bass] }, "b");
        is = await measure(page, "rms", `b:${bass}`, ...gap);
        if (is <= -40) await sleep(1000);
      }
      r.ok("the bar after it now plays the bass (measured)", was < -80 && is > -40, `${db2(was)} -> ${db2(is)} dBFS${waited > 1 ? `, after ${waited} exports` : ""}`);
      await r.shot(page, "stretched");
    },
  },
];
