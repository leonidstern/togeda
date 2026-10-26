// Arrangement view (product-ux.md sections 2, 4, 6, 9): the shell around
// the CanvasKit arrangement canvas (./canvas.ts), the shared Loro model
// (./model.ts, synced by ../sync/client.ts) and the Wasm engine
// (./engine.ts). The panels are React (./ui/); this file owns the state,
// the canvas input, the frame loop and the actions the panels call.
// Design: https://claude.ai/artifact/Cbx4bVXe1CdE556RwaRtdR
// Dev: arrange.html?dev_user=anna (relay without SUPABASE_URL).
// Sharing, comments and versions: ./collab.ts. ?version=<id> opens an
// earlier version read-only.

import "../theme.css";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { api, devUser as savedDevUser, homeUrl } from "../account";
import { openProject, openSnapshot } from "../sync/client";
import { PEOPLE, TRACK } from "../palette";
import { signal } from "../ui/store";
import { mountCollab, type Collab } from "./collab";
import { ArrangeCanvas, RULER_H, type DrawClip, type Row, type Scene, type View } from "./canvas";
import { Engine, dbToGain } from "./engine";
import type { ExportContext } from "./export";
import { Media } from "./media";
import { MediaPipeline } from "../media";
import { ScratchRecorder } from "../media/recorder";
import { Model, PPQ, type Clip, type Span, type Track } from "./model";
import { BridgeClient } from "./bridge/client";
import { createPluginPanel } from "./bridge/panel";
import { App } from "./ui/App";
import type { Ctx, LocalState, Presence } from "./ui/ctx";
import { meterPct } from "./values";

const params = new URLSearchParams(location.search);
const devUser = savedDevUser();
if (!params.get("project") && !devUser) location.replace(homeUrl());
const project = params.get("project") ?? "00000000-0000-4000-8000-00000000da00"; // db/seeds/dev.sql
const version = params.get("version");
const relayUrl = params.get("relay") ?? (import.meta.env.VITE_RELAY_URL as string | undefined) ?? "ws://localhost:8080/v1";
const apiUrl = (import.meta.env.VITE_API_URL as string | undefined) ?? "http://localhost:8081";
const mediaUrl = (import.meta.env.VITE_MEDIA_URL as string | undefined) ?? "http://localhost:8787";

const TRACK_H = 64, LANE_H = 30, MASTER_H = 40;

const $ = <T extends HTMLElement = HTMLElement>(s: string) => document.querySelector(s) as T;

// ---------- Startup ----------

const initial: Omit<Presence, "colorIdx" | "user"> = { area: "arr", cursor: null, sel: [], drag: null, play: null };
const sync = version
  ? await openSnapshot<Presence>(project, devUser, new Uint8Array(await api<ArrayBuffer>(`/v1/projects/${project}/versions/${version}/snapshot`, { project, raw: true })), initial)
  : await openProject<Presence>({ project, relayUrl, devUser }, initial);
const { doc, me } = sync;
const model = new Model(doc, sync.user);
// The engine asks for 48 kHz, so that is the device rate (ENG-87 later).
const pipe = new MediaPipeline({ api: apiUrl, media: mediaUrl, project, rate: 48000, auth: () => sync.auth() });
sync.onBlob((json) => pipe.onBlobFrame(json));
const media = new Media(pipe);
const engine = new Engine();
// Plug-in tracks through DAW Bridge (bridge/ in the repo).
const bridge = new BridgeClient();

// ---------- Local state (PUX 1.1: never shared) ----------

const st: LocalState = {
  selection: [],
  selectedTrack: null,
  armed: null,
  solo: new Set<string>(),
  audition: null,
  takeFocus: null,
  folded: new Set<string>(),
  loop: { on: false, s: 0, e: 0 },
  stopTick: 0,
  snap: "16",
  pxPerTick: 48 / (PPQ * 4),           // 48 px per 4/4 bar
  scrollTick: 0,
  scrollY: 0,
  sidebar: true,
  mixer: false,
  fx: false,
  clock: "bars",
  liveVol: new Map<string, number>(),
  livePan: new Map<string, number>(),
  dropRow: null,
  loading: true,
};
let size = { w: 800, h: 400 };
let rows: Row[] = [];
let scene: Scene;
let drag: null | {
  kind: "clips"; mode: "move" | "left" | "right"; x0: number; row0: number; tick0: number; copy: boolean;
  orig: Map<string, Span>; preview: Map<string, Span>; moved: boolean; primary: string;
} | {
  kind: "loop"; tick0: number; moved: boolean;
} = null;
let collab: Collab | null = null;
let exporting: ExportContext | null = null;
const ui = signal();
const toastListeners = new Set<(text: string) => void>();

const myColor = () => PEOPLE[sync.colorIdx() % PEOPLE.length];
const others = () => Object.entries(sync.presence.getAllStates()).filter(([k, v]) => k !== me && v) as [string, Presence][];
const trackColor = (t: { color: number }) => TRACK[((t.color % 12) + 12) % 12];
const canEdit = () => sync.canEdit();
const projectName = () => collab?.info?.name ?? "Project";
const rec = { on: false, saving: false, track: "" };

// ---------- Panels (React, ./ui/) ----------

