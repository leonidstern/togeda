// QoL package 2 (tracks between projects and versions, Leo 2026-10-29) end
// to end against the api and relay the app was built for (dev sign-in):
// Bring Back Tracks… from a version (History and the Preview banner), Import
// Tracks… from another project (its menu and Option+Shift+I), Save as New
// Project… from the track headers (only the selection, with comments), and
// Protect Track. The api's new snapshot and audio routes keep strangers out.
// Usage: node web/scripts/tracks-copy-e2e.mjs http://localhost:4173/ [screenshot dir]

import { execFileSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2], SHOTS = process.argv[3];
const API = process.env.API_URL ?? "http://localhost:8081";
if (!APP) throw new Error("usage: tracks-copy-e2e.mjs <app url> [screenshot dir]");
if (SHOTS) mkdirSync(SHOTS, { recursive: true });
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const api = async (user, path, method = "GET", body) => {
  const r = await fetch(`${API}${path}`, { method, headers: { "X-Dev-User": user, "Content-Type": "application/json" }, body: body && JSON.stringify(body) });
  return { status: r.status, json: await r.json().catch(() => null) };
};
const until = async (page, fn, arg, ms = 10000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
const mac = process.platform === "darwin";
const mod = mac ? "Meta" : "Control";

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
async function open(user, project, extra = "") {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: SHOTS ? 1000 : 860 }, deviceScaleFactor: SHOTS ? 2 : 1 });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { failed++; console.log(`[${user}] error`, e.message); });
  page.on("console", (m) => { if (m.type() === "error" || m.type() === "warning") console.log(`[${user}] ${m.type()}`, m.text().slice(0, 300)); });
  await page.goto(`${APP}p/${project}?dev_user=${user}${extra}`);
  await until(page, () => window.__arrange?.status().joined && window.__arrange.collab?.(), null, 30000);
  return page;
}
const shot = async (page, name, sel) => { if (SHOTS) await (sel ? page.locator(sel) : page).screenshot({ path: join(SHOTS, name) }); };
const settled = (page) => until(page, () => __arrange.status().unacked === 0, null, 15000);
const closeDialogs = async (page) => { for (let i = 0; i < 3 && (await page.locator("[role=dialog]").count()); i++) await page.keyboard.press("Escape"); };
const tracksOf = (page) => page.evaluate(() => __arrange.model.tracks().map((t) => ({ id: t.id, name: t.name, clips: __arrange.model.clips().filter((c) => c.span.t === t.id).length, fx: t.fx.length, vol: t.volumeDb })));

// ---------- A song of Anna's that Ben can edit ----------
const made = await api("anna", "/v1/projects", "POST", { name: "Night Drive" });
const night = made.json?.id;
ok("project made", !!night, JSON.stringify(made.json));
await api("anna", `/v1/projects/${night}/members`, "POST", { email: "ben@dev.local", role: "editor" });
const A = await open("anna", night);
await A.click("#demo");
await until(A, () => __arrange.model.clips().length >= 4, null, 30000);
const ids = await A.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));
// The Drums play into a return and carry a plug-in, so both come along.
await A.evaluate((d) => {
  const m = __arrange.model, r = m.addReturn("Plate");
  m.setSend(d, r, -6, false);
  m.addFx(d, { key: "k1", plugin: "vst3:decapitator", name: "Decapitator", vendor: "Soundtoys", format: "VST3" });
}, ids.Drums);
await settled(A);
await sleep(1500);

