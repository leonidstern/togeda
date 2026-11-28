// Bringing a .togeda's edits into a song this computer already has (Togeda
// for Mac, Leo 2026-11-08 "do 1-4", item 4): a backup, or the same song
// worked on another Mac or by someone with no network. Loro merges the
// histories itself: the file's song and comments come in as edits this song
// doesn't have yet, nothing on either side is lost, and edits made at the
// same time settle as any two collaborators' do (collab-data CD rules).
//
// - Nothing new: the song just opens, "Already up to date".
// - It asks first, in plain words: how many changes, by whom.
// - Imported edits can't be one Undo step (Undo only takes this tab's own
//   edits), so Togeda saves a version first, "Before bringing in <file>",
//   and History > Versions goes back.
// - The file's authors' peers are adopted (sync/client.ts adoptPeers): their
//   edits go up like this browser's own other tabs' do.
// - A song still only on this computer takes any file's edits: they go up
//   with it at Share, as a song opened from a copied file does.
// - An online song only takes edits whose authors the server already knows
//   as this person (CD-55: a peer belongs to the first account that sent it,
//   and the relay refuses another account's peers). Edits by someone else,
//   or from a copy that never went online, can't go up from here: they
//   would be refused, or pinned to this account for good and refuse their
//   real author later. Those files open as a separate song instead.

import { LoroDoc, type VersionVector } from "loro-crdt/web";
import type { SyncClient } from "../sync/client";
import type { SongParts } from "./songFile";

/** What a file's history has that a doc doesn't: edits (ops) by peer. */
export type NewEdits = { total: number; byPeer: Map<string, number>; messages: string[] };

const none = (): NewEdits => ({ total: 0, byPeer: new Map(), messages: [] });

/** The changes in `file` (a Loro snapshot) that `have` doesn't include, counted by author peer. */
export function newEdits(have: VersionVector, file: Uint8Array): NewEdits {
  const f = new LoroDoc();
  f.import(file);
  const json = f.exportJsonUpdates(have, f.oplogVersion(), false);
  const out = none();
  // Loro joins a peer's back-to-back commits into one change, so edits are counted by op (a value set, a clip moved).
  for (const ch of json.changes) {
    const peer = String(ch.id).split("@")[1];
    if (!peer) continue;
    const n = Math.max(1, ch.ops.length);
    out.byPeer.set(peer, (out.byPeer.get(peer) ?? 0) + n);
    out.total += n;
    // Commit names ("<agent>: <what>", web/scripts/headless/togeda.ts), each once, in order.
    const msg = (ch as { msg?: string | null }).msg;
    if (msg && !out.messages.includes(msg)) out.messages.push(msg);
  }
  return out;
}

/** Song and comments together. */
export function bothNew(song: SyncClient<{ colorIdx: number }>, comments: SyncClient<{ colorIdx: number }> | null, parts: SongParts) {
  const s = newEdits(song.doc.oplogVersion(), parts.song);
  const c = comments && parts.comments ? newEdits(comments.doc.oplogVersion(), parts.comments) : none();
  const peers = new Set([...s.byPeer.keys(), ...c.byPeer.keys()]);
  return { song: s, comments: c, total: s.total + c.total, peers };
}

/** Whose a song's peers are (services/api `GET /v1/projects/{id}/peers`): this person's, someone else's (with a name), or nobody's yet (left out). */
export type PeerOwners = Map<string, { mine: boolean; name: string }>;

export type MergeHost = {
  project: string;
  /** Still only on this computer (../localProjects.ts): any file's edits go up with it at Share. */
  local: boolean;
  /** For an online song: who its peers belong to on the server. */
  owners: (peers: string[]) => Promise<PeerOwners>;
  song: SyncClient<{ colorIdx: number }>;
  comments: SyncClient<{ colorIdx: number }> | null;
  /** Save Version with a name (../arrange/collab.ts saveNamedVersion). */
  saveVersion: (name: string) => Promise<void>;
  /** Plug-in settings into this song (kept here, and up with it: ./fxstates.ts). */
  storeSetting: (b64: string) => Promise<unknown>;
  /** The file's sounds into this song (Audio Files beside it). */
  importSounds: () => Promise<number>;
  /** Opens the file as a separate song on this computer instead (./openFile.ts). */
  openAsNew: () => Promise<void>;
  ask: (o: { title: string; message: string; ok: string; cancel: string }) => Promise<boolean>;
  say: (text: string) => void;
  /** An agent's own icon (a data: URL it set with togeda --icon), read after its edits are in. */
  agentIcon?: (name: string) => string | null;
};

