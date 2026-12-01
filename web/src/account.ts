// Sign-in and the api (product-ux.md PUX-35, PUX-160; collab-data.md CD-94).
// Supabase holds the session; every api call and relay join carries its
// access token. Sign-in is a full-page redirect (no pop-ups: COOP blocks
// them). Dev: ?dev_user=name (services without SUPABASE_URL) is kept for
// the tab in sessionStorage and sent as X-Dev-User.
// A share link is /p/<song-name>/<code> (./links.ts), or the older page URL
// with ?link=<token>; the code or token is kept per project in localStorage
// and sent as X-Share-Link and in the relay join.

import { createClient, type SupabaseClient } from "@supabase/supabase-js";
import type * as z from "zod/mini";
import { PROTOCOL } from "./protocol";
import { codeIn } from "./links";
import { checked, linkOpenReply, meReply } from "./replies";
import { needReload } from "./update";
import { pathTemplate, trace } from "./traced";
import { WEB_ORIGIN, inApp, inWinApp, signInOnWeb, signInSheet } from "./app";
import { isLocalProject, localProjects } from "./localProjects";
import { appState } from "./appState";

const SUPABASE_URL = import.meta.env.VITE_SUPABASE_URL as string | undefined;
const SUPABASE_KEY = import.meta.env.VITE_SUPABASE_ANON_KEY as string | undefined;
export const API_URL = (import.meta.env.VITE_API_URL as string | undefined) ?? "http://localhost:8081";

let client: SupabaseClient | null = null;
export function supabase(): SupabaseClient | null {
  if (!SUPABASE_URL || !SUPABASE_KEY) return null;
  // The Togeda window signs in with a code it trades for the session (PKCE): the
  // sign-in sheet hands back only the address it ended on (./app.ts).
  // Its session is kept by the app there (./appState.ts), so the native editor is signed in too.
  client ??= createClient(SUPABASE_URL, SUPABASE_KEY, inApp ? { auth: { flowType: "pkce", storage: appState } } : undefined);
  return client;
}

const params = new URLSearchParams(location.search);

function store(kind: "session" | "local"): Pick<Storage, "getItem" | "setItem" | "removeItem"> | null {
  try { return kind === "session" ? sessionStorage : appState; } catch { return null; }
}

/** Where Supabase keeps the signed-in session (its own key), or null without Supabase. */
export function sessionKey(): string | null {
  return SUPABASE_URL ? `sb-${new URL(SUPABASE_URL).hostname.split(".")[0]}-auth-token` : null;
}
/** A session is kept here (signed in once, maybe expired). */
export function keptSession(): boolean {
  const k = sessionKey();
  try { return !!k && store("local")?.getItem(k) != null; } catch { return false; }
}

/** Dev sign-in name, from ?dev_user= or earlier in this tab. */
export function devUser(): string | null {
  const q = params.get("dev_user");
  if (q) store("session")?.setItem("dev_user", q);
  return q ?? store("session")?.getItem("dev_user") ?? null;
}

/** The share link token for a project, from ?link= or an earlier visit. */
export function linkToken(project: string): string | null {
  const q = params.get("link");
  if (q) store("local")?.setItem(`link:${project}`, q);
  return q ?? store("local")?.getItem(`link:${project}`) ?? null;
}

export async function accessToken(): Promise<string> {
  if (devUser()) return "";
  const sb = supabase();
  if (!sb) return "";
  const { data } = await sb.auth.getSession();
  return data.session?.access_token ?? "";
}

/** Waits between tries of a read, in ms. */
const RETRIES = [500, 1000, 2000, 4000];

/** A new access token from Supabase, or "" when the session is gone. */
async function refreshedToken(): Promise<string> {
  const sb = supabase();
  if (!sb || devUser()) return "";
  const { data } = await sb.auth.refreshSession().catch(() => ({ data: { session: null } }));
  return data.session?.access_token ?? "";
}

let meId: Promise<string | null> | null = null;
const ME_KEY = "togeda.me";
/** The id `myUserId` last found, at once and offline too (null once signed out). */
export function knownUserId(): string | null {
  try { return appState.getItem(ME_KEY); } catch { return null; }
}
/**
 * The signed-in person's id as the relay and api know it (`GET /v1/me`), or
 * null when no one is signed in or the api can't be reached (asked again
 * next time). The relay takes a new comment only with this as its author.
 */
export function myUserId(): Promise<string | null> {
  meId ??= signedIn().then((yes) => (yes ? api("/v1/me", { schema: meReply }).then((r) => r.id) : null)).catch(() => null)
    .then((id) => {
      if (!id) meId = null;
      else try { appState.setItem(ME_KEY, id); } catch { /* storage blocked */ }
      return id;
    });
  return meId;
}

export async function signedIn(): Promise<boolean> {
  return Boolean(devUser() || (await accessToken()));
}

type NamedUser = { email?: string; user_metadata?: { full_name?: string; name?: string } };
const nameOf = (u: NamedUser) => u.user_metadata?.full_name || u.user_metadata?.name || (u.email ?? "").split("@")[0] || "Guest";

