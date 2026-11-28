// Keep, Revert and Keep Take in the real app (Leo 2026-11-28, taste ear rec 2), with no sound and no window: the
// hidden app (togeda-agent, silent clock) opens a project the headless CLI made (agent edits and A/B takes on a
// comment), clicks Keep on one agent edit, Revert on another (then Cmd+Z: its record goes with the Undo), Revert
// again, and keeps take B; then `togeda taste learn` reads what the app saved in the song.
//   node web/scripts/taste-app-e2e.mjs      (needs a local app build: TOGEDA_APP or build-bridge/Togeda.app, web/dist)
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const ROOT = join(HERE, "..", "..");
const APP = process.env.TOGEDA_APP ?? join(ROOT, "build-bridge", "Togeda.app");
if (!existsSync(APP) || !existsSync(join(ROOT, "web", "dist"))) { console.log("skip: no local app build (TOGEDA_APP) or web/dist"); process.exit(0); }
const tmp = mkdtempSync(join(tmpdir(), "taste-app-"));
const env = { ...process.env, TOGEDA_APP: APP, TOGEDA_TASTE_DIR: join(tmp, "taste") };
const togeda = (...a) => execFileSync(process.execPath, [join(HERE, "headless", "togeda.mjs"), ...a], { encoding: "utf8", env }).trim();
const agent = (...a) => execFileSync(process.execPath, [join(HERE, "agent", "togeda-agent.mjs"), ...a, "--name", "taste-e2e"], { encoding: "utf8", env }).trim();
const json = (s) => JSON.parse(s.slice(s.indexOf(s.trim().startsWith("[") ? "[" : "{")));
let failures = 0;
const ok = (c, w) => { console.log(`${c ? "ok  " : "FAIL"} ${w}`); if (!c) failures++; };
const P = join(tmp, "Decide");
try {
  togeda("new", P, "--name", "Decide");
  const four = JSON.stringify([0, 1, 2, 3].flatMap((b) => [0, 1, 2, 3].map((q) => ({ pitch: 36, at: b * 4 + q, length: 0.25 }))));
  togeda("midi-track", P, "Drums", "--role", "drums", "--agent", "Claude");
  togeda("midi", P, "Drums", "--at", "1", "--bars", "4", "--name", "techno", "--notes", four, "--agent", "Claude");
  togeda("midi-track", P, "Drums 2", "--role", "drums", "--agent", "Claude");
  togeda("midi", P, "Drums 2", "--at", "5", "--bars", "4", "--name", "house", "--notes", four, "--agent", "Claude");
  togeda("midi-track", P, "Keys", "--agent", "Claude");
  togeda("midi", P, "Keys", "--at", "1", "--bars", "2", "--agent", "Claude", "--notes", '[{"pitch":"C3","at":0,"length":1},{"pitch":"E3","at":1,"length":1}]');
  togeda("comment", P, "busier keys in bars 1-2", "--track", "Keys", "--at", "1", "--to", "3", "--agent", "Leo");
  const cid = JSON.parse(togeda("comments", P, "--json")).result[0].id, clip = /#([\w-]{16})/.exec(togeda("info", P).split("Keys")[1])[1];
  togeda("takes", P, cid, `#${clip}`, "--a", '[{"pitch":"C3","at":0,"length":0.5},{"pitch":"G3","at":0.5,"length":0.5}]', "--b", '[{"pitch":"E3","at":0,"length":2}]', "--agent", "Claude");
  agent("start");
  agent("open", join(P, "Decide.togeda"));
  agent("wait", "Decide");
  // The Comments panel (already open on some setups: its menu item is then off).
  for (let i = 0; i < 10; i++) { try { agent("do", "View/Show Comments"); break; } catch { execFileSync("/bin/sleep", ["1"]); } }
  agent("wait", "busier keys in bars 1-2");
  // Each agent run's thread: its Keep button's id and the run's words (the thread around the button).
  const runs = json(agent("eval", `[...document.querySelectorAll("[data-agent-keep]")].map((e) => { let t = e; while (t.parentElement && t.parentElement.querySelectorAll("[data-agent-keep]").length === 1) t = t.parentElement; return [e.dataset.agentKeep, t.innerText.slice(0, 200)]; })`));
  ok(runs.length === 4, `the four agent runs show as threads with Keep and Revert (${runs.length})`);
  if (process.env.SHOW) console.log(JSON.stringify(runs, null, 1));
  const id = (words) => runs.find(([, t]) => t.includes(words))?.[0];
  agent("click", `[data-agent-keep="${id("midi-track Keys")}"]`);
  agent("click", `[data-agent-revert="${id("midi Keys --at")}"]`);
  agent("key", "Meta+z");  // Cmd+Z (in a hidden app, no key window: it quit the app before the App.mm fix)
  agent("click", "busier keys in bars 1-2");
  agent("click", '[data-take="B"]');
  agent("stop");
  agent("click", "[data-take-keep]");
  agent("click", `[data-agent-revert="${id("midi Drums --at 1")}"]`);
  if (process.env.SHOW) console.log(agent("text").split("\n").filter((l) => /Revert|Kept/.test(l)).join("\n"));
  execFileSync("/bin/sleep", ["15"]);  // the window saves the song a few seconds after the last edit
  const saved = join(homedir(), ".togeda-agents", "taste-e2e", "Music", "Togeda", "Decide");
  const learn = execFileSync(process.execPath, [join(HERE, "headless", "togeda.mjs"), "taste", "learn", saved], { encoding: "utf8", env, stdio: ["ignore", "pipe", "pipe"] }).trim();
  if (process.env.SHOW) console.log(learn);
  const rows = readFileSync(join(tmp, "taste", "decisions.jsonl"), "utf8").trim().split("\n").map((l) => JSON.parse(l)).filter((d) => d.what !== "marker");
  ok(rows.some((d) => d.kind === "keep" && /midi-track Keys/.test(d.what)), "Keep in the window is saved and measured");
  ok(rows.some((d) => d.kind === "revert" && /midi Drums --at 1/.test(d.what)) && !rows.some((d) => d.kind === "revert" && /midi Keys/.test(d.what)), "Revert is saved; a Revert taken back with Cmd+Z isn't");
  ok(rows.some((d) => d.kind === "take" && /^B over A/.test(d.what)), "Keep Take B is saved as B over A");
  ok(/learned from 3 decisions/.test(learn), `taste learn counts them (${(/learned from [^\n]*/.exec(learn) ?? [""])[0]})`);
} catch (e) { ok(false, `threw: ${e.message}`); } finally {
  try { agent("quit"); } catch { /* not running */ }
  rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
