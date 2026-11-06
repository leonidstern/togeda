// Session importer scenarios (SI-01 to SI-03), with Togeda's Pro Tools key set:
// opening stems someone sent, bringing a mix template into a song, and
// importing tracks from another song (Import Tracks, Leo 2026-10-29).

import { vstpreset, zip } from "../dawproject-fixtures.mjs";
import { db2, demo, exp, heads, ids, measure, open, project, saved, sleep, typeInto, until } from "./lib.mjs";

const STEMS = ["01_Kick", "02_Snare", "03_Hats", "04_Toms", "05_OH", "06_Room", "07_Bass", "08_Gtr_L", "09_Gtr_R", "10_Keys", "11_Pad", "12_Vox", "13_FX_Riser"];

/** Each clip's track, start, offset, warp and length in seconds of the song. */
const placed = (page) => page.evaluate(() => {
  const m = __arrange.model;
  return m.clips().filter((c) => !c.lane).map((c) => ({ id: c.id, name: c.name, t: c.span.t, track: m.track(c.span.t)?.name, s: c.span.s, o: c.span.o, warp: !!c.warp?.on, wb: c.wb,
    secs: (m.ticksToFrames(c.span.s + m.lengthTicks(c)) - m.ticksToFrames(c.span.s)) / m.rate() }));
});

// F10: a mix template "from Bitwig": four buses, two FX returns (reverb, delay), a Main chain (EQ, compressor,
// limiter), names and colors, no audio. Plug-ins are VST3 slots with their settings; this run's Bridge doesn't have them.
const UID = { comp: "11111111111111111111111111111111", rev: "22222222222222222222222222222222", dly: "33333333333333333333333333333333", eq: "44444444444444444444444444444444", bus: "55555555555555555555555555555555", lim: "66666666666666666666666666666666" };
const STATE = Object.fromEntries(Object.keys(UID).map((k, i) => [k, { comp: new Uint8Array([10 + i, 20 + i, 30 + i, 40 + i]), cont: new Uint8Array([i]) }]));
const dev = (k, name, vendor) => `<Vst3Plugin deviceID="${UID[k]}" deviceName="${name}" deviceVendor="${vendor}" deviceRole="audioFX" id="d-${k}"><Enabled value="true"/><State path="plugins/${k}.vstpreset"/></Vst3Plugin>`;
const BUS_COLORS = [0, 1, 2, 3]; // theme.css --color-track-0 to 3, the hex values below
const BUSES = [["Drum Bus", "#f18701", dev("bus", "Glue Compressor", "Test Audio")], ["Vox Bus", "#7678ed", ""], ["Music Bus", "#f7b801", ""], ["FX Bus", "#3d348b", ""]];
function template() {
  const xml = `<?xml version="1.0" encoding="UTF-8"?>
<Project version="1.0">
  <Application name="Bitwig Studio" version="5.3"/>
  <Transport><Tempo unit="bpm" value="120" id="tempo"/><TimeSignature numerator="4" denominator="4"/></Transport>
  <Structure>
${BUSES.map(([n, c, d], i) => `    <Track contentType="audio" id="bus${i}" name="${n}" color="${c}"><Channel role="submix" destination="mc" id="busc${i}">${d ? `<Devices>${d}</Devices>` : ""}<Volume unit="linear" value="1"/></Channel></Track>`).join("\n")}
    <Track contentType="audio" id="rev" name="Plate" color="#f35b04"><Channel role="effect" destination="mc" id="revc"><Devices>${dev("rev", "Plate Reverb", "Test Audio")}</Devices><Volume unit="linear" value="1"/></Channel></Track>
    <Track contentType="audio" id="dly" name="Slap" color="#f35b04"><Channel role="effect" destination="mc" id="dlyc"><Devices>${dev("dly", "Tape Delay", "Test Audio")}</Devices><Volume unit="linear" value="1"/></Channel></Track>
    <Track contentType="audio notes" id="master" name="Master"><Channel role="master" id="mc"><Devices>${dev("eq", "Mix EQ", "Test Audio")}${dev("comp", "Mix Compressor", "Test Audio")}${dev("lim", "Limiter", "Test Audio")}</Devices><Volume unit="linear" value="1"/></Channel></Track>
  </Structure>
  <Arrangement><Lanes timeUnit="beats"/></Arrangement>
</Project>`;
  const files = { "project.xml": xml };
  for (const k of Object.keys(UID)) files[`plugins/${k}.vstpreset`] = vstpreset(UID[k], STATE[k].comp, STATE[k].cont);
  return zip(files, ["project.xml"]);
}
/** The bridge's DBV3 blob for one of the template's settings (dawproject/plugins.ts). */
function dbv3({ comp, cont }) {
  const out = Buffer.alloc(12 + comp.length + cont.length);
  out.write("DBV3", 0, "latin1");
  out.writeUInt32LE(comp.length, 4);
  Buffer.from(comp).copy(out, 8);
  out.writeUInt32LE(cont.length, 8 + comp.length);
  Buffer.from(cont).copy(out, 12 + comp.length);
  return out.toString("base64");
}
/** Every track's name, kind and plug-ins with their settings (from the bucket by hash, else inline). */
const chains = (page) => page.evaluate(async () => {
  const m = __arrange.model, out = [];
  for (const t of [...m.tracks(), ...m.returns(), m.masterTrack()]) {
    const fx = [];
    for (const f of t.fx ?? []) fx.push({ plugin: f.plugin, name: f.name, state: f.stateHash ? await __arrange.fxState(f.stateHash) : f.state });
    out.push({ id: t.id, name: t.name, kind: t.kind, group: !!t.group, color: t.color, fx });
  }
  return out;
});

