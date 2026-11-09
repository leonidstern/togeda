// Right-click menus end to end: the browser's own menu is blocked on the
// app's surfaces and kept in text fields; the browser panel's sections,
// rows, folders, empty space and preview bar open ours, also from the
// keyboard (Shift+F10); a Home card opens its ••• menu. Local only (UI
// tests stay out of CI). Uses the api and relay the app was built for.
// Usage: node web/scripts/menus-e2e.mjs http://localhost:4173/ [screenshot dir]

import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

// Other projects are in the browser's Projects section (no "‹ Projects" link since 2026-10-28).
async function openProjects(p) {
  if (await p.evaluate(() => document.getElementById("browser")?.hidden ?? true)) await p.click("#sidebar-toggle");
  await p.click('#browser [data-section="projects"]');
}

const APP = process.argv[2];
const SHOTS = process.argv[3];
const API = process.env.API_URL ?? "http://localhost:8081";
if (!APP) throw new Error("usage: menus-e2e.mjs <app url> [shots dir]");
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const api = (path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { "X-Dev-User": "anna", "Content-Type": "application/json" }, body: body && JSON.stringify(body),
}).then((r) => r.json());

const { id: project } = await api("/v1/projects", "POST", { name: "Menus e2e" });

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
const page = await ctx.newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
const until = async (fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
const shot = async (name) => { if (SHOTS) await page.screenshot({ path: `${SHOTS}/${name}.png` }); };
// Every contextmenu event, so a test can ask whether the browser's menu would have shown.
const watch = () => page.evaluate(() => {
  window.__ctx = null;
  addEventListener("contextmenu", (e) => { window.__ctx = e; }, { capture: true });
});
const nativeShown = () => page.evaluate(() => window.__ctx && !window.__ctx.defaultPrevented);
const menuItems = async () => {
  await page.waitForSelector("[role=menu]", { timeout: 3000 }).catch(() => null);
  return page.locator("[role=menu] [role=menuitem], [role=menu] [role=menuitemcheckbox], [role=menu] [role=menuitemradio]").allTextContents();
};
const closeMenu = async () => { await page.keyboard.press("Escape"); await until(() => !document.querySelector("[role=menu]")); };
const rightClick = async (locator, opts = {}) => { await locator.click({ button: "right", ...opts }); };
const row = (text) => page.locator("#browser [role=option]").filter({ hasText: text }).first();

await page.goto(`${APP}p/${project}?dev_user=anna`);
ok("project opens", await until(() => window.__arrange?.status().joined, null, 20000));
await page.mouse.click(900, 300); // audio unlock
await page.click("#demo");
ok("demo song loads", await until(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, 15000));
await watch();

// 0. Every right-click menu of the song keeps the menu rules (../src/arrange/menuRules.ts) and stays short.
const rules = await page.evaluate(() => __arrange.menus());
ok("every right-click menu keeps the rules: keys from the key set, one label per id", rules.problems.length === 0, rules.problems.join(" | "));
ok("each is short enough to scan (18 items at most)", Object.values(rules.counts).every((n) => n <= 18), JSON.stringify(rules.counts));

// 1. A section in the list: switches to it and opens its menu.
await rightClick(page.locator("[data-section=recordings]"));
let items = await menuItems();
ok("a section opens our menu, not the browser's", items.length > 0 && !(await nativeShown()), items.join(" | "));
ok("the Recordings menu filters jams and takes", items.some((t) => /Jams Only/.test(t)) && items.some((t) => /Hide Browser/.test(t)));
ok("right-clicking a section shows it", await page.locator("[data-section=recordings][aria-current]").count() === 1);
await shot("menu-section-recordings");
await page.locator("[role=menu] [data-menu=b-rec-takes]").click();
ok("Takes Only filters the list", await until(() => !document.querySelector("#browser [data-item^='j:']") && !!document.querySelector("#browser [data-item^='t:']")));

// 2. Plug-ins and Places (the screenshot's spot) without Togeda Bridge.
await rightClick(page.locator("[data-section=plugins]"));
items = await menuItems();
ok("Plug-ins opens our menu", items.some((t) => /Open Togeda (Bridge|App)/.test(t)) && items.some((t) => /Hide Browser/.test(t)) && !(await nativeShown()), items.join(" | "));
await shot("menu-section-plugins");
await closeMenu();
await rightClick(page.locator("[data-section=places]"));
items = await menuItems();
ok("Places offers Add Folder", items.some((t) => /Add Folder/.test(t)), items.join(" | "));
await closeMenu();

// 3. A file in Project Audio: its own menu; right-click selects it without previewing.
await page.click("[data-section=project]");
await rightClick(row("Drums"));
items = await menuItems();
ok("a file's menu", ["Preview", "Add to Selected Track at Playhead", "Select Its Clips", "Save to Computer…"].every((l) => items.some((t) => t.includes(l))), items.join(" | "));
ok("right-click selects the row", await row("Drums").getAttribute("aria-selected") === "true");
ok("right-click does not start a preview", !(await page.locator("[aria-label='Stop preview']").count()));
await shot("menu-row-file");
await closeMenu();

// 4. The panel's own space (the list's heading line): the section's menu.
await rightClick(page.locator("#browser .h-9 > span").first());
items = await menuItems();
ok("the panel's space opens the section's menu", items.some((t) => /Import Audio/.test(t)) && items.some((t) => /Show Unused Only/.test(t)) && !(await nativeShown()), items.join(" | "));
await shot("menu-empty-space");
await page.locator("[role=menu] [data-menu=b-unused]").click();
ok("Show Unused Only filters", await until(() => /Every file is used|Unused/.test(document.querySelector("#browser-list")?.textContent ?? "")));
await page.click("#browser button:has-text('All')");

// 5. The preview bar.
const bar = page.locator("#browser [aria-label='Preview on click']");
await rightClick(bar);
items = await menuItems();
ok("the preview bar's menu", items.some((t) => /Preview on Click/.test(t)), items.join(" | "));
await closeMenu();

// 6. The keyboard: Shift+F10 on the list opens the selected row's menu with its first item lit.
await row("Bass").click();
await page.locator("#browser-list").focus();
await page.keyboard.press("Shift+F10");
items = await menuItems();
ok("Shift+F10 opens the row's menu", items.some((t) => /Save to Computer/.test(t)), items.join(" | "));
ok("the menu's first item has the keyboard", await page.evaluate(() => document.activeElement?.getAttribute("role")?.startsWith("menuitem")));
ok("the menu stays open after the browser's own event", await until(() => !!document.querySelector("[role=menu]"), null, 800));
await closeMenu();

// 7. Text fields keep the browser's menu (copy and paste).
await page.waitForTimeout(600); // past the keyboard menu's guard for the browser's own event
await page.evaluate(() => { window.__ctx = null; });
await rightClick(page.locator("#browser-search"));
ok("the search field keeps the browser's menu", await nativeShown());
ok("and opens none of ours", !(await page.locator("[role=menu]").count()));

// 8. Hide Browser.
await rightClick(page.locator("[data-section=library]"));
await menuItems();
await page.locator("[role=menu] [data-menu=b-hide]").click();
ok("Hide Browser hides the panel", await until(() => document.getElementById("browser")?.hidden));

// 9. Projects section (no projects page any more): a row's menu manages the project.
await openProjects(page);
await page.waitForSelector(`[data-item="p:${project}"]`, { timeout: 10000 });
await watch();
await rightClick(page.locator(`[data-item="p:${project}"]`));
items = await menuItems();
ok("the open project's row offers Rename", items.some((t) => /Rename/.test(t)) && !(await nativeShown()), items.join(" | "));
await shot("menu-project-row");
await closeMenu();

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
