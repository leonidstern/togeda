// Runs the same JSON script of edits as the Rust `apply` bin (src/edit/script.rs), with the TypeScript model and Undo
// (web/src/arrange/model.ts, undo.ts, collab.ts), then writes a .togeda. Ids, clock and peer match the Rust side's `Env::fixed`.
// Usage: node apply-ts.mjs in.togeda script.json out.togeda [peer] [now]
import { readFileSync, writeFileSync } from "node:fs";
import { load } from "./lib.mjs";

/** Stubs Date.now and crypto.getRandomValues like Env::fixed: the clock stands still, ids count (12 bytes, big-endian counter at the end). */
export function fix(now, start = 0) {
  const realNow = Date.now, realCrypto = Object.getOwnPropertyDescriptor(globalThis, "crypto");
  let n = start;
  globalThis.__realCrypto = globalThis.crypto;
  Date.now = () => now;
  Object.defineProperty(globalThis, "crypto", { configurable: true, value: { ...realCrypto?.value, getRandomValues(a) { if (a.byteLength !== 12) return globalThis.__realCrypto.getRandomValues(a); n++; a.fill(0); new DataView(a.buffer, a.byteOffset, a.byteLength).setBigUint64(a.byteLength - 8, BigInt(n)); return a; } } });
  return () => { Date.now = realNow; if (realCrypto) Object.defineProperty(globalThis, "crypto", realCrypto); };
}

const sub = (v, vars) => {
  if (typeof v === "string" && v.startsWith("$")) {
    const [h, ...rest] = v.slice(1).split(".");
    let cur = vars[h] ?? null;
    for (const p of rest) cur = Array.isArray(cur) ? (cur[+p] ?? null) : cur?.[p] ?? null;
    return cur;
  }
  if (Array.isArray(v)) return v.map((x) => sub(x, vars));
  if (v && typeof v === "object") return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, sub(x, vars)]));
  return v;
};
const pick = (o, ks) => Object.fromEntries(ks.filter((k) => o[k] !== undefined).map((k) => [k, o[k]]));

