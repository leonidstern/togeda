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
// - History lists versions (Listen plays the mix of one).
// - Reviews (people with "Can review", services/api/src/reviews.rs): their
//   comments live with the review, not in the comments doc. The team sees
//   them in the same panel (the Reviewers tab), pinned at their time in the
//   mix that was sent; a reply or Resolve goes back to the reviewer.
//   Reviewers only comment (no approvals, Leo 2026-10-28).

import { LoroMap } from "loro-crdt/web";
import { claimComments } from "./claimComments";
import { meReply } from "../replies";
import { api, ApiError, cameByLink, devUser, signedIn, type ProjectInfo } from "../account";
import { commentReadsReply, projectInfoReply, reviewsReply, versionsReply } from "../replies";
import type * as z from "zod/mini";
import { commentsCsv, commentsMidi, songStartTc } from "./comment-export";
import { download } from "../download";
import * as peer from "./peer";
import { openProject, type SyncClient } from "../sync/client";
import { askConfirm, askText } from "../ui/ask";
import { whenAt } from "./when";
import { signal } from "../ui/store";
import { onBeforeReload } from "../update";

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
import type { Model } from "./model";
import { editPlaces, openAgentEdits, type AgentEdit } from "./agentEdits";
import { sayEdit } from "./agentSay";
import type { MediaPipeline } from "../media";
import { sha256, type Take, type Voice } from "./voice";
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
export type Version = { id: string; kind: "auto" | "named" | "restore"; name: string | null; note: string | null; summary: string; at: number; authors: string[]; mix?: boolean };
export type Banner = { kind: "signin" | "noaccess" | "viewer" | "retry"; text: string };

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type AnySync = SyncClient<any>;

