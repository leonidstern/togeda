// The engine snapshot as bytes (ENG-123): Engine.fill writes the song here in
// one pass, and the engine reads it with one call (daw_project_load). The
// layout is in native/include/daw/snapshot_io.h; keep the two in step.

const enum Op { Begin = 1, Track, Vca, Return, Send, Out, Auto, Master, MasterLink, Env, Clip, Note, Ctrl }

export class SnapshotWriter {
  private buf = new ArrayBuffer(1 << 16);
  private dv = new DataView(this.buf);
  private at = 0;
  private envs = 0;

  /** Starts a new snapshot in the same buffer. */
  begin(tracks: number, clips: number) {
    this.at = 0;
    this.envs = 0;
    this.room(8);
    this.dv.setUint32(0, 0x314e5345, true); // "ESN1"
    this.dv.setUint16(4, 1, true);
    this.dv.setUint16(6, 0, true);
    this.at = 8;
    this.op(Op.Begin, 8).u32(tracks).u32(clips).done();
  }
  /** The bytes written so far (a view on the buffer, valid until the next begin). */
  bytes(): Uint8Array { return new Uint8Array(this.buf, 0, this.at); }

  track(i: number, gain: number, pan: number, mute: boolean, solo: boolean, link: number) {
    this.op(Op.Track, 18).u32(i).f32(gain).f32(pan).u8(mute ? 1 : 0).u8(solo ? 1 : 0).i32(link).done();
  }
  vca(i: number, gain: number) { this.op(Op.Vca, 8).u32(i).f32(gain).done(); }
  ret(i: number, ret: number) { this.op(Op.Return, 8).u32(i).u32(ret).done(); }
  send(i: number, ret: number, gain: number, pre: boolean) { this.op(Op.Send, 13).u32(i).u32(ret).f32(gain).u8(pre ? 1 : 0).done(); }
  out(i: number, to: number) { this.op(Op.Out, 8).u32(i).i32(to).done(); }
  /** An automation lane: kind 0 volume (fader positions), 1 pan, 2 the VCA's volume; track -1 is Main. */
  auto(i: number, kind: number, n: number, point: (k: number) => [frame: number, v: number]) {
    this.op(Op.Auto, 9 + 12 * n).i32(i).u8(kind).u32(n);
    for (let k = 0; k < n; k++) { const [f, v] = point(k); this.f64(f).f32(v); }
    this.done();
  }
  master(gain: number) { this.op(Op.Master, 4).f32(gain).done(); }
  masterLink(link: number) { this.op(Op.MasterLink, 4).i32(link).done(); }
  /** A clip gain line (frames, dB); returns its index for clip(). */
  env(n: number, point: (k: number) => [frame: number, db: number]): number {
    this.op(Op.Env, 4 + 12 * n).u32(n);
    for (let k = 0; k < n; k++) { const [f, db] = point(k); this.f64(f).f32(db); }
    this.done();
    return this.envs++;
  }
  /** shape: 2 equal power, otherwise a linear fade's bend -1..1. xfade: bit 1 in, bit 2 out. */
  clip(track: number, start: number, length: number, source: number, offset: number, channel: number, gain: number,
    fadeIn: number, fadeOut: number, inShape: number, outShape: number, order: number,
    env = -1, xfade = 0, stream = -1, streamAt = 0) {
    this.op(Op.Clip, 81).i32(track).f64(start).f64(length).i32(source).f64(offset).i32(channel).f32(gain)
      .i32(fadeIn).i32(fadeOut).f32(inShape).f32(outShape).f64(order).i32(env).u8(xfade).i32(stream).f64(streamAt).done();
  }

  /** A MIDI note as the engine's test tone: frames, cycles per frame, linear gain. */
  /** pitch, velocity: the MIDI note; out: the track's instrument plays it (note on/off to its chain), not the test tone. */
  note(track: number, start: number, length: number, inc: number, gain: number, pitch = 0, velocity = 0, out = false) {
    this.op(Op.Note, 35).i32(track).f64(start).f64(length).f64(inc).f32(gain).u8(pitch).u8(velocity).u8(out ? 1 : 0).done();
  }

  /** A controller change for the track's instrument (status 0xB0 CC, 0xD0 pressure, 0xE0 pitch bend) at a frame. */
  ctrl(track: number, frame: number, status: number, data1: number, data2: number) {
    this.op(Op.Ctrl, 15).i32(track).f64(frame).u8(status).u8(data1).u8(data2).done();
  }

  // A record: its op, then (once its fields are written) their length. n: room for the fields.
  private head = 0;
  private op(op: Op, n: number): this {
    this.room(5 + n);
    this.dv.setUint8(this.at, op);
    this.head = this.at + 1;
    this.at += 5;
    return this;
  }
  private done() { this.dv.setUint32(this.head, this.at - this.head - 4, true); }
  private room(n: number) {
    if (this.at + n <= this.buf.byteLength) return;
    let size = this.buf.byteLength * 2;
    while (size < this.at + n) size *= 2;
    const next = new ArrayBuffer(size);
    new Uint8Array(next).set(new Uint8Array(this.buf, 0, this.at));
    this.buf = next;
    this.dv = new DataView(next);
  }
  private u8(v: number) { this.dv.setUint8(this.at, v); this.at += 1; return this; }
  private u32(v: number) { this.dv.setUint32(this.at, v, true); this.at += 4; return this; }
  private i32(v: number) { this.dv.setInt32(this.at, v, true); this.at += 4; return this; }
  private f32(v: number) { this.dv.setFloat32(this.at, v, true); this.at += 4; return this; }
  private f64(v: number) { this.dv.setFloat64(this.at, v, true); this.at += 8; return this; }
}
