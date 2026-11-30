// Accounts, sharing, comments and versions end to end: three browsers
// (owner, invited commenter, signed-out link visitor) on the home page and
// arrange.html, against the api and relay the app was built for (dev
// sign-in, so both run without SUPABASE_URL).
// Usage: node web/scripts/collab-e2e.mjs http://localhost:4173/ [screenshot dir]

import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

// Other projects are in the browser's Projects section (no "‹ Projects" link since 2026-10-28).
async function openProjects(p) {
  if (await p.evaluate(() => document.getElementById("browser")?.hidden ?? true)) await p.click("#sidebar-toggle");
  await p.click('#browser [data-section="projects"]');
}

const APP = process.argv[2];
const SHOTS = process.argv[3];
const API = process.env.API_URL ?? "http://localhost:8081";
if (!APP) throw new Error("usage: collab-e2e.mjs <app url> [shots dir]");
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const browser = await chromium.launch();

async function context(user) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { failed++; console.log(`[${user}] error`, e.message); });
  page.on("console", (m) => { if (m.type() === "error" && !/Failed to load resource|engine/.test(m.text())) console.log(`[${user}] console`, m.text()); });
  return page;
}
// Our pop-up buttons (ui/kit.tsx Select): open the menu, pick by its label.
const pick = async (page, trigger, label) => {
  await page.click(trigger);
  await page.getByRole("option", { name: label, exact: true }).click();
};
const until = async (page, fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
const joined = (page) => until(page, () => window.__arrange?.status().joined, null, 20000);
const shot = async (page, name) => { if (SHOTS) await page.screenshot({ path: `${SHOTS}/${name}.png` }); };
const api = (user, path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { "X-Dev-User": user, "Content-Type": "application/json" }, body: body && JSON.stringify(body),
});

// 1. Anna signs in (dev): home opens a project at once (no projects page);
// she makes a new one from the browser panel's Projects section.
const A = await context("anna");
await A.goto(`${APP}?dev_user=anna`);
await A.waitForURL(/\/p\/[0-9a-f-]{36}/);
ok("home opens a project straight away", await joined(A));
const first = new URL(A.url()).pathname.split("/")[2];
await openProjects(A);
await A.locator("#browser").getByRole("button", { name: "New Project", exact: true }).click();
await A.waitForURL((u) => /\/p\/[0-9a-f-]{36}/.test(u.pathname) && !u.pathname.includes(first));
const project = new URL(A.url()).pathname.split("/")[2];
ok("New Project opens the arrangement", await joined(A));
ok("title is the project name", await until(A, () => /^Untitled project( \d+)?$/.test(document.querySelector("#project-name")?.textContent ?? "")), await A.evaluate(() => document.querySelector("#project-name")?.textContent + " / " + document.title));

// 2. Share: Ben as commenter, link on for viewers.
await A.click("#share");
await A.fill("[role=dialog] [name=email]", "ben@dev.local");
await pick(A, "[role=dialog] [data-name=invite-role]", "Can comment");
await A.click("[role=dialog] [data-invite]");
ok("invite adds Ben", await until(A, () => /ben@dev\.local/.test(document.querySelector("[role=dialog] .msg")?.textContent ?? "")));
await pick(A, "[role=dialog] [data-name=link]", "Anyone with the link can listen");
ok("link appears, named after the song", await until(A, () => /\/p\/untitled-project(-\d+)?\/[0-9A-Za-z]{16}$/.test(document.querySelector("[role=dialog] [data-link-url]")?.textContent ?? "")),
  await A.textContent("[role=dialog] [data-link-url]"));
const link = await A.textContent("[role=dialog] [data-link-url]");
await shot(A, "share-dialog");
await A.click("[role=dialog] .foot button");

// 3. Ben finds it under Shared with Me and comments on the timeline.
const B = await context("ben");
await B.goto(`${APP}?dev_user=ben`);
await B.waitForURL(/\/p\/[0-9a-f-]{36}/);
await joined(B);
await openProjects(B);
ok("shared project listed for Ben", await until(B, (id) => Boolean(document.querySelector(`[data-item="p:${id}"]`)), project));
if (!B.url().includes(project)) {
  await B.click(`[data-item="p:${project}"]`);
  await B.waitForURL((u) => u.pathname.includes(project));
}
await joined(B);
ok("Ben joins as commenter", (await B.evaluate(() => __arrange.sync.role())) === 2);
ok("no sync problem for a commenter", await until(B, () => __arrange.status().text === "View only"), await B.evaluate(() => __arrange.status().text));
await B.keyboard.press("c");
const box = await B.locator("#canvas").boundingBox();
await B.mouse.click(box.x + 300, box.y + 90);
await B.fill("#draft-body", "Bass is too loud here");
await B.click("[data-post]");
ok("Anna sees Ben's pin", await until(A, () => document.querySelectorAll("#pins .pin").length === 1));

