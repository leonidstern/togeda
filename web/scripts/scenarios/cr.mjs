// Client reviewer scenarios (CR-01, CR-02): the engineer sends the mix for
// review from Share, and the director or A&R opens the link on a phone
// (390 x 844), with no account. Needs the api and the media service.

import { readFileSync } from "node:fs";
import { demo, open, sleep, until } from "./lib.mjs";

const PHONE = { width: 390, height: 844 };
const DAW_WORDS = /\b(tracks?|sections?|clips?|bars?|stems?|Main|fader|region|DAW)\b/gi;

// The page's protocol (src/protocol.ts): an older X-Daw gets 426 from the api.
const PROTOCOL = readFileSync(new URL("../../src/protocol.ts", import.meta.url), "utf8").match(/PROTOCOL = (\d+)/)[1];
/** The api as a dev user. */
const api = (env, user, path, method = "GET", body) => fetch(`${env.api}${path}`, {
  method, headers: { "Content-Type": "application/json", "X-Daw": PROTOCOL, "X-Dev-User": user }, body: body ? JSON.stringify(body) : undefined,
}).then((r) => r.json());
/** Share › Review: a reviewer (name, email) and a label, Make Mix and Send; returns the project's reviews once it's sent. */
async function sendReview(env, page, project, { name, email, label }) {
  await page.click("#share");
  await page.click("[role=dialog] [data-group=share-tab] [data-pick=review]");
  if (await page.locator("[role=dialog] [data-sent-done]").count()) await page.click("[role=dialog] [data-sent-done]");
  await page.fill("[role=dialog] [name=reviewer-name-0]", name);
  await page.fill("[role=dialog] [name=reviewer-email-0]", email);
  await page.fill("[role=dialog] [name=review-label]", label);
  const t0 = Date.now();
  await page.click("[role=dialog] [data-send]");
  const sent = await until(page, () => !!document.querySelector("[role=dialog] [data-review-sent]"), null, 180000);
  const s = (Date.now() - t0) / 1000;
  await page.keyboard.press("Escape");
  if (!sent) throw new Error("the review wasn't sent in 3 min");
  return { s, reviews: (await api(env, "anna", `/v1/projects/${project}/reviews`)).reviews };
}
/** The reviewer's link on a phone-size page. */
async function phone(env, token) {
  const ctx = await env.browser.newContext({ viewport: PHONE, deviceScaleFactor: 3, hasTouch: true });
  env.contexts.push(ctx);
  const p = await ctx.newPage();
  await p.goto(`${env.app}r/${token}`);
  await p.waitForSelector("#review-phone", { timeout: 30000 });
  return p;
}
/** A tap on the scrubber at a time (seconds): where the reviewer moves the playhead. */
async function scrubTo(p, t) {
  const dur = await p.evaluate(() => document.querySelector("audio").duration);
  const b = await p.locator("#review-scrub").boundingBox();
  await p.mouse.click(b.x + (b.width * t) / dur, b.y + b.height / 2);
  await sleep(200);
  return p.evaluate(() => document.querySelector("audio").currentTime);
}
/** + Comment at the playhead, a line (and a voice note), Send. */
async function note(p, body, voice = false) {
  const n = await p.locator("[data-review-thread]").count();
  await p.click("#review-comment");
  if (voice) {
    await p.click("[data-voice-record]");
    await sleep(1500);
    await p.click("[data-voice-stop]");
    await p.waitForSelector("[data-voice-take]");
  }
  if (body) await p.fill("#review-draft", body);
  await p.click("#review-send");
  return until(p, (n) => document.querySelectorAll("[data-review-thread]").length > n, n, 60000);
}
/** The engineer answers a reviewer's comment in the Comments panel (Reviewers), and resolves it if asked. */
async function answer(page, text, body, resolve = false) {
  if (!(await page.locator("#comments-tab-pins").count())) await page.click("#comments-toggle");
  await page.evaluate(() => __arrange.collab().reloadReviews());
  await until(page, (b) => __arrange.collab().threads().some((t) => t.review && t.body === b), text, 20000);
  await page.click("#comments-tab-pins");
  await page.click("[data-cperson]");
  await page.getByRole("option", { name: "Reviewers", exact: true }).click();
  await page.locator("[data-open-thread^='rv:']", { hasText: text }).first().click();
  await page.fill("#reply-body", body);
  await page.click("[data-reply^='rv:']");
  await until(page, (b) => [...document.querySelectorAll("[data-open-thread^='rv:']")].some((x) => x.textContent.includes(b)), body, 10000);
  if (resolve) await page.click("[data-resolve^='rv:']");
}
/** What a phone page says, and the DAW words in it. */
async function words(p) {
  const text = await p.locator("#review-phone").innerText();
  return [...new Set((text.match(DAW_WORDS) ?? []).map((w) => w.toLowerCase()))];
}