const fxPanel = createPluginPanel({
  bridge, model, canEdit, toast,
  track: () => model.tracks().find((t) => t.id === st.selectedTrack) ?? null,
  user: () => sync.user,
});
const ctx: Ctx = {
  ui, model, sync, media, bridge, fxPanel, st, rec,
  collab: () => collab,
  rows: () => rows,
  canEdit, myColor, others, trackColor, personColor, fmtPos, audioState, fxTrouble, projectName, toast,
  toasts: { listen(f) { toastListeners.add(f); return () => toastListeners.delete(f); } },
  exporting: () => exporting,
  act: {
    play() { if (!engine.playing()) play(); },
    stop() { if (rec.on) { void stopRecording(); return; } if (engine.playing()) st.stopTick = playheadTick(); stop(); },
    record() { void (rec.on ? stopRecording() : startRecording()); },
    toggleLoop,
    toggleClock() { st.clock = st.clock === "bars" ? "time" : "bars"; invalidate(false); },
    setSnap(v) { st.snap = v; ui.bump(); },
    setTempo,
    toggleSidebar() { st.sidebar = !st.sidebar; ui.bump(); },
    toggleMixer() { st.mixer = !st.mixer; invalidate(); },
    toggleFx() { st.fx = !(st.fx && !st.mixer); st.mixer = false; invalidate(); },
    exportDialog,
    importFiles(files) { void importAt(files, null, 0); },
    addTrack() { if (canEdit()) model.addTrack(`Audio ${model.tracks().length + 1}`); },
    loadDemo,
    fold(id) { st.folded.has(id) ? st.folded.delete(id) : st.folded.add(id); invalidate(); },
    mute: toggleMute,
    solo: toggleSolo,
    arm(id) { if (!rec.on) { st.armed = st.armed === id ? null : id; invalidate(); } },
    audition: toggleAudition,
    openFx(id) { st.selectedTrack = id; st.fx = true; st.mixer = false; invalidate(); },
    selectTrack(id) { st.selectedTrack = id; invalidate(); },
    rename(id, name) { if (canEdit()) model.setTrack(id, { name }); },
    volume: setVolume,
    pan: setPan,
    useTake(track, sec, lane) { if (canEdit()) model.chooseTake(track, sec, lane); },
    clipGain(db) { const id = st.selection[0]?.split("@")[0]; if (id && canEdit()) model.setClip(id, { gainDb: db }); },
    closeExport() { exporting = null; ui.bump(); },
    invalidate: () => invalidate(),
  },
};
flushSync(() => createRoot($("#root")).render(<App ctx={ctx} project={project} />));
const canvasEl = $<HTMLCanvasElement>("#canvas");
const timeline = $("#timeline");
let canvas!: ArrangeCanvas; // set once CanvasKit has loaded (end of this file)

// ---------- Time and values ----------

function snapTicks(): number {
  if (st.snap === "off") return 0;
  if (st.snap === "bar") return model.ticksPerBar();
  return (PPQ * 4) / Number(st.snap);
}
function snap(t: number, free = false): number {
  const g = snapTicks();
  return Math.max(0, free || !g ? Math.round(t) : Math.round(t / g) * g);
}
function fmtPos(t: number): string {
  if (st.clock === "time") {
    const s = (t / PPQ) * (60 / model.bpm());
    return `${Math.floor(s / 60)}:${(s % 60).toFixed(2).padStart(5, "0")}`;
  }
  const tpb = model.ticksPerBar();
  const beatT = (PPQ * 4) / model.sig()[1];
  const bar = Math.floor(t / tpb) + 1;
  const beat = Math.floor((t % tpb) / beatT) + 1;
  const six = Math.floor((t % beatT) / (beatT / 4)) + 1;
  return `${bar}.${beat}.${six}`;
}

function playheadTick(): number {
  return engine.playing() ? model.framesToTicks(engine.position()) : st.stopTick;
}

// ---------- Scene ----------

