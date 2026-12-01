const TRACK = [];
import { PPQ } from "./.wm-test-model.mjs";
const Session = null;
import { TempoMap, ticksPerBar } from "./.wm-test-tempomap.mjs";
import { MAX_MARKERS, WarpMap } from "./.wm-test-warpmap.mjs";
const readDawproject = null;
import { plural } from "../values";
function nearestTrackColor(hex, fallback) {
  const rgb = (h) => {
    const m = /^#?([0-9a-f]{6})$/i.exec(h.trim());
    if (!m) return null;
    const n = parseInt(m[1], 16);
    return [n >> 16 & 255, n >> 8 & 255, n & 255];
  };
  const want = hex ? rgb(hex) : null;
  if (!want) return fallback;
  let best = fallback, bestD = Infinity;
  TRACK.forEach((c, i) => {
    const have = rgb(c);
    if (!have) return;
    const d = have.reduce((s, v, k) => s + (v - want[k]) ** 2, 0);
    if (d < bestD) {
      bestD = d;
      best = i;
    }
  });
  return best;
}
async function importDawproject(file, h) {
  const { model, media } = h;
  h.progress(`Reading ${file.name}\u2026`);
  const { plan, zip } = await readDawproject(file);
  const report = { file: file.name, app: plan.app, imported: [], changed: [...plan.report.changed], skipped: [...plan.report.skipped] };
  const empty = model.clips().length === 0 && new Session(model, h.user).clips().length === 0;
  const bpm = empty ? plan.bpm : model.bpm();
  const rate = model.rate();
  const tempo = empty ? planMap(plan, rate) : null;
  const map = tempo?.map ?? model.tempoMap();
  if (!empty && Math.abs(plan.bpm - bpm) > 1e-6) {
    report.changed.push(`The project keeps its tempo of ${+bpm.toFixed(2)} BPM (the file is at ${+plan.bpm.toFixed(2)}); the audio still plays at the times it was heard.`);
  }
  if (!empty && plan.tempo.length) report.changed.push(`The file's tempo changes were left out (the project keeps its own tempo); clips stay where they were heard.`);
  if (!empty && plan.sigs.length > 1) report.changed.push("Time signature changes were left out; the project keeps its own.");
  const ticks = (sec) => map.tickAt(sec * rate);
  const beatsIn = (start) => (t) => (ticks(start + t) - ticks(start)) / PPQ;
  const clips = plan.tracks.flatMap((t) => [...t.clips, ...t.slots.map((x) => x.clip)]);
  const live = /* @__PURE__ */ new Map();
  for (const c of clips) if (c.warp) {
    const w = liveWarp(c.warp, beatsIn(c.start), rate);
    if (w) live.set(c, w);
  }
  const files = [...new Set(clips.filter((c) => !c.warp || live.has(c)).map((c) => c.file))];
  const warped = clips.filter((c) => c.warp && !live.has(c));
  const total = files.length + warped.length;
  let done = 0;
  const imported = /* @__PURE__ */ new Map();
  const failed = /* @__PURE__ */ new Map();
  const blobOf = async (path) => {
    const e = zip.find(path);
    if (!e) throw new Error("not in the file");
    return zip.read(e);
  };
  for (const path of files) {
    h.progress(`Importing audio ${++done} of ${total}: ${path.split("/").pop()}`);
    try {
      imported.set(path, await media.importFile(new File([await blobOf(path)], path.split("/").pop() ?? "audio.wav")));
    } catch (e) {
      failed.set(path, e instanceof Error ? e.message : String(e));
    }
  }
  const rendered = /* @__PURE__ */ new Map();
  for (const c of warped) {
    report.changed.push(`${c.name}: its warping goes past what Warp can play (8 times faster or slower), so it was rendered once and doesn't re-stretch when the tempo changes.`);
    const label = `Stretching audio ${++done} of ${total}: ${c.name}`;
    h.progress(label);
    try {
      const map2 = c.warp.flatMap(([o, s]) => [o * rate, s * rate]);
      rendered.set(c, await media.importWarped(await blobOf(c.file), map2, `${c.name} (stretched).flac`));
    } catch (e) {
      failed.set(c.file, e instanceof Error ? e.message : String(e));
    }
  }
  for (const [path, why] of failed) report.skipped.push(`Audio ${path.split("/").pop()}: ${why}`);
  const lane = (a, meta = {}) => {
    const pts = [];
    a.points.forEach((p, i) => {
      const t = Math.max(0, Math.round(ticks(p.sec)));
      pts.push([t, p.value, 0]);
      const next = a.points[i + 1];
      if (p.hold && next && next.value !== p.value) {
        const nt = Math.max(0, Math.round(ticks(next.sec)));
        if (nt > t) pts.push([nt, p.value, 0]);
      }
    });
    for (let i = 1; i < pts.length; i++) if (pts[i][0] === pts[i - 1][0]) pts[i][2] = Math.min(3, pts[i - 1][2] + 1);
    return { target: a.target, meta, points: pts };
  };
  const modelClip = (c) => {
    const w = live.get(c);
    const info = c.warp && !w ? rendered.get(c) : imported.get(c.file);
    if (!info) return null;
    if (w) {
      const wmap = new WarpMap(w.wm, w.wb, rate);
      const beats = beatsIn(c.start);
      const srcOf = (sec) => Math.round(wmap.frame(wmap.beat(w.o) + beats(sec)) - w.o);
      const cut = c.start < 0 ? srcOf(-c.start) : 0, o = w.o + cut;
      const n = Math.min(w.n - cut, info.frames - o);
      if (n <= 0) return null;
      const fi2 = cut ? 0 : srcOf(c.fadeIn), fo2 = w.n - srcOf(c.length - c.fadeOut);
      const fades2 = fi2 > 0 || fo2 > 0 ? [Math.max(0, Math.min(fi2, n)), Math.max(0, Math.min(fo2, n)), "lin", "lin"] : null;
      return { tick: ticks(Math.max(0, c.start)), blob: info.hash, frames: n, offset: o, name: c.name, fades: fades2, warp: { wb: w.wb, wm: w.wm, mode: c.mode } };
    }
    let start = c.start, offset = c.warp ? 0 : c.offset, length = c.length;
    if (start < 0) {
      offset -= start;
      length += start;
      start = 0;
    }
    if (offset < 0) {
      start -= offset;
      length += offset;
      offset = 0;
    }
    const off = Math.round(offset * rate);
    const frames = Math.min(Math.round(length * rate), info.frames - off);
    if (frames <= 0) return null;
    const fi = Math.round(c.fadeIn * rate), fo = Math.round(c.fadeOut * rate);
    const fades = fi || fo ? [Math.min(fi, frames), Math.min(fo, frames), "lin", "lin"] : null;
    return { tick: ticks(start), blob: info.hash, frames, offset: off, name: c.name, fades };
  };
  const hashes = /* @__PURE__ */ new Map();
  if (h.storeState) {
    const states = new Set([plan.master, ...plan.tracks].flatMap((t) => t.fx.map((f) => f.state)).filter((s) => !!s));
    await Promise.all([...states].map((b64) => h.storeState(b64).then((hash) => {
      hashes.set(b64, hash);
    }, () => {
    })));
  }
  const modelFx = (list) => list.map((f) => {
    const stateHash = f.state ? hashes.get(f.state) ?? null : null;
    return {
      key: f.key,
      plugin: f.plugin,
      name: f.name,
      vendor: f.vendor,
      format: f.format,
      bypass: f.bypass,
      state: stateHash ? null : f.state,
      stateHash,
      by: h.user,
      params: f.params
    };
  });
  let clipCount = 0, fxCount = 0, laneCount = 0;
  const index = new Map(plan.tracks.map((t, i) => [t.key, i]));
  const tracks = plan.tracks.map((t, i) => {
    const fx = modelFx(t.fx);
    fxCount += fx.length;
    const out = [];
    for (const c of t.clips) {
      const m = modelClip(c);
      if (m) {
        out.push(m);
        clipCount++;
      }
    }
    const auto = t.auto.map((a) => {
      if (!a.target.startsWith("fx:")) return lane(a);
      const slot = t.fx.find((f) => a.target.startsWith(`fx:${f.key}:`));
      return lane(a, { name: a.name, plugin: slot?.plugin ?? "", unit: "", steps: 0, lo: 0, hi: 1, base: a.points[0]?.value ?? 0 });
    });
    laneCount += auto.length;
    return {
      kind: t.kind,
      name: t.name,
      color: nearestTrackColor(t.color, i % 12),
      volumeDb: t.volumeDb,
      pan: t.pan,
      mute: t.mute,
      fx,
      auto,
      clips: out,
      sends: t.sends.flatMap((s) => index.has(s.to) ? [{ to: index.get(s.to), db: s.db, pre: s.pre }] : []),
      out: t.out !== void 0 && index.has(t.out) ? index.get(t.out) : null,
      group: t.group,
      parent: t.parent !== void 0 && index.has(t.parent) ? index.get(t.parent) : null
    };
  });
  const mainFx = modelFx(plan.master.fx);
  fxCount += mainFx.length;
  const mainLane = (a) => {
    if (!a.target.startsWith("fx:")) return lane(a);
    const slot = plan.master.fx.find((f) => a.target.startsWith(`fx:${f.key}:`));
    return lane(a, { name: a.name, plugin: slot?.plugin ?? "", unit: "", steps: 0, lo: 0, hi: 1, base: a.points[0]?.value ?? 0 });
  };
  const master = plan.master.auto.length || plan.master.volumeDb || mainFx.length ? { volumeDb: plan.master.volumeDb, auto: plan.master.auto.map(mainLane), fx: mainFx } : null;
  laneCount += master?.auto.length ?? 0;
  const spec = {
    bpm: empty ? tempo.map.bpm0 : null,
    sig: empty ? tempo.map.sig0 : null,
    clearEmpty: empty,
    tracks,
    master,
    tempo: tempo?.map.points.map(({ tick, bpm: bpm2, ramp }) => ({ tick, bpm: bpm2, ramp })),
    sigs: tempo?.map.sigs.map(({ bar, n, d }) => ({ bar, n, d })),
    markers: plan.markers.map((m) => ({ tick: ticks(m.sec), name: m.name }))
  };
  let slotCount = 0;
  const slots = plan.tracks.map((t) => t.slots.flatMap((x) => {
    const m = modelClip(x.clip);
    return m ? [{ scene: x.scene, loop: x.loop, len: Math.max(1, Math.round(x.len * (map.bpm0 / 60) * PPQ)), clip: m }] : [];
  }));
  const usedScenes = new Set(slots.flat().map((x) => x.scene));
  h.progress(`Adding ${plural(tracks.length, "track")}\u2026`);
  h.group(() => {
    const ids = model.importProject(spec);
    if (!usedScenes.size) return;
    const session = new Session(model, h.user);
    const sceneIds = plan.scenes.map((name, i) => usedScenes.has(i) ? session.addScene(name, void 0, false) : null);
    slots.forEach((list, i) => {
      for (const x of list) {
        const sc = sceneIds[x.scene];
        if (!sc) continue;
        const c = x.clip;
        session.addClip({
          track: ids[i],
          scene: sc,
          blob: c.blob,
          frames: c.frames,
          offset: c.offset,
          name: c.name,
          len: x.len,
          loop: x.loop,
          ...c.warp ? { warp: { on: true, mode: c.warp.mode, transpose: 0, formants: false }, wb: c.warp.wb, wm: c.warp.wm } : {}
        }, false);
        slotCount++;
      }
    });
    model.doc.commit();
  });
  const groups = tracks.filter((t) => t.group).length;
  const audio = tracks.filter((t) => t.kind === "audio").length - groups, returns = tracks.length - audio - groups;
  report.imported.push(
    [
      plural(audio, "audio track"),
      groups ? plural(groups, "group") : "",
      returns ? plural(returns, "return track") : "",
      plural(clipCount, "clip"),
      fxCount ? plural(fxCount, "plug-in") : "",
      laneCount ? plural(laneCount, "automation lane") : "",
      spec.markers.length ? plural(spec.markers.length, "marker") : "",
      usedScenes.size ? `${plural(usedScenes.size, "scene")} with ${plural(slotCount, "Session View clip")}` : ""
    ].filter(Boolean).join(", ")
  );
  if (empty) {
    const m = tempo.map, more = [m.points.length ? plural(m.points.length, "tempo change") : "", m.sigs.length ? plural(m.sigs.length, "time signature change") : ""].filter(Boolean);
    report.imported.push(`Tempo ${+m.bpm0.toFixed(2)} BPM, ${m.sig0[0]}/${m.sig0[1]}${more.length ? `, with ${more.join(" and ")}` : ""}`);
  }
  return report;
}
function planMap(plan, rate) {
  const src = plan.tempo, at0 = src.filter((p) => p.beat <= 0).at(-1);
  const bpm0 = Math.min(999, Math.max(20, at0?.bpm ?? src[0]?.bpm ?? plan.bpm));
  const pts = src.flatMap((p, i) => p.beat > 0 && (p.bpm !== src[i - 1]?.bpm || p.linear) ? [{ id: `t${i}`, tick: Math.round(p.beat * PPQ), bpm: Math.min(999, Math.max(20, p.bpm)), ramp: !!src[i - 1]?.linear }] : []);
  let sig0 = plan.sig, bar = 0, beat = 0, [n, d] = plan.sig;
  const sigs = [];
  for (const [i, s] of plan.sigs.entries()) {
    if (s.beat <= 1e-6) {
      sig0 = [s.n, s.d];
      [n, d] = sig0;
      continue;
    }
    const at = bar + Math.max(1, Math.round((s.beat - beat) / (ticksPerBar(n, d) / PPQ)));
    if (s.n === n && s.d === d) continue;
    beat += (at - bar) * ticksPerBar(n, d) / PPQ;
    bar = at;
    n = s.n;
    d = s.d;
    sigs.push({ id: `s${i}`, bar, n, d });
  }
  return { map: new TempoMap(bpm0, pts, rate, sig0, sigs) };
}
function liveWarp(warp, bpm, rate) {
  const beatsOf = typeof bpm === "number" ? (t) => t * bpm / 60 : bpm;
  const wm = [], at = [];
  for (const [t, src] of warp) {
    const m = { f: Math.round(src * rate), b: beatsOf(t) }, last2 = wm[wm.length - 1];
    if (last2 && m.f < last2.f) return null;
    if (last2 && (m.f === last2.f || m.b <= last2.b)) continue;
    const speed = last2 ? (m.f - last2.f) / rate / (t - at[at.length - 1]) : 1;
    if (!(speed >= 1 / 8 && speed <= 8)) return null;
    wm.push(m);
    at.push(t);
  }
  if (wm.length < 2 || wm.length > MAX_MARKERS) return null;
  const first = wm[0], last = wm[wm.length - 1];
  return { wb: Math.min(999, Math.max(20, 60 * (last.b - first.b) / ((last.f - first.f) / rate))), wm, o: first.f, n: last.f - first.f };
}
export {
  importDawproject,
  liveWarp,
  nearestTrackColor,
  planMap
};
