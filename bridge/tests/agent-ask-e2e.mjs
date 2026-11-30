// Ask Agent (core/Bridge.cpp handleAgents): daw-bridge-headless with a window
// origin, a songs folder and its own HOME, where a stand-in `claude` and
// `togeda` sit in ~/.togeda/bin. The window asks about a comment: the app
// runs claude in the project's folder with the comment in its task, only the
// togeda commands allowed, and says how it ended with the session; asking
// again in the thread resumes it; no claude says how to get it; a browser,
// a bad thread id or a project with no folder can't ask.
//
//   node bridge/tests/agent-ask-e2e.mjs <path to daw-bridge-headless>
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { connect as wsConnect } from "./ws.mjs";

const bin = process.argv[2];
const PORT = 47917 + Number(process.env.BRIDGE_TEST_PORT_SHIFT ?? 0);  // its own: song-folders-e2e has 47916
const APP = "http://127.0.0.1:47801";
const BROWSER = "http://localhost:5173";
const CODE = "626262";

let failures = 0;
const ok = (cond, what) => {
  console.log(`${cond ? "ok  " : "FAIL"} ${what}`);
  if (!cond) failures++;
};

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-agent-"));
const home = path.join(tmp, "home"), data = path.join(tmp, "data"), songs = path.join(home, "Music", "Togeda"), tools = path.join(home, ".togeda", "bin");
fs.mkdirSync(data, { recursive: true });
fs.mkdirSync(tools, { recursive: true });
const seen = path.join(tmp, "seen.txt");
// The stand-ins: claude writes where it ran and what it was given, answers as claude -p --output-format json does.
const fakeClaude = `#!/bin/sh
{ echo "cwd=$(pwd)"; echo "agent=$TOGEDA_AGENT"; echo "guard=$TOGEDA_GUARD"; echo "ask=$TOGEDA_ASK"; for a in "$@"; do printf 'arg=%s\\n' "$a"; done; } > ${JSON.stringify(seen)}
case "$*" in *"--resume"*) s="11111111-2222-3333-4444-555555555555" ;; *) s="aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee" ;; esac
echo "{\\"type\\":\\"result\\",\\"is_error\\":false,\\"result\\":\\"done\\",\\"session_id\\":\\"$s\\"}"
`;
fs.writeFileSync(path.join(tools, "togeda"), "#!/bin/sh\n[ \"$1\" = agent-brief ] && echo 'THE BRIEF: every command' && exit 0\necho togeda\n", { mode: 0o755 });

const proc = spawn(bin, [], {
  env: { ...process.env, PATH: "/usr/bin:/bin:/usr/sbin:/sbin", HOME: home, DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(PORT), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_ORIGINS: BROWSER,
    DAW_BRIDGE_APP_ORIGIN: APP, DAW_BRIDGE_SONGS: songs, DAW_BRIDGE_FORMATS: "test" },
  stdio: ["ignore", "pipe", "pipe"],
});
let log = "";
proc.stdout.on("data", (d) => { log += d; });
proc.stderr.on("data", (d) => { log += d; });
const deadline = Date.now() + 15000;
while (!log.includes("listening") && Date.now() < deadline) await new Promise((r) => setTimeout(r, 50));

async function paired(origin) {
  const ws = await wsConnect({ port: PORT, data, origin });
  await ws.msg("hello");
  ws.send({ t: "pair", code: CODE, name: origin });
  await ws.msg("paired");
  await ws.msg("ready");
  return ws;
}
let req = 1;
async function ask(ws, m) {
  const r = req++;
  ws.send({ ...m, req: r });
  return ws.next((x) => x.req === r, false, 5000);
}
const done = (ws, thread) => ws.next((x) => x.t === "agentDone" && x.thread === thread, false, 20000);

