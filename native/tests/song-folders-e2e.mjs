// Songs in a folder (services/SongFolders.h): daw-bridge-headless with a window
// origin and a songs folder. The window's connection opens a song's folder,
// writes the song file in pieces and its audio once per hash; names are
// cleaned and nothing lands outside the folder; a rename moves the folder;
// a browser connection can't write at all.
//
//   node native/tests/song-folders-e2e.mjs <path to daw-bridge-headless>
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { connect as wsConnect } from "./ws.mjs";

const bin = process.argv[2];
const PORT = 47916 + Number(process.env.BRIDGE_TEST_PORT_SHIFT ?? 0);  // its own: midi-e2e has 47914
const APP = "http://127.0.0.1:47801";
const BROWSER = "http://localhost:5173";
const CODE = "626262";

let failures = 0;
const ok = (cond, what) => {
  console.log(`${cond ? "ok  " : "FAIL"} ${what}`);
  if (!cond) failures++;
};

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-songs-"));
const data = path.join(tmp, "data"), songs = path.join(tmp, "Music", "Togeda");
fs.mkdirSync(data, { recursive: true });
// A folder an agent made (a copy of a project, under another name), opened from the Finder at start.
const agentCopy = path.join(songs, "Agent copy (take 2)");
fs.mkdirSync(agentCopy, { recursive: true });
fs.writeFileSync(path.join(agentCopy, "Agent copy.togeda"), "an agent's copy");
const squareCopy = path.join(songs, "Agent copy (X square)");
fs.mkdirSync(squareCopy, { recursive: true });
fs.writeFileSync(path.join(squareCopy, "Agent copy.togeda"), "the same project, another folder");
// A folder in Places with a sound in it (imports straight from disk, rec 17).
const place = path.join(tmp, "Samples");
fs.mkdirSync(place, { recursive: true });
const placed = Buffer.concat([Buffer.from("RIFF"), crypto.randomBytes(5000)]);
fs.writeFileSync(path.join(place, "Kick.wav"), placed);
fs.writeFileSync(path.join(data, "settings.json"), JSON.stringify({ places: [{ id: "pl1", name: "Samples", path: place }] }));
const proc = spawn(bin, [], {
  env: { ...process.env, DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(PORT), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_ORIGINS: BROWSER,
    DAW_BRIDGE_APP_ORIGIN: APP, DAW_BRIDGE_SONGS: songs, DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_OFFER: [path.join(squareCopy, "Agent copy.togeda"), path.join(agentCopy, "Agent copy.togeda")].join(",") },
  stdio: ["ignore", "pipe", "pipe"],
});
let log = "";
proc.stdout.on("data", (d) => { log += d; });
proc.stderr.on("data", (d) => { log += d; });
const deadline = Date.now() + 15000;
while (!log.includes("listening") && Date.now() < deadline) await new Promise((r) => setTimeout(r, 50));

