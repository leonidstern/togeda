// Live sync page (collab-data.md sections 2, 5, 6, 7): co-edit clips with
// visible cursors. Loro doc on the main thread, IndexedDB first, then the
// relay. Wire frames are described in services/relay/src/proto.rs.
// Dev: sync.html?dev_user=anna (relay without SUPABASE_URL). Otherwise the
// Supabase session's access token signs the connection in.

import { EphemeralStore, LoroDoc, LoroMap, UndoManager, VersionVector } from "loro-crdt/web";
import init from "loro-crdt/web/loro_wasm.js";
import wasmUrl from "loro-crdt/web/loro_wasm_bg.wasm?url";
import { createClient } from "@supabase/supabase-js";
import "./sync.css";

const params = new URLSearchParams(location.search);
// The dev project from db/seeds/dev.sql.
const project = params.get("project") ?? "00000000-0000-4000-8000-00000000da00";
const devUser = params.get("dev_user");
const relayUrl = params.get("relay") ?? (import.meta.env.VITE_RELAY_URL as string | undefined) ?? "ws://localhost:8080/v1";
const supabaseUrl = import.meta.env.VITE_SUPABASE_URL as string | undefined;
const supabaseKey = import.meta.env.VITE_SUPABASE_ANON_KEY as string | undefined;

async function signIn(): Promise<{ token: string; user: string }> {
  if (devUser || !supabaseUrl || !supabaseKey) return { token: "", user: devUser ?? "guest" };
  const { data } = await createClient(supabaseUrl, supabaseKey).auth.getSession();
  return { token: data.session?.access_token ?? "", user: data.session?.user.email ?? "guest" };
}
const { token, user } = await signIn();

const JOIN = 1, JOINED = 2, UPDATE = 3, ACK = 4, REJECT = 5, PRESENCE = 6;
const R_MISSING_DEPS = 2, R_UNAUTHORIZED = 5;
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

// ---------- IndexedDB (CD-61, CD-62) ----------

function req<T>(r: IDBRequest<T>): Promise<T> {
  return new Promise((ok, err) => { r.onsuccess = () => ok(r.result); r.onerror = () => err(r.error); });
}
function done(tx: IDBTransaction): Promise<void> {
  return new Promise((ok, err) => { tx.oncomplete = () => ok(); tx.onerror = () => err(tx.error); tx.onabort = () => err(tx.error); });
}
type LogEntry = { u: Uint8Array; own: number | null }; // own: own counter end, for own commits
type Meta = { peer: string; ackedOwn: number; pendingEnds: number[] };

const idb: IDBDatabase = await new Promise((ok, err) => {
  const r = indexedDB.open(`daw-${project}`, 1);
  r.onupgradeneeded = () => { r.result.createObjectStore("kv"); r.result.createObjectStore("log", { autoIncrement: true }); };
  r.onsuccess = () => ok(r.result);
  r.onerror = () => err(r.error);
});

// ---------- Doc load ----------

await init({ module_or_path: wasmUrl });
const doc = new LoroDoc();
const t0 = performance.now();
let meta: Meta | undefined;
let logCount = 0;
{
  const tx = idb.transaction(["kv", "log"]);
  meta = await req(tx.objectStore("kv").get("meta"));
  const snap: Uint8Array | undefined = await req(tx.objectStore("kv").get("snap"));
  const log: LogEntry[] = await req(tx.objectStore("log").getAll());
  const blobs = [...(snap ? [snap] : []), ...log.map((e) => e.u)];
  if (blobs.length) doc.importBatch(blobs);
  logCount = log.length;
  if (meta) for (const e of log) if (e.own !== null) meta.pendingEnds.push(e.own);
}
if (!meta) {
  // CD-55: a fresh peer per (user, project, browser profile), kept with the doc.
  const r = new BigUint64Array(1);
  crypto.getRandomValues(r);
  meta = { peer: r[0].toString(), ackedOwn: 0, pendingEnds: [] };
  await done(putMeta(idb.transaction("kv", "readwrite")));
}
doc.setPeerId(BigInt(meta.peer));
const me = meta.peer as `${number}`;
const loadMs = performance.now() - t0;

function putMeta(tx: IDBTransaction): IDBTransaction {
  meta!.pendingEnds = meta!.pendingEnds.filter((e) => e > meta!.ackedOwn);
  tx.objectStore("kv").put({ ...meta }, "meta");
  return tx;
}

