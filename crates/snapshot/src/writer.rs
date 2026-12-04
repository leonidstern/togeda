//! The ESN1 byte writer: a port of `SnapshotWriter` (web/src/arrange/snapshot.ts). Layout:
//! native/include/daw/snapshot_io.h. Little endian; a record is u8 op, u32 n, then n bytes.

#[derive(Clone, Copy)]
enum Op { Begin = 1, Track, Vca, Return, Send, Out, Auto, Master, MasterLink, Env, Clip, Note, Ctrl, Side, Cue, CueBus }

#[derive(Default)]
pub struct SnapshotWriter { buf: Vec<u8>, head: usize, envs: i32 }

impl SnapshotWriter {
    pub fn new() -> Self { Self::default() }
    /// Starts a new snapshot in the same buffer.
    pub fn begin(&mut self, tracks: u32, clips: u32) {
        self.buf.clear();
        self.envs = 0;
        self.buf.extend_from_slice(&0x314e5345u32.to_le_bytes()); // "ESN1"
        self.buf.extend_from_slice(&1u16.to_le_bytes());
        self.buf.extend_from_slice(&0u16.to_le_bytes());
        self.op(Op::Begin);
        self.u32(tracks);
        self.u32(clips);
        self.done();
    }
    pub fn bytes(&self) -> &[u8] { &self.buf }
    pub fn into_bytes(self) -> Vec<u8> { self.buf }

    pub fn track(&mut self, i: u32, gain: f64, pan: f64, mute: bool, solo: bool, link: i32) {
        self.op(Op::Track);
        self.u32(i); self.f32(gain); self.f32(pan); self.u8(mute as u8); self.u8(solo as u8); self.i32(link);
        self.done();
    }
    pub fn vca(&mut self, i: u32, gain: f64) { self.op(Op::Vca); self.u32(i); self.f32(gain); self.done(); }
    pub fn ret(&mut self, i: u32, ret: u32) { self.op(Op::Return); self.u32(i); self.u32(ret); self.done(); }
    pub fn send(&mut self, i: u32, ret: u32, gain: f64, pre: bool) {
        self.op(Op::Send);
        self.u32(i); self.u32(ret); self.f32(gain); self.u8(pre as u8);
        self.done();
    }
    pub fn out(&mut self, i: u32, to: i32) { self.op(Op::Out); self.u32(i); self.i32(to); self.done(); }
    /// Track i's plug-ins hear track `from` (before its plug-ins) as their sidechain (user devices).
    pub fn side(&mut self, i: u32, from: i32) { self.op(Op::Side); self.u32(i); self.i32(from); self.done(); }
    /// Track i's cue (pre-listen) is on: its audio before its fader goes to the cue bus; `only`: heard on the cue alone.
    pub fn cue(&mut self, i: u32, only: bool) { self.op(Op::Cue); self.u32(i); self.u8(only as u8); self.done(); }
    /// The cue bus's volume (linear).
    pub fn cue_bus(&mut self, gain: f64) { self.op(Op::CueBus); self.f32(gain); self.done(); }
    /// An automation lane: kind 0 volume (fader positions), 1 pan, 2 the VCA's volume; track -1 is Main.
    pub fn auto(&mut self, i: i32, kind: u8, pts: &[(f64, f64)]) {
        self.op(Op::Auto);
        self.i32(i); self.u8(kind); self.u32(pts.len() as u32);
        for &(f, v) in pts { self.f64(f); self.f32(v); }
        self.done();
    }
    pub fn master(&mut self, gain: f64) { self.op(Op::Master); self.f32(gain); self.done(); }
    pub fn master_link(&mut self, link: i32) { self.op(Op::MasterLink); self.i32(link); self.done(); }
    /// A clip gain line (frames, dB); returns its index for `clip`.
    pub fn env(&mut self, pts: &[(f64, f64)]) -> i32 {
        self.op(Op::Env);
        self.u32(pts.len() as u32);
        for &(f, db) in pts { self.f64(f); self.f32(db); }
        self.done();
        self.envs += 1;
        self.envs - 1
    }
    /// shape: 2 equal power, otherwise a linear fade's bend -1..1. xfade: bit 1 in, bit 2 out.
    #[allow(clippy::too_many_arguments)]
    pub fn clip(&mut self, track: i32, start: f64, length: f64, source: i32, offset: f64, channel: i32, gain: f64,
        fade_in: i32, fade_out: i32, in_shape: f64, out_shape: f64, order: f64, env: i32, xfade: u8, stream: i32, stream_at: f64) {
        self.op(Op::Clip);
        self.i32(track); self.f64(start); self.f64(length); self.i32(source); self.f64(offset); self.i32(channel); self.f32(gain);
        self.i32(fade_in); self.i32(fade_out); self.f32(in_shape); self.f32(out_shape); self.f64(order); self.i32(env);
        self.u8(xfade); self.i32(stream); self.f64(stream_at);
        self.done();
    }
    /// A MIDI note: frames, cycles per frame (the test tone), linear gain; pitch and velocity; `out`: the track's instrument plays it.
    #[allow(clippy::too_many_arguments)]
    pub fn note(&mut self, track: i32, start: f64, length: f64, inc: f64, gain: f64, pitch: i64, velocity: i64, out: bool) {
        self.op(Op::Note);
        self.i32(track); self.f64(start); self.f64(length); self.f64(inc); self.f32(gain);
        self.u8(pitch as u8); self.u8(velocity as u8); self.u8(out as u8);
        self.done();
    }
    /// A controller change for the track's instrument (status 0xB0 CC, 0xD0 pressure, 0xE0 pitch bend) at a frame.
    pub fn ctrl(&mut self, track: i32, frame: f64, status: i64, d1: i64, d2: i64) {
        self.op(Op::Ctrl);
        self.i32(track); self.f64(frame); self.u8(status as u8); self.u8(d1 as u8); self.u8(d2 as u8);
        self.done();
    }

    // A record: its op, then (once its fields are written) their length.
    fn op(&mut self, op: Op) {
        self.buf.push(op as u8);
        self.head = self.buf.len();
        self.buf.extend_from_slice(&[0; 4]);
    }
    fn done(&mut self) {
        let n = (self.buf.len() - self.head - 4) as u32;
        self.buf[self.head..self.head + 4].copy_from_slice(&n.to_le_bytes());
    }
    fn u8(&mut self, v: u8) { self.buf.push(v); }
    fn u32(&mut self, v: u32) { self.buf.extend_from_slice(&v.to_le_bytes()); }
    fn i32(&mut self, v: i32) { self.buf.extend_from_slice(&v.to_le_bytes()); }
    fn f32(&mut self, v: f64) { self.buf.extend_from_slice(&(v as f32).to_le_bytes()); }
    fn f64(&mut self, v: f64) { self.buf.extend_from_slice(&v.to_le_bytes()); }
}
