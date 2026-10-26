// Arrangement view (product-ux.md sections 2, 4, 6, 9): thin TypeScript
// shell around the CanvasKit arrangement canvas (./canvas.ts), the shared
// Loro model (./model.ts, synced by ../sync/client.ts) and the Wasm engine
// (./engine.ts). Design: https://claude.ai/artifact/Cbx4bVXe1CdE556RwaRtdR
// Dev: arrange.html?dev_user=anna (relay without SUPABASE_URL).
// Sharing, comments and versions: ./collab.ts. ?version=<id> opens an
// earlier version read-only.

import { api, devUser as savedDevUser, homeUrl } from "../account";
import { openProject, openSnapshot } from "../sync/client";
import { mountCollab } from "./collab";
import { ArrangeCanvas, RULER_H, type DrawClip, type Row, type Scene, type View } from "./canvas";
import { Engine, dbToGain } from "./engine";
import { openExport } from "./export";
import { Media } from "./media";
import { MediaPipeline } from "../media";
import { ScratchRecorder } from "../media/recorder";
import { Model, PPQ, type Clip, type Span, type Track } from "./model";
import { BridgeClient } from "./bridge/client";
import { createPluginPanel } from "./bridge/panel";
import "./arrange.css";

const params = new URLSearchParams(location.search);
const devUser = savedDevUser();
if (!params.get("project") && !devUser) location.replace(homeUrl());
const project = params.get("project") ?? "00000000-0000-4000-8000-00000000da00"; // db/seeds/dev.sql
const version = params.get("version");
const relayUrl = params.get("relay") ?? (import.meta.env.VITE_RELAY_URL as string | undefined) ?? "ws://localhost:8080/v1";
const apiUrl = (import.meta.env.VITE_API_URL as string | undefined) ?? "http://localhost:8081";
const mediaUrl = (import.meta.env.VITE_MEDIA_URL as string | undefined) ?? "http://localhost:8787";

// macOS system colours. Presence colours by the relay's colour index (CD-48);
// track colours by the model's colour index (CD-10).
const PEOPLE = ["#0a84ff", "#ff375f", "#30d158", "#ffd60a", "#bf5af2", "#ff9f0a", "#64d2ff", "#5e5ce6", "#ff453a", "#ac8e68", "#66d4cf", "#ff6482"];
const TRACK = ["#ff9f0a", "#30d158", "#ff375f", "#ac8e68", "#64d2ff", "#ffd60a", "#5e5ce6", "#ff453a", "#66d4cf", "#bf5af2", "#0a84ff", "#98989d"];
const TRACK_H = 64, LANE_H = 30, MASTER_H = 40;

type Presence = {
  user: string; colorIdx: number; area: "arr";
  cursor: [number, string] | null;          // tick, row key
  sel: string[];
  drag: { target: string; value: Span } | null;
  play: number | null;                       // my playhead tick while playing (PUX-44)
};

const $ = <T extends HTMLElement = HTMLElement>(s: string) => document.querySelector(s) as T;
const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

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
const canvasEl = $<HTMLCanvasElement>("#canvas");
const timeline = $("#timeline");
const [canvas] = await Promise.all([
  ArrangeCanvas.create(canvasEl),
  engine.load().catch((e) => console.warn("engine", e)),
]);
$("#loading").remove();
// Plug-in tracks through DAW Bridge (bridge/ in the repo).
const bridge = new BridgeClient();
if (engine.module()) bridge.attach(engine.module()!);

// ---------- Local state (PUX 1.1: never shared) ----------

