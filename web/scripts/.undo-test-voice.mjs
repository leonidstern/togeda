import { hex } from "../bytes";
const VOICE_MAX_S = 60;
const BARS = 40;
const KBPS = 32e3;
const LEVEL_MS = 50;
const TYPES = ["audio/webm;codecs=opus", "audio/ogg;codecs=opus", "audio/mp4"];
const clock = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;
function waveDigits(levels, n = BARS) {
  if (!levels.length) return "0".repeat(n);
  const bars = Array.from({ length: n }, (_, i) => {
    const a = Math.floor(i * levels.length / n), b = Math.max(a + 1, Math.floor((i + 1) * levels.length / n));
    return Math.max(...levels.slice(a, b));
  });
  const top = Math.max(...bars) || 1;
  return bars.map((v) => Math.round(v / top * 9)).join("");
}
async function sha256(blob) {
  return hex(await crypto.subtle.digest("SHA-256", await blob.arrayBuffer()));
}
class VoiceRecorder {
  constructor(onChange) {
    this.onChange = onChange;
  }
  /** The one recording now, if any (one mic). */
  static live = null;
  /** In the Togeda window the app records (rec 16): no web view microphone prompt, Apple's AAC encoder. */
  static app = null;
  appRec = null;
  state = "idle";
  /** The comment box it records in ("t:<thread>", "new", "draft"), for leaveVoice (ui/VoiceNote). */
  owner = "";
  /** Where, for the question: "on comment 3". */
  where = "";
  error = "";
  secs = 0;
  /** Levels so far, one per 50 ms, for the red line while recording. */
  levels = [];
  take = null;
  stream = null;
  rec = null;
  ctx = null;
  timer = 0;
  t0 = 0;
  /** The latest start(); discard() ends it, so a permission answer that comes after can't start a recording. */
  req = 0;
  async start() {
    if (this.state === "asking" || this.state === "recording") return;
    this.discard();
    const req = ++this.req;
    this.error = "";
    const app = VoiceRecorder.app?.() ?? null;
    if (app) return this.startInApp(app, req);
    const type = typeof MediaRecorder === "undefined" ? void 0 : TYPES.find((t) => MediaRecorder.isTypeSupported(t));
    if (!navigator.mediaDevices?.getUserMedia || !type) {
      this.fail("This browser can't record audio.");
      return;
    }
    this.state = "asking";
    this.onChange();
    let stream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: true } });
    } catch (e) {
      if (req !== this.req) return;
      const name = e.name;
      this.fail(name === "NotFoundError" ? "No microphone found. Plug one in and try again." : `Togeda can't use the microphone. Allow it in your browser's site settings for ${location.host}.`);
      return;
    }
    if (req !== this.req) {
      stream.getTracks().forEach((t) => t.stop());
      return;
    }
    this.stream = stream;
    let an, buf;
    try {
      const chunks = [];
      const rec = new MediaRecorder(stream, { mimeType: type, audioBitsPerSecond: KBPS });
      rec.ondataavailable = (e) => {
        if (e.data.size) chunks.push(e.data);
      };
      rec.onstop = () => {
        const base = type.split(";")[0];
        const blob = new Blob(chunks, { type: base });
        this.take = { blob, secs: Math.min(VOICE_MAX_S, Math.round(this.secs * 10) / 10), type: base, wave: waveDigits(this.levels), url: URL.createObjectURL(blob) };
        this.state = "done";
        this.release();
        this.onChange();
      };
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
      this.secs = (performance.now() - this.t0) / 1e3;
      if (this.secs >= VOICE_MAX_S) this.stop();
      this.onChange();
    }, LEVEL_MS);
    this.onChange();
  }
  async startInApp(app, req) {
    this.state = "asking";
    this.onChange();
    try {
      await app.start(VOICE_MAX_S);
    } catch (e) {
      if (req === this.req) this.fail(e instanceof Error ? e.message : String(e));
      return;
    }
    if (req !== this.req) {
      void app.stop(false).catch(() => {
      });
      return;
    }
    this.appRec = app;
    this.levels = [];
    this.secs = 0;
    this.t0 = performance.now();
    this.state = "recording";
    VoiceRecorder.live = this;
    let asking = false;
    this.timer = window.setInterval(() => {
      if (asking) return;
      asking = true;
      void app.level().then(({ level, secs }) => {
        asking = false;
        if (this.appRec !== app || this.state !== "recording") return;
        this.levels.push(level);
        this.secs = secs >= 0 ? secs : (performance.now() - this.t0) / 1e3;
        if (secs < 0 || this.secs >= VOICE_MAX_S) this.stop();
        this.onChange();
      }, () => {
        asking = false;
      });
    }, LEVEL_MS);
    this.onChange();
  }
  stop() {
    if (this.state === "recording" && this.appRec) {
      clearInterval(this.timer);
      const app = this.appRec, req = this.req;
      this.appRec = null;
      void app.stop(true).then((r) => {
        if (req !== this.req) return;
        if (!r) {
          this.fail("The recording didn't keep. Try again.");
          return;
        }
        const secs = Math.min(VOICE_MAX_S, Math.round((r.secs > 0 ? r.secs : this.secs) * 10) / 10);
        this.take = { blob: r.blob, secs, type: "audio/mp4", wave: waveDigits(this.levels), url: URL.createObjectURL(r.blob) };
        this.state = "done";
        this.release();
        this.onChange();
      }, (e) => {
        if (req === this.req) this.fail(e instanceof Error ? e.message : "The recording didn't keep. Try again.");
      });
      return;
    }
    if (this.state !== "recording" || !this.rec) return;
    clearInterval(this.timer);
    this.secs = Math.min(VOICE_MAX_S, (performance.now() - this.t0) / 1e3);
    if (this.rec.state !== "inactive") this.rec.stop();
  }
  /** Throws the take away (✕, Cancel, or after it's sent). */
  discard() {
    this.req++;
    if (this.appRec) {
      void this.appRec.stop(false).catch(() => {
      });
      this.appRec = null;
    }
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
  release() {
    if (VoiceRecorder.live === this) VoiceRecorder.live = null;
    this.stream?.getTracks().forEach((t) => t.stop());
    this.stream = null;
    void this.ctx?.close().catch(() => {
    });
    this.ctx = null;
    this.rec = null;
  }
  fail(msg) {
    this.release();
    this.error = msg;
    this.state = "idle";
    this.onChange();
  }
}
const spoken = (body, v) => !v ? body : body.trim() ? `${body} (voice note ${clock(v.s)})` : `Voice note, ${clock(v.s)}`;
export {
  BARS,
  VOICE_MAX_S,
  VoiceRecorder,
  clock,
  sha256,
  spoken,
  waveDigits
};
