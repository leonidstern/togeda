// Browser panel end to end (ui/Browser.tsx): Project Audio with what uses
// each file, search, drags onto the timeline and a track header, takes,
// My Library (a file from another project reused without uploading), Save
// to Computer on a clip, and the panel's width. Uses the api and relay the
// app was built for (dev sign-in) and psql for the library's fixture.
// Usage: DATABASE_URL=... node web/scripts/browser-e2e.mjs http://localhost:4173/ [screenshot dir]

import { execFileSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { readFile } from "node:fs/promises";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
const API = process.env.API_URL ?? "http://localhost:8081";
if (!APP || !process.env.DATABASE_URL) throw new Error("usage: DATABASE_URL=... browser-e2e.mjs <app url> [shots dir]");
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const api = (path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { "X-Dev-User": "anna", "Content-Type": "application/json" }, body: body && JSON.stringify(body),
}).then((r) => r.json());
const sql = (q) => execFileSync("psql", [process.env.DATABASE_URL, "-v", "ON_ERROR_STOP=1", "-qAtc", `set search_path = daw; ${q}`], { encoding: "utf8" });

// Two projects of Anna's: the library file comes in through "Old Song", is
// verified there (as media-jobs would), then shows up in the new one.
const { id: project } = await api("/v1/projects", "POST", { name: "Browser e2e" });
const { id: old } = await api("/v1/projects", "POST", { name: "Old Song" });
const hash = createHash("sha256").update(randomBytes(16)).digest("hex");
sql(`insert into blobs (hash, size, state, rate, frames, format, channels) values (decode('${hash}', 'hex'), 4000, 'ready', 48000, 192000, 'wav', 2)`);
const claim = await api("/v1/blobs/check", "POST", { project: old, files: [{ hash, size: 4000, name: "drum_loop_120.wav" }] });
ok("a claimed file with a name goes into the library", !!claim.files?.[hash]);
sql(`update blob_refs set state = 'verified' where project = '${old}'`);

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2, acceptDownloads: true });
const page = await ctx.newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
const until = async (fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
const shot = async (name) => { if (SHOTS) await page.screenshot({ path: `${SHOTS}/${name}.png` }); };
const clips = () => page.evaluate(() => __arrange.model.clips().map((c) => ({ id: c.id, blob: c.blob, track: c.span.t, s: c.span.s, lane: c.lane })));
const row = (text) => page.locator("#browser [role=option]").filter({ hasText: text }).first();
const blobOf = async (text) => (await row(text).getAttribute("data-item")).slice(2); // p:<hash>

await page.goto(`${APP}p/${project}?dev_user=anna`);
ok("project opens", await until(() => window.__arrange?.status().joined, null, 20000));
await page.mouse.click(900, 300); // audio unlock
await page.click("#demo");
ok("demo song loads", await until(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, 15000));

// 1. Project Audio: each file with its clips; a click selects them.
await page.click("[data-section=project]");
const listed = await page.locator("#browser [data-item^='p:']").count();
const files = await page.evaluate(() => new Set(__arrange.model.clips().map((c) => c.blob)).size);
ok("Project Audio lists every file in the project", listed === files, `${listed} rows, ${files} files`);
await row("Drums").click();
const drumsBlob = await blobOf("Drums");
const drums = (await clips()).filter((c) => c.blob === drumsBlob).map((c) => c.id).sort();
const sel = await page.evaluate(() => [...__arrange.st.selection].sort());
ok("clicking a file selects the clips that use it", sel.length > 0 && JSON.stringify(sel) === JSON.stringify(drums), `${sel.length} selected`);
ok("clicking a file previews it", await until(() => !!document.querySelector("[aria-label='Stop preview']")));
ok("the preview bar names what plays", await until(() => /Drums/.test(document.querySelector("[aria-label='Stop preview']")?.parentElement?.textContent ?? "")));
await shot("browser-project-audio");

// 2. Search across sections.
await page.fill("#browser-search", "voc");
const found = await page.locator("#browser [role=option]").allTextContents();
ok("search finds files and takes", found.length >= 2 && found.every((t) => /voc/i.test(t)), found.join(" | "));
await shot("browser-search");
await page.fill("#browser-search", "");

// 3. Drag a file onto empty space below the tracks: a new track with it.
const before = await clips();
const tracksBefore = await page.evaluate(() => __arrange.model.tracks().length);
// Short tracks (take lanes start hidden), so there's room under the last row (Main) whatever the window and the overview take.
await page.evaluate(() => __arrange.act.trackHeight(null, 36, false));
await page.waitForTimeout(200);
const below = await page.evaluate(() => { const r = __arrange.rows().at(-1); return __arrange.rulerH + r.y + r.h - __arrange.st.scrollY + 12; });
await row("Bass").dragTo(page.locator("#timeline"), { targetPosition: { x: 300, y: below } });
const afterDrop = await clips();
const tracksAfter = await page.evaluate(() => __arrange.model.tracks().length);
ok("dragging a file onto empty space makes a track with the clip", afterDrop.length === before.length + 1 && tracksAfter === tracksBefore + 1,
  `${before.length} -> ${afterDrop.length} clips, ${tracksBefore} -> ${tracksAfter} tracks`);

// 4. Drag onto a track header: the clip lands on that track at the playhead.
const keysTrack = await page.evaluate(() => __arrange.model.tracks().find((t) => t.name === "Keys").id);
await page.click("[data-section=project]");
const guitarBlob = await blobOf("Guitar");
await row("Guitar").dragTo(page.locator(`[data-track="${keysTrack}"]`));
const onKeys = (await clips()).filter((c) => c.track === keysTrack && c.blob === guitarBlob);
ok("dragging onto a track header adds the clip to that track", onKeys.length === 1);

// 5. Recordings: the demo's three vocal takes; double-click adds one to the selected track.
await page.click("[data-section=recordings]");
const takes = await page.locator("#browser [data-item^='t:']").count();
ok("Recordings lists the takes", takes === 3, `${takes} takes`);
await page.evaluate((id) => { __arrange.st.selectedTrack = id; }, keysTrack);
const n0 = (await clips()).length;
await page.locator("#browser [data-item^='t:']").first().dblclick();
ok("double-clicking a take adds it to the selected track", await until((n) => __arrange.model.clips().length === n + 1, n0));
await shot("browser-recordings");

// 6. My Library: the file from "Old Song" goes in without an upload.
await page.click("[data-section=library]");
const libRow = page.locator(`#browser [data-item='l:${hash}']`);
ok("My Library lists the file from another project", await until((h) => !!document.querySelector(`#browser [data-item='l:${h}']`), hash));
const sub = await libRow.textContent();
ok("the library row says where it came from", /From Old Song/.test(sub ?? ""), sub ?? "");
await shot("browser-library");
const n1 = (await clips()).length;
// The server's yes held back 1.5 s: the clip is in long before it (no empty lane). Its download, refused
// until then, is asked for again once the yes is in (this fixture has no audio bytes, so that's as far as it goes).
const asks = [];
const onAsk = (q) => { if (q.url().includes("/v1/blobs/tokens") && (q.postData() ?? "").includes(hash)) asks.push(Date.now()); };
page.on("request", onAsk);
await page.route("**/v1/blobs/check", async (r) => { await new Promise((go) => setTimeout(go, 1500)); await r.continue(); });
const yes = page.waitForResponse("**/v1/blobs/check");
const t0 = Date.now();
await libRow.dblclick();
const quick = await until((n) => __arrange.model.clips().length === n + 1, n1, 1000);
ok("adding a library file puts its clip in at once, before the server answers", quick, `${Date.now() - t0} ms`);
await yes;
const yesAt = Date.now();
for (let i = 0; i < 50 && !asks.some((t) => t >= yesAt); i++) await page.waitForTimeout(100);
ok("after the server's yes, its download is asked for again", asks.some((t) => t >= yesAt), `${asks.length} asks, ${asks.filter((t) => t >= yesAt).length} after the yes`);
page.off("request", onAsk);
await page.unroute("**/v1/blobs/check");
const ref = sql(`select state from blob_refs where project = '${project}' and hash = decode('${hash}', 'hex')`).trim();
ok("the project may now read it, and nothing was uploaded", ref === "verified"
  && sql(`select count(*) from uploads where hash = decode('${hash}', 'hex') and project = '${project}'`).trim() === "0", ref);
// When the server can't say yes, the clip that went in at once comes back out, with a message.
await page.route("**/v1/blobs/check", async (r) => { await new Promise((go) => setTimeout(go, 400)); await r.fulfill({ status: 500, body: "{}" }); });
const n2 = (await clips()).length;
await libRow.dblclick();
const wentIn = await until((n) => __arrange.model.clips().length === n + 1, n2, 2000);
const cameOut = await until((n) => __arrange.model.clips().length === n, n2, 8000);
const said = (await page.locator("[role=alert]").allTextContents()).join(" | "); // "Couldn't …" shows as an error toast
ok("a library file the server refuses comes back out, with a message", wentIn && cameOut && /Couldn't add/.test(said),
  JSON.stringify({ wentIn, cameOut, said }));
await page.unroute("**/v1/blobs/check");

// 7. Save to Computer on a clip: a 24-bit WAV of just the clip.
const bassTrack = await page.evaluate(() => __arrange.model.tracks().find((t) => t.name === "Bass").id);
const bassClip = (await clips()).find((c) => c.track === bassTrack && !c.lane);
const box = await page.evaluate((id) => {
  const c = __arrange.scene().clips.find((x) => x.key === id);
  const r = __arrange.rows()[c.row];
  return { x: (c.s - __arrange.st.scrollTick) * __arrange.st.pxPerTick + 30, y: 40 + r.y - __arrange.st.scrollY + r.h / 2 };
}, bassClip.id);
const canvasBox = await page.locator("#canvas").boundingBox();
await page.mouse.click(canvasBox.x + box.x, canvasBox.y + box.y, { button: "right" });
const [download] = await Promise.all([page.waitForEvent("download", { timeout: 5000 }).catch(() => null), page.click("[role=menuitem]:has-text('Save to Computer')")]);
const wav = download ? await readFile(await download.path()) : null;
const frames = await page.evaluate((id) => __arrange.model.clips().find((c) => c.id === id).span.n, bassClip.id);
// The chunks by name: a BWF time stamp (bext) can come before fmt.
const chunk = (b, id) => { for (let o = 12; o + 8 <= b.length; o += 8 + b.readUInt32LE(o + 4) + (b.readUInt32LE(o + 4) & 1)) if (b.toString("ascii", o, o + 4) === id) return { at: o + 8, size: b.readUInt32LE(o + 4) }; return null; };
const fmt = wav && chunk(wav, "fmt "), data = wav && chunk(wav, "data");
ok("Save to Computer saves the clip as a WAV", !!wav && wav.toString("ascii", 8, 12) === "WAVE" && !!fmt && !!data && wav.readUInt16LE(fmt.at + 14) === 24
  && data.size === frames * wav.readUInt16LE(fmt.at + 2) * 3, download?.suggestedFilename() ?? "no download");

// 8. Width: drag the right edge; it stays after a reload.
const edge = await page.locator("#browser [role=separator]").boundingBox();
await page.mouse.move(edge.x + 3, edge.y + 200);
await page.mouse.down();
await page.mouse.move(edge.x + 63, edge.y + 200, { steps: 4 });
await page.mouse.up();
const w = await page.evaluate(() => document.querySelector("#browser").getBoundingClientRect().width);
await page.reload();
await until(() => window.__arrange?.status().joined, null, 20000);
const w2 = await page.evaluate(() => document.querySelector("#browser").getBoundingClientRect().width);
ok("the panel resizes and keeps its width", Math.abs(w - 340) <= 2 && Math.abs(w2 - w) <= 1, `${w} -> ${w2}`);

// 9. Projects: long names wrap; opening another project brings the panel
// back as it was (section, scroll, list) before the list is fetched again.
const LONG = "A really long project name that cannot fit on one line of the panel";
const fillers = [];
for (let n = 1; n <= 24; n++) fillers.push((await api("/v1/projects", "POST", { name: `Filler ${String(n).padStart(2, "0")}` })).id);
await api("/v1/projects", "POST", { name: LONG }); // newest, so on top
await fetch(`${API}/v1/projects/${fillers[0]}`, { method: "PATCH", headers: { "X-Dev-User": "anna", "Content-Type": "application/json" }, body: JSON.stringify({ trashed: true }) });
await page.reload();
await until(() => window.__arrange?.status().joined, null, 20000);
await page.click("[data-section=projects]");
await until((t) => [...document.querySelectorAll("#browser [role=option]")].some((e) => e.textContent.includes(t)), LONG);
const long = await row(LONG).evaluate((e) => { const t = e.querySelector("span span"); return { h: e.offsetHeight, cut: t.scrollWidth > t.clientWidth + 1 }; });
ok("a long project name wraps instead of being cut off", long.h > 40 && !long.cut, JSON.stringify(long));
await page.evaluate(() => { const l = document.querySelector("#browser-list"); l.scrollTop = l.scrollHeight; });
await page.waitForTimeout(300);
const trash = await page.evaluate(() => ({ row: document.querySelector("[data-item='pt:trash']")?.getAttribute("aria-expanded"), shown: !!document.querySelector("[data-item^='t:']"), hint: document.querySelector("#browser-list").textContent.includes("keeps its place") }));
await page.click("[data-item='pt:trash'] button");
const opened = await page.evaluate(() => !!document.querySelector("[data-item^='t:']"));
await page.click("[data-item='pt:trash'] button");
ok("Trash is a folder, closed to start, and opens; no hint text under the list", trash.row === "false" && !trash.shown && !trash.hint && opened, JSON.stringify({ ...trash, opened }));
await page.evaluate(() => { document.querySelector("#browser-list").scrollTop = 180; });
await page.waitForTimeout(300); // the rows in view draw
const scrolled = await page.evaluate(() => document.querySelector("#browser-list").scrollTop);
let slow = true;
await page.route("**/v1/projects?filter=*", async (r) => { if (slow) await new Promise((f) => setTimeout(f, 3000)); await r.continue(); });
// A row in the middle of the list, so the click doesn't scroll it.
const mid = await page.evaluate(() => {
  const r = document.querySelector("#browser-list").getBoundingClientRect(), c = r.y + r.height / 2;
  const rows = [...document.querySelectorAll("#browser [role=option]")].filter((e) => /Filler \d+/.test(e.textContent) && !/Open now|Trashed/.test(e.textContent))
    .map((e) => ({ e, b: e.getBoundingClientRect() })).filter(({ b }) => b.top >= r.top && b.bottom <= r.bottom);
  rows.sort((a, b) => Math.abs(a.b.top - c) - Math.abs(b.b.top - c));
  return rows[0].e.textContent.match(/Filler \d+/)[0];
});
await row(mid).click();
await page.waitForURL(`**/p/${fillers[Number(mid.slice(7)) - 1]}**`, { timeout: 15000 });
await until(() => window.__arrange?.status().joined, null, 20000);
const back = await page.evaluate((mid) => ({
  section: document.querySelector("[data-section][aria-current]")?.dataset.section,
  scroll: document.querySelector("#browser-list").scrollTop,
  rows: document.querySelectorAll("#browser [role=option]").length,
  now: [...document.querySelectorAll("#browser [role=option]")].find((e) => e.textContent.includes(mid))?.textContent,
}), mid);
ok("opening another project keeps the panel: section, scroll and list", back.section === "projects" && Math.abs(back.scroll - scrolled) <= 2 && back.rows >= 15 && /Open now/.test(back.now ?? ""), JSON.stringify({ scrolled, ...back }));
slow = false;
await page.unroute("**/v1/projects?filter=*");

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
