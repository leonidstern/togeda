// The M4A copy's file (src/arrange/m4a.ts): the AudioSpecificConfig Togeda
// writes itself (WebKit's encoder hands an esds the muxer nested in another,
// so macOS couldn't open the file), and the edit list that cuts the
// encoder's priming. With ffmpeg on the path it also muxes real AAC frames
// (ffmpeg's own encoder, ADTS) the way the export does and reads the file
// back: AAC-LC, 48 kHz, stereo, exactly as long as the input, no delay.
// Usage: node web/scripts/m4a-test.mjs

import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/m4a.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "m4a.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.m4a-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { aacConfig, withEditList } = await import(tmp.href);
const { ArrayBufferTarget, Muxer } = await import("mp4-muxer");
rmSync(tmp);

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const hex = (b) => [...b].map((x) => x.toString(16).padStart(2, "0")).join(" ");

ok("AudioSpecificConfig at 48 kHz is 11 90", hex(aacConfig(48000)) === "11 90", hex(aacConfig(48000)));
ok("AudioSpecificConfig at 44.1 kHz is 12 10", hex(aacConfig(44100)) === "12 10", hex(aacConfig(44100)));
// An odd rate: index 15, then the rate in 24 bits (object type 2, channels 2).
const odd = aacConfig(50000);
ok("an odd rate escapes with index 15", odd.length === 5 && odd[0] >> 3 === 2 && (((odd[0] & 7) << 1) | (odd[1] >> 7)) === 15, hex(odd));

let have = true;
try { execFileSync("ffprobe", ["-version"], { stdio: "ignore" }); } catch { have = false; }
if (!have) console.log("SKIP muxing real AAC: no ffmpeg on the path");
else {
  const dir = mkdtempSync(join(tmpdir(), "m4a-test-"));
  try {
    const rate = 48000, frames = 2 * rate + 777; // not a whole number of AAC frames
    // A click 0.5 s in, on a quiet tone, so where it lands shows any delay.
    execFileSync("ffmpeg", ["-v", "error", "-f", "lavfi", "-i", `aevalsrc=0.1*sin(2*PI*440*t)+0.8*eq(n\\,${rate / 2}):s=${rate}:c=stereo:d=${frames / rate}`,
      "-c:a", "aac", "-b:a", "256k", "-f", "adts", join(dir, "in.aac")]);
    const adts = readFileSync(join(dir, "in.aac"));
    const target = new ArrayBufferTarget();
    const muxer = new Muxer({ target, audio: { codec: "aac", numberOfChannels: 2, sampleRate: rate }, fastStart: "in-memory" });
    const meta = { decoderConfig: { codec: "mp4a.40.2", sampleRate: rate, numberOfChannels: 2, description: aacConfig(rate) } };
    let n = 0;
    for (let at = 0; at + 7 <= adts.length;) {
      const len = ((adts[at + 3] & 3) << 11) | (adts[at + 4] << 3) | (adts[at + 5] >> 5), head = adts[at + 1] & 1 ? 7 : 9;
      muxer.addAudioChunkRaw(adts.subarray(at + head, at + len), "key", Math.round((n * 1024 / rate) * 1e6), Math.round((1024 / rate) * 1e6), meta);
      at += len; n++;
    }
    muxer.finalize();
    // ffmpeg's encoder primes with 1024 samples (Apple's with 2112: m4a.ts measures it).
    const file = withEditList(target.buffer, rate, frames, 1024);
    writeFileSync(join(dir, "out.m4a"), file);
    const probe = JSON.parse(execFileSync("ffprobe", ["-v", "error", "-show_streams", "-show_format", "-of", "json", join(dir, "out.m4a")], { encoding: "utf8" }));
    const s = probe.streams[0];
    ok("reads as AAC-LC", s.codec_name === "aac" && s.profile === "LC", `${s.codec_name} ${s.profile}`);
    ok("48 kHz stereo", Number(s.sample_rate) === rate && s.channels === 2, `${s.sample_rate} ${s.channels}`);
    ok("the movie is as long as the input", Math.abs(Number(probe.format.duration) - frames / rate) < 1e-3, `${probe.format.duration} s`);
    const pcm = execFileSync("ffmpeg", ["-v", "error", "-i", join(dir, "out.m4a"), "-f", "f32le", "-ac", "1", "-"], { maxBuffer: 1 << 26 });
    const f = new Float32Array(pcm.buffer, pcm.byteOffset, pcm.length >> 2);
    // ffmpeg cuts the edit's start but plays the last AAC frame whole; Apple's players stop at the edit's end.
    ok("decodes to the input's length (ffmpeg: up to the last AAC frame's end)", f.length >= frames && f.length - frames < 1024, `${f.length} of ${frames}`);
    let best = 0;
    for (let i = 1; i < f.length; i++) if (Math.abs(f[i]) > Math.abs(f[best])) best = i;
    ok("the click lands where it went in (priming cut)", Math.abs(best - rate / 2) <= 4, `at ${best}, wanted ${rate / 2}`);
    ok("no esds nested in the decoder description", !Buffer.from(file).includes(Buffer.from([0x05, 0x80, 0x80, 0x80, 0x00 + 0x22])), "");
    const esds = Buffer.from(file).indexOf("esds");
    const dsi = Buffer.from(file).indexOf(Buffer.from([0x11, 0x90]), esds);
    // The roll group, read from stbl's own boxes: sgpd (roll, one entry of -1) and sbgp covering every packet.
    const fv = new DataView(file.buffer, file.byteOffset, file.byteLength);
    const kids = (from, to) => { const out = {}; for (let a = from; a + 8 <= to;) { const n = fv.getUint32(a); if (n < 8) break; out[String.fromCharCode(...file.subarray(a + 4, a + 8))] = a; a += n; } return out; };
    const inside = (at) => kids(at + 8, at + fv.getUint32(at));
    const moovAt = kids(0, file.length).moov, stblAt = inside(inside(inside(inside(moovAt).trak).mdia).minf).stbl, st = inside(stblAt);
    const tagAt = (a) => String.fromCharCode(...file.subarray(a, a + 4));
    const rollOk = st.sgpd !== undefined && st.sbgp !== undefined && tagAt(st.sgpd + 12) === "roll" && fv.getUint32(st.sgpd + 20) === 1 && fv.getInt16(st.sgpd + 24) === -1
      && tagAt(st.sbgp + 12) === "roll" && fv.getUint32(st.sbgp + 16) === 1 && fv.getUint32(st.sbgp + 20) === fv.getUint32(st.stsz + 16) && fv.getUint32(st.sbgp + 24) === 1;
    ok("a roll sample group over every packet (sgpd -1, sbgp to entry 1)", rollOk);
    ok("the esds carries 11 90", esds > 0 && dsi > esds && dsi - esds < 48, `esds at ${esds}, 11 90 at ${dsi}`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

console.log(failed ? `\n${failed} failed` : "\nall passed");
process.exit(failed ? 1 : 0);
