// DAWproject reader tests (web/src/arrange/dawproject/). The fixtures follow
// Bitwig's own sample projects (README example from Bitwig Studio 5.0, and the
// files its DawProjectTest writes: AudioRAW_SECONDS, AudioRAW_BEATS,
// AudioWARPED with fades, offsets and clip starts, the complex project with
// plug-ins, cue markers, alias clips and volume automation), plus cases the
// samples don't cover: VST3 and AU presets, groups, returns and sends, tempo
// automation, looped clips, audio outside the file, a deflated project.xml,
// Session View scenes, warp modes and typed parameters; then export, read
// back and import into a project.
// Usage (from web/): node scripts/dawproject-test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createServer } from "vite";
import { aupreset, vstpreset, wav, zip } from "./dawproject-fixtures.mjs";

// model.ts imports loro-crdt's web build, which Node loads once its Wasm is in.
const loro = await import("loro-crdt/web");
loro.initSync({ module: readFileSync(new URL("../node_modules/loro-crdt/web/loro_wasm_bg.wasm", import.meta.url)) });
const vite = await createServer({
  root: new URL("..", import.meta.url).pathname, configFile: false, appType: "custom", logLevel: "error",
  server: { middlewareMode: true }, optimizeDeps: { noDiscovery: true, include: [] },
});
const { readDawproject, MAX_IMPORT_STATE } = await vite.ssrLoadModule("/src/arrange/dawproject/read.ts");

const near = (a, b, eps, what) => assert.ok(Math.abs(a - b) <= eps, `${what}: ${a} is not within ${eps} of ${b}`);
const tests = [];
const test = (name, fn) => tests.push([name, fn]);

// ---------- Bitwig Studio 5.0 example (README) ----------

const bitwigReadme = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Project version="1.0">
  <Application name="Bitwig Studio" version="5.0"/>
  <Transport>
    <Tempo max="666.000000" min="20.000000" unit="bpm" value="149.000000" id="id0" name="Tempo"/>
    <TimeSignature denominator="4" numerator="4" id="id1"/>
  </Transport>
  <Structure>
    <Track contentType="notes" loaded="true" id="id2" name="Bass" color="#a2eabf">
      <Channel audioChannels="2" destination="id15" role="regular" solo="false" id="id3">
        <Devices>
          <ClapPlugin deviceID="org.surge-synth-team.surge-xt" deviceName="Surge XT" deviceRole="instrument" loaded="true" id="id7" name="Surge XT">
            <Parameters/>
            <Enabled value="true" id="id8" name="On/Off"/>
            <State path="plugins/d19b1f6e-bbb6-42fe-a6c9-54b41d97a05d.clap-preset"/>
          </ClapPlugin>
        </Devices>
        <Mute value="false" id="id6" name="Mute"/>
        <Pan max="1.000000" min="0.000000" unit="normalized" value="0.500000" id="id5" name="Pan"/>
        <Volume max="2.000000" min="0.000000" unit="linear" value="0.659140" id="id4" name="Volume"/>
      </Channel>
    </Track>
    <Track contentType="audio" loaded="true" id="id9" name="Drumloop" color="#b53bba">
      <Channel audioChannels="2" destination="id15" role="regular" solo="false" id="id10">
        <Mute value="false" id="id13" name="Mute"/>
        <Pan max="1.000000" min="0.000000" unit="normalized" value="0.500000" id="id12" name="Pan"/>
        <Volume max="2.000000" min="0.000000" unit="linear" value="0.177125" id="id11" name="Volume"/>
      </Channel>
    </Track>
    <Track contentType="audio notes" loaded="true" id="id14" name="Master">
      <Channel audioChannels="2" role="master" solo="false" id="id15">
        <Mute value="false" id="id18" name="Mute"/>
        <Pan max="1.000000" min="0.000000" unit="normalized" value="0.500000" id="id17" name="Pan"/>
        <Volume max="2.000000" min="0.000000" unit="linear" value="1.000000" id="id16" name="Volume"/>
      </Channel>
    </Track>
  </Structure>
  <Arrangement id="id19">
    <Lanes timeUnit="beats" id="id20">
      <Lanes track="id2" id="id21">
        <Clips id="id22">
          <Clip time="0.0" duration="8.0" playStart="0.0">
            <Notes id="id23">
              <Note time="0.000000" duration="0.250000" channel="0" key="65" vel="0.787402" rel="0.787402"/>
              <Note time="1.000000" duration="0.250000" channel="0" key="65" vel="0.787402" rel="0.787402"/>
              <Note time="4.000000" duration="0.250000" channel="0" key="65" vel="0.787402" rel="0.787402"/>
              <Note time="5.000000" duration="0.250000" channel="0" key="65" vel="0.787402" rel="0.787402"/>
              <Note time="0.500000" duration="0.250000" channel="0" key="64" vel="0.787402" rel="0.787402"/>
              <Note time="4.500000" duration="0.250000" channel="0" key="64" vel="0.787402" rel="0.787402"/>
              <Note time="1.500000" duration="2.500000" channel="0" key="53" vel="0.787402" rel="0.787402"/>
              <Note time="5.500000" duration="0.250000" channel="0" key="53" vel="0.787402" rel="0.787402"/>
              <Note time="6.000000" duration="2.000000" channel="0" key="53" vel="0.787402" rel="0.787402"/>
            </Notes>
          </Clip>
        </Clips>
      </Lanes>
      <Lanes track="id9" id="id24">
        <Clips id="id25">
          <Clip time="0.0" duration="8.00003433227539" playStart="0.0" loopStart="0.0" loopEnd="8.00003433227539" fadeTimeUnit="beats" fadeInTime="0.0" fadeOutTime="0.0" name="Drumfunk3 170bpm">
            <Clips id="id26">
              <Clip time="0.0" duration="8.00003433227539" contentTimeUnit="beats" playStart="0.0" fadeTimeUnit="beats" fadeInTime="0.0" fadeOutTime="0.0">
                <Warps contentTimeUnit="seconds" timeUnit="beats" id="id28">
                  <Audio algorithm="stretch" channels="2" duration="2.823541666666667" sampleRate="48000" id="id27">
                    <File path="audio/Drumfunk3 170bpm.wav"/>
                  </Audio>
                  <Warp time="0.0" contentTime="0.0"/>
                  <Warp time="8.00003433227539" contentTime="2.823541666666667"/>
                </Warps>
              </Clip>
            </Clips>
          </Clip>
        </Clips>
      </Lanes>
      <Lanes track="id14" id="id29">
        <Clips id="id30"/>
      </Lanes>
    </Lanes>
  </Arrangement>
  <Scenes/>
