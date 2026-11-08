// Group tracks (Logic's summing stacks): Cmd+G on selected tracks puts them
// in a group track that sums them, with its own fader, plug-ins and sends.
// The group folds and unfolds, in Arrangement and Session View; undo, redo,
// ungroup and delete; a second person sees the same group.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/groups-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... groups-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8103";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await sleep(1000);

const browser = await chromium.launch();
const project = randomUUID();
const open = async (user) => {
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 })).newPage();
  page.on("pageerror", (e) => { failed++; console.log("error", user, e.message); });
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}&relay=ws://localhost:${PORT}/v1`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  return page;
};
const page = await open("anna");
await page.click("#demo");
await page.waitForFunction(() => __arrange.model.tracks().length >= 5, null, { timeout: 30000 });
const mod = process.platform === "darwin" ? "Meta" : "Control";
const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));
const clickHead = async (id, modifiers = []) => {
  const box = await page.locator(`#headers .th[data-track="${id}"]`).boundingBox();
  for (const m of modifiers) await page.keyboard.down(m);
  await page.mouse.click(box.x + box.width - 12, box.y + 6);
  for (const m of modifiers) await page.keyboard.up(m);
};
const layout = (p = page) => p.evaluate(() => __arrange.model.tracks().map((t) => [t.name, t.depth ?? 0, t.parent ? __arrange.model.track(t.parent).name : null]));
const shown = () => page.evaluate(() => [...document.querySelectorAll("#headers .th[data-track]")].map((e) => __arrange.model.track(e.dataset.track)?.name));

// 1. Cmd+G on two selected tracks.
await clickHead(ids.Drums);
await clickHead(ids.Bass, [mod]);
await page.keyboard.press(`${mod}+g`);
await sleep(300);
const group = await page.evaluate(() => __arrange.model.tracks().find((t) => t.group)?.id);
ok("Cmd+G makes a group track", !!group);
let l = await layout();
ok("the group sits where the first track was, with both tracks in it", JSON.stringify(l.slice(0, 3)) === JSON.stringify([["Group 1", 0, null], ["Drums", 1, "Group 1"], ["Bass", 1, "Group 1"]]), JSON.stringify(l));
ok("the group is selected", await page.evaluate(() => __arrange.st.selectedTrack) === group);
const routes = await page.evaluate(() => Object.fromEntries([...__arrange.model.routes()].map(([k, v]) => [k, v.to])));
ok("its tracks play into it, and it plays to Main", routes[ids.Drums] === group && routes[ids.Bass] === group && !routes[group], JSON.stringify(routes));
ok("the header says how many tracks it holds", (await page.locator(`[data-group-count="${group}"]`).textContent())?.includes("2 tracks"));
ok("its tracks are indented under it", await page.locator(`#headers .th[data-track="${ids.Drums}"] [data-in-group="${group}"]`).count() === 1);
ok("no Audio To line on the tracks inside", !(await page.locator(`#headers .th[data-track="${ids.Drums}"]`).textContent()).includes("Group 1"));
if (SHOTS) await page.screenshot({ path: join(SHOTS, "group-tracks.png"), clip: { x: 0, y: 40, width: 900, height: 420 } });

// 2. The group has a fader of its own: its volume is the group's, its tracks keep theirs.
await page.evaluate((g) => __arrange.act.volume(g, -6, true), group);
const vols = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.volumeDb])));
ok("the group's fader moves only the group", vols["Group 1"] === -6 && vols.Drums === 0 && vols.Bass === 0, JSON.stringify(vols));

// 3. Close and open it.
await page.click(`[data-group-fold="${group}"]`);
await sleep(200);
let names = await shown();
ok("closing the group hides its tracks", !names.includes("Drums") && !names.includes("Bass") && names.includes("Group 1"), JSON.stringify(names));
const rows = await page.evaluate(() => __arrange.scene().rows.map((r) => r.trackId));
ok("and their lanes", !rows.includes(await page.evaluate(() => __arrange.model.tracks().find((t) => t.name === "Drums").id)));
if (SHOTS) await page.screenshot({ path: join(SHOTS, "group-closed.png"), clip: { x: 0, y: 40, width: 900, height: 300 } });
await page.keyboard.press(`${mod}+Equal`);
await page.waitForSelector("#session:not([hidden])");
let cols = await page.evaluate(() => [...document.querySelectorAll("#session [data-slot$='/new']")].map((e) => e.dataset.slot.split("/")[0]));
ok("Session View hides them too", !cols.includes(ids.Drums) && !cols.includes(ids.Bass));
await page.keyboard.press(`${mod}+Equal`);
await page.click(`[data-group-fold="${group}"]`);
await sleep(200);
names = await shown();
ok("opening it shows them again", names.includes("Drums") && names.includes("Bass"));

