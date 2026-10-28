// The waitlist end to end (services/api/src/waitlist.rs): the signed-out home
// form, the gate on new projects, "You're on the waitlist", invites letting
// people in, the admins' Waitlist page, and Send Feedback in the info bar
// (needs the relay on :8080 for the arranger). Starts and kills its own api on
// :8091 with the waitlist on and anna as admin; the page's own api (the CI
// one, waitlist off) is swapped for it where a test needs the gate.
// Usage: API_BIN=../services/target/debug/api DATABASE_URL=... \
//   node web/scripts/waitlist-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { chromium } from "playwright";

const APP = process.argv[2];
const SHOTS = process.argv[3];
const PAGE_API = process.env.API_URL ?? "http://localhost:8081";
const GATED = "http://localhost:8091";
if (!APP || !process.env.API_BIN) throw new Error("usage: API_BIN=... waitlist-e2e.mjs <app url> [shots dir]");
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};

const api = spawn(process.env.API_BIN, [], {
  env: { ...process.env, PORT: "8091", WAITLIST: "on", ADMIN_EMAILS: "anna@dev.local", MEDIA_TOKEN_SECRET: "waitlist-e2e" },
  stdio: ["ignore", "inherit", "inherit"],
});
for (let i = 0; i < 60; i++) {
  try { if ((await fetch(`${GATED}/healthz`)).ok) break; } catch { /* not up yet */ }
  await new Promise((r) => setTimeout(r, 500));
}
const call = async (user, path, method = "GET", body) => {
  const res = await fetch(`${GATED}${path}`, {
    method, body: body && JSON.stringify(body),
    headers: { "Content-Type": "application/json", ...(user ? { "X-Dev-User": user } : {}) },
  });
  return { status: res.status, body: res.status === 204 ? null : await res.json().catch(() => null) };
};
// A fresh name per run, so reruns on one database start from nothing.
const run = Date.now().toString(36);
const dora = `wl-dora-${run}`, erik = `wl-erik-${run}`;
const listed = async (email) => (await call("anna", "/v1/waitlist")).body?.people.find((p) => p.email === email);

