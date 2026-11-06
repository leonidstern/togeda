// Film/TV re-recording and dialog mixer scenarios (PO-01 to PO-07), Pro Tools
// key set, on the F6 picture (23.976 fps from 00:59:58:00); PO-07 on the Demo
// Song, with a second person.

import { pair } from "./bridge.mjs";
import { addCut, addVideo, beepAt, FPS, fsec, goTc, guide, spot, startSec, tc } from "./picture.mjs";
import { at, clips, command, comment, db2, demo, exp, focusTimeline, habit, importFiles, locate, measure, open, range, sec2tick, select, sleep, tick2sec, until } from "./lib.mjs";

const frames = (s) => s * FPS;
const off = (a, b) => (a - b) * FPS; // seconds apart, in frames
/** Onsets of a track's exported stem (seconds). */
const onsetsOf = async (page, tag, track, thr = -20, gap = 0.1) => measure(page, "onsets", `${tag}:${track}`, thr, gap);
const nearest = (list, t) => list.reduce((b, x) => (Math.abs(x - t) < Math.abs(b - t) ? x : b), Infinity);
/** A new empty track with a name (the name field opens as it's made). */
async function newTrack(page, name) {
  await command(page, "new-track");
  await sleep(150);
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type(name);
  await page.keyboard.press("Enter");
  await sleep(150);
  return page.evaluate((n) => __arrange.model.tracks().find((t) => t.name === n)?.id, name);
}