const list = (names: string[]) => names.length <= 1 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
const changes = (n: number) => `${n} change${n === 1 ? "" : "s"}`;

/**
 * Asks, then brings `parts` (a .togeda named `name`) into the open song. The
 * answer: "merged", "same" (nothing new), "copy" (opened as a separate
 * song), or "kept" (the person said no).
 */
export async function bringIn(h: MergeHost, parts: SongParts, name: string): Promise<"merged" | "same" | "copy" | "kept"> {
  const add = bothNew(h.song, h.comments, parts);
  if (!add.total) { h.say(`“${name}” is already up to date.`); return "same"; }
  const peers = [...add.peers];
  const own = new Set(h.song.ownPeers());
  let who = "";
  if (!h.local) {
    const owners = await h.owners(peers).catch(() => null);
    if (!owners) { h.say(`Couldn't check “${name}” with Togeda. Try again when you're online.`); return "kept"; }
    // Only this account's edits can go up from here (CD-55).
    const theirs = peers.filter((p) => !(owners.get(p)?.mine || (!owners.has(p) && own.has(p))));
    if (theirs.length) {
      const names = [...new Set(theirs.map((p) => owners.get(p)?.name).filter((n): n is string => !!n))];
      const by = names.length ? `${list(names)}'s` : "from a copy that never went online";
      const copy = await h.ask({
        title: `Open “${name}”`,
        message: `This file has ${changes(add.total)} this project doesn't have, and some are ${by}. Only their own Togeda can send those to this project. Open the file as a separate project on this computer instead?`,
        ok: "Open as New Project", cancel: "Open Without",
      });
      if (!copy) return "kept";
      await h.openAsNew();
      return "copy";
    }
    who = " by you";
  }
  const ok = await h.ask({
    title: `Bring in “${name}”?`,
    message: `This file has ${changes(add.total)} this project doesn't have${who}. Togeda saves a version first, so History › Versions can go back.`,
    ok: "Bring In", cancel: "Open Without",
  });
  if (!ok) return "kept";
  await h.saveVersion(`Before bringing in ${name}`);
  h.song.take(parts.song); // kept on this computer too: doc.import alone was gone after a reload
  if (h.comments && parts.comments) h.comments.take(parts.comments);
  // Their authors' edits go up with this browser's, never taken as this tab's own peer.
  await h.song.adoptPeers([...add.song.byPeer.keys()]);
  if (h.comments) await h.comments.adoptPeers([...add.comments.byPeer.keys()]);
  for (const b64 of parts.plugins.values()) await h.storeSetting(b64).catch(() => {});
  const sounds = await h.importSounds().catch(() => 0);
  h.say(`Brought in ${changes(add.total)} from “${name}”${sounds ? ` and ${sounds} sound${sounds === 1 ? "" : "s"}` : ""}.`);
  return "merged";
}

/**
 * Edits made to the open song's file outside the window (headless agents,
 * web/scripts/headless/togeda.ts; Leo 2026-11-28, "do 1", then "versioning"):
 * the app saw the file change (./songFolder.ts). A song only on this computer
 * takes them at once, without asking: they're this Mac's own. Togeda saves a
 * version before an agent's run, named after it ("Before agent: tempo 100"),
 * at most one per agent every 10 minutes, so History › Versions goes back to
 * just before a burst of an agent's edits. An
 * online song asks as Open does (bringIn): edits by another writer can't go up
 * as this account's (CD-55).
 */
