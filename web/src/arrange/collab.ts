// Accounts, sharing, comments and versions in the arrangement view
// (product-ux.md sections 3, 10 and 11; collab-data.md CD-18, CD-19, CD-69
// to CD-74). Kept apart from main.ts, which only hands over a few hooks.
// This is the state and the actions; ./ui/Collab.tsx draws them.
//
// - Toolbar: Share, Comments and History; a banner for signed-out visitors.
// - Comments live in the separate comments doc on its own socket (CD-7).
//   Press C (or the + in the panel), then click a clip or a spot, drag
//   across a range, or choose Whole Song. Pins sit on the ruler, with a dot
//   on the track. Threads: replies, 👍, @names, edit and delete own,
//   resolve (commenters only their own; CD-90 on the relay). What I've read
//   is kept by the api (comment-reads), for the unread dots; ?comment=<id>
//   opens one thread. Export as markers or CSV.
// - History lists versions; Preview opens one read-only in place
//   (?version=); Restore commits the difference as one undoable commit.
// - Reviews (people with "Can review", services/api/src/reviews.rs): their
//   comments live with the review, not in the comments doc. The team sees
//   them in the same panel (the Reviewers tab), pinned at their time in the
//   mix that was sent; a reply or Resolve goes back to the reviewer. On a
//   reviewer's own page (h.review) the panel shows that review's comments
//   only. Reviewers only comment (no approvals, Leo 2026-10-28).

import { isContainer, LoroDoc, LoroMap, LoroTree, type LoroTreeNode, type Container } from "loro-crdt/web";
import { api, ApiError, cameByLink, devUser, linkToken, myUserId, projectUrl, signedIn, type ProjectInfo } from "../account";
import { commentReadsReply, projectInfoReply, reviewsReply, versionsReply } from "../replies";
import { loadReview, postComment, sendVoice as uploadReviewVoice, type ReviewView } from "../review/data";
import type * as z from "zod/mini";
import { commentsCsv, commentsMidi, songStartTc } from "./comment-export";
import { download } from "../download";
import * as peer from "./peer";
import { openProject, type SyncClient } from "../sync/client";
import { askConfirm, askText } from "../ui/ask";
import { whenAt } from "./when";
import { QUIET } from "./undo";
import { signal } from "../ui/store";
import { onBeforeReload } from "../update";
import { WEB_ORIGIN } from "../links";
import { isLocalProject, localProjects, localSync } from "../localProjects";
import { claimComments } from "./claimComments";
import { AUTO_QUIET_MS, keepLocalVersions, loadLocalVersions, newVersion, onLocalVersions, songAt, vvHex, type LocalVersion } from "./localVersions";
import { onOutboxSent, outboxChanged, sendOrKeep, waiting } from "../outbox";

/** The project's name and role from the last time the api answered, for opening offline. */
function keepInfo(project: string, name: string, role: string): void {
  try { appState.setItem(`daw.info.${project}`, JSON.stringify({ name, role })); } catch { /* storage blocked */ }
}
function keptInfo(project: string): { name: string; role: z.output<typeof projectInfoReply>["role"] } | null {
  try {
    const v = JSON.parse(appState.getItem(`daw.info.${project}`) ?? "null") as { name?: unknown; role?: unknown } | null;
    return v && typeof v.name === "string" && typeof v.role === "string" ? v as never : null;
  } catch { return null; }
}
/** A timeline row and the view the pins sit over (the web timeline's, ./canvas.ts before 2026-12-02). */
type Row = { key: string; kind: string; trackId: string; laneId?: string; y: number; h: number; color: string; over?: boolean };
type View = { pxPerTick: number; scrollTick: number; scrollY: number; width: number; height: number; pin?: { y: number; shift: number }; focusX?: number };
import { Model } from "./model";
import { agentStamp, editPlaces, openAgentEdits, type AgentEdit } from "./agentEdits";
import { sayEdit } from "./agentSay";
import { keyLabel, matches } from "./keys";
import type { MediaPipeline } from "../media";
import { sha256, VoiceRecorder, type Take, type Voice } from "./voice";
import { leaveVoice } from "./ui/VoiceNote";
import { appState } from "../appState";

/**
 * What a comment points at, beyond its place (Leo 2026-11-29, rec 2 of the comment menu page): some notes of a MIDI
 * clip (on a clip anchor), a whole track, a plug-in, an automation lane (on a time anchor with its track), a launcher
 * slot or scene (on a song anchor). Agents read it (`togeda comments`) and edit just that; older pages drop it and
 * keep the pin where it is.
 */
export type Piece =
  | { k: "notes"; ids: string[] }
  | { k: "track" }
  | { k: "fx"; slot: string; name: string }
  | { k: "lane"; target: string; name: string }
  | { k: "slot"; track: string; scene: string; name: string }
  | { k: "scene"; scene: string; name: string }
  /**
   * A spot on the picture (Leo 2026-11-29, "pins like from labit" on the picture): x, y, w and h are parts of the
   * picture's width and height (0 to 1, from the top left), so a pin sits on the same place at any window size;
   * w and h are 0 for a point. Always on a time anchor: the frame is the anchor's time.
   */
  | { k: "spot"; x: number; y: number; w: number; h: number };
export type Spot2D = Extract<Piece, { k: "spot" }>;
/** dl and e make a range; "song" is a comment on the whole song. */
export type Anchor = { k: "clip"; clip: string; dt: number; dl?: number | null; piece?: Piece } | { k: "time"; s: number; e: number | null; track: string | null; piece?: Piece } | { k: "song"; piece?: Piece };
/** Who wrote a clean copy's comment, when it wasn't the sharer (cleanCopy.ts). */
export type Orig = { id: string; name: string | null };
export type Reply = { id: string; author: string; at: number; body: string; mentions: string[]; voice: Voice | null; orig?: Orig; deleted: unknown;
  /** An agent's question as choices to tap (agentAsk.ts), with the one it recommends. */
  choices?: { label: string; hint?: string }[]; recommend?: number };
export type Thread = {
  id: string; author: string; at: number; body: string; anchor: Anchor; resolved: { by: string; at: number } | null;
  editedAt: number | null; deleted: unknown; replies: Reply[]; mentions: string[]; voice: Voice | null; orig?: Orig;
  /** A reviewer's comment (or one on a reviewer's page): which review, by its number. */
  review?: { id: string; n: number; comment: string };
  /** An agent's edit shown as a thread (agentEdits.ts): Revert and Keep instead of replies. */
  agent?: AgentEdit;
  /** An agent's edit asked for in a Chat message: that message's thread (its entry lists it, the pin links there). */
  askedIn?: string;
  /** What an agent is on now in this thread, and whether the thread is an agent's suggestion (agentAsk.ts). */
  progress?: { by: string; text: string; at: number } | null;
  suggest?: boolean;
  /** The project's version when it was written (rec 3): what the person heard, for `togeda diff --comment`. */
  heard?: { peer: string; counter: number }[];
  /** Edits an agent made when asked in this thread (rec 4): Revert and Keep show here, not as threads of their own. */
  edits?: AgentEdit[];
};
/**
 * One entry of the Chat tab (Leo 2026-11-30, "do recs" 1, 3 and 5 of the chat page): a whole-project comment or ask
 * with its replies and the edits made for it, or an agent's runs from a terminal (not asked here) one after another.
 */
export type ChatEntry = { kind: "thread"; t: Thread; at: number } | { kind: "agent"; id: string; by: string; at: number; edits: AgentEdit[]; pins: Thread[] };
export type TeamReview = z.output<typeof reviewsReply>["reviews"][number];
export type Version = { id: string; kind: "auto" | "named" | "restore"; name: string | null; note: string | null; summary: string; at: number; authors: string[]; mix?: boolean; waiting?: "network" | "local" };
/** A version kept on this computer (./localVersions.ts) as History lists it. */
const asVersion = (v: LocalVersion): Version => ({ id: v.id, kind: v.kind, name: v.name, note: null, summary: "", at: v.at, authors: v.by ? [v.by.replace(/^agent:/, "")] : [] });
type HitInfo = { tick: number; trackId: string | null; clipId: string | null } | null;
export type Banner = { kind: "signin" | "noaccess" | "viewer" | "preview" | "review" | "retry"; text: string };

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type AnySync = SyncClient<any>;

export type CollabHooks = {
  project: string;
  relayUrl: string;
  sync: AnySync;
  model: Model;
  /** Read-only preview of this version id, or null for the live project. */
  version: string | null;
  canvasEl: HTMLCanvasElement;
  rows: () => Row[];
  hit: (x: number, y: number) => HitInfo;
  /** Scrolls the view to the tick and moves the playhead there; with keepPlaying, while playing only the view moves. */
  reveal: (tick: number, o?: { keepPlaying?: boolean }) => void;
  /** Next Comment: selects what the comment is about (a range's bars on its track, or its clip), ready to loop. */
  selectFor?: (a: Anchor) => void;
  /** Where a new comment from + Comment can go: the selection, the playhead. */
  here: () => Here;
  fmtPos: (tick: number) => string;
  /** Uploads voice notes and fetches them. */
  media: MediaPipeline;
  pauseSong: () => void;
  /** Panels re-render. */
  changed: () => void;
  toast: (text: string) => void;
  /** A reviewer's link: the review, and the token that is who they are. */
  review?: { token: string; data: ReviewView } | null;
  /** Add Comment's key in the key set in use: C, or Shift+C with Logic keys. */
  commentKey: () => string;
  /** Once the project's info arrives: whether this person can edit it. */
  roleKnown?: (edits: boolean) => void;
  /** A named version reached the server (not one kept for later offline): the Togeda app makes its mix (B4). */
  versionSaved?: (project: string, id: string, name: string) => void;
};

export type Here = {
  playhead: number;
  /** A time range; its track when it covers one. */
  range: { s: number; e: number; track: string | null } | null;
  /** The one selected clip (no range). */
  clip: { id: string; name: string; len: number } | null;
  track: string | null;
};

/** A spot the New Comment box offers. */
export type Spot = { id: "piece" | "selection" | "playhead" | "song"; anchor: Anchor; label: string };

export type Collab = Awaited<ReturnType<typeof mountCollab>>;