export const scenarios = [
  {
    id: "PO-01", title: "Set up a session to picture: start timecode, 2-pop, video, guide", needs: ["picture"], minutes: 5,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      await addVideo(page, env.fix.path("F6_Picture_v1.mp4"));
      const v = await page.evaluate(() => ({ v: __arrange.model.video(), rate: __arrange.model.videoRate(), tc: document.querySelector("#timecode")?.textContent }));
      r.ok("Add Video reads the start timecode 00:59:58:00", v.v.tc === (59 * 60 + 58) * 24 && v.tc === "00:59:58:00", `${v.v.tc} frames, toolbar ${v.tc}`);
      r.ok("and the frame rate 23.976", Math.abs(v.rate.fps - FPS) < 1e-6 && !v.rate.df, String(v.rate.fps));
      const truth = env.fix.F6.cuts.filter((f) => f > 0);
      const found = await page.evaluate(() => __arrange.model.videoCuts());
      const hit = truth.filter((f) => found.some((s) => Math.abs(frames(s) - f) <= 1.01)), extra = found.filter((s) => !truth.some((f) => Math.abs(frames(s) - f) <= 1.01));
      r.ok("cut marks on every cut and nowhere else", hit.length === truth.length && !extra.length, `${hit.length} of ${truth.length} found, ${extra.length} false`);
      // + Guide Audio; the 2-pop's beep against its white frame (frame 0).
      const g = await guide(page);
      await exp(page, { kind: "stems", mode: "mixing", tracks: [g] }, "g");
      const on = await onsetsOf(page, "g", g, -35, 0.02);
      r.ok("the guide's 2-pop beep is on the white frame (0 frames)", Math.abs(off(on[0] ?? 99, beepAt(0))) < 0.5, `${(off(on[0] ?? 99, 0)).toFixed(2)} frames`);
      r.ok("the guide's beeps sit on the cuts after it", [48, 168, 360].every((f) => Math.abs(nearest(on, beepAt(f)) - beepAt(f)) < 0.002), [48, 168, 360].map((f) => `${off(nearest(on, beepAt(f)), fsec(f)).toFixed(2)} f`).join(", "));
      r.missing("A tone generator for the 2-pop (AudioSuite Signal Generator)", "import a beep file and Spot it");
      // Pro Tools: Cmd+9 is the Video window.
      const shown = () => page.evaluate(() => !!document.querySelector("#picture-window video") && getComputedStyle(document.querySelector("#picture-window")).display !== "none");
      const before = await shown();
      await habit(page, r, { key: "Meta+9", app: "Pro Tools", means: "Video window", does: async () => (await shown()) !== before });
      // FFOA: Go to Timecode 01:00:00:00, then keypad Enter (a memory location; a section here).
      const ffoa = await goTc(page, "01:00:00:00");
      r.ok("Go to Timecode lands on FFOA", Math.abs(off(ffoa, fsec(48))) < 0.05, `${off(ffoa, fsec(48)).toFixed(3)} frames`);
      await focusTimeline(page);
      await page.keyboard.press("NumpadEnter");
      await sleep(300);
      if (await page.evaluate(() => !!__arrange.st.inlineEdit)) { await page.keyboard.press("ControlOrMeta+a"); await page.keyboard.type("FFOA"); await page.keyboard.press("Enter"); }
      const sec = await page.evaluate(() => __arrange.model.sections().map((s) => ({ name: s.name, at: __arrange.model.ticksToFrames(s.start) / __arrange.model.rate() })));
      const mark = sec.find((s) => Math.abs(off(s.at, fsec(48))) < 1);
      r.ok("keypad Enter marks FFOA (a section on its frame)", !!mark, sec.map((s) => `${s.name}@${tc(frames(s.at))}`).join(", "));
      // Sync while playing 8 s.
      await locate(page, 0);
      await page.evaluate(() => __arrange.play());
      const states = [];
      for (let i = 0; i < 16; i++) { await sleep(500); states.push(await page.evaluate(() => document.querySelector("[data-picture-sync-box]")?.dataset.state ?? "none")); }
      await page.evaluate(() => __arrange.stop());
      const bad = states.filter((s) => s !== "in");
      r.ok("the Sync box reads Sync for 8 s of playback", bad.length <= 1, `${states.length - bad.length} of ${states.length} samples in sync${bad.length ? `, ${[...new Set(bad)].join("/")}` : ""}`);
      r.note("The song starts on the picture's first frame; Spot Video moves the picture later to put audio before it.");
      await r.shot(page, "picture");
    },
  },
  {
    id: "PO-02", title: "Spot SFX to timecode with a sync point and original time stamp", needs: ["picture"], minutes: 5,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      await addVideo(page, env.fix.path("F6_Picture_v1.mp4"));
      await importFiles(page, ["F7_Door_Slam.wav", "F7_Footstep.wav", "F7_Whoosh.wav"].map(env.fix.path));
      const ss = await page.evaluate(() => __arrange.model.startSeconds());
      const cs = await clips(page);
      const by = (n) => cs.find((c) => c.name.startsWith(n));
      const { door, steps, whoosh, impact } = env.fix.F7;
      const at = [];
      for (const [n, stamp] of [["F7_Door", door], ["F7_Foot", steps[0]], ["F7_Whoosh", whoosh]]) at.push(Math.abs((await startSec(page, by(n).id)) - (stamp - ss)) * 1000);
      r.ok("stamped files come in at their time stamps (1 ms)", at.every((x) => x < 1), at.map((x) => `${x.toFixed(2)} ms`).join(", "));
      // Pro Tools' Spot mode (F3) from habit.
      await habit(page, r, { key: "F3", app: "Pro Tools", means: "Spot mode", does: () => false });
      // The door: playhead on its impact (180 ms in), Option+P, Use Playhead for the sync point, the door frame's timecode (frame 360).
      const d = by("F7_Door");
      await locate(page, await sec2tick(page, (await startSec(page, d.id)) + impact));
      await spot(page, d.id, tc(360), "playhead");
      await exp(page, { kind: "stems", mode: "mixing", tracks: [d.t] }, "d");
      const hitAt = (await onsetsOf(page, "d", d.t, -6, 0.3))[0];
      r.ok("the door's impact lands on the door frame (±½ frame)", Math.abs(off(hitAt, fsec(360))) <= 0.5, `${off(hitAt, fsec(360)).toFixed(2)} frames`);
      // Four footsteps on frames 528, 540, 552, 564: Cmd+D a copy, Option+P, the step's timecode, its sync point (20 ms in).
      const f = by("F7_Foot");
      const want = [528, 540, 552, 564];
      let id = f.id, actions = 0;
      for (const [k, fr] of want.entries()) {
        if (k) { await select(page, [id]); await focusTimeline(page); await page.keyboard.press("Meta+d"); await sleep(250); id = await page.evaluate(() => __arrange.st.selection[0]); actions++; }
        await spot(page, id, tc(fr), `00:00:00:${(0.02 * FPS).toFixed(2).padStart(5, "0")}`);
        actions += 4;
      }
      await exp(page, { kind: "stems", mode: "mixing", tracks: [f.t] }, "f");
      const st = await onsetsOf(page, "f", f.t, -12, 0.2);
      const offs = want.map((fr) => off(nearest(st, fsec(fr)), fsec(fr)));
      r.ok("the four steps land on their frames (±½ frame)", offs.every((x) => Math.abs(x) <= 0.5), offs.map((x) => x.toFixed(2)).join(", ") + " frames");
      r.note(`${actions / want.length} actions a footstep (Pro Tools: about 6, or one J in Commands Focus)`);
      r.missing("Snap Sync Point to Playhead in one key (Pro Tools' J)", "Spot Clip to Timecode each time");
      // The whoosh moved away, then Spot to Original Time Stamp.
      const w = by("F7_Whoosh");
      await page.evaluate((id) => { const m = __arrange.model, c = m.clips().find((x) => x.id === id); m.setSpan(id, { ...c.span, s: c.span.s + 3840 }); }, w.id);
      await select(page, [w.id]);
      await command(page, "spot-stamp");
      await sleep(200);
      const back = Math.abs((await startSec(page, w.id)) - (whoosh - ss)) * 1000;
      r.ok("Spot to Original Time Stamp puts the whoosh back", back < 1, `${back.toFixed(2)} ms`);
      await r.shot(page, "spotted");
    },
  },
  {
    id: "PO-03", title: "Conform the session to a new cut", needs: ["picture"], minutes: 6,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      await addVideo(page, env.fix.path("F6_Picture_v1.mp4"));
      const g = await guide(page);
      const t = (f) => sec2tick(page, fsec(f));
      // Automation and a comment on frame 800 (in the last scene), to see them move.
      await page.evaluate(({ g, at }) => __arrange.model.editAuto(g, "vol", { put: [{ tick: at, v: -3 }] }), { g, at: await t(800) });
      let note = null;
      try { note = await comment(page, { s: await t(800), body: "Door slam a frame late" }); } catch { r.skip("a comment follows the conform", "no comments service (api) in this run"); }
      await addCut(page, env.fix.path("F6_Picture_v2.mp4"), "F6_Picture_v2.mp4");
      const versions = await page.evaluate(() => __arrange.picEdit.versions().map((v) => v.label));
      r.ok("the new cut plays and the old one stays in the list", versions.length === 2, versions.join(", "));
      const all = await page.evaluate(() => __arrange.model.tracks().map((x) => x.id));
      // 48 frames out at v1 frame 528: a range on the frames, Delete Time (Cmd+Shift+Delete).
      await range(page, await t(528), await t(576), all);
      await focusTimeline(page);
      await page.keyboard.press("Meta+Shift+Delete");
      await sleep(300);
      // 24 frames in at v2 frame 672: Pro Tools' Insert Silence (Cmd+Shift+E).
      const end0 = await page.evaluate(() => __arrange.model.songEndTick());
      await range(page, await t(672), await t(696), all);
      await habit(page, r, { key: "Meta+Shift+e", app: "Pro Tools", means: "Insert Silence", does: () => page.evaluate((e) => __arrange.model.songEndTick() > e, end0) });
      if (!(await page.evaluate((e) => __arrange.model.songEndTick() > e, end0))) await command(page, "insert-time");
      r.missing("A range typed in timecode (selection start and length fields)", "set on the frames with the mouse or the test hooks");
      r.missing("A change list or EDL to conform from", "each change by hand");
      // Checkpoints: the guide's beeps of v1 frames 360, 720 and 912 against v2's cuts (360, 696, 888).
      await exp(page, { kind: "stems", mode: "mixing", tracks: [g] }, "c");
      const on = await onsetsOf(page, "c", g, -35, 0.02);
      const pts = [[360, 360], [720, 696], [912, 888]].map(([f1, f2]) => off(nearest(on, beepAt(f1) - fsec(f1 - f2)), beepAt(f1) - fsec(f1 - f2)));
      r.ok("after the conform the guide is in sync at 3 checkpoints (0 frames)", pts.every((x) => Math.abs(x) < 0.05), pts.map((x) => x.toFixed(2)).join(", ") + " frames");
      const v2cuts = await page.evaluate(() => __arrange.model.videoCuts());
      const cutOff = [696, 888].map((f) => off(nearest(v2cuts, fsec(f)), fsec(f)));
      r.ok("v2's cut marks are where the moved audio is", cutOff.every((x) => Math.abs(x) <= 1.01), cutOff.map((x) => x.toFixed(2)).join(", ") + " frames");
      const pt = await page.evaluate((g) => __arrange.model.autoLane(g, "vol")?.pts.map((p) => p.tick) ?? [], g);
      const want = await t(776);
      r.ok("automation moves with the edits (frame 800 -> 776)", pt.some((x) => Math.abs(x - want) <= 2), `${pt.length} points`);
      if (note) {
        const a = await page.evaluate((id) => __arrange.collab().threads().find((x) => x.id === id)?.anchor, note);
        const at = a?.s ?? null, moved = at !== null && Math.abs(at - want) <= 2;
        if (moved) r.ok("comments move with the edits", true); else r.missing("Comments move with Delete Time and Insert Silence", `the comment stays at ${at === null ? "?" : tc(frames(await tick2sec(page, at)))}`);
      }
      await r.shot(page, "conformed");
    },
  },
  {
    id: "PO-04", title: "Mark up an ADR cue list", needs: ["picture"], minutes: 5,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      await addVideo(page, env.fix.path("F6_Picture_v1.mp4"));
      const g = await guide(page);
      const cues = [[60, 120], [200, 260], [380, 440], [540, 600], [730, 790], [920, 950]];
      const ids = [];
      try {
        for (const [k, [a, b]] of cues.entries()) ids.push(await comment(page, { s: await sec2tick(page, fsec(a)), e: await sec2tick(page, fsec(b)), tracks: [g], body: `ADR10${k + 1} MAYA: 'line ${k + 1}' - noisy` }));
      } catch (e) { r.skip("ADR cues as comments", `no comments service (api) in this run: ${String(e.message).split("\n")[0]}`); return; }
      const got = await page.evaluate((ids) => ids.map((id) => __arrange.collab().threads().find((t) => t.id === id).anchor), ids);
      const offs = [];
      for (const [k, a] of got.entries()) offs.push(Math.max(Math.abs(off(await tick2sec(page, a.s), fsec(cues[k][0]))), Math.abs(off(await tick2sec(page, a.e), fsec(cues[k][1])))));
      r.ok("6 cues with their in and out (±1 frame)", offs.length === 6 && offs.every((x) => x <= 1), `worst ${Math.max(...offs).toFixed(2)} frames`);
      // The list for the ADR stage: Export Comments › CSV.
      await page.click("[data-comments-more]");
      const [csv] = await Promise.all([page.waitForEvent("download"), page.click("[data-export=csv]")]);
      const text = await (await import("node:fs/promises")).readFile(await csv.path(), "utf8");
      const tcCol = /Start \(Timecode\)/.test(text), row = text.split("\n").find((l) => l.includes("ADR101"));
      r.ok("the CSV has timecode in and out for each cue", tcCol && row?.includes(tc(60)) && row?.includes(tc(120)), row?.slice(0, 160) ?? "no ADR101 row");
      await page.click("[data-comments-more]");
      const [mid] = await Promise.all([page.waitForEvent("download"), page.click("[data-export=midi]")]);
      const bytes = await (await import("node:fs/promises")).readFile(await mid.path());
      r.ok("Markers for Pro Tools (.mid) has the cues", bytes.subarray(0, 4).toString() === "MThd" && bytes.includes(Buffer.from("ADR104")));
      // Jump to cue 4 from the list: a click on it.
      await page.click(`[data-open-thread="${ids[3]}"] .msg p`);
      await sleep(400);
      const ph = await page.evaluate(() => __arrange.model.ticksToFrames(__arrange.st.stopTick ?? 0) / __arrange.model.rate());
      r.ok("a click on cue 4 in the Comments list moves the playhead there", Math.abs(off(ph, fsec(540))) <= 1, `${off(ph, fsec(540)).toFixed(2)} frames`);
      r.missing("Recall a cue by number (Pro Tools' . 104 .)", "sections 1 to 9 only");
      await r.shot(page, "adr");
    },
  },
  {
    id: "PO-05", title: "Dialog edit: checkerboard, fill, de-noise, alternate mic", needs: ["bridge"], minutes: 6,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      await importFiles(page, [env.fix.path("F8_Host.wav")]);
      const [boom] = await clips(page);
      await page.evaluate((t) => __arrange.act.rename(t, "Boom"), boom.t);
      const leo = await newTrack(page, "Leo");
      const turns = env.fix.F8.turns.filter((x) => x.who === 1).slice(0, 3);
      // Split each of the guest's lines out (Cmd+E on a range), then drag it down to Leo's track by its name bar.
      await page.evaluate(() => __arrange.command("fit"));
      const kept = [];
      for (const tn of turns) {
        await range(page, await sec2tick(page, tn.s - 0.1), await sec2tick(page, tn.e + 0.1), [boom.t]);
        await focusTimeline(page);
        await page.keyboard.press("Meta+e");
        await sleep(200);
        const s = await sec2tick(page, tn.s - 0.1);
        const mid = s + (await sec2tick(page, 0.5));
        await page.evaluate(() => __arrange.act.selectRange(null));
        const where = async () => { const moved = await page.evaluate((leo) => __arrange.model.clips().filter((c) => c.span.t === leo).map((c) => c.span.s), leo); return moved.length ? (await tick2sec(page, nearest(moved, s))) - (await tick2sec(page, s)) : null; };
        const n0 = await page.evaluate((leo) => __arrange.model.clips().filter((c) => c.span.t === leo).length, leo);
        await drag2(page, mid, boom.t, leo);
        const plain = await page.evaluate(({ leo, n0 }) => __arrange.model.clips().filter((c) => c.span.t === leo).length > n0, { leo, n0 }) ? await where() : null;
        let shifted = plain;
        if (plain === null || Math.abs(plain) > 1e-4) {
          if (plain !== null) { await focusTimeline(page); await page.keyboard.press("Meta+z"); await sleep(250); }
          await drag2(page, mid, boom.t, leo, true);
          shifted = await where();
        }
        kept.push({ plain, shifted });
      }
      const fr = (x) => (x === null ? "not moved" : `${off(x, 0).toFixed(2)} f`);
      if (!kept.every((k) => k.plain !== null && Math.abs(k.plain) < 1e-4)) r.missing("A drag to another track that keeps the time (Pro Tools' Ctrl-drag)", `a plain drag snaps to the grid: ${kept.map((k) => fr(k.plain)).join(", ")}; Shift keeps it`);
      r.ok("each line dragged down to Leo's track (with Shift) keeps its time (0 frames)", kept.every((k) => k.shifted !== null && Math.abs(k.shifted) < 1e-4), kept.map((k) => fr(k.shifted)).join(", "));
      // Fill the hole a moved line left with room tone from a pause: copy, playhead, paste.
      const gap = turns[0], pause = env.fix.F8.turns[0];
      await range(page, await sec2tick(page, pause.e + 0.1), await sec2tick(page, pause.e + 0.5), [boom.t]);
      await focusTimeline(page);
      await page.keyboard.press("Meta+c");
      await page.evaluate(() => __arrange.act.selectRange(null));
      for (let k = 0; k < 10; k++) {
        await locate(page, await sec2tick(page, gap.s - 0.1 + k * 0.4));
        await page.evaluate((t) => { __arrange.st.selectedTrack = t; }, boom.t);
        await focusTimeline(page);
        await page.keyboard.press("Meta+v");
        await sleep(120);
        if (gap.s - 0.1 + (k + 1) * 0.4 > gap.e + 0.1) break;
      }
      await exp(page, { kind: "stems", mode: "mixing", tracks: [boom.t] }, "f");
      const cl = [await measure(page, "click", `f:${boom.t}`, gap.s - 0.1), await measure(page, "click", `f:${boom.t}`, gap.s + 0.3)];
      r.ok("no clicks at the fill", cl.every((x) => x < 3), cl.map((x) => x.toFixed(1)).join(", "));
      // De-noise one line: Render with Plug-in (Test Gain at half stands in for a de-noiser).
      r.ok("the paired Bridge", await pair(page, env, boom.t));
      const line = (await clips(page)).find((c) => c.t === boom.t && c.s === 0) ?? (await clips(page)).find((c) => c.t === boom.t);
      await select(page, [line.id]);
      await focusTimeline(page);
      // Render with Plug-in: Option+Shift+P in the Pro Tools key set (Option+R is Repeat, #160)
      await page.keyboard.press("Alt+Shift+P");
      await until(page, () => !!document.querySelector("#fx-search"));
      await page.click('[data-fx-insert]:has-text("Test Gain")');
      await until(page, () => [...__arrange.bridge.chains.entries()].some(([k, v]) => k.startsWith("process:") && v.slots[0]?.status === "ok"), null, 15000);
      const inst = await page.evaluate(() => [...__arrange.bridge.chains.keys()].find((k) => k.startsWith("process:")));
      await page.evaluate((i) => __arrange.bridge.setParam(i, "p", 0, 0.25), inst);
      if (await page.locator("[data-proc-one]").count()) await page.click("[data-proc-one]");
      await page.click("#proc-run");
      const done = await until(page, (id) => __arrange.model.clips().find((x) => x.id === id)?.pv?.steps.length === 1, line.id, 30000);
      await until(page, (t) => __arrange.model.clips().filter((c) => c.span.t === t).every((c) => __arrange.media.get(c.blob)), boom.t, 15000);
      await sleep(800);
      await exp(page, { kind: "stems", mode: "mixing", tracks: [boom.t], plugins: "off" }, "n");
      const a = Math.max(0, pause.s), floor = (await measure(page, "rms", `n:${boom.t}`, a + 0.2, a + 1.5)) - (await measure(page, "rms", `f:${boom.t}`, a + 0.2, a + 1.5));
      r.ok("the de-noised line plays processed (its floor 6 dB down)", done && Math.abs(floor + 6.02) < 0.3, `${db2(floor)} dB`);
      r.missing("Noise learn in an offline render (RX-style)", "Render with Plug-in plays the audio through once");
      r.missing("Alternate channels from the field recorder (Matches)", "no field recorder metadata");
      await r.shot(page, "dialog");
    },
  },
  {
    id: "PO-06", title: "Deliver DX/MX/FX stems and a full mix as BWF", needs: ["picture"], minutes: 6,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      await addVideo(page, env.fix.path("F6_Picture_v1.mp4"));
      const g = await guide(page);
      await importFiles(page, ["F7_Door_Slam.wav", "F7_Whoosh.wav", "Pad_120bpm_long.wav", "F8_Host.wav"].map(env.fix.path));
      const cs = await clips(page);
      const tr = (n) => cs.find((c) => c.name.startsWith(n)).t;
      const dx = await newTrack(page, "DX"), mx = await newTrack(page, "MX"), fx = await newTrack(page, "FX");
      for (const [src, to] of [[g, dx], [tr("F8_Host"), dx], [tr("Pad_120bpm"), mx], [tr("F7_Door"), fx], [tr("F7_Whoosh"), fx]]) await page.evaluate(({ src, to }) => __arrange.model.setAudioTo(src, to), { src, to });
      // From the 2-pop (frame 0) to LFOA + 2 s, at -24 LKFS with Main's fader.
      const end = await sec2tick(page, fsec(960) + 2);
      const o = { range: "bars", bars: [0, end], format: "int24" };
      await exp(page, { kind: "mix", ...o }, "s");
      const song = await measure(page, "lufs", "s:mix");
      await page.evaluate((db) => __arrange.model.setMasterVolume(db), Math.round((-24 - song) * 10) / 10);
      const mix = await exp(page, { kind: "mix", ...o, name: "Show_Ep3_Mix_v1" }, "m");
      const stems = await exp(page, { kind: "stems", mode: "heard", ...o, tracks: [dx, mx, fx] }, "st");
      await page.evaluate((k) => __sc.sum("st:all", k), [dx, mx, fx].map((id) => `st:${id}`));
      const res = await measure(page, "residual", "st:mix", "st:all");
      r.ok("DX + MX + FX add up to the mix (-60 dB)", res <= -60, `residual ${db2(res)} dB`);
      const ss = await page.evaluate(() => __arrange.model.startSeconds());
      const want = Math.round(ss * 48000), refs = [mix[0], ...stems.filter((f) => f.key !== "mix")].map((f) => f.bext?.ref ?? null);
      r.ok("every file is a BWF stamped at the 2-pop (00:59:58:00)", refs.every((x) => x !== null && Math.abs(x - want) <= 1), `${refs[0]} samples, want ${want}`);
      const lufs = await measure(page, "lufs", "m:mix"), tp = await measure(page, "truePeak", "m:mix");
      r.ok("the mix is -24 LKFS (±2)", Math.abs(lufs + 24) <= 2, `${db2(lufs)} LKFS`);
      if (tp <= -2) r.ok("true peak at or under -2 dBTP", true, `${db2(tp)} dBTP`); else r.missing("A limiter on Main for -2 dBTP (needs a Bridge plug-in)", `${db2(tp)} dBTP without one`);
      const lenOk = Math.abs(mix[0].frames - (fsec(960) + 2) * 48000) <= 48;
      r.ok("the files run from the 2-pop to LFOA + 2 s (1 ms)", lenOk, `${(mix[0].frames / 48000).toFixed(3)} s`);
      // M&E: the mix with DX muted.
      await page.evaluate((id) => __arrange.model.setTrack(id, { mute: true }), dx);
      await exp(page, { kind: "mix", ...o, name: "Show_Ep3_ME_v1" }, "me");
      await page.evaluate((dx) => __sc.sum("medx", ["me:mix", `st:${dx}`]), dx);
      const meRes = await measure(page, "residual", "st:mix", "medx");
      r.ok("the M&E plus DX is the mix (-60 dB)", meRes <= -60, `residual ${db2(meRes)} dB`);
      r.ok("the typed names are the files' names", /Show_Ep3_Mix_v1\.wav$/.test(mix[0].name) && /Show_Ep3_ME_v1\.wav$/.test(await page.evaluate(() => __sc.last.files[0].name)), mix[0].name);
      r.note(`stem names: ${stems.map((f) => f.name).join(", ")}`);
      r.missing("Stem names from a template (Show_Ep3_DX_v1.wav)", "NN Track.wav");
      await r.shot(page, "delivery");
    },
  },
  {
    id: "PO-07", title: "Lock the dialog while the FX editor works in the same session (Protect Track)", minutes: 4,
    async run(env, r) {
      // The re-recording mixer (Anna) has the dialog where the director wants it; the FX editor (Ben) works on in the same project.
      const { page, project } = await open(env, { keys: "pt" });
      const t = await demo(page);
      await page.evaluate(({ dx, fx }) => { __arrange.model.setTrack(dx, { name: "DX 1" }); __arrange.model.setTrack(fx, { name: "FX 1" }); }, { dx: t.Keys, fx: t.Guitar });
      const dx = t.Keys, fx = t.Guitar;
      await exp(page, { kind: "stems", mode: "mixing", tracks: [dx] }, "a");
      // Pro Tools has no shared lock (Inactive or Hide only); Togeda's is on the track header's menu.
      await page.evaluate((id) => __arrange.revealTrack(id), dx);
      await page.click(`.th[data-track="${dx}"] .name`, { button: "right" });
      await page.click("[data-menu=protect-track]");
      const ben = (await open(env, { user: "ben", keys: "pt", project })).page;
      const tagged = await until(ben, (d) => /Protected by/.test(document.querySelector(`[data-protect-tag="${d}"]`)?.textContent ?? ""), dx, 15000);
      r.ok("Ben sees DX 1 marked Protected by Anna", tagged, await ben.evaluate((d) => document.querySelector(`[data-protect-tag="${d}"]`)?.textContent ?? "", dx));
      await r.shot(ben, "protected");
      // Ben's habit: select the dialog clip and press Delete; then a fader move and a nudge.
      const dxClip = await ben.evaluate((d) => __arrange.model.clips().find((c) => c.span.t === d && !c.lane)?.id, dx);
      const state = (p) => p.evaluate((d) => JSON.stringify([__arrange.model.clips().filter((c) => c.span.t === d).map((c) => [c.span, c.gainDb]), __arrange.model.track(d).volumeDb, __arrange.model.track(d).mute]), dx);
      const was = await state(ben);
      await select(ben, [dxClip]);
      await focusTimeline(ben);
      await ben.keyboard.press("Delete");
      await sleep(300);
      const why = await until(ben, () => /DX 1 is protected by .+: no edits on it/.test(document.body.textContent));
      const said = await ben.textContent("#toast").catch(() => "");
      await ben.evaluate((d) => { __arrange.model.setTrack(d, { volumeDb: -20, mute: true }); __arrange.act.invalidate(); }, dx);
      await select(ben, [dxClip]);
      await command(ben, "nudge-right");
      await sleep(300);
      r.ok("Delete, the fader, mute and a nudge change nothing on DX 1", (await state(ben)) === was);
      r.ok("and Delete says why", why, said ? `the toast: "${said}"` : "no toast");
      // The FX track is his to cut.
      const fxClip = await ben.evaluate((f) => { const c = __arrange.model.clips().find((x) => x.span.t === f && !x.lane); return { id: c.id, s: c.span.s }; }, fx);
      await ben.evaluate(() => { __arrange.st.nudge = "1"; });
      await select(ben, [fxClip.id]);
      await command(ben, "nudge-right");
      const fxMoved = await until(page, ({ id, s }) => __arrange.model.clipById(id)?.span.s > s, fxClip, 10000);
      r.ok("Ben's nudge on FX 1 goes through, and Anna gets it", fxMoved);
      await sleep(500);
      await exp(page, { kind: "stems", mode: "mixing", tracks: [dx] }, "b");
      const dd = (await measure(page, "rms", `b:${dx}`)) - (await measure(page, "rms", `a:${dx}`));
      r.ok("the dialog sounds exactly as Anna left it", Math.abs(dd) < 0.01, `${db2(dd)} dB`);
      // At the end of the day Ben unprotects it: anyone who can edit may, and is told who protected it.
      await ben.click(`.th[data-track="${dx}"] .name`, { button: "right" });
      await ben.click("[data-menu=protect-track]");
      r.ok("Ben can unprotect it, and is told Anna protected it", await until(ben, () => /DX 1 is unprotected \(.+ protected it\)/.test(document.body.textContent)));
      r.ok("Anna sees it unprotected", await until(page, (d) => !__arrange.model.protectedBy(d), dx, 10000));
    },
  },
];

/** Drags a clip by its name bar from one track to another at the same time (a vertical move). */
async function drag2(page, tick, from, to, shift = false) {
  const a = await at(page, tick, from, 0.1), b = await at(page, tick, to, 0.5);
  await page.mouse.move(a.x, a.y);
  await page.mouse.down();
  if (shift) await page.keyboard.down("Shift");
  await page.mouse.move(a.x, (a.y + b.y) / 2, { steps: 5 });
  await page.mouse.move(b.x, b.y, { steps: 5 });
  await page.mouse.up();
  if (shift) await page.keyboard.up("Shift");
  await sleep(250);
}
