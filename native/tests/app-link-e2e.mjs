// The native editor's way in (Bridge::publishAppLink; editor/applink): daw-bridge-headless with a window origin
// writes <data>/app-link.json (port, origin, the window's own pairing id and token) readable by this user only.
// A program that reads it connects with the window's origin and authenticates with `auth` (HMAC of the token),
// no pairing code typed, and then is the window: it gets the media key and may turn Native on. The file is
// no way in for a browser origin, a wrong token or a wrong origin, and an app without a window writes none.
//
//   node native/tests/app-link-e2e.mjs <path to daw-bridge-headless>
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { connect as wsConnect } from "./ws.mjs";

const bin = process.argv[2];
const PORT = 47926 + Number(process.env.BRIDGE_TEST_PORT_SHIFT ?? 0);
const APP = "http://127.0.0.1:47801";
const BROWSER = "http://localhost:5173";

let failures = 0;
const ok = (cond, what) => {
  console.log(`${cond ? "ok  " : "FAIL"} ${what}`);
  if (!cond) failures++;
};

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-applink-"));
const run = async (name, env, port) => {
  const data = path.join(tmp, name, "data");
  fs.mkdirSync(data, { recursive: true });
  const proc = spawn(bin, [], {
    env: { ...process.env, DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(port), DAW_BRIDGE_ORIGINS: BROWSER, DAW_BRIDGE_FORMATS: "test", ...env },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let log = "";
  proc.stdout.on("data", (d) => { log += d; });
  proc.stderr.on("data", (d) => { log += d; });
  const deadline = Date.now() + 15000;
  while (!log.includes("listening") && Date.now() < deadline) await new Promise((r) => setTimeout(r, 50));
  return { proc, data };
};

const hmac = (tokenHex, text) => crypto.createHmac("sha256", Buffer.from(tokenHex, "hex")).update(text).digest("hex");
/** The window's handshake with a pairing: hello, auth, the app's ready (with the mac that proves it holds the token). */
async function auth(origin, id, token, wrongToken = false) {
  const ws = await wsConnect({ port: PORT, origin });
  const hello = await ws.msg("hello");
  const mine = crypto.randomBytes(16).toString("hex");
  ws.send({ t: "auth", id, nonce: mine, mac: hmac(wrongToken ? "00".repeat(32) : token, `client|${hello.nonce}|${mine}`) });
  const r = await ws.msg("ready");
  ws.mac = r.mac === hmac(token, `bridge|${mine}|${hello.nonce}`);
  ws.answer = r;
  return ws;
}

try {
  const { proc, data } = await run("window", { DAW_BRIDGE_APP_ORIGIN: APP, DAW_BRIDGE_SONGS: path.join(tmp, "window", "Music", "Togeda") }, PORT);
  const file = path.join(data, "app-link.json");
  ok(fs.existsSync(file), "the app writes app-link.json once it listens");
  const link = JSON.parse(fs.readFileSync(file, "utf8"));
  ok(link.port === PORT && link.origin === APP && /^[0-9a-f]{16}$/.test(link.id) && /^[0-9a-f]{64}$/.test(link.token), "it holds port, origin, pairing id and token");
  if (process.platform !== "win32") ok((fs.statSync(file).mode & 0o077) === 0, "only this user can read it (mode 0600)");
  const pairings = JSON.parse(fs.readFileSync(path.join(data, "pairings.json"), "utf8"));
  ok(pairings.some((p) => p.id === link.id && p.token === link.token && p.origin === APP), "it is the window's own pairing, the one the page gets");

  const win = await auth(APP, link.id, link.token);
  ok(win.answer.t === "ready" && win.mac, "a program with the file is let in as the window, and the app proves it holds the token");
  win.send({ t: "mediaKey", req: 1 });
  const key = await win.next((m) => m.req === 1);
  ok(key.t === "mediaKey" && /^[0-9a-f]{64}$/.test(key.key), "it gets the window's media key");
  win.send({ t: "nativeOn", project: "applink-test" });
  ok((await win.msg("native")).on === true, "it can turn Native on");

  const again = await auth(APP, link.id, link.token);
  ok(again.mac, "and again, with a new nonce");

  const wrong = await auth(APP, link.id, link.token, true).catch(() => null);
  ok(wrong && wrong.answer.t === "error" && wrong.answer.code === "unpaired", "a wrong token is refused");
  const browser = await auth(BROWSER, link.id, link.token).catch(() => null);
  ok(browser && browser.answer.t === "error" && browser.answer.code === "unpaired", "the file's pairing is no good from a browser's origin");
  const stranger = await wsConnect({ port: PORT, origin: "https://evil.example" });
  ok(stranger.status?.includes("403"), "another origin doesn't get a connection");

  win.close();
  proc.kill();

  const bare = await run("bare", {}, PORT + 100);
  ok(!fs.existsSync(path.join(bare.data, "app-link.json")), "an app without a window writes no link");
  bare.proc.kill();
} catch (e) {
  ok(false, `threw: ${e.stack ?? e}`);
}
fs.rmSync(tmp, { recursive: true, force: true });
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