// 4. Anna replies and resolves; Ben sees both.
await A.click("#pins .pin");
ok("pin opens the thread", await until(A, () => document.querySelector("#pin-card")?.textContent.includes("Bass is too loud")));
await A.fill("#reply-body", "Fixed in the mix");
await A.click("[data-reply]");
ok("Ben sees the reply", await until(B, () => document.querySelector("#panel")?.textContent.includes("Fixed in the mix")));
await shot(B, "comments");
await A.click("[data-resolve]");
ok("resolved pin goes away for Ben", await until(B, () => document.querySelectorAll("#pins .pin").length === 0));

// 4b. Ben drags across a range and names Anna with @; Anna sees it as new,
// with "Mentions You"; opening it reads it. Likes, a whole-song comment,
// person filter and Find, Export Comments, and a link to one comment.
const B2 = B; // Ben's page again
await B2.keyboard.press("c");
await B2.mouse.move(box.x + 300, box.y + 90);
await B2.mouse.down();
await B2.mouse.move(box.x + 420, box.y + 90, { steps: 6 });
await B2.mouse.up();
ok("dragging makes a range draft", await until(B2, () => Boolean(document.querySelector("#draft-pin")) && document.querySelectorAll("#pins .pin-line").length === 1 && / to /.test(document.querySelector(".thread.new .where")?.textContent ?? "")),
  await B2.evaluate(() => document.querySelector(".thread.new .where")?.textContent));
// Anna's panel is closed meanwhile (an open Chat reads what comes in).
await A.evaluate(() => __arrange.collab().closePanel());
await B2.click("#draft-body");
await B2.keyboard.type("Score swells early @an");
ok("@ lists people", await until(B2, () => document.querySelector("#mention-list [data-mention=anna]") !== null));
await B2.keyboard.press("Enter");
await B2.keyboard.type("can you check?");
ok("Enter picks the name", (await B2.inputValue("#draft-body")) === "Score swells early @anna can you check?", await B2.inputValue("#draft-body"));
await B2.click("[data-post]");
ok("Anna sees one new thread", await until(A, () => document.querySelector("#comments-new")?.textContent === "1"));
ok("range shows on its track", await until(A, () => document.querySelectorAll("#pins .pin-line").length === 1));
const rangeId = await A.evaluate(() => __arrange.collab().threads().find((t) => t.body.startsWith("Score"))?.id);
await A.click("#comments-toggle");
ok("the Chat shows it under a New line, with the mention", await until(A, () => {
  const m = [...document.querySelectorAll("#chat-list [data-chat-msg]")].find((x) => x.textContent.includes("Score swells"));
  return Boolean(m?.previousElementSibling?.matches("[data-chat-new]") && m.querySelector(".mention")?.textContent === "@anna" && m.querySelector("[data-chat-where]"));
}));
ok("opening the Chat reads it", await until(A, () => !document.querySelector("#comments-new")));
// The page marks it read at once and saves that to the api after: wait for the save.
let reads = {};
for (let i = 0; i < 50 && !reads[rangeId]; i++) {
  if (i) await new Promise((r) => setTimeout(r, 100));
  reads = (await (await api("anna", `/v1/projects/${project}/comment-reads`)).json()).reads;
}
ok("read state kept by the api", Boolean(reads[rangeId]), JSON.stringify(reads));
await B2.keyboard.press("Escape");
await B2.keyboard.press("c");
await B2.click("[data-song-comment]");
await B2.fill("#chat-body", "Mix is great overall");
await B2.click("[data-chat-send]");
ok("a whole-project comment is the newest message, with no pin", await until(A, () => {
  const last = [...document.querySelectorAll("#chat-list [data-chat-msg]")].at(-1);
  return last?.textContent.includes("Mix is great") && !last.querySelector("[data-chat-where]") && document.querySelectorAll("#pins .pin").length === 1;
}));
await pick(A, "[data-cperson]", "ben");
ok("person filter keeps Ben's three (the resolved one too)", await until(A, () => document.querySelectorAll("#chat-list [data-chat-thread]").length === 3));
await A.fill("#comment-search", "swells");
ok("Find narrows to one", await until(A, () => document.querySelectorAll("#chat-list [data-chat-thread]").length === 1));
ok("Find marks the words", await until(A, () => document.querySelector("#chat-list .find-hit")?.textContent === "swells"));
await A.click("[data-comments-more]");
const [csv] = await Promise.all([A.waitForEvent("download"), A.click("[data-export=csv]")]);
const csvText = await (await import("node:fs/promises")).readFile(await csv.path(), "utf8");
ok("CSV has the comment shown", /Score swells early @anna/.test(csvText) && !/Mix is great/.test(csvText) && /Start \(Bars\)/.test(csvText), csvText.slice(0, 200));
await A.fill("#comment-search", "");
await A.click("[data-comments-more]");
const [mid] = await Promise.all([A.waitForEvent("download"), A.click("[data-export=midi]")]);
const midBytes = await (await import("node:fs/promises")).readFile(await mid.path());
ok("MIDI file with markers", midBytes.subarray(0, 4).toString() === "MThd" && midBytes.includes(Buffer.from("Score swells early")) && midBytes.includes(Buffer.from("(whole song)")));
await pick(A, "[data-cperson]", "Everyone");
const L = await context("anna-link");
await L.goto(`${APP}p/${project}?dev_user=anna&comment=${rangeId}`);
await joined(L);
ok("a comment link opens that pin's card", await until(L, (id) => document.querySelector("#pin-card [data-open-thread]")?.getAttribute("data-open-thread") === id, rangeId, 15000));
await L.close();
// Pin a Comment… (the Chat box's pin) opens a box at the panel's foot that says where it goes. Ben only comments, so he sees times, not bars (#139).
await B2.click("[data-new-comment]");
ok("New Comment offers the playhead first", await until(B2, () => /^Playhead: (\d+\.\d+\.\d+|\d+:\d\d\.\d\d)/.test(document.querySelector("#new-comment [data-where]")?.textContent ?? "")),
  await B2.evaluate(() => document.querySelector("#new-comment [data-where]")?.textContent));
