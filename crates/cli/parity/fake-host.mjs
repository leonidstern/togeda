// A stand-in for the headless plug-in host (daw-bridge-headless) for the parity run: it speaks the same plain WebSocket
// on loopback (DAW_BRIDGE_PORT, pairing with DAW_BRIDGE_CODE), answers a chain with every slot loaded, and sends each
// audio block back with every plug-in that plays turned into a fixed gain of 0.5 (a bypassed slot passes it through).
// When FAKE_HOST_DUMP names a folder it keeps what it was asked (every JSON message with its keys sorted, ids made
// alike, and a hash of each chain's input audio), so the parity run can compare what the Node and Rust CLIs said to it.
import { createHash } from "node:crypto";
import { appendFileSync, mkdirSync } from "node:fs";
import net from "node:net";
import { join } from "node:path";

const port = Number(process.env.DAW_BRIDGE_PORT), code = process.env.DAW_BRIDGE_CODE;
const dump = process.env.FAKE_HOST_DUMP;
// FAKE_HOST_FAIL: load (a plug-in that won't load), chain (an error for the chain), few (takes only the first plug-in),
// skip (leaves out the first block's audio), pair (a wrong code answer).
const fail = process.env.FAKE_HOST_FAIL;
if (dump) mkdirSync(dump, { recursive: true });
const sorted = (v) => Array.isArray(v) ? v.map(sorted) : v && typeof v === "object" ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, sorted(v[k])])) : v;
const alike = (t) => t.replace(/render:[0-9a-f]{8}:/g, "render:RUN:").replace(/render:(process|tap):[0-9a-f]{8}/g, "render:$1:RUN");
const note = (line) => { if (dump) appendFileSync(join(dump, "host.log"), `${alike(line)}\n`); };

const server = net.createServer((sock) => {
  sock.setNoDelay(true);
  let buf = Buffer.alloc(0), open = false;
  const chains = new Map(); // track -> { stream, gains, hash, blocks, events }
  let nextStream = 1;
  const sendFrame = (payload, binary) => {
    const len = payload.length;
    const head = len < 126 ? Buffer.from([binary ? 0x82 : 0x81, len]) : len < 65536 ? Buffer.from([binary ? 0x82 : 0x81, 126, len >> 8, len & 255]) : (() => { const h = Buffer.alloc(10); h[0] = binary ? 0x82 : 0x81; h[1] = 127; h.writeBigUInt64BE(BigInt(len), 2); return h; })();
    sock.write(Buffer.concat([head, payload]));
  };
  const send = (m) => sendFrame(Buffer.from(JSON.stringify(m)), false);
  const text = (m) => {
    if (m.t !== "pair") note(JSON.stringify(sorted(m)));
    if (m.t === "pair") send(m.code === code && fail !== "pair" ? { t: "paired" } : { t: "paired", code: "not-allowed" });
    else if (m.t === "chain") {
      const stream = nextStream++;
      const slots = m.slots ?? [];
      if (fail === "chain") return send({ t: "error", message: "out of plug-ins" });
      if (fail === "load") return send({ t: "chain", track: m.track, stream, latency: 0, slots: slots.map((s) => ({ key: s.key, status: "failed", error: "no licence" })) });
      if (fail === "few") return send({ t: "chain", track: m.track, stream, latency: 0, slots: slots.slice(0, 1).map((s) => ({ key: s.key, status: "ok" })) });
      chains.set(m.track, { stream, gain: slots.filter((s) => !s.bypass).reduce((g) => g * 0.5, 1), blocks: 0, events: 0, name: m.track });
      send({ t: "chain", track: m.track, stream, latency: 0, slots: slots.map((s) => ({ key: s.key, status: "ok" })) });
    } else if (m.t === "unchain") {
      const c = chains.get(m.track);
      chains.delete(m.track);
    } else if (m.t === "state") send({ t: "state", track: m.track, key: m.key, data: "", params: [] });
    else if (m.t === "presets") send({ t: "presets", track: m.track, key: m.key, list: [] });
    else if (m.t === "setState") send({ t: "stateSet", track: m.track, key: m.key, ok: true, latency: 0 });
  };
  const bin = (b) => {
    const stream = b.readUInt16LE(2), c = [...chains.values()].find((x) => x.stream === stream);
    if (!c) return;
    const frames = b.readInt32LE(12), n = b.readInt32LE(28);
    // The block's own audio, hashed with the header values that matter (not its clock stamp), then its events.
    // (one line a block: a command may end the host before it has read the unchain that follows the last one)
    const one = createHash("sha256").update(b.subarray(4, 48)).update(b.subarray(64, 64 + (frames + n) * 8)).digest("hex").slice(0, 16);
    // (a block of silence isn't kept: the ones after the end are in flight when the host ends, and count differently)
    if (b.subarray(64, 64 + frames * 8).some((x) => x !== 0) || n) note(`block ${c.name} pos=${b.readInt32LE(8)} frames=${frames} events=${n} ${one}`);
    c.blocks++; c.events += n;
    if (fail === "skip" && c.blocks === 1) return;
    const out = Buffer.alloc(64 + frames * 8);
    b.copy(out, 0, 0, 64);
    out.writeInt32LE(0, 28);
    for (let i = 0; i < frames * 2; i++) out.writeFloatLE(b.readFloatLE(64 + i * 4) * c.gain, 64 + i * 4);
    sendFrame(out, true);
  };
  sock.on("data", (d) => {
    buf = Buffer.concat([buf, d]);
    if (!open) {
      const end = buf.indexOf("\r\n\r\n");
      if (end < 0) return;
      const head = buf.subarray(0, end).toString();
      buf = buf.subarray(end + 4);
      const key = /Sec-WebSocket-Key: (.+)/i.exec(head)?.[1]?.trim(), origin = /Origin: (.+)/i.exec(head)?.[1]?.trim();
      if (!key || (process.env.DAW_BRIDGE_ORIGINS && !process.env.DAW_BRIDGE_ORIGINS.split(",").includes(origin))) { sock.end("HTTP/1.1 403 Forbidden\r\n\r\n"); return; }
      const acc = createHash("sha1").update(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
      sock.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${acc}\r\n\r\n`);
      open = true;
      send({ t: "hello" });
    }
    for (;;) {
      if (buf.length < 2) break;
      const op = buf[0] & 15, masked = !!(buf[1] & 128);
      let len = buf[1] & 127, hl = 2;
      if (len === 126) { if (buf.length < 4) break; len = buf.readUInt16BE(2); hl = 4; }
      else if (len === 127) { if (buf.length < 10) break; len = Number(buf.readBigUInt64BE(2)); hl = 10; }
      const mk = masked ? 4 : 0;
      if (buf.length < hl + mk + len) break;
      const payload = Buffer.from(buf.subarray(hl + mk, hl + mk + len));
      if (masked) for (let i = 0; i < len; i++) payload[i] ^= buf[hl + (i & 3)];
      buf = buf.subarray(hl + mk + len);
      if (op === 1) text(JSON.parse(payload.toString()));
      else if (op === 2) bin(payload);
      else if (op === 8) sock.end();
    }
  });
  sock.on("error", () => {});
});
server.listen(port, "127.0.0.1", () => console.log(`listening on ${port}`));
