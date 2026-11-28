// Starts the Togeda Mac app in test mode and talks to its test driver
// (bridge/src/mac/TestControl.mm): one app per test process, on its own
// ports and data, so it runs beside the person's own Togeda.
//
// TOGEDA_APP: the app (…/Togeda.app or its Contents/MacOS/Togeda), a local
// build (release builds have no driver). The page it shows is the web build
// in DAW_BRIDGE_WEB_DIR (default web/dist, built against the local stack).
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { connect } from "../../../bridge/tests/ws.mjs";

const HERE = fileURLToPath(new URL(".", import.meta.url));
export const ports = {
  control: Number(process.env.APP_CONTROL_PORT ?? 47961),
  bridge: Number(process.env.APP_BRIDGE_PORT ?? 47962),
  page: Number(process.env.APP_PAGE_PORT ?? 47963),
};
export const appOrigin = `http://127.0.0.1:${ports.page}`;
export const BRIDGE_CODE = "246802";

/** The app binary from TOGEDA_APP, or null. */
export function appBinary() {
  const a = process.env.TOGEDA_APP;
  if (!a) return null;
  const bin = a.endsWith(".app") ? join(a, "Contents/MacOS/Togeda") : a;
  return existsSync(bin) ? bin : null;
}

let started = null;

/** The running app's driver (started once): call(op, fields), on(event, fn), dir. */
export function app() {
  started ??= start();
  return started;
}

async function start() {
  const bin = appBinary();
  if (!bin) throw new Error("TOGEDA_APP isn't a Togeda app build (local build with the test driver)");
  // APP_DIR: a folder of its own that stays (headless agents, ../agent/); else a new temporary one.
  const dir = process.env.APP_DIR || mkdtempSync(join(tmpdir(), "togeda-app-"));
  const env = {
    ...process.env,
    DAW_TEST_CONTROL: String(ports.control),
    DAW_BRIDGE_PORT: String(ports.bridge),
    DAW_APP_PORT: String(ports.page),
    DAW_BRIDGE_DATA: join(dir, "data"),
    DAW_BRIDGE_SONGS: process.env.APP_SONGS || join(dir, "Music", "Togeda"),
    DAW_TEST_DOWNLOADS: join(dir, "Downloads"),
    DAW_BRIDGE_WEB_DIR: process.env.DAW_BRIDGE_WEB_DIR ?? join(HERE, "..", "..", "dist"),
    DAW_BRIDGE_FORMATS: process.env.DAW_BRIDGE_FORMATS ?? "test",
    DAW_BRIDGE_CODE: BRIDGE_CODE,
    DAW_BRIDGE_NATIVE_OUT: process.env.DAW_BRIDGE_NATIVE_OUT ?? "null",
    DAW_BRIDGE_ORIGINS: process.env.APP_BRIDGE_ORIGINS ?? "",
  };
  for (const d of ["data", "Downloads", "Music/Togeda"]) await import("node:fs").then((fs) => fs.mkdirSync(join(dir, d), { recursive: true }));
  const proc = spawn(bin, [], { env, stdio: ["ignore", "pipe", "pipe"] });
  let log = "";
  proc.stdout.on("data", (d) => { log += d; });
  proc.stderr.on("data", (d) => { log += d; });
  process.on("exit", () => proc.kill());
  let ws = null;
  for (let i = 0; i < 100 && !ws; i++) {
    await new Promise((r) => setTimeout(r, 200));
    const c = await connect({ port: ports.control, secure: false, origin: "http://togeda-test" }).catch(() => null);
    if (c && !c.status) ws = c;
    if (proc.exitCode !== null) throw new Error(`the app quit at start:\n${log.slice(-2000)}`);
  }
  if (!ws) throw new Error(`no test driver on ${ports.control}:\n${log.slice(-2000)}`);

  let next = 1;
  const waiting = new Map();
  const listeners = new Map();
  let closed = null; // why the connection ended, once it has
  const endAll = (why) => {
    closed ??= new Error(why);
    for (const w of waiting.values()) w.err(closed);
    waiting.clear();
  };
  const pump = async () => {
    for (;;) {
      const m = await ws.next(() => true, false, 2 ** 31 - 1).catch(() => null);
      if (m === null) return endAll("the app's test driver connection closed");
      if (m.event) { for (const f of listeners.get(m.event) ?? []) f(m); continue; }
      const w = waiting.get(m.id);
      waiting.delete(m.id);
      if (w) m.ok ? w.ok(m.result) : w.err(new Error(m.error));
    }
  };
  void pump();
  proc.on("exit", () => endAll("the app quit"));
  // A call that gets no answer in `ms` (default 5 min, APP_CALL_MS) fails, and so does every call after the connection ended.
  const call = (op, fields = {}, ms = Number(process.env.APP_CALL_MS ?? 300_000)) => new Promise((ok, err) => {
    if (closed) return err(closed);
    const id = next++;
    const timer = setTimeout(() => { waiting.delete(id); err(new Error(`the app didn't answer "${op}" in ${ms} ms`)); }, ms);
    waiting.set(id, { ok: (v) => { clearTimeout(timer); ok(v); }, err: (e) => { clearTimeout(timer); err(e); } });
    try { ws.send({ id, op, ...fields }); } catch (e) { waiting.delete(id); clearTimeout(timer); err(e); }
  });
  const on = (event, f) => {
    if (!listeners.has(event)) listeners.set(event, new Set());
    listeners.get(event).add(f);
    return () => listeners.get(event).delete(f);
  };
  // The window's page starts at "/": wait until it's up.
  for (let i = 0; i < 100; i++) {
    const ready = await call("eval", { js: "return JSON.stringify(document.readyState)" }).catch(() => null);
    if (ready === "complete") break;
    await new Promise((r) => setTimeout(r, 200));
  }
  return { call, on, dir, proc, log: () => log, quit: () => call("quit", {}, 5000).catch(() => {}) };
}

/** Whether the app driver is asked for (APP_DRIVER=1 or --app) and can run. */
export const wanted = () => !!process.env.APP_DRIVER || process.argv.includes("--app");
export const readText = (p) => readFileSync(p, "utf8");