const st = {
  selection: [] as string[],            // clip ids, or comp piece keys
  selectedTrack: null as string | null,
  armed: null as string | null,         // track that records (one at a time in the MVP)
  solo: new Set<string>(),
  audition: null as { track: string; lane: string } | null,
  takeFocus: null as { track: string; section: string } | null,
  folded: new Set<string>(),
  loop: { on: false, s: 0, e: 0 },
  stopTick: 0,
  snap: "16",
  pxPerTick: 48 / (PPQ * 4),           // 48 px per 4/4 bar
  scrollTick: 0,
  scrollY: 0,
  mixer: false,
  fx: false,                            // bottom panel shows the plug-ins of the selected track
  clock: "bars" as "bars" | "time",
  liveVol: new Map<string, number>(),   // fader drags: heard live, saved on release (ENG-113)
  livePan: new Map<string, number>(),
  dropRow: null as number | null,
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
let headerDrag = false;
let collab: { frame(v: View): void } | null = null;

const myColor = () => PEOPLE[sync.colorIdx() % PEOPLE.length];
const others = () => Object.entries(sync.presence.getAllStates()).filter(([k, v]) => k !== me && v) as [string, Presence][];
const trackColor = (t: { color: number }) => TRACK[((t.color % 12) + 12) % 12];
const canEdit = () => sync.canEdit();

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
// Meter slider law: 0 dB at 80 % of the travel, +6 dB at the end, -60 dB (off) at the start.
const dbToPos = (db: number) => (db <= -60 ? 0 : db >= 0 ? 0.8 + (Math.min(db, 6) / 6) * 0.2 : 0.8 * (1 + db / 60));
const posToDb = (p: number) => (p <= 0.001 ? -60 : p >= 0.8 ? ((p - 0.8) / 0.2) * 6 : (p / 0.8 - 1) * 60);
const fmtDb = (db: number) => (db <= -60 ? "-inf dB" : `${db > 0 ? "+" : ""}${db.toFixed(1)} dB`);
const fmtPan = (p: number) => (Math.abs(p) < 0.005 ? "C" : `${p < 0 ? "L" : "R"}${Math.round(Math.abs(p) * 50)}`);
const meterPct = (peak: number) => (peak <= 0.001 ? 0 : Math.max(0, Math.min(100, ((20 * Math.log10(peak) + 60) / 66) * 100)));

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

// ---------- Track headers (DOM) ----------

function knob(pan: number): string {
  return `<svg class="knob" viewBox="0 0 18 18" role="img" aria-label="Pan ${fmtPan(pan)}"><circle cx="9" cy="9" r="7"></circle><line x1="9" y1="9" x2="9" y2="3.5" transform="rotate(${pan * 135} 9 9)"></line></svg>`;
}
function volume(id: string, db: number): string {
  return `<div class="vol" data-vol="${id}" role="slider" tabindex="0" aria-label="Volume" aria-valuetext="${fmtDb(db)}">
    <i class="m"></i><i class="m"></i><span class="k" style="left:${dbToPos(db) * 100}%"></span></div>`;
}

// Presence changes re-run the renders several times a second; rebuilding
// unchanged DOM would reset meters and break control drags.
const lastHtml = new WeakMap<Element, string>();
function setHtml(el: Element, html: string) {
  if (lastHtml.get(el) === html) return;
  lastHtml.set(el, html);
  el.innerHTML = html;
}

function renderHeaders() {
  if (headerDrag) return;
  const tracks = model.tracks();
  const byId = new Map(tracks.map((t) => [t.id, t]));
  const html: string[] = [];
  for (const r of rows) {
    if (r.kind === "master") {
      const db = st.liveVol.get("master") ?? model.master().volumeDb;
      html.push(`<div class="th master" style="top:${r.y}px;height:${r.h}px"><div class="strip" style="background:#e5e5e7"></div>
        <div class="body" style="flex-direction:row;align-items:center;gap:8px"><span class="name">Master</span>${volume("master", db)}<span class="db">${fmtDb(db)}</span></div></div>`);
      continue;
    }
    const t = byId.get(r.trackId)!;
    if (r.kind === "lane") {
      const lane = t.lanes.find((l) => l.id === r.laneId)!;
      const on = st.audition?.track === t.id && st.audition.lane === lane.id;
      html.push(`<div class="th lane" style="top:${r.y}px;height:${r.h}px">
        <button class="audition" data-audition="${t.id}/${lane.id}" aria-pressed="${on}" aria-label="Audition ${esc(lane.name)}"><svg width="8" height="9" viewBox="0 0 8 9" aria-hidden="true"><path d="M1.5 0.8l6 3.7-6 3.7z"></path></svg></button>
        <span class="dot" style="background:${personColor(lane.by)}"></span>
        <span class="lane-name">${esc(lane.name)}${lane.by ? ` · ${esc(lane.by)}` : ""}</span><span class="lane-src">${esc(lane.src)}</span></div>`);
      continue;
    }
    const db = st.liveVol.get(t.id) ?? t.volumeDb;
    const pan = st.livePan.get(t.id) ?? t.pan;
    const fold = t.lanes.length
      ? `<button class="fold" data-fold="${t.id}" aria-expanded="${!st.folded.has(t.id)}" aria-label="Show takes"><svg width="9" height="9" viewBox="0 0 9 9" class="stroke" aria-hidden="true"><path d="M1.5 3l3 3 3-3"></path></svg></button>`
      : "";
    html.push(`<div class="th${t.mute ? " muted" : ""}${st.selectedTrack === t.id ? " selected" : ""}" data-track="${t.id}" style="top:${r.y}px;height:${r.h}px">
      <div class="strip" style="background:${trackColor(t)}"></div>
      <div class="body">
        <div class="row">${fold}<span class="name" data-rename="${t.id}" title="Double-click to rename">${esc(t.name)}</span>
          ${t.lanes.length ? `<span class="chip">${t.lanes.length} take${t.lanes.length === 1 ? "" : "s"}</span>` : ""}
          ${t.fx.length ? `<button class="chip fx${fxTrouble(t) ? " warn" : ""}" data-fxopen="${t.id}" title="Plug-ins">FX ${t.fx.length}</button>` : ""}
          <span class="flex"></span>
          <button class="tb mute" data-mute="${t.id}" aria-pressed="${t.mute}" aria-label="Mute ${esc(t.name)}">M</button>
          <button class="tb solo" data-solo="${t.id}" aria-pressed="${st.solo.has(t.id)}" aria-label="Solo ${esc(t.name)}">S</button>
          <button class="tb arm" data-arm="${t.id}" aria-pressed="${st.armed === t.id}" aria-label="Arm ${esc(t.name)} for recording" ${canEdit() ? "" : "disabled"}><svg width="8" height="8" viewBox="0 0 8 8" aria-hidden="true"><circle cx="4" cy="4" r="3.5"></circle></svg></button>
        </div>
        <div class="row">${volume(t.id, db)}<span class="db">${fmtDb(db)}</span>
          <span data-pan="${t.id}" title="Pan: drag up or down, double-click to centre">${knob(pan)}</span><span class="panv">${fmtPan(pan)}</span></div>
      </div></div>`);
  }
  const hr = $("#header-rows");
  setHtml(hr, html.join(""));
  hr.style.height = `${(rows.at(-1)?.y ?? 0) + (rows.at(-1)?.h ?? 0)}px`;
  $("#track-count").textContent = `${tracks.length} track${tracks.length === 1 ? "" : "s"}`;
}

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

// ---------- Bottom panel: clip inspector and takes, or the mixer ----------

function renderBottom() {
  const el = $("#bottom");
  if (headerDrag && st.mixer) return;
  if (st.fx && !st.mixer) {
    el.className = "fx";
    fxPanel.render(el);
    return;
  }
  fxPanel.reset(el);
  el.className = st.mixer ? "mixer" : "";
  if (st.mixer) { setHtml(el, mixerHtml()); return; }
  const clips = model.clips();
  const tracks = model.tracks();
  const ids = st.selection.map((k) => k.split("@")[0]);
  const c = ids.length === 1 ? clips.find((x) => x.id === ids[0]) : undefined;
  let html = "";
  if (c) {
    const t = tracks.find((x) => x.id === c.span.t);
    const len = model.lengthTicks(c);
    html += `<div class="inspector"><h3><span class="dot" style="background:${t ? trackColor(t) : "#888"};border-radius:3px"></span>${esc(c.name)}</h3>
      <div class="form"><span>Track:</span><span>${esc(t?.name ?? "")}</span>
      <span>Gain:</span><span><input id="clip-gain" value="${c.gainDb.toFixed(1)}" aria-label="Clip gain in dB" ${canEdit() ? "" : "disabled"}> dB</span>
      <span>Start:</span><span>${fmtPos(c.span.s)}</span>
      <span>Length:</span><span>${(len / model.ticksPerBar()).toFixed(2)} bars</span>
      <span>Audio:</span><span>${esc(audioState(c.blob))}</span></div></div>`;
  } else {
    html += `<div class="inspector"><div class="empty">${st.selection.length > 1 ? `${st.selection.length} clips selected` : "Select a clip to see its details."}</div></div>`;
  }
  const focus = st.takeFocus;
  const ft = focus && tracks.find((t) => t.id === focus.track);
  const sec = ft && model.sections().find((s) => s.key === focus.section);
  if (ft && sec && ft.lanes.length) {
    const using = model.compLane(ft, sec.key);
    const range = sec.end === Infinity ? "to the end" : `bars ${Math.round(sec.start / model.ticksPerBar()) + 1}–${Math.round(sec.end / model.ticksPerBar())}`;
    html += `<div class="takes"><h3>Takes for ${esc(sec.key === "all" ? ft.name : sec.name)} <small>${range}</small></h3>`;
    for (const l of ft.lanes) {
      const on = st.audition?.track === ft.id && st.audition.lane === l.id;
      html += `<div class="take"><button class="audition" data-audition="${ft.id}/${l.id}" aria-pressed="${on}" aria-label="Audition ${esc(l.name)}"><svg width="9" height="10" viewBox="0 0 8 9" aria-hidden="true"><path d="M1.5 0.8l6 3.7-6 3.7z"></path></svg></button>
        <span class="who" style="background:${personColor(l.by)}">${esc((l.by[0] ?? "?").toUpperCase())}</span>
        <span class="t">${esc(l.name)}${l.by ? ` · ${esc(l.by)}` : ""}<small>${esc(l.src)}</small></span>
        ${l.id === using ? `<span class="inuse">In Use</span>` : `<button class="push small" data-use="${ft.id}|${sec.key}|${l.id}" ${canEdit() ? "" : "disabled"}>Use Here</button>`}</div>`;
    }
    html += `</div>`;
  } else {
    html += `<div class="takes"><div class="empty">Click a section of a track with takes to choose a take there.</div></div>`;
  }
  setHtml(el, html);
}

function mixerHtml(): string {
  const strip = (id: string, name: string, color: string, db: number, pan: number | null, t?: Track) => `
    <div class="strip-m"><span class="bar" style="background:${color}"></span><span class="nm">${esc(name)}</span>
      <div class="row" style="height:20px;display:flex;align-items:center;gap:4px">${pan === null ? "" : `<span data-pan="${id}">${knob(pan)}</span><span class="panv">${fmtPan(pan)}</span>`}</div>
      <div class="fz"><div class="vmeter" data-meter="${id}"><i><b></b></i><i><b></b></i></div>
        <div class="vfader" data-vfader="${id}" role="slider" tabindex="0" aria-label="Volume ${esc(name)}" aria-valuetext="${fmtDb(db)}"><span class="k" style="top:${(1 - dbToPos(db)) * 100}%"></span></div></div>
      <span class="db">${fmtDb(db)}</span>
      ${t ? `<div class="row" style="display:flex;gap:3px"><button class="tb mute" data-mute="${id}" aria-pressed="${t.mute}">M</button><button class="tb solo" data-solo="${id}" aria-pressed="${st.solo.has(id)}">S</button></div>` : ""}
    </div>`;
  return model.tracks().map((t) => strip(t.id, t.name, trackColor(t), st.liveVol.get(t.id) ?? t.volumeDb, st.livePan.get(t.id) ?? t.pan, t)).join("")
    + strip("master", "Master", "#e5e5e7", st.liveVol.get("master") ?? model.master().volumeDb, null);
}

// ---------- Sidebar ----------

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

function renderSidebar() {
  const used = new Map<string, string>();
  for (const c of model.clips()) if (c.blob && !used.has(c.blob)) used.set(c.blob, c.name);
  for (const f of media.local()) if (!used.has(f.hash)) used.set(f.hash, f.name);
  const list = [...used.entries()].map(([hash, name]) => {
    const a = media.get(hash);
    const secs = a ? a.frames / 48000 : 0;
    const len = a ? `${Math.floor(secs / 60)}:${String(Math.round(secs % 60)).padStart(2, "0")}` : "…";
    return `<div class="file" draggable="true" data-blob="${esc(hash)}" title="${a ? "Drag onto a track" : "Waiting for audio"}">
      <svg width="14" height="12" viewBox="0 0 14 12" class="stroke" aria-hidden="true" style="stroke:${a ? "#64d2ff" : "#636366"}"><path d="M1.5 5v2M4 3v6M6.5 1v10M9 3.5v5M11.5 5v2"></path></svg>
      <span>${esc(media.name(hash) || name)}</span><span class="len">${len}</span></div>`;
  });
  setHtml($("#audio-list"), list.join("") || `<p class="hint">No audio yet.</p>`);
  $("#demo").hidden = !canEdit() || model.clips().length > 0;
}

function renderToolbar() {
  const s = $("#sync");
  s.dataset.state = sync.statusState();
  $("#sync-text").textContent = sync.statusText();
  $("#record").classList.toggle("on", rec.on);
  $<HTMLButtonElement>("#record").disabled = !canEdit() || rec.saving;
  const bpm = $<HTMLInputElement>("#bpm");
  if (document.activeElement !== bpm) bpm.value = model.bpm().toFixed(2);
  $("#sig").textContent = model.sig().join("/");
  $("#loop").setAttribute("aria-pressed", String(st.loop.on));
  $("#mixer-toggle").setAttribute("aria-pressed", String(st.mixer));
  $("#fx-toggle").setAttribute("aria-pressed", String(st.fx && !st.mixer));
  const people = [[me, { ...sync.local(), colorIdx: sync.colorIdx() }] as [string, Presence], ...others()];
  setHtml($("#people"), people.slice(0, 5).map(([k, p]) =>
    `<span class="avatar" title="${esc(p.user)}${k === me ? " (you)" : ""}" style="background:${PEOPLE[p.colorIdx % 12]}">${esc((p.user[0] ?? "?").toUpperCase())}</span>`).join("")
    + (people.length > 5 ? `<span class="avatar" style="background:#48484a;color:#fff">+${people.length - 5}</span>` : ""));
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
  if (dirtyModel) bridge.sync(model, project, $("#project-name").textContent ?? "");
  if (dirtyModel) {
    dirtyModel = false;
    openMedia();
    scene = buildScene();
    renderHeaders();
    renderBottom();
    renderSidebar();
    renderToolbar();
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
$("#play").onclick = () => { if (!engine.playing()) play(); };
$("#stop").onclick = () => { if (rec.on) { void stopRecording(); return; } if (engine.playing()) st.stopTick = playheadTick(); stop(); };
$("#record").onclick = () => void (rec.on ? stopRecording() : startRecording());

// ---------- Scratch recording (MVP: one mono take over playback, PUX takes) ----------

const rec = { on: false, saving: false, track: "" };
let recorder: ScratchRecorder | null = null;
let toastTimer = 0;
function toast(text: string) {
  const el = $("#toast");
  el.textContent = text;
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => (el.hidden = true), 6000);
}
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
  renderToolbar();
  invalidate();
}
async function stopRecording() {
  if (!rec.on || !recorder) return;
  rec.on = false;
  rec.saving = true;
  engine.stop();
  sync.setPresence({ play: null });
  applyLoop();
  renderToolbar();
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
    renderToolbar();
    invalidate();
  }
}
$("#loop").onclick = () => toggleLoop();
function toggleLoop() {
  if (st.loop.e <= st.loop.s) { const b = model.ticksPerBar(); const s = Math.floor(st.stopTick / b) * b; st.loop = { on: true, s, e: s + 4 * b }; }
  else st.loop.on = !st.loop.on;
  applyLoop();
  renderToolbar();
}
$("#position").onclick = () => { st.clock = st.clock === "bars" ? "time" : "bars"; invalidate(false); };
$<HTMLSelectElement>("#snap").onchange = (e) => { st.snap = (e.target as HTMLSelectElement).value; };
$("#bpm").addEventListener("change", (e) => {
  const input = e.target as HTMLInputElement;
  const v = Number(input.value);
  if (!canEdit() || !(v >= 20 && v <= 999)) { input.value = model.bpm().toFixed(2); return; }
  // PUX-72: audio does not stretch in R1.
  if (model.clips().length && !confirm("Audio clips won't stretch to the new tempo. Change anyway?")) { input.value = model.bpm().toFixed(2); return; }
  model.setTempo(v);
});
$("#sidebar-toggle").onclick = () => { document.body.classList.toggle("no-sidebar"); queueMicrotask(resize); };
$("#mixer-toggle").onclick = () => { st.mixer = !st.mixer; invalidate(); };
$("#fx-toggle").onclick = () => { st.fx = !(st.fx && !st.mixer); st.mixer = false; invalidate(); };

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

