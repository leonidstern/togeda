// Local media for the arrangement view, until the audio pipeline lands
// (web/src/media/, thread "Build the audio pipeline"). Same shape as its
// interface: importFiles() gives {hash, name, rate, channels, frames};
// pcm(hash) and peaks(hash) follow, with an event when audio becomes ready.
//
// Here: files decode in the browser at 48 kHz, are hashed (SHA-256 of the
// file bytes, CD-80) and kept in IndexedDB on this device only, so
// collaborators see "Waiting for audio" (PUX-52) until uploads exist.
// `gen:` blobs are synthesized demo stems that every client can rebuild.

export const RATE = 48000;
export const PEAK_FRAMES = 256; // frames per peak in the overview

export type MediaInfo = { hash: string; name: string; rate: number; channels: number; frames: number };
export type Audio = {
  channels: Float32Array[];
  frames: number;
  /** Mono overview: max |sample| per PEAK_FRAMES, 0..1. */
  peaks: Float32Array;
};

function overview(channels: Float32Array[], frames: number): Float32Array {
  const n = Math.ceil(frames / PEAK_FRAMES);
  const out = new Float32Array(n);
  for (const ch of channels) {
    for (let i = 0; i < n; i++) {
      let m = out[i];
      const end = Math.min(frames, (i + 1) * PEAK_FRAMES);
      for (let f = i * PEAK_FRAMES; f < end; f++) { const v = Math.abs(ch[f]); if (v > m) m = v; }
      out[i] = m;
    }
  }
  return out;
}

async function sha256(bytes: ArrayBuffer): Promise<string> {
  const d = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return Array.from(d, (b) => b.toString(16).padStart(2, "0")).join("");
}

async function decode(bytes: ArrayBuffer): Promise<Float32Array[]> {
  const ctx = new OfflineAudioContext(1, 1, RATE); // decodes and resamples to RATE
  const buf = await ctx.decodeAudioData(bytes.slice(0));
  return Array.from({ length: Math.min(2, buf.numberOfChannels) }, (_, c) => buf.getChannelData(c));
}

// ---------- IndexedDB store of local originals ----------

function openStore(): Promise<IDBDatabase> {
  return new Promise((ok, err) => {
    const r = indexedDB.open("daw-media", 1);
    r.onupgradeneeded = () => r.result.createObjectStore("files");
    r.onsuccess = () => ok(r.result);
    r.onerror = () => err(r.error);
  });
}

// ---------- Synthesized demo stems ----------

function rng(seed: number) {
  let s = seed >>> 0 || 1;
  return () => { s ^= s << 13; s ^= s >>> 17; s ^= s << 5; return ((s >>> 0) % 100000) / 100000; };
}

/** `gen:<kind>:<bpm>:<bars>:<seed>`, mono, at RATE. */
export function synthesize(blob: string): Float32Array | null {
  const [, kind, bpmS, barsS, seedS] = blob.split(":");
  const bpm = Number(bpmS), bars = Number(barsS), seed = Number(seedS);
  if (!kind || !(bpm > 0) || !(bars > 0)) return null;
  const beat = (60 / bpm) * RATE;
  const frames = Math.round(bars * 4 * beat);
  const out = new Float32Array(frames);
  const r = rng(seed * 7919 + kind.length);
  const add = (at: number, len: number, fn: (t: number, i: number) => number) => {
    const a = Math.round(at);
    for (let i = 0; i < len && a + i < frames; i++) out[a + i] += fn(i / RATE, i);
  };
  const roots = [45, 41, 48, 43]; // A F C G, one per bar
  const hz = (m: number) => 440 * Math.pow(2, (m - 69) / 12);
  for (let bar = 0; bar < bars; bar++) {
    const b0 = bar * 4 * beat;
    const root = roots[bar % 4];
    if (kind === "drums") {
      for (let q = 0; q < 4; q++) {
        if (q % 2 === 0) add(b0 + q * beat, 9000, (t) => Math.sin(2 * Math.PI * (50 + 120 * Math.exp(-t * 30)) * t) * Math.exp(-t * 9) * 0.8);
        else add(b0 + q * beat, 7000, () => (r() * 2 - 1) * 0.45);
        for (let e = 0; e < 2; e++) add(b0 + (q + e / 2) * beat, 2500, (t) => (r() * 2 - 1) * 0.18 * Math.exp(-t * 60));
      }
      // shape the snare noise with a decay
      for (let q = 1; q < 4; q += 2) {
        const a = Math.round(b0 + q * beat);
        for (let i = 0; i < 7000 && a + i < frames; i++) out[a + i] *= Math.exp(-i / RATE * 18) + 0.02;
      }
    } else if (kind === "bass") {
      for (let e = 0; e < 8; e++) {
        const f = hz(root - 12 + (e === 6 ? 7 : 0));
        add(b0 + e * beat / 2, Math.round(beat / 2 * 0.9), (t) => {
          const ph = (f * t) % 1;
          return (ph * 2 - 1) * 0.35 * Math.min(1, t * 200) * Math.exp(-t * 3);
        });
      }
    } else if (kind === "keys") {
      for (const iv of [0, 4, 7, 12]) {
        const f = hz(root + 12 + (iv === 4 && root === 45 ? 3 : iv));
        add(b0, Math.round(4 * beat), (t) => Math.sin(2 * Math.PI * f * t) * 0.09 * Math.min(1, t * 20) * (0.6 + 0.4 * Math.exp(-t * 1.5)));
      }
    } else if (kind === "vox" || kind === "gtr") {
      const scale = [0, 2, 3, 5, 7, 9, 10, 12];
      const steps = kind === "vox" ? 4 : 8;
      for (let n = 0; n < steps; n++) {
        if (r() < 0.3) continue;
        const f = hz(root + 24 + scale[Math.floor(r() * scale.length)] - (kind === "gtr" ? 12 : 0));
        const len = Math.round((4 * beat / steps) * (kind === "vox" ? 0.85 : 0.6));
        add(b0 + n * 4 * beat / steps, len, (t) => {
          const vib = kind === "vox" ? 1 + 0.006 * Math.sin(2 * Math.PI * 5.5 * t) : 1;
          const env = kind === "vox" ? Math.min(1, t * 12) * Math.min(1, (len / RATE - t) * 12) : Math.exp(-t * 6);
          const p = 2 * Math.PI * f * vib * t;
          return (Math.sin(p) + 0.5 * Math.sin(2 * p) + 0.25 * Math.sin(3 * p)) * 0.16 * env;
        });
      }
    }
  }
  return out;
}

