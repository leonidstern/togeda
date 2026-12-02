// A review sent the way the Togeda app's Send for Review sends it (crates/editor_core/examples/stack_review.rs, which
// runs review::send against the local stack), for the tests of the review and album pages.
// sendReview("anna", { api, edge, app }, ["--name", "Night Drive", "--people", "Priya <priya@example.com>", ...]) →
// { project, n, review, mix, links: [{ name, email, url }] }.
import { execFileSync } from "node:child_process";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const ROOT = resolve(fileURLToPath(new URL("../..", import.meta.url)));
export const MIX = join(ROOT, "web/scripts/fixtures/mix.m4a");
export const COVER = join(ROOT, "web/scripts/fixtures/cover.jpg");

export function sendReview(user, { api, edge, app }, args) {
  const out = execFileSync("cargo", ["run", "-q", "-p", "togeda-editor-core", "--example", "stack_review", "--", "--m4a", MIX, ...args], {
    cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"],
    env: { ...process.env, TOGEDA_API_URL: api, TOGEDA_MEDIA_URL: edge, TOGEDA_WEB_ORIGIN: new URL(app).origin, TOGEDA_DEV_USER: user },
  });
  return JSON.parse(out.trim().split("\n").pop());
}
