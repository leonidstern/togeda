// Test helpers for the bridge (tests/bridge-e2e.mjs, tests/bridge-bench.mjs):
// a small WebSocket client that sets Origin and Host like a browser, and
// the audio block format of core/Protocol.h.
import crypto from "node:crypto";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import tls from "node:tls";

const ZERO_MASK = Buffer.alloc(4);

// zeroMask: frames go out with a zero mask (allowed; a mask only guards proxies), so nothing is XORed byte
// by byte: the headless prints (web/scripts/headless/togeda.ts) send hundreds of MB this way.
export function connect({ port, data, secure = true, origin, host = `127.0.0.1:${port}`, zeroMask = false }) {
  return new Promise((resolve, reject) => {
    const sock = secure
      ? tls.connect({ host: "127.0.0.1", port, ca: fs.readFileSync(path.join(data, "ca.pem")), ALPNProtocols: ["http/1.1"] })
      : net.connect({ host: "127.0.0.1", port });
    const key = crypto.randomBytes(16).toString("base64");
    sock.once(secure ? "secureConnect" : "connect", () => {
      sock.write(`GET /v1 HTTP/1.1\r\nHost: ${host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n` +
        `Sec-WebSocket-Key: ${key}\r\nSec-WebSocket-Version: 13\r\nOrigin: ${origin}\r\n\r\n`);
    });
    let buf = Buffer.alloc(0);
    let open = false;
    const ws = { texts: [], bins: [], waiters: [], sock, closed: false };
    const deliver = () => {
      for (const w of [...ws.waiters]) {
        const i = (w.bin ? ws.bins : ws.texts).findIndex(w.pred);
        if (i >= 0) {
          ws.waiters.splice(ws.waiters.indexOf(w), 1);
          w.resolve((w.bin ? ws.bins : ws.texts).splice(i, 1)[0]);
        }
      }
    };
    sock.on("data", (d) => {
      buf = Buffer.concat([buf, d]);
      if (!open) {
        const end = buf.indexOf("\r\n\r\n");
        if (end < 0) return;
        const head = buf.subarray(0, end).toString();
        buf = buf.subarray(end + 4);
        if (!head.startsWith("HTTP/1.1 101")) { sock.destroy(); resolve({ status: head.split("\r\n")[0] }); return; }
        const want = crypto.createHash("sha1").update(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
        if (!head.includes(`Sec-WebSocket-Accept: ${want}`)) { reject(new Error("bad accept")); return; }
        open = true;
        resolve(ws);
      }
      for (;;) {
        if (buf.length < 2) break;
        const op = buf[0] & 15;
        let len = buf[1] & 127, hl = 2;
        if (len === 126) { if (buf.length < 4) break; len = buf.readUInt16BE(2); hl = 4; }
        else if (len === 127) { if (buf.length < 10) break; len = Number(buf.readBigUInt64BE(2)); hl = 10; }
        if (buf.length < hl + len) break;
        const payload = buf.subarray(hl, hl + len);
        buf = buf.subarray(hl + len);
        if (op === 1) ws.texts.push(JSON.parse(payload.toString()));
        else if (op === 2) (ws.onBin ? ws.onBin(Buffer.from(payload)) : ws.bins.push(Buffer.from(payload)));
        else if (op === 8) ws.closed = true;
      }
      deliver();
    });
    sock.on("error", (e) => (open ? (ws.closed = true) : reject(e)));
    sock.on("close", () => { ws.closed = true; if (!open) resolve({ status: "closed" }); });
    ws.send = (payload, binary = false) => {
      const body = Buffer.isBuffer(payload) ? payload : Buffer.from(JSON.stringify(payload));
      const mask = crypto.randomBytes(4);
      const len = body.length;
      const head = len < 126 ? Buffer.from([binary ? 0x82 : 0x81, 0x80 | len])
        : len < 65536 ? Buffer.from([binary ? 0x82 : 0x81, 0x80 | 126, len >> 8, len & 255])
        : (() => { const h = Buffer.alloc(10); h[0] = binary ? 0x82 : 0x81; h[1] = 0x80 | 127; h.writeBigUInt64BE(BigInt(len), 2); return h; })();
      if (zeroMask) { sock.cork(); sock.write(head); sock.write(ZERO_MASK); sock.write(body); sock.uncork(); return; }
      const masked = Buffer.alloc(len);
      for (let i = 0; i < len; i++) masked[i] = body[i] ^ mask[i & 3];
      sock.write(Buffer.concat([head, mask, masked]));
    };
    ws.next = (pred = () => true, bin = false, ms = 10000) => new Promise((res, rej) => {
      const w = { pred, bin, resolve: res };
      ws.waiters.push(w);
      deliver();
      setTimeout(() => { if (ws.waiters.includes(w)) { ws.waiters.splice(ws.waiters.indexOf(w), 1); rej(new Error(`timeout waiting${bin ? " (binary)" : ""}`)); } }, ms);
    });
    ws.msg = (t, ms) => ws.next((m) => m.t === t || m.t === "error", false, ms);
    ws.close = () => sock.destroy();
  });
}

// ---------- Audio blocks ----------

export const HEADER = 64;
export function block({ stream, epoch, pos, left, right, timeline = pos, bpm = 120, playing = true }) {
  const frames = left.length;
  const b = Buffer.alloc(HEADER + frames * 8);
  b.writeUInt8(1, 0); b.writeUInt8(2, 1); b.writeUInt16LE(stream, 2);
  b.writeInt32LE(epoch, 4); b.writeInt32LE(pos, 8); b.writeInt32LE(frames, 12);
  b.writeInt32LE(playing ? 1 : 0, 16); b.writeInt32LE(4, 20); b.writeInt32LE(4, 24);
  b.writeDoubleLE(timeline, 32); b.writeDoubleLE(bpm, 40); b.writeDoubleLE(performance.now(), 48);
  Buffer.from(left.buffer, left.byteOffset, frames * 4).copy(b, HEADER);
  Buffer.from(right.buffer, right.byteOffset, frames * 4).copy(b, HEADER + frames * 4);
  return b;
}
export function parseOut(b) {
  const frames = b.readInt32LE(12);
  const f = new Float32Array(b.buffer.slice(b.byteOffset + HEADER, b.byteOffset + HEADER + frames * 8));
  return { stream: b.readUInt16LE(2), epoch: b.readInt32LE(4), pos: b.readInt32LE(8), frames,
    sendTime: b.readDoubleLE(48), left: f.subarray(0, frames), right: f.subarray(frames) };
}