function buildScene(): Scene {
  const tracks = model.tracks();
  const clips = model.clips();
  const mine = new Set(st.selection);
  const theirs = new Map<string, Presence>();
  for (const [, p] of others()) for (const id of p.sel ?? []) theirs.set(id, p);
  rows = [];
  let y = 0;
  const rowOf = new Map<string, number>();
  for (const t of tracks) {
    rowOf.set(t.id, rows.length);
    rows.push({ key: t.id, kind: "track", trackId: t.id, y, h: TRACK_H, color: trackColor(t) });
    y += TRACK_H;
    if (t.lanes.length && !st.folded.has(t.id)) {
      for (const l of t.lanes) {
        rowOf.set(`${t.id}/${l.id}`, rows.length);
        rows.push({ key: `${t.id}/${l.id}`, kind: "lane", trackId: t.id, laneId: l.id, y, h: LANE_H, color: trackColor(t) });
        y += LANE_H;
      }
    }
  }
  rows.push({ key: "master", kind: "master", trackId: "master", y, h: MASTER_H, color: "#e5e5e7" });

  const trackById = new Map(tracks.map((t) => [t.id, t]));
  const out: DrawClip[] = [];
  const preview = drag?.kind === "clips" ? drag.preview : null;
  const ring = (key: string) => (mine.has(key) ? myColor() : theirs.has(key) ? PEOPLE[theirs.get(key)!.colorIdx % 12] : null);
  const tag = (key: string) => {
    const p = theirs.get(key);
    return p && !mine.has(key) ? { text: p.user, color: PEOPLE[p.colorIdx % 12] } : null;
  };
  const wave = (c: Clip, s: number) => {
    const w = c.blob ? media.wave(c.blob) : undefined;
    if (!w) return null;
    return { peaks: w.peaks, perPeak: w.perPeak, frameAtS: c.span.o + model.ticksToFrames(s - c.span.s),
      framesPerTick: model.ticksToFrames(PPQ) / PPQ, gain: dbToGain(c.gainDb) };
  };
  const usedBy = new Map<string, { s: number; e: number; label: string }[]>();
  for (const t of tracks) {
    for (const p of model.compPieces(t, clips)) {
      const lane = t.lanes.find((l) => l.id === p.clip.lane)!;
      const key = `${p.clip.id}@${p.section.key}`;
      const list = usedBy.get(p.clip.id) ?? [];
      list.push({ s: p.s, e: p.e, label: p.section.name });
      usedBy.set(p.clip.id, list);
      out.push({
        key, clipId: p.clip.id, row: rowOf.get(t.id)!, s: p.s, e: p.e,
        name: `${p.section.key === "all" ? "" : `${p.section.name} · `}${lane.name}${lane.by ? ` ${lane.by}` : ""}`,
        color: trackColor(t), muted: t.mute, pending: missing(p.clip.blob),
        wave: wave(p.clip, p.s), ring: ring(key), tag: null, editable: false,
      });
    }
  }
  for (const c0 of clips) {
    const t = trackById.get(c0.span.t);
    if (!t) continue; // CD-37: unknown or deleted track
    const span = preview?.get(c0.id) ?? c0.span;
    const c = { ...c0, span };
    const row = c.lane ? rowOf.get(`${t.id}/${c.lane}`) : rowOf.get(span.t);
    if (row === undefined) continue; // folded lane
    const s = span.s, e = span.s + model.lengthTicks(c);
    out.push({
      key: c.id, clipId: c.id, row, s, e, name: c.name, color: trackColor(trackById.get(span.t) ?? t), muted: t.mute,
      pending: missing(c.blob), wave: wave(c, s), ring: ring(c.id), tag: tag(c.id),
      dim: !!c.lane, highlights: c.lane ? usedBy.get(c.id) ?? [] : undefined, editable: true,
    });
  }

  const ghosts: Scene["ghosts"] = [];
  const cursors: Scene["cursors"] = [];
  const playheads: Scene["others"] = [];
  for (const [, p] of others()) {
    const color = PEOPLE[p.colorIdx % 12];
    if (p.drag) {
      const c = clips.find((x) => x.id === p.drag!.target);
      const row = c?.lane ? rowOf.get(`${p.drag.value.t}/${c.lane}`) : rowOf.get(p.drag.value.t);
      if (row !== undefined) ghosts.push({ row, s: p.drag.value.s, e: p.drag.value.s + model.framesToTicks(p.drag.value.n), color });
    }
    if (p.cursor) {
      const row = rowOf.get(p.cursor[1]);
      if (row !== undefined) cursors.push({ tick: p.cursor[0], y: rows[row].y + rows[row].h / 2 - 4, color, name: p.user });
    }
    if (typeof p.play === "number") playheads.push({ tick: p.play, color, initial: (p.user[0] ?? "?").toUpperCase() });
  }
  return {
    rows, clips: out, ticksPerBeat: (PPQ * 4) / model.sig()[1], ticksPerBar: model.ticksPerBar(),
    markers: model.markers(), loop: st.loop, playhead: playheadTick(), others: playheads, cursors, ghosts,
    accent: myColor(), dropRow: st.dropRow,
  };
}

const view = (): View => ({ pxPerTick: st.pxPerTick, scrollTick: st.scrollTick, scrollY: st.scrollY, width: size.w, height: size.h });

// ---------- Helpers for the panels ----------

// A plug-in on the track isn't running (bridge off, not installed, waiting for approval).
function fxTrouble(t: Track): boolean {
  if (!t.fx.length) return false;
  const c = bridge.chains.get(t.id);
  return bridge.state !== "ready" || !c || c.slots.some((s) => s.status !== "ok");
}

function personColor(name: string): string {
  if (name === sync.user) return myColor();
  for (const [, p] of others()) if (p.user === name) return PEOPLE[p.colorIdx % 12];
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return PEOPLE[h % 12];
}

const missing = (blob: string | null) => !!blob && !media.get(blob) && !media.wave(blob);
/** The clip badge text (CD-86, PUX-52). */
function audioState(blob: string | null): string {
  if (!blob) return "None";
  if (blob.startsWith("gen:")) return "Demo audio";
  const s = media.state(blob);
  const here = media.get(blob) ? "on this device" : media.wave(blob) ? "loading" : "";
  switch (s?.state) {
    case "local": return "Saved on this device, upload waiting";
    case "uploading": return `Uploading ${Math.round((s.progress ?? 0) * 100)}%`;
    case "verifying": return "Checking upload";
    case "ready": return here === "on this device" ? "Ready" : "Downloading";
    case "waiting": return s.holderName ? `Waiting for audio from ${s.holderName}` : "Waiting for audio";
    case "failed": return `Upload failed${s.error ? `: ${s.error}` : ""}. It retries when you are online.`;
    case "invalid": return "Not a readable audio file";
    default: return here ? `Audio ${here}` : "Waiting for audio";
  }
}

// ---------- Frame loop ----------

