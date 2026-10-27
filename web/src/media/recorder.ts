// Scratch recording (MVP, Leo 2026-10-26 11:47): one mono take over
// playback, on a laptop or a phone, saved as a new take. The engine's audio
// thread copies one input channel into a ring (engine/src/input_ring.*);
// this drains it, applies the latency (ENG-76), and hands the take to the
// media pipeline, which stores 24-bit FLAC and uploads it (ENG-80, CD-85).
//
// Latency (ENG-77): one-click calibration plays three sweeps and listens for
// them (cable from output to input, or speaker to mic). The result is kept
// in this browser per input, output and rate, never in the project.

import type { Meta, MediaPipeline } from "./index";

/** The engine module's exports this file uses (engine/src/input_ring.cpp, wasm_main.cpp). */
export interface EngineHandle {
  HEAPF32: Float32Array;
  _malloc(n: number): number;
  _free(p: number): void;
  _daw_context(): number;
  _daw_node(): number;
  _daw_rec_arm(channel: number): void;
  _daw_rec_stop(): void;
  _daw_rec_ring(): number;
  _daw_rec_ring_frames(): number;
  _daw_rec_written(): number;
  _daw_rec_start_frame(): number;
  _daw_rec_overflow(): number;
  _daw_rec_read(frames: number): void;
  _daw_test_signal(data: number, frames: number): void;
  _daw_test_signal_done(): number;
  _daw_test_signal_start(): number;
  emscriptenGetAudioObject(handle: number): unknown;
}

export interface Latency {
  frames: number;
  source: "calibrated" | "estimate" | "default";
}

export interface Take {
  meta: Meta;
  /** Engine-clock frame the take's first sample lines up with, latency removed. */
  startFrame: number;
  frames: number;
  rate: number;
  latency: Latency;
}

export type CalibrationResult =
  | { status: "ok"; latencyMs: number; spreadMs: number }
  | { status: "no-signal" | "unreliable"; spreadMs: number };

const DRAIN_MS = 50;
const PROGRESS_MS = 250; // ENG-80 recording_progress, CD-45 `rec` at 4 Hz
const CAL_TAIL_MS = 700; // the longest lag calibrate() looks for, plus margin

export class ScratchRecorder extends EventTarget {
  private stream: MediaStream | null = null;
  private source: MediaStreamAudioSourceNode | null = null;
  private chunks: Float32Array[] = [];
  private read = 0;
  private timer = 0;
  private lastProgress = 0;
  private overflow = false;
  channel = 0;

  constructor(private engine: EngineHandle, private media: MediaPipeline) {
    super();
  }

  private get context(): AudioContext {
    const ctx = this.engine.emscriptenGetAudioObject(this.engine._daw_context()) as AudioContext | undefined;
    if (!ctx) throw new Error("Start the audio engine first");
    return ctx;
  }

  /** Opens the input with every voice processing step off (ENG-74). Needs a user gesture on phones. */
  async openInput(deviceId?: string): Promise<string> {
    this.closeInput();
    this.stream = await navigator.mediaDevices.getUserMedia({
      audio: {
        deviceId: deviceId ? { exact: deviceId } : undefined,
        echoCancellation: false,
        noiseSuppression: false,
        autoGainControl: false,
        channelCount: 2,
      },
    });
    const node = this.engine.emscriptenGetAudioObject(this.engine._daw_node()) as AudioNode | undefined;
    if (!node) throw new Error("Start the audio engine first");
    this.source = this.context.createMediaStreamSource(this.stream);
    this.source.connect(node);
    return this.stream.getAudioTracks()[0]?.label ?? "input";
  }

  closeInput(): void {
    this.source?.disconnect();
    this.stream?.getTracks().forEach((t) => t.stop());
    this.source = null;
    this.stream = null;
  }

  private key(): string {
    const track = this.stream?.getAudioTracks()[0];
    const ua = (navigator as Navigator & { userAgentData?: { brands: { brand: string }[] } }).userAgentData;
    const browser = ua?.brands.map((b) => b.brand).join(",") ?? navigator.userAgent;
    const ctx = this.context as AudioContext & { sinkId?: string };
    // The buffer size is part of the round trip: Low and Safe latency calibrate apart.
    const buffer = Math.round((ctx.baseLatency ?? 0) * ctx.sampleRate);
    return `daw-cal:${track?.label ?? ""}|${ctx.sinkId ?? "default"}|${ctx.sampleRate}|${buffer}|${browser}`;
  }

  /**
   * False when the input and the output are different devices (a USB mic
   * with laptop speakers): two clocks that drift apart over a long take.
   * null when the browser does not say (Safari lists no outputs).
   */
  async sameDevice(): Promise<boolean | null> {
    const input = (this.stream?.getAudioTracks()[0]?.getSettings() as { groupId?: string } | undefined)?.groupId;
    const sink = (this.context as AudioContext & { sinkId?: unknown }).sinkId;
    const out = typeof sink === "string" && sink ? sink : "default";
    try {
      const devices = await navigator.mediaDevices.enumerateDevices();
      const output = devices.find((d) => d.kind === "audiooutput" && d.deviceId === out);
      if (!input || !output?.groupId) return null;
      return input === output.groupId;
    } catch {
      return null;
    }
  }