async function paired(origin, code) {
  const ws = await wsConnect({ port: PORT, origin });
  await ws.msg("hello");
  ws.send({ t: "pair", code, name: origin });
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
/** Writes bytes in pieces of `piece`; the last answer. */
async function put(ws, base, bytes, piece = 4 << 20) {
  let last;
  for (let o = 0; o === 0 || o < bytes.length; o += piece) {
    last = await ask(ws, { ...base, t: "songWrite", offset: o, size: bytes.length, data: bytes.subarray(o, o + piece).toString("base64") });
    if (last.t !== "songWritten" || last.skipped) break;
  }
  return last;
}
const hash = (b) => crypto.createHash("sha256").update(b).digest("hex");

try {
  const app = await paired(APP, CODE);
  // The browser pairs with the next code: the headless build keeps a fixed one.
  const browser = await paired(BROWSER, CODE);

  const refused = await ask(browser, { t: "songOpen", project: "p1", name: "Night Drive" });
  ok(refused.t === "error" && refused.code === "unsupported", "a browser can't open a song folder");

  const opened = await ask(app, { t: "songOpen", project: "p1", name: "Night Drive" });
  const dir = path.join(songs, "Night Drive");
  ok(opened.t === "song" && opened.folder === dir && opened.have.length === 0, "the window opens ~/Music/Togeda/Night Drive");
  ok(["Audio Files", "Bounced Files", "Backups"].every((d) => fs.statSync(path.join(dir, d)).isDirectory()), "with Audio Files, Bounced Files, Backups");

  const song = crypto.randomBytes(9 << 20);  // three pieces
  const w = await put(app, { project: "p1", kind: "song" }, song);
  ok(w.done && fs.readFileSync(path.join(dir, "Night Drive.togeda")).equals(song), "the song file arrives whole, in pieces");
  ok(fs.readdirSync(path.join(dir, "Backups")).length === 1, "and a backup");
  await put(app, { project: "p1", kind: "song" }, Buffer.from("again"));
  ok(fs.readdirSync(path.join(dir, "Backups")).length === 1, "no second backup within 5 minutes");

  const out = await ask(app, { t: "songWrite", project: "p1", kind: "song", offset: 5, size: 10, data: Buffer.from("x").toString("base64") });
  ok(out.t === "error", "a piece out of order is refused");

  const kick = Buffer.from("kick audio"), kick2 = Buffer.from("another kick");
  let a = await put(app, { project: "p1", kind: "audio", hash: hash(kick), name: "Kick.wav" }, kick);
  ok(a.done && fs.readFileSync(path.join(dir, "Audio Files", "Kick.wav")).equals(kick), "audio lands in Audio Files under its name");
  a = await put(app, { project: "p1", kind: "audio", hash: hash(kick2), name: "Kick.wav" }, kick2);
  ok(a.done && fs.existsSync(path.join(dir, "Audio Files", "Kick 2.wav")), "a second file with the same name is Kick 2.wav");
  a = await put(app, { project: "p1", kind: "audio", hash: hash(kick), name: "Kick.wav" }, kick);
  ok(a.skipped, "a sound already there isn't written again");

  const evil = Buffer.from("evil");
  a = await put(app, { project: "p1", kind: "audio", hash: hash(evil), name: "../../../escape.wav" }, evil);
  const files = fs.readdirSync(path.join(dir, "Audio Files"));
  ok(a.done && !fs.existsSync(path.join(tmp, "escape.wav")) && !fs.existsSync(path.join(songs, "escape.wav")) && files.some((f) => f.endsWith("escape.wav")) && !files.some((f) => f.startsWith(".")),
    "a name with ../ stays inside Audio Files, not hidden");
  const bad = await ask(app, { t: "songWrite", project: "p1", kind: "audio", hash: "../x", name: "a.wav", offset: 0, size: 1, data: "eA==" });
  ok(bad.t === "error", "a bad hash is refused");
  // Hashed off the main thread (songs' worker), answered when done: bytes that aren't their hash never land.
  const liar = await put(app, { project: "p1", kind: "audio", hash: hash(Buffer.from("something else")), name: "Liar.wav" }, Buffer.from("liar"));
  ok(liar.t === "error" && /match/.test(liar.message) && !fs.readdirSync(path.join(dir, "Audio Files")).some((f) => f.startsWith("Liar") || f.endsWith(".part")),
    "a sound that doesn't match its hash is refused and cleaned up");
  const sneaky = await ask(app, { t: "songOpen", project: "../p2", name: "x" });
  ok(sneaky.t === "error", "a project id with ../ is refused");
  const dots = await ask(app, { t: "songOpen", project: "p3", name: "../.." });
  ok(dots.t === "song" && path.dirname(dots.folder) === songs && path.basename(dots.folder) === "Untitled", "a song named ../.. is Untitled, inside the root");

  const again = await ask(app, { t: "songOpen", project: "p1", name: "Night Drive" });
  ok(again.have.length === 3, "reopening lists the sounds already there");

  const renamed = await ask(app, { t: "songOpen", project: "p1", name: "Night Drive (Mix)" });
  const dir2 = path.join(songs, "Night Drive (Mix)");
  ok(renamed.folder === dir2 && !fs.existsSync(dir) && fs.existsSync(path.join(dir2, "Night Drive (Mix).togeda")), "a renamed song moves its folder and song file");

  const twin = await ask(app, { t: "songOpen", project: "p4", name: "Night Drive (Mix)" });
  ok(twin.folder === path.join(songs, "Night Drive (Mix) 2"), "another song with the same name gets its own folder");

  // Quick copies (cloud upload pick 5): the window gets a sound's opus-v1, made here once.
  const rate = 48000, frames = rate * 3, pcm = Buffer.alloc(frames * 4);
  for (let i = 0; i < frames; i++) { const v = Math.round(Math.sin((2 * Math.PI * 330 * i) / rate) * 12000); pcm.writeInt16LE(v, i * 4); pcm.writeInt16LE(v, i * 4 + 2); }
  const head = Buffer.alloc(44);
  head.write("RIFF", 0); head.writeUInt32LE(36 + pcm.length, 4); head.write("WAVEfmt ", 8); head.writeUInt32LE(16, 16); head.writeUInt16LE(1, 20);
  head.writeUInt16LE(2, 22); head.writeUInt32LE(rate, 24); head.writeUInt32LE(rate * 4, 28); head.writeUInt16LE(4, 32); head.writeUInt16LE(16, 34);
  head.write("data", 36); head.writeUInt32LE(pcm.length, 40);
  const tone = Buffer.concat([head, pcm]);
  await ask(app, { t: "songOpen", project: "p5", name: "Quick" });
  await put(app, { project: "p5", kind: "audio", hash: hash(tone), name: "Tone.wav" }, tone);
  const t0 = Date.now();
  const quick = await ask(app, { t: "songQuick", project: "p5", hash: hash(tone), offset: 0 });
  const bytes = quick.t === "songQuick" ? Buffer.from(quick.data, "base64") : Buffer.alloc(0);
  ok(bytes.subarray(0, 4).toString() === "OPX1" && quick.size === bytes.length && bytes.length < tone.length / 4,
    `the window gets a sound's quick copy, an opus-v1 a fraction of its size (${bytes.length} bytes, ${Date.now() - t0} ms)`);
  ok(bytes.readBigUInt64LE(24) === BigInt(frames), "…as long as the sound");
  const cached = await ask(app, { t: "songQuick", project: "p5", hash: hash(tone), offset: 0 });
  ok(cached.t === "songQuick" && cached.data === quick.data, "the second time it's the same file, kept");
  const theirs = await ask(browser, { t: "songQuick", project: "p5", hash: hash(tone), offset: 0 });
  ok(theirs.t === "error" && theirs.code === "unsupported", "a browser can't ask for one");
  const none = await ask(app, { t: "songQuick", project: "p5", hash: "0".repeat(64), offset: 0 });
  ok(none.t === "error" && none.code === "missing", "only of a sound in the song's folder");

  // Lock to This Mac (cloud upload pick 8): the app makes nothing of a locked project to upload.
  const locked = await ask(app, { t: "songLock", project: "p5", on: true });
  ok(locked.t === "songLocked" && locked.locked === true, "the window locks a project to this Mac");
  const refusedQuick = await ask(app, { t: "songQuick", project: "p5", hash: hash(tone), offset: 0 });
  ok(refusedQuick.t === "error" && refusedQuick.code === "locked", "…and no quick copy of its audio comes out");
  const lockedBrowser = await ask(browser, { t: "songLock", project: "p5", on: false });
  ok(lockedBrowser.t === "error" && lockedBrowser.code === "unsupported", "a browser can't unlock it");
  const reopened = await ask(app, { t: "songOpen", project: "p5", name: "Quick" });
  ok(reopened.locked === true, "the lock is said when the folder opens");
  // Stop Sharing (pick 7): the project made from it on this Mac takes the folder, the lock too.
  const moved = await ask(app, { t: "songMove", project: "p5", to: "p6" });
  const p6 = await ask(app, { t: "songOpen", project: "p6", name: "Quick" });
  ok(moved.t === "songMoved" && p6.folder === reopened.folder && p6.have.includes(hash(tone)) && p6.locked === true,
    "Stop Sharing's project keeps the folder, its audio and its lock");
  const twice = await ask(app, { t: "songMove", project: "p5", to: "p7" });
  // Nothing left to give is no error (Leo 2026-11-28, "do recs"): Stop Sharing goes on, and p6 keeps the folder.
  const p6again = await ask(app, { t: "songOpen", project: "p6", name: "Quick" });
  ok(twice.t === "songMoved" && p6again.folder === reopened.folder, "…and the old one has none left to give: nothing moves");
  const unlocked = await ask(app, { t: "songLock", project: "p6", on: false });
  ok(unlocked.locked === false, "Unlock");

  // Edits from outside the window (headless agents, togeda.ts): seen, read, never written over.
  {
    const o = await ask(app, { t: "songOpen", project: "p8", name: "Agents" });
    const file = path.join(o.folder, "Agents.togeda");
    await put(app, { project: "p8", kind: "song" }, Buffer.from("window's song"));
    const quiet = await ask(app, { t: "songCheck", project: "p8" });
    ok(quiet.t === "songChecked" && !quiet.changed && !quiet.token && quiet.audio.length === 0, "the window's own write isn't an outside edit");
    await new Promise((r) => setTimeout(r, 20));
    fs.writeFileSync(file, "an agent's song, longer");
    fs.writeFileSync(path.join(o.folder, "Audio Files", "Agent.wav"), tone);
    const refused = await ask(app, { t: "songWrite", project: "p8", kind: "song", offset: 0, size: 3, data: Buffer.from("old").toString("base64") });
    ok(refused.t === "error" && refused.code === "song-changed" && fs.readFileSync(file, "utf8") === "an agent's song, longer",
      "the window never writes over a file changed outside it");
    const seen = await ask(app, { t: "songCheck", project: "p8" });
    ok(seen.changed && seen.token && seen.audio.includes("Agent.wav"), "songCheck says so, with a token and the new sound");
    const read = await ask(app, { t: "openRead", token: seen.token, offset: 0 });
    ok(read.t === "openFile" && Buffer.from(read.data, "base64").toString() === "an agent's song, longer", "…and the token reads the file");
    const after = await ask(app, { t: "songCheck", project: "p8" });
    ok(!after.changed && after.audio.length === 0, "once seen, it's quiet");
    const reopened8 = await ask(app, { t: "songOpen", project: "p8", name: "Agents" });
    ok(reopened8.have.includes(hash(tone)), "the agent's sound counts as the song's (no second copy)");
    const w = await put(app, { project: "p8", kind: "song" }, Buffer.from("merged"));
    ok(w.done && fs.readFileSync(file, "utf8") === "merged", "then the window writes again");
    const sneaky = await ask(browser, { t: "songCheck", project: "p8" });
    ok(sneaky.t === "error" && sneaky.code === "unsupported", "a browser can't ask");
  }
  // A file in a folder the window opened but never wrote (an agent's `togeda new` there, Leo 2026-11-28 "do recs" 0):
  // someone else's, so the window reads it first and never writes over it unseen.
  {
    const o = await ask(app, { t: "songOpen", project: "p9", name: "Fresh" });
    const file = path.join(o.folder, "Fresh.togeda");
    fs.writeFileSync(file, "an agent's new project");
    const refused = await ask(app, { t: "songWrite", project: "p9", kind: "song", offset: 0, size: 3, data: Buffer.from("old").toString("base64") });
    ok(refused.t === "error" && refused.code === "song-changed" && fs.readFileSync(file, "utf8") === "an agent's new project",
      "a file the window never wrote or read isn't written over");
    const seen = await ask(app, { t: "songCheck", project: "p9" });
    ok(seen.changed && seen.token, "…songCheck hands it to the window to read first");
  }
  // A project opened from a folder no project keeps stays in it, its file named after the folder (no "Agent copy 2").
  {
    const o = await ask(app, { t: "songOpen", project: "p-copy", name: "Agent copy" });
    ok(o.folder === agentCopy && fs.existsSync(path.join(agentCopy, "Agent copy (take 2).togeda")) && !fs.existsSync(path.join(songs, "Agent copy")),
      "a project opened from an agent's folder keeps that folder");
  }
  // The same project opened from a copy of its folder: that folder becomes the project's (one project, one folder).
  {
    const opens = await ask(app, { t: "opens" });
    const tok = opens.files.map((f) => f.token);
    const bad = await ask(app, { t: "songRelink", project: "p-copy", token: "0".repeat(24) });
    ok(bad.t === "error", "a relink needs a file opened from the Finder");
    let moved = null;
    const r = await ask(app, { t: "songRelink", project: "p-copy", token: tok[0], name: "Agent copy" }); // the first offered: X square
    if (r.t === "song" && r.folder === squareCopy) moved = r;
    ok(moved && fs.existsSync(path.join(squareCopy, "Agent copy (X square).togeda")), "the same project opened from a copy of its folder moves to it");
    const again = await ask(app, { t: "songOpen", project: "p-copy", name: "Agent copy" });
    ok(again.folder === squareCopy && !fs.existsSync(path.join(songs, "Agent copy 2")), `…and stays there, no new folder (${again.folder}; ${fs.readdirSync(songs).join(", ")})`);
  }
  // Agents and the open window (SongFolders.h heartbeat, inbox): a heartbeat while it's open, asks listed, answered.
  {
    const o = await ask(app, { t: "songOpen", project: "p8", name: "Agents" });
    await ask(app, { t: "songCheck", project: "p8" });
    await new Promise((r) => setTimeout(r, 1300)); // the app's own heartbeat, once a second
    // ...later on a busy machine (the Mac Studio's runner): up to 5 s more
    for (const end = Date.now() + 5000; !fs.existsSync(path.join(o.folder, ".togeda-window")) && Date.now() < end;)
      await new Promise((r) => setTimeout(r, 100));
    const old = JSON.parse(fs.readFileSync(path.join(o.folder, ".togeda-window"), "utf8"));
    ok(old.inbox === false, "a page that doesn't say it answers the inbox: the heartbeat says so (agents write as before, and warn)");
    await ask(app, { t: "songCheck", project: "p8", inbox: true });
    const beat = JSON.parse(fs.readFileSync(path.join(o.folder, ".togeda-window"), "utf8"));
    ok(beat.pid > 0 && beat.inbox === true && Math.abs(beat.at - Date.now() / 1000) < 5, "the open window's folder has a heartbeat");
    const box = path.join(o.folder, ".togeda-inbox");
    fs.mkdirSync(box, { recursive: true });
    fs.writeFileSync(path.join(box, "a1.flush"), "");
    fs.writeFileSync(path.join(box, "b2.togeda"), "an agent's edit");
    fs.writeFileSync(path.join(box, "../x.flush"), "");
    fs.writeFileSync(path.join(box, "NOTHEX.flush"), "");
    const c = await ask(app, { t: "songCheck", project: "p8", inbox: true });
    const items = (c.inbox ?? []).map((x) => `${x.id}:${x.kind}`).sort();
    ok(items.join(",") === "a1:flush,b2:edit", "songCheck lists the agents' asks, nothing else");
    const edit = c.inbox.find((x) => x.id === "b2");
    const read = await ask(app, { t: "openRead", token: edit.token, offset: 0 });
    ok(Buffer.from(read.data, "base64").toString() === "an agent's edit", "…an edit reads with its token");
    await ask(app, { t: "songInboxDone", project: "p8", id: "a1" });
    await ask(app, { t: "songInboxDone", project: "p8", id: "b2", error: "busy" });
    ok(!fs.existsSync(path.join(box, "a1.flush")) && fs.readFileSync(path.join(box, "a1.done"), "utf8") === "ok", "a done ask goes, answered ok");
    ok(!fs.existsSync(path.join(box, "b2.togeda")) && fs.readFileSync(path.join(box, "b2.done"), "utf8") === "busy", "…or with why not");
    const no = await ask(browser, { t: "songInboxDone", project: "p8", id: "a1" });
    ok(no.t === "error", "a browser can't answer for the window");
    app.send({ t: "songClose", project: "p8" });
    await ask(app, { t: "songCheck", project: "p8", inbox: true }); // after the close, in order
    ok(!fs.existsSync(path.join(o.folder, ".togeda-window")), "closed: the heartbeat goes");
  }
  // Project tabs (Leo 2026-11-30): each tab of the window is its own page with its own project open; every open
  // one keeps its heartbeat, and closing one tab ends only its own.
  {
    const tab2 = await paired(APP, CODE);
    const a = await ask(app, { t: "songOpen", project: "p8", name: "Agents" });
    const b = await ask(tab2, { t: "songOpen", project: "p9", name: "Fresh" });
    await ask(app, { t: "songCheck", project: "p8", inbox: true });
    await ask(tab2, { t: "songCheck", project: "p9", inbox: true });
    await new Promise((r) => setTimeout(r, 1300));
    const beats = [a, b].map((o) => fs.existsSync(path.join(o.folder, ".togeda-window")) && JSON.parse(fs.readFileSync(path.join(o.folder, ".togeda-window"), "utf8")).inbox);
    ok(beats[0] === true && beats[1] === true, "two tabs: both projects have a heartbeat");
    const box = path.join(a.folder, ".togeda-inbox");
    fs.mkdirSync(box, { recursive: true });
    fs.writeFileSync(path.join(box, "c3.flush"), "");
    const c = await ask(app, { t: "songCheck", project: "p8", inbox: true });
    ok((c.inbox ?? []).some((x) => x.id === "c3"), "…an agent's ask reaches the tab behind");
    await ask(app, { t: "songInboxDone", project: "p8", id: "c3" });
    const front = await ask(app, { t: "songFront" });
    ok(front.t !== "error", "songFront: the tab in front says so");
    tab2.close();
    await new Promise((r) => setTimeout(r, 300));
    await ask(app, { t: "songCheck", project: "p8", inbox: true });
    ok(!fs.existsSync(path.join(b.folder, ".togeda-window")) && fs.existsSync(path.join(a.folder, ".togeda-window")),
      "a tab closed: its heartbeat goes, the other tab's stays");
    const three = await paired(APP, CODE);
    await ask(three, { t: "songOpen", project: "p8", name: "Agents" });
    three.close();
    await new Promise((r) => setTimeout(r, 300));
    await ask(app, { t: "songCheck", project: "p8", inbox: true });
    ok(fs.existsSync(path.join(a.folder, ".togeda-window")), "the same project in a page that closed: the open one keeps its heartbeat");
    app.send({ t: "songClose", project: "p8" });
    await ask(app, { t: "songCheck", project: "p8", inbox: true });
  }
  // The picture an agent attached (togeda picture --attach puts it in Picture/): the window reads it by name, nothing else.
  {
    const o = await ask(app, { t: "songOpen", project: "p8", name: "Agents" });
    const none = await ask(app, { t: "songPicture", project: "p8", name: "cut.mp4" });
    ok(none.t === "songPictured" && !none.token, "no Picture yet: nothing to read");
    const pic = path.join(o.folder, "Picture");
    fs.mkdirSync(pic, { recursive: true });
    fs.writeFileSync(path.join(pic, "cut.mp4"), "a video");
    const got = await ask(app, { t: "songPicture", project: "p8", name: "cut.mp4" });
    ok(got.token && got.size === 7, "the agent's picture is offered, with its size");
    const read = await ask(app, { t: "openRead", token: got.token, offset: 0 });
    ok(read.t === "openFile" && Buffer.from(read.data, "base64").toString() === "a video", "…and the token reads it");
    const outside = path.join(tmp, "secret.txt");
    fs.writeFileSync(outside, "secret");
    fs.symlinkSync(outside, path.join(pic, "link.mp4"));
    const tries = await Promise.all(["link.mp4", "../Agents.togeda", ".hidden.mp4", "a/b.mp4"].map((name) => ask(app, { t: "songPicture", project: "p8", name })));
    ok(tries.every((r) => r.t === "songPictured" && !r.token), "a link out, a path or a hidden name is never offered");
    const sneaky = await ask(browser, { t: "songPicture", project: "p8", name: "cut.mp4" });
    ok(sneaky.t === "error" && sneaky.code === "unsupported", "a browser can't ask for it");
  }
  // Imports straight from disk (rec 17): a sound read from Places goes into Audio Files from there, never back
  // through the page; only that file, by name and size, and only when its bytes are the hash.
  {
    const o = await ask(app, { t: "songOpen", project: "p9", name: "Imports" });
    const unseen = await ask(app, { t: "songAdopt", project: "p9", hash: hash(placed), name: "Kick.wav", size: placed.length });
    ok(unseen.t === "songAdopted" && unseen.done === false, "a file the app hasn't seen: the page sends it");
    const read = await ask(app, { t: "read", place: "pl1", path: "Kick.wav", offset: 0 });
    ok(read.t === "file" && read.size === placed.length, `the window reads the sound from Places`);
    const wrong = await ask(app, { t: "songAdopt", project: "p9", hash: "a".repeat(64), name: "Kick.wav", size: placed.length });
    ok(wrong.done === false, "…another hash: not taken");
    const theirs = await ask(browser, { t: "songAdopt", project: "p9", hash: hash(placed), name: "Kick.wav", size: placed.length });
    ok(theirs.t === "error", "…a browser can't ask");
    const got = await ask(app, { t: "songAdopt", project: "p9", hash: hash(placed), name: "Kick.wav", size: placed.length });
    ok(got.done === true, "…its hash: the app copies it in");
    const inFolder = path.join(o.folder, "Audio Files", "Kick.wav");
    ok(fs.existsSync(inFolder) && hash(fs.readFileSync(inFolder)) === hash(placed), "…into Audio Files, the same bytes");
    ok(!fs.readdirSync(o.folder).some((n) => n.endsWith(".part")), "…nothing left over");
    const have = await ask(app, { t: "songOpen", project: "p9", name: "Imports" });
    ok(have.have.includes(hash(placed)), "…and it counts as the project's");
    const skipped = await put(app, { project: "p9", kind: "audio", hash: hash(placed), name: "Kick.wav" }, placed);
    ok(skipped.skipped === true, "…so the page's own copy is skipped");
  }
  // The .togeda written by the app (rec 21): the page sends the song and comments, and only the plug-in settings
  // the file here doesn't hold; the app writes the ZIP the page would have.
  {
    const o = await ask(app, { t: "songOpen", project: "p10", name: "Parts" });
    const s1 = Buffer.from("setting one"), s2 = Buffer.from("setting two"), song = crypto.randomBytes(9000), notes = Buffer.from("comments");
    const need = await ask(app, { t: "songParts", project: "p10", plugins: [hash(s1), hash(s2)] });
    ok(need.t === "songNeed" && need.need.length === 2, "a new file: every setting is needed");
    await put(app, { project: "p10", kind: "part", name: `plugins/${hash(s1)}` }, s1);
    await put(app, { project: "p10", kind: "part", name: `plugins/${hash(s2)}` }, s2);
    await put(app, { project: "p10", kind: "part", name: "song.loro" }, song, 4000);
    await put(app, { project: "p10", kind: "part", name: "comments.loro" }, notes);
    const done = await ask(app, { t: "songAssemble", project: "p10", name: "Parts", comments: true, plugins: [hash(s1), hash(s2)] });
    ok(done.t === "songWritten" && done.done, "the app writes the file");
    const file = path.join(o.folder, "Parts.togeda");
    const unzip = (f) => {
      const b = fs.readFileSync(f), out = {};
      const end = b.lastIndexOf(Buffer.from([0x50, 0x4b, 5, 6]));
      let p = b.readUInt32LE(end + 16);
      for (let i = 0; i < b.readUInt16LE(end + 10); i++) {
        const nl = b.readUInt16LE(p + 28), at = b.readUInt32LE(p + 42), size = b.readUInt32LE(p + 20), crc = b.readUInt32LE(p + 16);
        const name = b.subarray(p + 46, p + 46 + nl).toString();
        const start = at + 30 + b.readUInt16LE(at + 26) + b.readUInt16LE(at + 28);
        out[name] = { data: b.subarray(start, start + size), crc };
        p += 46 + nl + b.readUInt16LE(p + 30) + b.readUInt16LE(p + 32);
      }
      return out;
    };
    const z = unzip(file);
    const info = JSON.parse(z["togeda.json"].data.toString());
    ok(info.format === 1 && info.project === "p10" && info.name === "Parts" && Math.abs(info.at - Date.now()) < 10000, "…with its index");
    ok(z["song.loro"].data.equals(song) && z["comments.loro"].data.equals(notes), "…the song and comments");
    ok(z[`plugins/${hash(s1)}`].data.equals(s1) && z[`plugins/${hash(s2)}`].data.equals(s2), "…and the settings");
    const crc = (buf) => { let c = ~0; for (const x of buf) { c ^= x; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; } return ~c >>> 0; };
    ok(Object.values(z).every((e) => crc(e.data) === e.crc), "…every entry's CRC right");
    const s3 = Buffer.from("setting three"), song2 = crypto.randomBytes(100);
    const need2 = await ask(app, { t: "songParts", project: "p10", plugins: [hash(s1), hash(s3)] });
    ok(need2.need.length === 1 && need2.need[0] === hash(s3), "the next save: only the new setting is sent");
    await put(app, { project: "p10", kind: "part", name: `plugins/${hash(s3)}` }, s3);
    await put(app, { project: "p10", kind: "part", name: "song.loro" }, song2);
    const done2 = await ask(app, { t: "songAssemble", project: "p10", name: "Parts", comments: false, plugins: [hash(s1), hash(s3)] });
    const z2 = unzip(file);
    ok(done2.done && z2["song.loro"].data.equals(song2) && z2[`plugins/${hash(s1)}`].data.equals(s1) && z2[`plugins/${hash(s3)}`].data.equals(s3) &&
       !z2[`plugins/${hash(s2)}`] && !z2["comments.loro"], "…the file has the kept one, the new one, and not the dropped one");
    ok(fs.readdirSync(path.join(o.folder, "Backups")).length >= 1, "…and a backup, as a written file gets");
    // Another writer: an agent's file. Its settings are checked before they count.
    fs.writeFileSync(file, Buffer.concat([fs.readFileSync(file)]));
    const t = Date.now() / 1000 + 5;
    fs.utimesSync(file, t, t);
    const changed = await ask(app, { t: "songParts", project: "p10", plugins: [hash(s1)] });
    ok(changed.t === "error" && changed.code === "song-changed", "changed outside: the window brings it in first");
    await ask(app, { t: "songCheck", project: "p10" });
    const badName = await put(app, { project: "p10", kind: "part", name: "../evil" }, Buffer.from("x"));
    ok(badName.t === "error", "a part with any other name is refused");
    const missing = await ask(app, { t: "songParts", project: "p10", plugins: [hash(s1)] });
    await put(app, { project: "p10", kind: "part", name: "song.loro" }, song2);
    const noSetting = await ask(app, { t: "songAssemble", project: "p10", name: "Parts", comments: false, plugins: [hash(s1), hash(s2)] });
    ok(missing.need.length === 0 && noSetting.t === "error", "a setting nobody sent and the file doesn't hold: refused, the file stays");
    ok(unzip(file)["song.loro"].data.equals(song2), "…as it was");
    const fromBrowser = await ask(browser, { t: "songParts", project: "p10", plugins: [] });
    ok(fromBrowser.t === "error", "a browser can't write it");
  }
  // Two copies of one project open in place in two tabs (the native app's songOpen `dir`), the copy in a folder not
  // named like its file (a Finder copy): each tab's exports and heartbeat land beside its own file, not in the folder
  // the project's id keeps.
  {
    const first = path.join(tmp, "Elsewhere", "Twins"), second = path.join(tmp, "Elsewhere", "Twins copy");
    for (const d of [first, second]) fs.mkdirSync(d, { recursive: true });
    fs.writeFileSync(path.join(first, "Twins.togeda"), "first");
    fs.writeFileSync(path.join(second, "Twins.togeda"), "the copy");
    // A sound the CLI put in Audio Files before the app ever saw the project.
    const cliSound = Buffer.concat([Buffer.from("RIFF"), crypto.randomBytes(3000)]);
    fs.mkdirSync(path.join(first, "Audio Files"));
    fs.writeFileSync(path.join(first, "Audio Files", "Kick.wav"), cliSound);
    const tabA = await paired(APP, CODE), tabB = await paired(APP, CODE);
    const a = await ask(tabA, { t: "songOpen", project: "p-twin", name: "Twins", dir: first });
    const b = await ask(tabB, { t: "songOpen", project: "p-twin", name: "Twins", dir: second });
    ok(a.t === "song" && b.t === "song" && b.folder === fs.realpathSync(second), `the copy's tab is told its own folder (${b.folder})`);
    const found = await ask(tabA, { t: "exportCopy", project: "p-twin", hash: crypto.createHash("sha256").update(cliSound).digest("hex") });
    ok(found.t === "exportCopied", `a sound the CLI put in Audio Files is known at open (${found.message ?? found.name})`);
    const save = (tab, name) => ask(tab, { t: "exportSave", project: "p-twin", name, offset: 0, size: 1, data: "AA==" });
    const sa = await save(tabA, "A.aaf"), sb = await save(tabB, "B.aaf");
    ok(sa.done && sb.done && fs.existsSync(path.join(first, "Bounced Files", "A.aaf")) && fs.existsSync(path.join(second, "Bounced Files", "B.aaf")) &&
      !fs.existsSync(path.join(first, "Bounced Files", "B.aaf")), "each copy's export lands in its own Bounced Files");
    await ask(tabB, { t: "songCheck", project: "p-twin", inbox: true });
    await ask(tabA, { t: "songCheck", project: "p-twin", inbox: true });
    await new Promise((r) => setTimeout(r, 1300));
    ok(fs.existsSync(path.join(first, ".togeda-window")) && fs.existsSync(path.join(second, ".togeda-window")), "…and each has its heartbeat");
    tabB.close();
    await new Promise((r) => setTimeout(r, 300));
    await ask(tabA, { t: "songCheck", project: "p-twin", inbox: true });
    ok(!fs.existsSync(path.join(second, ".togeda-window")) && fs.existsSync(path.join(first, ".togeda-window")), "the copy's tab closed: only its heartbeat goes");
    tabA.close();
  }
  app.close();
  browser.close();
} catch (e) {
  ok(false, `threw: ${e.message}`);
  console.log(log);
} finally {
  proc.kill();
  fs.rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