// ---------- 4. Bring Back Tracks from a version ----------
const v3 = (await api("anna", `/v1/projects/${night}/versions`, "POST", { kind: "named", name: "Mix v3" })).json?.id;
ok("version saved", !!v3);
const keysClips = (await tracksOf(A)).find((t) => t.name === "Keys")?.clips ?? 0;
await A.evaluate(({ keys, bass }) => { __arrange.model.deleteTrack(keys); __arrange.model.setTrack(bass, { volumeDb: -9 }); }, { keys: ids.Keys, bass: ids.Bass });
await settled(A);
const B = await open("ben", night);
ok("Ben sees the Keys gone", await until(B, () => !__arrange.model.tracks().some((t) => t.name === "Keys")));
await A.evaluate(() => { const c = __arrange.collab(); if (c.panel !== "history") c.togglePanel("history"); c.setHistoryTab("versions"); });
await A.click(`[data-version-more="${v3}"]`);
await A.click(`[data-version-bring="${v3}"]`);
ok("the picker lists the version's tracks", await until(A, () => document.querySelectorAll("#track-pick [data-pick]").length >= 4, null, 15000));
const since = await A.evaluate(() => Object.fromEntries([...document.querySelectorAll("#track-pick [data-pick]")].map((e) => [e.textContent.replace(/(deleted since|changed since|same as now).*/, "").trim(), e.textContent.match(/deleted since|changed since|same as now/)?.[0]])));
ok("Keys: deleted since, Bass: changed since, Drums: same as now", since.Keys === "deleted since" && since.Bass === "changed since" && since.Drums === "same as now", JSON.stringify(since));
ok("only the deleted one is ticked", await A.evaluate(() => [...document.querySelectorAll("#track-pick [data-pick]")].filter((e) => e.querySelector("input")?.checked).map((e) => e.textContent).join("|").startsWith("Keys")));
ok("the button counts them", (await A.textContent("#track-pick [data-act=go]")).trim() === "Bring Back 1 Track");
await shot(A, "bring-back.png", "#track-pick");
await A.click("#track-pick [data-act=go]");
ok("the Keys come back with their clips", await until(A, (n) => __arrange.model.tracks().some((t) => t.name === "Keys" && __arrange.model.clips().filter((c) => c.span.t === t.id).length === n), keysClips, 15000), JSON.stringify(await tracksOf(A)));
ok("the rest stays as it is now (Bass at -9 dB)", (await tracksOf(A)).find((t) => t.name === "Bass")?.vol === -9);
ok("Ben gets them too", await until(B, () => __arrange.model.tracks().some((t) => t.name === "Keys"), null, 10000));
ok("a toast says so", await until(A, () => document.body.textContent.includes("Brought back 1 track from “Mix v3”")));
await A.keyboard.press(`${mod}+z`);
ok("one undo takes them away again", await until(A, () => !__arrange.model.tracks().some((t) => t.name === "Keys")));
// A track that's still here comes back next to it, named after the version.
await A.evaluate((v) => __arrange.copy.bringBack(v), v3);
await until(A, () => document.querySelectorAll("#track-pick [data-pick]").length >= 4, null, 15000);
await A.click("#track-pick [data-pick]:has-text('Bass') label, #track-pick [data-pick]:has-text('Bass')");
await A.click("#track-pick [data-act=go]");
ok("a changed track comes back as a second one, named after the version", await until(A, () => __arrange.model.tracks().some((t) => t.name === "Bass (Mix v3)") && __arrange.model.tracks().some((t) => t.name === "Bass")), JSON.stringify((await tracksOf(A)).map((t) => t.name)));
await A.keyboard.press(`${mod}+z`);
await A.keyboard.press(`${mod}+z`); // and the Keys' undo, so the song is as before
// The Preview banner offers it too, on the project as it is now.
const P = await open("anna", night, `&version=${v3}`);
ok("the Preview banner has Bring Back Tracks", await until(P, () => !!document.querySelector("[data-bring-back-preview]"), null, 15000));
await P.click("[data-bring-back-preview]");
ok("it opens the project now with the picker", await until(P, () => !new URL(location.href).searchParams.has("version") && document.querySelectorAll("#track-pick [data-pick]").length >= 4, null, 30000));
await P.context().close();
await closeDialogs(A);

