// The review mix on a computer: the page decodes the whole .mp4 (AAC or
// Opus) so the project page's engine plays it like any clip. Encoders put a
// short silence in front (AAC's priming, Opus's pre-skip) and browsers don't
// all take it out, so the mix is lined up with the piece of itself the
// sender's browser kept (`sync`, ../arrange/video-worker.ts), to the sample:
// the picture stays in sync on any browser.

export const RATE = 48000;
/** Frames of the mix the sender keeps for lining it up (mono, 8-bit). */
export const SYNC_FRAMES = 8192;
/** How far the decoded mix may be off: Apple's AAC primes 2,112 frames, Opus skips 312. */
const SEARCH = 4096;

/** The decoded mix at 48 kHz, lined up with the song, `frames` long; `lag` is how late the decoder had it. */
export async function decodeMix(blob: Blob, frames: number, sync: { at: number; data: string } | null): Promise<{ channels: Float32Array[]; lag: number }> {
  const ctx = new OfflineAudioContext(2, 1, RATE);
  const buf = await ctx.decodeAudioData(await blob.arrayBuffer());
  const raw = Array.from({ length: buf.numberOfChannels }, (_, c) => buf.getChannelData(c));
  const lag = sync ? findLag(raw[0], sync) : 0;
  const channels = raw.map((ch) => {
    const out = new Float32Array(frames);
    // lag > 0: the decoded sound starts late, so skip that much; < 0: it starts early.
    if (lag >= 0) out.set(ch.subarray(lag, lag + frames));
    else out.set(ch.subarray(0, frames + lag), -lag);
    return out;
  });
  return { channels, lag };
}

/** Where `sync` sits in the decoded mix, relative to where it was sent (frames). */
export function findLag(ch: Float32Array, sync: { at: number; data: string }): number {
  const b = atob(sync.data);
  const ref = new Float32Array(Math.min(SYNC_FRAMES, b.length));
  for (let i = 0; i < ref.length; i++) ref[i] = ((b.charCodeAt(i) << 24) >> 24) / 127;
  let best = 0, bestScore = -Infinity;
  for (let lag = -SEARCH; lag <= SEARCH; lag++) {
    const at = sync.at + lag;
    if (at < 0 || at + ref.length > ch.length) continue;
    let dot = 0, norm = 1e-12;
    for (let i = 0; i < ref.length; i += 2) { const v = ch[at + i]; dot += v * ref[i]; norm += v * v; }
    const score = dot / Math.sqrt(norm);
    if (score > bestScore) { bestScore = score; best = lag; }
  }
  return best;
}
