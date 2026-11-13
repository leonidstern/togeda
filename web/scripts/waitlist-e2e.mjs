// The waitlist end to end (services/api/src/waitlist.rs): the signed-out home
// page (Continue with Google only), the gate on new projects, "You're on the
// waitlist", invites letting people in, the admins' Waitlist page, and Send
// Feedback in the info bar with what's sent with it (the feedback trace,
// issue #218: a session kept over a reload, the stored context, Show What
// They Did) (needs the relay on :8080 for the arranger). Starts and kills its own api on
// :8091 with the waitlist on and anna as admin; the page's own api (the CI
// one, waitlist off) is swapped for it where a test needs the gate.
// Usage: API_BIN=../services/target/debug/api DATABASE_URL=... \
//   node web/scripts/waitlist-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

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
  ok("no joining without Google: the email form is gone", (await call(null, "/v1/waitlist", "POST", { email: `form-${run}@example.com` })).status === 405);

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
  const browser = await chromium.launch({ args: ["--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream"] }); // a test tone for the voice note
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
  await V.waitForSelector("#google");
  ok("signed out: Continue with Google, no email field", /Continue with Google/.test(await V.locator("#google").textContent()) && !(await V.locator("input").count()));
  if (SHOTS) {
    const b = await V.locator(".signin").boundingBox();
    await V.screenshot({ path: `${SHOTS}/waitlist.png`, clip: { x: b.x - 120, y: b.y - 48, width: b.width + 240, height: b.height + 96 } });
  }
  const gus = `wl-gus-${run}`;
  await call(gus, "/v1/me");

  const D = await page(`wl-fay-${run}`, true);
  await D.goto(`${APP}?dev_user=wl-fay-${run}`);
  await D.waitForSelector("#on-waitlist");
  ok("signed in, not let in, nothing shared: You're on the waitlist", /wl-fay-.*@dev\.local/.test(await D.locator("#on-waitlist").textContent()));

  const W = await page("anna", true);
  await W.goto(`${APP}waitlist?dev_user=anna`);
  await W.waitForSelector("#waiting");
  const row = W.locator(`[data-email="${gus}@dev.local"]`);
  ok("Waitlist page lists who asked, with where from", /signed in with Google/.test(await row.textContent()));
  ok("Waitlist page names the admins", /anna@dev\.local/.test(await W.locator("#admins").textContent()));
  if (SHOTS) await W.screenshot({ path: `${SHOTS}/waitlist-admin.png` });
  await row.locator("[data-let-in]").click();
  await W.waitForSelector(`#let-in-list [data-email="${gus}@dev.local"]`);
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
  await R.hover("#send-feedback");
  ok("the bug names itself in the info bar", /^Send Feedback/.test(await R.locator("#info-text").textContent()));
  await R.click("#open-shortcuts");
  ok("the keyboard opens Keyboard Shortcuts", await R.locator("#shortcuts").isVisible());
  await R.keyboard.press("Escape");
  await R.locator("#shortcuts").waitFor({ state: "detached" });
  if (SHOTS) await R.screenshot({ path: `${SHOTS}/infobar.png`, clip: { x: 760, y: 820, width: 680, height: 40 } });
  // The feedback trace (issue #218): a command from a key, then a reload; the
  // session before the reload stays in this browser's store.
  await R.keyboard.press("Meta+Slash");
  await R.locator("#shortcuts").waitFor();
  await R.keyboard.press("Escape");
  await R.locator("#shortcuts").waitFor({ state: "detached" });
  await R.waitForTimeout(4000); // the store writes every 2 s and holds the last 1.5 s back (what each did is added meanwhile)
  await R.reload();
  await R.waitForFunction(() => window.__arrange?.status().joined, null, { timeout: 30000 });
  await R.click("#send-feedback");
  ok("Send stays off until there are words", await R.locator("#feedback [data-send]").isDisabled());
  ok("What's sent: where you are ticked, session and names not",
    await R.locator("#feedback-where").isChecked() && !(await R.locator("#feedback-session").isChecked()) && !(await R.locator("#feedback-names").isChecked()));
  await R.fill("#feedback-body", "I'd like MIDI tracks, and a way to export only the selected section.");
  if (SHOTS) await R.locator("#feedback").screenshot({ path: `${SHOTS}/feedback.png` });
  await R.fill("#feedback-body", `I'd like MIDI tracks. ${run}`);
  await R.click("#feedback-show");
  const now = await R.locator("#feedback-preview").textContent();
  ok("this session goes with Where you are, from its start", /"\d\d:\d\d:\d\d open /.test(now), now.slice(0, 200));
  await R.click("#feedback-show");
  await R.getByText("Include an earlier session").click();
  if (await R.locator("#feedback-session-pick").count()) { // more than one earlier session in this browser: the newest
    await R.locator("#feedback-session-pick").click();
    await R.locator("[role=option]").nth(0).click();
  }
  await R.click("#feedback-show");
  const shown = await R.locator("#feedback-preview").textContent();
  ok("the session before the reload has the key command", /cmd shortcuts key \d+w view/.test(shown), shown.slice(0, 200));
  ok("no names unless ticked", !shown.includes("Waitlist test") && !shown.includes("anna"));
  // A voice note (Leo 2026-10-31, "record voice"): the comments' recorder, about 2 s of Chrome's test tone.
  await R.context().grantPermissions(["microphone"]);
  await R.click("#feedback [data-voice-record]");
  await R.waitForSelector("#feedback [data-voice-recording]");
  ok("Send waits while a note records", await R.locator("#feedback [data-send]").isDisabled());
  await R.waitForTimeout(2000);
  await R.click("#feedback [data-voice-stop]");
  await R.waitForSelector("#feedback [data-voice-take]");
  if (SHOTS) await R.locator("#feedback").screenshot({ path: `${SHOTS}/feedback-voice.png` });
  await R.click("#feedback [data-send]");
  await R.waitForSelector("#feedback [data-done]");
  ok("feedback sent", /Thank you/.test(await R.locator("#feedback-msg").textContent()));
  const withVoice = (await call("anna", "/v1/feedback")).body.feedback.find((f) => f.body.includes(run));
  ok("the voice note is stored with its length and wave", withVoice?.voice?.secs > 1 && /^[0-9]{40}$/.test(withVoice.voice.wave), JSON.stringify(withVoice?.voice));
  const audio = await fetch(`${GATED}/v1/feedback/${withVoice.id}/voice`, { headers: { "X-Dev-User": "anna" } });
  ok("admins get the audio", audio.ok && /^audio\//.test(audio.headers.get("content-type")) && (await audio.arrayBuffer()).byteLength > 1000);
  ok("...and only admins", (await fetch(`${GATED}/v1/feedback/${withVoice.id}/voice`, { headers: { "X-Dev-User": dora } })).status === 403);
  ok("a voice note of an unknown type is refused", (await call("anna", "/v1/feedback", "POST", { body: "x", voice: { data: "AAAA", type: "video/mp4", secs: 1, wave: "" } })).status === 400);
  const stored = (await call("anna", "/v1/feedback")).body.feedback.find((f) => f.body.includes(run));
  ok("the stored context has where they were and their last actions",
    stored?.context?.state?.view === "arrange" && stored.context.events.some((l) => / open /.test(l)) && stored.context.build !== undefined,
    JSON.stringify(stored?.context?.events ?? []).slice(0, 200));
  ok("the stored context has the earlier session", stored?.context?.session?.lines.some((l) => /cmd shortcuts key/.test(l)));
  ok("a context too big is refused", (await call("anna", "/v1/feedback", "POST", { body: "x", context: { pad: "x".repeat(200 * 1024) } })).status === 413);
  ok("a context must be an object", (await call("anna", "/v1/feedback", "POST", { body: "x", context: [1] })).status === 400);
  ok("empty feedback is refused", (await call("anna", "/v1/feedback", "POST", { body: " " })).status === 400);
  ok("feedback: admins only", (await call(dora, "/v1/feedback")).status === 403);
  await W.reload();
  await W.waitForSelector("#feedback li");
  const note = W.locator("#feedback li", { hasText: run });
  ok("Waitlist page shows the feedback, who and where", /anna.*Waitlist test[\s\S]*MIDI tracks/.test(await note.textContent()));
  ok("the Waitlist page plays the voice note", await note.locator("[data-voice-note]").count() === 1 || (await note.locator("[data-voice-note]").waitFor({ timeout: 5000 }).then(() => true, () => false)));
  await note.getByText("Show What They Did").click();
  ok("Show What They Did unfolds their last actions", /cmd|open/.test(await note.locator("[data-events]").textContent()));
  // Feedback as tasks: Done moves an item to Done, and unticking brings it back.
  const id = await note.getAttribute("data-feedback");
  ok("feedback: only admins mark it done", (await call(dora, "/v1/feedback/done", "POST", { id: Number(id), done: true })).status === 403);
  const doneSaved = W.waitForResponse((r) => r.url().endsWith("/v1/feedback/done"));
  await note.locator("[data-done-box]").click();
  await W.waitForSelector(`#feedback-done [data-feedback="${id}"]`);
  await doneSaved;
  await W.reload();
  await W.waitForSelector(`#feedback-done [data-feedback="${id}"]`);
  ok("Done moves feedback to Done, and it stays there", /Done .*ago|Done just now/.test(await W.locator(`#feedback-done [data-feedback="${id}"]`).textContent()));
  if (SHOTS) { await W.locator("#feedback-done").scrollIntoViewIfNeeded(); await W.screenshot({ path: `${SHOTS}/feedback-admin.png` }); }
  // The page moves it at once and saves after: reload only once the save is in.
  const saved = W.waitForResponse((r) => r.url().endsWith("/v1/feedback/done"));
  await W.locator(`#feedback-done [data-feedback="${id}"] [data-done-box]`).click();
  await W.waitForSelector(`#feedback [data-feedback="${id}"]`);
  await saved;
  await W.reload();
  await W.waitForSelector("#feedback li");
  ok("unticking Done brings it back", await W.locator(`#feedback [data-feedback="${id}"]`).count() === 1);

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