let dirtyModel = true, dirtyEngine = true, frameQueued = false;
function invalidate(model = true) {
  if (model) { dirtyModel = true; dirtyEngine = true; }
  if (!frameQueued) { frameQueued = true; requestAnimationFrame(frame); }
}
let lastPresencePlay = 0;
function frame() {
  frameQueued = false;
  if (!canvas) return;
  if (dirtyModel) bridge.sync(model, project, projectName());
  if (dirtyModel) {
    dirtyModel = false;
    openMedia();
    scene = buildScene();
    ui.bump();
  }
  if (dirtyEngine && engine.ready) {
    dirtyEngine = false;
    engine.sync(model, media, { solo: st.solo, audition: st.audition }, st.liveVol, st.livePan, (id) => bridge.linkOf(id));
  }
  const playing = engine.playing();
  const ph = playheadTick();
  scene.playhead = ph;
  if (playing) {
    // Page along when the playhead leaves the view.
    const x = (ph - st.scrollTick) * st.pxPerTick;
    if (!drag && (x > size.w * 0.92 || x < 0)) st.scrollTick = Math.max(0, ph - (size.w * 0.08) / st.pxPerTick);
    if (performance.now() - lastPresencePlay > 200) { lastPresencePlay = performance.now(); sync.setPresence({ play: Math.round(ph) }); }
  }
  canvas.draw(scene, view());
  collab?.frame(view());
  $("#position").textContent = fmtPos(ph);
  $("#play").classList.toggle("on", playing);
  updateMeters();
  $("#header-rows").style.transform = `translateY(${-st.scrollY}px)`;
  if (playing || drag || metersActive) invalidate(false);
}

let metersActive = false;
const meterHold = new Map<string, number>();
function updateMeters() {
  metersActive = false;
  const ids = [...model.tracks().map((t) => t.id), "master"];
  for (const id of ids) {
    const peak = engine.peak(id === "master" ? null : id);
    // Fall at 20 dB/s (PUX-125), roughly per frame.
    const prev = Math.max(0, (meterHold.get(id) ?? 0) - 20 / 60);
    const pct = Math.max(prev, meterPct(peak));
    meterHold.set(id, pct);
    if (pct > 0) metersActive = true;
    const vol = document.querySelector(`[data-vol="${id}"]`);
    if (vol) {
      const ms = vol.querySelectorAll<HTMLElement>(".m");
      ms.forEach((m, i) => { m.style.width = `${Math.max(0, pct - i * 3)}%`; m.classList.toggle("hot", pct > 90); });
    }
    const vm = document.querySelector(`[data-meter="${id}"]`);
    if (vm) vm.querySelectorAll<HTMLElement>("b").forEach((b, i) => { b.style.height = `${Math.max(0, pct - i * 3)}%`; });
  }
}

// Cold open (CD-84): every clip's audio, the visible ones and those nearest the playhead first.
function openMedia() {
  const ph = playheadTick();
  const v0 = st.scrollTick, v1 = st.scrollTick + size.w / st.pxPerTick;
  const items = new Map<string, { hash: string; distance: number; visible: boolean }>();
  for (const c of model.clips()) {
    if (!c.blob) continue;
    media.ensure(c.blob);
    const s = c.span.s, e = s + model.lengthTicks(c);
    const distance = model.ticksToFrames(s <= ph && ph < e ? 0 : Math.min(Math.abs(s - ph), Math.abs(e - ph))) / 48000;
    const prev = items.get(c.blob);
    items.set(c.blob, { hash: c.blob, distance: Math.min(distance, prev?.distance ?? Infinity), visible: (prev?.visible ?? false) || (e > v0 && s < v1) });
  }
  media.open([...items.values()]);
}

sync.onChange(() => invalidate());
media.onReady(() => invalidate());

// ---------- Transport (local, ENG-117) ----------

function play() {
  if (!engine.ready) return;
  if (!engine.started) engine.start();
  engine.sync(model, media, { solo: st.solo, audition: st.audition }, st.liveVol, st.livePan, (id) => bridge.linkOf(id));
  engine.play(model.ticksToFrames(st.stopTick));
  invalidate(false);
}
function stop() {
  if (engine.playing()) { engine.stop(); }
  else st.stopTick = 0; // a second Stop returns to the start, as in Live
  sync.setPresence({ play: null });
  invalidate(false);
}
function togglePlay() { if (engine.playing()) { st.stopTick = playheadTick(); engine.stop(); sync.setPresence({ play: null }); invalidate(false); } else play(); }
function locate(tick: number) {
  st.stopTick = Math.max(0, tick);
  if (engine.playing()) engine.play(model.ticksToFrames(st.stopTick));
  invalidate(false);
}
function applyLoop() {
  engine.setLoop(st.loop.on && st.loop.e > st.loop.s, model.ticksToFrames(st.loop.s), model.ticksToFrames(st.loop.e));
  invalidate(false);
}

// ---------- Scratch recording (MVP: one mono take over playback, PUX takes) ----------

