// Composer for picture scenarios (CP-01 to CP-04), with Togeda's Logic key
// set, on the F6 picture (23.976 fps from 00:59:58:00).

import { addCut, addVideo, FPS, fsec, goTc, guide, spot, startSec, tc } from "./picture.mjs";
import { at, clips, comment, exp, focusTimeline, habit, importFiles, locate, measure, open, range, sec2tick, select, sleep, typeInto, unzip, until } from "./lib.mjs";

const BAR = 3840;
const NOTE = "1M1 v3 for the mix. Starts 01:00:04:12, 23.976, 48/24.";
const off = (a, b) => (a - b) * FPS; // seconds apart, in frames
const nearest = (list, t) => list.reduce((b, x) => (Math.abs(x - t) < Math.abs(b - t) ? x : b), Infinity);
const sections = (page) => page.evaluate(() => { const m = __arrange.model; return m.markers().map((x) => ({ id: x.id, name: x.name, locked: !!x.time, s: m.ticksToFrames(x.tick) / m.rate() })); });
/** Seconds of the song where bar n (from 1) starts. */
const barSec = (page, n) => page.evaluate((t) => __arrange.model.ticksToFrames(t) / __arrange.model.rate(), (n - 1) * BAR);
/** The tempo row's right-click menu at a tick, then one of its items. */
async function tempoMenu(page, tick, item) {
  const p = await at(page, tick, "tempo", 0.7);
  await page.mouse.click(p.x, p.y, { button: "right" });
  await page.getByRole("menuitem", { name: item }).first().click();
}
/** The ask sheet's answer, typed. */
async function answer(page, text) {
  await page.waitForSelector("#ask [name=answer]");
  await page.fill("#ask [name=answer]", String(text));
  await sleep(400); // the sheet ignores an answer in its first 300 ms
  await page.click("#ask [data-ok]");
  await page.waitForSelector("#ask", { state: "detached" });
}
/** A WAV's length, rate and BWF time reference, read in Node. */
function wavInfo(b) {
  let o = 12, rate = 0, bpf = 0, frames = 0, ref = null;
  while (o + 8 <= b.length) {
    const id = b.toString("latin1", o, o + 4), size = b.readUInt32LE(o + 4);
    if (id === "fmt ") { rate = b.readUInt32LE(o + 12); bpf = b.readUInt16LE(o + 20); }
    if (id === "bext") ref = b.readUInt32LE(o + 8 + 338) + b.readUInt32LE(o + 8 + 342) * 2 ** 32;
    if (id === "data") frames = Math.floor(size / bpf);
    o += 8 + size + (size & 1);
  }
  return { rate, frames, ref };
}

