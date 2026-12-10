// A project's docs on the listen page over plain api calls (Leo 2026-12-03: sharing is for listening and reviewing,
// nobody else edits a project, no relay; services/api/src/docs.rs). The page reads the project and its comments as
// they are now (GET /snapshot, its seq in X-Seq), then asks for what came after every 15 s while it's in front and
// when it comes back to the front; the comments written here go up within half a second.
//
// The project doc is only read here; the comments doc takes this person's comments.

import { LoroDoc, VersionVector } from "loro-crdt/web";
import { API_URL, accessToken, displayName, knownDisplayName, linkToken } from "../account";
import { PROTOCOL } from "../protocol";
import { needReload } from "../update";
import { loroReady } from "./loro";

/** The api's largest update in one call (services/common MAX_UPDATE). */
const MAX_UPDATE = 1 << 20;
const POLL_MS = 15_000;
const SEND_MS = 500;

export type DocOptions = {
  project: string;
  /** Dev sign-in (services without SUPABASE_URL). */
  devUser: string | null;
  doc?: "project" | "comments";
  /** Runs before this page's comments go up (comments made signed out get the person's id, claimComments.ts). */
  prepare?: (doc: LoroDoc) => Promise<void>;
};

export interface DocClient {
  doc: LoroDoc;
  user: string;
  /** 0 owner, 1 editor (old), 2 commenter, 3 viewer, -1 not known yet (or no access). */
  role(): number;
  /** The listen page never changes the project. */
  canEdit(): boolean;
  /** Nobody else edits: always alone. */
  alone(): boolean;
  auth(): Promise<Record<string, string>>;
  onChange(cb: () => void): void;
  /** This page's comments up now. */
  flush(): Promise<void>;
  connect(): void;
  close(): void;
}

const hex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
const unhex = (s: string) => new Uint8Array((s.match(/../g) ?? []).map((h) => parseInt(h, 16)));
const unbase64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

const ROLES: Record<string, number> = { owner: 0, editor: 1, commenter: 2, viewer: 3 };
const roles = new Map<string, Promise<number>>();

async function headers(project: string, devUser: string | null): Promise<Record<string, string>> {
  const h: Record<string, string> = {};
  const link = linkToken(project);
  if (link) h["X-Share-Link"] = link;
  if (devUser) return { ...h, "X-Dev-User": devUser };
  const t = await accessToken();
  return t ? { ...h, Authorization: `Bearer ${t}` } : h;
}

/** One api call with the page's headers; 426 shows "Reload to keep working". */
async function call(o: DocOptions, path: string, init: { method?: string; bytes?: Uint8Array } = {}): Promise<Response> {
  const h: Record<string, string> = { "X-Daw": String(PROTOCOL), ...(await headers(o.project, o.devUser)) };
  if (init.bytes) h["Content-Type"] = "application/octet-stream";
  const res = await fetch(`${API_URL}${path}`, { method: init.method ?? "GET", headers: h, body: init.bytes as BodyInit | undefined, keepalive: !!init.bytes && init.bytes.length < 60_000 });
  if (res.status === 426) needReload();
  return res;
}

/** This person's role in the project, asked once per page. */
function roleOf(o: DocOptions): Promise<number> {
  let r = roles.get(o.project);
  if (!r) {
    r = call(o, `/v1/projects/${o.project}`)
      .then(async (res) => (res.ok ? ROLES[((await res.json()) as { role?: string }).role ?? ""] ?? -1 : -1))
      .catch(() => -1);
    roles.set(o.project, r);
  }
  return r;
}