// ---------- 19. Protect Track ----------
await A.click(`.th[data-track="${ids.Drums}"] .name`, { button: "right" });
await A.click("[data-menu=protect-track]");
ok("the header says who protected it, for everyone", await until(B, (d) => /Protected by/.test(document.querySelector(`[data-protect-tag="${d}"]`)?.textContent ?? ""), ids.Drums, 10000));
await shot(B, "protected-track.png", `.th[data-track="${ids.Drums}"]`);
const drumsBefore = await B.evaluate((d) => JSON.stringify([__arrange.model.clips().filter((c) => c.span.t === d).map((c) => [c.span, c.gainDb]), __arrange.model.track(d).volumeDb, __arrange.model.track(d).mute, __arrange.model.track(d).fx.length]), ids.Drums);
await B.evaluate((d) => {
  const m = __arrange.model, c = m.clips().find((x) => x.span.t === d);
  m.split([c.id], c.span.s + 480); m.placeClips([{ id: c.id, span: { ...c.span, s: c.span.s + 960 } }]); m.setClip(c.id, { gainDb: -6 });
  m.setTrack(d, { volumeDb: -20, mute: true }); m.removeFx(d, m.track(d).fx[0].key); m.softDelete([c.id]); m.deleteTrack(d);
  __arrange.act.invalidate();
}, ids.Drums);
ok("nothing on it changes: split, move, gain, fader, mute, plug-in, delete", (await B.evaluate((d) => JSON.stringify([__arrange.model.clips().filter((c) => c.span.t === d).map((c) => [c.span, c.gainDb]), __arrange.model.track(d).volumeDb, __arrange.model.track(d).mute, __arrange.model.track(d).fx.length]), ids.Drums)) === drumsBefore);
ok("and the edit says why", await until(B, () => /Drums is protected by .+: no edits on it until it's unprotected/.test(document.body.textContent)));
await B.evaluate((d) => { __arrange.model.setTrack(d, { name: "Drums kit" }); }, ids.Drums);
ok("its name stays free", (await B.evaluate((d) => __arrange.model.track(d).name, ids.Drums)) === "Drums kit");
await B.evaluate((d) => __arrange.model.setTrack(d, { name: "Drums" }), ids.Drums);
await B.click(`.th[data-track="${ids.Drums}"] .name`, { button: "right" });
ok("the menu shows it ticked", await B.locator("[data-menu=protect-track][aria-checked=true], [data-menu=protect-track]:has(svg)").count() > 0);
await B.click("[data-menu=protect-track]");
ok("anyone who can edit may unprotect, and is told who protected it", await until(B, () => /Drums is unprotected \(.+ protected it\)/.test(document.body.textContent)));
ok("then it edits again", await B.evaluate((d) => { __arrange.model.setTrack(d, { volumeDb: -3 }); return __arrange.model.track(d).volumeDb === -3; }, ids.Drums));
await B.evaluate((d) => __arrange.model.setTrack(d, { volumeDb: 0 }), ids.Drums);
// The tempo track's menu has it too.
await A.evaluate(() => __arrange.model.setProtected(["tempo"], true, "Anna"));
await until(B, () => !!__arrange.model.protectedBy("tempo"));
const bpm = await B.evaluate(() => __arrange.model.bpm());
await B.evaluate(() => { __arrange.model.setTempo(140); __arrange.act.invalidate(); });
const bpmAfter = await B.evaluate(() => __arrange.model.bpm());
ok("a protected tempo track keeps its tempo", bpmAfter === bpm && await until(B, () => /The tempo track is protected/.test(document.body.textContent)),
  `${bpm} -> ${bpmAfter}, protected: ${await B.evaluate(() => JSON.stringify(__arrange.model.protectedBy("tempo")))}, toast: ${await B.evaluate(() => document.querySelector("[role=status], .toast")?.textContent ?? "")}`);
await A.evaluate(() => __arrange.model.setProtected(["tempo"], false, "Anna"));
await closeDialogs(A); await closeDialogs(B);

// ---------- The api: only people in a project read its song or adopt its audio ----------
ok("a stranger can't read the song", (await api("cara", `/v1/projects/${night}/snapshot`)).status >= 400);
ok("a stranger can't read its comments", (await api("cara", `/v1/projects/${night}/snapshot?doc=comments`)).status >= 400);
const hash = "ab".repeat(32);
if (process.env.DATABASE_URL) {
  execFileSync("psql", [process.env.DATABASE_URL, "-qc",
    `set search_path = daw, public; insert into blobs (hash, size, kind, state) values (decode('${hash}', 'hex'), 10, 'audio', 'ready') on conflict do nothing;
     insert into blob_refs (project, hash, state) values ('${night}', decode('${hash}', 'hex'), 'verified') on conflict do nothing;`]);
}

// ---------- 20. Import Tracks from another project ----------
const ep = (await api("anna", "/v1/projects", "POST", { name: "Episode 101" })).json?.id;
const caraEp = (await api("cara", "/v1/projects", "POST", { name: "Cara's" })).json?.id;
if (process.env.DATABASE_URL) {
  const adopt = await api("anna", "/v1/blobs/adopt", "POST", { project: ep, from: night, hashes: [hash] });
  ok("audio from a project she's in is readable in the other without uploading", adopt.json?.hashes?.includes(hash), JSON.stringify(adopt.json));
  ok("a stranger can't take it into her own project", (await api("cara", "/v1/blobs/adopt", "POST", { project: caraEp, from: night, hashes: [hash] })).status >= 400);
}
const E = await open("anna", ep);
await until(E, () => __arrange.model.tracks().length >= 1);
await E.keyboard.press("Alt+Shift+I");
ok("Option+Shift+I asks which project", await until(E, (p) => !!document.querySelector(`#track-pick [data-pick-project="${p}"]`), night, 15000));
await shot(E, "import-tracks-projects.png", "#track-pick");
await E.click(`#track-pick [data-pick-project="${night}"]`);
ok("then lists its tracks with what's on them", await until(E, () => /\d+ clips?/.test(document.querySelector("#track-pick [data-pick-rows]")?.textContent ?? ""), null, 15000));
for (const n of ["Drums", "Bass"]) await E.click(`#track-pick [data-pick]:has-text('${n}')`);
await E.click("#track-pick [data-place=time]");
await shot(E, "import-tracks.png", "#track-pick");
ok("the button counts them", (await E.textContent("#track-pick [data-act=go]")).trim() === "Import 2 Tracks");
await E.click("#track-pick [data-act=go]");
await sleep(3000);
const pickErr = await E.evaluate(() => document.querySelector("#track-pick [role=alert]")?.textContent ?? ""); // the picker closes after a good import: no waiting for an alert
if (pickErr) console.log("picker says:", pickErr);
const srcTracks = await tracksOf(A);
ok("Drums and Bass come in with their clips", await until(E, (want) => want.every((w) => __arrange.model.tracks().some((t) => t.name === w.name && __arrange.model.clips().filter((c) => c.span.t === t.id).length === w.clips)),
  srcTracks.filter((t) => t.name === "Drums" || t.name === "Bass"), 15000), JSON.stringify(await tracksOf(E)));
const drumsHere = await E.evaluate(() => { const m = __arrange.model, t = m.tracks().find((x) => x.name === "Drums"); return { fx: t.fx.map((f) => f.name), sends: Object.keys(t.sends).map((r) => m.returns().find((x) => x.id === r)?.name) }; });
ok("its plug-in and its send come too, to a return of the same name", drumsHere.fx.includes("Decapitator") && drumsHere.sends.includes("Plate"), JSON.stringify(drumsHere));
const sameTime = await E.evaluate(() => __arrange.model.clips().map((c) => c.span.s).sort((a, b) => a - b)[0]);
const srcTime = await A.evaluate((d) => __arrange.model.clips().filter((c) => c.span.t === d).map((c) => c.span.s).sort((a, b) => a - b)[0], ids.Drums);
ok("At Their Time keeps their time", sameTime === srcTime, `${sameTime} vs ${srcTime}`);
const srcFiles = await A.evaluate((t) => { const m = __arrange.model, used = new Set(m.clips().filter((c) => t.includes(c.span.t)).map((c) => c.blob)); return m.files().filter((f) => used.has(f.hash)).length; }, [ids.Drums, ids.Bass]);
ok("their files come into the files list", (await E.evaluate(() => __arrange.model.files().length)) === srcFiles);
await E.keyboard.press(`${mod}+z`);
ok("one undo takes the import away", await until(E, () => !__arrange.model.tracks().some((t) => t.name === "Drums")));
// From the browser panel's Projects menu, at the insert line.
await E.evaluate((p) => __arrange.copy.importFrom(p, "Night Drive"), night);
await until(E, () => document.querySelectorAll("#track-pick [data-pick]").length >= 3, null, 15000);
await E.click("#track-pick [data-pick]:has-text('Drums')");
await E.click("#track-pick [data-place=insert]");
const insert = await E.evaluate(() => { const t = __arrange.model.ticksPerBar() * 8; __arrange.st.stopTick = t; return t; });
await E.click("#track-pick [data-act=go]");
ok("At the Insert Line starts them there", await until(E, (t) => __arrange.model.clips().map((c) => c.span.s).sort((a, b) => a - b)[0] === t, insert, 15000));
await E.context().close();

// ---------- 21. Save as New Project from the track headers ----------
// A comment on the Drums inside the selection comes along when asked to; one on the Keys doesn't.
const bar = await A.evaluate(() => __arrange.model.ticksPerBar());
await A.evaluate(({ d, k, bar }) => {
  const c = __arrange.collab();
  c.draft = { k: "time", s: bar * 2, e: null, track: d }; return c.post("Kick too loud here");
}, { d: ids.Drums, k: ids.Keys, bar });
await A.evaluate(({ k, bar }) => { const c = __arrange.collab(); c.draft = { k: "time", s: bar * 2, e: null, track: k }; return c.post("Keys note"); }, { k: (await tracksOf(A)).find((t) => t.name === "Keys")?.id, bar });
await settled(A);
await A.evaluate(({ d, b, bar }) => { const st = __arrange.st; st.selectedTrack = d; st.trackSel = [d, b]; st.range = { s: bar, e: bar * 4, tracks: [d, b] }; __arrange.act.invalidate(); }, { d: ids.Drums, b: ids.Bass, bar });
// The comments are on the server before the new project reads them.
for (let i = 0; i < 40; i++) {
  const r = await fetch(`${API}/v1/projects/${night}/snapshot?doc=comments`, { headers: { "X-Dev-User": "anna" } });
  if (Buffer.from(await r.arrayBuffer()).includes("Kick too loud here")) break;
  await sleep(250);
}
await A.click(`.th[data-track="${ids.Drums}"] .name`, { button: "right" });
await A.click("[data-menu=save-as-project]");
ok("the sheet names the tracks and the return they send to", await until(A, () => /Drums and Bass, with Return A they send to/.test(document.querySelector("#save-as-project")?.textContent ?? "")), await A.textContent("#save-as-project").catch(() => ""));
ok("Only the selection is ticked, comments aren't", await A.isChecked("#save-as-project [data-only-range] input") && !(await A.isChecked("#save-as-project [data-bring-comments] input")));
ok("the selection is named in bars", (await A.textContent("#save-as-project [data-only-range]")).includes("bars 2 to 4"), await A.textContent("#save-as-project [data-only-range]"));
await A.fill("#save-as-name", "Night Drive rhythm");
await A.click("#save-as-project [data-bring-comments]");
await shot(A, "save-as-project.png", "#save-as-project");
await A.click("#save-as-project [data-act=create]");
ok("it opens the new project", await until(A, (n) => !location.pathname.includes(n) && location.pathname.startsWith("/p/"), night, 30000));
await until(A, () => window.__arrange?.status().joined, null, 30000);
ok("with only those tracks, cut to the selection", await until(A, (bar) => {
  const m = __arrange.model, names = m.tracks().map((t) => t.name).sort().join(",");
  return names === "Bass,Drums" && m.clips().length > 0 && m.clips().every((c) => c.span.s >= bar && c.span.s < bar * 4);
}, bar, 30000), JSON.stringify(await A.evaluate(() => __arrange.model.tracks().map((t) => t.name))));
ok("and the return they send to", await A.evaluate(() => __arrange.model.returns().map((r) => r.name).includes("Plate")));
ok("the Drums' comment came, the Keys' didn't", await until(A, () => { const t = __arrange.collab().threads(); return t.some((x) => x.body === "Kick too loud here") && !t.some((x) => x.body === "Keys note"); }, null, 15000));
ok("the address is clean again", await A.evaluate(() => !new URL(location.href).searchParams.has("from")));
const newId = await A.evaluate(() => __arrange.project());
const owner = await api("anna", `/v1/projects/${newId}`);
ok("the project is hers", owner.json?.name === "Night Drive rhythm", JSON.stringify(owner.json?.name));
await settled(A);
await A.reload();
await until(A, () => window.__arrange?.status().joined, null, 30000);
await sleep(2000);
ok("a reload doesn't bring them in twice", (await A.evaluate(() => __arrange.model.tracks().length)) === 2);

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
