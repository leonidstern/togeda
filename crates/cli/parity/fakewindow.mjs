#!/usr/bin/env node
// A stand-in for the Togeda window, for parity/run.mjs: node fakewindow.mjs <project folder> <mode>
// It keeps the folder's heartbeat (.togeda-window: this process's id and the time, every 500 ms) and answers the inbox
// (.togeda-inbox/<id>.flush and <id>.ask) with <id>.done, the way the app does. Modes:
//   ok     answers a "selection" and a "show" ask (the show answer names the ask as it was written, byte for byte)
//   dirty  as ok, with the heartbeat saying there are unsaved edits (so a run asks for a flush first)
//   text   answers every ask with a plain text (the window's own error words)
//   old    the heartbeat says the page takes no asks (inbox: false)
//   quiet  never answers (a run waits its 10 s; a handed edit 60 s)
// A handed edit (<id>.togeda: the project's new file) is written over the project's file, as the window brings the
// edits in and writes it, and answered "ok"; in text mode it is answered with the window's own error words instead.
import { basename } from "node:path";
import { existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [dir, mode = "ok"] = process.argv.slice(2);
const beat = join(dir, ".togeda-window"), box = join(dir, ".togeda-inbox");
mkdirSync(box, { recursive: true });
const write = () => { writeFileSync(`${beat}.part`, JSON.stringify({ pid: process.pid, at: Date.now() / 1000, inbox: mode !== "old", dirty: mode === "dirty" })); renameSync(`${beat}.part`, beat); };
write();
setInterval(write, 500);
const stop = () => { rmSync(beat, { force: true }); process.exit(0); };
process.on("SIGTERM", stop); process.on("SIGINT", stop);

const answer = (ask) => {
  if (mode === "text") return "no such bars here";
  if (ask.op === "selection") return JSON.stringify({ playhead: 3.5, playing: true, tracks: ["kick", "Sub Bass"], range: { from: "2", to: "4.2", tracks: ["kick"] }, clips: [{ name: "Kick A", track: "kick", from: "1", to: "2.2", id: "abcdefghijklmnop" }], notes: { count: 2, clip: "qrstuvwxyzabcdef", notes: [{ pitch: "C3", at: 0 }, { pitch: "E3", at: 1.5 }] } });
  if (ask.op === "show") return JSON.stringify({ shown: { from: ask.from, to: ask.to ?? ask.from, track: JSON.stringify(ask) }, playing: ask.play });
  return "unknown ask";
};
// An answer appears whole: written beside, then moved in (a reader never sees half of it).
const done = (id, text) => { const t = join(box, `${id}.done.tmp`); writeFileSync(t, text); renameSync(t, join(box, `${id}.done`)); };
setInterval(() => {
  if (mode === "quiet") return;
  for (const n of readdirSync(box)) {
    const f = join(box, n), id = n.replace(/\.[^.]+$/, "");
    if (n.endsWith(".flush")) { rmSync(f, { force: true }); done(id, "ok"); }
    else if (n.endsWith(".togeda") && existsSync(f)) {
      const bytes = readFileSync(f);
      rmSync(f, { force: true });
      if (mode === "text") { done(id, "no such bars here"); continue; }
      const own = `${basename(dir)}.togeda`, all = readdirSync(dir).filter((x) => x.endsWith(".togeda") && !x.startsWith(".")).sort();
      const target = join(dir, all.includes(own) ? own : all[0]);
      writeFileSync(`${target}.win`, bytes); renameSync(`${target}.win`, target);
      done(id, "ok");
    }
    else if (n.endsWith(".ask") && existsSync(f)) {
      const ask = JSON.parse(readFileSync(f, "utf8"));
      rmSync(f, { force: true });
      done(id, answer(ask));
    }
  }
}, 15);