/** Name shown to others: Google name, else the part of the email before @. */
export async function displayName(): Promise<string> {
  const dev = devUser();
  if (dev) return dev;
  const { data } = (await supabase()?.auth.getSession()) ?? { data: { session: null } };
  const u = data.session?.user;
  return u ? nameOf(u) : "Guest";
}

/**
 * The same name from the session this browser keeps (Supabase's own storage key), at once and offline too:
 * getSession() first refreshes an expired token, which offline retries for up to about 30 s, and a project
 * opens without waiting for that (sync/client.ts openProject). Null when no session is kept here (a sign-in
 * that just came back from Google is still in the address): ask displayName() then.
 */
export function knownDisplayName(): string | null {
  const dev = devUser();
  if (dev) return dev;
  if (!SUPABASE_URL) return "Guest";
  try {
    const kept = JSON.parse(store("local")?.getItem(sessionKey() ?? "") ?? "null") as { user?: NamedUser } | null;
    return kept?.user ? nameOf(kept.user) : null;
  } catch { return null; }
}

/**
 * Back to the same page after sign-in (PUX-35). In the Togeda window,
 * `stay` keeps the page as it is (Share signs in and then goes on).
 */
export async function signInWithGoogle(stay = false): Promise<string | null> {
  const sb = supabase();
  if (!sb) return "Sign-in is not set up here.";
  if (inApp) return signInInApp(sb, stay);
  const { error } = await sb.auth.signInWithOAuth({ provider: "google", options: { redirectTo: location.href } });
  return error?.message ?? null;
}

/**
 * In the Togeda window. On a Mac, sign-in is on the web: the app opens it in the person's browser and keeps the
 * session it gets back (./app.ts signInOnWeb). On Windows, the browser hands back the code and this page trades it.
 * Then the same page again.
 */
async function signInInApp(sb: SupabaseClient, stay: boolean): Promise<string | null> {
  if (!inWinApp) {
    const r = await signInOnWeb(SUPABASE_URL ?? "", SUPABASE_KEY ?? "", `${WEB_ORIGIN}/signed-in`);
    if (r === "canceled") return null;
    if (r) return r;
    if (!stay) location.reload();
    return null;
  }
  const { data, error } = await sb.auth.signInWithOAuth({
    provider: "google", options: { redirectTo: "togeda://auth", skipBrowserRedirect: true },
  });
  if (error || !data.url) return error?.message ?? "Couldn't start sign-in.";
  let back: string | null;
  try { back = await signInSheet(data.url); } catch (e) { return (e as Error).message; }
  if (!back) return null; // closed the sheet
  const url = new URL(back), code = url.searchParams.get("code");
  if (!code) return url.searchParams.get("error_description") ?? "Sign-in didn't finish.";
  const done = await sb.auth.exchangeCodeForSession(code);
  if (done.error) return done.error.message;
  if (!stay) location.reload();
  return null;
}

export async function signOut(): Promise<void> {
  store("session")?.removeItem("dev_user");
  meId = null;
  try { appState.removeItem(ME_KEY); } catch { /* storage blocked */ }
  await supabase()?.auth.signOut();
}

export class ApiError extends Error {
  constructor(readonly status: number, readonly body: Record<string, unknown>) {
    super(String(body.error ?? `HTTP ${status}`));
  }
}