export type CollabHooks = {
  project: string;
  relayUrl: string;
  sync: AnySync;
  model: Model;
  /** Moves the mix to the tick; with keepPlaying, it stays put while playing. */
  reveal: (tick: number, o?: { keepPlaying?: boolean }) => void;
  /** Where a new comment from + Comment can go: the selection, the playhead. */
  here: () => Here;
  fmtPos: (tick: number) => string;
  /** Uploads voice notes and fetches them. */
  media: MediaPipeline;
  pauseSong: () => void;
  /** Panels re-render. */
  changed: () => void;
  toast: (text: string) => void;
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
  let comments: Awaited<ReturnType<typeof openProject<{ colorIdx: number }>>> | null = null;
  let cmap: LoroMap | null = null;
  // Collab.threads and chat as last read, and what they were read from.
  let threadMemo: { key: string; reviews: TeamReview[]; list: Thread[] } | null = null;
  let chatMemo: { of: Thread[]; list: ChatEntry[] } | null = null;

  const c = {
    signed,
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
    versions: [] as Version[],
    namedOnly: false,
    /**
     * The Comments panel's tabs: the Chat (every comment, pins too: Leo 2026-11-30, "merge chat and pins") and the
     * project's Notes (Leo 2026-10-29).
     */
    commentsTab: "chat" as "chat" | "notes",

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
    myId: () => c.info?.me ?? "",
    canComment: () => !!comments && comments.role() >= 0 && comments.role() <= 2,
    /** Edit and Delete of one's own words: not on review comments (the review keeps what was said). */
    canEditOwn: (t: Thread) => !t.review,
    /** Voice notes: on the project's comments, and on the team's replies to reviewers. */
    canVoice: (t?: Thread) => c.canComment() && !t?.agent,
    canEditProject: () => sync.canEdit(),

    /**
     * Every thread, in timeline order. Read again only when the comments, the
     * song (clip moves, Delete Time) or the reviews changed: the overview,
     * the pins, the toolbar and the panel ask on every frame or bump, and 200
     * threads took 7 ms a read. The same array until then: don't change it.
     */
    threads(): Thread[] {
      const d = comments?.doc;
      const key = `${d ? `${d.opCount()}+${d.getPendingTxnLength()}` : "-"}|${model.stamp()}`;
      const m = threadMemo;
      if (m && m.key === key && m.reviews === c.reviews) return m.list;
      const list = readThreads();
      threadMemo = { key, reviews: c.reviews, list };
      return list;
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
      const ts = c.threads(); // standalone agent runs are threads too (unreadCount counts them)
      if (ts.some((t) => c.newIn(t).length)) markRead(ts.map((t) => t.id), ts);
    },

    // ---------- Unread ----------
    readAt: (id: string) => Math.max(c.reads[id] ?? 0, c.reads["*"] ?? 0),
    /** Others' messages in a thread since I last opened it. */
    newIn(t: Thread): (Thread | Reply)[] {
      if (!c.readsLoaded) return [];
      const seen = c.readAt(t.id), me = c.myId();
      return [t, ...t.replies].filter((m) => m.author !== me && m.at > seen);
    },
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
    setCommentsTab(t: "chat" | "notes") { c.commentsTab = t; h.changed(); },
    /** The Notes tab's text; editors write it (15a), everyone reads it. */
    notes: () => model.notes(),
    /** Typing in the Notes tab: `before` is what the field showed, `after` what it shows now. */
    typeNotes(before: string, after: string) {
      if (!c.canEditProject() || before === after) return;
      let a = 0;
      while (a < before.length && a < after.length && before[a] === after[a]) a++;
      let z = 0;
      while (z < before.length - a && z < after.length - a && before[before.length - 1 - z] === after[after.length - 1 - z]) z++;
      model.doc.commit();
      model.spliceNotes(a, before.length - a - z, after.slice(a, after.length - z));
      model.doc.commit({ origin: "sys:notes" });
    },
    openShare(tab?: "people" | "review") { c.shareOpen = true; if (tab) c.shareTab = tab; void loadReviews(); h.changed(); },
    setShareTab(t: "people" | "review") { c.shareTab = t; h.changed(); },
    setReviewSent(s: { id: string; ids: string[] } | null) { c.reviewSent = s; h.changed(); },
    setShareOpen(open: boolean) { c.shareOpen = open; h.changed(); },
    setSignInOpen(open: boolean) { c.signInOpen = open; h.changed(); },
    /** Turns one reviewer's link off or on again. */
    async setReviewerOff(id: string, off: boolean) {
      await api(`/v1/projects/${project}/reviewers/${id}`, { method: "PATCH", body: { off }, project });
      await loadReviews();
    },
    setNamedOnly(on: boolean) { c.namedOnly = on; h.changed(); },
    setEditing(key: string | null) { c.editing = key; h.changed(); },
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
    pickSpot(id: Spot["id"]) {
      const s = c.newComment?.find((x) => x.id === id);
      if (!s) return;
      c.newSpot = id;
      c.draft = s.anchor;
      h.changed();
    },
    closeNewComment() { void leaveVoice(() => { c.newComment = null; c.draft = null; c.asking = false; h.changed(); }, (o) => o === "new"); },
    reloadInfo: () => void loadInfo(),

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
        if (pin) h.reveal(c.tickOf(t.anchor), { keepPlaying: true });
        if (t) markRead([id], [t]);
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
      c.chatShow = { id: t.id, n: (c.chatShow?.n ?? 0) + 1 };
      h.reveal(c.tickOf(t.anchor));
      markRead([t.id], [t]);
      h.changed();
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
    renameVersion: (id: string) => void renameVersion(id),
    deleteVersion: (id: string) => void deleteVersion(id),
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
    c.newComment = spots;
    c.asking = ask;
    c.newBox++;
    c.panel = "comments"; c.commentsTab = "chat";
    c.newSpot = spots[0].id;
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
   * here, under the agent's name, on the bars it changed (ui/Collab.tsx lists them as plain messages).
   */
  const firstSeen = new Map<string, number>();
  /** An open thread an agent's edit answers (Ask Agent in that thread, rec 4). */
  const askedIn = (e: AgentEdit) => {
    if (!e.thread || !cmap) return null;
    const m = cmap.get(e.thread);
    return m instanceof LoroMap && !m.get("deleted") ? e.thread : null;
  };
  function agentThreads(): Thread[] {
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
    for (const e of openAgentEdits(model.doc, project)) { const t = askedIn(e); if (t) linked.set(t, [e, ...(linked.get(t) ?? [])]); }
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

  function reviewThreads(): Thread[] {
    type Row = { id: string; parent: string | null; reviewer: string | null; at: number | null; until: number | null; body: string; done: boolean; created: number; who: string;
      voice?: Voice | null; spot?: Spot2D | null };
    const make = (review: { id: string; n: number }, list: Row[]): Thread[] => list.filter((x) => !x.parent).map((x) => ({
      id: `rv:${x.id}`, author: x.who, at: x.created * 1000, body: x.body,
      anchor: { k: "time", s: Math.round(secToTick(x.at ?? 0)), e: x.until !== null ? Math.round(secToTick(x.until)) : null, track: null, ...(x.spot && x.at !== null ? { piece: x.spot } : {}) },
      resolved: x.done ? { by: "", at: 0 } : null, editedAt: null, deleted: null, mentions: [], voice: x.voice ?? null,
      replies: list.filter((y) => y.parent === x.id).map((y) => ({ id: y.id, author: y.who, at: y.created * 1000, body: y.body, mentions: [], voice: y.voice ?? null, deleted: null })),
      review: { id: review.id, n: review.n, comment: x.id },
    }));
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
    if (!c.info || c.info.role === "viewer") return;
    try { c.reviews = (await api(`/v1/projects/${project}/reviews`, { project, schema: reviewsReply })).reviews; h.changed(); } catch { /* keeps the last list */ }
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
    try {
      c.info = await api(`/v1/projects/${project}`, { project, schema: projectInfoReply });
      keepInfo(project, c.info.name, c.info.role);
      for (const p of c.info.people) names.set(p.id, p.name);
      document.title = `${c.info.name} · Togeda`;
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

  void loadInfo().then(loadReviews);

  // ---------- Comments doc (CD-18) ----------

  // It has no presence: whether anyone else is here comes from the project's socket.
  comments = await openProject<{ colorIdx: number }>({ project, relayUrl: h.relayUrl, devUser: devUser(), doc: "comments", alone: () => sync.alone(),
    // Comments made here while signed out carry no author: the signed-in person's, before they go up.
    prepare: async (doc) => { const me = await api("/v1/me", { schema: meReply }).then((r) => r.id).catch(() => null); if (me) claimComments(doc, me); } }, {});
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

  window.setInterval(() => { if (document.visibilityState === "visible" && (c.panel === "comments" || c.shareOpen)) void loadReviews(); }, 30_000);

  // ---------- History (section 11) ----------

  async function loadVersions() {
    try {
      c.versions = (await api(`/v1/projects/${project}/versions`, { project, schema: versionsReply })).versions;
      h.changed();
    } catch { /* keeps the last list */ }
  }

  /** Save Version…: the project as it is, under a name (the api marks it as it is now). */
  async function saveVersion() {
    const name = await askText({ title: "Save Version", label: "Version name", ok: "Save" });
    if (!name) return;
    sync.doc.commit();
    try {
      await api(`/v1/projects/${project}/versions`, { method: "POST", body: { name, kind: "named" }, project });
      h.toast(`Saved version \u201c${name}\u201d.`);
    } catch (e) { console.warn(e); h.toast("Couldn't save the version."); }
    await loadVersions();
  }

  /** Rename… on a version card: an auto version that gets a name is kept for good, like a named one. */
  async function renameVersion(id: string) {
    const v = c.versions.find((x) => x.id === id);
    if (!v) return;
    const name = await askText({ title: "Rename Version", label: "Version name", value: v.name ?? "", ok: "Rename" });
    if (!name?.trim()) return;
    try {
      await api(`/v1/projects/${project}/versions/${id}`, { method: "PATCH", body: { name: name.trim() }, project });
      h.toast(`Renamed to \u201c${name.trim()}\u201d.`);
    } catch (e) { console.warn(e); h.toast("Couldn't rename the version. Check your connection and try again."); }
    await loadVersions();
  }

  /** Delete Version…: one saved by mistake. One a review was sent from stays (the api says so). */
  async function deleteVersion(id: string) {
    const v = c.versions.find((x) => x.id === id);
    if (!v) return;
    const label = v.name ? `\u201c${v.name}\u201d` : `the version from ${whenAt(v.at)}`;
    if (!(await askConfirm({ title: "Delete Version?", message: `Delete ${label} for everyone in the project? This can't be undone. The project itself doesn't change.`, ok: "Delete", danger: true }))) return;
    try {
      await api(`/v1/projects/${project}/versions/${id}`, { method: "DELETE", project });
      h.toast(`Deleted ${label}.`);
    } catch (e) {
      h.toast(e instanceof ApiError && e.status === 409 ? "A review was sent from this version, so it stays: reviewers listen to it." : "Couldn't delete the version. Check your connection and try again.");
    }
    await loadVersions();
  }

  // ---------- Viewer banner ----------

  const roleCheck = window.setInterval(() => {
    if (sync.role() < 0) return;
    clearInterval(roleCheck);
    if (sync.role() === 3) { c.banner = { kind: "viewer", text: "" }; h.changed(); }
  }, 300);

  if (!signed && !cameByLink()) {
    setTimeout(() => { if (sync.role() < 0) { c.banner = { kind: "signin", text: "" }; h.changed(); } }, 4000);
  }

  return c;
}

const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

function newId(): string {
  const b = crypto.getRandomValues(new Uint8Array(12));
  return btoa(String.fromCharCode(...b)).replace(/\+/g, "-").replace(/\//g, "_");
}