try {
  // 1. The gate, through the api.
  const me = await call(dora, "/v1/me");
  ok("not let in: /v1/me says so", me.body?.allowed === false && me.body?.admin === false);
  ok("signing in puts you on the list", (await listed(`${dora}@dev.local`))?.source === "sign-in");
  ok("not let in: can't make a project", (await call(dora, "/v1/projects", "POST", { name: "x" })).body?.error === "waitlist");
  ok("not an admin: can't see the list", (await call(dora, "/v1/waitlist")).status === 403);
  ok("admin: always allowed", (await call("anna", "/v1/me")).body?.admin === true);
  ok("form: joins without signing in", (await call(null, "/v1/waitlist", "POST", { email: `Form-${run}@Example.com` })).status === 204);
  ok("form: email kept in lower case", (await listed(`form-${run}@example.com`))?.source === "form");
  ok("form: not an email is refused", (await call(null, "/v1/waitlist", "POST", { email: "nope" })).status === 400);
  await call(null, "/v1/waitlist", "POST", { email: `bot-${run}@example.com`, website: "spam" });
  ok("form: bots that fill the hidden field are dropped", !(await listed(`bot-${run}@example.com`)));

  // 2. An admin's project invite lets that email in; a guest's doesn't.
  const made = await call("anna", "/v1/projects", "POST", { name: "Waitlist test" });
  await call("anna", `/v1/projects/${made.body.id}/members`, "POST", { email: `${erik}@dev.local`, role: "editor" });
  ok("invite from an allowed person lets them in", (await call(erik, "/v1/me")).body?.allowed === true);
  await call("anna", `/v1/projects/${made.body.id}/members`, "POST", { email: `${dora}@dev.local`, role: "editor" });
  await call("anna", "/v1/waitlist/remove", "POST", { email: `${dora}@dev.local` });
  ok("Remove takes back new projects", (await call(dora, "/v1/me")).body?.allowed === false);
  ok("...but shared projects stay open", (await call(dora, `/v1/projects/${made.body.id}`)).status === 200);
  await call(dora, `/v1/projects/${made.body.id}/members`, "POST", { email: `guest-${run}@example.com`, role: "editor" });
  ok("a guest's invite doesn't let people in", !(await listed(`guest-${run}@example.com`))?.letInAt);

  // 3. The pages.
  const browser = await chromium.launch();
  const page = async (user, gated) => {
    // The guide's size (docs/guide/images: waitlist.png, review.png), with Mac key names.
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
    const p = await ctx.newPage();
    await p.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
    p.on("pageerror", (e) => { failed++; console.log(`[${user ?? "visitor"}] error`, e.message); });
    if (gated) await p.route(`${PAGE_API}/**`, (r) => r.continue({ url: r.request().url().replace(PAGE_API, GATED) }));
    return p;
  };

  const V = await page(null, true);
  await V.goto(APP);
  await V.waitForSelector("#waitlist-email");
  ok("signed out: the waitlist form, no big Google button", await V.locator("#join").isVisible() && /Sign In with Google/.test(await V.locator("#google").textContent()));
  if (SHOTS) {
    await V.fill("#waitlist-email", "sam@example.com");
    const b = await V.locator(".signin").boundingBox();
    await V.screenshot({ path: `${SHOTS}/waitlist.png`, clip: { x: b.x - 120, y: b.y - 48, width: b.width + 240, height: b.height + 96 } });
  }
  await V.fill("#waitlist-email", "not an email");
  await V.click("#join");
  ok("form: asks for a real email", /name@example\.com/.test(await V.locator("#msg").textContent()));
  await V.fill("#waitlist-email", `page-${run}@example.com`);
  await V.click("#join");
  await V.waitForSelector("#joined");
  ok("form: You're on the list", /You're on the list/.test(await V.locator("#joined").textContent()));
  ok("form: listed for the admin", (await listed(`page-${run}@example.com`))?.source === "form");

  const D = await page(`wl-fay-${run}`, true);
  await D.goto(`${APP}?dev_user=wl-fay-${run}`);
  await D.waitForSelector("#on-waitlist");
  ok("signed in, not let in, nothing shared: You're on the waitlist", /wl-fay-.*@dev\.local/.test(await D.locator("#on-waitlist").textContent()));

  const W = await page("anna", true);
  await W.goto(`${APP}waitlist?dev_user=anna`);
  await W.waitForSelector("#waiting");
  const row = W.locator(`[data-email="page-${run}@example.com"]`);
  ok("Waitlist page lists who asked, with where from", /joined with the form/.test(await row.textContent()));
  ok("Waitlist page names the admins", /anna@dev\.local/.test(await W.locator("#admins").textContent()));
  if (SHOTS) await W.screenshot({ path: `${SHOTS}/waitlist-admin.png` });
  await row.locator("[data-let-in]").click();
  await W.waitForSelector(`#let-in-list [data-email="page-${run}@example.com"]`);
  ok("Let In moves them to Let In", /can sign in and make projects now/.test(await W.locator("#msg").textContent()));
  await W.fill("#let-in-email", `typed-${run}@example.com`);
  await W.click("#let-in");
  await W.waitForSelector(`#let-in-list [data-email="typed-${run}@example.com"]`);
  ok("Let In by typing an email", Boolean((await listed(`typed-${run}@example.com`))?.letInAt));
  await W.locator(`[data-email="typed-${run}@example.com"] [data-remove]`).click();
  await W.waitForTimeout(400); // the sheet ignores answers in its first 300 ms (ui/ask.tsx)
  await W.locator("[data-ok]").click();
  await W.waitForSelector(`[data-email="typed-${run}@example.com"]`, { state: "detached" });
  ok("Remove after confirming", !(await listed(`typed-${run}@example.com`)));

  // 4. Send Feedback (the bug in the info bar), read on the Waitlist page; the keyboard opens Keyboard Shortcuts.
  const R = await page("anna", true);
  await R.goto(`${APP}p/${made.body.id}?dev_user=anna`);
  await R.waitForFunction(() => window.__arrange?.status().joined, null, { timeout: 30000 });
  await R.click("#all-projects");
  ok("admins get Waitlist in the Projects section", await R.locator("#open-waitlist").isVisible());
  await R.locator("#browser").getByText("Project Audio", { exact: true }).click();
  await R.hover("#send-feedback");
  ok("the bug names itself in the info bar", /^Send Feedback/.test(await R.locator("#info-text").textContent()));
  await R.click("#open-shortcuts");
  ok("the keyboard opens Keyboard Shortcuts", await R.locator("#shortcuts").isVisible());
  await R.keyboard.press("Escape");
  await R.locator("#shortcuts").waitFor({ state: "detached" });
  if (SHOTS) await R.screenshot({ path: `${SHOTS}/infobar.png`, clip: { x: 760, y: 820, width: 680, height: 40 } });
  await R.click("#send-feedback");
  ok("Send stays off until there are words", await R.locator("#feedback [data-send]").isDisabled());
  await R.fill("#feedback-body", "I'd like MIDI tracks, and a way to export only the selected section.");
  if (SHOTS) await R.locator("#feedback").screenshot({ path: `${SHOTS}/feedback.png` });
  await R.fill("#feedback-body", `I'd like MIDI tracks. ${run}`);
  await R.click("#feedback [data-send]");
  await R.waitForSelector("#feedback [data-done]");
  ok("feedback sent", /Thank you/.test(await R.locator("#feedback-msg").textContent()));
  ok("empty feedback is refused", (await call("anna", "/v1/feedback", "POST", { body: " " })).status === 400);
  ok("feedback: admins only", (await call(dora, "/v1/feedback")).status === 403);
  await W.reload();
  await W.waitForSelector("#feedback li");
  const note = W.locator("#feedback li", { hasText: run });
  ok("Waitlist page shows the feedback, who and where", /anna.*Waitlist test[\s\S]*MIDI tracks/.test(await note.textContent()));
  if (SHOTS) { await note.scrollIntoViewIfNeeded(); await W.screenshot({ path: `${SHOTS}/feedback-admin.png` }); }

  const N = await page(dora, true);
  await N.goto(`${APP}waitlist?dev_user=${dora}`);
  await N.waitForSelector("#not-admin");
  ok("Waitlist page: admins only", /Only Togeda admins/.test(await N.locator("#not-admin").textContent()));
  await browser.close();
} finally {
  api.kill();
}
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
