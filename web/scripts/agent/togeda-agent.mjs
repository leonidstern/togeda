#!/usr/bin/env node
// togeda-agent: Togeda for agents, with no screen. Each agent gets its own
// Togeda (the Mac app with DAW_HEADLESS: no window on screen, no Dock icon,
// never in front), its own ports and data folder, beside the person's own
// Togeda. Docs: docs/dev/agents.md.
//
//   togeda-agent start [--name a1] [--plugins test|au,vst3,clap] [--songs <dir>] [--idle <minutes>]
//   togeda-agent <op> [args…] [--name a1]     ops: togeda-agent help
//   togeda-agent quit [--name a1] | list   (quit ends that agent's Togeda; stop is the transport)
//
// TOGEDA_APP: a local build of the app (release builds have no driver); by
// default build-bridge/Togeda.app of this checkout. Its page is the web build
// in DAW_BRIDGE_WEB_DIR (default web/dist).
import { spawn } from "node:child_process";
import { chmodSync, closeSync, existsSync, mkdirSync, openSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { randomBytes, timingSafeEqual } from "node:crypto";
import { createServer } from "node:net";
import { createServer as httpServer } from "node:http";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const ROOT = resolve(HERE, "../../..");
const HOME = process.env.TOGEDA_AGENTS ?? join(homedir(), ".togeda-agents");

const argv = process.argv.slice(2);
const flags = {}, rest = [];
for (let i = 0; i < argv.length; i++) {
  const a = argv[i];
  if (a.startsWith("--")) { const k = a.slice(2); flags[k] = argv[i + 1] && !argv[i + 1].startsWith("--") ? argv[++i] : true; } else rest.push(a);
}
let name = String(flags.name ?? process.env.TOGEDA_AGENT ?? "default");
const infoPath = (n) => join(HOME, n, "agent.json");
const out = (v) => process.stdout.write((typeof v === "string" ? v : JSON.stringify(v, null, 2)) + "\n");

const freePort = () => new Promise((ok, err) => { const s = createServer(); s.listen(0, "127.0.0.1", () => { const p = s.address().port; s.close(() => ok(p)); }); s.on("error", err); });

/** The env for one agent's Togeda: its folder, free ports, the app and web build. */
async function agentEnv(n, opts) {
  const dir = join(HOME, n);
  mkdirSync(dir, { recursive: true });
  const app = process.env.TOGEDA_APP ?? join(ROOT, "build-bridge/Togeda.app");
  if (!existsSync(app)) throw new Error(`no Togeda app at ${app}: build it (docs/dev/agents.md) or set TOGEDA_APP`);
  return {
    ...process.env,
    TOGEDA_APP: app,
    DAW_HEADLESS: "1",
    APP_DIR: dir,
    APP_CONTROL_PORT: String(await freePort()),
    APP_BRIDGE_PORT: String(await freePort()),
    APP_PAGE_PORT: String(await freePort()),
    ...(opts.songs ? { APP_SONGS: resolve(String(opts.songs)) } : {}),
    DAW_BRIDGE_FORMATS: String(opts.plugins ?? process.env.DAW_BRIDGE_FORMATS ?? "test"),
    DAW_BRIDGE_NATIVE_OUT: opts.sound ? "" : "null",  // silent unless --sound: agents don't play through the speakers
    ...(opts.idle ? { TOGEDA_AGENT_IDLE_MIN: String(opts.idle) } : {}),
    DAW_BRIDGE_WEB_DIR: process.env.DAW_BRIDGE_WEB_DIR ?? join(ROOT, "web/dist"),
  };
}

/** Takes a call's arguments as an op's fields. */
function fieldsOf(op, args) {
  const { OPS } = OPS_CACHE;
  const spec = OPS[op]?.args ?? [];
  const f = { ...flags };
  delete f.name;
  spec.forEach((a, i) => {
    const key = a.replace(/[.?]+$/, "");
    if (a.endsWith("...")) f[key] = args.slice(i);
    else if (args[i] !== undefined) f[key] = args[i];
  });
  return f;
}
let OPS_CACHE = null;

/** Quits the agent's Togeda: asked first, then ended (a hidden window can't answer a Quit alert). */
let stopping = false;
/** Removes this agent's registration, only when this process wrote it (a second start must not wipe the first's). */
function unregister() {
  try { if (JSON.parse(readFileSync(infoPath(name), "utf8")).pid === process.pid) rmSync(infoPath(name), { force: true }); } catch {}
}
async function stopApp(a) {
  stopping = true;
  unregister();
  void a.quit();
  for (let i = 0; i < 30 && a.proc.exitCode === null; i++) await new Promise((r) => setTimeout(r, 100));
  if (a.proc.exitCode === null) a.proc.kill("SIGTERM");
  for (let i = 0; i < 20 && a.proc.exitCode === null; i++) await new Promise((r) => setTimeout(r, 100));
  if (a.proc.exitCode === null) a.proc.kill("SIGKILL");
}

async function serve() {
  // This process holds the app: ../app/driver.mjs reads its ports from the env at import.
  const { run, OPS } = await import("./ops.mjs");
  const { app } = await import("../app/driver.mjs");
  const a = await app();
  // --idle <minutes>: quits by itself after that long with no command (the bounce app: togeda.ts bounceInApp).
  let lastUse = Date.now();
  const idle = Number(process.env.TOGEDA_AGENT_IDLE_MIN ?? 0);
  if (idle > 0) setInterval(() => { if (Date.now() - lastUse > idle * 60_000) void stopApp(a).then(() => process.exit(0)); }, 30_000).unref?.();
  // Every request carries this token, kept in agent.json (owner-only): a loopback port alone
  // doesn't say who is calling, and `quit` ends the agent.
  const token = randomBytes(24).toString("hex");
  const tokenOk = (given) => { const x = Buffer.from(String(given ?? "")), y = Buffer.from(token); return x.length === y.length && timingSafeEqual(x, y); };
  // One op at a time: a state check (is it playing?) and the key press it decides must not interleave with another call's.
  let queue = Promise.resolve();
  const server = httpServer(async (req, res) => {
    if (!tokenOk(req.headers["x-agent-token"])) { res.statusCode = 401; res.end(JSON.stringify({ ok: false, error: "not allowed: missing or wrong agent token" })); return; }
    lastUse = Date.now();
    let body = "";
    for await (const c of req) body += c;
    try {
      const { op, fields } = JSON.parse(body || "{}");
      if (op === "quit") { await stopApp(a); res.end(JSON.stringify({ ok: true, result: "stopped" })); setTimeout(() => process.exit(0), 100); return; }
      const job = queue.then(() => run(op, fields));
      queue = job.then(() => {}, () => {});
      const result = await job;
      res.end(JSON.stringify({ ok: true, result }));
    } catch (e) { res.end(JSON.stringify({ ok: false, error: String(e?.message ?? e) })); }
  });
  server.listen(0, "127.0.0.1", () => {
    const file = infoPath(name);
    writeFileSync(file, JSON.stringify({ name, port: server.address().port, token, pid: process.pid, app: a.proc.pid, dir: a.dir, ops: Object.keys(OPS), started: new Date().toISOString() }), { mode: 0o600 });
    try { chmodSync(file, 0o600); chmodSync(join(HOME, name), 0o700); } catch {}
  });
  a.proc.on("exit", () => { if (stopping) return; unregister(); process.exit(1); });
  for (const s of ["SIGINT", "SIGTERM"]) process.on(s, () => void stopApp(a).then(() => process.exit(0)));
}

async function send(n, op, fields) {
  if (!existsSync(infoPath(n))) throw new Error(`no agent "${n}": togeda-agent start --name ${n}`);
  const { port, token } = JSON.parse(readFileSync(infoPath(n), "utf8"));
  const r = await fetch(`http://127.0.0.1:${port}/`, { method: "POST", headers: { "x-agent-token": token ?? "" }, body: JSON.stringify({ op, fields }) }).then((x) => x.json());
  if (!r.ok) throw new Error(r.error);
  return r.result;
}

/** Takes the name before anything spawns (an exclusive file: two starts of one name can't both pass). */
function reserveName() {
  mkdirSync(join(HOME, name), { recursive: true, mode: 0o700 });
  const lock = join(HOME, name, "start.lock");
  for (let tries = 0; tries < 2; tries++) {
    try { const fd = openSync(lock, "wx"); writeFileSync(fd, String(process.pid)); closeSync(fd); return () => rmSync(lock, { force: true }); } catch (e) {
      if (e?.code !== "EEXIST") throw e;
      let owner = 0;
      try { owner = Number(readFileSync(lock, "utf8")); } catch {}
      let alive = false;
      try { if (owner) { process.kill(owner, 0); alive = true; } } catch {}
      if (alive) throw new Error(`agent "${name}" is starting (pid ${owner})`);
      rmSync(lock, { force: true });
    }
  }
  throw new Error(`agent "${name}" is starting`);
}

async function start() {
  const release = reserveName();
  try { await startLocked(); } finally { release(); }
}

async function startLocked() {
  if (existsSync(infoPath(name))) {
    const info = JSON.parse(readFileSync(infoPath(name), "utf8"));
    try { process.kill(info.pid, 0); return out(`agent "${name}" already runs (pid ${info.pid})`); } catch { rmSync(infoPath(name), { force: true }); }
  }
  const env = await agentEnv(name, flags);
  const log = join(HOME, name, "agent.log");
  const fd = openSync(log, "w");
  const child = spawn(process.execPath, [fileURLToPath(import.meta.url), "serve", "--name", name], { env, detached: true, stdio: ["ignore", fd, fd] });
  child.unref();
  for (let i = 0; i < 300; i++) {
    await new Promise((r) => setTimeout(r, 200));
    if (existsSync(infoPath(name))) {
      const s = await send(name, "status", {}).catch(() => null);
      if (s) return out({ agent: name, ...s, folder: join(HOME, name) });
    }
    if (child.exitCode !== null) break;
  }
  throw new Error(`agent "${name}" didn't start; see ${log}:\n${existsSync(log) ? readFileSync(log, "utf8").slice(-1500) : ""}`);
}

const cmd = rest[0] ?? "help";
try {
  if (cmd === "serve") await serve();
  else if (cmd === "start") await start();
  else if (cmd === "list") {
    const rows = existsSync(HOME) ? readdirSync(HOME).filter((n) => existsSync(infoPath(n))).map((n) => JSON.parse(readFileSync(infoPath(n), "utf8"))) : [];
    out(rows.length ? rows.map((r) => `${r.name}  pid ${r.pid}  since ${r.started}  ${r.dir}`).join("\n") : "no agents running");
  } else if (cmd === "quit") out(await send(name, "quit", {}));
  else if (cmd === "help") {
    OPS_CACHE = await import("./ops.mjs");
    out(["togeda-agent start [--name a1] [--plugins test|au,vst3,clap] [--songs <dir>] [--sound]", "togeda-agent quit|list   (quit ends the agent; stop stops playback)", "", "ops (togeda-agent <op> … --name a1):",
      ...Object.entries(OPS_CACHE.OPS).map(([k, o]) => `  ${[k, ...(o.args ?? [])].join(" ").padEnd(22)} ${o.help}`)].join("\n"));
  } else {
    OPS_CACHE = await import("./ops.mjs");
    out(await send(name, cmd, fieldsOf(cmd, rest.slice(1))));
  }
} catch (e) {
  process.stderr.write(`${e?.message ?? e}\n`);
  process.exit(1);
}