export class Runner {
  constructor(lib, doc, user = "u1") {
    this.lib = lib; this.doc = doc; this.vars = {};
    this.model = new lib.Model(doc, user);
    this.um = new lib.loro.UndoManager(doc, { maxUndoSteps: 200, mergeInterval: 0, excludeOriginPrefixes: ["sys:"] });
    this.undo = new lib.Undo(doc, this.um);
    this.user = user; this.comments = null;
  }
  session() { return (this._session ??= new this.lib.Session(this.model, this.user)); }
  cdoc() { return (this.comments ??= new this.lib.loro.LoroDoc()); }
  thread(id) { const m = this.cdoc().getMap("comments").get(id); return m instanceof this.lib.loro.LoroMap ? m : null; }
  async run(steps) {
    for (const s of steps) {
      if (s.op === "import") await this.importFile(sub(s, this.vars).file);
      else this.step(s);
    }
  }
  async importFile(file) {
    const p = await this.lib.songFile.readSongFile(new Uint8Array(readFileSync(file)));
    this.doc.commit();
    this.doc.import(p.song);
    if (p.comments) this.cdoc().import(p.comments);
    await new Promise((r) => setTimeout(r, 0)); // Loro's import event reaches Undo in a microtask
  }
  step(raw) {
    const a = sub(raw, this.vars);
    let out = null;
    if (a.op === "tx") this.undo.step(a.name, () => { for (const x of raw.ops) this.step(x); });
    else out = this.op(a);
    if (raw.as) this.vars[raw.as] = out;
  }
  op(a) {
    const m = this.model, o = a.op, n = (x) => (x ?? undefined);
    const ids = (k) => a[k] ?? [];
    switch (o) {
      case "undo": { const d = this.undo.undo(); return d && { name: d.name, kept: d.kept }; }
      case "redo": { const d = this.undo.redo(); return d && { name: d.name, kept: d.kept }; }
      case "next": return this.undo.next(!!a.redo);
      case "steps": { const s = this.undo.steps(); return [s.undo.length, s.redo.length]; }
      case "addTrack": return m.addTrack(a.name ?? "", n(a.color), a.after ?? null);
      case "addMidiTrack": return m.addMidiTrack(a.name ?? "", n(a.color), a.after ?? null);
      case "addReturn": return m.addReturn(a.name ?? "");
      case "setTrack": m.setTrack(a.id, pick(a, ["name", "volumeDb", "pan", "mute", "color"])); return null;
      case "setSend": m.setSend(a.track, a.ret, a.db ?? 0, !!a.pre); return null;
      case "setAudioTo": m.setAudioTo(a.id, a.to ?? null); return null;
      case "setAudioFrom": m.setAudioFrom(a.id, a.from ?? null); return null;
      case "setInactive": m.setInactive(ids("ids"), !!a.off); return null;
      case "setSoloSafe": m.setSoloSafe(ids("ids"), !!a.on); return null;
      case "setMasterVolume": m.setMasterVolume(a.db ?? 0); return null;
      case "setTrackRole": m.setTrackRole(a.id, a.role ?? null); return null;
      case "setTimebase": m.setTimebase(ids("ids"), a.tb ?? ""); return null;
      case "setProtected": m.setProtected(ids("ids"), !!a.on, a.name ?? ""); return null;
      case "deleteTrack": m.deleteTrack(a.id); return null;
      case "moveTrack": m.moveTrack(a.id, a.before ?? null); return null;
      case "moveIntoGroup": m.moveIntoGroup(a.id, a.group ?? null); return null;
      case "groupTracks": return m.groupTracks(ids("ids"), a.name ?? "Group", { closed: !!a.closed });
      case "addVca": return m.addVca(ids("ids"), a.name ?? "VCA");
      case "addMixGroup": return m.addMixGroup(ids("ids"), a.name ?? "Mix");
      case "setMixGroup": m.setMixGroup(a.id, { ...(a.name != null ? { name: a.name } : {}), ...(a.on != null ? { on: a.on } : {}) }); return null;
      case "setMix": m.setMix(a.id, a.group ?? null); return null;
      case "deleteMixGroup": m.deleteMixGroup(a.id); return null;
      case "setVca": m.setVca(a.id, a.vca ?? null); return null;
      case "ungroup": m.ungroup(a.id); return null;
      case "addClip": return m.addClip({ track: a.track ?? "", tick: a.tick ?? 0, blob: a.blob ?? null, frames: a.frames ?? 0, name: a.name ?? "", offset: a.offset ?? 0, lane: a.lane ?? null, ch: a.ch ?? null }, true);
      case "addMidiClip": return m.addMidiClip({ track: a.track ?? "", tick: a.tick ?? 0, ticks: a.ticks ?? 0, name: a.name ?? undefined, notes: (a.notes ?? []).map(([p, t, d, v]) => ({ p, t, d, v })), lane: a.lane ?? null }, true);
      case "placeClips": return m.placeClips(a.moves.map((x) => ({ id: x.id, span: x.span, ...("lane" in x ? { lane: x.lane } : {}) })), !!a.copy);
      case "setSpan": m.setSpan(a.id, a.span, true); return null;
      case "setClip": m.setClip(a.id, { ...pick(a, ["gainDb", "name", "fades"]), ...(a.gp ? { gp: a.gp } : {}) }); return null;
      case "setClipLook": m.setClipLook(ids("ids"), pick(a, ["mute", "color", "lock"])); return null;
      case "setFades": m.setFades(a.edits.map((x) => ({ id: x.id, fades: x.fades, xf: x.xf ?? null, ...("xs" in x ? { xs: x.xs } : {}) }))); return null;
      case "split": return m.split(ids("ids"), a.tick ?? 0);
      case "duplicate": return m.duplicate(ids("ids"));
      case "copyClip": return m.copyClip(a.id, a.span);
      case "softDelete": return m.softDelete(ids("ids"));
      case "addFile": m.addFile(a.hash ?? "", a.name ?? "", a.frames ?? 0, a.folder ?? null, true); return null;
      case "addLane": return m.addLane(a.track, { name: a.name ?? "", by: a.by ?? "", src: a.src ?? "" }, true);
      case "copyToMain": m.copyToMain(a.track, a.s ?? 0, a.e ?? 0, a.lane ?? "", true); return null;
      case "addMarker": return m.addMarker(a.tick ?? 0, a.name ?? "");
      case "setMarker": m.setMarker(a.id, pick(a, ["tick", "name", "color"])); return null;
      case "setMarkerLock": m.setMarkerLock(ids("ids"), !!a.lock); return null;
      case "deleteMarker": m.deleteMarker(a.id); return null;
      case "setTempo": m.setTempo(a.bpm ?? 0, a.at ?? 0); return null;
      case "editTempo": return m.editTempo((a.put ?? []).map((x) => pick(x, ["id", "tick", "bpm", "ramp"])), ids("remove"));
      case "editSigs": m.editSigs((a.put ?? []).map((x) => pick(x, ["id", "bar", "n", "d"])), ids("remove")); return null;
      case "setSig": m.setSig(a.n ?? 0, a.d ?? 0); return null;
      case "addComment": return this.post(a);
      case "reply": return this.replyTo(a);
      case "resolve": { const t = this.thread(a.id); if (t) { t.set("resolved", t.get("resolved") ? null : { by: this.user, at: Date.now() }); this.cdoc().commit(); } return null; }
      case "editComment": return this.editComment(a);
      case "fromSections": return this.session().fromSections();
      case "sceneIds": return this.session().scenes().map((x) => x.id);
      case "sceneToArrangement": { const ss = this.session(); return ss.toArrangement(ss.sceneClips(a.scene).map((c) => ({ id: c.id })), a.tick ?? 0); }
      default: throw new Error(`unknown op ${o}`);
    }
  }
  post(a) {
    const body = (a.body ?? "").trim();
    if (!body) return null;
    const L = this.lib.loro, id = this.lib.newId(), text = body.slice(0, 4000), doc = this.cdoc();
    const m = doc.getMap("comments").setContainer(id, new L.LoroMap());
    m.set("author", this.user); m.set("at", Date.now()); m.set("body", text); m.set("mentions", a.mentions ?? []); m.set("anchor", a.anchor);
    m.set("heard", this.doc.frontiers().map((f) => ({ peer: String(f.peer), counter: f.counter })));
    m.set("resolved", null); m.set("editedAt", null); m.set("deleted", null);
    m.setContainer("replies", new L.LoroMap());
    doc.commit();
    return id;
  }
  replyTo(a) {
    const body = (a.body ?? "").trim();
    if (!body) return false;
    const t = this.thread(a.id), replies = t?.get("replies");
    if (!(replies instanceof this.lib.loro.LoroMap)) return false;
    replies.set(this.lib.newId(), { author: this.user, at: Date.now(), body: body.slice(0, 4000), mentions: a.mentions ?? [], deleted: null });
    this.cdoc().commit();
    return true;
  }
  editComment(a) {
    const m = this.thread(a.thread);
    if (!m) return null;
    const text = (a.body ?? "").trim().slice(0, 4000), by = { by: this.user, at: Date.now() }, ms = a.mentions ?? [];
    if (!a.reply) {
      if (a.body == null) m.set("deleted", by); else { m.set("body", text); m.set("mentions", ms); m.set("editedAt", Date.now()); }
    } else {
      const replies = m.get("replies");
      if (replies instanceof this.lib.loro.LoroMap) {
        const r = replies.get(a.reply);
        if (r) replies.set(a.reply, a.body == null ? { ...r, deleted: by } : { ...r, body: text, mentions: ms });
      }
    }
    this.cdoc().commit();
    return null;
  }
}