export async function openDoc(o: DocOptions): Promise<DocClient> {
  const kind = o.doc ?? "project";
  const user = o.devUser ?? knownDisplayName() ?? (await displayName());
  await loroReady();
  const doc = new LoroDoc();
  let role = -1;
  void roleOf(o).then((r) => { role = r; fire(); });
  const base = `/v1/projects/${o.project}/docs/${kind}/updates`;
  let seq: number | null = null;
  let server: VersionVector | null = null;
  const listeners: (() => void)[] = [];
  const fire = () => { for (const cb of listeners) cb(); };
  doc.subscribe(() => fire());

  const take = (rows: string[]) => { if (rows.length) doc.importBatch(rows.map(unbase64)); };

  /** The doc as it is now, then what came after. */
  async function load(): Promise<void> {
    const res = await call(o, `/v1/projects/${o.project}/snapshot${kind === "comments" ? "?doc=comments" : ""}`);
    if (!res.ok) return;
    const bytes = new Uint8Array(await res.arrayBuffer());
    if (bytes.length) doc.import(bytes);
    seq = Number(res.headers.get("X-Seq") ?? "0");
  }

  /** What came since the seq this page has (by version vector when the rows were packed away). */
  async function ask(): Promise<void> {
    if (seq === null) { await load(); return; }
    for (;;) {
      const res = await call(o, `${base}?after=${seq}`);
      if (res.status === 304 || !res.ok) return;
      const r = (await res.json()) as { reset?: boolean; seq: number; rows?: string[]; more?: boolean };
      if (r.reset) {
        const again = await call(o, `${base}?vv=${hex(doc.oplogVersion().encode())}`);
        if (!again.ok) return;
        const v = (await again.json()) as { seq: number; vv: string; rows: string[] };
        take(v.rows);
        seq = v.seq;
        server = VersionVector.decode(unhex(v.vv));
        return;
      }
      take(r.rows ?? []);
      seq = r.seq;
      if (!r.more) return;
    }
  }

  // ---------- this page's comments go up ----------
  let sendTimer: number | null = null;
  let sending: Promise<void> | null = null;
  let refused = false;
  async function send(): Promise<void> {
    sendTimer = null;
    if (kind !== "comments" || refused) return;
    if (o.prepare) await o.prepare(doc);
    doc.commit();
    if (!server) {
      const res = await call(o, `${base}?vv=${hex(doc.oplogVersion().encode())}`);
      if (!res.ok) { later(); return; }
      const v = (await res.json()) as { vv: string; rows: string[] };
      take(v.rows);
      server = VersionVector.decode(unhex(v.vv));
    }
    for (let round = 0; round < 4; round++) {
      const from = server!;
      const c = doc.oplogVersion().compare(from);
      if (c === 0 || c === -1) return; // the server has all of it
      const bytes = doc.export({ mode: "update", from });
      if (bytes.length > MAX_UPDATE) { refused = true; return; }
      let res: Response;
      try { res = await call(o, base, { method: "POST", bytes }); } catch { later(); return; }
      if (res.ok || res.status === 409) {
        const v = (await res.json()) as { vv?: string };
        if (v.vv) server = VersionVector.decode(unhex(v.vv));
        if (res.ok) return;
        continue; // the server is elsewhere: send from where it is
      }
      if (res.status >= 500 || res.status === 401 || res.status === 429) { later(); return; }
      refused = true; // a rule or a role: nothing more goes until the page reloads
      console.warn(`comments not taken: ${res.status}`);
      return;
    }
  }
  const later = () => { if (sendTimer === null) sendTimer = window.setTimeout(() => void sendNow(), 5000); };
  // A send asked for while one runs goes after it (that one may have looked already), so no edit waits for the next.
  const sendNow = (): Promise<void> => {
    const run: Promise<void> = Promise.resolve(sending).catch(() => {}).then(send).finally(() => { if (sending === run) sending = null; });
    return (sending = run);
  };
  doc.subscribeLocalUpdates(() => {
    fire();
    if (sendTimer === null) sendTimer = window.setTimeout(() => void sendNow(), SEND_MS);
  });

  let poll: number | null = null;
  const life = new AbortController();
  const tick = () => { if (document.visibilityState === "visible") void ask().catch(() => {}); };

  return {
    doc, user,
    role: () => role,
    canEdit: () => false,
    alone: () => true,
    auth: () => headers(o.project, o.devUser),
    onChange: (cb) => { listeners.push(cb); },
    flush: async () => { doc.commit(); if (sendTimer !== null) clearTimeout(sendTimer); await sendNow(); },
    connect() {
      void load().catch(() => {});
      poll = window.setInterval(tick, POLL_MS);
      addEventListener("focus", tick, { signal: life.signal });
      document.addEventListener("visibilitychange", tick, { signal: life.signal });
      addEventListener("pagehide", () => { if (kind === "comments") void sendNow(); }, { signal: life.signal });
    },
    close() {
      life.abort();
      if (poll !== null) clearInterval(poll);
      if (sendTimer !== null) clearTimeout(sendTimer);
    },
  };
}
