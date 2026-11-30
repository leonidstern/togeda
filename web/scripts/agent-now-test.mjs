// `togeda now`, `togeda wait` and the Claude Code hooks (Leo 2026-11-30, "do recs" on keeping Claude in sync), on a
// made-up project folder: a heartbeat and the window's events as the app writes them (bridge songEvent). No app,
// browser or server; about 3 s. Run: node scripts/agent-now-test.mjs
import { spawnSync, spawn } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const NOW = fileURLToPath(new URL("./headless/now.mjs", import.meta.url));
const tmp = mkdtempSync(join(tmpdir(), "togeda-now-"));
const songs = join(tmp, "songs"), dir = join(songs, "Night Drive"), other = join(songs, "Old Song");
mkdirSync(dir, { recursive: true }); mkdirSync(other, { recursive: true });
const env = { ...process.env, TOGEDA_SONGS: songs, TOGEDA_SONGS_ONLY: "1", TOGEDA_HOME: join(tmp, "home"), TOGEDA_APP_DATA: join(tmp, "data"), CLAUDE_SETTINGS_FILE: join(tmp, "claude", "settings.json"),
  TOGEDA_WAIT_KEY: "test", CLAUDE_CODE_SESSION_ID: "", CLAUDE_SESSION_ID: "" };
let failed = 0;
const ok = (cond, what) => { console.log(`${cond ? "ok  " : "FAIL"} ${what}`); if (!cond) failed++; };
const run = (args, input = "") => {
  const r = spawnSync(process.execPath, ["-e", `import(${JSON.stringify(NOW)}).then(async (m) => { const o = await m.main(${JSON.stringify(args)}); if (o) process.stdout.write(o); }).catch((e) => { process.stderr.write(String(e.message)); process.exit(1); })`], { env, input, encoding: "utf8" });
  return { out: r.stdout, err: r.stderr, code: r.status };
};
const beat = (d = dir) => writeFileSync(join(d, ".togeda-window"), JSON.stringify({ pid: process.pid, at: Date.now() / 1000, inbox: true, dirty: false }));
const say = (e, d = dir) => appendFileSync(join(d, ".togeda-events.jsonl"), JSON.stringify({ at: Date.now(), ...e }) + "\n");