// One write queue keeps IndexedDB order equal to commit order.
let writeChain: Promise<void> = Promise.resolve();
function persist(u: Uint8Array, own: number | null): Promise<void> {
  writeChain = writeChain.then(async () => {
    logCount++;
    if (logCount > 500) {
      const tx = idb.transaction(["kv", "log"], "readwrite");
      tx.objectStore("kv").put(doc.export({ mode: "snapshot" }), "snap");
      tx.objectStore("log").clear();
      putMeta(tx);
      logCount = 0;
      await done(tx);
    } else {
      const tx = idb.transaction("log", "readwrite");
      tx.objectStore("log").add({ u, own } satisfies LogEntry);
      await done(tx);
    }
  });
  return writeChain;
}

// ---------- Model helpers (CD-8 to CD-11) ----------

const tree = doc.getTree("structure");
const clips = doc.getMap("clips");
const undo = new UndoManager(doc, { maxUndoSteps: 200, mergeInterval: 0 });

function ownCounter(): number { return doc.oplogVersion().get(me) ?? 0; }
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

// ---------- Presence (CD-44 to CD-48) ----------

const presence = new EphemeralStore<Record<string, Presence>>(30_000);
let colorIdx = 0;
let local: Presence = { user, colorIdx, area: "arr", cursor: null, sel: [], drag: null };
let presenceTimer: number | null = null;
let lastPresence = 0;
function setPresence(p: Partial<Presence>) {
  local = { ...local, ...p };
  if (presenceTimer !== null) return;
  const wait = Math.max(0, 33 - (performance.now() - lastPresence)); // at most 30 per second
  presenceTimer = window.setTimeout(() => {
    presenceTimer = null;
    lastPresence = performance.now();
    presence.set(me, local);
  }, wait);
}
setInterval(() => presence.set(me, local), 10_000); // heartbeat
presence.subscribeLocalUpdates((bytes) => send(PRESENCE, 0, bytes));
presence.subscribe(() => render());

// ---------- Network (CD-50 to CD-56, CD-65) ----------

let ws: WebSocket | null = null;
let joined = false;
let netState: "connecting" | "online" | "offline" = "connecting";
let seq = 0;
const inflight = new Map<number, number>(); // seq → own counter end
let attempt = 0;
let retryTimer: number | null = null;
let syncProblem = "";
let canEdit = true;

function frame(kind: number, s: number, body: Uint8Array): Uint8Array {
  const out = new Uint8Array(new ArrayBuffer(5 + body.length));
  out[0] = kind;
  new DataView(out.buffer).setUint32(1, s);
  out.set(body, 5);
  return out;
}
function send(kind: number, s: number, body: Uint8Array) {
  if (ws && joined && ws.readyState === WebSocket.OPEN) ws.send(frame(kind, s, body));
}
function sendOwn(bytes: Uint8Array) {
  if (!joined || bytes.length === 0) return;
  seq++;
  inflight.set(seq, ownCounter());
  send(UPDATE, seq, bytes);
}

function connect() {
  if (retryTimer !== null) { clearTimeout(retryTimer); retryTimer = null; }
  if (ws || !navigator.onLine) { if (!navigator.onLine) netState = "offline"; render(); return; }
  netState = "connecting";
  const dev = devUser ? `&dev_user=${encodeURIComponent(devUser)}` : "";
  const sock = new WebSocket(`${relayUrl}?project=${encodeURIComponent(project)}&key=${me}${dev}`);
  sock.binaryType = "arraybuffer";
  ws = sock;
  sock.onopen = () => {
    const t = new TextEncoder().encode(token);
    const vv = doc.oplogVersion().encode();
    const body = new Uint8Array(2 + t.length + vv.length);
    new DataView(body.buffer).setUint16(0, t.length);
    body.set(t, 2);
    body.set(vv, 2 + t.length);
    sock.send(frame(JOIN, 0, body));
  };
  sock.onmessage = (ev) => onFrame(new Uint8Array(ev.data as ArrayBuffer));
  sock.onclose = () => {
    if (ws !== sock) return;
    ws = null; joined = false; inflight.clear();
    netState = navigator.onLine ? "connecting" : "offline";
    render();
    if (navigator.onLine) {
      const base = [1, 2, 4, 8, 16, 30][Math.min(attempt++, 5)] * 1000;
      retryTimer = window.setTimeout(connect, base * (0.8 + Math.random() * 0.4));
    }
  };
}
addEventListener("online", connect);
addEventListener("offline", () => { netState = "offline"; ws?.close(); render(); });
addEventListener("focus", () => { if (!ws) connect(); });