const VERSION_EVERY_MS = 10 * 60_000;
const versionedAt = new Map<string, number>();
/** The agents a run's commits name ("Claude: tempo 98" → Claude); "" for edits with no name. */
const agentsOf = (messages: string[]) => [...new Set(messages.length ? messages.map((m) => (m.includes(": ") ? m.slice(0, m.indexOf(": ")) : "")) : [""])];

export async function takeOutside(h: MergeHost, parts: SongParts, name: string): Promise<"merged" | "same" | "copy" | "kept"> {
  if (!h.local) return bringIn(h, parts, name);
  const add = bothNew(h.song, h.comments, parts);
  if (add.total) {
    // One version per agent every 10 minutes (Leo 2026-11-28, "30 versions too much"): the first run of a burst
    // saves "Before Claude: …", the runs after it go back to that one.
    const now = Date.now(), who = agentsOf(add.song.messages);
    if (who.some((a) => now - (versionedAt.get(`${h.project}|${a}`) ?? 0) >= VERSION_EVERY_MS)) {
      await h.saveVersion(versionName(add.song.messages));
      for (const a of who) versionedAt.set(`${h.project}|${a}`, now);
    }
    h.song.take(parts.song); // kept on this computer too: doc.import alone was gone after a reload
    if (h.comments && parts.comments) h.comments.take(parts.comments);
    await h.song.adoptPeers([...add.song.byPeer.keys()]);
    if (h.comments) await h.comments.adoptPeers([...add.comments.byPeer.keys()]);
    for (const b64 of parts.plugins.values()) await h.storeSetting(b64).catch(() => {});
    noteAgents(add.song.messages, h.agentIcon);
  }
  const sounds = await h.importSounds().catch(() => 0);
  if (!add.total && !sounds) return "same";
  const what = add.song.messages.length === 1 ? add.song.messages[0] : add.total ? changes(add.total) : "";
  h.say(`Brought in ${what}${add.total && sounds ? " and " : ""}${sounds ? `${sounds} sound${sounds === 1 ? "" : "s"}` : ""} from the project's folder.`);
  return "merged";
}

/** "Before agent: tempo 100", "Before agent: tempo 100 and 2 more", or the plain name when the edits have none. */
export function versionName(messages: string[]): string {
  if (!messages.length) return "Before edits to the project file";
  const first = messages[0].length > 80 ? `${messages[0].slice(0, 79)}…` : messages[0];
  return `Before ${first}${messages.length > 1 ? ` and ${messages.length - 1} more` : ""}`;
}

// ---------- Agents at work (Leo 2026-11-28, idea 9: presence) ----------
// Who edited the open project from outside the window lately, by the name
// their runs carry ("Claude: tempo 98"): the toolbar shows each like a
// collaborator (ui/Toolbar.tsx) until they've been quiet for 2 minutes, with
// the icon the agent gave (Leo 2026-11-28, "2": `togeda --icon`, the
// project's meta `agentIcon:<name>`), else its initial.

export type AgentAtWork = { name: string; what: string; at: number; icon: string | null };
const QUIET_MS = 2 * 60_000;
const working = new Map<string, AgentAtWork>();
const listeners = new Set<() => void>();
let shown: AgentAtWork[] = [];
const publish = () => {
  const now = Date.now();
  for (const [k, a] of working) if (now - a.at > QUIET_MS) working.delete(k);
  shown = [...working.values()].sort((x, y) => y.at - x.at);
  for (const f of listeners) f();
};
setInterval(() => { if (working.size) publish(); }, 15_000);

/** Runs just brought in ("<agent>: <what>"): their agents count as at work now. */
export function noteAgents(messages: string[], iconOf?: (name: string) => string | null) {
  const now = Date.now();
  for (const m of messages) {
    const i = m.indexOf(": ");
    if (i <= 0) continue;
    const name = m.slice(0, i);
    working.set(name, { name, what: m.slice(i + 2), at: now, icon: iconOf?.(name) ?? null });
  }
  if (messages.length) publish();
}
/** For useSyncExternalStore: the agents at work, newest first. */
export const agentsAtWork = { subscribe: (f: () => void) => { listeners.add(f); return () => { listeners.delete(f); }; }, get: () => shown };