await pick(B2, "#new-comment [data-where]", "Whole Project");
await B2.fill("#new-comment-body", "Vocals sit well");
await B2.click("[data-post-new]");
ok("New Comment posts at the spot picked", await until(A, () => [...document.querySelectorAll("#chat-list [data-chat-msg]")].some((t) => t.textContent.includes("Vocals sit well") && !t.hasAttribute("data-pin"))));

// 5. A signed-out visitor opens the view link.
const V = await context("visitor");
await V.goto(link);
ok("visitor joins through the link", await joined(V));
ok("visitor is view-only", (await V.evaluate(() => __arrange.sync.role())) === 3);
ok("view banner shown", await until(V, () => document.querySelector("#collab-banner")?.textContent.includes("You can view")));

// 6. Versions: save, change, restore, undo.
const tracks = () => A.evaluate(() => __arrange.model.tracks().length);
const t0 = await tracks();
await A.click("#history-toggle");
// Anna has only commented so far: the list holds just its start row.
ok("History opens on the Undo tab", await until(A, () => !!document.querySelector("#undo-list [data-step=start]")));
await A.click("#history-versions");
await A.click("[data-save-version]");
await A.fill("#ask [name=answer]", "Before changes");
await A.waitForTimeout(350); // the sheet ignores answers in its first 300 ms (src/ui/ask.tsx)
await A.click("#ask [data-ok]");
ok("named version listed", await until(A, () => document.querySelector("#panel .version.named")?.textContent.includes("Before changes")));
await A.click("#add-track");
await A.click("#add-track");
ok("two tracks added", await until(A, (n) => __arrange.model.tracks().length === n + 2, t0));
await A.click("#panel .version.named [data-restore]");
await A.waitForTimeout(350);
await A.click("#ask [data-ok]");
ok("restore brings the old track list back", await until(A, (n) => __arrange.model.tracks().length === n, t0));
ok("Ben gets the restore toast", await until(B, () => /restored the version/.test(document.querySelector("#toast")?.textContent ?? "")));
ok("restore version listed", await until(A, () => document.querySelector("#panel .version.restore") !== null));
await shot(A, "history");
await A.keyboard.press("ControlOrMeta+z");
ok("undo the restore", await until(A, (n) => __arrange.model.tracks().length === n + 2, t0));

// 7. Preview an earlier version read-only.
const vid = (await (await api("anna", `/v1/projects/${project}/versions`)).json()).versions.find((v) => v.kind === "named").id;
const P = await context("anna-preview");
await P.goto(`${APP}arrange.html?project=${project}&dev_user=anna&version=${vid}`);
ok("preview shows the old state", await until(P, (n) => window.__arrange?.model.tracks().length === n, t0, 15000));
ok("preview banner", await until(P, () => document.querySelector("#collab-banner")?.textContent.includes("Viewing")));
await shot(P, "preview");

// 8. Live role change: Ben becomes an editor and is told at once. "Can view" is no longer given (Leo 2026-10-28).
const people = (await (await api("anna", `/v1/projects/${project}`)).json()).people;
const ben = people.find((p) => p.name === "ben").id;
ok("viewer is no longer a role to give", (await api("anna", `/v1/projects/${project}/members/${ben}`, "PATCH", { role: "viewer" })).status === 400);
await api("anna", `/v1/projects/${project}/members/${ben}`, "PATCH", { role: "editor" });
ok("Ben rejoins as editor", await until(B, () => __arrange.sync.role() === 1, null, 10000));

// 9. Trash hides it from Ben; restore brings it back.
await api("anna", `/v1/projects/${project}`, "PATCH", { trashed: true });
const shared = async () => (await (await api("ben", "/v1/projects?filter=shared")).json()).projects.map((p) => p.id);
ok("trashed project leaves Ben's list", !(await shared()).includes(project));
await api("anna", `/v1/projects/${project}`, "PATCH", { trashed: false });
ok("restored project is back", (await shared()).includes(project));

// 10. A stranger gets no access.
const res = await api("carl", `/v1/projects/${project}`);
ok("stranger is refused", res.status === 403, String(res.status));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