export async function mountCollab(h: CollabHooks) {
  const { project, sync, model } = h;
  const signed = await signedIn();
  const names = new Map<string, string>();
  let infoAt = 0; // when the people list was last asked for
  const seenRestores = new Set<string>();
  /** Pins follow scroll and zoom without re-rendering the panels. */
  const view = signal();
  let lastView: View | null = null;
  let comments: Awaited<ReturnType<typeof openProject<{ colorIdx: number }>>> | null = null;
  // Listeners and timers for as long as the project is open here (close()).
  const life = new AbortController();
  const timers: number[] = [];
  let cmap: LoroMap | null = null;
  // Collab.threads and pinTicks as last read, and what they were read from.
  let threadMemo: { key: string; reviews: TeamReview[]; reviewer: ReviewView | null; list: Thread[] } | null = null;
  let pinMemo: { of: Thread[]; ticks: number[] } | null = null;
  let chatMemo: { of: Thread[]; list: ChatEntry[] } | null = null;

  const c = {
    /** Another project opens in this page: comments, timers and listeners let go. */
    close() {
      life.abort();
      for (const t of timers) clearInterval(t);
      clearInterval(tickTimer);
      clearTimeout(infoTimer);
      player.pause();
      void comments?.close();
    },
    signed,
    preview: Boolean(h.version),
    info: null as ProjectInfo | null,
    banner: null as Banner | null,
    panel: null as "comments" | "history" | null,
    shareOpen: false,
    shareTab: "people" as "people" | "review",
    /** A new review version being made: the step in words, 0-1, and how to stop it. */
    reviewJob: null as { text: string; done: number; cancel: () => void } | null,
    /** The send that just finished, shown in Share until Send Another: the review and the people added. */
    reviewSent: null as { id: string; ids: string[] } | null,
    signInOpen: false,
    commentMode: false,
    draft: null as Anchor | null,
    /** The New Comment box at the panel's foot, with the spots it offers; `draft` is the one picked. */
    newComment: null as Spot[] | null,
    /** The New Comment box came from Ask Agent…: asking is its main button (in a browser, an @Claude comment). */
    asking: false,
    /** Bumped for each box opened, so a new one starts with its own words. */
    newBox: 0,
    newSpot: "playhead" as Spot["id"],
    /** A comment or reply with a voice note is uploading ("new" or the thread id). */
    sending: null as string | null,
    /** The voice note playing: "kind:thread:message", its position and length. */
    playing: null as { key: string; t: number; s: number } | null,
    /** Bumps while a voice note plays, so only its bar redraws. */
    voiceSig: signal(),
    openThread: null as string | null,
    /** Where the open thread shows: its card in the panel, or in place beside its pin on the track (rec 2). */
    openIn: "panel" as "panel" | "pin",
    /** Bumped to put the caret in the Chat box (Comment on Whole Project). */
    chatFocus: 0,
    /** A message's thread asked for in the Chat (a pin's link there): it comes into view and lights once. */
    chatShow: null as { id: string; n: number } | null,
    editing: null as string | null,
    /** Resolved pins too, in Next and Previous Comment and in exports (no switch since Chat and Pins became one tab). */
    showDone: false,
    /** What I've read (comment-reads); nothing counts as new until it's loaded. */
    reads: {} as Record<string, number>,
    readsLoaded: false,
    /** The team's reviews, newest first (Share window, the Reviewers filter). */
    reviews: [] as TeamReview[],
    /** On a reviewer's page: their review. */
    reviewer: h.review?.data ?? null,
    versions: [] as Version[],
    namedOnly: false,
    /** The History panel's tab: this tab's undo steps, or the saved versions. */
    historyTab: "undo" as "undo" | "versions",
    /**
     * The Comments panel's tabs: the Chat (every comment, pins too: Leo 2026-11-30, "merge chat and pins") and the
     * project's Notes (Leo 2026-10-29).
     */
    commentsTab: "chat" as "chat" | "notes",
    view,
    lastView: () => lastView,
    rows: h.rows,
    fmtPos: h.fmtPos,

    nameOf: (id: string) => {
      const n = names.get(id);
      if (n) return n;
      if (id === c.info?.me) return "You";
      // An agent answering through the togeda command line (web/scripts/headless/comments.ts).
      if (id.startsWith("agent:")) return id.slice(6) || "Agent";
      // Someone who joined after the list was loaded (stress Y7): ask again, at most every 10 s.
      if (c.info && Date.now() - infoAt > 10_000) { infoAt = Date.now(); void loadInfo(); }
      return "Someone";
    },
    myId: () => (c.reviewer ? `rv:${c.reviewer.me.id}` : c.info?.me ?? ""),
    canComment: () => !!c.reviewer || (!!comments && comments.role() >= 0 && comments.role() <= 2),
    /** Resolve or Reopen: editors any comment, commenters their own; a reviewer's comment any commenter (it marks it done for them). */
    canResolve: (t: Thread) => !c.reviewer && (t.review ? c.canComment() : c.canEditProject() || (t.author === c.myId() && c.canComment())),
    /** Edit and Delete of one's own words: not on review comments (the review keeps what was said). */
    canEditOwn: (t: Thread) => !t.review && !c.reviewer,
    /** Voice notes, 👍 and Copy Link: the project's own comments only (a review keeps plain words). */
    inDoc: (t?: Thread) => !c.reviewer && !t?.review && !t?.agent,
    /** Voice notes: on the project's comments, and on reviews' too (a reviewer's page, the team's replies to reviewers). */
    canVoice: (t?: Thread) => c.canComment() && (c.inDoc(t) || !!c.reviewer || !!t?.review),
    canEditProject: () => sync.canEdit(),
    canRestore: () => !!c.info && (c.info.role === "owner" || c.info.role === "editor"),
    previewUrl: (id: string) => projectUrl(project, { version: id }),
    currentUrl: () => projectUrl(project),
    restorePreviewUrl: () => projectUrl(project, { restore: h.version ?? "" }),
    /** The Preview banner's Bring Back Tracks…: the project as it is now, with this version's tracks offered. */
    bringBackUrl: () => projectUrl(project, { bringBack: h.version ?? "" }),

    /**
     * Every thread, in timeline order. Read again only when the comments, the
     * song (clip moves, Delete Time) or the reviews changed: the overview,
     * the pins, the toolbar and the panel ask on every frame or bump, and 200
     * threads took 7 ms a read. The same array until then: don't change it.
     */
    threads(): Thread[] {
      const d = comments?.doc;
      const key = `${d ? `${d.opCount()}+${d.getPendingTxnLength()}` : "-"}|${model.stamp()}|ag${agentStamp()}`;
      const m = threadMemo;
      if (m && m.key === key && m.reviews === c.reviews && m.reviewer === c.reviewer) return m.list;
      const list = readThreads();
      threadMemo = { key, reviews: c.reviews, reviewer: c.reviewer, list };
      return list;
    },
    /** Open comments with a place in the song, and that place, for the overview's pins. */
    pinTicks(): number[] {
      const all = c.threads();
      if (pinMemo?.of !== all) pinMemo = { of: all, ticks: all.filter((t) => !t.resolved && t.anchor.k !== "song").map((t) => c.tickOf(t.anchor)) };
      return pinMemo.ticks;
    },
    /** Clip anchors follow the clip, and a comment on notes follows the notes; a deleted clip keeps its last span (CD-19). Whole song: bar 1. */
    tickOf(a: Anchor): number {
      if (a.k === "song") return 0;
      if (a.k === "time") return a.s;
      const n = notesSpan(a);
      if (n) return n.s;
      return (model.spanOf(a.clip)?.s ?? 0) + a.dt;
    },
    /** A range's end, or null for a moment. */
    endOf(a: Anchor): number | null {
      if (a.k === "time") return a.e;
      if (a.k === "clip") { const n = notesSpan(a); return n ? n.e : a.dl ? c.tickOf(a) + a.dl : null; }
      return null;
    },
    /** "9.1.1", "9.1.1 to 11.1.1" or "Whole song"; with what it points at first ("3 notes, 5.1.1 to 6.1.1"). */
    whereOf(a: Anchor): string {
      const p = c.pieceText(a);
      if (a.k === "song") return p ?? "Whole project";
      if (a.piece?.k === "track") return p!;
      const e = c.endOf(a);
      const at = e === null ? h.fmtPos(c.tickOf(a)) : `${h.fmtPos(c.tickOf(a))} to ${h.fmtPos(e)}`;
      return p ? `${p}, ${at}` : at;
    },
    /** What a comment points at in words ("3 notes", "Pro-Q 3", "Volume automation", "Scene Drop"), or null. */
    pieceText(a: Anchor): string | null {
      const p = a.piece;
      if (!p) return null;
      if (p.k === "notes") {
        const clip = a.k === "clip" ? model.clipById(a.clip) : undefined, ids = new Set(p.ids);
        const n = clip?.notes ? clip.notes.filter((x) => ids.has(x.id)).length : p.ids.length;
        return n ? `${n} note${n === 1 ? "" : "s"}` : "Notes deleted";
      }
      if (p.k === "track") return "Whole track";
      if (p.k === "spot") return p.w || p.h ? "Box on the picture" : "Spot on the picture";
      if (p.k === "fx") return p.name;
      if (p.k === "lane") return `${p.name} automation`;
      if (p.k === "slot") return `Clip slot${p.name ? ` in ${p.name}` : ""}`;
      return `Scene${p.name ? ` ${p.name}` : ""}`;
    },
    /** The album a reviewer's comment came through (Leo 2026-11-08, album reviews), or "". */
    albumOf(review: { id: string; comment: string }): string {
      const rv = c.reviews.find((r) => r.id === review.id);
      const who = rv?.comments.find((x) => x.id === review.comment)?.reviewer;
      return rv?.reviewers.find((p) => p.id === who)?.album ?? "";
    },
    /** The song section a comment is in ("Chorus 2"), when the song has sections. */
    sectionOf(a: Anchor): string {
      if (a.k === "song") return "";
      const tick = c.tickOf(a), sec = model.sections().find((x) => x.key !== "all" && x.key !== "start" && tick >= x.start && tick < x.end);
      return sec?.name ?? "";
    },
    trackOf(a: Anchor): string | null {
      if (a.k === "song") return a.piece?.k === "slot" ? a.piece.track : null;
      if (a.k === "time") return a.track;
      return model.spanOf(a.clip)?.t ?? null;
    },
    trackName(id: string | null): string {
      if (!id) return "";
      const t = model.tracks().find((x) => x.id === id);
      return t ? ` · ${t.name}` : "";
    },
    clipGone: (a: Anchor) => a.k === "clip" && (!model.clip(a.clip) || Boolean(model.clip(a.clip)!.get("deleted"))),

    /** People in the project, for @names. */
    people(): { id: string; name: string }[] {
      const seen = new Set<string>();
      return (c.info?.people ?? []).filter((p) => p.name && !seen.has(p.id) && seen.add(p.id)).map((p) => ({ id: p.id, name: p.name }));
    },
    /** The open threads (resolved ones too with showDone), for Next/Previous Comment and exports. */
    visible(): Thread[] {
      // An ask's thread is listed in its Chat entry; its pin shows still.
      return c.threads().filter((t) => !t.askedIn && (!t.resolved || c.showDone));
    },

    /**
     * The Chat, oldest first (rec 1): every comment and ask with its replies, pins included (Leo 2026-11-30, "merge
     * chat and pins": each says where it's pinned), the edits made for an ask (rec 5: one ask, one entry), and an
     * agent's runs from a terminal, one entry while they keep coming. Resolved ones stay (a chat keeps its history);
     * nothing filters it (Leo 2026-11-30, "remove search for comments and filtrer for people").
     */
    chat(): ChatEntry[] {
      const all = c.threads();
      if (chatMemo?.of === all) return chatMemo.list;
      const list: ChatEntry[] = all.filter((t) => !t.agent && !t.askedIn).map((t) => ({ kind: "thread", t, at: t.at }));
      // A terminal's agent: its runs in a row (under 20 minutes apart) are one entry; the pinned ones link to their pins.
      const runs = all.filter((t) => t.agent && !t.askedIn).sort((a, b) => a.agent!.order - b.agent!.order);
      let cur: (ChatEntry & { kind: "agent" }) | null = null;
      for (const t of runs) {
        const e = t.agent!, last = cur?.edits[cur.edits.length - 1];
        if (!cur || cur.by !== e.by || (e.at && last!.at && e.at - last!.at > 20 * 60_000)) list.push(cur = { kind: "agent", id: `run:${e.id}`, by: e.by, at: t.at, edits: [], pins: [] });
        cur.edits.push(e);
        if (t.anchor.k !== "song") cur.pins.push(t);
      }
      const out = list.sort((a, b) => a.at - b.at);
      chatMemo = { of: all, list: out };
      return out;
    },

    /** The Chat is open and in view: what's in it is read (labit: opening the chat marks its messages seen). */
    markChatRead() {
      const ts = c.chat().flatMap((x) => (x.kind === "thread" ? [x.t] : []));
      if (ts.some((t) => c.newIn(t).length)) markRead(ts.map((t) => t.id), ts);
    },
    /**
     * Where Ask Agent from the Chat's box goes (Leo 2026-11-30, "answer similar behaviour as in labit"): while the
     * newest message is the agent's answer, under 20 minutes old, you answer it, in its thread, and the agent goes on
     * in that session; otherwise it's a new message.
     */
    chatAnswering(): Thread | null {
      const ts = c.chat().flatMap((x) => (x.kind === "thread" ? [x.t] : []));
      let best: Thread | null = null, at = 0;
      for (const t of ts) for (const m of [t, ...t.replies]) if (m.at > at) { at = m.at; best = t; }
      const last = best?.replies[best.replies.length - 1];
      return best && !best.resolved && last && last.at === at && last.author.startsWith("agent:") && Date.now() - at < 20 * 60_000 ? best : null;
    },

    // ---------- Unread ----------
    readAt: (id: string) => Math.max(c.reads[id] ?? 0, c.reads["*"] ?? 0),
    /** Others' messages in a thread since I last opened it. */
    newIn(t: Thread): (Thread | Reply)[] {
      if (!c.readsLoaded) return [];
      const seen = c.readAt(t.id), me = c.myId();
      return [t, ...t.replies].filter((m) => m.author !== me && m.at > seen);
    },
    mentionsMe: (t: Thread) => c.newIn(t).some((m) => m.mentions.includes(c.myId())),
    unreadCount: () => c.threads().filter((t) => c.newIn(t).length > 0).length,
    markAllRead: () => markRead(["*"], c.threads()),
    togglePanel(p: "comments" | "history") {
      void leaveVoice(() => {
        c.panel = c.panel === p ? null : p;
        if (c.panel === "history") void loadVersions();
        if (c.panel === "comments") void loadReviews();
        h.changed();
      }, inComments);
    },
    closePanel() { void leaveVoice(() => { c.panel = null; h.changed(); }, inComments); },
    setHistoryTab(t: "undo" | "versions") { c.historyTab = t; h.changed(); },
    setCommentsTab(t: "chat" | "notes") { c.commentsTab = t; h.changed(); },
    /** The Notes tab's text; editors write it (15a), everyone reads it. */
    notes: () => model.notes(),
    setNotes(text: string) {
      if (!c.canEditProject()) return;
      model.doc.commit(); // anything pending is someone's edit: it stays undoable
      model.setNotes(text);
      model.doc.commit({ origin: QUIET.notes });
    },
    /** Typing in the Notes tab: `before` is what the field showed, `after` what it shows now. */
    typeNotes(before: string, after: string) {
      if (!c.canEditProject() || before === after) return;
      let a = 0;
      while (a < before.length && a < after.length && before[a] === after[a]) a++;
      let z = 0;
      while (z < before.length - a && z < after.length - a && before[before.length - 1 - z] === after[after.length - 1 - z]) z++;
      model.doc.commit();
      model.spliceNotes(a, before.length - a - z, after.slice(a, after.length - z));
      model.doc.commit({ origin: QUIET.notes });
    },
    /** Undo History (the command): the History panel on its Undo tab, or closed when it shows already. */
    showUndoHistory() {
      if (c.reviewer) return;
      void leaveVoice(() => {
        if (c.panel === "history" && c.historyTab === "undo") c.panel = null;
        else { c.panel = "history"; c.historyTab = "undo"; void loadVersions(); }
        h.changed();
      }, inComments);
    },
    openShare(tab?: "people" | "review") { c.shareOpen = true; if (tab) c.shareTab = tab; void loadReviews(); h.changed(); },
    setShareTab(t: "people" | "review") { c.shareTab = t; h.changed(); },
    setReviewJob(j: { text: string; done: number; cancel: () => void } | null) { c.reviewJob = j; h.changed(); },
    setReviewSent(s: { id: string; ids: string[] } | null) { c.reviewSent = s; h.changed(); },
    setShareOpen(open: boolean) { c.shareOpen = open; h.changed(); },
    setSignInOpen(open: boolean) { c.signInOpen = open; h.changed(); },
    reloadReviews: () => loadReviews(),
    reloadVersions: () => loadVersions(),
    /** Turns one reviewer's link off or on again. */
    async setReviewerOff(id: string, off: boolean) {
      await api(`/v1/projects/${project}/reviewers/${id}`, { method: "PATCH", body: { off }, project });
      await loadReviews();
    },
    setNamedOnly(on: boolean) { c.namedOnly = on; h.changed(); },
    setEditing(key: string | null) { c.editing = key; h.changed(); },
    cancelDraft() { void leaveVoice(() => { c.draft = null; h.changed(); }, (o) => o === "draft"); },
    /** New Comment…: a box at the panel's foot that says where the comment goes (Leo 2026-10-28). */
    openNewComment(o: { ask?: boolean } = {}) {
      if (!c.canComment()) return;
      void leaveVoice(() => newComment(null, !!o.ask), (x) => x !== "new");
    },
    /**
     * Add Comment… or Ask Agent… from a right-click (Leo 2026-11-29, recs 1 and 2 of the comment menu page): the
     * New Comment box on exactly that piece (notes, a track, a plug-in, a lane, a slot), Ask Agent its main button.
     */
    commentOn(anchor: Anchor, o: { ask?: boolean } = {}) {
      if (!c.canComment()) return;
      void leaveVoice(() => newComment(anchor, !!o.ask), (x) => x !== "new");
    },
    /** A comment posted at once on `anchor` (the Plan row's Ask Claude): its thread's id, or null. */
    async postAt(anchor: Anchor, body: string): Promise<string | null> {
      if (!c.canComment()) return null;
      c.draft = anchor;
      return (await c.post(body)) ? c.openThread : null;
    },
    /** A pin on the picture at `tick` (its frame): the New Comment box on that spot, Ask Agent its main button with `ask`. */
    commentOnPicture(tick: number, spot: Spot2D, o: { ask?: boolean } = {}) {
      c.commentOn({ k: "time", s: Math.max(0, Math.round(tick)), e: null, track: mixTrack(), piece: spot }, o);
    },
    /** Whether this person may move or size a thread's pin: their own, or any in the project's doc for an editor. */
    canMoveSpot(t: Thread): boolean {
      if (t.anchor.piece?.k !== "spot" || t.agent) return false;
      if (t.review) return false; // a reviewer's pin is on the server with their comment: it stays where they put it
      // Only its author, as with the comment's words (the relay takes an anchor change from no one else).
      return !c.reviewer && t.author === c.myId();
    },
    /** Moves or sizes a pin (a drag on the picture); the draft's pin while writing moves too. */
    moveSpot(id: string | null, spot: Spot2D) {
      if (id === null) {
        if (c.draft?.k === "time" && c.draft.piece?.k === "spot") { c.draft = { ...c.draft, piece: spot }; if (c.newComment) c.newComment = c.newComment.map((s) => (s.id === "piece" ? { ...s, anchor: c.draft! } : s)); h.changed(); }
        return;
      }
      const t = c.threads().find((x) => x.id === id), m = thread(id);
      if (!t || !m || !c.canMoveSpot(t)) return;
      const a = m.get("anchor") as Anchor | undefined;
      if (a?.k !== "time") return;
      m.set("anchor", { ...a, piece: { k: "spot", x: spot.x, y: spot.y, w: spot.w, h: spot.h } });
      comments!.doc.commit();
      h.changed();
    },
    pickSpot(id: Spot["id"]) {
      const s = c.newComment?.find((x) => x.id === id);
      if (!s) return;
      c.newSpot = id;
      c.draft = s.anchor;
      h.changed();
    },
    closeNewComment() { void leaveVoice(() => { c.newComment = null; c.draft = null; c.asking = false; h.changed(); }, (o) => o === "new"); },
    /** From the box: place the comment on the timeline instead (C). */
    pickOnTimeline() { void leaveVoice(() => { c.newComment = null; c.draft = null; c.setCommentMode(true); }, (o) => o === "new"); },
    reloadInfo: () => void loadInfo(),

    setCommentMode(on: boolean) {
      c.commentMode = on && c.canComment();
      h.canvasEl.style.cursor = c.commentMode ? "crosshair" : "";
      h.changed();
    },
    /** A comment at this tick on the timeline (a reviewer's right-click). */
    commentAt(tick: number) {
      if (!c.canComment()) return;
      void leaveVoice(() => {
        c.draft = { k: "time", s: Math.round(tick), e: null, track: mixTrack() };
        c.openThread = null; c.panel = "comments"; c.commentsTab = "chat";
        h.changed();
      }, (o) => o.startsWith("t:"));
    },
    /**
     * Shows a thread (PUX-131): its message in the Chat comes into view and lights, and a pin's card opens beside it
     * on its track.
     */
    showThread(id: string) {
      void leaveVoice(() => {
        const t = c.threads().find((x) => x.id === id);
        const pin = !!t && t.anchor.k !== "song" && !t.askedIn;
        c.openThread = id;
        c.openIn = pin ? "pin" : "panel";
        c.panel = "comments";
        c.commentsTab = "chat";
        c.chatShow = { id, n: (c.chatShow?.n ?? 0) + 1 };
        if (pin && t.anchor.piece?.k !== "spot") h.reveal(c.tickOf(t.anchor), { keepPlaying: true });
        if (t) markRead([id], [t]);
        // A comment on the picture: its frame shows with its pin (the ruler's marker, a faded pin, an agent's new
        // one), as a click on its card does; while playing the playhead stays (Leo 2026-11-29, "do it").
        if (t?.anchor.piece?.k === "spot") h.reveal(c.tickOf(t.anchor), { keepPlaying: true });
        h.changed();
      }, (o) => o === `t:${c.openThread}` && id !== c.openThread);
    },
    /**
     * A pin on a track (rec 2): its card opens in place beside it, or closes; the view goes there (the playhead only
     * while stopped, as a card's click). The panel stays as it is.
     */
    openPin(id: string) {
      void leaveVoice(() => {
        const was = c.openThread === id && c.openIn === "pin";
        c.openThread = was ? null : id;
        c.openIn = "pin";
        const t = c.threads().find((x) => x.id === id);
        if (t && !was) { h.reveal(c.tickOf(t.anchor), { keepPlaying: true }); markRead([t.id], [t]); }
        h.changed();
      }, (o) => o === `t:${c.openThread}`);
    },
    /** The Chat tab (an agent's pin: "Claude's edits in the Chat ›"). */
    showChat() { void leaveVoice(() => { c.panel = "comments"; c.commentsTab = "chat"; c.openThread = null; h.changed(); }, (o) => o.startsWith("t:")); },
    /** Closes the card open beside its pin. */
    closePin() { if (c.openIn === "pin") void leaveVoice(() => { c.openThread = null; h.changed(); }, (o) => o === `t:${c.openThread}`); },
    /**
     * Click on a thread card: open or close it; the view goes to the comment, and the playhead too while stopped
     * (PUX-133). While playing it never moves the playhead: only Listen plays a moment (Leo 2026-11-28, "ask
     * agent should not replay moment on click, other comments too, only on listen").
     */
    toggleThread(id: string) {
      void leaveVoice(() => {
        c.openThread = c.openThread === id && c.openIn === "panel" ? null : id;
        c.openIn = "panel";
        const t = c.threads().find((x) => x.id === c.openThread);
        if (t && t.anchor.k !== "song") h.reveal(c.tickOf(t.anchor), { keepPlaying: true });
        if (t) markRead([t.id], [t]);
        h.changed();
      }, (o) => o === `t:${c.openThread}`);
    },
    /**
     * Go to Next / Previous Comment (Pro Tools' Memory Location recall, Leo 2026-10-29: buttons on the open
     * comment, Control+Option+. and ,). Steps in time through the comments the panel shows (Show, From, Find),
     * so resolved ones are skipped; the view and playhead go there, it selects its range and opens it, and
     * stops there: Space plays it.
     */
    stepThread(dir: 1 | -1) {
      const list = c.visible().filter((t) => t.anchor.k !== "song");
      if (!list.length) { h.toast(c.threads().length ? "No more comments in what the panel shows." : "No comments yet."); return; }
      const cur = list.findIndex((t) => t.id === c.openThread);
      let i: number;
      if (cur >= 0) i = cur + dir;
      else {
        const at = h.here().playhead;
        const before = list.filter((t) => c.tickOf(t.anchor) < at).length;
        i = dir > 0 ? list.findIndex((t) => c.tickOf(t.anchor) > at) : before - 1;
      }
      if (i < 0 || i >= list.length) { h.toast(dir > 0 ? "That was the last comment." : "That was the first comment."); return; }
      const t = list[i];
      c.panel = "comments";
      c.commentsTab = "chat";
      c.openThread = t.id;
      c.openIn = "pin";
      h.reveal(c.tickOf(t.anchor));
      h.selectFor?.(t.anchor);
      markRead([t.id], [t]);
      h.changed();
    },
    /** Where the open comment sits in the list Next and Previous step through: [1-based place, count]. */
    threadPlace(): [number, number] {
      const list = c.visible().filter((t) => t.anchor.k !== "song");
      return [list.findIndex((t) => t.id === c.openThread) + 1, list.length];
    },
    /** A comment on the whole project, with no time (from the hint while placing one): the Chat box. */
    startSongComment() {
      c.setCommentMode(false);
      void leaveVoice(() => {
        c.draft = null;
        c.newComment = null;
        c.panel = "comments";
        c.commentsTab = "chat";
        c.chatFocus++;
        h.changed();
      }, (o) => o === "new" || o === "draft");
    },
    /** The Chat box's Send (rec 1): a comment on the whole project. */
    async say(body: string, take: Take | null = null): Promise<string | null> {
      // A pin being placed on the timeline keeps waiting for its words.
      const was = c.draft && c.draft.k !== "song" ? c.draft : null;
      c.draft = { k: "song" };
      const ok = await c.post(body, take), id = ok ? c.openThread : null;
      c.draft = was;
      // A chat line stays folded, as sent messages do; its id for Ask Agent.
      if (ok) c.openThread = null;
      h.changed();
      return id;
    },
    /** Copies a link that opens the project at this comment. */
    async copyLink(id: string) {
      const link = linkToken(project);
      const url = WEB_ORIGIN + projectUrl(project, { comment: id, ...(link ? { link } : {}) });
      try {
        await navigator.clipboard.writeText(url);
        h.toast("Copied a link to this comment.");
      } catch { h.toast("Couldn't copy the link. Your browser blocked the clipboard."); }
    },
    exportComments(kind: "midi" | "csv") {
      const list = c.visible();
      const name = (c.info?.name || "Project").replace(/[\\/:*?"<>|]+/g, " ").trim() || "Project";
      if (kind === "midi") download(`${name} comments.mid`, commentsMidi(model, list, c));
      else download(`${name} comments.csv`, commentsCsv(model, list, c));
      const tc = kind === "midi" ? songStartTc(model) : null;
      h.toast(`Exported ${list.length === 1 ? "1 comment" : `${list.length} comments`}.${tc ? ` The file starts at ${tc.text}, the project's start: in Pro Tools, import it with Spot and that timecode.` : ""}`);
    },
    /** Posts at the draft's spot; a voice note uploads first. True once posted. */
    async post(body: string, take: Take | null = null): Promise<boolean> {
      if (c.reviewer) return !!c.draft && (!!body.trim() || !!take) && !c.sending && reviewerPost(c.draft, body.trim(), take);
      if (!c.draft || (!body.trim() && !take) || !comments || !cmap || c.sending) return false;
      const voice = take ? await sendVoice(take, "new") : null;
      if (take && !voice) return false;
      if (!c.draft || !cmap) return false;
      const id = newId();
      const text = body.trim().slice(0, 4000);
      const m = cmap.setContainer(id, new LoroMap());
      m.set("author", c.myId());
      m.set("at", Date.now());
      m.set("body", text);
      m.set("mentions", mentionsIn(text));
      m.set("anchor", c.draft);
      // What the person heard as they wrote it (rec 3): `togeda diff --comment <id>` diffs from here.
      m.set("heard", model.doc.frontiers().map((f) => ({ peer: String(f.peer), counter: f.counter })));
      if (voice) m.set("voice", voice);
      m.set("resolved", null);
      m.set("editedAt", null);
      m.set("deleted", null);
      m.setContainer("replies", new LoroMap());
      comments.doc.commit();
      c.openThread = id;
      c.openIn = "panel";
      if (c.draft.k === "song") c.commentsTab = "chat";
      c.draft = null;
      c.newComment = null;
      c.asking = false;
      h.changed();
      return true;
    },
    /**
     * Save as New Project's Bring Their Comments: the other project's threads
     * on the copied tracks and clips (inside `range` when there is one), with
     * their replies, pointing at the copies. Answers how many came.
     */
    /** Sends the comments not yet sent (Save as New Project reads them from the api next). */
    flushComments: () => comments?.flush() ?? Promise.resolve(),
    /** The comments doc, once open (the song folder's .togeda carries it: ../songFile.ts). */
    commentsDoc: () => comments?.doc ?? null,
    bringComments(from: LoroDoc, tracks: Map<string, string>, clips: Map<string, string>, range: [number, number] | null): number {
      if (!comments || !cmap) return 0;
      const src = from.getMap("comments"), inRange = (s: number) => !range || (s >= range[0] && s < range[1]);
      const copy = (to: LoroMap, m: LoroMap) => {
        for (const k of m.keys()) {
          const v = m.get(k);
          if (k === "reactions") continue; // likes, removed (Leo 2026-11-28): old ones aren't brought along
          if (v instanceof LoroMap) copy(to.setContainer(k, new LoroMap()), v);
          else to.set(k, v as never);
        }
      };
      let n = 0;
      for (const id of src.keys()) {
        const t = src.get(id);
        if (!(t instanceof LoroMap) || t.get("deleted") || t.get("review")) continue;
        const a = t.get("anchor") as Anchor | undefined;
        let anchor: Anchor | null = null;
        if (a?.k === "clip" && clips.has(a.clip)) anchor = { ...a, clip: clips.get(a.clip)! };
        else if (a?.k === "time" && a.track && tracks.has(a.track) && inRange(a.s)) anchor = { ...a, track: tracks.get(a.track)! };
        if (!anchor) continue;
        const m = cmap.setContainer(newId(), new LoroMap());
        copy(m, t);
        m.set("anchor", anchor);
        n++;
      }
      if (n) { comments.doc.commit(); h.changed(); }
      return n;
    },
    resolve(id: string) {
      if (id.startsWith("rv:")) { void reviewDone(id); return; }
      const m = thread(id);
      if (!m) return;
      m.set("resolved", m.get("resolved") ? null : { by: c.myId(), at: Date.now() });
      comments!.doc.commit();
    },
    /** True once the reply is in; a voice note uploads first. */
    async reply(id: string, body: string, take: Take | null = null): Promise<boolean> {
      if (id.startsWith("rv:")) return (!!body.trim() || !!take) && !c.sending && reviewReply(id, body.trim(), take);
      if ((!body.trim() && !take) || !thread(id) || c.sending) return false;
      const voice = take ? await sendVoice(take, id) : null;
      if (take && !voice) return false;
      const replies = thread(id)?.get("replies");
      if (!(replies instanceof LoroMap)) return false;
      const text = body.trim().slice(0, 4000);
      replies.set(newId(), { author: c.myId(), at: Date.now(), body: text, mentions: mentionsIn(text), ...(voice ? { voice } : {}), deleted: null });
      comments!.doc.commit();
      return true;
    },
    voiceOn: () => !player.paused,
    /** Plays a voice note, or pauses it; the song stops first. */
    async playVoice(key: string, v: Voice) {
      if (c.playing?.key === key && !player.paused) { player.pause(); return; }
      h.pauseSong();
      const url = await voiceUrl(v);
      if (!url) { h.toast("Couldn't load the voice note. Try again in a moment."); return; }
      player.pause();
      if (player.src !== url) player.src = url;
      c.playing = { key, t: c.playing?.key === key ? player.currentTime : 0, s: v.s };
      if (player.currentTime >= v.s - 0.05) player.currentTime = 0;
      try { await player.play(); } catch { c.playing = null; }
      h.changed();
    },
    /** key is kind:thread:message, kind c (the comment) or r (a reply). body null deletes. */
    async edit(key: string, body: string | null) {
      const [kind, tid, id] = key.split(":");
      const m = thread(tid);
      if (!m) return;
      if (body === null && !(await askConfirm({ title: "Delete this comment?", ok: "Delete", danger: true }))) return;
      const text = (body ?? "").trim().slice(0, 4000);
      if (kind === "c") {
        if (body === null) m.set("deleted", { by: c.myId(), at: Date.now() });
        else { m.set("body", text); m.set("mentions", mentionsIn(text)); m.set("editedAt", Date.now()); }
      } else {
        const replies = m.get("replies");
        if (replies instanceof LoroMap) {
          const r = replies.get(id) as Record<string, unknown> | undefined;
          if (r) replies.set(id, body === null ? { ...r, deleted: { by: c.myId(), at: Date.now() } } : { ...r, body: text, mentions: mentionsIn(text) });
        }
      }
      comments!.doc.commit();
      c.editing = null;
      h.changed();
    },
    saveVersion: () => void saveVersion(),
    /** Save Version with a name given (bringing in a .togeda's edits saves one first: ./songMerge.ts). */
    saveNamedVersion: (name: string, quiet?: boolean) => saveVersion(name, quiet),
    /** The comments doc's client, once open (./songMerge.ts brings a .togeda's comments into it). */
    commentsClient: () => comments,
    renameVersion: (id: string) => void renameVersion(id),
    deleteVersion: (id: string) => void deleteVersion(id),
    restore: (id: string) => void restore(id),

    /**
     * Called every frame with the canvas view. Pins sit in song pixels and
     * are moved as one by a transform when the view scrolls (as the track
     * headers are): only a zoom or a resize renders them again.
     */
    frame(v: View) {
      if (lastView && v.scrollTick === lastView.scrollTick && v.pxPerTick === lastView.pxPerTick && v.scrollY === lastView.scrollY && v.width === lastView.width) return;
      const zoomed = !lastView || v.pxPerTick !== lastView.pxPerTick || v.width !== lastView.width;
      lastView = { ...v };
      const el = document.getElementById("pins");
      if (el) for (const [k, x] of Object.entries(pinShift(v))) el.style.setProperty(k, x);
      if (zoomed) view.bump();
    },
  };

  // ---------- Voice notes (voice.ts) ----------

  const player = new Audio();
  const voiceUrls = new Map<string, Promise<string | null>>();
  let tickTimer = 0;
  player.onplay = () => {
    clearInterval(tickTimer);
    tickTimer = window.setInterval(() => { if (c.playing) { c.playing.t = player.currentTime; c.voiceSig.bump(); } }, 50);
  };
  player.onpause = player.onended = () => {
    clearInterval(tickTimer);
    if (c.playing) c.playing = player.ended ? null : { ...c.playing, t: player.currentTime };
    c.voiceSig.bump();
    h.changed();
  };
  /** The note's bytes as a local URL, fetched once. */
  // ---------- Ways out of a box with a voice note recording (leaveVoice) ----------

  /** Any box: the Comments panel closes or turns to History. */
  function inComments() { return c.panel === "comments"; }
  /** New Comment…'s box, with the spots it offers: the piece right-clicked first, when there is one. */
  function newComment(piece: Anchor | null = null, ask = false) {
    const here = h.here();
    const on = (track: string | null) => c.trackName(track);
    const spots: Spot[] = [];
    if (piece) {
      const t = c.trackOf(piece), what = c.pieceText(piece);
      // A clip or selection from its own menu: named as the Where list names it.
      const label = what ? c.whereOf(piece) : piece.k === "clip" ? `Clip: ${c.whereOf(piece)}` : piece.k === "time" && piece.e !== null ? `Selection: ${c.whereOf(piece)}` : c.whereOf(piece);
      spots.push({ id: "piece", anchor: piece, label: `${label}${on(t)}` });
    } else if (here.range) {
      const a: Anchor = { k: "time", s: here.range.s, e: here.range.e, track: here.range.track };
      spots.push({ id: "selection", anchor: a, label: `Selection: ${c.whereOf(a)}${on(here.range.track)}` });
    } else if (here.clip) {
      const a: Anchor = { k: "clip", clip: here.clip.id, dt: 0, dl: here.clip.len };
      spots.push({ id: "selection", anchor: a, label: `Clip: ${c.whereOf(a)}${on(c.trackOf(a))}` });
    }
    const p: Anchor = { k: "time", s: Math.max(0, Math.round(here.playhead)), e: null, track: here.track };
    spots.push({ id: "playhead", anchor: p, label: `Playhead: ${c.whereOf(p)}${on(here.track)}` });
    spots.push({ id: "song", anchor: { k: "song" }, label: "Whole Project" });
    c.setCommentMode(false);
    c.newComment = spots;
    c.asking = ask;
    c.newBox++;
    c.panel = "comments"; c.commentsTab = "chat";
    c.newSpot = spots[0].id;
    // The pin shows on the timeline while you write.
    c.draft = spots[0].anchor;
    c.openThread = null;
    h.changed();
  }

  function voiceUrl(v: Voice): Promise<string | null> {
    let p = voiceUrls.get(v.h);
    if (!p) {
      p = h.media.fetchBlob(v.h, () => {}, v.t).then((b) => (b ? URL.createObjectURL(b) : null)).catch(() => null);
      voiceUrls.set(v.h, p);
      void p.then((u) => { if (!u) voiceUrls.delete(v.h); });
    }
    return p;
  }
  /** Uploads a take; its comment is written only after the server has the file. */
  async function sendVoice(take: Take, where: string): Promise<Voice | null> {
    c.sending = where;
    h.changed();
    try {
      const hash = await sha256(take.blob);
      await h.media.uploadFile(take.blob, hash, "voice", () => {});
      voiceUrls.set(hash, Promise.resolve(URL.createObjectURL(take.blob)));
      return { h: hash, s: take.secs, t: take.type, w: take.wave };
    } catch (e) {
      h.toast(`Couldn't send the voice note: ${e instanceof Error ? e.message : String(e)}.`);
      return null;
    } finally {
      c.sending = null;
      h.changed();
    }
  }

  /** A comment on notes: from the first note's start to the last one's end, where they are now (null when none are left). */
  function notesSpan(a: Anchor & { k: "clip" }): { s: number; e: number } | null {
    if (a.piece?.k !== "notes") return null;
    const clip = model.clipById(a.clip);
    if (!clip?.notes) return null;
    const ids = new Set(a.piece.ids);
    let s = Infinity, e = -Infinity;
    for (const n of clip.notes) if (ids.has(n.id)) { s = Math.min(s, n.t); e = Math.max(e, n.t + n.d); }
    return s < e ? { s: model.midiTickOnTimeline(clip, s), e: model.midiTickOnTimeline(clip, e) } : null;
  }

  // ---------- Reading the threads (Collab.threads keeps the result) ----------

  /**
   * Agents' edits as threads (Leo 2026-11-28, "agent edits in Comments"): one per edit nobody kept or
   * reverted here, under the agent's name, on the bars it changed, with Revert and Keep (ui/Collab.tsx).
   */
  const firstSeen = new Map<string, number>();
  /** An open thread an agent's edit answers (Ask Agent in that thread, rec 4). */
  const askedIn = (e: AgentEdit) => {
    if (!e.thread || !cmap) return null;
    const m = cmap.get(e.thread);
    return m instanceof LoroMap && !m.get("deleted") ? e.thread : null;
  };
  function agentThreads(): Thread[] {
    if (c.reviewer || h.version) return [];
    // Asked in a comment on a place: that comment's card has it. Asked in the Chat: its entry lists it, and a pin
    // shows where it changed notes or clips (Leo 2026-11-30, recs 2 and 3 of the chat page).
    const chatAsk = (e: AgentEdit) => { const t = askedIn(e), a = t ? (cmap!.get(t) as LoroMap).get("anchor") as Anchor | undefined : undefined; return t && a?.k === "song" ? t : null; };
    return openAgentEdits(model.doc, project).filter((e) => !askedIn(e) || chatAsk(e)).flatMap((e): Thread[] => {
      const places = editPlaces(model.doc, model, e);
      // A fader or plug-in change has the track's bars to listen to, but no pin there: pins at bar 1 piled up (Leo
      // 2026-11-30, "why comments cluttered here").
      const map = model.tempoMap(), p0 = places.find((x) => !x.whole);
      const where = places.slice(0, 3).map((x) => {
        const a = Math.round(map.barAt(x.s)) + 1, b = Math.round(map.barAt(x.e));
        return `${model.track(x.track)?.name ?? "a track"}, ${b > a ? `bars ${a}–${b}` : `bar ${a}`}`;
      }).join("; ");
      if (!firstSeen.has(e.id)) firstSeen.set(e.id, e.at || Date.now());
      const anchor: Anchor = p0 ? { k: "time", s: p0.s, e: Math.max(...places.filter((x) => x.track === p0.track && !x.whole).map((x) => x.e)), track: p0.track } : { k: "song" };
      // A project the agent made (foldBuild): one line for what it is, not every step.
      let body = `${sayEdit(e.what, model).say}${where ? `\n${where}` : ""}`;
      if (e.build) {
        const ts = model.tracks().filter((x) => x.fx.length || x.midi);
        const plugs = new Map<string, number>();
        for (const x of ts) for (const f of x.fx) plugs.set(f.name, (plugs.get(f.name) ?? 0) + 1);
        const tail = [...plugs].map(([n, k]) => `${n}${k > 1 ? ` on ${k}` : ""}`).join(", ");
        body = `${e.what}: ${ts.length} track${ts.length === 1 ? "" : "s"} (${ts.slice(0, 6).map((x) => x.name).join(", ")}${ts.length > 6 ? ", …" : ""})${tail ? `, ${tail}` : ""}\n${e.build} steps in one edit`;
      }
      const asked = chatAsk(e);
      if (asked && (e.build || anchor.k === "song")) return [];
      return [{ id: `ag:${e.id}`, author: `agent:${e.by}`, at: firstSeen.get(e.id)!, body, anchor: e.build ? { k: "song" } : anchor, resolved: null,
        editedAt: null, deleted: null, replies: [], mentions: [], voice: null, agent: e, ...(asked ? { askedIn: asked } : {}) }];
    });
  }

  function readThreads(): Thread[] {
    const out: Thread[] = [...reviewThreads(), ...agentThreads()];
    // Edits an agent made when asked in a thread show in that thread (rec 4), oldest first.
    const linked = new Map<string, AgentEdit[]>();
    if (!c.reviewer && !h.version) for (const e of openAgentEdits(model.doc, project)) { const t = askedIn(e); if (t) linked.set(t, [e, ...(linked.get(t) ?? [])]); }
    if (cmap) for (const id of cmap.keys()) {
      const m = cmap.get(id);
      if (!(m instanceof LoroMap)) continue;
      const v = peer.valid(peer.thread, m.toJSON(), `comment ${id}`);
      if (!v || v.deleted) continue;
      const replies: Reply[] = Object.entries(v.replies ?? {}).flatMap(([rid, raw]) => {
        const r = peer.valid(peer.reply, raw, `reply ${rid}`);
        return r && !r.deleted ? [{ ...r, id: rid, voice: r.voice ?? null, deleted: r.deleted }] : [];
      }).sort((a, b) => a.at - b.at);
      // A comment on a time moves with Delete Time, Insert Silence and tempo changes (Model.timeComments).
      const d = v.anchor.k === "time" ? model.commentShift(id) : 0;
      const anchor: Anchor = d && v.anchor.k === "time" ? { ...v.anchor, s: v.anchor.s + d, e: v.anchor.e === null ? null : v.anchor.e + d } : v.anchor;
      out.push({ ...v, id, anchor, voice: v.voice ?? null, resolved: v.resolved ?? null, editedAt: v.editedAt ?? null, deleted: v.deleted, replies, ...(linked.has(id) ? { edits: linked.get(id) } : {}) });
    }
    // Whole-song comments first, then in timeline order (each place read once, not per comparison).
    const tick = new Map(out.map((t) => [t, t.anchor.k === "song" ? -1 : c.tickOf(t.anchor)]));
    return out.sort((a, b) => tick.get(a)! - tick.get(b)! || a.at - b.at);
  }

  // ---------- Reviews ----------

  const secToTick = (sec: number) => model.framesToTicks(sec * model.rate());
  const tickToSec = (tick: number) => model.ticksToFrames(tick) / model.rate();
  /** The reviewer page's one track, where its pins' dots go. */
  const mixTrack = () => (c.reviewer ? model.tracks()[0]?.id ?? null : null);

  function reviewThreads(): Thread[] {
    type Row = { id: string; parent: string | null; reviewer: string | null; at: number | null; until: number | null; body: string; done: boolean; created: number; who: string;
      voice?: Voice | null; spot?: Spot2D | null };
    const make = (review: { id: string; n: number }, list: Row[]): Thread[] => list.filter((x) => !x.parent).map((x) => ({
      id: `rv:${x.id}`, author: x.who, at: x.created * 1000, body: x.body,
      anchor: { k: "time", s: Math.round(secToTick(x.at ?? 0)), e: x.until !== null ? Math.round(secToTick(x.until)) : null, track: mixTrack(), ...(x.spot && x.at !== null ? { piece: x.spot } : {}) },
      resolved: x.done ? { by: "", at: 0 } : null, editedAt: null, deleted: null, mentions: [], voice: x.voice ?? null,
      replies: list.filter((y) => y.parent === x.id).map((y) => ({ id: y.id, author: y.who, at: y.created * 1000, body: y.body, mentions: [], voice: y.voice ?? null, deleted: null })),
      review: { id: review.id, n: review.n, comment: x.id },
    }));
    if (c.reviewer) {
      const r = c.reviewer;
      for (const p of r.people) names.set(`rv:${p.id}`, p.id === r.me.id ? "You" : p.name);
      return make(r, r.comments.map((x) => {
        const who = x.reviewer ? `rv:${x.reviewer}` : `team:${x.name}`;
        if (!x.reviewer) names.set(who, x.name);
        return { ...x, who };
      }));
    }
    return c.reviews.flatMap((rv) => {
      for (const p of rv.reviewers) names.set(`rv:${p.id}`, p.name);
      return make(rv, rv.comments.filter((x) => !x.internal).map((x) => {
        const who = x.reviewer ? `rv:${x.reviewer}` : `team:${x.author ?? ""}`;
        if (!x.reviewer) names.set(who, x.author ?? "Someone");
        return { ...x, who };
      }));
    });
  }

  async function loadReviews() {
    if (c.reviewer || h.version || !c.info || c.info.role === "viewer") return;
    try { c.reviews = (await api(`/v1/projects/${project}/reviews`, { project, schema: reviewsReply })).reviews; h.changed(); } catch { /* keeps the last list */ }
  }

  async function refreshReview() {
    if (!h.review) return;
    try {
      const r = await loadReview(h.review.token, true);
      if ("expired" in r) { c.banner = { kind: "review", text: `This review link has ended. Ask ${r.by || "the person who sent it"} for a new one.` }; }
      else { c.reviewer = r; h.media.useTokens(r.media.voices ?? {}, r.media.expires); }
      h.changed();
    } catch { /* the next poll tries again */ }
  }

  /** A reviewer's voice note, uploaded through their link (../review/data.ts); null after saying why not. */
  async function reviewerVoice(take: Take, where: string): Promise<Voice | null> {
    c.sending = where;
    h.changed();
    try {
      const v = await uploadReviewVoice(h.review!.token, take);
      voiceUrls.set(v.h, Promise.resolve(URL.createObjectURL(take.blob)));
      return v;
    } catch (e) {
      h.toast(`Couldn't send the voice note: ${e instanceof Error ? e.message : String(e)}.`);
      return null;
    } finally {
      c.sending = null;
      h.changed();
    }
  }

  async function reviewerPost(a: Anchor, body: string, take: Take | null): Promise<boolean> {
    const s = c.tickOf(a), e = c.endOf(a);
    const voice = take ? await reviewerVoice(take, "new") : null;
    if (take && !voice) return false;
    try {
      // Whole song: a comment with no time.
      await postComment(h.review!.token, { at: a.k === "song" ? null : Math.max(0, tickToSec(s)), until: e !== null && e > s ? tickToSec(e) : null, body: body.slice(0, 4000), voice,
        ...(a.k !== "song" && a.piece?.k === "spot" ? { spot: a.piece } : {}) });
      c.draft = null;
      c.newComment = null;
      await refreshReview();
      return true;
    } catch (e) {
      if (e instanceof ApiError && e.status === 410) await refreshReview(); // the link was turned off: the banner says so
      else h.toast(e instanceof ApiError && e.status === 429 ? "That's a lot of comments at once. Wait a minute, then send it again." : "Couldn't send the comment. Check your connection and try again.");
      return false;
    }
  }

  async function reviewReply(id: string, body: string, take: Take | null): Promise<boolean> {
    const t = c.threads().find((x) => x.id === id);
    if (!t?.review) return false;
    const voice = !take ? null : h.review ? await reviewerVoice(take, id) : await sendVoice(take, id);
    if (take && !voice) return false;
    try {
      if (h.review) { await postComment(h.review.token, { at: null, body, parent: t.review.comment, voice }); await refreshReview(); }
      else { await api(`/v1/projects/${project}/reviews/${t.review.id}/comments`, { method: "POST", body: { parent: t.review.comment, body, voice }, project }); await loadReviews(); }
      return true;
    } catch { h.toast("Couldn't send the reply. Check your connection and try again."); return false; }
  }

  async function reviewDone(id: string) {
    const t = c.threads().find((x) => x.id === id);
    if (!t?.review || c.reviewer) return;
    try {
      await api(`/v1/projects/${project}/review-comments/${t.review.comment}`, { method: "PATCH", body: { done: !t.resolved }, project });
      await loadReviews();
    } catch { h.toast("Couldn't change that comment. Check your connection and try again."); }
  }

  function thread(id: string): LoroMap | null {
    const m = cmap?.get(id);
    return m instanceof LoroMap ? m : null;
  }

  /** The people named as @Name in a text, by id (longest names first, so @Ana Silva isn't also @Ana). */
  function mentionsIn(text: string): string[] {
    const out: string[] = [];
    let rest = text;
    for (const p of [...c.people()].sort((a, b) => b.name.length - a.name.length)) {
      const re = new RegExp(`(^|\\s)@${escapeRe(p.name)}(?![\\p{L}\\p{N}_])`, "iu");
      if (re.test(rest)) { out.push(p.id); rest = rest.replace(new RegExp(re.source, "giu"), " "); }
    }
    return out;
  }

  /** Marks threads read up to their newest message (or now), here and on the api. */
  function markRead(ids: string[], ts: Thread[]) {
    if (!signed || !c.myId() || !c.readsLoaded) return;
    if (ids[0] !== "*" && !ts.some((t) => c.newIn(t).length)) return;
    const at = Math.max(Date.now(), ...ts.flatMap((t) => [t.at, ...t.replies.map((r) => r.at)]));
    for (const id of ids) c.reads[id] = Math.max(c.reads[id] ?? 0, at);
    h.changed();
    api(`/v1/projects/${project}/comment-reads`, { method: "PUT", body: { threads: ids, at }, project }).catch((e) => console.warn(e));
  }

  // ---------- Project info, title, sign-in banner ----------

  // Can't reach the api (5xx, no reply, or a 401 while still signed in, as
  // in a database blip): say so and keep trying, never "Sign in" (2026-10-28).
  let infoRetry = 0, infoTimer = 0;
  async function loadInfo() {
    infoAt = Date.now();
    clearTimeout(infoTimer);
    // A song made on this computer has no server side yet (../localProjects.ts): its name comes from here.
    const local = localProjects().find((p) => p.id === project);
    if (local) {
      c.info = { id: local.id, name: local.name, owner: "", role: "owner", me: null, people: [] };
      // Signed in and online: comments carry the person's id; else "" until Share claims them (claimComments).
      void myUserId().then((me) => { if (me && c.info?.id === local.id && !c.info.me) { c.info = { ...c.info, me }; h.changed(); } });
      document.title = `${local.name} · Togeda`;
      h.roleKnown?.(true);
      h.changed();
      infoTimer = window.setTimeout(() => void loadInfo(), 30_000); // the real info once it's up
      return;
    }
    try {
      c.info = await api(`/v1/projects/${project}`, { project, schema: projectInfoReply });
      keepInfo(project, c.info.name, c.info.role);
      for (const p of c.info.people) names.set(p.id, p.name);
      document.title = `${c.info.name} · Togeda`;
      h.roleKnown?.(c.info.role === "owner" || c.info.role === "editor");
      infoRetry = 0;
      if (c.banner?.kind === "retry" || c.banner?.kind === "signin") c.banner = null;
    } catch (e) {
      const status = e instanceof ApiError ? e.status : 0;
      if (status === 403) c.banner = { kind: "noaccess", text: "" };
      else if (status === 401 && !(await signedIn())) c.banner = { kind: "signin", text: "" };
      else if (status === 401 || status === 0 || status >= 500) {
        // Offline: the name and role from the last visit, so the song still says what it is.
        const kept = keptInfo(project);
        if (kept && !c.info) {
          c.info = { id: project, name: kept.name, owner: "", role: kept.role, me: null, people: [] };
          document.title = `${kept.name} · Togeda`;
        }
        c.banner = { kind: "retry", text: "" };
        infoTimer = window.setTimeout(() => void loadInfo(), Math.min(30_000, 2000 * 2 ** infoRetry++));
      }
    }
    h.changed();
  }

  // ---------- A reviewer's page ----------

  if (h.review) {
    const r = h.review.data;
    if (r.newer) c.banner = { kind: "review", text: `A newer version is here: v${r.newer.n}${r.newer.label ? ` · ${r.newer.label}` : ""}.` };
    placeComments();
    timers.push(window.setInterval(() => { if (document.visibilityState === "visible") void refreshReview(); }, 20_000));
    c.panel = "comments";
    h.changed();
    return c;
  }

  // ---------- Version preview mode ----------

  if (h.version) {
    await loadInfo();
    let label = "";
    try {
      const list = isLocalProject(project) ? (await loadLocalVersions(project)).map(asVersion)
        : (await api(`/v1/projects/${project}/versions`, { project, schema: versionsReply })).versions;
      const v = list.find((x) => x.id === h.version);
      if (v) label = `Viewing ${v.name ? `“${v.name}”, ` : ""}${new Date(v.at).toLocaleString()}.`;
    } catch { /* label stays empty */ }
    c.banner = { kind: "preview", text: label || "Viewing an earlier version." };
    h.changed();
    return c;
  }

  void loadInfo().then(loadReviews);

  // ---------- Comments doc (CD-18) ----------

  // It has no presence: whether anyone else is here comes from the project's socket.
  comments = await openProject<{ colorIdx: number }>({ project, relayUrl: h.relayUrl, devUser: devUser(), doc: "comments", alone: () => sync.alone(), local: localSync(project, false),
    // Comments made here before sign-in carry no author: the sharer's, before they first go up.
    prepare: async (doc, adopted) => { const me = await myUserId(); if (me) claimComments(doc, me, (p) => !adopted.has(p)); } }, {});
  cmap = comments.doc.getMap("comments");
  model.timeComments = () => {
    const out: { id: string; s: number; track: string | null }[] = [];
    for (const id of cmap?.keys() ?? []) {
      const m = cmap!.get(id), a = m instanceof LoroMap ? m.get("anchor") as Anchor | undefined : undefined;
      if (a?.k === "time" && typeof a.s === "number") out.push({ id, s: a.s, track: a.track ?? null });
    }
    return out;
  };
  comments.onChange(() => {
    // A reply arriving in the thread I have open is read already.
    const t = c.panel === "comments" && c.openThread && document.visibilityState === "visible" ? c.threads().find((x) => x.id === c.openThread) : undefined;
    if (t) markRead([t.id], [t]);
    h.changed();
  });
  onBeforeReload(() => comments!.flush());
  comments.connect();
  if (signed) {
    api(`/v1/projects/${project}/comment-reads`, { project, schema: commentReadsReply })
      .then((r) => { c.reads = r.reads; c.readsLoaded = true; h.changed(); })
      .catch((e) => console.warn(e));
  }

  // ?comment=<id> (Copy Link): open that thread once the comments have arrived.
  const linked = new URLSearchParams(location.search).get("comment");
  if (linked) {
    const url = new URL(location.href);
    url.searchParams.delete("comment");
    history.replaceState(null, "", url);
    const end = Date.now() + 15_000;
    const find = () => {
      const t = c.threads().find((x) => x.id === linked);
      if (t) { c.showThread(t.id); if (t.anchor.k !== "song") h.reveal(c.tickOf(t.anchor)); }
      else if (Date.now() < end) setTimeout(find, 300);
      else h.toast("That comment was deleted, or isn't in this project.");
    };
    find();
  }
  sync.onChange((w) => { if (w.presence) watchRestores(); });

  // ---------- Placing a comment (PUX-130) ----------

  placeComments();

  // A reviewer's page places comments too (it returns before the comments doc).
  function placeComments() {
    // A click comments on a moment; a drag across the timeline on a range.
    h.canvasEl.addEventListener("pointerdown", (ev) => {
      if (!c.commentMode) return;
      ev.stopImmediatePropagation();
      ev.preventDefault();
      const r = h.canvasEl.getBoundingClientRect();
      const x0 = ev.clientX - r.left, y0 = ev.clientY - r.top;
      const at = h.hit(x0, y0);
      c.setCommentMode(false);
      if (!at) return;
      // A reply or New Comment's box is recording a voice note: ask first; Throw Away places the comment here (no range).
      const live = VoiceRecorder.live?.owner;
      const asking = !!live && live !== "draft";
      const clipSpan = at.clipId ? model.spanOf(at.clipId) : undefined;
      const place = (to: number | null) => {
        let s = Math.max(0, Math.round(to === null ? at.tick : Math.min(at.tick, to)));
        const e = to === null ? null : Math.round(Math.max(at.tick, to));
        // A reviewer's comment is at a time in the mix: reviews keep times, not clips.
        if (clipSpan && at.clipId && !c.reviewer) {
          s = Math.max(s, clipSpan.s);
          c.draft = { k: "clip", clip: at.clipId, dt: s - clipSpan.s, dl: e !== null && e > s ? e - s : null };
        } else c.draft = { k: "time", s, e: e !== null && e > s ? e : null, track: c.reviewer ? mixTrack() : at.trackId };
      };
      const begin = () => {
        c.newComment = null;
        place(null);
        c.openThread = null;
        c.panel = "comments";
        c.commentsTab = "chat";
        h.changed();
      };
      if (asking) { void leaveVoice(begin); return; }
      begin();
      let ranging = false;
      const move = (e: PointerEvent) => {
        const x = e.clientX - r.left;
        if (!ranging && Math.abs(x - x0) < 4) return; // still a click
        ranging = true;
        const to = h.hit(x, y0);
        if (to) { place(to.tick); h.changed(); }
      };
      const up = () => { removeEventListener("pointermove", move, true); removeEventListener("pointerup", up, true); };
      addEventListener("pointermove", move, true);
      addEventListener("pointerup", up, true);
    }, { capture: true, signal: life.signal });

    addEventListener("keydown", (ev) => {
      const t = ev.target as HTMLElement;
      if (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT" || t.closest("[role=dialog]")) return;
      if (ev.altKey && ev.code === "KeyH" && !c.reviewer) { ev.preventDefault(); c.togglePanel("history"); return; }
      // By physical key, as all the shortcuts are: C also works on a Cyrillic or Greek layout.
      if (matches(ev, h.commentKey()) && c.canComment()) { ev.preventDefault(); c.setCommentMode(!c.commentMode); return; }
      // Esc leaves comment mode in main.tsx's key handler, so it doesn't drop the clip selection too.
    }, { signal: life.signal });
  }

  timers.push(window.setInterval(() => { if (document.visibilityState === "visible" && (c.panel === "comments" || c.shareOpen)) void loadReviews(); }, 30_000));

  // ---------- History (section 11) ----------

  async function loadVersions() {
    // A project on this computer: its own list, kept here and in its .togeda (./localVersions.ts, rec 2). Versions
    // saved before that wait in the outbox: they join the list once, and still go up when it's shared.
    if (local()) {
      const moved = waiting("version", project).map((i) => i.body as { id?: string; name: string; at: number; vv?: string })
        .filter((b) => typeof b.id === "string" && typeof b.vv === "string")
        .map((b): LocalVersion => ({ id: b.id!, kind: "named", name: b.name, at: b.at, by: "", vv: b.vv! }));
      const list = moved.length ? await keepLocalVersions(project, moved) : await loadLocalVersions(project);
      c.versions = list.filter((v) => !v.deleted).reverse().map(asVersion);
      h.changed();
      return;
    }
    try {
      fetched = (await api(`/v1/projects/${project}/versions`, { project, schema: versionsReply })).versions;
    } catch { /* offline: the last list, with what waits on top */ }
    c.versions = [...waitingVersions(), ...fetched];
    h.changed();
  }
  /** Still only on this computer (Put Online makes the server's list the one). */
  const local = () => isLocalProject(project);
  const unlocal = onLocalVersions((p) => { if (p === project && c.panel === "history") void loadVersions(); });
  life.signal.addEventListener("abort", unlocal);
  // Auto versions on this computer too (rec 2): after AUTO_QUIET_MS with no edits, when the song changed since the
  // last version. Online the server makes them.
  let lastVv = "", quietSince = Date.now(), edited = false;
  timers.push(window.setInterval(() => {
    if (!local() || h.version || !c.canEditProject()) return;
    const vv = vvHex(sync.doc);
    if (vv !== lastVv) { edited ||= lastVv !== ""; lastVv = vv; quietSince = Date.now(); return; }
    if (!edited || Date.now() - quietSince < AUTO_QUIET_MS) return;
    edited = false;
    void loadLocalVersions(project).then(async (list) => {
      if ([...list].reverse().find((v) => !v.deleted)?.vv === vv) return;
      await keepLocalVersions(project, [newVersion(sync.doc, "auto", null, c.nameOf(c.myId()))]);
    });
  }, 30_000));
  let fetched: Collab["versions"] = [];
  /** Versions saved here that wait for the network (../outbox.ts), on top of History. */
  const waitingVersions = (): Collab["versions"] => waiting("version", project).reverse().map((i) => {
    const b = i.body as { name: string; at: number };
    return { id: `waiting:${i.id}`, kind: "named", name: b.name, note: null, summary: "", at: b.at, authors: [], waiting: isLocalProject(project) ? "local" : "network" };
  });
  const unwaiting = outboxChanged.subscribe(() => { c.versions = [...waitingVersions(), ...fetched]; h.changed(); });
  const unsent = onOutboxSent((i, ok) => {
    if (i.kind !== "version" || i.project !== project) return;
    void loadVersions();
    // A version that waited only a moment (another call was on its way) still gets its mix; one saved offline long
    // ago doesn't: the project has moved on since. One the server refused has nothing to put a mix on.
    const b = i.body as { id?: unknown; name?: unknown; at?: unknown; kind?: unknown };
    if (ok && b.kind === "named" && typeof b.id === "string" && typeof b.name === "string" && typeof b.at === "number" && Date.now() - b.at < 120_000)
      h.versionSaved?.(project, b.id, b.name);
  });
  life.signal.addEventListener("abort", () => { unsent(); unwaiting(); });

  // Save Version marks the song exactly as it is here and now (its version
  // vector and time), so it means the same when it goes up later with no
  // network now (Leo 2026-11-08, plan item 11 pick 1).
  async function saveVersion(given?: string, quiet = false) {
    const name = given ?? await askText({ title: "Save Version", label: "Version name", ok: "Save" });
    if (!name) return;
    sync.doc.commit();
    // The mark is the project as it was when Save was pressed: an edit that lands while we wait doesn't count.
    const vv = vvHex(sync.doc);
    const savedAt = Date.now(), id = crypto.randomUUID();
    if (local()) {
      // Kept here and in the .togeda at once; it also waits in the outbox, so sharing with history sends it up.
      await keepLocalVersions(project, [{ id, kind: "named", name, at: savedAt, by: c.nameOf(c.myId()), vv }]);
      void sendOrKeep({ kind: "version", method: "POST", path: `/v1/projects/${project}/versions`, project,
        body: { name, kind: "named", id, at: savedAt, vv }, what: `Save version “${name}”` }).catch(() => {});
      if (!quiet) h.toast(`Saved version “${name}”.`);
      return id;
    }
    await settle();
    let now = false;
    try {
      now = await sendOrKeep({ kind: "version", method: "POST", path: `/v1/projects/${project}/versions`, project,
        body: { name, kind: "named", id, at: savedAt, vv }, what: `Save version “${name}”` });
      if (!quiet) h.toast(now ? `Saved version “${name}”.` : `Saved version “${name}” here. It goes up when you're online.`);
    } catch (e) { console.warn(e); h.toast("Couldn't save the version."); }
    await loadVersions();
    if (now) h.versionSaved?.(project, id, name);
    return now ? id : null;
  }

  /** Rename… on a version card: an auto version that gets a name is kept for good, like a named one. */
  async function renameVersion(id: string) {
    const v = c.versions.find((x) => x.id === id);
    if (!v) return;
    const name = await askText({ title: "Rename Version", label: "Version name", value: v.name ?? "", ok: "Rename" });
    if (!name?.trim()) return;
    const lv = local() ? (await loadLocalVersions(project)).find((x) => x.id === id) : null;
    if (lv) { await keepLocalVersions(project, [{ ...lv, name: name.trim(), kind: lv.kind === "auto" ? "named" : lv.kind, ed: Date.now() }]); h.toast(`Renamed to “${name.trim()}”.`); return; }
    try {
      await api(`/v1/projects/${project}/versions/${id}`, { method: "PATCH", body: { name: name.trim() }, project });
      h.toast(`Renamed to “${name.trim()}”.`);
    } catch (e) { console.warn(e); h.toast("Couldn't rename the version. Check your connection and try again."); }
    await loadVersions();
  }

  /** Delete Version…: one saved by mistake. One a review was sent from stays (the api says so). */
  async function deleteVersion(id: string) {
    const v = c.versions.find((x) => x.id === id);
    if (!v) return;
    const label = v.name ? `“${v.name}”` : `the version from ${whenAt(v.at)}`;
    const lv = local() ? (await loadLocalVersions(project)).find((x) => x.id === id) : null;
    if (!(await askConfirm({ title: "Delete Version?", message: `Delete ${label}${lv ? "" : " for everyone in the project"}? This can't be undone. The project itself doesn't change.`, ok: "Delete", danger: true }))) return;
    if (lv) { await keepLocalVersions(project, [{ ...lv, deleted: true, ed: Date.now() }]); h.toast(`Deleted ${label}.`); return; }
    try {
      await api(`/v1/projects/${project}/versions/${id}`, { method: "DELETE", project });
      h.toast(`Deleted ${label}.`);
    } catch (e) {
      h.toast(e instanceof ApiError && e.status === 409 ? "A review was sent from this version, so it stays: reviewers listen to it." : "Couldn't delete the version. Check your connection and try again.");
    }
    await loadVersions();
  }

  /** Waits until every local edit is durable on the server. */
  async function settle(ms = 8000) {
    const end = performance.now() + ms;
    while (sync.unacked() > 0 && performance.now() < end) await new Promise((r) => setTimeout(r, 100));
  }

  // ---------- Restore (CD-72, PUX-143) ----------

  async function restore(id: string) {
    if (local()) { await restoreHere(id); return; }
    const v = c.versions.find((x) => x.id === id) ?? (await api(`/v1/projects/${project}/versions`, { project, schema: versionsReply })).versions.find((x) => x.id === id);
    if (!v || !c.canEditProject()) return;
    const when = new Date(v.at).toLocaleString();
    if (!(await askConfirm({ title: `Restore the version from ${when}?`, message: "Everyone sees the project change. You can undo it.", ok: "Restore" }))) return;
    try {
      await api(`/v1/projects/${project}/restore-lock`, { method: "POST", project });
    } catch (e) {
      if (e instanceof ApiError && e.status === 409) h.toast(`${String(e.body.by ?? "Someone")} is restoring a version. Try again in a moment.`);
      else { console.warn(e); h.toast("Couldn't restore the version. Check your connection and try again."); }
      return;
    }
    try {
      try {
        const bytes = new Uint8Array(await api(`/v1/projects/${project}/versions/${id}/snapshot`, { project, raw: true }));
        const target = new LoroDoc();
        target.import(bytes);
        applyState(sync.doc, target, c.nameOf(c.myId()));
        sync.doc.setNextCommitMessage(`restore ${id}`);
        sync.doc.commit();
      } catch (e) {
        console.warn(e);
        h.toast("Couldn't restore the version. Check your connection and try again.");
        return;
      }
      // The project has changed by now: a failed History entry is retried on its own, never by applying the version again.
      await settle();
      let logged = false;
      for (let i = 0; i < 2 && !logged; i++) {
        try { await api(`/v1/projects/${project}/versions`, { method: "POST", body: { kind: "restore", name: `Restored ${when}` }, project }); logged = true; }
        catch (e) { console.warn(e); }
      }
      sync.setPresence({ restored: { id, at: v.at, n: Date.now() } });
      h.toast(`Restored the version from ${when}.${logged ? "" : " Couldn't add it to History."} ${keyLabel("Mod+Z")} undoes it.`);
    } finally {
      await api(`/v1/projects/${project}/restore-lock`, { method: "DELETE", project }).catch(() => {});
      void loadVersions();
    }
  }

  /** Restore on a project only on this computer: the song as it was at the version, as new edits; one Undo step. */
  async function restoreHere(id: string) {
    const v = (await loadLocalVersions(project)).find((x) => x.id === id && !x.deleted);
    if (!v || !c.canEditProject()) return;
    const when = new Date(v.at).toLocaleString();
    if (!(await askConfirm({ title: `Restore the version from ${when}?`, message: "The project changes back to it. You can undo it.", ok: "Restore" }))) return;
    try {
      // What it was a moment ago stays a version too.
      const before = newVersion(sync.doc, "restore", `Before restoring ${v.name ? `“${v.name}”` : when}`, c.nameOf(c.myId()));
      applyState(sync.doc, songAt(sync.doc, v.vv), c.nameOf(c.myId()));
      sync.doc.setNextCommitMessage(`restore ${id}`);
      sync.doc.commit();
      await keepLocalVersions(project, [before]);
      h.toast(`Restored the version from ${when}. ${keyLabel("Mod+Z")} undoes it.`);
    } catch (e) {
      console.warn(e);
      h.toast("Couldn't restore the version.");
    }
  }

  /** Toast for everyone else when someone restores (PUX-143). */
  function watchRestores() {
    for (const [key, p] of Object.entries(sync.presence.getAllStates())) {
      const r = (p as { restored?: { id: string; at: number; n: number }; user?: string })?.restored;
      if (!r || key === sync.me) continue;
      const k = `${key}:${r.n}`;
      if (seenRestores.has(k)) continue;
      seenRestores.add(k);
      if (Date.now() - r.n < 60_000) h.toast(`${(p as { user?: string }).user ?? "Someone"} restored the version from ${new Date(r.at).toLocaleString()}.`);
    }
  }
  watchRestores();

  const restoreParam = new URLSearchParams(location.search).get("restore");
  if (restoreParam) {
    const url = new URL(location.href);
    url.searchParams.delete("restore");
    history.replaceState(null, "", url);
    const wait = () => sync.joined() && c.info ? restore(restoreParam) : setTimeout(wait, 200);
    wait();
  }

  // ---------- Viewer banner ----------

  const roleCheck = window.setInterval(() => {
    if (sync.role() < 0) return;
    clearInterval(roleCheck);
    if (sync.role() === 3) { c.banner = { kind: "viewer", text: "" }; h.changed(); }
  }, 300);
  timers.push(roleCheck);
  // A song only on this computer needs no account (offline first): no banner.
  if (!signed && !cameByLink()) {
    setTimeout(() => { if (sync.role() < 0 && !isLocalProject(project)) { c.banner = { kind: "signin", text: "" }; h.changed(); } }, 4000);
  }

  return c;
}

const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

function newId(): string {
  const b = crypto.getRandomValues(new Uint8Array(12));
  return btoa(String.fromCharCode(...b)).replace(/\+/g, "-").replace(/\//g, "_");
}

// ---------- Restore: make the live state equal to a version (CD-72) ----------

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

function syncMap(live: LoroMap, target: LoroMap) {
  for (const k of live.keys()) if (target.get(k) === undefined) live.delete(k);
  for (const k of target.keys()) {
    const tv = target.get(k);
    if (isContainer(tv)) {
      if ((tv as Container).kind() !== "Map") { live.set(k, (tv as Container & { toJSON(): unknown }).toJSON()); continue; }
      const lv = live.get(k);
      const child = isContainer(lv) && (lv as Container).kind() === "Map" ? (lv as LoroMap) : live.setContainer(k, new LoroMap());
      syncMap(child, tv as LoroMap);
    } else if (!same(live.get(k), tv)) {
      live.set(k, tv as never);
    }
  }
}

/**
 * Commits nothing itself. Objects made after the version are soft-deleted
 * (CD-24), so concurrent edits to them stay restorable; objects deleted
 * since come back under their old IDs.
 */
/** The scroll that moves the comment pins (Collab.tsx Pins): CSS variables on #pins. */
export function pinShift(v: View): Record<"--sx" | "--sy", string> {
  return { "--sx": `${-v.scrollTick * v.pxPerTick}px`, "--sy": `${-v.scrollY}px` };
}

export function applyState(doc: LoroDoc, target: LoroDoc, by: string) {
  const deleted = { by, at: Date.now() };
  syncMap(doc.getMap("meta"), target.getMap("meta"));
  syncMap(doc.getMap("markers"), target.getMap("markers"));
  // Mix groups: made since the version are deleted, as tracks are.
  // syncMap removes the keys the version lacks, so those groups are read first and written back as deleted.
  const mix = doc.getMap("mixGroups"), tmix = target.getMap("mixGroups");
  const gone: [string, Record<string, unknown>][] = [];
  for (const id of mix.keys()) {
    const g = mix.get(id) as Record<string, unknown> | undefined;
    if (tmix.get(id) === undefined && g && typeof g === "object" && !g.deleted) gone.push([id, g]);
  }
  syncMap(mix, tmix);
  for (const [id, g] of gone) mix.set(id, { ...g, deleted: true });
  const clips = doc.getMap("clips"), tclips = target.getMap("clips");
  for (const id of clips.keys()) {
    const c = clips.get(id);
    if (tclips.get(id) === undefined && c instanceof LoroMap && !c.get("deleted")) c.set("deleted", deleted);
  }
  for (const id of tclips.keys()) {
    const tv = tclips.get(id);
    if (!(tv instanceof LoroMap)) continue;
    const lv = clips.get(id);
    syncMap(lv instanceof LoroMap ? lv : clips.setContainer(id, new LoroMap()), tv);
  }
  const tree: LoroTree = doc.getTree("structure"), ttree: LoroTree = target.getTree("structure");
  const keep = new Set<string>();
  const live = new Model(doc, by);
  // In order, groups with their tracks inside.
  const place = (list: LoroTreeNode[], parent: LoroTreeNode | undefined) => list.forEach((tn, i) => {
    // By the track's kept id: a redone track has a new tree id (Model.node).
    const node = live.node(peer.or(peer.str, tn.data.get("id"), tn.id)) ?? (parent ? parent.createNode(i) : tree.createNode(undefined, i));
    keep.add(node.id);
    syncMap(node.data, tn.data);
    if (node.parent()?.id !== parent?.id || node.index() !== i) {
      if (parent) node.move(parent, i);
      else tree.move(node.id, undefined, i);
    }
    place(tn.children() ?? [], node);
  });
  place(ttree.roots(), undefined);
  for (const n of tree.nodes()) {
    if (!tree.isNodeDeleted(n.id) && !keep.has(n.id) && n.data.get("kind") !== "master" && !n.data.get("deleted")) n.data.set("deleted", deleted);
  }
}
