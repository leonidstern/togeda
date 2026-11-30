// QoL package 1 (working together, Leo 2026-10-29) end to end, two browsers
// against the api and relay the app was built for (dev sign-in): Next and
// Previous Comment with their keys, the Notes tab edited by two people at
// once, Follow a collaborator's playback, rename and delete a version (and a
// review's version stays), the invite link in Share, Pin to Top in Projects,
// and the info bar's audio line.
// Usage: node web/scripts/qol-together-e2e.mjs http://localhost:4173/ [screenshot dir]

import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2], SHOTS = process.argv[3];
const API = process.env.API_URL ?? "http://localhost:8081";
if (!APP) throw new Error("usage: qol-together-e2e.mjs <app url> [screenshot dir]");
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
async function open(user, project) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: SHOTS ? 1000 : 860 }, deviceScaleFactor: SHOTS ? 2 : 1 });
  await ctx.grantPermissions(["clipboard-read", "clipboard-write"]);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { failed++; console.log(`[${user}] error`, e.message); });
  await page.goto(`${APP}p/${project}?dev_user=${user}`);
  await until(page, () => window.__arrange?.status().joined && window.__arrange.collab?.(), null, 30000);
  return page;
}
const shot = async (page, name, sel) => { if (SHOTS) await (sel ? page.locator(sel) : page).screenshot({ path: join(SHOTS, name) }); };

// A project of Anna's that Ben can edit.
const made = await api("anna", "/v1/projects", "POST", { name: "QoL together" });
const project = made.json?.id;
ok("project made", !!project, JSON.stringify(made.json));
await api("anna", `/v1/projects/${project}/members`, "POST", { email: "ben@dev.local", role: "editor" });

const A = await open("anna", project);
await A.click("#demo");
await until(A, () => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 4, null, 30000);
const B = await open("ben", project);
ok("both in the project", await until(B, () => __arrange.model.clips().length >= 4));
const bar = await A.evaluate(() => __arrange.model.ticksPerBar());
const ids = await A.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));

// ---------- 8. The info bar's audio line: nothing to say once the song's audio is here ----------
ok("no audio line when everything is here", (await A.locator("#info-loading, #info-upload").count()) === 0);

// ---------- 3. Missing plug-ins: Bridge "runs" and has every plug-in of the song but the Drums' ones ----------
const missingNames = await A.evaluate(() => {
  const { model, bridge } = __arrange, by = (n) => model.tracks().find((t) => t.name === n);
  const add = (t, plugin, name, vendor) => model.addFx(t.id, { key: `k${Math.random().toString(36).slice(2, 8)}`, plugin, name, vendor, format: "VST3" });
  add(by("Drums"), "vst3:decapitator", "Decapitator", "Soundtoys");
  add(by("Bass"), "vst3:proq4", "Pro-Q 4", "FabFilter");
  const drums = by("Drums");
  const all = model.allTracks().concat(model.masterTrack() ?? []).flatMap((t) => t.fx);
  bridge.state = "ready"; bridge.scanning = false;
  bridge.plugins = [...new Map(all.filter((f) => !drums.fx.some((d) => d.plugin === f.plugin)).map((f) => [f.plugin, { id: f.plugin, format: f.format, name: f.name, vendor: f.vendor, version: "", category: "" }])).values()];
  bridge.change("ready");
  return drums.fx.map((f) => f.name);
});
ok("the bar names what's missing and where", missingNames.length > 0 && await until(A, (n) => { const t = document.querySelector("#missing-bar")?.textContent ?? ""; return n.every((x) => t.includes(x)) && t.includes("Drums"); }, missingNames),
  await A.textContent("#missing-bar").catch(() => "no bar"));
await A.click("[data-missing-list]");
ok("Show List lists each one", (await A.locator("#missing-bar [data-missing]").count()) >= missingNames.length);
await shot(A, "missing-bar.png", "#missing-bar");
await A.click("#missing-bar [data-missing] >> nth=0");
ok("a line opens its track in Track View", await until(A, () => __arrange.model.track(__arrange.st.selectedTrack)?.name === "Drums"));
await A.click("[data-missing-close]");
ok("Close hides it", (await A.locator("#missing-bar").count()) === 0);
await A.evaluate(() => { const b = __arrange.bridge; b.state = "off"; b.change("off"); });

