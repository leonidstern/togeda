// The canonical JSON of a .togeda as the TypeScript model reads it (web/src/arrange/model.ts, session.ts,
// collab.ts readThreads): the same shape the Rust reader's `dump` prints (src/types.rs `Song`, camelCase).
// Usage: node dump-ts.mjs file.togeda [out.json]
import { readFileSync, writeFileSync } from "node:fs";
import { load } from "./lib.mjs";

// Keys of each kind of map the reader models; the rest is `extra` (the same lists as src/read.rs).
export const KEYS = {
  track: [["kind", "name", "color", "volumeDb", "pan", "mute", "id", "tb", "out", "in", "group", "closed", "vca", "vcaOf", "mix", "safe", "off", "midi", "role", "protect", "deleted", "fx", "kitFrom"], ["lane:", "comp:", "cmp:", "send:", "fx:", "rack:", "auto:"]],
  fx: [["plugin", "name", "vendor", "format", "bypass", "state", "sh", "by", "pos", "rack", "kind", "knobs", "preset", "folded", "inst", "kit", "padMute", "padSolo", "was", "offers", "padOn", "deleted"], ["p:"]],
  rack: [["name", "bypass", "folded", "macros", "devices", "mc", "preset", "deleted"], ["mv:", "mn:", "map:"]],
  clip: [["kind", "span", "name", "blob", "ch", "gainDb", "fades", "ct", "lane", "warp", "wb", "gp", "xf", "pv", "spot", "tf", "mute", "lock", "color", "lg", "xs", "midi", "ml", "nl", "alias", "offers", "offerOn", "deleted"], ["wm:", "n:", "cc:"]],
  session: [["kind", "span", "name", "blob", "ch", "gainDb", "ct", "by", "loop", "lq", "warp", "wb", "len", "midi", "ml", "deleted"], ["wm:", "n:"]],
  marker: [["tick", "name", "lock", "color"], []],
  thread: [["author", "at", "body", "anchor", "mentions", "voice", "orig", "reactions", "resolved", "editedAt", "deleted", "replies", "progress", "suggest", "heard"], []],
  meta: [["bpm", "rate", "sig", "masterId", "grooves", "scale", "scorePlan", "launchQ", "startTc", "tempoProtect", "video", "videoAt", "videoCopy", "videoCuts", "videoGuide", "videoPops", "videoRate", "videoVersions", "videoLock", "name"], []],
};
const KNOWN_ROOTS = ["meta", "clips", "structure", "markers", "files", "folders", "tempo", "sigs", "autoPts", "autoWr", "mixGroups", "scenes", "sceneData", "notes", "pictureCode", "agentDecisions"];

export const extraOf = (raw, kind) => {
  const [keys, prefixes] = KEYS[kind], out = {};
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return out;
  for (const k of Object.keys(raw).sort()) if (!keys.includes(k) && !prefixes.some((p) => k.startsWith(p))) out[k] = raw[k];
  return out;
};
const n = (x) => (x === undefined ? null : x);