try {
  const app = await paired(APP);
  const browser = await paired(BROWSER);
  const opened = await ask(app, { t: "songOpen", project: "p1", name: "Night Drive" });
  const dir = opened.folder;

  const refused = await ask(browser, { t: "agentAsk", project: "p1", thread: "abc123", text: "louder" });
  ok(refused.t === "error" && refused.code === "unsupported", "a browser can't ask an agent");
  const badId = await ask(app, { t: "agentAsk", project: "p1", thread: "../x", text: "louder" });
  ok(badId.t === "error" && badId.code === "bad-request", "a bad thread id is refused");
  const noFolder = await ask(app, { t: "agentAsk", project: "p9", thread: "abc123", text: "louder" });
  ok(noFolder.t === "error" && noFolder.code === "song-folder", "a project with no folder can't ask");

  // No claude on this Mac (only the stand-in togeda).
  let s = await ask(app, { t: "agentAsk", project: "p1", thread: "K9P7Rq_t-1", text: "make the hats busier" });
  let d = await done(app, "K9P7Rq_t-1");
  ok(s.t === "agentStarted" && !d.ok && /Claude Code isn't installed/.test(d.message ?? ""), "without claude: says how to get it");

  fs.writeFileSync(path.join(tools, "claude"), fakeClaude, { mode: 0o755 });
  s = await ask(app, { t: "agentAsk", project: "p1", thread: "K9P7Rq_t-1", text: "make the hats busier" });
  d = await done(app, "K9P7Rq_t-1");
  const lines = fs.readFileSync(seen, "utf8").split("\n");
  const args = lines.filter((l) => l.startsWith("arg=")).map((l) => l.slice(4));
  ok(s.t === "agentStarted" && d.ok && d.session === "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee" && d.project === "p1", "claude ran: done, with its session");
  ok(lines.includes(`cwd=${fs.realpathSync(dir)}`) || lines.includes(`cwd=${dir}`), "in the project's folder");
  ok(lines.includes("agent=claude"), "edits named as claude's");
  ok(args[0] === "-p" && args[1].includes("make the hats busier") && args[1].includes("togeda reply . K9P7Rq_t-1 --done"), "the comment and its thread in the task");
  ok(args.includes("--allowedTools") && args.includes("Bash(togeda:*)") && !args.some((a) => a === "Bash" || a === "Bash(*)"), "only the togeda command line allowed");
  ok(args.includes("--tools") && args[args.indexOf("--tools") + 1] === "Bash,Read" && !args.includes("--resume"), "only Bash and Read (no web, no Edit), a new session");
  // Guardrails rec 2: sealed from the person's own Claude Code settings and MCP servers; anything else refused.
  ok(args.includes("--setting-sources") && args[args.indexOf("--setting-sources") + 1] === "" && args.includes("--strict-mcp-config")
    && args[args.indexOf("--permission-mode") + 1] === "dontAsk" && args.includes("Read(./**)"), "sealed: no user settings or MCP servers, dontAsk");
  // Recs 3-5: every togeda command of the run is guarded to this folder and checked against the person's words.
  ok((lines.includes(`guard=${fs.realpathSync(dir)}`) || lines.includes(`guard=${dir}`)) && lines.includes("ask=make the hats busier"), "guarded to the project, with the ask");
  ok(args[args.indexOf("--append-system-prompt") + 1] === "THE BRIEF: every command", "the agent-brief (guide and every command) as its system prompt");

  s = await ask(app, { t: "agentAsk", project: "p1", thread: "K9P7Rq_t-1", text: "a bit less", resume: d.session });
  d = await done(app, "K9P7Rq_t-1");
  const again = fs.readFileSync(seen, "utf8").split("\n").filter((l) => l.startsWith("arg=")).map((l) => l.slice(4));
  ok(d.ok && again.includes("--resume") && again[again.indexOf("--resume") + 1] === "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee", "asking again in the thread resumes its session");
  const evil = await ask(app, { t: "agentAsk", project: "p1", thread: "K9P7Rq_t-1", text: "x", resume: "a; rm -rf ~" });
  ok(evil.t === "error", "a session id that isn't one is refused");
} catch (e) {
  console.log(`FAIL ${e?.message ?? e}`);
  failures++;
} finally {
  proc.kill();
  fs.rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