// ---------- Header input ----------

$("#header-rows").addEventListener("click", (ev) => {
  const t = ev.target as HTMLElement;
  const b = t.closest("button");
  if (b?.dataset.fold) { const id = b.dataset.fold; st.folded.has(id) ? st.folded.delete(id) : st.folded.add(id); invalidate(); return; }
  if (b?.dataset.mute && canEdit()) { const tr = model.tracks().find((x) => x.id === b.dataset.mute); if (tr) model.setTrack(tr.id, { mute: !tr.mute }); return; }
  if (b?.dataset.solo) { toggleSolo(b.dataset.solo); return; }
  if (b?.dataset.arm && !rec.on) { st.armed = st.armed === b.dataset.arm ? null : b.dataset.arm; invalidate(); return; }
  if (b?.dataset.audition) { toggleAudition(b.dataset.audition); return; }
  if (b?.dataset.fxopen) { st.selectedTrack = b.dataset.fxopen; st.fx = true; st.mixer = false; invalidate(); return; }
  const th = t.closest<HTMLElement>(".th[data-track]");
  if (th) { st.selectedTrack = th.dataset.track!; invalidate(); }
});
$("#bottom").addEventListener("click", (ev) => {
  if (st.fx && !st.mixer && fxPanel.onClick(ev)) { invalidate(); return; }
  const b = (ev.target as HTMLElement).closest("button");
  if (!b) return;
  if (b.dataset.audition) toggleAudition(b.dataset.audition);
  if (b.dataset.use) { const [track, sec, lane] = b.dataset.use.split("|"); model.chooseTake(track, sec, lane); }
  if (b.dataset.mute && canEdit()) { const tr = model.tracks().find((x) => x.id === b.dataset.mute); if (tr) model.setTrack(tr.id, { mute: !tr.mute }); }
  if (b.dataset.solo) toggleSolo(b.dataset.solo);
});
$("#bottom").addEventListener("input", (ev) => { if (st.fx && fxPanel.onInput(ev)) renderBottom(); });
$("#bottom").addEventListener("keydown", (ev) => { if (st.fx) { ev.stopPropagation(); fxPanel.onKey(ev); invalidate(false); renderBottom(); } });
$("#bottom").addEventListener("pointerdown", (ev) => { if ((ev.target as HTMLElement).dataset.fxParam) fxPanel.setDragging(true); });
addEventListener("pointerup", () => { fxPanel.setDragging(false); if (st.fx) renderBottom(); });
$("#bottom").addEventListener("change", (ev) => {
  const i = ev.target as HTMLInputElement;
  if (i.id === "clip-gain") {
    const id = st.selection[0]?.split("@")[0];
    const v = Number(i.value);
    if (id && v >= -70 && v <= 24) model.setClip(id, { gainDb: v }); // PUX-70
  }
});
function toggleSolo(id: string) { st.solo.has(id) ? st.solo.delete(id) : st.solo.add(id); invalidate(); }
function toggleAudition(key: string) {
  const [track, lane] = key.split("/");
  st.audition = st.audition?.track === track && st.audition.lane === lane ? null : { track, lane };
  invalidate();
  if (st.audition && !engine.playing()) play();
}
$("#header-rows").addEventListener("dblclick", (ev) => {
  const n = (ev.target as HTMLElement).closest<HTMLElement>("[data-rename]");
  if (n && canEdit()) {
    const id = n.dataset.rename!;
    const input = document.createElement("input");
    input.value = n.textContent ?? "";
    n.replaceChildren(input);
    input.focus();
    input.select();
    headerDrag = true; // hold header re-renders while typing
    const done = (save: boolean) => {
      headerDrag = false;
      if (save && input.value.trim()) model.setTrack(id, { name: input.value.trim().slice(0, 64) });
      invalidate();
    };
    input.onkeydown = (e) => { e.stopPropagation(); if (e.key === "Enter") done(true); if (e.key === "Escape") done(false); };
    input.onblur = () => done(true);
  }
  const vol = (ev.target as HTMLElement).closest<HTMLElement>("[data-vol]");
  if (vol && canEdit()) setVolume(vol.dataset.vol!, 0, true); // double-click resets to 0 dB (PUX-120)
  const pan = (ev.target as HTMLElement).closest<HTMLElement>("[data-pan]");
  if (pan && canEdit()) model.setTrack(pan.dataset.pan!, { pan: 0 });
});

