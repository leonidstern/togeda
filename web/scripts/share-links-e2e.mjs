// Prettier links (Leo 2026-10-29, picks 1, 3 and 6): a project's link is
// /p/<song-name>/<code>; its preview card is kept with the link; a signed-out
// visitor opens the link in the listen view and the address stays as it is;
// the older /p/<id>?link=<token> form still works; Make New Link ends the old
// code with a message; a pasted link's preview tags name the song and its card
// (only behind the Pages Functions: `wrangler pages dev web/dist --cwd
// edge/pages`, see docs/dev/setup.md; skipped on `pnpm preview`).
// Set up through the api, as the Togeda app's Share does (the web editor that
// drew the card is gone: the test puts a card the way it did).
// Needs the api with the media edge (MEDIA_EDGE_URL), which keeps the cards.
// Usage: node web/scripts/share-links-e2e.mjs http://localhost:8788/ [screenshot dir]
// With API_BIN (local-tests.sh) it starts and kills its own media edge
// (EDGE_PORT, default 8787), an api with it on :8093 (the page's calls to
// :8081 go there) and the built app behind edge/pages on :8798, and tests that.
//   API_BIN=services/target/debug/api DATABASE_URL=... MEDIA_TOKEN_SECRET=... \
//   node web/scripts/share-links-e2e.mjs http://localhost:4173/

import { spawn } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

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
async function context(who) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
  if (OWN) await ctx.route(`${PAGE_API}/**`, (r) => r.continue({ url: r.request().url().replace(PAGE_API, API) }));
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { failed++; console.log(`[${who}] error`, e.message); });
  return page;
}
const until = async (page, fn, arg, ms = 10000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
// The listen view, named for the project, and never the editor.
const listening = (page) => until(page, () => /Night Drive/.test(document.querySelector("#project-name")?.textContent ?? "") && !window.__arrange, null, 20000);

// Anna's project Night Drive, its link on for comments.
const made = await (await api("anna", "/v1/projects", "POST", { name: "Night Drive" })).json();
const project = made.id;
ok("Anna makes the project", !!project, JSON.stringify(made));
ok("Anna turns its link on", (await api("anna", `/v1/projects/${project}/link`, "PUT", { mode: "comment" })).ok);

// 1. The link names the project.
const LINK = /^\/p\/night-drive\/([0-9A-Za-z]{16})$/;
const info0 = (await (await api("anna", `/v1/projects/${project}`)).json()).link;
const code = info0?.code;
const link = new URL(`p/night-drive/${code}`, APP).href;
ok("the link is /p/night-drive/<code>", LINK.test(new URL(link).pathname), JSON.stringify(info0));

// 2. Its card is kept with the link.
const CARD = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");
const put = await fetch(`${API}/v1/projects/${project}/card?secs=95&tracks=5&bpm=120`, {
  method: "PUT", headers: { "X-Dev-User": "anna", "X-Daw": PROTOCOL, "Content-Type": "image/png" }, body: CARD,
});
ok("an editor puts the card", put.ok, String(put.status));
ok("a stranger can't", (await fetch(`${API}/v1/projects/${project}/card?secs=1&tracks=1&bpm=1`, {
  method: "PUT", headers: { "X-Dev-User": "carl", "X-Daw": PROTOCOL, "Content-Type": "image/png" }, body: CARD,
})).status === 403);
const info = await (await api(null, `/v1/links/${code}`)).json();
ok("the link says which project it is", info?.project === project && info?.name === "Night Drive" && info?.mode === "comment", JSON.stringify(info));
ok("the card's text: who shared it, length, tracks, tempo", info?.card?.by === "anna" && info.card.tracks === 5 && info.card.secs === 95 && info.card.bpm === 120, JSON.stringify(info?.card));
const png = await api(null, `/v1/links/${code}/card.png`);
const bytes = Buffer.from(await png.arrayBuffer());
ok("the card is the PNG", png.ok && png.headers.get("content-type") === "image/png" && bytes.equals(CARD), `${png.status} ${bytes.length} bytes`);

// 3. What a chat app reads: the project, what the link lets people do, the card.
const html = await (await fetch(link)).text();
if (/property="og:title"/.test(html)) {
  ok("preview title is the project", html.includes('property="og:title" content="Night Drive"'));
  ok("preview says who shared it and what the link does", /og:description" content="anna shared a project · 1:35 · 5 tracks · 120 BPM · Anyone with the link can comment"/.test(html),
    html.match(/og:description" content="[^"]*"/)?.[0]);
  const image = html.match(/og:image" content="([^"]+)"/)?.[1] ?? "";
  const img = await fetch(image.replace(/^https?:\/\/[^/]+\//, APP));
  ok("preview picture is the card", image.includes(`/p/night-drive/${code}/card.png`) && img.ok && img.headers.get("content-type") === "image/png", image);
  const pageHeaders = (await fetch(link)).headers;
  ok("the page keeps its own headers, without cross-origin isolation", pageHeaders.get("cross-origin-opener-policy") === "same-origin" && pageHeaders.get("cross-origin-embedder-policy") === null);
} else console.log("SKIP preview tags: the app isn't served through edge/pages");

// 4. A signed-out visitor opens it: the listen view, the address as it was, nothing to comment with.
const V = await context("visitor");
await V.goto(link);
ok("visitor opens the project in the listen view", await listening(V));
ok("the address stays the named link", new URL(V.url()).pathname === new URL(link).pathname, V.url());
ok("signed out, the link only lets them listen", (await V.locator("#listen-comment").count()) === 0);
if (SHOTS) await V.screenshot({ path: `${SHOTS}/share-link-visitor.png` });

// 5. The older form of the same link still works.
const O = await context("old link");
await O.goto(`${APP}p/${project}?link=${info0.token}`);
ok("an older /p/<id>?link= link still opens the project", await listening(O));

// 6. Make New Link: the old code ends, with a message.
const reset = await (await api("anna", `/v1/projects/${project}/link/reset`, "POST")).json();
const fresh = (await (await api("anna", `/v1/projects/${project}`)).json()).link?.code;
ok("Make New Link gives a new code", /^[0-9A-Za-z]{16}$/.test(fresh ?? "") && fresh !== code, JSON.stringify(reset));
const E = await context("ended");
await E.goto(link);
ok("the old link says it's off", await until(E, () => /This link is off/.test(document.body.textContent ?? "")));
if (SHOTS) await E.screenshot({ path: `${SHOTS}/link-off.png` });
ok("the api no longer knows the old code", (await api(null, `/v1/links/${code}`)).status === 404);
ok("the new code opens", (await api(null, `/v1/links/${fresh}`)).ok);

await browser.close();
console.log(failed ? `${failed} FAILED` : "all passed");
process.exit(failed ? 1 : 0);