  /** Calibrated round trip if there is one, else the browser's estimate, else 20 ms (ENG-76). */
  latency(): Latency {
    const rate = this.context.sampleRate;
    try {
      const saved = localStorage.getItem(this.key());
      if (saved) return { frames: Number(saved), source: "calibrated" };
    } catch {
      // storage blocked: fall through to the estimate
    }
    const ctx = this.context;
    const input = (this.stream?.getAudioTracks()[0]?.getSettings() as { latency?: number } | undefined)?.latency;
    const out = (ctx.baseLatency ?? 0) + (ctx.outputLatency ?? 0);
    if (out > 0 && input !== undefined) return { frames: Math.round((out + input) * rate), source: "estimate" };
    return { frames: Math.round(0.02 * rate), source: "default" };
  }

  // Copies new frames out of the engine's ring.
  private drain(): void {
    const e = this.engine;
    const written = e._daw_rec_written();
    const ringFrames = e._daw_rec_ring_frames();
    const ring = e._daw_rec_ring() >> 2;
    if (e._daw_rec_overflow()) this.overflow = true;
    let n = written - this.read;
    if (n <= 0) return;
    const out = new Float32Array(n);
    let at = 0;
    while (n > 0) {
      const from = this.read % ringFrames;
      const take = Math.min(n, ringFrames - from);
      out.set(e.HEAPF32.subarray(ring + from, ring + from + take), at);
      at += take;
      n -= take;
      this.read += take;
    }
    e._daw_rec_read(this.read);
    this.chunks.push(out);
    const now = performance.now();
    if (now - this.lastProgress >= PROGRESS_MS) {
      this.lastProgress = now;
      this.dispatchEvent(new CustomEvent("progress", { detail: { frames: this.read } }));
    }
  }

  private begin(): void {
    if (!this.stream) throw new Error("Open the input first");
    if (this.timer) throw new Error("Already recording");
    this.chunks = [];
    this.read = 0;
    this.overflow = false;
    this.engine._daw_rec_arm(this.channel);
    this.timer = window.setInterval(() => this.drain(), DRAIN_MS);
  }

  private async end(): Promise<Float32Array> {
    // Let the last quantum land, then stop and drain the rest.
    await new Promise((r) => setTimeout(r, DRAIN_MS));
    this.engine._daw_rec_stop();
    clearInterval(this.timer);
    this.timer = 0;
    this.drain();
    if (this.overflow) throw new Error("Recording lost audio (ENG_RECORD_OVERFLOW)");
    const all = new Float32Array(this.chunks.reduce((n, c) => n + c.length, 0));
    let at = 0;
    for (const c of this.chunks) all.set(c, (at += c.length) - c.length);
    this.chunks = [];
    return all;
  }

  /** Starts a take at the next audio block. */
  start(): void {
    this.begin();
  }

  /** Stops, stores and uploads the take. The caller adds it as a new take of its clip. */
  async stop(name = "Take"): Promise<Take> {
    const pcm = await this.end();
    const rate = this.context.sampleRate;
    const latency = this.latency();
    const startFrame = this.engine._daw_rec_start_frame() - latency.frames;
    if (!pcm.length) throw new Error("No audio was recorded");
    const meta = await this.media.importTake(pcm, 1, name);
    return { meta, startFrame, frames: meta.frames, rate, latency };
  }

  /** One-click calibration (ENG-77). Loop the output back to the input first. */
  async calibrate(): Promise<CalibrationResult> {
    const e = this.engine;
    const signal = await this.media.calibrationSignal();
    const ptr = e._malloc(signal.length * 4);
    e.HEAPF32.set(signal, ptr >> 2);
    try {
      this.begin();
      e._daw_test_signal(ptr, signal.length);
      while (!e._daw_test_signal_done()) await new Promise((r) => setTimeout(r, 100));
      await new Promise((r) => setTimeout(r, CAL_TAIL_MS));
      const rec = await this.end();
      const offset = e._daw_test_signal_start() - e._daw_rec_start_frame();
      if (offset < 0) throw new Error("calibration started before the input");
      const part = rec.slice(offset, offset + signal.length);
      const r = await this.media.calibrate(part);
      if (r.status !== "ok") return { status: r.status, spreadMs: r.spreadMs };
      try {
        localStorage.setItem(this.key(), String(r.latencyFrames));
      } catch {
        // kept for this session only
      }
      return { status: "ok", latencyMs: (r.latencyFrames * 1000) / this.context.sampleRate, spreadMs: r.spreadMs };
    } finally {
      e._free(ptr);
    }
  }
}