export const scenarios = [
  {
    id: "CR-01", title: "Director gives timed notes on a mix from a phone", needs: ["api", "media"], minutes: 7,
    async run(env, r) {
      const { page, project } = await open(env, { keys: "pt" });
      await demo(page);
      const { s, reviews } = await sendReview(env, page, project, { name: "Dana", email: "dana@example.com", label: "Mix v3" });
      r.note(`Share › Review › Make Mix and Send took ${s.toFixed(0)} s`);
      const rv = reviews[0], token = rv?.reviewers[0]?.token;
      r.ok("the review link is made for Dana, no account needed", !!token);
      const t0 = Date.now();
      const p = await phone(env, token);
      await p.click("#review-play");
      const heard = await until(p, () => document.querySelector("audio").currentTime > 0.3, null, 30000);
      r.ok("the mix plays on the phone", heard, `${((Date.now() - t0) / 1000).toFixed(1)} s from opening the link to sound`);
      await p.click("#review-play");
      // Three notes at moments, as Frame.io: tap the time on the scrubber, + Comment, type (or record), Send.
      const want = [[20, "Music too loud here", false], [35, "Can we hear the line better?", false], [50, "", true]];
      const at = [];
      for (const [t, body, voice] of want) { at.push(await scrubTo(p, t)); r.ok(`note at ${t} s posted${voice ? " (a voice note)" : ""}`, await note(p, body, voice)); }
      const first = (Date.now() - t0) / 1000;
      const got = (await api(env, "anna", `/v1/projects/${project}/reviews`)).reviews[0].comments.filter((c) => !c.parent);
      const offs = at.map((t) => { const c = got.find((x) => Math.abs(x.at - t) < 2); return c ? Math.abs(c.at - t) : Infinity; });
      r.ok("the engineer sees each note at its time (±0.5 s)", got.length >= 3 && offs.every((x) => x <= 0.5), `${got.length} notes, ${offs.map((x) => `${x.toFixed(2)} s`).join(", ")} off`);
      r.ok("the voice note is kept with its sound", got.some((c) => c.voice?.s > 1));
      // The engineer answers the first; Dana sees it and replies.
      await answer(page, "Music too loud here", "Pulled the music down 2 dB there.");
      let seen = await until(p, () => /Pulled the music down|1 reply/.test(document.querySelector("#review-phone").textContent), null, 30000);
      if (!seen) { await p.reload(); await p.waitForSelector("#review-phone"); seen = await until(p, () => /Pulled the music down|1 reply/.test(document.querySelector("#review-phone").textContent), null, 10000); r.note("The phone showed the reply only after a reload"); }
      r.ok("Dana sees the engineer's answer on the phone", seen);
      await p.locator("[data-review-thread]", { hasText: "Music too loud here" }).first().click();
      await p.locator("[data-review-thread] textarea").first().fill("Better, thanks.");
      await p.locator("[data-review-reply]").first().click();
      const replied = await until(p, () => document.querySelector("#review-phone").textContent.includes("Better, thanks."), null, 20000);
      const back = (await api(env, "anna", `/v1/projects/${project}/reviews`)).reviews[0].comments.some((c) => c.parent && c.body === "Better, thanks.");
      r.ok("Dana's reply reaches the engineer", replied && back);
      const wide = await p.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      r.ok("everything fits the phone's width (no sideways scroll)", wide <= 0, `${wide} px over`);
      const daw = await words(p);
      if (daw.length) r.missing("Words a director knows only (no DAW terms)", daw.join(", ")); else r.ok("no DAW words on the reviewer's page", true);
      r.note(`${first.toFixed(0)} s from the link to three notes, about 4 taps each (Frame.io: about 8 taps, 1 min to the first note)`);
      await r.shot(p, "phone");
    },
  },
  {
    id: "CR-02", title: "A&R compares two versions and approves the final", needs: ["api", "media"], minutes: 8,
    async run(env, r) {
      const { page, project } = await open(env, { keys: "pt" });
      const t = await demo(page);
      const who = { name: "Sam", email: "sam@example.com" };
      const one = await sendReview(env, page, project, { ...who, label: "Mix v2" });
      const p = await phone(env, one.reviews[0].reviewers[0].token);
      await scrubTo(p, 30);
      await note(p, "Vocal too low in the chorus");
      // The engineer answers, resolves it, raises the vocal and sends Mix v3 to the same person.
      await answer(page, "Vocal too low in the chorus", "Up 2 dB in v3.", true);
      await page.evaluate((id) => __arrange.model.setTrack(id, { volumeDb: 2 }), t.Vocals);
      await sleep(500);
      const two = await sendReview(env, page, project, { ...who, label: "Mix v3" });
      r.ok("Mix v3 goes out as a second version", two.reviews.length === 2, `${two.reviews.length} versions`);
      // Sam, still on v2 at 0:30: the page says a newer version is there.
      await scrubTo(p, 30);
      let newer = await until(p, () => !!document.querySelector("#review-newer"), null, 30000);
      if (!newer) { await p.reload(); await p.waitForSelector("#review-phone"); newer = await until(p, () => !!document.querySelector("#review-newer"), null, 10000); }
      r.ok("the v2 link says a newer version is here, with a link", newer);
      if (!newer) return;
      const before = await p.evaluate(() => document.querySelector("audio").currentTime);
      await p.click("#review-newer");
      await p.waitForSelector("#review-phone");
      await until(p, () => document.querySelector("audio")?.readyState >= 1, null, 20000);
      const after = await p.evaluate(() => document.querySelector("audio").currentTime);
      if (Math.abs(after - before) < 0.5) r.ok("v3 opens at the same moment (A/B at the same spot)", true);
      else r.missing("A/B two versions at the same spot", `v3 opens at ${after.toFixed(1)} s, v2 was at ${before.toFixed(1)} s; and back to v2 is the browser's Back`);
      const text = await p.locator("#review-phone").innerText();
      if (/Vocal too low in the chorus/.test(text)) r.ok("the earlier note shows on v3 as Done", /Done/.test(text));
      else r.missing("Notes from the earlier version on the new one", "v3's page starts with no notes");
      r.missing("Approve a version (Frame.io's Approved)", "the closest is a comment saying Approved");
      r.ok("an \"Approved\" comment posts", await note(p, "Approved for release"));
      r.missing("Download a phone-friendly copy from the review link", "only the team can export (M4A from the Export dialog)");
      const daw = await words(p);
      if (daw.length) r.missing("Words an A&R knows only (no DAW terms)", daw.join(", "));
      await r.shot(p, "versions");
    },
  },
];
