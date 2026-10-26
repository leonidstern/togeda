// Live sync page (collab-data.md sections 2, 5, 6, 7): co-edit clips with
// visible cursors. The sync client (./client.ts) keeps the Loro doc in
// IndexedDB and in step with the relay.
// Dev: sync.html?dev_user=anna (relay without SUPABASE_URL). Otherwise the
// Supabase session's access token signs the connection in.

import { LoroMap } from "loro-crdt/web";
import { openProject } from "./client";
import "./sync.css";

const params = new URLSearchParams(location.search);
// The dev project from db/seeds/dev.sql.
const project = params.get("project") ?? "00000000-0000-4000-8000-00000000da00";
const devUser = params.get("dev_user");
const relayUrl = params.get("relay") ?? (import.meta.env.VITE_RELAY_URL as string | undefined) ?? "ws://localhost:8080/v1";

const PPQ = 960;
const PX_PER_BEAT = 28;
const TICKS_PER_PX = PPQ / PX_PER_BEAT;
const ROW_H = 64;
const PALETTE = ["#e5484d", "#f76b15", "#ffc53d", "#46a758", "#12a594", "#00a2c7",
  "#3e63dd", "#8e4ec6", "#d6409f", "#978365", "#6e56cf", "#29a383"];

type Span = { t: string; s: number; o: number; n: number };
type Presence = {
  user: string; colorIdx: number; area: "arr";
  cursor: [number, string] | null; sel: string[]; drag: { target: string; value: Span } | null;
};

const sync = await openProject<Presence>({ project, relayUrl, devUser }, { area: "arr", cursor: null, sel: [], drag: null });
const { doc, me, user, undo, presence, loadMs, setPresence } = sync;

// ---------- Model helpers (CD-8 to CD-11) ----------

const tree = doc.getTree("structure");
const clips = doc.getMap("clips");

function bpm(): number { return (doc.getMap("meta").get("bpm") as number) ?? 120; }
function rate(): number { return (doc.getMap("meta").get("rate") as number) ?? 48000; }
function framesToTicks(n: number): number { return Math.round((n / rate()) * (bpm() / 60) * PPQ); }
function ticksToFrames(t: number): number { return Math.round((t / PPQ) * (60 / bpm()) * rate()); }

