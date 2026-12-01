// Alternatives in a project's folder (services/SongFolders.h; Leo 2026-11-30,
// recs 1, 5 and 6 of the version control page): an alternative keeps its song
// file in the Main's Alternatives/<name>/ and its sounds in the Main's Audio
// Files; one an agent made is found by its .togeda-alt.json; Combine into One
// Project folds a project in (sounds once, the rest to the Trash); Empty Trash
// on an alternative takes its folder; an empty window gets the newest project.
//
//   node native/tests/alternatives-e2e.mjs <path to daw-bridge-headless>
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { connect as wsConnect } from "./ws.mjs";

const bin = process.argv[2];
const PORT = 47919 + Number(process.env.BRIDGE_TEST_PORT_SHIFT ?? 0);  // its own: native-export-e2e has 47918
const APP = "http://127.0.0.1:47801";
const CODE = "626263";

let failures = 0;
const ok = (cond, what) => {
  console.log(`${cond ? "ok  " : "FAIL"} ${what}`);
  if (!cond) failures++;
};

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-alts-"));
const data = path.join(tmp, "data"), songs = path.join(tmp, "Music", "Togeda");
fs.mkdirSync(data, { recursive: true });
fs.mkdirSync(songs, { recursive: true });
const proc = spawn(bin, [], {
  env: { ...process.env, DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(PORT), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_ORIGINS: "http://localhost:5173",
    DAW_BRIDGE_APP_ORIGIN: APP, DAW_BRIDGE_SONGS: songs, DAW_BRIDGE_FORMATS: "test" },
  stdio: ["ignore", "pipe", "pipe"],
});
let log = "";
proc.stdout.on("data", (d) => { log += d; });
proc.stderr.on("data", (d) => { log += d; });
const deadline = Date.now() + 15000;
while (!log.includes("listening") && Date.now() < deadline) await new Promise((r) => setTimeout(r, 50));

let req = 1;
async function ask(ws, m) {
  const r = req++;
  ws.send({ ...m, req: r });
  return ws.next((x) => x.req === r, false, 10000);
}
const hash = (b) => crypto.createHash("sha256").update(b).digest("hex");
const song = (ws, project, text) => { const b = Buffer.from(text); return ask(ws, { t: "songWrite", project, kind: "song", offset: 0, size: b.length, data: b.toString("base64") }); };
const audio = (ws, project, b, name) => ask(ws, { t: "songWrite", project, kind: "audio", hash: hash(b), name, offset: 0, size: b.length, data: b.toString("base64") });
const main = path.join(songs, "Night Drive");