export const scenarios = [
  {
    id: "CP-01", title: "Spot the film and lay out cue markers (1M1…)", needs: ["picture"], minutes: 5,
    async run(env, r) {
      const { page } = await open(env, { keys: "logic" });
      await addVideo(page, env.fix.path("F6_Picture_v1.mp4"));
      const truth = env.fix.F6.cuts.filter((f) => f > 1);
      const found = await page.evaluate(() => __arrange.model.videoCuts());
      r.ok("cut marks on every scene cut (Logic's Create Marker Set from Scene Cuts)", truth.every((f) => found.some((s) => Math.abs(s * FPS - f) <= 1.01)), `${found.length} marks for ${truth.length} cuts`);
      // Cue starts and ends: / (Go to Position) with the timecode, Option+' (Create Marker), the name typed.
      const cues = [[156, "1M1 start"], [555, "1M1 end"], [768, "1M2 start"]];
      for (const [k, [f, name]] of cues.entries()) {
        const p = await goTc(page, tc(f), "/");
        if (!k) r.ok("/ goes to a typed timecode (Logic's Go to Position)", Math.abs(off(p, fsec(f))) < 0.05, `${off(p, fsec(f)).toFixed(3)} frames`);
        const n0 = (await sections(page)).length;
        if (!k) await habit(page, r, { key: "Alt+'", app: "Logic", means: "Create Marker", does: async () => (await sections(page)).length > n0 });
        else { await focusTimeline(page); await page.keyboard.press("Alt+'"); await sleep(250); }
        if (await page.evaluate(() => !!__arrange.st.inlineEdit)) { await page.keyboard.press("ControlOrMeta+a"); await page.keyboard.type(name); await page.keyboard.press("Enter"); await sleep(200); }
      }
      // Hits as comments at the playhead (a door, a cut, a look).
      const hits = [[360, "HIT door"], [528, "HIT cut"], [660, "HIT look"]], notes = [];
      try {
        for (const [f, body] of hits) notes.push(await comment(page, { s: await sec2tick(page, fsec(f)), body }));
      } catch (e) { r.skip("hit points as comments", `no comments service (api) in this run: ${String(e.message).split("\n")[0]}`); }
      const sec = await sections(page);
      const want = cues.map(([f, n]) => ({ f, n, got: sec.find((s) => s.name === n) }));
      r.ok("the cue markers are named and on their timecode (±1 frame)", want.every((w) => w.got && Math.abs(off(w.got.s, fsec(w.f))) <= 1), want.map((w) => `${w.n} ${w.got ? tc(w.got.s * FPS) : "missing"}`).join(", "));
      r.ok("with a picture, new sections are locked to time (Logic's SMPTE lock)", want.every((w) => w.got?.locked), want.map((w) => `${w.n}: ${w.got?.locked ? "locked" : "on its bar"}`).join(", "));
      const hitAt = () => page.evaluate((ids) => ids.map((id) => { const a = __arrange.collab().threads().find((t) => t.id === id)?.anchor; return a ? __arrange.model.ticksToFrames(a.s) / __arrange.model.rate() : null; }), notes);
      const h0 = await hitAt();
      if (notes.length) r.ok("the hit comments are on their frames (±1 frame)", h0.every((s, i) => s !== null && Math.abs(off(s, fsec(hits[i][0]))) <= 1), h0.map((s) => (s === null ? "?" : tc(s * FPS))).join(", "));
      // The tempo from 120 to 100: the markers have to stay on the picture.
      await typeInto(page, "#bpm", "100");
      await sleep(300);
      const sec2 = await sections(page);
      const moved = want.map((w) => { const s = sec2.find((x) => x.id === w.got?.id); return s ? Math.abs(off(s.s, w.got.s)) : Infinity; });
      r.ok("after a tempo change from 120 to 100 the cue markers keep their timecode (±0.05 frame)", moved.every((x) => x <= 0.05), moved.map((x) => `${x.toFixed(2)} f`).join(", "));
      if (notes.length) {
        const h1 = await hitAt(), hm = h1.map((s, i) => (s === null ? Infinity : Math.abs(off(s, h0[i]))));
        if (hm.every((x) => x <= 0.05)) r.ok("and the hit comments keep theirs", true);
        else r.missing("Comments that keep their timecode when the tempo changes", `they stay on their bar: ${hm.map((x) => `${x.toFixed(1)} frames off`).join(", ")}`);
      }
      await r.shot(page, "cues");
    },
  },
  {
    id: "CP-02", title: "Build a tempo map so a hit lands on a downbeat; lock to SMPTE", needs: ["picture"], minutes: 5,
    async run(env, r) {
      const { page } = await open(env, { keys: "logic" });
      await addVideo(page, env.fix.path("F6_Picture_v1.mp4"));
      const g = await guide(page);
      await importFiles(page, [env.fix.path("F7_Door_Slam.wav")]);
      const door = (await clips(page)).find((c) => c.name.includes("Door"));
      const gClip = (await clips(page)).find((c) => c.t === g);
      const doorAt = await startSec(page, door.id), guideAt = await startSec(page, gClip.id);
      const hit = fsec(559); // 01:00:21:07, to land on bar 13
      // The floating picture covers bars 11 to 13: Hide (Cmd+9 brings it back).
      await page.locator("#picture-window button", { hasText: /^Hide$/ }).first().click().catch(() => {});
      // Logic's G shows the Global Tracks (the tempo track).
      const shown = () => page.evaluate(() => __arrange.rows().some((x) => x.kind === "tempo"));
      await habit(page, r, { key: "g", app: "Logic", means: "Global Tracks (Tempo)", does: shown });
      if (!(await shown())) await page.evaluate(() => __arrange.command("tempo-track"));
      // A steady tempo first: 48 beats to the hit, typed with two decimals.
      const steady = Math.round((48 * 60 / hit) * 100) / 100;
      await typeInto(page, "#bpm", String(steady));
      await sleep(300);
      r.ok("a typed tempo puts bar 13 on the hit (±½ frame)", Math.abs(off(await barSec(page, 13), hit)) <= 0.5, `${steady} BPM, bar 13 ${off(await barSec(page, 13), hit).toFixed(2)} frames off`);
      // The ritardando: tempo changes at bar 11 and bar 13 (right-click, Add Tempo Change…), the second ramping from the first.
      await tempoMenu(page, 10 * BAR, /^Add Tempo Change at/);
      await answer(page, steady);
      await tempoMenu(page, 12 * BAR, /^Add Tempo Change at/);
      await answer(page, Math.round(steady - 12));
      const pts = await page.evaluate(() => __arrange.model.tempoMap().points.map((p) => ({ id: p.id, tick: p.tick, bpm: p.bpm })));
      r.ok("two tempo changes from the tempo track's menu", pts.length === 2, pts.map((p) => `${p.bpm} at bar ${p.tick / BAR + 1}`).join(", "));
      const late = pts.find((p) => p.tick === 12 * BAR), early = pts.find((p) => p.tick === 10 * BAR);
      if (late) await page.evaluate((id) => __arrange.model.editTempo([{ id, ramp: true }]), late.id); // its menu's Ramp from the Change Before
      // Bar 13 is late now: the tempo before the ritardando goes up until it lands again (Beat Mapping does this in one drag).
      let lo = steady, hi = steady + 40;
      for (let k = 0; k < 24; k++) {
        const b = (lo + hi) / 2;
        await page.evaluate(({ b, e, l }) => { const m = __arrange.model; m.setTempo(b, 0); m.editTempo([{ id: e, bpm: b }, { id: l, bpm: b - 12 }]); }, { b: Math.round(b * 100) / 100, e: early?.id, l: late?.id });
        if ((await barSec(page, 13)) > hit) lo = b; else hi = b;
      }
      const landed = off(await barSec(page, 13), hit);
      r.ok("with a ritardando into it, bar 13 still lands on the hit (±½ frame)", Math.abs(landed) <= 0.5, `${landed.toFixed(2)} frames off at ${await page.evaluate(() => __arrange.model.bpm())} BPM`);
      const slows = await page.evaluate(() => { const m = __arrange.model; return [m.bpmAt(10 * 3840), m.bpmAt(11 * 3840), m.bpmAt(12 * 3840 - 1)]; });
      r.ok("the tempo glides down through bars 11 and 12", slows[0] > slows[1] && slows[1] > slows[2], slows.map((x) => x.toFixed(1)).join(" -> ") + " BPM");
      r.missing("Beat Mapping: drag the hit to bar 13", "tempos found by trying values");
      const dm = (await startSec(page, door.id)) - doorAt, gm = (await startSec(page, gClip.id)) - guideAt;
      r.ok("the spotted door SFX and the guide don't move in time (Time tracks)", Math.abs(dm) < 0.0005 && Math.abs(gm) < 0.0005, `door ${(dm * 1000).toFixed(2)} ms, guide ${(gm * 1000).toFixed(2)} ms`);
      await r.shot(page, "tempo");
    },
  },
  {
    id: "CP-03", title: "Re-fit a finished cue to the editor's new cut", needs: ["picture"], minutes: 6,
    async run(env, r) {
      const { page } = await open(env, { keys: "logic" });
      await addVideo(page, env.fix.path("F6_Picture_v1.mp4"));
      const g = await guide(page);
      await importFiles(page, ["F6_Cue_1M1.wav", "F7_Door_Slam.wav"].map(env.fix.path));
      const cs = await clips(page);
      const cue = cs.find((c) => c.name.includes("Cue")), door = cs.find((c) => c.name.includes("Door")), gClip = cs.find((c) => c.t === g);
      await spot(page, cue.id, tc(env.fix.cue.at));
      const others = async () => [await startSec(page, door.id), await startSec(page, gClip.id)];
      const before = await others();
      await addCut(page, env.fix.path("F6_Picture_v2.mp4"), "F6_Picture_v2.mp4");
      // Can Delete Time take out time on the music track only? A range on the cue's track, Ctrl+Cmd+X (Logic's Cut Section).
      await range(page, await sec2tick(page, fsec(504)), await sec2tick(page, fsec(528)), [cue.t]);
      await focusTimeline(page);
      await page.keyboard.press("Control+Meta+x");
      await sleep(300);
      const after = await others();
      const spread = after.some((x, i) => Math.abs(x - before[i]) > 0.0005);
      if (spread) r.missing("Delete Time on the selected tracks only (the other departments stay)", "it moves every track's audio after the range");
      else r.ok("Delete Time on the music track leaves the other tracks alone", true);
      await focusTimeline(page);
      await page.keyboard.press("Meta+z");
      await sleep(300);
      const whole = (await clips(page)).filter((c) => c.t === cue.t).length;
      r.ok("Cmd+Z puts the cue back in one piece", whole === 1, `${whole} pieces`);
      // The composer's edit: split the cue on the bar line before the change (bar 11) and move the rest 24 frames earlier.
      const split = 10 * BAR;
      await select(page, [cue.id]);
      await locate(page, split);
      r.note("Logic's Split at Playhead (Cmd+T) opens a browser tab, so it isn't pressed; Togeda's is Cmd+E");
      await focusTimeline(page);
      await page.keyboard.press("Meta+e");
      await sleep(250);
      const parts = (await clips(page)).filter((c) => c.t === cue.t);
      const tail = parts.find((c) => c.s >= split - 1);
      r.ok("Cmd+E splits the cue at the playhead", parts.length === 2 && !!tail, `${parts.length} pieces`);
      const t0 = await startSec(page, tail.id);
      await select(page, [tail.id]);
      await focusTimeline(page);
      for (let i = 0; i < 24; i++) { await page.keyboard.press("Shift+,"); await sleep(40); }
      await sleep(250);
      const nudged = off(await startSec(page, tail.id), t0);
      r.ok("Shift+, 24 times moves the tail 24 frames earlier (onto the frame grid)", Math.abs(nudged + 24) <= 0.5, `${nudged.toFixed(3)} frames`);
      // A crossfade over the join: a range across it on the cue's track, Ctrl+Option+X.
      const edit = t0 - fsec(24);
      await range(page, await sec2tick(page, edit - 0.25), await sec2tick(page, edit + 0.25), [cue.t]);
      await focusTimeline(page);
      await page.keyboard.press("Control+Alt+x");
      await sleep(300);
      await exp(page, { kind: "stems", mode: "mixing", tracks: [cue.t] }, "c");
      const on = await measure(page, "onsets", `c:${cue.t}`, -6, 1);
      const final = off(nearest(on, fsec(888)), fsec(888));
      r.ok("the final hit lands on v2's frame 888 (±½ frame)", Math.abs(final) <= 0.5, `${final.toFixed(2)} frames`);
      const click = Math.max(await measure(page, "click", `c:${cue.t}`, edit), await measure(page, "click", `c:${cue.t}`, edit + 0.25), await measure(page, "click", `c:${cue.t}`, edit - 0.25));
      r.ok("the music edit doesn't click", click <= 2, `jump ratio ${click.toFixed(2)}`);
      const stay = await others();
      r.ok("the guide and the door didn't move", stay.every((x, i) => Math.abs(x - before[i]) < 0.0005));
      // Compare: back to v1 from the cut list, and the time it takes.
      const t1 = Date.now();
      await page.click("#picture-version");
      await page.getByRole("menuitem", { name: /F6_Picture_v1/ }).click();
      const back = await until(page, () => __arrange.model.video()?.name === "F6_Picture_v1.mp4" && __arrange.pic.state === "linked", null, 20000);
      r.ok("v1 is one click away in the cut list", back, `${((Date.now() - t1) / 1000).toFixed(1)} s to switch`);
      r.missing("Blind A/B of the two edits", "a person listens");
      await r.shot(page, "refit");
    },
  },
  {
    id: "CP-04", title: "Deliver cue stems to the mixer's Pro Tools session", needs: ["picture"], minutes: 5,
    async run(env, r) {
      const { page } = await open(env, { keys: "logic" });
      await addVideo(page, env.fix.path("F6_Picture_v1.mp4"));
      const names = ["Strings", "Brass", "Perc", "Synths", "Choir", "FX"];
      await importFiles(page, ["01_Kick", "02_Snare", "03_Hats", "04_Toms", "05_OH", "06_Room"].map((n) => env.fix.path(`${n}.wav`)));
      const cs = await clips(page);
      const tracks = [];
      for (const [k, n] of names.entries()) { const t = cs.find((c) => c.name.startsWith(`0${k + 1}_`)).t; await page.evaluate(({ t, n }) => __arrange.act.rename(t, n), { t, n }); tracks.push(t); }
      // 1M1: 01:00:04:12 to 01:00:21:03, on the six tracks.
      const s = await sec2tick(page, fsec(156)), e = await sec2tick(page, fsec(555));
      await range(page, s, e, tracks);
      await habit(page, r, { key: "Meta+b", app: "Logic", means: "Bounce", does: () => page.locator("#export-dialog").count() });
      if (!(await page.locator("#export-dialog").count())) await page.evaluate(() => __arrange.command("export"));
      await page.waitForSelector("#export-dialog");
      const pick = async (group, v) => { const b = page.locator(`#export-dialog [data-group="${group}"] [data-v="${v}"]`); if (await b.count() && await b.isEnabled()) { await b.click(); return true; } return false; };
      await pick("kind", "stems");
      await pick("range", "selection");
      await pick("format", "int24");
      if (!(await pick("tail", "silent"))) r.note("Tail Until Silent is only there with Togeda Bridge printing plug-ins; these stems have none");
      if (await page.locator('#export-dialog [data-act="selected"]').isEnabled().catch(() => false)) await page.click('#export-dialog [data-act="selected"]');
      await page.fill("#export-name", "1M1");
      await page.evaluate((t) => __arrange.collab().setNotes(t), NOTE); // the Notes tab goes into Session info.txt
      const got = page.waitForEvent("download", { timeout: 90000 });
      await page.click('#export-dialog [data-act="go"]');
      // Six full-level test tones sum past 0 dBFS in the reference mix: the dialog offers Turn Down and Export.
      const down = page.locator('#export-dialog [data-act="down"]');
      if (await down.waitFor({ timeout: 20000 }).then(() => true, () => false)) { r.note("The reference mix would clip: Turn Down and Export"); await down.click(); }
      const dl = await got;
      const zipped = unzip(await (await import("node:fs/promises")).readFile(await dl.path()));
      const wavs = Object.keys(zipped).filter((n) => n.endsWith(".wav"));
      r.note(`The download ${dl.suggestedFilename()}: ${Object.keys(zipped).join(", ")}`);
      const info = wavs.map((n) => ({ n, ...wavInfo(zipped[n]) }));
      const stems = info.filter((x) => names.some((n) => x.n.includes(n)));
      r.ok("six 48 kHz stems, one per track", stems.length === 6 && stems.every((x) => x.rate === 48000), `${stems.length} stems`);
      // The selection's own ends (a range starts on a tick, 25 samples at 120 BPM), in samples of the song.
      const [fs, fe] = await page.evaluate(({ s, e }) => [__arrange.model.ticksToFrames(s), __arrange.model.ticksToFrames(e)], { s, e });
      const lens = new Set(info.map((x) => x.frames));
      r.ok("every file runs exactly the selection, the same on all", lens.size === 1 && lens.has(fe - fs), `${[...lens].join(", ")} samples, want ${fe - fs}`);
      const ss = await page.evaluate(() => __arrange.model.startSeconds());
      const ref = Math.round(ss * 48000) + fs, cueRef = Math.round((ss + fsec(156)) * 48000);
      r.ok("each is a BWF stamped at the selection's start (Spot to Original Time Stamp in Pro Tools)", info.every((x) => x.ref === ref), `${info[0]?.ref} samples, want ${ref}`);
      if (ref !== cueRef) r.note(`A range starts on a tick, so the stems start ${cueRef - ref} samples before 01:00:04:12 (the info bar says 01:00:04:11)`);
      if (stems.every((x) => /1M1_[A-Za-z]+/.test(x.n))) r.ok("names like 1M1_Strings", true); else r.missing("Stem names from the cue name (1M1_Strings_v3.wav)", stems.map((x) => x.n).join(", "));
      const txt = zipped["Session info.txt"]?.toString("utf8") ?? "";
      r.ok("Session info.txt carries the note to the mixer", txt.includes("1M1 v3 for the mix"));
      if (/01:00:04:1[12]/.test(txt.replace(NOTE, ""))) r.ok("and the start timecode", true);
      else r.missing("The start timecode in Session info.txt", (txt.split(/\r?\n/).find((l) => l.startsWith("Start:")) ?? "no Start line").trim());
      await page.click('#export-dialog [data-act="close"]').catch(() => {});
      await r.shot(page, "delivery");
    },
  },
];
