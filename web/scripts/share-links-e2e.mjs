// Prettier links (Leo 2026-10-29, picks 1, 3 and 6): the Share window's link
// is /p/<song-name>/<code>; it draws the link's preview card; a signed-out
// visitor opens the link and the address stays as it is; the older
// /p/<id>?link=<token> form still works; Make New Link ends the old code
// with a message; a pasted link's preview tags name the song and its card
// (only behind the Pages Functions: `wrangler pages dev web/dist --cwd
// edge/pages`, see docs/dev/setup.md; skipped on `pnpm preview`).
// Needs the api with the media edge (MEDIA_EDGE_URL), which keeps the cards.
// Usage: node web/scripts/share-links-e2e.mjs http://localhost:8788/ [screenshot dir]
// With API_BIN (local-tests.sh) it starts and kills its own media edge
// (EDGE_PORT, default 8787), an api with it on :8093 (the page's calls to
// :8081 go there) and the built app behind edge/pages on :8798, and tests that.
//   API_BIN=services/target/debug/api DATABASE_URL=... MEDIA_TOKEN_SECRET=... \
//   node web/scripts/share-links-e2e.mjs http://localhost:4173/

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync } from "node:fs";
import { readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const OWN = !!process.env.API_BIN;
const APP = OWN ? "http://localhost:8798/" : process.argv[2];
const SHOTS = process.argv[3];
const PAGE_API = "http://localhost:8081";
const API = OWN ? "http://localhost:8093" : process.env.API_URL ?? PAGE_API;
if (!APP) throw new Error("usage: share-links-e2e.mjs <app url> [screenshot dir]");
const procs = [];
// Each in its own group, so wrangler's own children go too, also on a timeout.
process.on("exit", () => procs.forEach((p) => { try { process.kill(-p.pid); } catch { /* gone */ } }));
for (const sig of ["SIGINT", "SIGTERM"]) process.on(sig, () => process.exit(1));
if (OWN) {
  const edge = `http://localhost:${process.env.EDGE_PORT ?? "8787"}`, dir = mkdtempSync(join(tmpdir(), "share-links-e2e-"));
  const media = fileURLToPath(new URL("../../edge/media/", import.meta.url));
  const start = (cmd, args, env = {}) => procs.push(spawn(cmd, args, { cwd: media, env: { ...process.env, ...env }, stdio: ["ignore", "ignore", "inherit"], detached: true }));
  start("pnpm", ["exec", "wrangler", "dev", "--local", "--port", new URL(edge).port, "--persist-to", join(dir, "r2"),
    "--var", `APP_ORIGIN:${new URL(APP).origin}`, "--var", `MEDIA_TOKEN_SECRET:${process.env.MEDIA_TOKEN_SECRET}`]);
  start(resolve(process.env.API_BIN), [], { PORT: "8093", MEDIA_EDGE_URL: edge });
  start("pnpm", ["exec", "wrangler", "pages", "dev", fileURLToPath(new URL("../dist/", import.meta.url)), "--cwd", "../pages",
    "--port", "8798", "--binding", `API_URL=${API}`]);
  for (const url of [`${edge}/healthz`, `${API}/healthz`, APP]) {
    for (let i = 0; ; i++) {
      try { if ((await fetch(url)).ok) break; } catch { /* not up yet */ }
      if (i > 180) throw new Error(`${url} didn't come up`);
      await new Promise((r) => setTimeout(r, 500));
    }
  }
}
const PROTOCOL = (await readFile(new URL("../src/protocol.ts", import.meta.url), "utf8")).match(/PROTOCOL = (\d+)/)[1];
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const api = (user, path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { ...(user ? { "X-Dev-User": user } : {}), "X-Daw": PROTOCOL, "Content-Type": "application/json" }, body: body && JSON.stringify(body),
});
const browser = await chromium.launch();
async function context(user) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
  if (OWN) await ctx.route(`${PAGE_API}/**`, (r) => r.continue({ url: r.request().url().replace(PAGE_API, API) }));
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { failed++; console.log(`[${user}] error`, e.message); });
  return page;
}
const until = async (page, fn, arg, ms = 10000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
const joined = (page) => until(page, () => window.__arrange?.status().joined, null, 20000);
const pick = async (page, trigger, label) => {
  await page.click(trigger);
  await page.getByRole("option", { name: label, exact: true }).click();
};

// Anna's demo song, named Night Drive.
const project = randomUUID();
const A = await context("anna");
await A.goto(`${APP}arrange.html?project=${project}&dev_user=anna`);
await A.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await A.click("#demo");
await A.waitForFunction(() => __arrange.model.tracks().length >= 5);
await api("anna", `/v1/projects/${project}`, "PATCH", { name: "Night Drive" });
await A.reload();
await A.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
// The waveforms, so the card has them (a card drawn before they're in is drawn again once they are).
await A.waitForFunction(() => __arrange.scene().clips.every((c) => c.dim || c.wave), null, { timeout: 20000 });

// 1. The link names the song.
await A.click("#share");
await pick(A, "[role=dialog] [data-name=link]", "Anyone with the link can comment");
const LINK = /\/p\/night-drive\/([0-9A-Za-z]{16})$/;
ok("the link is /p/night-drive/<code>", await until(A, (re) => new RegExp(re).test(document.querySelector("[role=dialog] [data-link-url]")?.textContent ?? ""), LINK.source),
  await A.textContent("[role=dialog] [data-link-url]"));
const link = (await A.textContent("[role=dialog] [data-link-url]")).trim();
const code = LINK.exec(link)[1];
if (SHOTS) await A.screenshot({ path: `${SHOTS}/share-link.png` });

// 2. Its card is drawn and kept with the link.
let info = null;
for (let i = 0; i < 40 && !info?.card; i++) {
  info = await (await api(null, `/v1/links/${code}`)).json();
  if (!info?.card) await new Promise((r) => setTimeout(r, 250));
}
ok("the link says which project it is", info?.project === project && info?.name === "Night Drive" && info?.mode === "comment", JSON.stringify(info));
ok("the card's text: who shared it, length, tracks, tempo", info?.card?.by === "anna" && info.card.tracks >= 5 && info.card.secs > 10 && info.card.bpm > 0, JSON.stringify(info?.card));
const png = await api(null, `/v1/links/${code}/card.png`);
const bytes = Buffer.from(await png.arrayBuffer());
ok("the card is a PNG", png.ok && png.headers.get("content-type") === "image/png" && bytes.subarray(1, 4).toString() === "PNG", `${png.status} ${bytes.length} bytes`);
if (SHOTS) await writeFile(`${SHOTS}/share-card.png`, bytes);
// Copying again with nothing changed doesn't draw it again.
const at = info.card.at;
await A.click("[role=dialog] [data-copy]");
await A.waitForTimeout(1500);
ok("Copy Link with no change keeps the card", (await (await api(null, `/v1/links/${code}`)).json()).card?.at === at);
await A.keyboard.press("Escape");

// 3. What a chat app reads: the song, what the link lets people do, the card.
const html = await (await fetch(link)).text();
if (/property="og:title"/.test(html)) {
  ok("preview title is the song", html.includes('property="og:title" content="Night Drive"'));
  ok("preview says who shared it and what the link does", /og:description" content="anna shared a project · \d+:\d\d · \d+ tracks · \d+ BPM · Anyone with the link can comment"/.test(html),
    html.match(/og:description" content="[^"]*"/)?.[0]);
  const image = html.match(/og:image" content="([^"]+)"/)?.[1] ?? "";
  const img = await fetch(image.replace(/^https?:\/\/[^/]+\//, APP));
  ok("preview picture is the card", image.includes(`/p/night-drive/${code}/card.png`) && img.ok && img.headers.get("content-type") === "image/png", image);
  const pageHeaders = (await fetch(link)).headers;
  ok("the page keeps its own headers, without cross-origin isolation", pageHeaders.get("cross-origin-opener-policy") === "same-origin" && pageHeaders.get("cross-origin-embedder-policy") === null);
} else console.log("SKIP preview tags: the app isn't served through edge/pages");

// 4. A signed-out visitor opens it: the song, view only, the address as it was.
const V = await context("visitor");
await V.goto(link);
ok("visitor joins through the named link", await joined(V));
ok("visitor's role is the link's (signed out: view)", (await V.evaluate(() => __arrange.sync.role())) === 3);
ok("the address stays the named link", new URL(V.url()).pathname === new URL(link).pathname, V.url());
ok("the page is the song", await until(V, () => __arrange.model.tracks().length >= 5));

// 5. The older form of the same link still works.
const token = (await (await api("anna", `/v1/projects/${project}`)).json()).link?.token;
const O = await context("old link");
await O.goto(`${APP}p/${project}?link=${token}`);
ok("an older /p/<id>?link= link still opens the song", await joined(O) && (await O.evaluate(() => __arrange.sync.role())) === 3);

// 6. Make New Link: the old code ends, with a message.
await A.click("#share");
await A.click("[role=dialog] [data-reset]");
ok("Make New Link gives a new code", await until(A, (old) => {
  const t = document.querySelector("[role=dialog] [data-link-url]")?.textContent ?? "";
  return /\/p\/night-drive\/[0-9A-Za-z]{16}$/.test(t) && !t.endsWith(old);
}, code));
const E = await context("ended");
await E.goto(link);
ok("the old link says it's off", await until(E, () => /This link is off/.test(document.querySelector("#review-ended")?.textContent ?? "")));
if (SHOTS) await E.screenshot({ path: `${SHOTS}/link-off.png` });
ok("the api no longer knows the old code", (await api(null, `/v1/links/${code}`)).status === 404);

await browser.close();
console.log(failed ? `${failed} FAILED` : "all passed");
process.exit(failed ? 1 : 0);