try {
  // An older project the window had once: no heartbeat.
  writeFileSync(join(other, ".togeda-events.jsonl"), JSON.stringify({ at: Date.now() - 86400_000, t: "open", name: "Old Song" }) + "\n");
  ok(run(["now"]).out.includes('"Old Song" not open now'), "no window: now names the project last open");

  beat();
  say({ t: "edit", what: "Split" }); // before the window's last open: not now's business
  say({ t: "open", name: "Night Drive", view: "arrange" });
  say({ t: "select", tracks: ["Bass"], range: { from: "17.1.1", to: "25.1.1", tracks: ["Bass", "Drums"] }, clips: 2, names: ["Verse (Bass 17.1.1)", "Hit (Drums 17.1.1)"], notes: 0 });
  say({ t: "play", bar: "17" }); say({ t: "position", bar: "18" }); say({ t: "stop", bar: "19" });
  say({ t: "edit", what: "Fade In" });
  say({ t: "comment", by: "Leo", thread: "c1", text: "bass too loud here" });
  const now = run(["now"]).out;
  ok(now.includes('"Night Drive" open in the window'), "now: the open project");
  ok(now.includes("stopped at bar 19"), "now: the playhead");
  ok(now.includes("bars 17.1.1-25.1.1 on Bass, Drums; 2 clips: Verse (Bass 17.1.1)"), "now: the selection in words");
  ok(now.includes('comment by Leo: "bass too loud here"') && now.includes("edit: Fade In"), "now: the last moves");
  ok(!now.includes("edit: Split") && !now.includes("playing bar 18"), "now: nothing before the open, no bar ticks");
  ok(JSON.parse(run(["now", "--json"]).out).selection.clips === 2, "now --json");
  ok(run(["now", "night drive"]).out.includes("Night Drive"), "now by the project's name");
  // A long play: bar ticks push the open and the selection out of what's read; the window's `here` brings them back.
  for (let i = 0; i < 6000; i++) say({ t: "position", bar: String(20 + (i % 100)) });
  say({ t: "here", name: "Night Drive", view: "session", sel: { tracks: ["Keys"], range: null, clips: 0, names: [], notes: 0 }, playing: true, bar: "25" });
  for (let i = 0; i < 100; i++) say({ t: "position", bar: "30" });
  const long = run(["now"]).out;
  ok(long.includes("Session View") && long.includes("track Keys") && long.includes("playing at bar 30"), "now after a long play: view, selection and playing from the last `here`");
  say({ t: "stop", bar: "30" });

  // wait: the first wait starts from now; bar ticks don't end it; a burst of edits ends it once, settled.
  const first = run(["wait", "--timeout", "1"]);
  ok(existsSync(join(env.TOGEDA_HOME, "seen", "test.json")), "wait: the first one marks where it began, even timed out");
  ok(first.out.includes("No new moves"), "wait: nothing new, ends at its timeout");
  const w = spawn(process.execPath, ["-e", `import(${JSON.stringify(NOW)}).then(async (m) => process.stdout.write(await m.main(["wait", "--bg"])))`], { env });
  let got = ""; w.stdout.on("data", (d) => { got += d; });
  const beating = setInterval(beat, 500);
  await new Promise((r) => setTimeout(r, 400));
  say({ t: "position", bar: "20" });
  await new Promise((r) => setTimeout(r, 900));
  ok(got === "", "wait: a bar ticking by doesn't end it");
  say({ t: "edit", what: "Move" }); await new Promise((r) => setTimeout(r, 200)); say({ t: "edit", what: "Nudge" });
  await new Promise((r) => w.on("exit", r));
  ok(got.includes('2 new in "Night Drive"') && got.includes("edit: Move") && got.includes("edit: Nudge"), "wait --bg: ends with the burst, together");
  say({ t: "view", view: "session" });
  await new Promise((r) => setTimeout(r, 700));
  const next = run(["wait", "--timeout", "3"]).out;
  ok(next.includes("switched to Session View") && !next.includes("edit: Move"), "wait: a move made between waits isn't lost, nor said twice");

  // Another project opens in the window: wait follows it.
  const w2 = spawn(process.execPath, ["-e", `import(${JSON.stringify(NOW)}).then(async (m) => process.stdout.write(await m.main(["wait", "--timeout", "5"])))`], { env });
  let got2 = ""; w2.stdout.on("data", (d) => { got2 += d; });
  await new Promise((r) => setTimeout(r, 300));
  clearInterval(beating); rmSync(join(dir, ".togeda-window"));
  const beating2 = setInterval(() => beat(other), 500); beat(other);
  say({ t: "open", name: "Old Song", view: "arrange" }, other);
  await new Promise((r) => w2.on("exit", r));
  ok(got2.includes('new in "Old Song"') && got2.includes("opened Old Song"), "wait: follows another project the window opens");
  clearInterval(beating2);

  // The hooks: installed beside other hooks, the prompt line, the start text, and taken out again.
  mkdirSync(join(tmp, "claude"), { recursive: true });
  mkdirSync(join(env.TOGEDA_HOME, "bin"), { recursive: true }); writeFileSync(join(env.TOGEDA_HOME, "bin", "togeda"), "#!/bin/sh\n");
  writeFileSync(env.CLAUDE_SETTINGS_FILE, JSON.stringify({ model: "x", hooks: { Stop: [{ hooks: [{ type: "command", command: "say hi" }] }] } }));
  env.TOGEDA_GUARD = tmp;
  ok(run(["hooks", "install"]).code === 1, "hooks install: refused in a run asked from a comment");
  delete env.TOGEDA_GUARD;
  ok(run(["hooks", "install"]).code === 0 && run(["hooks", "install"]).code === 0, "hooks install (twice)");
  const s = JSON.parse(readFileSync(env.CLAUDE_SETTINGS_FILE, "utf8"));
  ok(s.model === "x" && s.hooks.Stop.length === 1 && s.hooks.SessionStart.length === 1 && s.hooks.UserPromptSubmit.length === 1, "hooks: once each, the person's own settings kept");
  ok(s.hooks.SessionStart[0].matcher.includes("compact"), "hooks: after compaction too");
  beat(other);
  const start = run(["hook", "start"], JSON.stringify({ session_id: "s1", hook_event_name: "SessionStart" })).out;
  ok(start.includes('"Old Song" open in the window') && start.includes("togeda wait --bg"), "hook start: now and how to keep up");
  say({ t: "edit", what: "Duplicate" }, other);
  const line = run(["hook", "prompt"], JSON.stringify({ session_id: "s1" })).out;
  ok(line.startsWith('Togeda now: "Old Song"') && line.includes("since your last turn: 1 edit (Duplicate)"), "hook prompt: one line, what changed since");
  ok(!run(["hook", "prompt"], JSON.stringify({ session_id: "s1" })).out.includes("since your last turn"), "hook prompt: said once");
  rmSync(join(other, ".togeda-window"));
  ok(run(["hook", "prompt"], "{}").out === "", "hook prompt: silent with no project open");
  // Someone's own command in the same group as ours stays.
  const mixed = JSON.parse(readFileSync(env.CLAUDE_SETTINGS_FILE, "utf8"));
  mixed.hooks.UserPromptSubmit[0].hooks.push({ type: "command", command: "echo mine" }, { type: "command", command: "echo togeda hook prompt" }, { type: "command", command: "\"/bin/echo\" togeda hook prompt" });
  writeFileSync(env.CLAUDE_SETTINGS_FILE, JSON.stringify(mixed));
  run(["hooks", "install"]);
  ok(JSON.parse(readFileSync(env.CLAUDE_SETTINGS_FILE, "utf8")).hooks.UserPromptSubmit.flatMap((h) => h.hooks).filter((x) => x.command === "echo mine").length === 1, "hooks install: a command beside ours stays");
  run(["hooks", "remove"]);
  const after = JSON.parse(readFileSync(env.CLAUDE_SETTINGS_FILE, "utf8"));
  ok(!after.hooks.SessionStart && after.hooks.UserPromptSubmit?.[0]?.hooks?.map((x) => x.command).join("|") === "echo mine|echo togeda hook prompt|\"/bin/echo\" togeda hook prompt" && after.hooks.Stop.length === 1, "hooks remove: only ours go, not a command that only mentions togeda");
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
