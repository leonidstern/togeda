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
import { readable } from "./agentEdits";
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

/** Every change `file` holds is in `have` too (Loro version vectors: file <= have). */
export function holds(have: VersionVector, file: VersionVector): boolean {
  for (const [peer, n] of file.toJSON()) if ((have.get(peer) ?? 0) < n) return false;
  return true;
}

/**
 * The file is this project: its history has the project's start (a commit of the doc's with nothing before it).
 * A doc with no history yet takes any file. Another project's file (a new one an agent made in this folder, a
 * copy put there) shares none, and merging it would put two projects in one (two Mains, two of each track).
 */
export function sameProject(doc: LoroDoc, file: LoroDoc): boolean {
  const roots = [...doc.getAllChanges().values()].flat().filter((c) => !c.deps.length);
  if (!roots.length) return true;
  const fv = file.oplogVersion();
  return roots.some((c) => (fv.get(c.peer) ?? 0) > c.counter);
}

/** Whose and what, for the info bar: "Claude: Bass −6 dB" (one run), else "Claude: 3 edits". */
export function editLabel(messages: string[]): string {
  const runs = messages.map((m) => /^([\w .'-]{1,40}): (.+)$/s.exec(m)).filter((m): m is RegExpExecArray => !!m);
  if (!runs.length) return "An edit to the project file";
  const by = runs[0][1];
  if (runs.length > 1) return `${by}: ${runs.length} edits`;
  const w = readable(runs[0][2]);
  // "mix Bass --volume -6" reads as a fader: "Bass −6 dB".
  const mix = /^mix (.+?) --volume (-?[\d.]+)$/.exec(w);
  return `${by}: ${mix ? `${mix[1]} ${mix[2].replace("-", "−")} dB` : w}`;
}

/**
 * What the file's new changes move: "structural" ones (tempo, signature, sections, tracks added, removed or
 * moved, clips placed, moved or removed) change where things are, so while playing they wait for a section's
 * start; the rest (levels, plug-ins, notes) only for the next bar line.
 */
export function structural(doc: LoroDoc, update: Uint8Array): boolean {
  const f = doc.fork();
  f.import(update);
  const timing = new Set(["bpm", "sig", "ppq", "rate"]);
  for (const [cid, d] of f.diff(doc.frontiers(), f.frontiers(), false)) {
    if (d.type === "tree") return true;
    const path = f.getPathToContainer(cid) ?? [];
    if (path[0] === "tempo" || path[0] === "sigs" || path[0] === "markers") return true;
    if (d.type !== "map") continue;
    const keys = Object.keys(d.updated);
    if (path[0] === "meta" && path.length === 1 && keys.some((k) => timing.has(k))) return true;
    if (path[0] === "clips" && (path.length === 1 || keys.includes("span") || keys.includes("deleted"))) return true;
  }
  return false;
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
  /**
   * Edits from the folder wait for this before they go in (Leo 2026-11-28, live agent edits 2): while playing,
   * the next bar line, or the next section for `structural` ones; at once when stopped. `label` names the edit.
   */
  when?: (structural: boolean, label: string) => Promise<void>;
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
 * takes them at once, without asking: they're this Mac's own. No version is
 * saved for an agent's run (Leo 2026-11-28, "drop"): each run is one named
 * step in History (Undo), and Revert Last Agent Edit takes it back. An
 * online song asks as Open does (bringIn): edits by another writer can't go up
 * as this account's (CD-55).
 */
export async function takeOutside(h: MergeHost, parts: SongParts, name: string): Promise<"merged" | "same" | "copy" | "kept" | "refused"> {
  // A file that can't be read, or another project's, never goes into this one (Leo 2026-11-28, "do recs" 0): the
  // file stays as it is, and the window stops saving over it (./songFolder.ts: its history isn't in the doc).
  const file = new LoroDoc();
  try { file.import(parts.song); } catch {
    h.say(`Couldn't read ${name} in the project's folder, so Togeda left it as it is and stopped saving there. This window keeps your project.`);
    return "refused";
  }
  if (!sameProject(h.song.doc, file)) {
    h.say(`${name} in the project's folder is a different project, so Togeda left it as it is and stopped saving there. This window keeps your project.`);
    return "refused";
  }
  if (!h.local) return bringIn(h, parts, name);
  const add = bothNew(h.song, h.comments, parts);
  if (add.total) {
    // Only the changes this project doesn't have, as a collaborator's update comes in (live agent edits 1); kept on
    // this computer too (take: doc.import alone was gone after a reload).
    const update = file.export({ mode: "update", from: h.song.doc.oplogVersion() });
    await h.when?.(structural(h.song.doc, update), editLabel(add.song.messages));
    h.song.take(update);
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

// ---------- Agents at work (Leo 2026-11-28, idea 9: presence) ----------
// Who edited the open project from outside the window lately, by the name
// their runs carry ("Claude: tempo 98"): the toolbar shows each like a
// collaborator (ui/Toolbar.tsx) until they've been quiet for 2 minutes, with
// the icon the agent gave (Leo 2026-11-28, "2": `togeda --icon`, the
// project's meta `agentIcon:<name>`), else its initial.

export type AgentAtWork = { name: string; what: string; at: number; icon: string | null;
  /** When its current stretch of work began: its first run after 10 s without one (agentBusy). */
  since: number;
  /** Where its last run changed things (agent cursor, Leo 2026-11-29 "5"): a tick and a track, drawn in its color. */
  place?: { tick: number; track: string } };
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
    const name = m.slice(0, i), was = working.get(name);
    const since = was && now - was.at <= BUSY_MS ? was.since : now;
    working.set(name, { ...was, name, what: m.slice(i + 2), at: now, icon: iconOf?.(name) ?? null, since });
  }
  if (messages.length) publish();
}
/** Where an agent's last run landed (the window works it out from the run's places): its cursor. */
export function placeAgent(name: string, place: { tick: number; track: string }) {
  const a = working.get(name);
  if (!a) return;
  working.set(name, { ...a, place });
  publish();
}
/**
 * An agent still at work on the open project (Leo 2026-11-30, "when adding new mute it maybe until done"): a run of
 * its came in within the last 10 s. Returns when that stretch of work began, else null.
 */
const BUSY_MS = 10_000;
export function agentBusy(name: string, now = Date.now()): number | null {
  const a = working.get(name);
  return a && now - a.at <= BUSY_MS ? a.since : null;
}
/** The agents at work now, for drawing their cursors. */
export const agentsNow = () => shown;
/** For useSyncExternalStore: the agents at work, newest first. */
export const agentsAtWork = { subscribe: (f: () => void) => { listeners.add(f); return () => { listeners.delete(f); }; }, get: () => shown };
