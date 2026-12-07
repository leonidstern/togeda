// A persona round's score (options 4 and 14 of the agentic UI testing page): what the session's log says against the
// task's shortest path in tasks.md. Done or not comes from `session.sh check <task>` (the done lines, run in the
// session); the rest is counted from the log: steps it took, wrong turns (a step the editor refused, a press that
// changed nothing, an Undo), and the first wrong one.
//
//   node score.mjs <task> <session log> [done|not]   one task's line
//   node score.mjs --verify                          every task's shortest path, run fresh, must end done
//   node score.mjs --list                            the tasks (id, persona, ask)
import { readFileSync, writeFileSync, mkdtempSync, cpSync, mkdirSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { join, dirname } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "../../../..");

export function tasks() {
  const out = new Map();
  let t = null;
  for (const line of readFileSync(join(HERE, "tasks.md"), "utf8").split("\n")) {
    const h = line.match(/^## (\S+) (.+)$/);
    if (h) { t = { id: h[1], title: h[2], done: [], shortest: [] }; out.set(t.id, t); continue; }
    const kv = line.match(/^(persona|ask|done|shortest|daw): (.*)$/);
    if (!t || !kv) continue;
    if (kv[1] === "done") t.done.push(kv[2].trim());
    else if (kv[1] === "shortest") t.shortest = kv[2].split(" ; ").map((s) => s.trim()).filter(Boolean);
    else t[kv[1]] = kv[2].trim();
  }
  return out;
}

const looking = (s) => /^(state|targets|frame|shot:|expect:|keep:|same:|changed:)/.test(s);
const undoing = (s) => /^(key:cmd-z|do:Undo)$/.test(s);

const [arg, logFile, verdict] = process.argv.slice(2);
const all = tasks();
if (arg === "--list") {
  for (const t of all.values()) console.log(`${t.id}\t${t.persona}\t${t.ask}`);
} else if (arg === "--verify") {
  const bin = join(ROOT, "target/release");
  const tmp = mkdtempSync(join(tmpdir(), "persona-verify-"));
  execFileSync(join(bin, "mkproject"), [join(tmp, "made"), "--demo"]);
  let bad = 0;
  for (const t of all.values()) {
    const d = join(tmp, t.id);
    mkdirSync(join(d, "home"), { recursive: true });
    cpSync(join(tmp, "made", "Demo Song"), join(d, "Demo Song"), { recursive: true });
    writeFileSync(join(d, `${t.id}.test`), ["open: Demo Song", "size: 1440x900", ...t.shortest, ...t.done].join("\n") + "\n");
    let line;
    try { line = execFileSync(join(bin, "shots"), ["--test", join(d, `${t.id}.test`)], { env: { ...process.env, HOME: join(d, "home") }, encoding: "utf8" }); }
    catch (e) { line = String(e.stdout ?? e); }
    const ok = /^ok/m.test(line);
    if (!ok) bad++;
    console.log(`${ok ? "ok  " : "FAIL"} ${t.id}: ${t.shortest.length} steps${ok ? "" : `  ${(line.match(/^FAIL.*$/m) ?? [line.trim()])[0]}`}`);
  }
  process.exit(bad ? 1 : 0);
} else {
  const t = all.get(arg);
  if (!t || !logFile) { console.error("usage: score.mjs <task> <session log> [done|not] | --verify | --list"); process.exit(2); }
  const steps = readFileSync(logFile, "utf8").split("\n").filter(Boolean).map((l) => { const [s, r] = l.split("\t"); return { s, r: r ?? "" }; }).filter((x) => !looking(x.s));
  const wrong = steps.filter((x) => x.r.startsWith("error") || x.r === "nothing changed" || undoing(x.s));
  const first = wrong[0];
  const done = verdict ? verdict === "done" : null;
  console.log(`${t.id}: ${done === null ? "?" : done ? "done" : "NOT DONE"} · ${steps.length} steps (shortest ${t.shortest.length}) · ${wrong.length} wrong turns${first ? ` · first: ${first.s} (${first.r})` : ""}`);
}