export async function applyFile(lib, inp, steps, outp, peer = 1000, now = 1_700_000_000_000) {
  const parts = await lib.songFile.readSongFile(new Uint8Array(readFileSync(inp)));
  const restore = fix(now, peer * 1000);
  try {
    const doc = new lib.loro.LoroDoc();
    doc.import(parts.song);
    doc.setPeerId(peer);
    const r = new Runner(lib, doc);
    if (parts.comments) { r.comments = new lib.loro.LoroDoc(); r.comments.import(parts.comments); r.comments.setPeerId(peer); } else r.cdoc().setPeerId(peer);
    await r.run(steps);
    doc.commit();
    const blob = lib.songFile.songFileBlob({ project: parts.project ?? "00000000-0000-0000-0000-000000000000", name: parts.name ?? inp.split("/").pop().replace(/\.togeda$/, ""), song: doc.export({ mode: "snapshot" }), comments: r.comments && r.comments.export({ mode: "snapshot" }), plugins: parts.plugins, versions: parts.versions });
    if (outp) writeFileSync(outp, new Uint8Array(await blob.arrayBuffer()));
    return { doc, runner: r, vars: r.vars };
  } finally { restore(); }
}

if (process.argv[1].endsWith("apply-ts.mjs")) {
  const [inp, script, outp, peer, now] = process.argv.slice(2);
  const lib = await load();
  try { await applyFile(lib, inp, JSON.parse(readFileSync(script, "utf8")), outp, peer ? +peer : 1000, now ? +now : 1_700_000_000_000); } finally { await lib.close(); }
}