// ---------- Media store ----------

export class Media {
  private audio = new Map<string, Audio>();
  private names = new Map<string, string>();
  private loading = new Map<string, Promise<void>>();
  private listeners: ((hash: string) => void)[] = [];
  private db: Promise<IDBDatabase> = openStore();

  onReady(cb: (hash: string) => void) { this.listeners.push(cb); }
  get(hash: string): Audio | undefined { return this.audio.get(hash); }
  name(hash: string): string | undefined { return this.names.get(hash); }
  local(): { hash: string; name: string; frames: number }[] {
    return [...this.audio.entries()].filter(([h]) => !h.startsWith("gen:"))
      .map(([hash, a]) => ({ hash, name: this.names.get(hash) ?? hash.slice(0, 8), frames: a.frames }));
  }

  private put(hash: string, channels: Float32Array[]) {
    const frames = channels[0]?.length ?? 0;
    this.audio.set(hash, { channels, frames, peaks: overview(channels, frames) });
    for (const cb of this.listeners) cb(hash);
  }

  /** Makes the audio for `hash` available if this device can: demo stems or local originals. */
  ensure(hash: string): Promise<void> {
    if (this.audio.has(hash)) return Promise.resolve();
    let p = this.loading.get(hash);
    if (p) return p;
    p = (async () => {
      if (hash.startsWith("gen:")) {
        const pcm = synthesize(hash);
        if (pcm) this.put(hash, [pcm]);
        return;
      }
      const db = await this.db;
      const rec = await new Promise<{ name: string; bytes: ArrayBuffer } | undefined>((ok, err) => {
        const r = db.transaction("files").objectStore("files").get(hash);
        r.onsuccess = () => ok(r.result);
        r.onerror = () => err(r.error);
      });
      if (!rec) return; // not on this device: the clip waits for its audio
      this.names.set(hash, rec.name);
      this.put(hash, await decode(rec.bytes));
    })().catch((e) => console.warn("media", hash, e));
    this.loading.set(hash, p);
    return p;
  }

  async importFiles(files: File[]): Promise<MediaInfo[]> {
    const out: MediaInfo[] = [];
    for (const file of files) {
      const bytes = await file.arrayBuffer();
      const hash = await sha256(bytes);
      const name = file.name.replace(/\.[^.]+$/, "");
      try {
        const channels = this.audio.get(hash)?.channels ?? await decode(bytes);
        const db = await this.db;
        db.transaction("files", "readwrite").objectStore("files").put({ name, bytes }, hash);
        this.names.set(hash, name);
        if (!this.audio.has(hash)) this.put(hash, channels);
        out.push({ hash, name, rate: RATE, channels: channels.length, frames: channels[0].length });
      } catch (e) {
        console.warn("import failed", file.name, e);
      }
    }
    return out;
  }
}
