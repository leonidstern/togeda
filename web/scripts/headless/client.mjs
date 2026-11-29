// A running `togeda serve` takes the command (Leo 2026-11-28, headless speed rec 1): the launcher hands the
// command line, its folder, the agent's name and any stdin to the server that already holds the code and the
// open projects, instead of starting the CLI again. Only a server running this same bundle (path and time
// in ~/.togeda/serve-<bundle hash>.json); anything else, or no answer, and the command runs here as before.
// TOGEDA_NO_SERVE=1 never hands over.
import { createHash } from "node:crypto";
import { readFileSync, statSync } from "node:fs";
import { connect } from "node:net"; // not node:http: about 8 ms less to load, for a request this plain
import { homedir } from "node:os";
import { join } from "node:path";

const LOCAL = new Set(["serve", "watch"]);

/** The server's answer, or null to run here. */
export async function viaServe(argv, bundle) {
  if (process.env.TOGEDA_NO_SERVE || LOCAL.has(argv[0])) return null;
  let s;
  try { s = JSON.parse(readFileSync(join(homedir(), ".togeda", `serve-${createHash("sha1").update(bundle).digest("hex").slice(0, 12)}.json`), "utf8")); } catch { return null; }
  try {
    if (s.bundle !== bundle || s.mtime !== statSync(bundle).mtimeMs) return null;
    process.kill(s.pid, 0);
  } catch { return null; }
  const stdin = argv.includes("-") && !process.stdin.isTTY ? readFileSync(0, "utf8") : undefined;
  const env = Object.fromEntries(["TOGEDA_AGENT", "TOGEDA_AGENT_ICON", "TOGEDA_THREAD"].filter((k) => process.env[k]).map((k) => [k, process.env[k]]));
  const body = JSON.stringify({ args: argv, cwd: process.cwd(), env, ...(stdin !== undefined ? { stdin } : {}) });
  return new Promise((ok) => {
    const sock = connect(s.port, "127.0.0.1");
    const chunks = [];
    // write, not end: a half-closed socket makes Node's server drop a long command's answer (a bounce).
    sock.on("connect", () => sock.write(`POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: ${Buffer.byteLength(body)}\r\nConnection: close\r\n\r\n${body}`));
    sock.on("data", (d) => chunks.push(d));
    sock.on("error", () => ok(null)); // gone meanwhile: run here
    sock.on("end", () => {
      const raw = Buffer.concat(chunks).toString("utf8"), cut = raw.indexOf("\r\n\r\n");
      const status = Number(raw.slice(9, 12));
      if (cut < 0 || !status) return ok(null);
      let rest = raw.slice(cut + 4);
      // Node answers chunked: join the chunks.
      if (/\r\ntransfer-encoding: chunked/i.test(raw.slice(0, cut))) {
        let outText = "";
        for (;;) { const nl = rest.indexOf("\r\n"), n = parseInt(rest.slice(0, nl), 16); if (!n) break; const start = nl + 2; outText += Buffer.from(rest.slice(start)).subarray(0, n).toString("utf8"); rest = Buffer.from(rest.slice(start)).subarray(n + 2).toString("utf8"); }
        return ok({ code: status === 200 ? 0 : 1, out: outText });
      }
      ok({ code: status === 200 ? 0 : 1, out: rest });
    });
  });
}