// ---------- 1. Next and Previous Comment ----------
await until(A, () => !!__arrange.collab()?.canComment?.());
const post = (body, s, e, track) => A.evaluate(async ({ body, s, e, track }) => {
  const c = __arrange.collab();
  c.draft = { k: "time", s, e, track };
  await c.post(body);
  return c.threads().find((t) => t.body === body)?.id;
}, { body, s, e, track });
const c1 = await post("Kick too loud", 2 * bar, 4 * bar, ids.Drums);
const c2 = await post("Bass muddy here", 9 * bar, 13 * bar, ids.Bass);
const c3 = await post("Keys enter late", 20 * bar, null, null);
ok("three comments", !!c1 && !!c2 && !!c3);
await A.evaluate(() => { __arrange.locate(0); const c = __arrange.collab(); if (c.panel !== "comments") c.togglePanel("comments"); c.openThread = null; c.changed?.(); });
await A.click("#canvas", { position: { x: 5, y: 5 } }).catch(() => {});
await A.keyboard.press(mac ? "Control+Alt+Period" : "Control+Alt+Period");
const state = () => A.evaluate(() => ({ open: __arrange.collab().openThread, range: __arrange.st.range }));
let s1 = await state();
ok("Next Comment opens the first", s1.open === c1, JSON.stringify(s1));
ok("and selects its bars on its track", s1.range?.s === 2 * bar && s1.range?.e === 4 * bar && s1.range?.tracks.length === 1 && s1.range.tracks[0] === ids.Drums, JSON.stringify(s1.range));
ok("the open comment says 1/3", /1\/3/.test(await A.textContent(`#pin-card [data-open-thread="${c1}"] .steps`)));
await shot(A, "comment-next.png", "#panel");
await A.click("[data-thread-next]");
s1 = await state();
ok("Next button goes on to the second", s1.open === c2 && s1.range?.s === 9 * bar, JSON.stringify(s1));
await A.keyboard.press("Control+Alt+Period");
s1 = await state();
ok("a point comment goes there without a range", s1.open === c3 && !s1.range, JSON.stringify(s1));
ok("playhead at the comment", Math.abs((await A.evaluate(() => __arrange.st.stopTick)) - 20 * bar) < 2);
await A.keyboard.press("Control+Alt+Period");
ok("past the last one: it says so and stays", (await state()).open === c3 && /last comment/.test(await A.textContent("#toast").catch(() => "")));
await A.keyboard.press("Control+Alt+Comma");
ok("Previous Comment goes back", (await state()).open === c2);
await A.evaluate((id) => __arrange.collab().resolve(id), c1);
await A.keyboard.press("Control+Alt+Comma");
ok("a resolved comment is skipped", (await state()).open === c2, JSON.stringify(await state()));