let recorder: ScratchRecorder | null = null;
function toast(text: string) { toastListeners.forEach((f) => f(text)); }
async function startRecording() {
  if (!canEdit() || rec.on || rec.saving || !engine.ready) return;
  const track = st.armed ?? st.selectedTrack ?? model.tracks()[0]?.id ?? model.addTrack("Audio 1");
  st.armed = track;
  if (!engine.started) engine.start(); // inside the click: browsers start audio only on a gesture
  try {
    const h = engine.handle()!;
    for (let i = 0; i < 60 && !h._daw_node(); i++) await new Promise((r) => setTimeout(r, 50));
    if (!recorder) {
      recorder = new ScratchRecorder(h, pipe);
      await recorder.openInput();
    }
  } catch (e) {
    recorder = null;
    toast(`Can't open the microphone: ${e instanceof Error ? e.message : e}`);
    return;
  }
  rec.on = true;
  rec.track = track;
  engine.setLoop(false, 0, 0); // a take runs straight through
  play();
  recorder.start(); // after play: the take's first frame is where playback starts
  ui.bump();
  invalidate();
}
async function stopRecording() {
  if (!rec.on || !recorder) return;
  rec.on = false;
  rec.saving = true;
  engine.stop();
  sync.setPresence({ play: null });
  applyLoop();
  ui.bump();
  try {
    const t = model.tracks().find((x) => x.id === rec.track);
    const n = (t?.lanes.length ?? 0) + 1;
    const take = await recorder.stop(`${t?.name ?? "Audio"} take ${n}`);
    const info = await media.added(take.meta);
    if (!t) return;
    // The latency correction can put the start before the song: trim the head.
    const offset = Math.max(0, -take.startFrame);
    const tick = model.framesToTicks(Math.max(0, take.startFrame));
    const lane = model.addLane(t.id, { name: `Take ${n}`, by: sync.user, src: "Scratch take" }, false);
    model.addClip({ track: t.id, tick, blob: take.meta.hash, frames: info.frames - offset, offset, name: info.name, lane }, false);
    // The newest take plays wherever it was recorded.
    const end = tick + model.framesToTicks(info.frames - offset);
    for (const sec of model.sections()) if (sec.start < end && sec.end > tick) model.chooseTake(t.id, sec.key, lane, false);
    doc.commit();
    toast(`Saved Take ${n} on ${t.name}`);
  } catch (e) {
    toast(`Recording not saved: ${e instanceof Error ? e.message : e}`);
  } finally {
    rec.saving = false;
    ui.bump();
    invalidate();
  }
}
function toggleLoop() {
  if (st.loop.e <= st.loop.s) { const b = model.ticksPerBar(); const s = Math.floor(st.stopTick / b) * b; st.loop = { on: true, s, e: s + 4 * b }; }
  else st.loop.on = !st.loop.on;
  applyLoop();
  ui.bump();
}
function setTempo(v: number): boolean {
  if (!canEdit() || !(v >= 20 && v <= 999)) { ui.bump(); return false; }
  // PUX-72: audio does not stretch in R1.
  if (model.clips().length && !confirm("Audio clips won't stretch to the new tempo. Change anyway?")) { ui.bump(); return false; }
  model.setTempo(v);
  return true;
}

// ---------- Canvas input ----------

function local(ev: MouseEvent) {
  const r = canvasEl.getBoundingClientRect();
  return { x: ev.clientX - r.left, y: ev.clientY - r.top };
}
function trackRows(): number[] { return rows.map((r, i) => (r.kind === "track" ? i : -1)).filter((i) => i >= 0); }

canvasEl.addEventListener("pointerdown", (ev) => {
  const { x, y } = local(ev);
  const h = canvas.hit(scene, view(), x, y);
  if (h.area === "bars") {
    drag = { kind: "loop", tick0: snap(h.tick), moved: false };
    canvasEl.setPointerCapture(ev.pointerId);
    return;
  }
  if (h.area !== "lane") return;
  const row = h.row !== null ? rows[h.row] : null;
  if (row && row.kind !== "master") st.selectedTrack = row.trackId;
  if (!h.clip) {
    st.selection = [];
    sync.setPresence({ sel: [] });
    if (row?.kind === "lane") focusSection(row.trackId, h.tick);
    locate(snap(h.tick, ev.shiftKey));
    invalidate();
    return;
  }
  const clip = h.clip;
  if (row && (row.kind === "lane" || !clip.editable)) focusSection(row.trackId, h.tick);
  if (ev.shiftKey || ev.metaKey) {
    st.selection = st.selection.includes(clip.key) ? st.selection.filter((k) => k !== clip.key) : [...st.selection, clip.key];
  } else if (!st.selection.includes(clip.key)) {
    st.selection = [clip.key];
  }
  sync.setPresence({ sel: st.selection });
  invalidate();
  if (!clip.editable || !canEdit()) return;
  const all = model.clips();
  const orig = new Map<string, Span>();
  for (const k of st.selection) { const c = all.find((x) => x.id === k); if (c) orig.set(c.id, c.span); }
  if (!orig.size) return;
  const mode = h.part === "left" ? "left" : h.part === "right" ? "right" : "move";
  drag = { kind: "clips", mode, x0: x, row0: h.row!, tick0: h.tick, copy: ev.altKey, orig, preview: new Map(orig), moved: false, primary: clip.clipId };
  canvasEl.setPointerCapture(ev.pointerId);
});

function focusSection(trackId: string, tick: number) {
  const sec = model.sections().find((s) => tick >= s.start && tick < s.end);
  if (sec) st.takeFocus = { track: trackId, section: sec.key };
}