function setVolume(id: string, db: number, commit: boolean) {
  if (commit) {
    st.liveVol.delete(id);
    if (id === "master") model.setMasterVolume(db);
    else model.setTrack(id, { volumeDb: Math.round(db * 10) / 10 });
  } else {
    st.liveVol.set(id, db);
    dirtyEngine = true;
    invalidate(false);
  }
}

// Volume and pan drags: heard live, written once on release (CD-31, ENG-113).
function dragControl(ev: PointerEvent) {
  const t = ev.target as HTMLElement;
  const vol = t.closest<HTMLElement>("[data-vol]");
  const vf = t.closest<HTMLElement>("[data-vfader]");
  const pan = t.closest<HTMLElement>("[data-pan]");
  const el = vol ?? vf ?? pan;
  if (!el || !canEdit() || ev.button !== 0) return;
  ev.preventDefault();
  const id = (vol?.dataset.vol ?? vf?.dataset.vfader ?? pan?.dataset.pan)!;
  const track = model.tracks().find((x) => x.id === id);
  const startPan = st.livePan.get(id) ?? track?.pan ?? 0;
  const y0 = ev.clientY;
  headerDrag = true;
  el.setPointerCapture(ev.pointerId);
  const move = (e: PointerEvent) => {
    if (pan) {
      const v = Math.max(-1, Math.min(1, startPan + (y0 - e.clientY) / (e.shiftKey ? 400 : 100)));
      st.livePan.set(id, v);
      pan.innerHTML = knob(v);
      (pan.nextElementSibling as HTMLElement).textContent = fmtPan(v);
      dirtyEngine = true;
      invalidate(false);
      return;
    }
    const r = el.getBoundingClientRect();
    const pos = vol ? (e.clientX - r.left) / r.width : 1 - (e.clientY - r.top) / r.height;
    const db = posToDb(Math.max(0, Math.min(1, pos)));
    const k = el.querySelector<HTMLElement>(".k")!;
    if (vol) k.style.left = `${dbToPos(db) * 100}%`; else k.style.top = `${(1 - dbToPos(db)) * 100}%`;
    const label = vol ? (el.nextElementSibling as HTMLElement) : el.parentElement!.parentElement!.querySelector<HTMLElement>(".db")!;
    label.textContent = fmtDb(db);
    setVolume(id, db, false);
  };
  const up = () => {
    el.removeEventListener("pointermove", move);
    el.removeEventListener("pointerup", up);
    headerDrag = false;
    if (pan) {
      const v = st.livePan.get(id);
      st.livePan.delete(id);
      if (v !== undefined) model.setTrack(id, { pan: Math.round(v * 100) / 100 });
    } else {
      const db = st.liveVol.get(id);
      if (db !== undefined) setVolume(id, db, true);
    }
    invalidate();
  };
  el.addEventListener("pointermove", move);
  el.addEventListener("pointerup", up);
  move(ev);
}
$("#header-rows").addEventListener("pointerdown", dragControl);
$("#bottom").addEventListener("pointerdown", dragControl);

