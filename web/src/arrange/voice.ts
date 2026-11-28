// Voice notes on comments (Leo 2026-10-28: a minute at most, on replies
// too, and the song keeps playing while you record). The browser records
// mono Opus at 32 kbps (Safari: AAC in MP4); the take uploads as a blob of
// kind `voice` (api blobs.rs) and the comment keeps `voice: {h, s, t, w}`.
// Echo cancellation keeps the speakers out of the note as well as it can.

export type Voice = {
  /** The blob's sha256. */
  h: string;
  /** Length in seconds. */
  s: number;
  /** Its media type, for playback. */
  t: string;
  /** The wave: one digit (0-9) per bar. */
  w: string;
};

export const VOICE_MAX_S = 60;
export const BARS = 40;
const KBPS = 32_000;
const LEVEL_MS = 50;
// The first a browser can record: Chrome and Firefox Opus, Safari AAC.
const TYPES = ["audio/webm;codecs=opus", "audio/ogg;codecs=opus", "audio/mp4"];

export type Take = { blob: Blob; secs: number; type: string; wave: string; url: string };

/** "0:07". */
export const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;

/** Levels (0..1) to `n` bars as digits, the loudest bar 9. */
export function waveDigits(levels: number[], n = BARS): string {
  if (!levels.length) return "0".repeat(n);
  const bars = Array.from({ length: n }, (_, i) => {
    const a = Math.floor((i * levels.length) / n), b = Math.max(a + 1, Math.floor(((i + 1) * levels.length) / n));
    return Math.max(...levels.slice(a, b));
  });
  const top = Math.max(...bars) || 1;
  return bars.map((v) => Math.round((v / top) * 9)).join("");
}

export async function sha256(blob: Blob): Promise<string> {
  const d = new Uint8Array(await crypto.subtle.digest("SHA-256", await blob.arrayBuffer()));
  return Array.from(d, (b) => b.toString(16).padStart(2, "0")).join("");
}

/** One take at a time: Record, Stop (or a minute), then the take to listen to and send. */
export class VoiceRecorder {
  /** The one recording now, if any (one mic). */
  static live: VoiceRecorder | null = null;
  state: "idle" | "asking" | "recording" | "done" = "idle";
  /** The comment box it records in ("t:<thread>", "new", "draft"), for leaveVoice (ui/VoiceNote). */
  owner = "";
  /** Where, for the question: "on comment 3". */
  where = "";
  error = "";
  secs = 0;
  /** Levels so far, one per 50 ms, for the red line while recording. */
  levels: number[] = [];
  take: Take | null = null;
  private stream: MediaStream | null = null;
  private rec: MediaRecorder | null = null;
  private ctx: AudioContext | null = null;
  private timer = 0;
  private t0 = 0;
  /** The latest start(); discard() ends it, so a permission answer that comes after can't start a recording. */
  private req = 0;

  constructor(private onChange: () => void) {}

  async start(): Promise<void> {
    if (this.state === "asking" || this.state === "recording") return;
    this.discard();
    const req = ++this.req;
    this.error = "";
    const type = typeof MediaRecorder === "undefined" ? undefined : TYPES.find((t) => MediaRecorder.isTypeSupported(t));
    if (!navigator.mediaDevices?.getUserMedia || !type) { this.fail("This browser can't record audio."); return; }
    this.state = "asking";
    this.onChange();
    let stream: MediaStream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: true } });
    } catch (e) {
      if (req !== this.req) return; // thrown away while asking: an old error can't stop a newer recording
      const name = (e as DOMException).name;
      this.fail(name === "NotFoundError" ? "No microphone found. Plug one in and try again."
        : `Togeda can't use the microphone. Allow it in your browser's site settings for ${location.host}.`);
      return;
    }
    if (req !== this.req) { stream.getTracks().forEach((t) => t.stop()); return; } // thrown away while asking
    this.stream = stream;
    // From here every failure goes through fail(), which lets the microphone go.
    let an!: AnalyserNode, buf!: Float32Array;
    try {
      const chunks: Blob[] = [];
      const rec = new MediaRecorder(stream, { mimeType: type, audioBitsPerSecond: KBPS });
      rec.ondataavailable = (e) => { if (e.data.size) chunks.push(e.data); };
      rec.onstop = () => {
        const base = type.split(";")[0];
        const blob = new Blob(chunks, { type: base });
        this.take = { blob, secs: Math.min(VOICE_MAX_S, Math.round(this.secs * 10) / 10), type: base, wave: waveDigits(this.levels), url: URL.createObjectURL(blob) };
        this.state = "done";
        this.release();
        this.onChange();
      };
      // The level for the red line.
      this.ctx = new AudioContext();
      an = this.ctx.createAnalyser();
      an.fftSize = 1024;
      this.ctx.createMediaStreamSource(stream).connect(an);
      buf = new Float32Array(an.fftSize);
      this.rec = rec;
      this.levels = [];
      this.secs = 0;
      this.t0 = performance.now();
      rec.start(250);
    } catch {
      this.fail("Couldn't start recording. Try again.");
      return;
    }
    this.state = "recording";
    VoiceRecorder.live = this;
    this.timer = window.setInterval(() => {
      an.getFloatTimeDomainData(buf);
      let sum = 0;
      for (const v of buf) sum += v * v;
      this.levels.push(Math.min(1, Math.sqrt(sum / buf.length) * 4));
      this.secs = (performance.now() - this.t0) / 1000;
      if (this.secs >= VOICE_MAX_S) this.stop();
      this.onChange();
    }, LEVEL_MS);
    this.onChange();
  }

  stop(): void {
    if (this.state !== "recording" || !this.rec) return;
    clearInterval(this.timer);
    this.secs = Math.min(VOICE_MAX_S, (performance.now() - this.t0) / 1000);
    if (this.rec.state !== "inactive") this.rec.stop();
  }

  /** Throws the take away (✕, Cancel, or after it's sent). */
  discard(): void {
    this.req++; // a permission answer still on its way is stale from here
    if (this.state === "recording" && this.rec) {
      this.rec.onstop = null;
      this.rec.stop();
    }
    clearInterval(this.timer);
    this.release();
    if (this.take) URL.revokeObjectURL(this.take.url);
    this.take = null;
    this.levels = [];
    this.secs = 0;
    this.state = "idle";
    this.onChange();
  }

  private release() {
    if (VoiceRecorder.live === this) VoiceRecorder.live = null;
    this.stream?.getTracks().forEach((t) => t.stop());
    this.stream = null;
    void this.ctx?.close().catch(() => {});
    this.ctx = null;
    this.rec = null;
  }

  private fail(msg: string) {
    this.release();
    this.error = msg;
    this.state = "idle";
    this.onChange();
  }
}

/** The text a comment reads as in Find, exports and Session info.txt: "Like this (voice note 0:12)", or "Voice note, 0:12" alone. */
export const spoken = (body: string, v: Voice | null | undefined) =>
  !v ? body : body.trim() ? `${body} (voice note ${clock(v.s)})` : `Voice note, ${clock(v.s)}`;