</Project>`;

test("Bitwig 5.0 example: MIDI skipped, warped drum loop stretched", async () => {
  const { plan } = await readDawproject(zip({
    "project.xml": bitwigReadme, "metadata.xml": "<MetaData/>",
    "audio/Drumfunk3 170bpm.wav": wav(), "plugins/d19b1f6e-bbb6-42fe-a6c9-54b41d97a05d.clap-preset": new Uint8Array([1, 2, 3]),
  }));
  assert.equal(plan.app, "Bitwig Studio 5.0");
  assert.equal(plan.bpm, 149);
  assert.deepEqual(plan.sig, [4, 4]);
  assert.equal(plan.tracks.length, 1, "only the audio track comes in");
  const t = plan.tracks[0];
  assert.equal(t.name, "Drumloop");
  assert.equal(t.color, "#b53bba");
  near(t.volumeDb, 20 * Math.log10(0.177125), 1e-9, "linear volume to dB");
  near(t.pan, 0, 1e-9, "normalized pan 0.5 is centre");
  assert.equal(t.clips.length, 1);
  const c = t.clips[0];
  assert.equal(c.name, "Drumfunk3 170bpm");
  assert.equal(c.file, "audio/Drumfunk3 170bpm.wav");
  near(c.start, 0, 1e-9, "start");
  near(c.length, (8.00003433227539 * 60) / 149, 1e-9, "8 beats at 149 BPM");
  assert.ok(c.warp, "170 BPM loop at 149 BPM is stretched");
  assert.deepEqual(c.warp.map(([o]) => +o.toFixed(6)), [0, +((8.00003433227539 * 60) / 149).toFixed(6)]);
  near(c.warp[1][1], 2.823541666666667, 1e-9, "warp ends at the end of the file");
  assert.equal(plan.master.volumeDb, 0);
  assert.ok(plan.report.skipped.some((s) => s.includes("Bass (9 notes, Surge XT)")), plan.report.skipped.join("\n"));
  assert.ok(plan.report.changed.some((s) => s.includes("Drumloop: 1 stretched clip at 88% speed comes in warped")), plan.report.changed.join("\n"));
});

// ---------- DawProjectTest.createAudioExample ----------

const audioProject = ({ unit, clip, bpm = 155 }) => `<?xml version="1.0" encoding="UTF-8"?>
<Project version="1.0">
  <Application name="Test" version="1.0"/>
  <Transport><Tempo unit="bpm" value="${bpm}" id="id0"/></Transport>
  <Structure>
    <Track contentType="" id="id1" name="Master"><Channel role="master" audioChannels="2" id="id2">
      <Volume unit="linear" value="1.0" id="id3"/><Pan unit="normalized" value="0.5" id="id4"/></Channel></Track>
    <Track contentType="audio" id="id5" name="Audio"><Channel role="regular" audioChannels="2" destination="id2" id="id6">
      <Volume unit="linear" value="1.0" id="id7"/><Pan unit="normalized" value="0.5" id="id8"/></Channel></Track>
  </Structure>
  <Arrangement id="id9"><Lanes timeUnit="${unit}" id="id10"><Clips track="id5" id="id11">${clip}</Clips></Lanes></Arrangement>
  <Scenes/>