export async function dumpTs(path, lib) {
  const own = !lib;
  lib ??= await load();
  const { Model, Session, peer, songFile, loro } = lib;
  const parts = await songFile.readSongFile(new Uint8Array(readFileSync(path)));
  const doc = new loro.LoroDoc();
  doc.import(parts.song);
  const model = new Model(doc, "parity");
  const session = new Session(model, "parity");
  const raw = doc.toJSON();
  const rawNode = (id) => { const x = model.node(id); return x ? x.data.toJSON() : {}; };

  const fxC = (s, d) => ({
    key: s.key, plugin: s.plugin, name: s.name, vendor: s.vendor, format: s.format, bypass: s.bypass, state: s.state, stateHash: s.stateHash,
    by: s.by, pos: s.pos, params: s.params, info: n(s.info), rack: n(s.rack), look: { kind: s.look.kind, knobs: s.look.knobs },
    preset: n(s.preset), folded: s.folded, inst: !!s.inst, kit: !!s.kit, pads: n(s.pads), was: n(s.was), offers: n(s.offers), padOn: n(s.padOn),
    extra: d && d[`fx:${s.key}`] ? extraOf(d[`fx:${s.key}`], "fx") : {},
  });
  const rackC = (r, d) => ({
    id: r.id, name: r.name, bypass: r.bypass, folded: r.folded, showMacros: r.showMacros, showDevices: r.showDevices, macroCount: r.macroCount,
    macros: r.macros.map((m) => ({ v: m.v, name: m.name, maps: m.maps.map((x) => ({ slot: x.slot, param: x.param, min: x.min, max: x.max })).sort((a, b) => (a.slot < b.slot ? -1 : a.slot > b.slot ? 1 : a.param < b.param ? -1 : a.param > b.param ? 1 : 0)) })),
    preset: n(r.preset), extra: extraOf(d?.[`rack:${r.id}`], "rack"),
  });
  const trackC = (t) => {
    const d = rawNode(t.id);
    return {
      id: t.id, kind: t.kind, name: t.name, color: t.color, volumeDb: t.volumeDb, pan: t.pan, mute: t.mute,
      lanes: t.lanes.map((l) => ({ id: l.id, name: l.name, by: l.by, src: l.src, n: l.n })), comp: t.comp,
      comps: t.comps.map((c) => ({ id: c.id, s: c.s, e: c.e, lane: c.lane, at: c.at })),
      fx: t.fx.map((s) => fxC(s, d)), racks: t.racks.map((r) => rackC(r, d)), sends: t.sends,
      out: n(t.out), input: n(t.input), timebase: t.timebase, group: !!t.group, closed: !!t.closed, parent: n(t.parent), depth: t.depth ?? 0,
      vca: !!t.vca, vcaOf: n(t.vcaOf), mix: n(t.mix), safe: !!t.safe, off: !!t.off, midi: !!t.midi, role: n(t.role), protect: n(t.protect),
      kitFrom: model.kitSources(t.id).map((k) => ({ key: k.key, track: k.track, tick: k.tick, frames: k.frames, gainDb: k.gainDb, name: k.name, hash: k.hash })),
      extra: extraOf(d, "track"),
    };
  };
  const mainC = () => {
    const t = model.masterTrack();
    if (!t) return null;
    const d = rawNode(t.id);
    return {
      id: t.id, kind: "master", name: "Main", color: 0, volumeDb: t.volumeDb, pan: 0, mute: false, lanes: [], comp: {}, comps: [],
      fx: t.fx.map((s) => fxC(s, d)), racks: t.racks.map((r) => rackC(r, d)), sends: {}, out: null, input: null, timebase: "bars",
      group: false, closed: false, parent: null, depth: 0, vca: false, vcaOf: null, mix: null, safe: false, off: false, midi: false, role: null,
      protect: null, kitFrom: [], extra: extraOf(d, "track"),
    };
  };
  const noteC = (x) => ({ id: x.id, p: x.p, t: x.t, d: x.d, v: x.v, lk: !!x.lk, c: n(x.c), r: n(x.r), off: !!x.off, op: n(x.op) });
  const warpC = (w) => (w ? { on: w.on, mode: w.mode, transpose: w.transpose, formants: w.formants } : null);
  const clipC = (c) => ({
    id: c.id, span: { t: c.span.t, s: c.span.s, o: c.span.o, n: c.span.n }, name: c.name, blob: c.blob, ch: c.ch, gainDb: c.gainDb, fades: n(c.fades), ct: c.ct,
    lane: c.lane, warp: warpC(c.warp), wb: c.wb, wm: c.wm.map((m) => ({ f: m.f, b: m.b })), gp: c.gp, xf: c.xf, pv: n(c.pv), spot: !!c.spot, tf: n(c.tf),
    mute: !!c.mute, lock: !!c.lock, color: n(c.color), lg: n(c.lg), xs: n(c.xs), midi: c.notes !== undefined, notes: c.notes ? c.notes.map(noteC) : null,
    ml: n(c.ml), nl: !!c.nl, alias: n(c.alias), cc: n(c.cc), offers: n(c.offers), offerOn: n(c.offerOn), endTick: model.clipEnd(c),
    extra: extraOf(raw.clips?.[c.id], "clip"),
  });
  const rawMarker = (id) => { const v = model.markerMap.get(id); return v && typeof v.toJSON === "function" ? v.toJSON() : v; };

  const tm = model.tempoMap(), meta = raw.meta ?? {};
  const rawMeta = (k) => meta[k];
  const tracks = model.tracks(), returns = model.returns();
  const picture = {
    video: n(model.video()), rate: peer.or(peer.videoRate, rawMeta("videoRate"), null), at: model.videoAt(), cuts: model.videoCuts(),
    copy: n(model.videoCopy()), locked: model.videoLocked(), versions: model.videoVersions(), guide: n(model.videoGuide()), pops: n(model.videoPops()),
    startTc: peer.or(peer.startTc, rawMeta("startTc"), null),
    codeText: Object.fromEntries(Object.entries(raw.pictureCode ?? {}).filter(([, v]) => typeof v === "string")),
  };
  const sessionClips = session.clips().map((c) => ({
    id: c.id, track: c.track, scene: c.scene, o: c.o, n: c.n, name: c.name, blob: c.blob, ch: c.ch, gainDb: c.gainDb, ct: c.ct, by: c.by, len: c.len,
    loop: c.loop, lq: c.lq, warp: warpC(c.warp), wb: c.wb, wm: c.wm.map((m) => ({ f: m.f, b: m.b })), midi: c.notes !== undefined,
    notes: c.notes ? c.notes.map(noteC) : null, ml: n(c.ml), extra: extraOf(raw.clips?.[c.id], "session"),
  }));
  const shifts = {};
  for (const k of Object.keys(doc.getShallowValue())) if (k.startsWith("dt:")) shifts[k.slice(3)] = doc.getCounter(k).value;
  const lt = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

  // Comments: collab.ts readThreads without the page around it.
  const comments = [];
  if (parts.comments) {
    const cdoc = new loro.LoroDoc();
    cdoc.import(parts.comments);
    const cm = cdoc.getMap("comments");
    for (const id of cm.keys()) {
      const m = cm.get(id);
      if (!(m instanceof loro.LoroMap)) continue;
      const j = m.toJSON();
      const v = peer.valid(peer.thread, j, `comment ${id}`);
      if (!v || v.deleted) continue;
      const replies = Object.entries(v.replies ?? {}).flatMap(([rid, r0]) => {
        const r = peer.valid(peer.reply, r0, `reply ${rid}`);
        return r && !r.deleted ? [{ id: rid, author: r.author, at: r.at, body: r.body, mentions: r.mentions, voice: n(r.voice), orig: n(r.orig), choices: n(r.choices), recommend: n(r.recommend) }] : [];
      }).sort((a, b) => a.at - b.at || lt(a.id, b.id));
      comments.push({
        id, author: v.author, at: v.at, body: v.body, anchor: v.anchor, mentions: v.mentions, voice: n(v.voice), orig: n(v.orig), reactions: n(v.reactions),
        resolved: n(v.resolved), editedAt: n(v.editedAt), progress: n(v.progress), suggest: !!v.suggest, heard: n(v.heard), replies, extra: extraOf(j, "thread"),
      });
    }
    comments.sort((a, b) => a.at - b.at || lt(a.id, b.id));
  }
  const rootsExtra = {};
  for (const k of Object.keys(raw)) if (!KNOWN_ROOTS.includes(k) && !k.startsWith("dt:")) rootsExtra[k] = raw[k];

  const out = {
    projectId: n(parts.project), name: model.meta.get("name") || parts.name || path.replace(/^.*\//, "").replace(/\.togeda$/, ""),
    bpm: model.bpm(), rate: model.rate(), sig: model.sig(), masterId: model.masterId(),
    tempoPoints: tm.points.map((p) => ({ id: p.id, tick: p.tick, bpm: p.bpm, ramp: p.ramp })), sigChanges: tm.sigs.map((s) => ({ id: s.id, bar: s.bar, n: s.n, d: s.d })),
    tracks: tracks.map(trackC), returns: returns.map(trackC), main: mainC(),
    routes: [...model.routes()].map(([id, r]) => [id, { to: r.to, wanted: r.wanted, problem: r.problem }]),
    clips: model.clips().map(clipC),
    autoLanes: [...model.autoLanes()].sort((a, b) => lt(a[0], b[0])).map(([, l]) => ({ node: l.node, target: l.target, read: l.read, pts: l.pts.map((p) => ({ id: p.id, tick: p.tick, v: p.v, sub: p.sub })) })),
    markers: model.markers().map((m) => ({ id: m.id, tick: m.tick, name: m.name, time: m.time, color: n(m.color), extra: extraOf(rawMarker(m.id), "marker") })),
    sections: model.sections().map((s) => ({ key: s.key, start: s.start, end: Number.isFinite(s.end) ? s.end : null, name: s.name })),
    mixGroups: model.mixGroups().map((g) => ({ id: g.id, name: g.name, color: g.color, on: g.on })),
    files: model.files().map((f) => ({ hash: f.hash, name: f.name, frames: f.frames, folder: f.folder, by: f.by, at: f.at, deleted: f.deleted, stamp: n(f.stamp) })).sort((a, b) => lt(a.hash, b.hash)),
    folders: model.folders().map((f) => ({ id: f.id, name: f.name, pos: f.pos })),
    scale: n(model.scale()), grooves: model.grooves(), scorePlan: n(meta.scorePlan), tempoProtect: n(model.protectedBy("tempo")),
    picture,
    session: { scenes: session.scenes().map((s) => ({ id: s.id, name: s.name })), clips: sessionClips, launchQ: session.launchQ(), slots: Object.fromEntries([...session.slots()].map(([k, c]) => [k, c.id])) },
    notes: model.notes(), agentDecisions: doc.getList("agentDecisions").toJSON(), shifts, comments,
    versions: (parts.versions ?? []).map((v) => ({ id: v.id, kind: v.kind, name: v.name, at: v.at, by: v.by, vv: v.vv, deleted: !!v.deleted, ed: n(v.ed) })),
    plugins: Object.fromEntries([...parts.plugins].map(([h, b64]) => [h, Buffer.from(b64, "base64").length])),
    metaExtra: extraOf(meta, "meta"), rootsExtra,
  };
  if (own) await lib.close();
  return out;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const [path, out] = process.argv.slice(2);
  if (!path) { console.error("usage: node dump-ts.mjs file.togeda [out.json]"); process.exit(2); }
  const json = JSON.stringify(await dumpTs(path));
  if (out) writeFileSync(out, json); else console.log(json);
  process.exit(0);
}
