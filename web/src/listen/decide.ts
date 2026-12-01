// Which page a project address opens: the listen view (./main.tsx) or the editor (../arrange/main.tsx).
// arrange/boot.ts asks before it loads either, so a browser that only listens never downloads the editor.
// Kept tiny on purpose: it imports nothing but the two small modules that know the Togeda window and the dev sign-in.

import { devUser } from "../account";
import { inApp } from "../app";

/** The local stack: the only place a dev user's editor is allowed (a production address with ?dev_user= still listens). */
function localStack(): boolean {
  const h = location.hostname;
  return h === "localhost" || h === "127.0.0.1" || h === "[::1]" || h.endsWith(".localhost");
}

/**
 * Whether this project page is the listen view. A browser always listens (Leo 2026-11-30, "1,2" on the Wasm picks: Edit in
 * Browser is gone, no address parameter or stored key opens the editor). Never in the Togeda window or a version's
 * preview (reviews have their own page, review.html). TEST ONLY: a dev user (`?dev_user=`, the local stack's sign-in,
 * on localhost only) keeps the editor, because the local e2e tests drive it; there `?listen` shows this view.
 */
export function listensHere(): boolean {
  const q = new URLSearchParams(location.search);
  if (inApp || q.get("version")) return false;
  if (devUser() && localStack()) return q.has("listen");
  return true;
}
