// Comments on pieces for agents (Leo 2026-11-29, "do recs" 1-4 on the comment menu page), with no window:
//
// 2. a comment points at notes or a plug-in; `togeda comments` lists the piece and the command that reads it,
//    the pin follows the notes, `notes --ids` reads just those; a piece an older page can't read is dropped, not
//    the comment (peer.ts);
// 3. the comment keeps the version it was written on: `diff --comment` says what changed since;
// 4. an asked agent's commits carry its thread (TOGEDA_THREAD → "(re: comment <id>)"), which agentEdits reads
//    back as the edit's thread, so the window shows its Revert and Keep in that thread.
//
//   node web/scripts/comment-pieces-test.mjs   (from the repo; about 5 s)
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const CLI = join(HERE, "headless", "togeda.mjs");
const tmp = mkdtempSync(join(tmpdir(), "togeda-pieces-"));
let failures = 0;
const ok = (cond, what) => { console.log(`${cond ? "ok  " : "FAIL"} ${what}`); if (!cond) failures++; };
const togeda = (env, ...args) => execFileSync(process.execPath, [CLI, ...args], { encoding: "utf8", env: { ...process.env, TOGEDA_AGENT: "test", ...env } }).trim();
const t = (...args) => togeda({}, ...args);
const json = (...args) => JSON.parse(t(...args, "--json")).result;
const fails = (...args) => { try { execFileSync(process.execPath, [CLI, ...args], { stdio: "pipe", env: { ...process.env, TOGEDA_AGENT: "test" } }); return false; } catch { return true; } };

try {
  // ---------- The command line ----------
  const P = join(tmp, "Pieces");
  t("new", P); t("midi-track", P, "Keys");
  const clip = /#(\S+)$/.exec(t("midi", P, "Keys", "--at", "2", "--bars", "2", "--notes",
    JSON.stringify([{ pitch: "C3", at: 0, length: 1 }, { pitch: "E3", at: 1, length: 1 }, { pitch: "G3", at: 4, length: 1 }])))[1];
  const notes = json("notes", P, `#${clip}`), two = notes.slice(0, 2).map((n) => n.id);
  const id = t("comment", P, "too busy here", "--notes", `#${clip}:${two.join(",")}`).split(" ")[1];
  let c = JSON.parse(t("comments", P)).find((x) => x.id === id);
  ok(c?.piece === `2 notes in #${clip} (Keys, MIDI)` && c.read === `togeda notes . #${clip} --ids ${two.join(",")}`, `comments: the piece and the command that reads it (${c?.piece})`);
  ok(c?.where.from === "2.1.1" && c.where.to === "2.3.1", `the place is the notes' own, first start to last end (${c?.where.from} to ${c?.where.to})`);
  ok(JSON.stringify(json("notes", P, `#${clip}`, "--ids", two.join(",")).map((n) => n.pitch)) === '["C3","E3"]', "notes --ids reads just those notes");
  ok(c?.heard === `togeda diff . --comment ${id}` && t("diff", P, "--comment", id) === "no changes", "the comment keeps the version it was written on; nothing changed yet");
  t("notes", P, `#${clip}`, "--add", JSON.stringify([{ pitch: "B3", at: 2, length: 1 }]));
  ok(/notes: 3 → 4/.test(t("diff", P, "--comment", id)), `diff --comment: what changed since (${t("diff", P, "--comment", id)})`);
  t("notes", P, `#${clip}`, "--remove", two[0]);
  c = JSON.parse(t("comments", P)).find((x) => x.id === id);
  ok(c?.piece.startsWith("1 note in") && c.where.from === "2.2.1", `the pin follows the notes left (${c?.piece}, ${c?.where.from})`);
  ok(fails("comment", P, "x", "--notes", `#${clip}:nope`) && fails("comment", P, "x", "--fx", "1"), "comment --notes with a note that isn't there, --fx without --track: refused");
  ok(fails("diff", P, "--comment", "nope"), "diff --comment on a comment that isn't there: refused");

  // An asked agent's run names its thread on every commit (the app's TOGEDA_THREAD).
  togeda({ TOGEDA_THREAD: id }, "notes", P, `#${clip}`, "--add", JSON.stringify([{ pitch: "A3", at: 3, length: 1 }]));
  togeda({ TOGEDA_THREAD: "bad id;rm" }, "notes", P, `#${clip}`, "--add", JSON.stringify([{ pitch: "D3", at: 5, length: 1 }]));
  const hist = t("history", P).split("\n");
  ok(hist[1].endsWith(`(re: comment ${id})`) && !/re: comment/.test(hist[0]), "TOGEDA_THREAD: the run's commits carry the thread; a bad one is left off");

  // ---------- The window's side (agentEdits, peer.ts) ----------
  const loro = await import("loro-crdt/web");
  loro.initSync({ module: readFileSync(new URL("../node_modules/loro-crdt/web/loro_wasm_bg.wasm", import.meta.url)) });
  const vite = await createServer({
    root: new URL("..", import.meta.url).pathname, configFile: false, appType: "custom", logLevel: "error",
    server: { middlewareMode: true }, optimizeDeps: { noDiscovery: true, include: [] },
  });
  const { agentEdits, threadOf } = await vite.ssrLoadModule("/src/arrange/agentEdits.ts");
  const peer = await vite.ssrLoadModule("/src/arrange/peer.ts");
  await vite.close();
  ok(JSON.stringify(threadOf("notes #a1 --add 3 notes (re: comment abc123)")) === JSON.stringify({ what: "notes #a1 --add 3 notes", thread: "abc123" })
    && threadOf("notes #a1").thread === undefined, "threadOf: the thread at the end of a commit's name");
  const doc = new loro.LoroDoc(), them = new loro.LoroDoc();
  them.setPeerId(7n);
  them.getMap("meta").set("x", 1); them.commit({ message: "claude: auto . Bass vol 5=-6 (re: comment c41)" });
  them.getMap("meta").set("y", 1); them.commit({ message: "claude: fx . Bass add Pro-Q 3" });
  doc.import(them.export({ mode: "update" }));
  const eds = agentEdits(doc);
  ok(eds.length === 2 && eds.find((e) => e.thread === "c41")?.what === "auto . Bass vol 5=-6" && eds.filter((e) => e.thread).length === 1,
    "agentEdits: an asked run's edit names its thread, and the thread is out of its words");
  const base = { author: "u1", at: 1, body: "hi", mentions: [], resolved: null };
  const a = peer.valid(peer.thread, { ...base, anchor: { k: "clip", clip: "c", dt: 0, dl: null, piece: { k: "notes", ids: ["n1", "n2"] } }, heard: [{ peer: "7", counter: 3 }] }, "t1");
  const b = peer.valid(peer.thread, { ...base, anchor: { k: "time", s: 0, e: null, track: "t", piece: { k: "hologram" } } }, "t2");
  const s = peer.valid(peer.thread, { ...base, anchor: { k: "song", piece: { k: "scene", scene: "s1", name: "Drop" } } }, "t3");
  ok(a?.anchor.piece?.ids?.length === 2 && a.heard?.[0].counter === 3, "peer.ts: a comment on notes, with the version it was heard on");
  ok(b && b.anchor.k === "time" && b.anchor.piece === undefined && s?.anchor.piece?.name === "Drop", "a piece the page can't read is dropped, the comment stays; a scene's on the whole project");
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