canvasEl.addEventListener("pointermove", (ev) => {
  const { x, y } = local(ev);
  const h = canvas.hit(scene, view(), x, y);
  if (h.area === "lane" && h.row !== null) sync.setPresence({ cursor: [Math.round(h.tick), rows[h.row].key] });
  canvasEl.style.cursor = h.area === "lane" && h.clip?.editable && (h.part === "left" || h.part === "right") ? "ew-resize" : "default";
  if (!drag) return;
  if (drag.kind === "loop") {
    const t = snap(h.tick);
    if (Math.abs(t - drag.tick0) > 0) {
      drag.moved = true;
      st.loop = { on: true, s: Math.min(t, drag.tick0), e: Math.max(t, drag.tick0) };
      applyLoop();
    }
    return;
  }
  const d = drag;
  const free = ev.shiftKey; // Shift+drag: no snap (PUX-64)
  const dt = h.tick - d.tick0;
  if (Math.abs(x - d.x0) > 2) d.moved = true;
  const tracksRows = trackRows();
  const rowShift = h.area === "lane" && h.row !== null && rows[h.row].kind === "track" && rows[d.row0].kind === "track"
    ? tracksRows.indexOf(h.row) - tracksRows.indexOf(d.row0) : 0;
  const all = model.clips();
  const lead = d.orig.get(d.primary)!;
  for (const [id, o] of d.orig) {
    const c = all.find((x) => x.id === id);
    if (!c) continue;
    if (d.mode === "move") {
      const leadS = snap(lead.s + dt, free);
      let t = o.t;
      if (!c.lane && rowShift) {
        const i = tracksRows.indexOf(rows.findIndex((r) => r.key === o.t));
        const target = rows[tracksRows[Math.max(0, Math.min(tracksRows.length - 1, i + rowShift))]];
        if (target) t = target.trackId;
      }
      d.preview.set(id, { ...o, t, s: Math.max(0, o.s + (leadS - lead.s)) });
    } else if (d.mode === "left") {
      const end = o.s + model.framesToTicks(o.n);
      const minS = o.s - model.framesToTicks(o.o); // no audio before sample 0 (PUX-65)
      const s = Math.min(end - PPQ / 8, Math.max(minS, snap(o.s + dt, free)));
      const cut = model.ticksToFrames(s - o.s);
      d.preview.set(id, { ...o, s, o: o.o + cut, n: o.n - cut });
    } else {
      const a = c.blob ? media.get(c.blob) : undefined;
      const end = snap(o.s + model.framesToTicks(o.n) + dt, free);
      let n = Math.max(model.ticksToFrames(PPQ / 8), model.ticksToFrames(end - o.s));
      if (a) n = Math.min(n, a.frames - o.o); // not past the end of the source (PUX-65)
      d.preview.set(id, { ...o, n });
    }
  }
  sync.setPresence({ drag: { target: d.primary, value: d.preview.get(d.primary)! } });
  scene = buildScene();
  invalidate(false);
});

canvasEl.addEventListener("pointerup", () => {
  const d = drag;
  drag = null;
  if (!d) return;
  if (d.kind === "loop") {
    if (!d.moved) locate(d.tick0);
    return;
  }
  sync.setPresence({ drag: null });
  if (d.moved) {
    const moves = [...d.preview.entries()].map(([id, span]) => ({ id, span }));
    if (d.mode === "move") {
      const placed = model.placeClips(moves, d.copy); // one commit, one undo step (CD-39)
      st.selection = placed;
      sync.setPresence({ sel: placed });
    } else {
      for (const m of moves) model.clip(m.id)?.set("span", m.span);
      doc.commit();
    }
  }
  invalidate();
});
canvasEl.addEventListener("pointerleave", () => sync.setPresence({ cursor: null }));

canvasEl.addEventListener("dblclick", (ev) => {
  const { x, y } = local(ev);
  const h = canvas.hit(scene, view(), x, y);
  if (h.area !== "markers" || !canEdit()) return;
  const near = model.markers().find((m) => Math.abs((m.tick - h.tick) * st.pxPerTick) < 40 && h.tick >= m.tick);
  if (near) {
    const name = prompt("Section name", near.name);
    if (name) { model.markerMap.set(near.id, { tick: near.tick, name }); doc.commit(); }
    return;
  }
  const names = ["Intro", "Verse", "Chorus", "Bridge", "Outro"];
  model.addMarker(snap(h.tick), names[model.markers().length % names.length]);
});

canvasEl.addEventListener("wheel", (ev) => {
  ev.preventDefault();
  if (ev.ctrlKey || ev.metaKey) { // pinch or Cmd+wheel: zoom at the pointer (PUX-75)
    const { x } = local(ev);
    zoomAt(x, Math.exp(-ev.deltaY * 0.01));
    return;
  }
  const dx = ev.shiftKey ? ev.deltaY : ev.deltaX;
  const dy = ev.shiftKey ? 0 : ev.deltaY;
  st.scrollTick = Math.max(0, st.scrollTick + dx / st.pxPerTick);
  scrollYBy(dy);
}, { passive: false });
$("#header-viewport").addEventListener("wheel", (ev) => { ev.preventDefault(); scrollYBy(ev.deltaY); }, { passive: false });

function scrollYBy(dy: number) {
  const last = rows.at(-1);
  const content = (last ? last.y + last.h : 0) + 80;
  st.scrollY = Math.max(0, Math.min(Math.max(0, content - (size.h - RULER_H)), st.scrollY + dy));
  invalidate(false);
}
function zoomAt(x: number, factor: number) {
  const tick = st.scrollTick + x / st.pxPerTick;
  const bar = model.ticksPerBar();
  st.pxPerTick = Math.min(4000 / bar, Math.max(4 / bar, st.pxPerTick * factor));
  st.scrollTick = Math.max(0, tick - x / st.pxPerTick);
  invalidate(false);
}

// ---------- Panel actions (headers, bottom panel, mixer) ----------

