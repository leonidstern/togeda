#!/usr/bin/env node
// A stand-in for the Togeda window, for parity/run.mjs: node fakewindow.mjs <project folder> <mode>
// It keeps the folder's heartbeat (.togeda-window: this process's id and the time, every 500 ms) and answers the inbox
// (.togeda-inbox/<id>.flush and <id>.ask) with <id>.done, the way the app does. Modes:
//   ok     answers a "selection" and a "show" ask (the show answer names the ask as it was written, byte for byte)
//   dirty  as ok, with the heartbeat saying there are unsaved edits (so a run asks for a flush first)
//   text   answers every ask with a plain text (the window's own error words)
//   old    the heartbeat says the page takes no asks (inbox: false)
//   quiet  never answers (a run waits its 10 s)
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
setInterval(() => {
  if (mode === "quiet") return;
  for (const n of readdirSync(box)) {
    const f = join(box, n), id = n.replace(/\.[^.]+$/, "");
    if (n.endsWith(".flush")) { rmSync(f, { force: true }); writeFileSync(join(box, `${id}.done`), "ok"); }
    else if (n.endsWith(".ask") && existsSync(f)) {
      const ask = JSON.parse(readFileSync(f, "utf8"));
      rmSync(f, { force: true });
      writeFileSync(join(box, `${id}.done`), answer(ask));
    }
  }
}, 15);