async function onFrame(f: Uint8Array) {
  const kind = f[0];
  const s = new DataView(f.buffer, f.byteOffset).getUint32(1);
  const body = f.subarray(5);
  if (kind === JOINED) {
    const dv = new DataView(body.buffer, body.byteOffset);
    canEdit = body[0] <= 1; // owner or editor
    colorIdx = dv.getUint32(1);
    const vvLen = dv.getUint32(5);
    const serverVV = VersionVector.decode(body.slice(9, 9 + vvLen));
    const missing = body.slice(9 + vvLen);
    if (missing.length) { doc.import(missing); persist(missing, null); }
    // Everything the server has of mine is durable there.
    meta!.ackedOwn = Math.max(meta!.ackedOwn, serverVV.get(me) ?? 0);
    await writeChain; // nothing goes out before it is on disk (CD-1)
    joined = true; attempt = 0; netState = "online"; syncProblem = "";
    local.colorIdx = colorIdx;
    presence.set(me, local);
    sendOwn(doc.export({ mode: "update", from: serverVV }));
    putMeta(idb.transaction("kv", "readwrite"));
    render();
  } else if (kind === UPDATE) {
    doc.import(body);
    persist(body.slice(), null);
  } else if (kind === ACK) {
    const end = inflight.get(s);
    inflight.delete(s);
    if (end !== undefined && end > meta!.ackedOwn) { meta!.ackedOwn = end; putMeta(idb.transaction("kv", "readwrite")); }
    render();
  } else if (kind === REJECT) {
    const reason = body[0];
    inflight.delete(s);
    if (reason === R_UNAUTHORIZED) { syncProblem = "No access to this project"; attempt = 5; render(); }
    else if (reason === R_MISSING_DEPS) sendOwn(doc.export({ mode: "update", from: VersionVector.decode(body.slice(1)) }));
    else { syncProblem = `Sync problem (${reason})`; render(); }
  } else if (kind === PRESENCE) {
    presence.apply(body);
  }
}

doc.subscribeLocalUpdates((bytes) => {
  const end = ownCounter();
  meta!.pendingEnds.push(end);
  const copy = bytes.slice();
  persist(copy, end).then(() => sendOwn(copy));
  render();
});
doc.subscribe(() => render());

// ---------- UI ----------

const $ = (s: string) => document.querySelector(s) as HTMLElement;
const lanes = $("#lanes");
const statusEl = $("#status");
$("#who").textContent = `${user} · ${project}`;
let selection: string[] = [];
let drag: { id: string; mode: "move" | "trim"; x0: number; y0: number; span: Span; preview: Span } | null = null;

function unacked(): number { return meta!.pendingEnds.filter((e) => e > meta!.ackedOwn).length; }
function statusText(): string {
  const n = unacked();
  if (syncProblem) return syncProblem;
  if (n > 0) return `${n} change${n === 1 ? "" : "s"} only on this device${netState === "online" ? " · Saving…" : ""}`;
  if (netState === "online") return canEdit ? "Saved" : "View only";
  return netState === "offline" ? "Offline" : "Connecting…";
}

let rafPending = false;
function render() {
  if (rafPending) return;
  rafPending = true;
  requestAnimationFrame(() => { rafPending = false; draw(); });
}

function draw() {
  statusEl.textContent = statusText();
  statusEl.dataset.state = unacked() === 0 && netState === "online" ? "saved" : netState;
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
    const ring = selection.includes(id) ? `box-shadow:0 0 0 2px ${PALETTE[colorIdx]}` : by ? `box-shadow:0 0 0 2px ${PALETTE[by[1].colorIdx]}` : "";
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
  $("#people").innerHTML = [[me, { ...local, colorIdx }] as [string, Presence], ...others]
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
  if (el && !canEdit) return;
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
  if (!canEdit || (ev.target as HTMLElement).closest(".clip")) return;
  const p = at(ev);
  if (p.track) { selection = [addClip(p.track, snap(p.tick))]; setPresence({ sel: selection }); }
});
addEventListener("keydown", (ev) => {
  if (!canEdit) return;
  if ((ev.key === "Delete" || ev.key === "Backspace") && selection.length) { softDelete(selection); selection = []; setPresence({ sel: [] }); }
  if ((ev.metaKey || ev.ctrlKey) && ev.key.toLowerCase() === "z") { ev.shiftKey ? undo.redo() : undo.undo(); ev.preventDefault(); }
});

// Test and debugging hook.
(window as any).__daw = {
  doc, me, loadMs, addClip, setSpan, softDelete, tracks, undo,
  status: () => ({ text: statusText(), net: netState, unacked: unacked(), joined }),
  clips: () => Object.fromEntries(clips.keys().map((id) => [id, clip(id)!.toJSON()])),
  cursors: () => Object.fromEntries(Object.entries(presence.getAllStates()).filter(([k]) => k !== me).map(([, p]) => [(p as Presence).user, (p as Presence).cursor])),
};

draw();
connect();