function tracks(): { id: string; name: string; color: number }[] {
  return tree.roots()
    .filter((n) => n.data.get("kind") === "audio" && !n.data.get("deleted"))
    .map((n) => ({ id: n.id, name: n.data.get("name") as string, color: n.data.get("color") as number }));
}
function clip(id: string): LoroMap | undefined { return clips.get(id) as LoroMap | undefined; }
function newId(): string {
  const b = crypto.getRandomValues(new Uint8Array(12));
  return btoa(String.fromCharCode(...b)).replace(/\+/g, "-").replace(/\//g, "_");
}
function maxCt(track: string): number {
  let m = 0;
  for (const id of clips.keys()) {
    const c = clip(id);
    if ((c?.get("span") as Span | undefined)?.t === track) m = Math.max(m, (c!.get("ct") as number) ?? 0);
  }
  return m;
}

function addClip(track: string, startTick: number): string {
  const id = newId();
  const c = clips.setContainer(id, new LoroMap());
  c.set("kind", "audio");
  c.set("span", { t: track, s: startTick, o: 0, n: ticksToFrames(4 * PPQ) } satisfies Span);
  c.set("name", `Take ${clips.size}`);
  c.set("color", Math.floor(Math.random() * 32));
  c.set("ct", Math.max(Date.now(), maxCt(track) + 1)); // CD-28
  c.set("deleted", null);
  doc.commit();
  return id;
}
function setSpan(id: string, span: Span) { clip(id)?.set("span", span); doc.commit(); }
function softDelete(ids: string[]) {
  for (const id of ids) clip(id)?.set("deleted", { by: user, at: Date.now() });
  doc.commit();
}

sync.onChange(() => draw());

// ---------- UI ----------

const $ = (s: string) => document.querySelector(s) as HTMLElement;
const lanes = $("#lanes");
const statusEl = $("#status");
$("#who").textContent = `${user} · ${project}`;
let selection: string[] = [];
let drag: { id: string; mode: "move" | "trim"; x0: number; y0: number; span: Span; preview: Span } | null = null;

const canEdit = () => sync.canEdit();
let rafPending = false;
function render() {
  if (rafPending) return;
  rafPending = true;
  requestAnimationFrame(() => { rafPending = false; draw(); });
}

function draw() {
  statusEl.textContent = sync.statusText();
  statusEl.dataset.state = sync.statusState() === "saved" ? "saved" : sync.net();
  const ts = tracks();
  const rowOf = new Map(ts.map((t, i) => [t.id, i]));
  const others = Object.entries(presence.getAllStates()).filter(([k, v]) => k !== me && v) as [string, Presence][];
  const html: string[] = [];
  const dragging = drag;
  ts.forEach((t, i) => html.push(`<div class="lane" data-track="${t.id}" style="top:${i * ROW_H}px"><span class="tname">${t.name}</span></div>`));
  const list = clips.keys().map((id) => ({ id, c: clip(id)! }))
    .filter(({ c }) => !c.get("deleted"))
    .sort((a, b) => ((a.c.get("ct") as number) - (b.c.get("ct") as number)) || (a.id < b.id ? -1 : 1));
  for (const { id, c } of list) {
    const span = dragging && dragging.id === id ? dragging.preview : (c.get("span") as Span);
    const row = rowOf.get(span.t);
    if (row === undefined) continue; // CD-37: clip on an unknown or deleted track stays hidden
    const by = others.find(([, p]) => p.sel?.includes(id));
    const ring = selection.includes(id) ? `box-shadow:0 0 0 2px ${PALETTE[sync.colorIdx()]}` : by ? `box-shadow:0 0 0 2px ${PALETTE[by[1].colorIdx]}` : "";
    html.push(`<div class="clip" data-id="${id}" style="left:${span.s / TICKS_PER_PX}px;top:${row * ROW_H + 6}px;width:${framesToTicks(span.n) / TICKS_PER_PX}px;background:hsl(${(c.get("color") as number) * 11},55%,55%);${ring}">${c.get("name")}<i class="edge"></i></div>`);
  }
  for (const [key, p] of others) {
    if (p.drag) {
      const row = rowOf.get(p.drag.value.t);
      if (row !== undefined) html.push(`<div class="ghost" style="left:${p.drag.value.s / TICKS_PER_PX}px;top:${row * ROW_H + 6}px;width:${framesToTicks(p.drag.value.n) / TICKS_PER_PX}px;border-color:${PALETTE[p.colorIdx]}"></div>`);
    }
    if (p.cursor) {
      const row = rowOf.get(p.cursor[1]);
      if (row !== undefined) html.push(`<div class="cursor" data-user="${p.user}" data-key="${key}" style="left:${p.cursor[0] / TICKS_PER_PX}px;top:${row * ROW_H + ROW_H / 2}px;--c:${PALETTE[p.colorIdx]}"><b>${p.user}</b></div>`);
    }
  }
  lanes.style.height = `${ts.length * ROW_H}px`;
  lanes.innerHTML = html.join("");
  $("#people").innerHTML = [[me, { ...sync.local(), colorIdx: sync.colorIdx() }] as [string, Presence], ...others]
    .map(([, p]) => `<span class="dot" style="background:${PALETTE[p.colorIdx]}">${p.user[0]?.toUpperCase()}</span>`).join("");
}

function at(ev: PointerEvent | MouseEvent): { tick: number; track: string | null } {
  const r = lanes.getBoundingClientRect();
  const ts = tracks();
  const row = Math.floor((ev.clientY - r.top) / ROW_H);
  return { tick: Math.max(0, Math.round((ev.clientX - r.left) * TICKS_PER_PX)), track: ts[row]?.id ?? null };
}
const snap = (t: number) => Math.max(0, Math.round(t / PPQ) * PPQ);

lanes.addEventListener("pointermove", (ev) => {
  const p = at(ev);
  if (p.track) setPresence({ cursor: [p.tick, p.track] });
  if (!drag) return;
  const d = drag;
  const dTicks = (ev.clientX - d.x0) * TICKS_PER_PX;
  if (d.mode === "move") {
    d.preview = { ...d.span, s: snap(d.span.s + dTicks), t: p.track ?? d.span.t };
  } else {
    const len = Math.max(PPQ, snap(framesToTicks(d.span.n) + dTicks));
    d.preview = { ...d.span, n: ticksToFrames(len) };
  }
  setPresence({ drag: { target: d.id, value: d.preview } });
  render();
});
lanes.addEventListener("pointerleave", () => setPresence({ cursor: null }));
lanes.addEventListener("pointerdown", (ev) => {
  const el = (ev.target as HTMLElement).closest(".clip") as HTMLElement | null;
  if (el && !canEdit()) return;
  if (!el) { selection = []; setPresence({ sel: [] }); render(); return; }
  const id = el.dataset.id!;
  const span = clip(id)!.get("span") as Span;
  drag = { id, mode: (ev.target as HTMLElement).classList.contains("edge") ? "trim" : "move", x0: ev.clientX, y0: ev.clientY, span, preview: span };
  selection = [id];
  setPresence({ sel: selection });
  lanes.setPointerCapture(ev.pointerId);
});
lanes.addEventListener("pointerup", () => {
  if (!drag) return;
  const { id, span, preview } = drag;
  drag = null;
  setPresence({ drag: null });
  if (JSON.stringify(span) !== JSON.stringify(preview)) setSpan(id, preview); // one gesture, one commit (CD-39)
  render();
});
lanes.addEventListener("dblclick", (ev) => {
  if (!canEdit() || (ev.target as HTMLElement).closest(".clip")) return;
  const p = at(ev);
  if (p.track) { selection = [addClip(p.track, snap(p.tick))]; setPresence({ sel: selection }); }
});
addEventListener("keydown", (ev) => {
  if (!canEdit()) return;
  if ((ev.key === "Delete" || ev.key === "Backspace") && selection.length) { softDelete(selection); selection = []; setPresence({ sel: [] }); }
  if ((ev.metaKey || ev.ctrlKey) && ev.key.toLowerCase() === "z") { ev.shiftKey ? undo.redo() : undo.undo(); ev.preventDefault(); }
});

// Test and debugging hook.
(window as any).__daw = {
  doc, me, loadMs, addClip, setSpan, softDelete, tracks, undo,
  status: () => ({ text: sync.statusText(), net: sync.net(), unacked: sync.unacked(), joined: sync.joined() }),
  clips: () => Object.fromEntries(clips.keys().map((id) => [id, clip(id)!.toJSON()])),
  cursors: () => Object.fromEntries(Object.entries(presence.getAllStates()).filter(([k]) => k !== me).map(([, p]) => [(p as Presence).user, (p as Presence).cursor])),
};

draw();
sync.connect();
