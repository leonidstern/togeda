// The playhead glides (Leo 2026-11-28, "playhead should move more smooth now
// its stepped"). The engine's position comes in steps: the browser's audio
// thread advances it a whole output buffer at a time (often 10-20 ms, so some
// display frames see no move and the next a double one), and Native's comes
// 20 times a second over the app's link, extrapolated from when each message
// arrived. Here the playhead runs on the display's clock at the engine's rate
// and follows the engine's position slowly (closing the gap with a 300 ms time
// constant, however often it's read), so each frame moves by the time since
// the last one. A gap of more than 80 ms
// (Play, a jump, a loop's wrap) is taken at once. Never stretches what plays:
// only what's shown and where Touch and Latch write.
// While the engine's position stands still (a Play that waits for its first
// pages or plug-in blocks, Native before the app answers, a stall) the
// playhead waits with it, and it never steps back short of a jump: running on
// ahead and snapping back every 80 ms made the playhead glitch at the start
// (Leo 2026-11-28, "playhead on start glitching", 11 Omnisphere tracks).

/** The engine's position each display frame, without its steps. */
export class SmoothClock {
  private pos = 0;
  private at = 0;
  private on = false;
  private raw = 0;
  private rawAt = 0;
  /** Gaps over this much are jumps, taken at once (seconds). */
  static JUMP = 0.08;
  /** How fast it closes the gap to the engine (seconds). */
  static FOLLOW = 0.3;
  /** The engine's position unchanged this long is a stop in its steps, not a step (seconds): the browser's buffers are 5-43 ms. */
  static STALL = 0.06;

  /** raw: the engine's position in frames; rate: frames per second; now: ms (performance.now()). */
  read(raw: number, playing: boolean, rate: number, now = performance.now()): number {
    if (!playing || !(rate > 0)) { this.on = false; return raw; }
    if (!this.on || now < this.at) return this.reset(raw, now);
    const dt = Math.min(now - this.at, 250) / 1000; // a frame after a hidden tab: catch up below, not by guessing
    if (raw !== this.raw) { this.raw = raw; this.rawAt = now; }
    const stalled = now - this.rawAt > SmoothClock.STALL * 1000;
    // A jump is the engine away from where the playhead is now (not from where it would run to: after a wait
    // and a slow frame that guess is a frame ahead, and the engine's next block isn't a jump).
    if (Math.abs(raw - this.pos) > SmoothClock.JUMP * rate) return this.reset(raw, now);
    this.at = now;
    if (stalled) return this.pos; // waits where it is (at most STALL ahead of the engine) until the engine moves
    const ahead = this.pos + dt * rate, gap = raw - ahead;
    // Closing the gap never moves it back, and it never runs more than STALL ahead of the engine: a little
    // ahead, it slows down instead.
    const to = Math.min(ahead + gap * (1 - Math.exp(-dt / SmoothClock.FOLLOW)), raw + SmoothClock.STALL * rate);
    this.pos = Math.max(this.pos, to);
    return this.pos;
  }
  private reset(raw: number, now: number): number {
    this.on = true;
    this.pos = raw;
    this.at = now;
    this.raw = raw;
    this.rawAt = now;
    return raw;
  }
}
