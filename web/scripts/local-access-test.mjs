// Chrome's Local Network Access ("Apps on device") and the Togeda Bridge
// client (src/arrange/bridge/client.ts): blocked, the page says where to
// allow it and opens no socket; while Chrome's prompt is open, the probe
// waits for the answer instead of giving up after 4 s; blocked during the
// prompt, it stops at once; allowed later, it connects by itself.
// Runs in Node with a stand-in for Chrome's permission and Togeda Bridge's
// hello on a free local port (the client's __togedaBridgePort).
// Usage: node web/scripts/local-access-test.mjs

import { rmSync } from "node:fs";
import { createServer } from "node:http";
import { createHash } from "node:crypto";
import { createRequire } from "node:module";

// esbuild comes with vite.
const require = createRequire(import.meta.url);
const { build } = createRequire(require.resolve("vite"))("esbuild");

// Chrome's permission, as navigator.permissions.query returns it.
class Status extends EventTarget {
  state = "prompt";
  set(s) { this.state = s; this.dispatchEvent(new Event("change")); }
}
const access = new Status();
Object.defineProperty(globalThis, "navigator", {
  value: { userAgent: "Mozilla/5.0 (Macintosh) Chrome/156.0", permissions: { query: async ({ name }) => {
    if (name !== "loopback-network") throw new TypeError("unknown permission");
    return access;
  } } },
  configurable: true,
});
const workers = [];
globalThis.Worker = class { constructor() { workers.push(this); this.sent = []; } postMessage(m) { this.sent.push(m); } };
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.document = { querySelector: () => null, createElement: () => ({ click() {} }) };
globalThis.location = new URL("https://studio.togeda.app/arrange.html");

// Togeda Bridge's hello on the port, sent after `delay` ms (the time Chrome's
// prompt stays open before the socket goes through). Sockets are counted.
let delay = 0, sockets = 0;
const server = createServer();
server.on("upgrade", (req, sock) => {
  sockets++;
  const accept = createHash("sha1").update(req.headers["sec-websocket-key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
  sock.on("error", () => {});
  setTimeout(() => {
    if (sock.destroyed) return;
    sock.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`);
    const hello = Buffer.from('{"t":"hello"}');
    sock.write(Buffer.concat([Buffer.from([0x81, hello.length]), hello]));
  }, delay);
});
// On a free port: Togeda's own 47800 is often in use on the Mac that runs CI (the app is open there).
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const PORT = server.address().port;
globalThis.__togedaBridgePort = PORT;

const out = new URL("./.local-access-test.mjs", import.meta.url);
await build({
  entryPoints: [new URL("../src/arrange/bridge/client.ts", import.meta.url).pathname],
  bundle: true, format: "esm", platform: "node", packages: "external", outfile: out.pathname, logLevel: "error",
  define: { "import.meta.env": "{}" },
});
const { BridgeClient } = await import(out.href);
rmSync(out);

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));


const engine = { HEAPU8: { buffer: new ArrayBuffer(8) }, _daw_bridge_links: () => 0, _daw_bridge_link_size: () => 0 };
const client = () => { const c = new BridgeClient(); c.attach(engine); return c; };

// 1. Blocked: no socket, and the page says where to allow it.
access.state = "denied";
let c = client();
await c.connect();
ok("blocked: says where to allow it", c.state === "unreachable" && c.message.includes("“Apps on device”") && c.message.includes("Site settings"), c.message);
ok("blocked: opens no socket", sockets === 0, `${sockets} sockets`);

// 2. Allowed later in Site settings: connects by itself.
access.set("granted");
for (let i = 0; i < 50 && c.state !== "connecting" && !c.url; i++) await sleep(20);
for (let i = 0; i < 100 && !c.url; i++) await sleep(20);
ok("allowed later: connects by itself", c.url.startsWith(`ws://127.0.0.1:${PORT}`), `${c.state} ${c.url}`);

// 3. Prompt open for 6 s: the probe waits for the answer, and the page says what to choose.
access.state = "prompt";
delay = 6000;
c = client();
const t0 = Date.now();
const done = c.connect();
await sleep(100);
ok("prompt: explains what to choose", c.state === "connecting" && c.message.includes("choose Allow"), c.message);
await done;
ok("prompt: waits past 4 s for the answer", c.url.startsWith("ws://"), `${c.state} after ${Date.now() - t0} ms: ${c.message}`);

// 4. Blocked while the prompt is open: stops at once.
access.state = "prompt";
delay = 60_000;
c = client();
const t1 = Date.now();
const stopped = c.connect();
await sleep(300);
access.set("denied");
await stopped;
ok("blocked during the prompt: stops at once", c.state === "unreachable" && Date.now() - t1 < 2000 && c.message.includes("Apps on device"),
  `${c.state} after ${Date.now() - t1} ms`);

server.closeAllConnections();
server.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