// ---------- Keyboard (PUX section 14) ----------

addEventListener("keydown", (ev) => {
  const target = ev.target as HTMLElement;
  if (target.tagName === "INPUT" || target.tagName === "SELECT") return;
  const cmd = ev.metaKey || ev.ctrlKey;
  const k = ev.key.toLowerCase();
  const ids = st.selection.filter((s) => !s.includes("@"));
  if (ev.key === " ") { ev.preventDefault(); if (rec.on) void stopRecording(); else togglePlay(); return; }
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
  const sel = $<HTMLSelectElement>("#snap");
  if (st.snap === "off") st.snap = lastSnap; else { lastSnap = st.snap; st.snap = "off"; }
  sel.value = st.snap;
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
  openExport({ model, media, engine, user: sync.user, project: (model.meta.get("name") as string) || $("#project-name").textContent || "Project" });
}
$("#export").onclick = exportDialog;

$("#import").onclick = () => $<HTMLInputElement>("#file").click();
$<HTMLInputElement>("#file").onchange = (e) => {
  const input = e.target as HTMLInputElement;
  importAt(Array.from(input.files ?? []), null, 0);
  input.value = "";
};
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
$("#audio-list").addEventListener("dragstart", (ev) => {
  const f = (ev.target as HTMLElement).closest<HTMLElement>("[data-blob]");
  if (f) ev.dataTransfer?.setData("application/x-daw-blob", f.dataset.blob!);
});
$("#add-track").onclick = () => { if (canEdit()) model.addTrack(`Audio ${model.tracks().length + 1}`); };

// ---------- Demo song: synthesized stems every client can rebuild ----------

$("#demo").onclick = () => {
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
};

// ---------- Plug-ins (DAW Bridge) ----------

const fxPanel = createPluginPanel({
  bridge, model, canEdit, toast,
  track: () => model.tracks().find((t) => t.id === st.selectedTrack) ?? null,
  user: () => sync.user,
});
bridge.onState = (track, key, plugin, data) => fxPanel.saveState(track, key, plugin, data);
let lastBridge = "";
bridge.onChange = () => {
  // Chains switching on or off change what the engine plays; the rest is panel and header text.
  const now = `${bridge.state}|${[...bridge.chains.values()].map((c) => c.slots.map((s) => s.status).join()).join()}`;
  if (now !== lastBridge) { lastBridge = now; dirtyEngine = true; renderHeaders(); bridge.sync(model, project, $("#project-name").textContent ?? ""); }
  if (st.fx && !st.mixer) renderBottom();
  invalidate(false);
};
// A browser paired before reconnects by itself; the first time is the user's click.
if (localStorage.getItem("daw.bridge") && model.tracks().some((t) => t.fx.length)) void bridge.connect();

// ---------- Layout ----------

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
  project, relayUrl, sync, model, version, canvasEl, timeline, fmtPos,
  rows: () => rows,
  hit: (x, y) => {
    const hh = canvas.hit(scene, view(), x, y);
    if (hh.area !== "lane") return { tick: hh.tick, trackId: null, clipId: null };
    const row = hh.row !== null ? rows[hh.row] : null;
    return { tick: hh.tick, trackId: row && row.kind !== "master" ? row.trackId : null, clipId: hh.clip?.editable ? hh.clip.clipId : null };
  },
  reveal: (tick) => { st.scrollTick = Math.max(0, tick - (size.w * 0.25) / st.pxPerTick); locate(tick); },
  invalidate: () => invalidate(),
});
invalidate();
sync.connect();