// 4. Undo takes the group away in one step; redo brings it back.
await page.keyboard.press(`${mod}+z`); // the group's volume
await page.keyboard.press(`${mod}+z`); // the group
await sleep(300);
l = await layout();
ok("undo takes the group away and puts the tracks back", !l.some((x) => x[0] === "Group 1") && l.every((x) => x[1] === 0) && l[0][0] === "Drums", JSON.stringify(l));
await page.keyboard.press(`${mod}+Shift+z`);
await sleep(300);
l = await layout();
ok("redo brings it back with its tracks in it", JSON.stringify(l.slice(0, 3)) === JSON.stringify([["Group 1", 0, null], ["Drums", 1, "Group 1"], ["Bass", 1, "Group 1"]]), JSON.stringify(l));

// 5. Groups nest; a second person sees the same groups.
const g1 = await page.evaluate(() => __arrange.model.tracks().find((t) => t.group).id);
await clickHead(g1);
await clickHead(ids.Keys, [mod]);
await page.keyboard.press(`${mod}+g`);
await sleep(300);
l = await layout();
ok("a group and a track make a group of their own", JSON.stringify(l.slice(0, 5)) === JSON.stringify([["Group 2", 0, null], ["Group 1", 1, "Group 2"], ["Drums", 2, "Group 1"], ["Bass", 2, "Group 1"], ["Keys", 1, "Group 2"]]), JSON.stringify(l));
const ben = await open("ben");
await ben.waitForFunction(() => __arrange.model.tracks().filter((t) => t.group).length === 2, null, { timeout: 10000 }).catch(() => {});
ok("a second person sees the same groups", JSON.stringify(await layout(ben)) === JSON.stringify(await layout()), JSON.stringify(await layout(ben)));

// 6. Clips stay off a group's row: a paste with the group selected lands on a track.
const pasted = await page.evaluate(() => {
  const m = __arrange.model, c = m.clips()[0];
  __arrange.st.selection = [c.id];
  __arrange.st.selectedTrack = m.tracks().find((t) => t.group).id;
  return m.tracks().filter((t) => t.group).every((g) => !m.clips().some((x) => x.span.t === g.id));
});
await page.keyboard.press(`${mod}+c`);
await page.keyboard.press(`${mod}+v`);
await sleep(300);
const onGroups = await page.evaluate(() => { const m = __arrange.model; return m.clips().filter((c) => m.track(c.span.t)?.group).length; });
ok("no clip lands on a group", pasted && onGroups === 0, `${onGroups}`);

// 7. Ungroup (Cmd+Shift+G) puts the tracks where the group was.
const g2 = await page.evaluate(() => __arrange.model.tracks().find((t) => t.name === "Group 2").id);
await clickHead(g2);
await page.keyboard.press(`${mod}+Shift+g`);
await sleep(300);
l = await layout();
ok("Cmd+Shift+G ungroups", JSON.stringify(l.slice(0, 4)) === JSON.stringify([["Group 1", 0, null], ["Drums", 1, "Group 1"], ["Bass", 1, "Group 1"], ["Keys", 0, null]]), JSON.stringify(l));

// 8. Deleting a group deletes its tracks.
await page.click(`#headers .th[data-track="${g1}"]`, { button: "right", position: { x: 60, y: 8 } });
await page.getByRole("menuitem", { name: "Delete Group and Its Tracks" }).click();
await sleep(300);
l = await layout();
ok("Delete Group and Its Tracks", !l.some((x) => ["Group 1", "Drums", "Bass"].includes(x[0])) && l.some((x) => x[0] === "Keys"), JSON.stringify(l));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
