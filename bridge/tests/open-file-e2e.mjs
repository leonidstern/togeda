// Song files opened from the Finder (Bridge::offerFile; the page's side is
// web/src/arrange/openFile.ts): daw-bridge-headless offers files at start
// (DAW_BRIDGE_OFFER) and the Togeda window's connection takes and reads them.
// A browser can't; .togeda and .dawproject files are offered, other files
// aren't; a .togeda in a song folder this Mac keeps names its song; only the
// file and the files directly in the Audio Files beside a .togeda are read.
//
//   node bridge/tests/open-file-e2e.mjs <path to daw-bridge-headless>
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { connect as wsConnect } from "./ws.mjs";

const bin = process.argv[2];
const PORT = 47940 + Number(process.env.BRIDGE_TEST_PORT_SHIFT ?? 0); // its own
const APP = "http://127.0.0.1:47801";
const BROWSER = "http://localhost:5173";
const CODE = "737373";

let failures = 0;
const ok = (cond, what) => {
  console.log(`${cond ? "ok  " : "FAIL"} ${what}`);
  if (!cond) failures++;
};

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-open-"));
const data = path.join(tmp, "data"), songs = path.join(tmp, "Music", "Togeda");
fs.mkdirSync(data, { recursive: true });

// A song folder copied from another Mac, with its DAWproject beside it.
const copied = path.join(tmp, "Other Mac", "Copied Song");
fs.mkdirSync(path.join(copied, "Audio Files"), { recursive: true });
const songBytes = crypto.randomBytes(9 << 20); // three pieces
fs.writeFileSync(path.join(copied, "Copied Song.togeda"), songBytes);
const kick = crypto.randomBytes(5000);
fs.writeFileSync(path.join(copied, "Audio Files", "Kick.wav"), kick);
fs.writeFileSync(path.join(copied, "Audio Files", "Snare.wav"), "snare");
fs.writeFileSync(path.join(copied, "Audio Files", ".hidden.part"), "no");
fs.writeFileSync(path.join(copied, "secret.txt"), "not yours");
// A link in Audio Files to a file elsewhere (a song folder from someone else
// could point one at ~/.ssh): never listed, never read.
fs.symlinkSync(path.join(copied, "secret.txt"), path.join(copied, "Audio Files", "Link.wav"));
// A DAWproject from another DAW, and a file that isn't a song.
const bitwig = path.join(tmp, "From Bitwig.dawproject");
fs.writeFileSync(bitwig, crypto.randomBytes(1000));
const notes = path.join(tmp, "notes.txt");
fs.writeFileSync(notes, "hi");

function start(offer) {
  const proc = spawn(bin, [], {
    env: { ...process.env, DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(PORT), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_ORIGINS: BROWSER,
      DAW_BRIDGE_APP_ORIGIN: APP, DAW_BRIDGE_SONGS: songs, DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_OFFER: offer.join(",") },
    stdio: ["ignore", "pipe", "pipe"],
  });
  const p = { proc, log: "" };
  proc.stdout.on("data", (d) => { p.log += d; });
  proc.stderr.on("data", (d) => { p.log += d; });
  return p;
}
async function listening(p) {
  const deadline = Date.now() + 15000;
  while (!p.log.includes("listening") && Date.now() < deadline) await new Promise((r) => setTimeout(r, 50));
}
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
async function read(ws, token, audio) {
  const parts = [];
  for (let offset = 0, size = 1; offset < size;) {
    const m = await ask(ws, { t: "openRead", token, ...(audio ? { audio } : {}), offset });
    if (m.t !== "openFile") return m;
    const b = Buffer.from(m.data, "base64");
    parts.push(b);
    size = m.size;
    offset += b.length;
  }
  return Buffer.concat(parts);
}

let p = start([path.join(copied, "Copied Song.togeda"), bitwig, notes]);
try {
  await listening(p);
  const app = await paired(APP);
  const browser = await paired(BROWSER);

  const refused = await ask(browser, { t: "opens" });
  ok(refused.t === "error" && refused.code === "unsupported", "a browser can't take opened files");

  const list = await ask(app, { t: "opens" });
  const files = list.files ?? [];
  ok(files.length === 2, "two files are offered (notes.txt isn't)");
  const song = files.find((f) => f.name === "Copied Song"), daw = files.find((f) => f.name === "From Bitwig");
  ok(song?.kind === "togeda" && song.project === "", "a copied song folder's .togeda, naming no song of this Mac");
  ok(JSON.stringify((song?.audio ?? []).map((a) => a.name).sort()) === JSON.stringify(["Kick.wav", "Snare.wav"]), "with the Audio Files beside it (no hidden files, no links)");
  ok(daw?.kind === "dawproject" && daw.audio.length === 0 && daw.project === "", "a DAWproject, to import");
  ok((await ask(app, { t: "opens" })).files.length === 0, "taken once");

  const bytes = await read(app, song.token);
  ok(Buffer.isBuffer(bytes) && bytes.equals(songBytes), `the song file reads whole, in pieces${Buffer.isBuffer(bytes) ? "" : `: ${JSON.stringify(bytes).slice(0, 200)}`}`);
  const k = await read(app, song.token, "Kick.wav");
  ok(Buffer.isBuffer(k) && k.equals(kick), "a sound from its Audio Files reads whole");
  for (const bad of ["../secret.txt", "..", ".hidden.part", "Nope.wav", "Link.wav"])
    ok((await read(app, song.token, bad)).t === "error", `“${bad}” isn't read`);
  ok((await read(app, daw.token, "Kick.wav")).t === "error", "a DAWproject's token reads no sounds beside it");
  const d = await read(app, daw.token);
  ok(Buffer.isBuffer(d) && d.length === 1000, "the DAWproject reads whole");
  ok((await read(browser, song.token)).t === "error", "a browser can't read it");
  ok((await read(app, "abc123")).t === "error", "an unknown token is refused");

  // A song folder this Mac keeps: its .togeda names its song.
  const opened = await ask(app, { t: "songOpen", project: "p1", name: "Night Drive" });
  ok(opened.t === "song", "the window's song folder");
  app.close();
  browser.close();
  p.proc.kill();
  await new Promise((r) => setTimeout(r, 500));

  const mine = path.join(songs, "Night Drive", "Night Drive.togeda");
  fs.writeFileSync(mine, "song");
  p = start([mine]);
  await listening(p);
  const app2 = await paired(APP);
  const again = await ask(app2, { t: "opens" });
  ok(again.files?.[0]?.project === "p1", "a .togeda in a song folder this Mac keeps names its song");
  app2.close();
} catch (e) {
  ok(false, `threw: ${e.message}`);
  console.log(p.log);
} finally {
  p.proc.kill();
  fs.rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