function toggleSolo(id: string) { st.solo.has(id) ? st.solo.delete(id) : st.solo.add(id); invalidate(); }
function toggleAudition(key: string) {
  const [track, lane] = key.split("/");
  st.audition = st.audition?.track === track && st.audition.lane === lane ? null : { track, lane };
  invalidate();
  if (st.audition && !engine.playing()) play();
}
function toggleMute(id: string) {
  const tr = model.tracks().find((x) => x.id === id);
  if (tr && canEdit()) model.setTrack(tr.id, { mute: !tr.mute });
}

// Volume and pan drags: heard live, written once on release (CD-31, ENG-113).
function setVolume(id: string, db: number, commit: boolean) {
  if (!canEdit()) return;
  if (commit) {
    st.liveVol.delete(id);
    if (id === "master") model.setMasterVolume(db);
    else model.setTrack(id, { volumeDb: Math.round(db * 10) / 10 });
  } else {
    st.liveVol.set(id, db);
    dirtyEngine = true;
    invalidate(false);
  }
  ui.bump();
}
function setPan(id: string, v: number, commit: boolean) {
  if (!canEdit()) return;
  if (commit) {
    st.livePan.delete(id);
    model.setTrack(id, { pan: v });
  } else {
    st.livePan.set(id, v);
    dirtyEngine = true;
    invalidate(false);
  }
  ui.bump();
}

// ---------- Keyboard (PUX section 14) ----------

/** Typing in a field, or a dialog or menu that has the keyboard. */
const keysTaken = (t: HTMLElement) =>
  t.tagName === "INPUT" || t.tagName === "SELECT" || t.tagName === "TEXTAREA" || Boolean(t.closest("[role=dialog], [role=menu]"));

// Space plays from anywhere, also with a button focused, as in Live and
// Logic: caught before the button can take it as a press.
addEventListener("keydown", (ev) => {
  if (ev.key !== " " || keysTaken(ev.target as HTMLElement)) return;
  ev.preventDefault();
  ev.stopPropagation();
  if (rec.on) void stopRecording(); else togglePlay();
}, { capture: true });

addEventListener("keydown", (ev) => {
  if (keysTaken(ev.target as HTMLElement)) return;
  const cmd = ev.metaKey || ev.ctrlKey;
  const k = ev.key.toLowerCase();
  const ids = st.selection.filter((s) => !s.includes("@"));
  if (cmd && k === "s") { ev.preventDefault(); return; } // PUX-2: no save, always saved
  if (cmd && k === "z") { ev.preventDefault(); ev.shiftKey ? sync.undo.redo() : sync.undo.undo(); return; }
  if (cmd && (k === "=" || k === "+")) { ev.preventDefault(); zoomAt(size.w / 2, 1.5); return; }
  if (cmd && k === "-") { ev.preventDefault(); zoomAt(size.w / 2, 1 / 1.5); return; }
  if (ev.altKey && ev.code === "KeyM") { ev.preventDefault(); st.mixer = !st.mixer; invalidate(); return; }
  if (ev.altKey && ev.code === "Digit4") { ev.preventDefault(); toggleSnap(); return; }
  if (ev.key === "Escape") { st.selection = []; sync.setPresence({ sel: [] }); invalidate(); return; }
  if (ev.key === "Home") { locate(0); return; }
  if (k === "l" && !cmd) { toggleLoop(); return; }
  if (cmd && ev.shiftKey && k === "e") { ev.preventDefault(); exportDialog(); return; }
  if (!canEdit()) return;
  if ((ev.key === "Delete" || ev.key === "Backspace") && ids.length) {
    model.softDelete(ids);
    st.selection = [];
    sync.setPresence({ sel: [] });
    return;
  }
  if (cmd && k === "e" && ids.length) { ev.preventDefault(); model.split(ids, playheadTick()); return; }
  if (cmd && k === "d" && ids.length) {
    ev.preventDefault();
    st.selection = model.duplicate(ids);
    sync.setPresence({ sel: st.selection });
    return;
  }
});
let lastSnap = "16";
function toggleSnap() {
  if (st.snap === "off") st.snap = lastSnap; else { lastSnap = st.snap; st.snap = "off"; }
  ui.bump();
}

// ---------- Audio in: import button, file drop, sidebar drag ----------

async function importAt(files: File[], trackId: string | null, tick: number) {
  if (!canEdit() || !files.length) return;
  const infos = await media.importFiles(files);
  infos.forEach((f, i) => {
    let t = i === 0 ? trackId : null;
    if (!t) t = model.addTrack(f.name.slice(0, 64));
    model.addClip({ track: t, tick, blob: f.hash, frames: f.frames, name: f.name.slice(0, 64) });
  });
}
// ---------- Export (PUX-150, ./export.ts) ----------

function exportDialog() {
  if (exporting) return;
  exporting = { model, media, engine, user: sync.user, project: (model.meta.get("name") as string) || projectName() };
  ui.bump();
}

function dropTarget(ev: DragEvent): { row: number | null; trackId: string | null; tick: number } {
  const { x, y } = local(ev);
  const h = canvas.hit(scene, view(), x, Math.max(RULER_H, y));
  const row = h.area === "lane" ? h.row : null;
  const r = row !== null ? rows[row] : null;
  const trackId = r && r.kind !== "master" ? r.trackId : null;
  return { row: trackId ? row : rows.length, trackId, tick: snap(h.tick) };
}
timeline.addEventListener("dragover", (ev) => {
  ev.preventDefault();
  const d = dropTarget(ev);
  if (st.dropRow !== d.row) { st.dropRow = d.row; invalidate(); }
});
timeline.addEventListener("dragleave", () => { st.dropRow = null; invalidate(); });
timeline.addEventListener("drop", (ev) => {
  ev.preventDefault();
  st.dropRow = null;
  invalidate();
  const d = dropTarget(ev);
  const blob = ev.dataTransfer?.getData("application/x-daw-blob");
  if (blob && canEdit()) {
    const a = media.get(blob);
    if (!a) return;
    const t = d.trackId ?? model.addTrack(media.name(blob) ?? "Audio");
    model.addClip({ track: t, tick: d.tick, blob, frames: a.frames, name: media.name(blob) ?? "Audio" });
    return;
  }
  importAt(Array.from(ev.dataTransfer?.files ?? []), d.trackId, d.tick);
});