try {
  const app = await wsConnect({ port: PORT, origin: APP });
  await app.msg("hello");
  app.send({ t: "pair", code: CODE, name: "window" });
  await app.msg("paired");
  await app.msg("ready");

  const latestNone = await ask(app, { t: "songLatest" });
  ok(latestNone.t === "songLatest" && latestNone.offered === false, "an empty folder has no project to offer");

  // The Main and an alternative of it.
  await ask(app, { t: "songOpen", project: "p1", name: "Night Drive" });
  await song(app, "p1", "main song");
  const kick = Buffer.from("kick sound"), snare = Buffer.from("snare sound"), hat = Buffer.from("hat sound");
  await audio(app, "p1", kick, "Kick.wav");
  const alt = await ask(app, { t: "songOpen", project: "p2", name: "Claude cut", altOf: "p1" });
  ok(alt.t === "song" && alt.altOf === "p1" && alt.folder === main, "an alternative opens in its Main's folder");
  await song(app, "p2", "alt song");
  await audio(app, "p2", snare, "Snare.wav");
  const altDir = path.join(main, "Alternatives", "Claude cut");
  ok(fs.readFileSync(path.join(altDir, "Claude cut.togeda"), "utf8") === "alt song", "its song file is in Alternatives/<name>/");
  ok(fs.existsSync(path.join(main, "Audio Files", "Snare.wav")) && !fs.existsSync(path.join(altDir, "Audio Files")), "its sounds go in the Main's Audio Files");
  const note = JSON.parse(fs.readFileSync(path.join(altDir, ".togeda-alt.json"), "utf8"));
  ok(note.project === "p2" && note.altOf === "p1" && note.name === "Claude cut", "a note tells which project it is");
  ok(fs.readFileSync(path.join(main, "Night Drive.togeda"), "utf8") === "main song", "the Main's own file stays");
  // The app writes an alternative's .togeda from its parts, in its own folder, with its versions.
  const part = (name, b) => ask(app, { t: "songWrite", project: "p2", kind: "part", name, offset: 0, size: b.length, data: b.toString("base64") });
  await ask(app, { t: "songParts", project: "p2", plugins: [] });
  await part("song.loro", Buffer.from("alt song parts"));
  await part("versions.json", Buffer.from(JSON.stringify({ versions: [{ id: "v1", kind: "named", name: "Before", at: 1, by: "Leo", vv: "" }] })));
  const built = await ask(app, { t: "songAssemble", project: "p2", name: "Claude cut", comments: false, plugins: [] });
  const zipped = built.t === "songWritten" ? fs.readFileSync(path.join(altDir, "Claude cut.togeda")) : Buffer.alloc(0);
  ok(zipped.includes("versions.json") && zipped.includes("alt song parts") && !fs.existsSync(path.join(main, ".togeda-parts")),
    "an alternative's file is put together in its folder, its versions in it");
  await song(app, "p2", "alt song");
  const noMain = await ask(app, { t: "songOpen", project: "p5", name: "Lost", altOf: "nope" });
  ok(noMain.t === "error", "an alternative of a project with no folder here isn't made");

  // One an agent made (togeda alt): found by its note, and opened as that alternative.
  const agentDir = path.join(main, "Alternatives", "Darker");
  fs.mkdirSync(agentDir, { recursive: true });
  fs.writeFileSync(path.join(agentDir, "Darker.togeda"), "agent alt");
  fs.writeFileSync(path.join(agentDir, ".togeda-alt.json"), JSON.stringify({ project: "p9", altOf: "p1", name: "Darker" }));
  const alts = await ask(app, { t: "songAlts", project: "p1" });
  const names = (alts.alts ?? []).map((a) => a.name).sort();
  ok(alts.t === "songAlts" && names.join() === "Claude cut,Darker" && alts.alts.every((a) => /^[0-9a-f]+$/.test(a.token)), "songAlts lists both, each with a token");
  const darker = alts.alts.find((a) => a.name === "Darker");
  const read = await ask(app, { t: "openRead", token: darker.token, offset: 0, size: 100 });
  ok(read.t === "openFile" && Buffer.from(read.data, "base64").toString() === "agent alt", "…which reads the agent's file");
  const found = await ask(app, { t: "songOpen", project: "p9", name: "Darker" });
  ok(found.t === "song" && found.altOf === "p1" && found.folder === main, "opening the agent's alternative finds it by its note");

  // Combine into One Project: a copy with a sound the Main has and one it doesn't.
  await ask(app, { t: "songOpen", project: "p3", name: "Night Drive v2" });
  await song(app, "p3", "copy song");
  await audio(app, "p3", kick, "Kick.wav");
  await audio(app, "p3", hat, "Hat.wav");
  const copyDir = path.join(songs, "Night Drive v2");
  fs.mkdirSync(path.join(copyDir, "Bounced Files"), { recursive: true });
  fs.writeFileSync(path.join(copyDir, "Bounced Files", "mix.wav"), "a bounce");
  const busy = await ask(app, { t: "songFold", project: "p3", into: "p1", name: "v2" });
  ok(busy.t === "error", "the project open in the window isn't folded");
  await ask(app, { t: "songOpen", project: "p1", name: "Night Drive" });
  const folded = await ask(app, { t: "songFold", project: "p3", into: "p1", name: "v2" });
  ok(folded.t === "songFolded", `folds (${folded.message ?? ""})`);
  ok(!fs.existsSync(copyDir), "the copy's folder is gone from Music › Togeda");
  ok(fs.existsSync(path.join(songs, ".Trash", "Night Drive v2")), "…to the Trash");
  ok(fs.readFileSync(path.join(main, "Alternatives", "v2", "v2.togeda"), "utf8") === "copy song", "its song is the alternative v2");
  const sounds = fs.readdirSync(path.join(main, "Audio Files")).sort();
  ok(sounds.join() === "Hat.wav,Kick.wav,Snare.wav", `each sound once in the Main's Audio Files (${sounds.join(", ")})`);
  ok(fs.readFileSync(path.join(main, "Bounced Files", "v2", "mix.wav"), "utf8") === "a bounce", "its bounces in Bounced Files/v2/");
  const v2 = await ask(app, { t: "songOpen", project: "p3", name: "v2", altOf: "p1" });
  ok(v2.t === "song" && v2.altOf === "p1" && (v2.have ?? []).includes(hash(hat)), "the folded project opens as the alternative, its sounds there");

  // Empty Trash on an alternative: its folder goes to the Trash; a project's own folder stays.
  await ask(app, { t: "songOpen", project: "p1", name: "Night Drive" });
  const forgot = await ask(app, { t: "songForget", project: "p2" });
  ok(forgot.t === "songForgot" && !fs.existsSync(altDir), "an alternative deleted for good takes its folder");
  const keep = await ask(app, { t: "songForget", project: "p1" });
  ok(keep.t === "error" && fs.existsSync(main), "a project with a folder of its own keeps it");
  const after = await ask(app, { t: "songAlts", project: "p1" });
  ok((after.alts ?? []).map((a) => a.name).sort().join() === "Darker,v2", "songAlts no longer lists it");

  // An empty window: the newest project here is offered as a file opened from the Finder.
  const latest = await ask(app, { t: "songLatest" });
  ok(latest.t === "songLatest" && latest.offered === true, "an empty window gets the newest project");
  const opens = await ask(app, { t: "opens" });
  ok((opens.files ?? []).some((f) => f.project === "p1"), "…offered as that project, not a new one");
  app.close();
} catch (e) {
  ok(false, `threw: ${e.message}`);
  console.log(log);
} finally {
  proc.kill();
  fs.rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