const REVIEW_PATH = /^\/v1\/projects\/[^/]+\/(reviews|reviewers|review-comments)(\/|\?|$)/;
/** JSON api call as the signed-in user (or a link visitor for `project`). */
type ApiInit = { method?: string; body?: unknown; project?: string; bytes?: Uint8Array };
/** A JSON reply, checked against `schema` (./replies.ts). */
export async function api<S extends z.ZodMiniType>(path: string, init: ApiInit & { schema: S }): Promise<z.output<S>>;
/** The reply's bytes. */
export async function api(path: string, init: ApiInit & { raw: true }): Promise<ArrayBuffer>;
/** A call whose reply the page doesn't read. */
export async function api(path: string, init?: ApiInit): Promise<void>;
export async function api(path: string, init: ApiInit & { schema?: z.ZodMiniType; raw?: boolean } = {}): Promise<unknown> {
  // A song that's only on this computer has nothing on the server to ask about
  // (./localProjects.ts): its calls answer at once, and writes wait in the outbox.
  // Its reviews are the exception once it sends mixes for review from here (localProjects.ts reviewOnly).
  if (init.project && path.startsWith(`/v1/projects/${init.project}`) && isLocalProject(init.project)
    && !(REVIEW_PATH.test(path) && localProjects().find((p) => p.id === init.project)?.reviews)) {
    throw new ApiError(409, { error: "only on this computer" });
  }
  // X-Daw is the CSRF header (CD-103) and carries this page's protocol.
  const headers: Record<string, string> = { "X-Daw": String(PROTOCOL) };
  const token = await accessToken();
  if (token) headers.Authorization = `Bearer ${token}`;
  const dev = devUser();
  if (dev) headers["X-Dev-User"] = dev;
  const link = init.project ? linkToken(init.project) : null;
  if (link) headers["X-Share-Link"] = link;
  if (init.body !== undefined) headers["Content-Type"] = "application/json";
  if (init.bytes) headers["Content-Type"] = "application/octet-stream";
  const method = init.method ?? "GET";
  const send = () => fetch(`${API_URL}${path}`, {
    method, headers,
    body: init.bytes ? (init.bytes as BodyInit) : init.body === undefined ? undefined : JSON.stringify(init.body),
  });
  // A read is retried with backoff when the api or the network fails (5xx,
  // or no reply), and a 401 with a token gets one fresh token: a database
  // blip once showed a signed-in user "Sign in" until a reload (2026-10-28).
  let res: Response | null = null;
  // Failed and slow calls go in the feedback trace (traced.ts): method, path template, status, time.
  const t0 = performance.now();
  const note = (status: number) => {
    const ms = Math.round(performance.now() - t0);
    if (status === 0 || status >= 400 || ms > 2000) trace.event("api", { method, path: pathTemplate(path), status, ms });
  };
  for (let i = 0; ; i++) {
    const last = method !== "GET" || i === RETRIES.length;
    try { res = await send(); } catch (e) { if (last) { note(0); throw e; } }
    if (res && res.status === 401 && token && i === 0) {
      const fresh = await refreshedToken();
      if (fresh) { headers.Authorization = `Bearer ${fresh}`; continue; }
    }
    if (last || (res && res.status < 500)) break;
    await new Promise((r) => setTimeout(r, RETRIES[i] * (0.8 + Math.random() * 0.4)));
  }
  note(res?.status ?? 0);
  if (!res) throw new ApiError(0, {});
  if (res.status === 426) needReload(); // the api is newer than this page
  if (!res.ok) throw new ApiError(res.status, await res.json().catch(() => ({})));
  if (init.raw) return await res.arrayBuffer();
  if (!init.schema) return;
  return checked(init.schema, res.status === 204 ? undefined : await res.json(), path);
}

/** allowed: may make projects; admin: runs the waitlist (services/api/src/waitlist.rs). */
export type Me = { id: string; email: string; name: string; allowed?: boolean; admin?: boolean };
export type Person = { id: string; name: string; email: string; role: string };
export type ProjectInfo = {
  id: string; name: string; owner: string; role: "owner" | "editor" | "commenter" | "viewer";
  me: string | null; people: Person[];
  invites?: { email: string; role: string }[];
  link?: { mode: "off" | "view" | "comment" | "edit"; token: string | null; code?: string | null };
};

/** A project's page: /p/<id>, plus query values such as version or link. */
export function projectUrl(id: string, extra: Record<string, string> = {}): string {
  const dev = devUser();
  const q = new URLSearchParams({ ...extra, ...(dev ? { dev_user: dev } : {}) }).toString();
  return `/p/${id}${q ? `?${q}` : ""}`;
}

/** The project a /p/<song-name>/<code> link opened (openLink). */
let opened: { path: string; project: string } | null = null;

/**
 * Opens a /p/<song-name>/<code> link: asks the api which project it is and
 * keeps the code as that project's link. "none" for any other address;
 * "gone" when the link is off or was replaced; "error" when the api didn't answer.
 */
export async function openLink(): Promise<"none" | "ok" | "gone" | "error"> {
  const path = location.pathname, code = codeIn(path, "p");
  if (!code) return "none";
  try {
    const r = await api(`/v1/links/${code}`, { schema: linkOpenReply });
    store("local")?.setItem(`link:${r.project}`, code);
    opened = { path, project: r.project };
    return "ok";
  } catch (e) {
    return e instanceof ApiError && e.status === 404 ? "gone" : "error";
  }
}

/** The project id in a /p/<id> path, a /p/<song-name>/<code> link once opened, or the older ?project= form. */
export function projectFromUrl(): string | null {
  if (opened && opened.path === location.pathname) return opened.project;
  return /^\/p\/([0-9a-f-]{36})\/?$/.exec(location.pathname)?.[1] ?? new URLSearchParams(location.search).get("project");
}

/** This page was opened through a share link (a code, or ?link=). */
export function cameByLink(): boolean {
  return !!opened || params.has("link");
}

const LAST_PROJECT = "togeda.lastProject";

/** The project this browser had open last: studio.togeda.app opens it again. */
export function rememberProject(id: string) {
  try { store("local")?.setItem(LAST_PROJECT, id); } catch { /* full or blocked: start from the newest project */ }
}
export function lastProject(): string | null {
  return store("local")?.getItem(LAST_PROJECT) ?? null;
}

export function homeUrl(): string {
  const dev = devUser();
  return `/${dev ? `?dev_user=${encodeURIComponent(dev)}` : ""}`;
}

export function ago(ms: number): string {
  const s = Math.max(0, (Date.now() - ms) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  if (s < 7 * 86400) return `${Math.floor(s / 86400)} d ago`;
  return new Date(ms).toLocaleDateString();
}
