// The Togeda window's media, made in the app (Leo 2026-11-30, "so can all be native instead and remove
// webassembly?", picks 1 and 2): the requests the media worker (./worker.ts) answered with media.wasm go to the
// app (bridge core/MediaStore.h) over a WebSocket of their own, so the window loads no WebAssembly and a long
// read never holds up the window's other messages to the app.
//
// A request's bytes go first as binary frames [u32 id][u32 0] + bytes, then the request as text; the answer's
// bytes come first the same way, then {t: "media", id, result | error}.
import type { Meta, PcmResult, RequestBody } from "./protocol";

const CHUNK = 4 << 20;
const BEHIND = 16 << 20; // bytes the socket may hold unsent before the next piece waits

type Call = { ok(v: unknown): void; err(e: Error): void; parts: Uint8Array[]; op: string };

export class AppMedia {
  private ws: WebSocket | null = null;
  private opening: Promise<WebSocket> | null = null;
  private nextId = 1;
  private calls = new Map<number, Call>();

  /** `key`: the app's media key and where it listens (BridgeClient.mediaKey); null when it has none. */
  constructor(private key: () => Promise<{ url: string; key: string } | null>) {}

  private open(): Promise<WebSocket> {
    if (this.ws && this.ws.readyState === WebSocket.OPEN) return Promise.resolve(this.ws);
    this.opening ??= (async () => {
      const k = await this.key();
      if (!k) throw new Error("The Togeda app isn't ready to keep this project's audio yet.");
      return await new Promise<WebSocket>((ok, fail) => {
        const ws = new WebSocket(k.url);
        ws.binaryType = "arraybuffer";
        let ready = false;
        ws.onmessage = (e) => {
          if (typeof e.data !== "string") return this.bytes(new Uint8Array(e.data as ArrayBuffer));
          const m = JSON.parse(e.data) as { t: string; id?: number; result?: unknown; error?: string; code?: string };
          if (!ready) {
            if (m.t === "hello") ws.send(JSON.stringify({ t: "mediaAuth", key: k.key }));
            else if (m.t === "mediaReady") { ready = true; this.ws = ws; ok(ws); }
            else if (m.t === "error") { ws.close(); fail(new Error("The Togeda app didn't let the window's media in.")); }
            return;
          }
          if (m.t === "media" && m.id !== undefined) this.answer(m.id, m);
        };
        ws.onclose = () => {
          if (!ready) fail(new Error("The Togeda app closed the media connection."));
          if (this.ws === ws) this.ws = null;
          for (const c of this.calls.values()) c.err(new Error("The Togeda app closed the connection."));
          this.calls.clear();
        };
      });
    })().finally(() => { this.opening = null; });
    return this.opening;
  }

  private bytes(b: Uint8Array) {
    if (b.length < 8) return;
    const id = new DataView(b.buffer, b.byteOffset, 8).getUint32(0, true);
    this.calls.get(id)?.parts.push(b.subarray(8));
  }

  private answer(id: number, m: { result?: unknown; error?: string }) {
    const c = this.calls.get(id);
    if (!c) return;
    this.calls.delete(id);
    if (m.error !== undefined) return c.err(new Error(m.error));
    const r = m.result as Record<string, unknown> | null;
    const joined = () => {
      const n = c.parts.reduce((s, p) => s + p.length, 0);
      if (c.parts.length === 1 && c.parts[0].byteOffset % 4 === 0) return c.parts[0];
      const all = new Uint8Array(n);
      let at = 0;
      for (const p of c.parts) { all.set(p, at); at += p.length; }
      return all;
    };
    if (r && typeof r === "object" && r.bytes === true) {
      const b = joined();
      if (c.op === "pcm") {
        const ch = r.channels as number, frames = r.frames as number;
        const f = new Float32Array(b.buffer, b.byteOffset, (b.byteLength / 4) | 0);
        const pcm: PcmResult = { channels: Array.from({ length: ch }, (_, i) => f.subarray(i * frames, (i + 1) * frames)), quality: r.quality as PcmResult["quality"] };
        return c.ok(pcm);
      }
      if (c.op === "original") return c.ok(new Blob([b as BlobPart]));
      if (c.op === "calSignal") return c.ok(new Float32Array(b.buffer, b.byteOffset, (b.byteLength / 4) | 0));
      return c.ok(b);
    }
    c.ok(m.result ?? null);
  }

  private async send(ws: WebSocket, id: number, body: Blob | Uint8Array) {
    const head = new Uint8Array(8);
    new DataView(head.buffer).setUint32(0, id, true);
    const size = body instanceof Blob ? body.size : body.byteLength;
    for (let at = 0; at < size; at += CHUNK) {
      while (ws.bufferedAmount > BEHIND) {
        if (ws.readyState !== WebSocket.OPEN) throw new Error("The Togeda app closed the connection.");
        await new Promise((r) => setTimeout(r, 5));
      }
      const piece = body instanceof Blob ? new Uint8Array(await body.slice(at, at + CHUNK).arrayBuffer()) : body.subarray(at, at + CHUNK);
      const frame = new Uint8Array(8 + piece.length);
      frame.set(head);
      frame.set(piece, 8);
      ws.send(frame);
    }
  }

  /** One of the worker's requests (./protocol.ts), answered the way the worker answers it; `project`'s Audio Files has what the app hasn't kept yet. */
  async call<T>(req: RequestBody, project = ""): Promise<T> {
    const ws = await this.open();
    const id = this.nextId++;
    let fields: Record<string, unknown>, body: Blob | Uint8Array | null = null;
    switch (req.op) {
      case "import": fields = { name: req.name, rate: req.rate, known: req.hash, check: !!req.check }; body = req.blob; break;
      case "hash": fields = {}; body = req.blob; break;
      case "take": fields = { name: req.name, rate: req.rate, channels: req.channels }; body = new Uint8Array(req.pcm.buffer, req.pcm.byteOffset, req.pcm.byteLength); break;
      case "warp": fields = { name: req.name, rate: req.rate, map: req.map }; body = req.blob; break;
      case "pcm": fields = { hash: req.hash, rate: req.rate, start: req.start, frames: req.frames }; break;
      case "peaks": case "meta": case "original": fields = { hash: req.hash }; break;
      case "storePeaks": fields = { hash: req.hash }; body = req.bytes; break;
      case "storeProxy": fields = { hash: req.hash, rate: req.rate, meta: req.meta }; body = req.bytes; break;
      case "calSignal": fields = { rate: req.rate }; break;
      case "calibrate": fields = { rate: req.rate }; body = new Uint8Array(req.rec.buffer, req.rec.byteOffset, req.rec.byteLength); break;
    }
    const done = new Promise<T>((ok, err) => this.calls.set(id, { ok: ok as (v: unknown) => void, err, parts: [], op: req.op }));
    try {
      if (body && (body instanceof Blob ? body.size : body.byteLength)) await this.send(ws, id, body);
      ws.send(JSON.stringify({ t: "media", id, op: req.op, project, ...fields }));
    } catch (e) {
      this.calls.delete(id);
      throw e;
    }
    return done;
  }
}

/** The worker's results this backend gives, for the type checks of callers (./index.ts). */
export type AppMediaResult = Meta | PcmResult | Uint8Array | Float32Array | Blob | string | boolean | null;