// ---------- 15. Notes: one text, two people typing ----------
// An edit of Anna's first, so the Cmd+Z check below has something of hers to undo that isn't the notes.
await A.evaluate((id) => __arrange.undo.step("Rename", () => __arrange.model.setTrack(id, { name: "Keys 2" })), ids.Keys).catch(() => {});
const renamed = await A.evaluate((id) => __arrange.model.track(id)?.name, ids.Keys);
await A.click("#comments-tab-notes");
await A.click("#project-notes");
await A.keyboard.type("Delivery: -24 LUFS, stems 48k 24-bit");
await B.evaluate(() => { const c = __arrange.collab(); if (c.panel !== "comments") c.togglePanel("comments"); c.setCommentsTab("notes"); });
ok("Ben sees Anna's notes as she types", await until(B, () => document.querySelector("#project-notes")?.value.includes("-24 LUFS")));
await B.click("#project-notes");
await B.keyboard.press(mac ? "Meta+ArrowDown" : "Control+End");
await B.keyboard.type("\nMics: boom and two lavs");
await A.keyboard.press(mac ? "Meta+ArrowUp" : "Control+Home");
await A.keyboard.type("To do: plane at 01:04 / ");
const both = (t) => t.includes("To do: plane") && t.includes("Mics: boom") && t.includes("-24 LUFS");
ok("both people's typing stays", await until(A, (f) => { const t = document.querySelector("#project-notes")?.value ?? ""; return t.includes("To do: plane") && t.includes("Mics: boom"); }), await A.inputValue("#project-notes"));
ok("and Ben has the same text", await until(B, (t) => document.querySelector("#project-notes")?.value === t, await A.inputValue("#project-notes")));
ok("both texts complete", both(await B.inputValue("#project-notes")));
await A.evaluate(() => { __arrange.undo.settle?.(); });
const before = await A.evaluate(() => __arrange.model.notes());
await A.evaluate(() => { const r = __arrange.collab(); r.setCommentsTab("comments"); });
await A.keyboard.press(`${mod}+z`); // the song's Undo doesn't eat the notes
await sleep(300);
ok("Cmd+Z in the song leaves the notes", (await A.evaluate(() => __arrange.model.notes())) === before);
ok("and undoes her edit before them", renamed !== "Keys 2" || (await A.evaluate((id) => __arrange.model.track(id)?.name, ids.Keys)) !== "Keys 2", renamed);
await A.evaluate(() => __arrange.collab().setCommentsTab("notes"));
await shot(A, "notes-tab.png", "#panel");
// Stems' Session info.txt takes the notes: the Export window's own box is gone, a line says where they come from.
await A.keyboard.press("Escape");
await A.evaluate(() => __arrange.command("export"));
await A.click('#export-dialog [data-group="kind"] [data-v="stems"]');
ok("Export says Session info.txt has the Notes", /includes the project's Notes/.test(await A.textContent("#export-notes")) && (await A.locator("#export-dialog textarea").count()) === 0);
await A.keyboard.press("Escape");
await A.waitForSelector("#export-dialog", { state: "detached", timeout: 5000 }).catch(() => {});

// ---------- 17. Follow Ben ----------
await B.evaluate(() => { __arrange.locate(__arrange.model.ticksPerBar() * 8); __arrange.play(); });
await sleep(600);
await A.click('[data-person="ben"]');
await A.click('[data-follow="ben"]');
ok("Anna plays when following Ben", await until(A, () => __arrange.engine.playing(), null, 5000));
const gap = async () => {
  const [a, b] = await Promise.all([A.evaluate(() => __arrange.scene().playhead), B.evaluate(() => __arrange.scene().playhead)]);
  return Math.abs(a - b) / bar;
};
await sleep(800);
ok("her playhead is with his", (await gap()) < 1, `${(await gap()).toFixed(2)} bars apart`);
ok("the info bar says who she follows", /Following ben/i.test(await A.textContent("#info-follow")));
await shot(A, "following.png", "#info-bar");
await B.evaluate(() => __arrange.locate(__arrange.model.ticksPerBar() * 24));
await sleep(900);
ok("his jump moves her too", (await gap()) < 1.5, `${(await gap()).toFixed(2)} bars apart`);
await B.evaluate(() => __arrange.stop());
ok("his stop stops her", await until(A, () => !__arrange.engine.playing(), null, 4000));
await B.evaluate(() => __arrange.play());
ok("and his play starts her again", await until(A, () => __arrange.engine.playing(), null, 4000));
await A.keyboard.press("Space"); // her own Stop ends following
ok("her own Space stops following", await until(A, () => !document.querySelector("#info-follow")) && !(await A.evaluate(() => __arrange.engine.playing())));
await B.evaluate(() => __arrange.stop());

// ---------- 22. Rename and delete versions ----------
const v1 = (await api("anna", `/v1/projects/${project}/versions`, "POST", { kind: "named", name: "Mix 1" })).json?.id;
const v2 = (await api("anna", `/v1/projects/${project}/versions`, "POST", { kind: "named", name: "Typo" })).json?.id;
ok("two versions saved", !!v1 && !!v2);
for (let i = 0; i < 3 && (await A.locator("[role=dialog]").count()); i++) await A.keyboard.press("Escape");
ok("no dialog left open before Versions", (await A.locator("[role=dialog]").count()) === 0, await A.locator("[role=dialog]").first().textContent().catch(() => ""));
await A.evaluate(() => { const c = __arrange.collab(); if (c.panel !== "history") c.togglePanel("history"); c.setHistoryTab("versions"); });
await A.click(`[data-version-more="${v1}"]`);
await A.click(`[data-version-rename="${v1}"]`);
await sleep(400); // a question ignores answers in its first 300 ms (ui/ask.tsx)
await A.fill("[role=dialog] input[name=answer]", "Mix 1 for the client");
await A.click("[role=dialog] button:has-text('Rename')");
await sleep(800);
const names = async () => (await api("anna", `/v1/projects/${project}/versions`)).json?.versions.map((v) => v.name) ?? [];
ok("Rename… renames it", await until(A, () => document.querySelector("#panel")?.textContent.includes("Mix 1 for the client")) && (await names()).includes("Mix 1 for the client"), JSON.stringify(await names()));
await shot(A, "version-menu.png", "#panel");
await A.click(`[data-version-more="${v2}"]`);
await A.click(`[data-version-delete="${v2}"]`);
await sleep(400);
await A.click("[role=dialog] button:has-text('Delete')");
ok("Delete Version… deletes it", await until(A, (n) => !document.querySelector("#panel")?.textContent.includes(n), "Typo") && !(await names()).includes("Typo"));
const ro = await api("ben", `/v1/projects/${project}/versions/${v1}`, "PATCH", { name: "" });
ok("an empty name is refused", ro.status === 400, String(ro.status));
// A review sent from v1 (a row straight into the database: sending one needs an uploaded mix and the media edge).
if (process.env.DATABASE_URL) {
  const { execFileSync } = await import("node:child_process");
  const hash = "\\x" + "ab".repeat(32);
  execFileSync("psql", [process.env.DATABASE_URL, "-q", "-c",
    `set search_path = daw, public; insert into blobs (hash, size, state) values ('${hash}', 1, 'ready') on conflict do nothing;
     insert into reviews (project, n, version, mix, duration, expires_at, created_by)
     select '${project}', 1, '${v1}', '${hash}', 1, now() + interval '7 days', id from users where email = 'anna@dev.local'`]);
  const del = await api("anna", `/v1/projects/${project}/versions/${v1}`, "DELETE");
  ok("a version a review uses stays", del.status === 409, String(del.status));
} else console.log("skip: set DATABASE_URL to check that a review's version can't be deleted");

// ---------- 7. The invite link ----------
await A.click("#share");
await A.fill("[role=dialog] [name=email]", "dana@studio.test");
await A.click("[role=dialog] [data-invite]");
ok("after Invite the project's address shows", await until(A, (p) => document.querySelector("[role=dialog] [data-invite-link]")?.textContent.includes(`/p/${p}`), project));
await A.click("[role=dialog] [data-copy-invite]");
ok("Copy Link copies it", (await A.evaluate(() => navigator.clipboard.readText())).endsWith(`/p/${project}`));
ok("a pending invite has Copy Link too", (await A.locator('[role=dialog] [data-copy-invite-row="dana@studio.test"]').count()) === 1);
await shot(A, "invite-link.png", "[role=dialog]");
await A.keyboard.press("Escape");

// ---------- 25. Pin to Top ----------
const other = (await api("anna", "/v1/projects", "POST", { name: "Reel 3 Mix" })).json?.id;
await A.evaluate(() => { if (document.getElementById("browser")?.hidden ?? true) document.querySelector("#sidebar-toggle")?.click(); });
await A.click('#browser [data-section="projects"]');
await A.evaluate(() => window.dispatchEvent(new Event("togeda:projects")));
ok("the other project is listed", await until(A, (id) => !!document.querySelector(`[data-item="p:${id}"]`), other));
await A.click(`[data-item="p:${other}"]`, { button: "right" });
await A.getByRole("menuitem", { name: "Pin to Top" }).click();
ok("Pin to Top keeps it for this person", await until(A, (id) => JSON.parse(localStorage.getItem("togeda.pins") ?? "[]").includes(id), other));
ok("it is listed first, under Pinned", await until(A, (id) => {
  const rows = [...document.querySelectorAll("#browser [data-item^='p:']")].map((e) => e.getAttribute("data-item"));
  return rows[0] === `p:${id}` && document.querySelector("#browser")?.textContent.includes("Pinned");
}, other), await A.evaluate(() => [...document.querySelectorAll("#browser [data-item^='p:']")].slice(0, 3).map((e) => e.textContent).join(" | ")));
await shot(A, "pinned.png", "#browser");

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