// ---------- Demo song: synthesized stems every client can rebuild ----------

function loadDemo() {
  if (!canEdit()) return;
  const bpm = model.bpm();
  const bar = model.ticksPerBar();
  const frames = (bars: number) => model.ticksToFrames(bars * bar);
  const ensureTrack = (name: string, color: number) =>
    model.tracks().find((t) => t.name === name)?.id ?? model.addTrack(name, color);
  const drums = ensureTrack("Drums", 0), bass = ensureTrack("Bass", 3), keys = ensureTrack("Keys", 6);
  const vocals = ensureTrack("Vocals", 9), guitar = ensureTrack("Guitar", 4);
  const ids: Record<string, string> = {};
  for (const [name, at] of [["Intro", 0], ["Verse", 4], ["Chorus", 12], ["Verse 2", 20], ["Outro", 28]] as const) {
    const id = Math.random().toString(36).slice(2, 10);
    model.markerMap.set(id, { tick: at * bar, name });
    ids[name] = id;
  }
  const clip = (track: string, at: number, bars: number, kind: string, seed: number, name: string, lane?: string) =>
    model.addClip({ track, tick: at * bar, blob: `gen:${kind}:${bpm}:${bars}:${seed}`, frames: frames(bars), name, lane }, false);
  clip(drums, 0, 32, "drums", 1, "Drums");
  clip(bass, 4, 24, "bass", 2, "Bass");
  clip(keys, 0, 32, "keys", 3, "Keys");
  clip(guitar, 12, 16, "gtr", 7, "Guitar");
  const lanes = [1, 2, 3].map((n) => model.addLane(vocals, { name: `Take ${n}`, by: sync.user, src: "Demo take" }, false));
  lanes.forEach((l, i) => clip(vocals, 4, 24, "vox", 10 + i, `Vocals take ${i + 1}`, l));
  const node = model.tree.getNodeByID(vocals as `${number}@${number}`)!;
  node.data.set(`comp:${ids["Verse"]}`, lanes[1]);
  node.data.set(`comp:${ids["Chorus"]}`, lanes[0]);
  node.data.set(`comp:${ids["Verse 2"]}`, lanes[2]);
  doc.commit();
}

// ---------- Plug-ins (DAW Bridge) ----------

bridge.onState = (track, key, plugin, data) => fxPanel.saveState(track, key, plugin, data);
let lastBridge = "";
bridge.onChange = () => {
  // Chains switching on or off change what the engine plays; the rest is panel and header text.
  const now = `${bridge.state}|${[...bridge.chains.values()].map((c) => c.slots.map((s) => s.status).join()).join()}`;
  if (now !== lastBridge) { lastBridge = now; dirtyEngine = true; bridge.sync(model, project, projectName()); }
  ui.bump();
  invalidate(false);
};
// A browser paired before reconnects by itself; the first time is the user's click.
if (localStorage.getItem("daw.bridge") && model.tracks().some((t) => t.fx.length)) void bridge.connect();

// ---------- Canvas, engine, layout ----------

[canvas] = await Promise.all([
  ArrangeCanvas.create(canvasEl),
  engine.load().catch((e) => console.warn("engine", e)),
]);
if (engine.module()) bridge.attach(engine.module()!);
st.loading = false;

function resize() {
  const r = timeline.getBoundingClientRect();
  size = { w: Math.max(100, Math.floor(r.width)), h: Math.max(100, Math.floor(r.height)) };
  canvas.resize(size.w, size.h);
  invalidate(false);
}
new ResizeObserver(resize).observe(timeline);
resize();
addEventListener("beforeunload", (e) => { if (sync.unacked() > 0) e.preventDefault(); }); // PUX-7

// Test and debugging hook.
(window as unknown as { __arrange: unknown }).__arrange = {
  model, media, pipe, engine, st, sync, rec, bridge,
  scene: () => scene,
  rows: () => rows,
  status: () => ({ text: sync.statusText(), unacked: sync.unacked(), joined: sync.joined(), engine: engine.ready, quanta: engine.quanta() }),
  play, stop, locate,
};

collab = await mountCollab({
  project, relayUrl, sync, model, version, canvasEl, fmtPos, toast,
  changed: () => ui.bump(),
  rows: () => rows,
  hit: (x, y) => {
    const hh = canvas.hit(scene, view(), x, y);
    if (hh.area !== "lane") return { tick: hh.tick, trackId: null, clipId: null };
    const row = hh.row !== null ? rows[hh.row] : null;
    return { tick: hh.tick, trackId: row && row.kind !== "master" ? row.trackId : null, clipId: hh.clip?.editable ? hh.clip.clipId : null };
  },
  reveal: (tick) => { st.scrollTick = Math.max(0, tick - (size.w * 0.25) / st.pxPerTick); locate(tick); },
});
invalidate();
sync.connect();