</Project>`;
const audioEl = `<Audio channels="2" duration="3.097" sampleRate="44100" id="id12"><File path="white-glasses.wav"/></Audio>`;
const read = (xml, extra = {}, deflate = []) => readDawproject(zip({ "project.xml": xml, "white-glasses.wav": wav(), ...extra }, deflate)).then((r) => r.plan);

test("AudioRAW_SECONDS with fades, offset and clip start", async () => {
  const plan = await read(audioProject({ unit: "seconds", clip:
    `<Clip time="1.0" duration="3.097" contentTimeUnit="seconds" playStart="1.0" playStop="3.097" fadeTimeUnit="seconds" fadeInTime="0.1" fadeOutTime="0.1">${audioEl}</Clip>` }));
  const c = plan.tracks[0].clips[0];
  near(c.start, 1, 1e-9, "starts at 1 s");
  near(c.offset, 1, 1e-9, "plays from 1 s into the file");
  near(c.length, 2.097, 1e-9, "the rest of the file");
  near(c.fadeIn, 0.1, 1e-9, "fade in");
  assert.equal(c.fadeOut, 0, "the file ends before the clip's fade-out starts");
  assert.equal(c.warp, null);
});

test("AudioRAW_BEATS: 8 beats at 155 BPM", async () => {
  const plan = await read(audioProject({ unit: "beats", clip:
    `<Clip time="0.0" duration="8.0" contentTimeUnit="seconds" playStart="0.0" playStop="3.097">${audioEl}</Clip>` }));
  const c = plan.tracks[0].clips[0];
  near(c.length, (8 * 60) / 155, 1e-9, "clip length");
  assert.equal(c.warp, null, "plain audio is never stretched");
});

test("AudioWARPED with fades: natural speed needs no render, fades in beats", async () => {
  const warped = (bpm) => audioProject({ bpm, unit: "beats", clip:
    `<Clip time="0.0" duration="8.0" contentTimeUnit="beats" playStart="0.0" fadeTimeUnit="beats" fadeInTime="0.25" fadeOutTime="0.25">
      <Warps contentTimeUnit="seconds">${audioEl}<Warp time="0.0" contentTime="0.0"/><Warp time="8.0" contentTime="3.097"/></Warps></Clip>` });
  const a = (await read(warped(155))).tracks[0].clips[0];
  assert.equal(a.warp, null, "3.097 s over 8 beats at 155 BPM is natural speed");
  near(a.fadeIn, (0.25 * 60) / 155, 1e-9, "quarter-beat fade in");
  near(a.fadeOut, (0.25 * 60) / 155, 1e-6, "quarter-beat fade out");
  const b = (await read(warped(120))).tracks[0].clips[0];
  assert.ok(b.warp, "at 120 BPM it is stretched");
  near(b.length, 4, 1e-9, "8 beats at 120 BPM");
  near(b.warp.at(-1)[1], 3.097, 1e-9, "the whole file over the clip");
});

test("AudioWARPEDOffset: playStart in beats inside a warped clip", async () => {
  const c = (await read(audioProject({ bpm: 120, unit: "beats", clip:
    `<Clip time="0.0" duration="8.0" contentTimeUnit="beats" playStart="1.0">
      <Warps contentTimeUnit="seconds">${audioEl}<Warp time="0.0" contentTime="0.0"/><Warp time="8.0" contentTime="3.097"/></Warps></Clip>` }))).tracks[0].clips[0];
  near(c.length, 3.5, 1e-9, "7 beats of audio left");
  near(c.warp[0][1], 3.097 / 8, 1e-9, "starts one warped beat into the file");
});

// ---------- DawProjectTest.createDummyProject (complex) ----------

test("complex project: notes only, cue markers, alias clips, Main plug-in, volume automation", async () => {
  const tracks = [0, 1, 2].map((i) => `
    <Track contentType="notes" id="t${i}" name="Track ${i + 1}" color="#${String(i).repeat(6)}">
      <Channel role="regular" audioChannels="2" destination="mc" id="c${i}"><Volume unit="linear" value="1.0" id="v${i}"/><Pan unit="normalized" value="0.5" id="p${i}"/></Channel></Track>`).join("");
  const lanes = [0, 1, 2].map((i) => `
    <Lanes track="t${i}" id="l${i}"><Clips id="cl${i}">
      <Clip time="${8 * i}" duration="4.0" name="Clip ${i}"><Notes id="n${i}">${Array.from({ length: 8 }, (_, j) => `<Note time="${0.5 * j}" duration="0.5" key="${36 + 12 * (j % (1 + i))}" vel="0.8" rel="0.5"/>`).join("")}</Notes></Clip>
      <Clip time="${32 + 8 * i}" duration="4.0" name="Alias Clip ${i}" reference="n${i}"/>
    </Clips>${i === 0 ? `<Points id="pts"><Target parameter="v0"/><RealPoint time="0.0" value="0.0" interpolation="linear"/><RealPoint time="8.0" value="1.0" interpolation="linear"/></Points>` : ""}</Lanes>`).join("");
  const plan = await read(`<Project version="1.0"><Application name="Test" version="1.0"/>
    <Structure><Track contentType="" id="mt" name="Master"><Channel role="master" id="mc"><Devices>
      <Vst3Plugin deviceName="Limiter" deviceRole="audioFX" id="lim"><State path="plugin-states/12323545.vstpreset"/></Vst3Plugin>
    </Devices><Volume unit="linear" value="1.0" id="mv"/></Channel></Track>${tracks}</Structure>
    <Arrangement id="a"><Lanes timeUnit="beats" id="al">${lanes}</Lanes>
      <Markers id="m"><Marker time="0" name="Verse"/><Marker time="24" name="Chorus"/></Markers></Arrangement><Scenes/></Project>`);
  assert.equal(plan.bpm, 120, "no transport: 120 BPM");
  assert.equal(plan.tracks.length, 0, "notes-only tracks are MIDI");
  assert.deepEqual(plan.markers, [{ sec: 0, name: "Verse" }, { sec: 12, name: "Chorus" }]);
  const midi = plan.report.skipped.find((s) => s.startsWith("MIDI tracks"));
  assert.ok(midi?.includes("Track 1 (16 notes)"), "alias clips count their notes too");
  assert.ok(plan.report.skipped.some((s) => s.startsWith("Main: Limiter (no plug-in id)")), plan.report.skipped.join("\n"));
});

// ---------- Beyond the samples ----------

test("plug-ins: VST3 preset becomes the bridge's DBV3 blob, AU preset gives the AU id, built-ins are listed", async () => {
  const comp = new Uint8Array([1, 2, 3, 4, 5]), cont = new Uint8Array([9, 8]);
  const plan = await read(audioProject({ unit: "beats", clip: `<Clip time="0" duration="4" contentTimeUnit="seconds">${audioEl}</Clip>` })
    .replace(`<Volume unit="linear" value="1.0" id="id7"/>`, `<Devices>
      <Vst3Plugin deviceID="not-the-preset-id" deviceName="Delay" deviceVendor="Steinberg" deviceRole="audioFX" id="d1">
        <Parameters><RealParameter parameterID="100" name="Feedback" unit="normalized" value="0.4" id="d1p"/></Parameters>
        <Enabled value="false" id="d1e"/><State path="plugins/delay.vstpreset"/></Vst3Plugin>
      <AuPlugin deviceID="x" deviceName="AUDelay" deviceVendor="Apple" deviceRole="audioFX" id="d2"><State path="plugins/delay.aupreset"/></AuPlugin>
      <Equalizer deviceName="EQ+" deviceRole="audioFX" id="d3"/>
      <Vst3Plugin deviceName="Huge" deviceRole="audioFX" id="d4"><State path="plugins/huge.vstpreset"/></Vst3Plugin>
    </Devices><Volume unit="linear" value="1.0" id="id7"/>`)
    .replace("</Lanes></Arrangement>", `<Points track="id5"><Target parameter="d1p"/><RealPoint time="0" value="0.2" interpolation="linear"/><RealPoint time="4" value="0.8"/></Points></Lanes></Arrangement>`),
  {
    "plugins/delay.vstpreset": vstpreset("abcdef0123456789abcdef0123456789", comp, cont),
    "plugins/delay.aupreset": aupreset,
    "plugins/huge.vstpreset": vstpreset("A".repeat(32), new Uint8Array(MAX_IMPORT_STATE), new Uint8Array(0)),
  });
  const fx = plan.tracks[0].fx;
  assert.deepEqual(fx.map((f) => [f.plugin, f.format, f.name, f.bypass]), [
    ["VST3:ABCDEF0123456789ABCDEF0123456789", "VST3", "Delay", true],
    ["AU:aufx:dely:appl", "AU", "AUDelay", false],
    [`VST3:${"A".repeat(32)}`, "VST3", "Huge", false],
  ]);
  const dbv3 = Uint8Array.from(atob(fx[0].state), (ch) => ch.charCodeAt(0));
  assert.deepEqual([...dbv3], [0x44, 0x42, 0x56, 0x33, 5, 0, 0, 0, 1, 2, 3, 4, 5, 2, 0, 0, 0, 9, 8], "DBV3: comp then cont");
  assert.equal(atob(fx[1].state), aupreset, "AU preset passes through");
  assert.equal(fx[2].state, null, "settings over the sync cap stay behind");
  assert.ok(plan.report.changed.some((s) => s.includes("Huge are too large")));
  assert.ok(plan.report.skipped.some((s) => s.startsWith("Audio: EQ+")), plan.report.skipped.join("\n"));
  const lane = plan.tracks[0].auto.find((a) => a.target.startsWith("fx:"));
  assert.equal(lane.target, `fx:${fx[0].key}:100`, "plug-in lane keyed by slot and parameter id");
  assert.equal(lane.name, "Feedback");
  assert.deepEqual(lane.points.map((p) => [p.sec, p.value, p.hold]), [[0, 0.2, false], [(4 * 60) / 155, 0.8, true]]);
});

test("groups come in as groups with their tracks inside; returns and sends; volume, pan and Main automation", async () => {
  const plan = await read(`<Project version="1.0"><Application name="Cubase" version="14"/>
    <Transport><Tempo unit="bpm" value="100"/></Transport>
    <Structure>
      <Track id="g" name="Drums" contentType="tracks"><Channel id="gc" role="submix" destination="mc">
        <Devices><Vst3Plugin deviceID="ABCDEF0123456789ABCDEF0123456789" deviceName="Glue" deviceRole="audioFX" id="gd"/></Devices>
        <Volume unit="decibel" value="-6" id="gv"/><Pan unit="normalized" value="0.75" id="gp"/><Mute value="true" id="gm"/></Channel>
        <Track id="k" name="Kick" contentType="audio"><Channel id="kc" destination="gc"><Volume unit="decibel" value="-3" id="kv"/>
          <Pan unit="normalized" value="0.25" id="kp"/>
          <Sends><Send destination="rc" type="pre" id="s1"><Volume unit="decibel" value="-12" id="s1v"/></Send>
                 <Send destination="rc2" type="post" id="s2"><Volume unit="decibel" value="-inf" id="s2v"/></Send></Sends></Channel></Track>
      </Track>
      <Track id="r" name="Reverb" contentType="audio"><Channel id="rc" role="effect" destination="mc"><Volume unit="decibel" value="-2" id="rv"/></Channel></Track>
      <Track id="r2" name="Delay" contentType="audio"><Channel id="rc2" role="effect" destination="mc"/></Track>
      <Track id="m" name="Master"><Channel id="mc" role="master"><Volume unit="decibel" value="-1" id="mv"/></Channel></Track>
    </Structure>
    <Arrangement><Lanes timeUnit="beats">
      <Lanes track="k"><Clips><Clip time="4" duration="4" contentTimeUnit="seconds"><Audio duration="3" channels="2" sampleRate="48000"><File path="kick.wav"/></Audio></Clip></Clips>
        <Points unit="decibel"><Target parameter="kv"/><RealPoint time="0" value="0"/><RealPoint time="4" value="-inf" interpolation="linear"/></Points>
        <Points><Target parameter="kp"/><RealPoint time="0" value="0" interpolation="linear"/><RealPoint time="2" value="1"/></Points>
        <Points><Target parameter="s1v"/><RealPoint time="0" value="0"/></Points></Lanes>
      <Points track="m"><Target parameter="mv"/><RealPoint time="8" value="-10"/></Points>
    </Lanes></Arrangement></Project>`, { "kick.wav": wav() });
  assert.deepEqual(plan.tracks.map((t) => [t.name, t.kind]), [["Drums", "audio"], ["Kick", "audio"], ["Reverb", "return"], ["Delay", "return"]]);
  const [drums, kick] = plan.tracks;
  assert.deepEqual([drums.volumeDb, drums.pan, drums.mute, drums.fx.map((f) => f.name), drums.clips.length], [-6, 0.5, true, ["Glue"], 0], "the group keeps its own mixer and plug-ins");
  assert.equal(drums.group, true, "a Track with Tracks inside is a group");
  assert.equal(kick.parent, drums.key, "Kick sits in the group");
  assert.equal(kick.out, undefined, "and plays into it with no Audio To");
  assert.equal(drums.out, undefined, "the group plays to Main");
  assert.equal(kick.volumeDb, -3, "nothing folded in");
  assert.equal(kick.mute, false);
  assert.equal(kick.pan, -0.5);
  near(kick.clips[0].start, 2.4, 1e-9, "beat 4 at 100 BPM");
  near(kick.clips[0].length, 2.4, 1e-9, "clip end before the file end");
  assert.deepEqual(kick.sends, [{ to: plan.tracks[2].key, db: -12, pre: true }], "the -inf send is dropped");
  assert.deepEqual(kick.auto.map((a) => a.target), ["vol", "pan"]);
  assert.deepEqual(kick.auto[0].points.map((p) => [p.sec, p.value, p.hold]), [[0, 0, true], [2.4, -200, false]]);
  assert.deepEqual(kick.auto[1].points.map((p) => [p.sec, p.value]), [[0, -1], [1.2, 1]]);
  assert.equal(plan.tracks[2].volumeDb, -2);
  assert.equal(plan.master.volumeDb, -1);
  assert.deepEqual(plan.master.auto[0].points.map((p) => [p.sec, p.value]), [[4.8, -10]]);
  assert.ok(plan.report.skipped.some((s) => s === "Kick: automation of send levels"), plan.report.skipped.join("\n"));
});

test("Audio To: a channel routed into another track, a submix or a return; a track inside a group sits in it", async () => {
  const clip = (t) => `<Lanes track="${t}"><Clips><Clip time="0" duration="4" contentTimeUnit="seconds"><Audio duration="3" channels="2" sampleRate="48000"><File path="a.wav"/></Audio></Clip></Clips></Lanes>`;
  const plan = await read(`<Project version="1.0"><Transport><Tempo unit="bpm" value="120"/></Transport>
    <Structure>
      <Track id="b" name="Bus" contentType="audio"><Channel id="bc" destination="mc"/></Track>
      <Track id="s" name="Snare" contentType="audio"><Channel id="sc" destination="bc"/></Track>
      <Track id="g" name="Group" contentType="audio"><Channel id="gc" role="submix" destination="bc"/>
        <Track id="h" name="Hat" contentType="audio"><Channel id="hc" destination="gc"/></Track>
        <Track id="c" name="Clap" contentType="audio"><Channel id="cc"/></Track></Track>
      <Track id="v" name="Vox" contentType="audio"><Channel id="vc" destination="rc"/></Track>
      <Track id="k" name="Keys" contentType="audio"><Channel id="kc" destination="mc"/></Track>
      <Track id="r" name="Verb" contentType="audio"><Channel id="rc" role="effect" destination="mc"/></Track>
      <Track id="m" name="Master"><Channel id="mc" role="master"/></Track>
    </Structure>
    <Arrangement><Lanes timeUnit="beats">${["b", "s", "h", "c", "v", "k"].map(clip).join("")}</Lanes></Arrangement></Project>`, { "a.wav": wav() });
  const by = Object.fromEntries(plan.tracks.map((t) => [t.name, t]));
  assert.equal(by.Snare.out, by.Bus.key, "into an audio track");
  assert.deepEqual([by.Hat.parent, by.Hat.out], [by.Group.key, undefined], "in the group, routed to it");
  assert.deepEqual([by.Clap.parent, by.Clap.out], [by.Group.key, undefined], "in the group, no destination");
  assert.equal(by.Group.out, by.Bus.key, "the group into the bus");
  assert.equal(by.Vox.out, by.Verb.key, "into a return");
  assert.equal(by.Keys.out, undefined, "the master");
  assert.equal(by.Bus.out, undefined);
});

test("tempo automation: clips stay at the time they were heard", async () => {
  const plan = await read(`<Project version="1.0"><Transport><Tempo unit="bpm" value="120"/></Transport>
    <Structure><Track id="a" name="A" contentType="audio"><Channel id="ac"/></Track></Structure>
    <Arrangement>
      <TempoAutomation unit="bpm"><RealPoint time="0" value="120"/><RealPoint time="8" value="60"/><RealPoint time="16" value="60" interpolation="linear"/><RealPoint time="24" value="120"/></TempoAutomation>
      <Lanes timeUnit="beats"><Lanes track="a"><Clips>
        <Clip time="16" duration="4" contentTimeUnit="seconds"><Audio duration="10" channels="2" sampleRate="48000"><File path="a.wav"/></Audio></Clip>
        <Clip time="24" duration="4" contentTimeUnit="beats"><Warps contentTimeUnit="seconds"><Audio duration="10" channels="2" sampleRate="48000"><File path="a.wav"/></Audio>
          <Warp time="0" contentTime="0"/><Warp time="4" contentTime="2"/></Warps></Clip>
      </Clips></Lanes></Lanes></Arrangement></Project>`, { "a.wav": wav() });
  assert.equal(plan.bpm, 120);
  const [a, b] = plan.tracks[0].clips;
  near(a.start, 4 + 8, 1e-9, "8 beats at 120 then 8 at 60");
  // Beats 16-24 ramp from 60 to 120 BPM (7.5 BPM per beat): beat x takes 60 / (60 + 7.5 x) s.
  near(a.length, 8 * Math.log(1.5), 1e-9, "4 beats into the ramp");
  assert.equal(a.warp, null);
  const ramp = 8 * Math.log(2); // the whole ramp
  near(b.start, 12 + ramp, 1e-9, "after the ramp");
  near(b.length, 2, 1e-9, "4 beats at 120");
  assert.equal(b.warp, null, "2 s of audio over 4 beats at 120 BPM is natural speed");
  assert.deepEqual(plan.tempo.map((p) => [p.beat, p.bpm, p.linear]), [[0, 120, false], [8, 60, false], [16, 60, true], [24, 120, false]], "the map comes along for an empty project");
  const { planMap } = await vite.ssrLoadModule("/src/arrange/dawproject/apply.ts");
  const { map } = planMap(plan, 48000);
  assert.deepEqual(map.points.map((p) => [p.tick / 960, p.bpm, p.ramp]), [[8, 60, false], [16, 60, false], [24, 120, true]], "a linear point is a ramp on the next one");
  near(map.frameAt(24 * 960) / 48000, 12 + ramp, 1e-6, "the same seconds as the file");
});

test("tempo map: steps, ramps and signature changes export and import back the same", async () => {
  const { Model } = await vite.ssrLoadModule("/src/arrange/model.ts");
  const { writeDawproject } = await vite.ssrLoadModule("/src/arrange/dawproject/write.ts");
  const { importDawproject } = await vite.ssrLoadModule("/src/arrange/dawproject/apply.ts");
  const { LoroDoc } = loro;
  const project = (user) => {
    const m = new Model(new LoroDoc(), user);
    const main = m.tree.createNode();
    main.data.set("kind", "master");
    m.meta.set("masterId", main.id);
    return m;
  };
  const m = project("anna"), rate = m.rate();
  m.importProject({ bpm: 120, sig: [4, 4], clearEmpty: false, markers: [{ tick: 20 * 960, name: "Late" }], master: null, tracks: [
    { kind: "audio", name: "A", color: 1, volumeDb: 0, pan: 0, mute: false, fx: [], sends: [], out: null, auto: [],
      clips: [{ tick: 30 * 960, blob: "h1", frames: rate, offset: 0, name: "Hit", fades: null }] }] });
  m.editTempo([{ tick: 8 * 960, bpm: 90 }, { tick: 16 * 960, bpm: 140, ramp: true }, { tick: 28 * 960, bpm: 70 }]);
  m.editSigs([{ bar: 3, n: 7, d: 8 }, { bar: 5, n: 3, d: 4 }]);
  const out = writeDawproject(m, { title: "Song", format: "int24", audio: () => ({ channels: [new Float32Array(rate), new Float32Array(rate)], frames: rate }), audioName: () => "hit" });
  const { plan } = await readDawproject(out.blob);
  assert.equal(plan.tempo.length, 4, "four tempo points");
  assert.deepEqual(plan.sigs.map((x) => [x.n, x.d]), [[4, 4], [7, 8], [3, 4]]);
  const m2 = project("ben");
  const media = { importFile: async (f) => ({ hash: `h:${f.name}`, name: f.name, rate, channels: 2, frames: rate }) };
  const report = await importDawproject(new File([out.blob], "song.dawproject"), { model: m2, media, user: "ben", group: (w) => w(), progress: () => {} });
  const strip = (x) => x.tempoMap().sig();
  assert.equal(strip(m2), strip(m), "the same map");
  near(m2.clipFrame(m2.clips()[0]), m.clipFrame(m.clips()[0]), 1, "the clip on the same frame");
  assert.equal(m2.markers()[0].tick, 20 * 960, "the marker on its bar");
  assert.ok(report.imported.some((l) => l.includes("with 3 tempo changes and 2 time signature changes")), report.imported.join("\n"));
});

test("looped clip repeats its loop; negative fade-in starts the clip early; external audio is reported", async () => {
  const plan = await read(audioProject({ bpm: 120, unit: "beats", clip: `
    <Clip time="0" duration="10" contentTimeUnit="seconds" playStart="0.5" loopStart="0" loopEnd="1" name="Loop">${audioEl}</Clip>
    <Clip time="8" duration="2" contentTimeUnit="seconds" playStart="1" fadeTimeUnit="seconds" fadeInTime="-0.25" name="XF">${audioEl}</Clip>
    <Clip time="12" duration="2" contentTimeUnit="seconds"><Audio duration="3" channels="2" sampleRate="48000"><File path="/Users/leo/far.wav" external="true"/></Audio></Clip>` }));
  const clips = plan.tracks[0].clips;
  const loop = clips.filter((c) => c.name === "Loop");
  assert.equal(loop.length, 6, "0.5 s, four whole loops and 0.5 s fill 5 s (10 beats at 120)");
  near(loop[0].offset, 0.5, 1e-9, "first pass starts at playStart");
  near(loop[0].length, 0.5, 1e-9, "first pass runs to loopEnd");
  near(loop[1].start, 0.5, 1e-9, "second pass right after");
  near(loop[1].offset, 0, 1e-9, "from loopStart");
  near(loop.at(-1).start + loop.at(-1).length, 5, 1e-9, "the last pass ends with the clip");
  const xf = clips.find((c) => c.name === "XF");
  near(xf.start, 3.75, 1e-9, "starts 0.25 s early");
  near(xf.offset, 0.75, 1e-9, "and plays the audio before playStart");
  near(xf.fadeIn, 0.25, 1e-9, "fading in over the crossfade");
  assert.ok(plan.report.skipped.some((s) => s.includes("far.wav")), plan.report.skipped.join("\n"));
});

test("deflated project.xml and Windows paths", async () => {
  const xml = audioProject({ unit: "seconds", clip: `<Clip time="0" duration="1" contentTimeUnit="seconds"><Audio duration="3" channels="2" sampleRate="44100"><File path="audio\\take 1.wav"/></Audio></Clip>` });
  const plan = await read(xml, { "audio/take 1.wav": wav() }, ["project.xml"]);
  assert.equal(plan.tracks[0].clips[0].file, "audio/take 1.wav");
});

test("values out of range: a clip far past a day is left out; a bad tempo or pan fails the import", async () => {
  const plan = await read(audioProject({ unit: "seconds", clip:
    `<Clip time="1.0" duration="3.097" contentTimeUnit="seconds" playStart="0">${audioEl}</Clip>` +
    `<Clip time="1e9" duration="3.097" contentTimeUnit="seconds" playStart="0">${audioEl}</Clip>` }));
  assert.equal(plan.tracks[0].clips.length, 1, "the clip at 10^9 s is left out");
  assert.ok(plan.report.skipped.some((s) => s.includes("1 clip with times out of range")), plan.report.skipped.join("\n"));
  const { checkPlan } = await vite.ssrLoadModule("/src/arrange/dawproject/check.ts");
  assert.throws(() => checkPlan({ ...plan, bpm: NaN }), /out of range/);
  assert.throws(() => checkPlan({ ...plan, tracks: [{ ...plan.tracks[0], pan: 7 }] }), /out of range/);
});

// ---------- Export (write.ts), read back ----------

test("export: tracks, comp-free clips, sends, Audio To, plug-ins with settings and automation come back on import", async () => {
  const { Model } = await vite.ssrLoadModule("/src/arrange/model.ts");
  const { writeDawproject, vstPresetFile } = await vite.ssrLoadModule("/src/arrange/dawproject/write.ts");
  const { fromBase64 } = await vite.ssrLoadModule("/src/bytes.ts");
  const { LoroDoc } = loro;
  const m = new Model(new LoroDoc(), "anna");
  const master = m.tree.createNode();
  master.data.set("kind", "master");
  m.meta.set("masterId", master.id);
  const b64 = (a) => Buffer.from(a).toString("base64");
  const dbv3 = new Uint8Array([0x44, 0x42, 0x56, 0x33, 3, 0, 0, 0, 1, 2, 3, 2, 0, 0, 0, 9, 8]);
  const rate = m.rate();
  const pcm = new Map([["h1", { channels: [new Float32Array(rate).fill(0.25), new Float32Array(rate).fill(-0.25)], frames: rate }]]);
  const fx = [
    { key: "v", plugin: "VST3:ABCDEF0123456789ABCDEF0123456789", name: "Delay", vendor: "Steinberg", format: "VST3", bypass: true, state: b64(dbv3), by: "anna" },
    { key: "a", plugin: "AU:aufx:dely:appl", name: "AUDelay", vendor: "Apple", format: "AU", bypass: false, state: b64(new TextEncoder().encode("<plist/>")), by: "anna" },
    { key: "c", plugin: "CLAP:com.dawbridge.test-delay", name: "Test CLAP Delay", vendor: "DAW Bridge", format: "CLAP", bypass: false, state: b64(new Uint8Array(8)), by: "anna" },
    { key: "t", plugin: "Test:gain", name: "Test Gain", vendor: "Test", format: "Test", bypass: false, state: null, by: "anna" },
  ];
  const [gtr, ret] = m.importProject({
    bpm: 100, sig: [3, 4], clearEmpty: false, markers: [{ tick: 960 * 3, name: "Verse" }],
    master: { volumeDb: -3, auto: [{ target: "vol", meta: {}, points: [[0, -3, 0], [960 * 6, -9, 0]] }], fx: [] },
    tracks: [
      { kind: "audio", name: "Gtr", color: 2, volumeDb: -6, pan: -0.5, mute: true, fx, sends: [{ to: 1, db: -12, pre: true }],
        clips: [{ tick: 960 * 2, blob: "h1", frames: rate / 2, offset: rate / 4, name: "Riff", fades: [480, 960, "lin", "lin"] },
                { tick: 960 * 8, blob: "gone", frames: 100, offset: 0, name: "Lost", fades: null }],
        auto: [{ target: "pan", meta: {}, points: [[0, -1, 0], [960 * 4, 1, 0]] },
               { target: "fx:c:1", meta: { steps: 0 }, points: [[0, 0.2, 0], [960, 0.8, 0]] }] },
      { kind: "return", name: "Verb", color: 4, volumeDb: 0, pan: 0, mute: false, fx: [], sends: [], clips: [], auto: [] },
    ],
  });
  m.setAudioTo(gtr, ret);
  m.setFxParam(gtr, "c", "1", 0.5, true);
  m.setFxState(gtr, "c", fx[2].plugin, fx[2].state, [{ id: "1", name: "Delay", unit: "s", text: "0.500 s", v: 0.5 }]);
  const out = writeDawproject(m, { title: "Song", format: "int24", audio: (h) => pcm.get(h), audioName: () => "riff" });
  assert.equal(out.plugins, 3, "VST3, AU and CLAP; the test plug-in has no DAWproject form");
  assert.ok(out.report.some((l) => l.includes("Test Gain (Test)")), out.report.join("\n"));
  assert.ok(out.report.some((l) => l.includes("Lost on Gtr")), "audio still loading is reported");

  const { plan } = await readDawproject(out.blob);
  assert.equal(plan.app, "Togeda 1.0");
  assert.equal(plan.bpm, 100);
  assert.deepEqual(plan.sig, [3, 4]);
  assert.deepEqual(plan.markers, [{ sec: 1.8, name: "Verse" }]);
  near(plan.master.volumeDb, -3, 1e-9, "master volume");
  assert.equal(plan.master.auto[0].points.length, 9, "master ramp with fader-law points");
  near(plan.master.auto[0].points.at(-1).value, -9, 1e-9, "ramp ends at -9 dB");
  const [g, r] = plan.tracks;
  assert.deepEqual([g.name, g.kind, r.name, r.kind], ["Gtr", "audio", "Verb", "return"]);
  near(g.volumeDb, -6, 1e-9, "volume"); near(g.pan, -0.5, 1e-9, "pan"); assert.equal(g.mute, true);
  assert.deepEqual(g.sends.map((s) => [s.to, +s.db.toFixed(6), s.pre]), [[r.key, -12, true]]);
  assert.deepEqual([g.out, r.out], [r.key, undefined], "Audio To is the channel destination; the return plays to the master");
  assert.equal(g.clips.length, 1);
  const c = g.clips[0];
  near(c.start, 2 * 0.6, 1e-9, "clip at beat 3"); near(c.offset, 0.25, 1e-9, "offset"); near(c.length, 0.5, 1e-9, "length");
  near(c.fadeIn, 0.01, 1e-9, "fade in"); near(c.fadeOut, 0.02, 1e-9, "fade out"); assert.equal(c.warp, null);
  assert.deepEqual(g.fx.map((f) => [f.plugin, f.format, f.name, f.bypass]), [
    ["VST3:ABCDEF0123456789ABCDEF0123456789", "VST3", "Delay", true],
    ["AU:aufx:dely:appl", "AU", "AUDelay", false],
    ["CLAP:com.dawbridge.test-delay", "CLAP", "Test CLAP Delay", false],
  ]);
  assert.equal(g.fx[0].state, b64(dbv3), "VST3 settings survive .vstpreset and back");
  assert.equal(g.fx[1].state, fx[1].state, "AU preset as is");
  assert.equal(g.fx[2].state, fx[2].state, "CLAP state as is");
  assert.ok(!plan.report.changed.some((l) => l.includes("CLAP")), "CLAP isn't flagged as inactive any more");
  const pan = g.auto.find((a) => a.target === "pan");
  assert.deepEqual(pan.points.map((p) => [+p.sec.toFixed(6), +p.value.toFixed(6)]), [[0, -1], [2.4, 1]]);
  const knob = g.auto.find((a) => a.target.startsWith("fx:"));
  assert.equal(knob.target, `fx:${g.fx[2].key}:1`, "plug-in lane follows its slot");
  assert.deepEqual(knob.points.map((p) => +p.value.toFixed(6)), [0.2, 0.8]);
  assert.equal(vstPresetFile("ABCDEF0123456789ABCDEF0123456789", new Uint8Array(4)), null, "a broken blob gives no preset");
  assert.deepEqual([...fromBase64("AQID")], [1, 2, 3]);
});

test("Session View, Main plug-ins, warp modes and typed parameters: export, read back and import into a project", async () => {
  const { Model } = await vite.ssrLoadModule("/src/arrange/model.ts");
  const { Session } = await vite.ssrLoadModule("/src/arrange/session.ts");
  const { writeDawproject } = await vite.ssrLoadModule("/src/arrange/dawproject/write.ts");
  const { importDawproject } = await vite.ssrLoadModule("/src/arrange/dawproject/apply.ts");
  const { Zip } = await vite.ssrLoadModule("/src/arrange/dawproject/zip.ts");
  const { LoroDoc } = loro;
  const project = (user) => {
    const m = new Model(new LoroDoc(), user);
    const main = m.tree.createNode();
    main.data.set("kind", "master");
    m.meta.set("masterId", main.id);
    return m;
  };
  const m = project("anna");
  const rate = m.rate();
  const pcm = new Map([["h1", { channels: [new Float32Array(rate).fill(0.25), new Float32Array(rate).fill(-0.25)], frames: rate }]]);
  const dbv3 = new Uint8Array([0x44, 0x42, 0x56, 0x33, 3, 0, 0, 0, 1, 2, 3, 0, 0, 0, 0]);
  const lim = { key: "lim", plugin: "VST3:00112233445566778899AABBCCDDEEFF", name: "Limiter", vendor: "Test", format: "VST3", bypass: false,
    state: Buffer.from(dbv3).toString("base64"), by: "anna" };
  const [loopT, padT] = m.importProject({
    bpm: 120, sig: [4, 4], clearEmpty: false, markers: [],
    master: { volumeDb: 0, fx: [lim], auto: [{ target: "fx:lim:5", meta: { steps: 2 }, points: [[0, 0, 0], [960, 1, 0]] }] },
    tracks: [
      { kind: "audio", name: "Loop", color: 1, volumeDb: 0, pan: 0, mute: false, fx: [], sends: [], out: null, auto: [],
        // One second of audio over 4 beats at 120 BPM: warped to half speed, Re-Pitch.
        clips: [{ tick: 0, blob: "h1", frames: rate, offset: 0, name: "Slow", fades: null, warp: { wb: 120, wm: [{ f: 0, b: 0 }, { f: rate, b: 4 }], mode: "repitch" } }] },
      { kind: "audio", name: "Pad", color: 2, volumeDb: 0, pan: 0, mute: false, fx: [], sends: [], out: null, auto: [], clips: [] },
    ],
  });
  const mainId = m.masterId();
  m.setFxState(mainId, "lim", lim.plugin, lim.state, [{ id: "5", name: "Soft Clip", unit: "", text: "On", v: 1, steps: 2 }, { id: "6", name: "Mode", unit: "", text: "B", v: 0.5, steps: 3 }]);
  m.setFxParam(mainId, "lim", "5", 1, true);
  m.setFxParam(mainId, "lim", "6", 0.5, true);
  const s = new Session(m, "anna");
  const intro = s.addScene("Intro"), drop = s.addScene("Drop");
  s.addClip({ track: loopT, scene: intro, blob: "h1", frames: rate, name: "Loop A", len: 960 * 4, loop: true });
  s.addClip({ track: padT, scene: drop, blob: "h1", frames: rate / 2, offset: rate / 4, name: "Hit", len: 960 * 4, loop: false });

  const out = writeDawproject(m, { title: "Song", format: "int24", audio: (h) => pcm.get(h), audioName: () => "loop" });
  const zipped = await Zip.open(out.blob);
  const xml = await zipped.text(zipped.find("project.xml"));
  assert.ok(xml.includes('<Application name="Togeda"'), "named Togeda");
  assert.ok(/<Track [^>]*name="Main"/.test(xml), "the main track is Main");
  assert.ok(/<BoolParameter parameterID="5" name="Soft Clip" value="true"/.test(xml), "an on/off parameter is a BoolParameter");
  assert.ok(/<IntegerParameter parameterID="6" name="Mode" min="0" max="2" value="1"/.test(xml), "a stepped parameter is an IntegerParameter");
  assert.ok(xml.includes('<BoolPoint time="0" value="false"/><BoolPoint time="1" value="true"/>'), "its automation steps as BoolPoints");
  assert.ok(xml.includes('algorithm="repitch"'), "the warp mode is the audio's algorithm");

  const { plan } = await readDawproject(out.blob);
  assert.deepEqual(plan.master.fx.map((f) => [f.plugin, f.name, f.state]), [[lim.plugin, "Limiter", lim.state]], "Main's plug-in with its settings");
  const mainLane = plan.master.auto.find((a) => a.target.startsWith("fx:"));
  assert.deepEqual(mainLane.points.map((p) => p.value), [0, 1], "Main plug-in automation back as 0 and 1");
  assert.equal(plan.tracks[0].clips[0].mode, "repitch");
  assert.deepEqual(plan.scenes, ["Intro", "Drop"]);
  const [lp, pd] = plan.tracks;
  assert.deepEqual(lp.slots.map((x) => [x.scene, x.loop, +x.len.toFixed(6), x.clip.name]), [[0, true, 2, "Loop A"]], "4 beats at 120 BPM");
  assert.deepEqual(pd.slots.map((x) => [x.scene, x.loop, +x.len.toFixed(6), +x.clip.offset.toFixed(6), +x.clip.length.toFixed(6)]), [[1, false, 0.5, 0.25, 0.5]],
    "played once: as long as its audio");
  assert.ok(!plan.report.skipped.some((l) => /clip slot|Clip launcher|Main:/.test(l)), plan.report.skipped.join("\n"));

  // Into a new project, with media that only counts frames.
  const m2 = project("ben");
  const media = { importFile: async (f) => ({ hash: `h:${f.name}`, name: f.name, rate, channels: 2, frames: Math.floor((f.size - 44) / 6) }) };
  const report = await importDawproject(new File([out.blob], "song.dawproject"), { model: m2, media, user: "ben", group: (w) => w(), progress: () => {} });
  assert.equal(m2.masterTrack().fx.map((f) => f.name).join(), "Limiter", "Main gets the plug-in");
  assert.equal(m2.clips()[0].warp.mode, "repitch", "the arrangement clip keeps Re-Pitch");
  const s2 = new Session(m2, "ben");
  assert.deepEqual(s2.scenes().map((x) => x.name), ["Intro", "Drop"]);
  const byTrack = new Map(m2.tracks().map((t) => [t.id, t.name]));
  assert.deepEqual(s2.clips().map((c) => [byTrack.get(c.track), s2.scenes().find((x) => x.id === c.scene).name, c.loop, c.len, c.o, c.n]),
    [["Loop", "Intro", true, 960 * 4, 0, rate], ["Pad", "Drop", false, 960, rate / 4, rate / 2]], "slots in their scenes, from where they start in the file");
  assert.ok(report.imported[0].includes("2 scenes with 2 Session View clips"), report.imported.join("\n"));
});

test("Session View slots, warp mode names from other DAWs and stepped parameters on import", async () => {
  const { warpMode } = await vite.ssrLoadModule("/src/arrange/dawproject/read.ts");
  assert.deepEqual(["Complex Pro", "elastique Pro", "Repitch", "Varispeed", "Beats", "Slicing", "Stretch", undefined].map(warpMode),
    ["complex", "complex", "repitch", "repitch", "beats", "beats", "complex", "complex"]);
  const plan = await read(audioProject({ unit: "beats", clip: "" })
    .replace(`<Volume unit="linear" value="1.0" id="id7"/>`, `<Devices>
      <ClapPlugin deviceID="com.test.gate" deviceName="Gate" deviceRole="audioFX" id="d1">
        <Parameters><BoolParameter parameterID="1" name="On" value="true" id="b1"/><EnumParameter parameterID="2" name="Mode" count="5" value="2" id="e1"/></Parameters></ClapPlugin>
    </Devices><Volume unit="linear" value="1.0" id="id7"/>`)
    .replace("</Lanes></Arrangement>", `<Points track="id5"><Target parameter="b1"/><BoolPoint time="0" value="false"/><BoolPoint time="4" value="true"/></Points>
      <Points track="id5"><Target parameter="e1"/><EnumPoint time="0" value="4"/></Points></Lanes></Arrangement>`)
    .replace("<Scenes/>", `<Scenes>
      <Scene id="sc1" name="A"><Lanes timeUnit="beats"><ClipSlot track="id5" hasStop="true" id="cs1">
        <Clip time="0" duration="8" contentTimeUnit="seconds" playStart="0.5" loopStart="0.5" loopEnd="1.5"><Audio channels="2" duration="3.097" sampleRate="44100" algorithm="Slicing" id="a1"><File path="white-glasses.wav"/></Audio></Clip></ClipSlot></Lanes></Scene>
      <Scene id="sc2" name="B"><Lanes timeUnit="beats"/></Scene>
    </Scenes>`));
  assert.deepEqual(plan.scenes, ["A", "B"]);
  const slot = plan.tracks[0].slots[0];
  assert.deepEqual([slot.scene, slot.loop, slot.len, slot.clip.offset, slot.clip.length, slot.clip.mode], [0, true, 1, 0.5, 1, "beats"], "one loop from the loop start");
  const [on, mode] = plan.tracks[0].auto;
  assert.deepEqual(on.points.map((p) => p.value), [0, 1], "BoolPoints as 0 and 1");
  assert.deepEqual(mode.points.map((p) => p.value), [1], "enum index 4 of 5 is the top");
});

test("plug-in settings stored by hash: the project keeps only the hash, export and import still carry them", async () => {
  const { Model } = await vite.ssrLoadModule("/src/arrange/model.ts");
  const { writeDawproject } = await vite.ssrLoadModule("/src/arrange/dawproject/write.ts");
  const { importDawproject } = await vite.ssrLoadModule("/src/arrange/dawproject/apply.ts");
  const { LoroDoc } = loro;
  const project = (user) => {
    const m = new Model(new LoroDoc(), user);
    const main = m.tree.createNode();
    main.data.set("kind", "master");
    m.meta.set("masterId", main.id);
    return m;
  };
  const dbv3 = new Uint8Array([0x44, 0x42, 0x56, 0x33, 3, 0, 0, 0, 1, 2, 3, 0, 0, 0, 0]);
  const b64 = Buffer.from(dbv3).toString("base64");
  const hash = "ab".repeat(32);
  const lim = { key: "lim", plugin: "VST3:00112233445566778899AABBCCDDEEFF", name: "Limiter", vendor: "Test", format: "VST3", bypass: false, state: b64, by: "anna" };
  const m = project("anna");
  m.importProject({ bpm: 120, sig: [4, 4], clearEmpty: false, markers: [], master: { volumeDb: 0, fx: [lim], auto: [] }, tracks: [] });
  const main = m.masterId();
  assert.equal(m.masterTrack().fx[0].state, b64, "an import without the bucket keeps the blob inline");
  m.setFxStateHash(main, "lim", lim.plugin, hash, []);
  assert.deepEqual([m.masterTrack().fx[0].state, m.masterTrack().fx[0].stateHash], [null, hash], "saving by hash drops the inline blob");
  const before = m.doc.export({ mode: "update" }).length;
  m.setFxStateHash(main, "lim", lim.plugin, hash, []);
  assert.equal(m.doc.export({ mode: "update" }).length, before, "saving the same settings again writes nothing");

  const out = writeDawproject(m, { title: "Song", format: "int24", audio: () => undefined, fxState: (h) => (h === hash ? b64 : undefined) });
  const { plan } = await readDawproject(out.blob);
  assert.equal(plan.master.fx[0].state, b64, "export fetches the settings by hash");

  const m2 = project("ben");
  const bucket = new Map();
  await importDawproject(new File([out.blob], "song.dawproject"), { model: m2, media: { importFile: async () => null }, user: "ben",
    storeState: async (s) => { bucket.set(hash, s); return hash; }, group: (w) => w(), progress: () => {} });
  const slot = m2.masterTrack().fx[0];
  assert.deepEqual([slot.state, slot.stateHash, bucket.get(hash)], [null, hash, b64], "import stores the settings and keeps the hash");
});

test("groups: a submix on its own stays a track others play into; groups export nested and come back as groups", async () => {
  const flat = await read(`<Project version="1.0"><Transport><Tempo unit="bpm" value="120"/></Transport>
    <Structure>
      <Track id="b" name="Sub" contentType="audio"><Channel id="bc" role="submix" destination="mc"/></Track>
      <Track id="t" name="Tom" contentType="audio"><Channel id="tc" destination="bc"/></Track>
      <Track id="m" name="Master"><Channel id="mc" role="master"/></Track>
    </Structure><Arrangement><Lanes timeUnit="beats"/></Arrangement></Project>`, {});
  const fb = Object.fromEntries(flat.tracks.map((t) => [t.name, t]));
  assert.deepEqual([fb.Sub.group, fb.Tom.parent, fb.Tom.out], [undefined, undefined, fb.Sub.key], "a flat submix keeps Audio To");
  assert.ok(flat.report.changed.some((x) => x.startsWith("Group “Sub” comes in as a track that its 1 track play")), flat.report.changed.join("\n"));

  const { Model } = await vite.ssrLoadModule("/src/arrange/model.ts");
  const { writeDawproject } = await vite.ssrLoadModule("/src/arrange/dawproject/write.ts");
  const { importDawproject } = await vite.ssrLoadModule("/src/arrange/dawproject/apply.ts");
  const { Zip } = await vite.ssrLoadModule("/src/arrange/dawproject/zip.ts");
  const project = (user) => {
    const m = new Model(new loro.LoroDoc(), user);
    const main = m.tree.createNode();
    main.data.set("kind", "master");
    m.meta.set("masterId", main.id);
    return m;
  };
  const m = project("anna");
  const rate = m.rate();
  const t = (name) => ({ kind: "audio", name, color: 0, volumeDb: 0, pan: 0, mute: false, fx: [], sends: [], out: null, auto: [],
    clips: [{ tick: 0, blob: "h1", frames: rate, offset: 0, name, fades: null }] });
  const [kick, snare, hat, keys] = m.importProject({ bpm: 120, sig: [4, 4], clearEmpty: false, markers: [], master: null,
    tracks: [t("Kick"), t("Snare"), t("Hat"), t("Keys")] });
  const drums = m.groupTracks([kick, snare], "Drums");
  const top = m.groupTracks([drums, hat], "All Drums");
  assert.deepEqual(m.tracks().map((x) => [x.name, x.depth ?? 0, x.parent ? m.track(x.parent).name : null]),
    [["All Drums", 0, null], ["Drums", 1, "All Drums"], ["Kick", 2, "Drums"], ["Snare", 2, "Drums"], ["Hat", 1, "All Drums"], ["Keys", 0, null]], "nested in order");
  assert.equal(m.routes().get(kick)?.to, drums, "Kick plays into its group");
  assert.equal(m.routes().get(drums)?.to, top, "the group into its group");

  const pcm = new Map([["h1", { channels: [new Float32Array(rate), new Float32Array(rate)], frames: rate }]]);
  const out = writeDawproject(m, { title: "Song", format: "int24", audio: (h) => pcm.get(h), audioName: () => "a" });
  const zipped = await Zip.open(out.blob);
  const xml = await zipped.text(zipped.find("project.xml"));
  assert.ok(/<Track [^>]*name="All Drums"[^>]*><Channel [^>]*role="submix"[^>]*>.*?<\/Channel><Track [^>]*name="Drums"/s.test(xml), "the group nests its tracks");

  const m2 = project("ben");
  const media = { importFile: async (f) => ({ hash: `h:${f.name}`, name: f.name, rate, channels: 2, frames: Math.floor((f.size - 44) / 6) }) };
  const report = await importDawproject(new File([out.blob], "song.dawproject"), { model: m2, media, user: "ben", group: (w) => w(), progress: () => {} });
  assert.deepEqual(m2.tracks().map((x) => [x.name, !!x.group, x.parent ? m2.track(x.parent).name : null]),
    [["All Drums", true, null], ["Drums", true, "All Drums"], ["Kick", false, "Drums"], ["Snare", false, "Drums"], ["Hat", false, "All Drums"], ["Keys", false, null]], "groups come back");
  assert.ok(m2.tracks().every((x) => x.out === null || x.out === undefined), "with no Audio To");
  assert.ok(report.imported[0].startsWith("4 audio tracks, 2 groups"), report.imported.join("\n"));
});

test("not a DAWproject file", async () => {
  await assert.rejects(readDawproject(new Blob(["hello"])), /not a ZIP/);
  await assert.rejects(readDawproject(zip({ "a.txt": "x" })), /no project.xml/);
});

let failed = 0;
for (const [name, fn] of tests) {
  try {
    await fn();
    console.log(`ok   ${name}`);
  } catch (e) {
    failed++;
    console.log(`FAIL ${name}\n     ${e.message.split("\n").join("\n     ")}`);
  }
}
await vite.close();
console.log(failed ? `${failed} failed` : "dawproject tests passed");
process.exit(failed ? 1 : 0);