export const scenarios = [
  {
    id: "SI-01", title: "Open a song someone sent: stems from zero", minutes: 4,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      const t0 = Date.now();
      // All 13 at once, as dragged from the Finder (Import, the 13 files).
      await page.setInputFiles("#file", STEMS.map((n) => env.fix.path(`${n}.wav`)));
      await until(page, (n) => { const a = __arrange, cs = a.model.clips(); return cs.length >= n && cs.every((c) => !c.blob || a.media.get(c.blob)); }, STEMS.length, 120000);
      const tPlay = (Date.now() - t0) / 1000;
      const saved = await until(page, () => __arrange.status().text === "Saved" && !__arrange.status().unacked, null, 120000);
      const tSaved = (Date.now() - t0) / 1000;
      const cs = await placed(page);
      const key = (s) => s.replace(/\.wav$/i, "");
      const byName = Object.fromEntries(STEMS.map((n) => [n, cs.find((c) => key(c.name) === n)]));
      r.ok("13 tracks, each named from its file", STEMS.every((n) => byName[n] && byName[n].track === n), STEMS.filter((n) => byName[n]?.track !== n).map((n) => `${n} on ${byName[n]?.track ?? "none"}`).join(", ") || "all 13");
      const order = await page.evaluate(() => __arrange.model.tracks().map((t) => t.name));
      const ours = order.filter((n) => STEMS.includes(n));
      r.ok("the tracks are in the files' order", JSON.stringify(ours) === JSON.stringify(STEMS), ours.join(" "));
      const empty = order.filter((n) => !STEMS.includes(n));
      if (empty.length) r.note(`The new project's empty ${empty.join(", ")} stays above the stems`);
      r.ok("every clip starts at 0 (bar 1, 0 samples in)", STEMS.every((n) => byName[n]?.s === 0 && byName[n]?.o === 0), STEMS.filter((n) => byName[n]?.s !== 0 || byName[n]?.o !== 0).join(", ") || "all at 0");
      const warpedIn = cs.filter((c) => c.warp);
      r.note(`Warped on import: ${warpedIn.length ? warpedIn.map((c) => `${key(c.name)} at ${c.wb} BPM`).join(", ") : "none"}`);
      r.note(`All 13 playable after ${tPlay.toFixed(1)} s; ${saved ? `saved and uploaded after ${tSaved.toFixed(1)} s` : "not all saved after 2 min"}`);
      // The producer's note says 94 BPM: typed in the toolbar.
      await typeInto(page, "#bpm", "94");
      const dialog = await page.locator("[role=dialog]").count();
      if (dialog) { r.note(`Typing 94 opened "${(await page.locator("[role=dialog]").first().innerText()).slice(0, 80)}"`); await page.keyboard.press("Escape"); }
      await until(page, () => !__arrange.engine.warps.working(), null, 30000);
      await sleep(400);
      r.ok("the tempo is 94 BPM", (await page.evaluate(() => __arrange.model.bpm())) === 94);
      const after = await placed(page);
      const len = (n) => after.find((c) => key(c.name) === n)?.secs;
      const stretched = STEMS.filter((n) => Math.abs(len(n) - (n === "13_FX_Riser" ? env.fix.F9.riser : env.fix.F9.seconds)) > 0.001);
      r.ok("nothing is time-stretched by the tempo change (each file plays at its own length)", !stretched.length,
        stretched.map((n) => `${n} ${len(n).toFixed(2)} s`).join(", ") || "all at their own length");
      // On the export: each stem's click at 0 is at sample 0, and the riser ends where its file does.
      const tracks = STEMS.map((n) => byName[n]?.t).filter(Boolean);
      await exp(page, { kind: "stems", mode: "mixing", tracks }, "s");
      const starts = [];
      for (const [i, t] of tracks.entries()) starts.push([STEMS[i], Math.round(((await measure(page, "onsets", `s:${t}`, -6, 0.05))[0] ?? NaN) * 48000)]);
      const offStart = starts.filter(([, f]) => f !== 0);
      r.ok("on the export every stem starts on sample 0", !offStart.length, offStart.map(([n, f]) => `${n} ${f}`).join(", ") || "all 13");
      await r.shot(page, "stems");
    },
  },
  {
    id: "SI-02", title: "Bring in a mix template (DAWproject)", minutes: 4,
    async run(env, r) {
      const { page } = await open(env, { keys: "pt" });
      const t = await demo(page);
      const song = Object.keys(t).filter((n) => n !== "Main");
      const before = await chains(page);
      const t0 = Date.now();
      r.note("Pro Tools' Import Session Data (Shift+Option+I) and track presets have no match: Import… takes a .dawproject");
      await page.setInputFiles("#file", { name: "Mix Template.dawproject", mimeType: "application/octet-stream", buffer: Buffer.from(await template().arrayBuffer()) });
      const sheet = await until(page, () => !!document.querySelector("#import-report"), null, 60000);
      const report = sheet ? await page.locator("#import-report").innerText() : "";
      r.note(`Import report: ${report.replace(/\s+/g, " ").slice(0, 300)}`);
      await r.shot(page, "report");
      if (sheet) { await page.click('#import-report [data-act="close"]'); await page.waitForSelector("#import-report", { state: "detached" }); }
      const T = (Date.now() - t0) / 1000;
      const now = await chains(page);
      const names = now.map((x) => x.name);
      const kept = song.filter((n) => names.includes(n));
      r.ok("the song's own tracks survive the import", kept.length === song.length, `${kept.length} of ${song.length}`);
      const buses = BUSES.map(([n]) => now.find((x) => x.name === n));
      // A bus with no tracks inside comes in as a track that others play into (Audio To), as an aux in Pro Tools.
      r.ok("the 4 buses arrive with their names and colors", buses.every((b) => b && b.color === BUS_COLORS[buses.indexOf(b)]),
        BUSES.map(([n], i) => `${n}: ${buses[i] ? `${buses[i].group ? "group" : "bus track"}, color ${buses[i].color}` : "missing"}`).join(", "));
      const rets = ["Plate", "Slap"].map((n) => now.find((x) => x.name === n));
      r.ok("the 2 FX returns arrive with their plug-in", rets.every((x) => x?.kind === "return" && x.fx.length === 1), rets.map((x, i) => `${["Plate", "Slap"][i]}: ${x ? `${x.kind}, ${x.fx.length} plug-in` : "missing"}`).join(", "));
      const main = now[now.length - 1], mainBefore = before[before.length - 1];
      const mainUids = main.fx.map((f) => f.plugin);
      const want = ["eq", "comp", "lim"].map((k) => `VST3:${UID[k]}`);
      r.ok("Main gets the template's chain (EQ, compressor, limiter)", want.every((u) => mainUids.includes(u)), `${mainBefore.fx.length} on Main before, ${main.fx.length} after`);
      if (mainBefore.fx.length) r.note(`Main's own ${mainBefore.fx.length} plug-in(s) ${mainBefore.fx.every((f) => mainUids.includes(f.plugin)) ? "stay, the template's are added" : "are replaced by the template's"}`);
      // Spot-check two plug-ins' settings, byte for byte.
      const plate = rets[0]?.fx[0], lim = main.fx.find((f) => f.plugin === `VST3:${UID.lim}`);
      r.ok("plug-in settings identical (Plate's reverb, Main's limiter)", plate?.state === dbv3(STATE.rev) && lim?.state === dbv3(STATE.lim));
      r.note(`Import took ${T.toFixed(1)} s and 3 actions (Pro Tools: about 8 actions, 1 min)`);
      // Route the drums and the bass into the imported Drum Bus: select them, then Audio To on one of them (Option+Shift-click in Pro Tools).
      const bus = buses[0]?.id;
      const into = [t.Drums, t.Bass].filter(Boolean);
      if (bus && into.length) {
        await heads(page, into);
        await page.evaluate(({ a, bus }) => __arrange.act.audioTo(a, bus), { a: into[0], bus });
        await sleep(300);
        const routed = await page.evaluate(({ into, bus }) => { const m = __arrange.model, rt = m.routes(); return into.map((x) => rt.get(x)?.to === bus || m.tree?.parentOf?.(x) === bus); }, { into, bus });
        r.ok("Drums and Bass go to the imported Drum Bus in one Audio To (3 actions)", routed.every(Boolean), `${routed.filter(Boolean).length} of ${into.length}`);
      }
      r.note("Copying tracks from another project: Import Tracks (SI-03)");
      r.missing("Track presets (a track's chain, routing and color saved by name)", "the template comes in as a whole .dawproject; racks and plug-ins have presets");
      await r.shot(page, "template");
      void ids;
    },
  },
  {
    id: "SI-03", title: "Bring the rhythm section in from another song (Import Tracks)", needs: ["api"], minutes: 4,
    async run(env, r) {
      // The band's earlier song, on the server: the Demo Song as "Night Drive".
      const night = await project(env, "Night Drive");
      const src = (await open(env, { keys: "pt", project: night })).page;
      const t = await demo(src);
      r.ok("the earlier song is saved", await saved(src));
      const want = await src.evaluate((list) => list.map((id) => ({ name: __arrange.model.track(id).name,
        starts: __arrange.model.clips().filter((c) => c.span.t === id && !c.lane).map((c) => c.span.s).sort((a, b) => a - b) })), [t.Drums, t.Bass]);
      await exp(src, { kind: "stems", mode: "mixing", tracks: [t.Drums, t.Bass] }, "src");
      const srcLv = [await measure(src, "rms", `src:${t.Drums}`), await measure(src, "rms", `src:${t.Bass}`)];
      // The new song; Pro Tools' Import Session Data is Option+Shift+I, and so is Import Tracks.
      const { page } = await open(env, { keys: "pt", project: await project(env, "Night Drive (Remix)") });
      await page.keyboard.press("Alt+Shift+I");
      const asked = await until(page, (p) => !!document.querySelector(`#track-pick [data-pick-project="${p}"]`), night, 15000);
      r.ok("Option+Shift+I (Pro Tools' Import Session Data) asks which song, and lists the earlier one", asked);
      if (!asked) { await r.shot(page, "picker"); return; }
      await page.click(`#track-pick [data-pick-project="${night}"]`);
      r.ok("then lists its tracks with what's on them", await until(page, () => /\d+ clips?/.test(document.querySelector("#track-pick [data-pick-rows]")?.textContent ?? ""), null, 15000));
      for (const n of ["Drums", "Bass"]) await page.click(`#track-pick [data-pick]:has-text('${n}')`);
      await page.click("#track-pick [data-place=time]");
      r.ok("the button counts them", (await page.textContent("#track-pick [data-act=go]")).trim() === "Import 2 Tracks", await page.textContent("#track-pick [data-act=go]"));
      await r.shot(page, "picker");
      const t0 = Date.now();
      await page.click("#track-pick [data-act=go]");
      const came = await until(page, (want) => want.every((w) => __arrange.model.tracks().some((x) => x.name === w.name && __arrange.model.clips().filter((c) => c.span.t === x.id && !c.lane).length === w.starts.length)), want, 20000);
      const got = await page.evaluate((names) => names.map((n) => { const m = __arrange.model, x = m.tracks().find((y) => y.name === n);
        return { name: n, starts: x ? m.clips().filter((c) => c.span.t === x.id && !c.lane).map((c) => c.span.s).sort((a, b) => a - b) : [] }; }), want.map((w) => w.name));
      r.ok("Drums and Bass come in with all their clips", came, got.map((g) => `${g.name}: ${g.starts.length}`).join(", "));
      r.ok("At Their Time: every clip on the same tick as in the earlier song", JSON.stringify(got) === JSON.stringify(want));
      const ready = await until(page, () => __arrange.model.clips().every((c) => !c.blob || __arrange.media.get(c.blob)) && __arrange.scene().clips.every((c) => !c.pending && c.wave), null, 60000);
      r.ok("their audio plays here, nothing uploaded again", ready, `ready after ${((Date.now() - t0) / 1000).toFixed(1)} s`);
      const here = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((x) => [x.name, x.id])));
      await exp(page, { kind: "stems", mode: "mixing", tracks: [here.Drums, here.Bass] }, "dst");
      const dstLv = [await measure(page, "rms", `dst:${here.Drums}`), await measure(page, "rms", `dst:${here.Bass}`)];
      r.ok("they sound as they did in the other song (±0.1 dB)", dstLv.every((x, i) => Math.abs(x - srcLv[i]) <= 0.1), dstLv.map((x, i) => `${db2(x)} vs ${db2(srcLv[i])}`).join(", "));
      await r.shot(page, "imported");
      await page.mouse.move(5, 5);
      await page.keyboard.press("Meta+z");
      r.ok("one Cmd+Z takes the import away", await until(page, () => !__arrange.model.tracks().some((x) => x.name === "Drums" || x.name === "Bass")));
    },
  },
];
