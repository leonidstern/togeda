// A running `togeda serve` takes the command (Leo 2026-11-28, headless speed rec 1): the launcher hands the
// command line, its folder, the agent's name and any stdin to the server that already holds the code and the
// open projects, instead of starting the CLI again. Only a server running this same bundle (path and time
// in ~/.togeda/serve-<bundle hash>.json); anything else, or no answer, and the command runs here as before.
// TOGEDA_NO_SERVE=1 never hands over.
import { createHash } from "node:crypto";
import { closeSync, mkdirSync, openSync, readFileSync, rmSync, statSync, writeSync } from "node:fs";
import { connect } from "node:net"; // not node:http: about 8 ms less to load, for a request this plain
import { homedir } from "node:os";
import { dirname, join } from "node:path";

const LOCAL = new Set(["serve", "watch", "tui"]);
// Settings that only name the run or change what goes to the server's own log: anything else in TOGEDA_* or DAW_*
// (TOGEDA_FRESH_PRINTS, TOGEDA_PLUGIN_HOST, a test's folders) must match the server's, else the command runs here.
const PASSED = new Set(["TOGEDA_AGENT", "TOGEDA_AGENT_ICON", "TOGEDA_THREAD", "TOGEDA_GUARD", "TOGEDA_ASK", "TOGEDA_DEBUG", "TOGEDA_HOST_LOG", "TOGEDA_NO_SERVE", "TOGEDA_AUTOSERVE", "TOGEDA_SERVE_IDLE", "TOGEDA_SHIM"]);

/** The settings a server runs with, as one string (the same on both sides). */
export function envKey(env = process.env) {
  return createHash("sha1").update(JSON.stringify(Object.keys(env).filter((k) => /^(TOGEDA|DAW)_/.test(k) && !PASSED.has(k)).sort().map((k) => [k, env[k]]))).digest("hex").slice(0, 12);
}
/** Where a server of this bundle says where it listens, and the lock a launcher takes to start one. */
export function servePaths(bundle) {
  const base = join(homedir(), ".togeda", `serve-${createHash("sha1").update(bundle).digest("hex").slice(0, 12)}`);
  return { note: `${base}.json`, starting: `${base}.starting`, log: `${base}.log` };
}
const alive = (pid) => { try { process.kill(pid, 0); return true; } catch (e) { return e?.code === "EPERM"; } };
/** This bundle's live server, or null. */
function liveServe(bundle) {
  let s;
  try { s = JSON.parse(readFileSync(servePaths(bundle).note, "utf8")); } catch { return null; }
  try { if (s.bundle !== bundle || s.mtime !== statSync(bundle).mtimeMs || !alive(s.pid)) return null; } catch { return null; }
  return s;
}

/**
 * Serve starts by itself (Leo 2026-11-29, "recs" on the headless speed outline, option 1): a command that finds no
 * server of its bundle starts one in the background (`serve --auto --idle 30`: it ends after 30 idle minutes, or
 * once the bundle is rebuilt) and runs here meanwhile; the next commands go through it. Not when one of another
 * setting runs (a test's), nor with TOGEDA_NO_SERVE=1 or TOGEDA_AUTOSERVE=0.
 */
export async function startServe(argv, bundle, launcher) {
  if (process.env.TOGEDA_NO_SERVE || process.env.TOGEDA_AUTOSERVE === "0" || !argv[0] || LOCAL.has(argv[0]) || ["help", "guide", "--help", "-h"].includes(argv[0])) return;
  if (liveServe(bundle)) return;
  const { starting, log } = servePaths(bundle);
  try {
    mkdirSync(dirname(starting), { recursive: true });
    // One launcher starts it: the lock, unless a start 20 s ago never came up.
    try { if (Date.now() - statSync(starting).mtimeMs > 20_000) rmSync(starting, { force: true }); } catch { /* none */ }
    const fd = openSync(starting, "wx");
    writeSync(fd, String(process.pid));
    closeSync(fd);
  } catch { return; }
  try {
    const out = openSync(log, "a");
    const env = { ...process.env };
    for (const k of ["TOGEDA_AGENT", "TOGEDA_AGENT_ICON", "TOGEDA_THREAD", "TOGEDA_GUARD", "TOGEDA_ASK"]) delete env[k];
    const { spawn } = await import("node:child_process"); // only when starting one: every other command loads less
    const child = spawn(process.execPath, [launcher, "serve", "--auto", "--idle", process.env.TOGEDA_SERVE_IDLE ?? "30"], { detached: true, stdio: ["ignore", out, out], env, cwd: homedir() });
    child.unref();
    closeSync(out);
  } catch { rmSync(starting, { force: true }); }
}

/** The server's answer, or null to run here. */
export async function viaServe(argv, bundle) {
  if (process.env.TOGEDA_NO_SERVE || LOCAL.has(argv[0])) return null;
  const s = liveServe(bundle);
  // A serve without a key is from before the guardrails (rec 1): run here rather than talk to it.
  if (!s || typeof s.key !== "string" || (s.env !== undefined && s.env !== envKey())) return null;
  const stdin = argv.includes("-") && !process.stdin.isTTY ? readFileSync(0, "utf8") : undefined;
  const env = Object.fromEntries(["TOGEDA_AGENT", "TOGEDA_AGENT_ICON", "TOGEDA_THREAD", "TOGEDA_GUARD", "TOGEDA_ASK"].filter((k) => process.env[k]).map((k) => [k, process.env[k]]));
  const body = JSON.stringify({ args: argv, cwd: process.cwd(), env, ...(stdin !== undefined ? { stdin } : {}) });
  return new Promise((ok) => {
    const sock = connect(s.port, "127.0.0.1");
    const chunks = [];
    // write, not end: a half-closed socket makes Node's server drop a long command's answer (a bounce).
    sock.on("connect", () => sock.write(`POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nX-Togeda-Key: ${s.key}\r\nContent-Length: ${Buffer.byteLength(body)}\r\nConnection: close\r\n\r\n${body}`));
    sock.on("data", (d) => chunks.push(d));
    sock.on("error", () => ok(null)); // gone meanwhile: run here
    sock.on("end", () => {
      const raw = Buffer.concat(chunks).toString("utf8"), cut = raw.indexOf("\r\n\r\n");
      const status = Number(raw.slice(9, 12));
      if (cut < 0 || !status) return ok(null);
      let rest = raw.slice(cut + 4);
      // A failed command's exit code (errors.ts) rides in x-togeda-exit; 1 from a serve that doesn't send it.
      const exit = status === 200 ? 0 : Number(/\r\nx-togeda-exit: (\d+)/i.exec(raw.slice(0, cut))?.[1] ?? 1);
      // Node answers chunked: join the chunks.
      if (/\r\ntransfer-encoding: chunked/i.test(raw.slice(0, cut))) {
        let outText = "";
        for (;;) { const nl = rest.indexOf("\r\n"), n = parseInt(rest.slice(0, nl), 16); if (!n) break; const start = nl + 2; outText += Buffer.from(rest.slice(start)).subarray(0, n).toString("utf8"); rest = Buffer.from(rest.slice(start)).subarray(n + 2).toString("utf8"); }
        return ok({ code: exit, out: outText });
      }
      ok({ code: exit, out: rest });
    });
  });
}
