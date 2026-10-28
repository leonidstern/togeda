// Accounts, sharing, comments and versions in the arrangement view
// (product-ux.md sections 3, 10 and 11; collab-data.md CD-18, CD-19, CD-69
// to CD-74). Kept apart from main.ts, which only hands over a few hooks.
// This is the state and the actions; ./ui/Collab.tsx draws them.
//
// - Toolbar: Share, Comments and History; a banner for signed-out visitors.
// - Comments live in the separate comments doc on its own socket (CD-7).
//   Press C (or the + in the panel), then click a clip or a spot. Pins sit
//   on the ruler, with a dot on the track. Threads: replies, edit and
//   delete own, resolve (commenters only their own; CD-90 on the relay).
// - History lists versions; Preview opens one read-only in place
//   (?version=); Restore commits the difference as one undoable commit.
// - Reviews (people with "Can review", services/api/src/reviews.rs): their
//   comments live with the review, not in the comments doc. The team sees
//   them in the same panel (the Reviewers tab), pinned at their time in the
//   mix that was sent; a reply or Resolve goes back to the reviewer. On a
//   reviewer's own page (h.review) the panel shows that review's comments
//   only, and Approve / Request Changes.

import { isContainer, LoroDoc, LoroMap, LoroTree, type Container } from "loro-crdt/web";
import { api, ApiError, devUser, projectUrl, signedIn, type ProjectInfo } from "../account";
import { projectInfoReply, reviewsReply, versionsReply } from "../replies";
import { decide, loadReview, postComment, type ReviewView } from "../review/data";
import type * as z from "zod/mini";
import * as peer from "./peer";
import { openProject, type SyncClient } from "../sync/client";
import { askConfirm, askText } from "../ui/ask";
import { signal } from "../ui/store";
import { onBeforeReload } from "../update";
import type { Row, View } from "./canvas";
import { Model } from "./model";
import { keyLabel } from "./keys";

export type Anchor = { k: "clip"; clip: string; dt: number } | { k: "time"; s: number; e: number | null; track: string | null };
export type Reply = { id: string; author: string; at: number; body: string; deleted: unknown };
export type Thread = {
  id: string; author: string; at: number; body: string; anchor: Anchor; resolved: { by: string; at: number } | null;
  editedAt: number | null; deleted: unknown; replies: Reply[];
  /** A reviewer's comment (or one on a reviewer's page): which review, by its number. */
  review?: { id: string; n: number; comment: string };
};
export type TeamReview = z.output<typeof reviewsReply>["reviews"][number];
export type Version = { id: string; kind: "auto" | "named" | "restore"; name: string | null; note: string | null; summary: string; at: number; authors: string[] };
type HitInfo = { tick: number; trackId: string | null; clipId: string | null } | null;
export type Banner = { kind: "signin" | "noaccess" | "viewer" | "preview" | "review"; text: string };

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
  reveal: (tick: number) => void;
  fmtPos: (tick: number) => string;
  /** Panels re-render. */
  changed: () => void;
  toast: (text: string) => void;
  /** A reviewer's link: the review, and the token that is who they are. */
  review?: { token: string; data: ReviewView } | null;
};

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
  let cmap: LoroMap | null = null;

  const c = {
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
    openThread: null as string | null,
    editing: null as string | null,
    filter: "open" as "open" | "resolved" | "mine" | "reviewers",
    /** The team's reviews, newest first (Share window, approvals, the Reviewers tab). */
    reviews: [] as TeamReview[],
    /** On a reviewer's page: their review. */
    reviewer: h.review?.data ?? null,
    versions: [] as Version[],
    namedOnly: false,
    view,
    lastView: () => lastView,
    rows: h.rows,
    fmtPos: h.fmtPos,

    nameOf: (id: string) => {
      const n = names.get(id);
      if (n) return n;
      if (id === c.info?.me) return "You";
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
    canEditProject: () => sync.canEdit(),
    canRestore: () => !!c.info && (c.info.role === "owner" || c.info.role === "editor"),
    previewUrl: (id: string) => projectUrl(project, { version: id }),
    currentUrl: () => projectUrl(project),
    restorePreviewUrl: () => projectUrl(project, { restore: h.version ?? "" }),

    threads(): Thread[] {
      const out: Thread[] = reviewThreads();
      if (!cmap) return out.sort((a, b) => c.tickOf(a.anchor) - c.tickOf(b.anchor) || a.at - b.at);
      for (const id of cmap.keys()) {
        const m = cmap.get(id);
        if (!(m instanceof LoroMap)) continue;
        const v = peer.valid(peer.thread, m.toJSON(), `comment ${id}`);
        if (!v || v.deleted) continue;
        const replies: Reply[] = Object.entries(v.replies ?? {}).flatMap(([rid, raw]) => {
          const r = peer.valid(peer.reply, raw, `reply ${rid}`);
          return r && !r.deleted ? [{ ...r, id: rid, deleted: r.deleted }] : [];
        }).sort((a, b) => a.at - b.at);
        out.push({ ...v, id, resolved: v.resolved ?? null, editedAt: v.editedAt ?? null, deleted: v.deleted, replies });
      }
      return out.sort((a, b) => c.tickOf(a.anchor) - c.tickOf(b.anchor) || a.at - b.at);
    },
    /** Clip anchors follow the clip; a deleted clip keeps its last span (CD-19). */
    tickOf(a: Anchor): number {
      if (a.k === "time") return a.s;
      const span = peer.or(peer.span, model.clip(a.clip)?.get("span"), undefined);
      return (span?.s ?? 0) + a.dt;
    },
    trackOf(a: Anchor): string | null {
      if (a.k === "time") return a.track;
      return peer.or(peer.span, model.clip(a.clip)?.get("span"), undefined)?.t ?? null;
    },
    trackName(id: string | null): string {
      if (!id) return "";
      const t = model.tracks().find((x) => x.id === id);
      return t ? ` · ${t.name}` : "";
    },
    clipGone: (a: Anchor) => a.k === "clip" && (!model.clip(a.clip) || Boolean(model.clip(a.clip)!.get("deleted"))),

    togglePanel(p: "comments" | "history") {
      c.panel = c.panel === p ? null : p;
      if (c.panel === "history") void loadVersions();
      if (c.panel === "comments") void loadReviews();
      h.changed();
    },
    closePanel() { c.panel = null; h.changed(); },
    openShare(tab?: "people" | "review") { c.shareOpen = true; if (tab) c.shareTab = tab; void loadReviews(); h.changed(); },
    setShareTab(t: "people" | "review") { c.shareTab = t; h.changed(); },
    setReviewJob(j: { text: string; done: number; cancel: () => void } | null) { c.reviewJob = j; h.changed(); },
    setReviewSent(s: { id: string; ids: string[] } | null) { c.reviewSent = s; h.changed(); },
    setShareOpen(open: boolean) { c.shareOpen = open; h.changed(); },
    setSignInOpen(open: boolean) { c.signInOpen = open; h.changed(); },
    setFilter(f: "open" | "resolved" | "mine" | "reviewers") { c.filter = f; h.changed(); },
    reloadReviews: () => loadReviews(),
    /** Turns one reviewer's link off or on again. */
    async setReviewerOff(id: string, off: boolean) {
      await api(`/v1/projects/${project}/reviewers/${id}`, { method: "PATCH", body: { off }, project });
      await loadReviews();
    },
    setNamedOnly(on: boolean) { c.namedOnly = on; h.changed(); },
    setEditing(key: string | null) { c.editing = key; h.changed(); },
    cancelDraft() { c.draft = null; h.changed(); },
    reloadInfo: () => void loadInfo(),

    setCommentMode(on: boolean) {
      c.commentMode = on && c.canComment();
      h.canvasEl.style.cursor = c.commentMode ? "crosshair" : "";
      h.changed();
    },
    /** A comment at this tick on the timeline (a reviewer's right-click). */
    commentAt(tick: number) {
      if (!c.canComment()) return;
      c.draft = { k: "time", s: Math.round(tick), e: null, track: mixTrack() };
      c.openThread = null; c.panel = "comments"; c.filter = "open";
      h.changed();
    },
    /** Opens a pin's thread in the panel (PUX-131). */
    showThread(id: string) {
      c.openThread = id;
      c.filter = c.threads().find((t) => t.id === id)?.resolved ? "resolved" : "open";
      c.panel = "comments";
      h.changed();
    },
    /** Click on a thread card: open or close it; view and playhead go to the comment (PUX-133). */
    toggleThread(id: string) {
      c.openThread = c.openThread === id ? null : id;
      const t = c.threads().find((x) => x.id === c.openThread);
      if (t) h.reveal(c.tickOf(t.anchor));
      h.changed();
    },
    post(body: string) {
      if (c.reviewer && c.draft && body.trim()) { void reviewerPost(c.draft, body.trim()); return; }
      if (!c.draft || !body.trim() || !comments || !cmap) return;
      const id = newId();
      const m = cmap.setContainer(id, new LoroMap());
      m.set("author", c.myId());
      m.set("at", Date.now());
      m.set("body", body.trim().slice(0, 4000));
      m.set("mentions", []);
      m.set("anchor", c.draft);
      m.set("resolved", null);
      m.set("editedAt", null);
      m.set("deleted", null);
      m.setContainer("replies", new LoroMap());
      comments.doc.commit();
      c.openThread = id;
      c.draft = null;
      h.changed();
    },
    resolve(id: string) {
      if (id.startsWith("rv:")) { void reviewDone(id); return; }
      const m = thread(id);
      if (!m) return;
      m.set("resolved", m.get("resolved") ? null : { by: c.myId(), at: Date.now() });
      comments!.doc.commit();
    },
    reply(id: string, body: string) {
      if (id.startsWith("rv:") && body.trim()) { void reviewReply(id, body.trim()); return; }
      const m = thread(id);
      if (!body.trim() || !m) return;
      const replies = m.get("replies");
      if (!(replies instanceof LoroMap)) return;
      replies.set(newId(), { author: c.myId(), at: Date.now(), body: body.trim().slice(0, 4000), mentions: [], deleted: null });
      comments!.doc.commit();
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
        else { m.set("body", text); m.set("editedAt", Date.now()); }
      } else {
        const replies = m.get("replies");
        if (replies instanceof LoroMap) {
          const r = replies.get(id) as Record<string, unknown> | undefined;
          if (r) replies.set(id, body === null ? { ...r, deleted: { by: c.myId(), at: Date.now() } } : { ...r, body: text });
        }
      }
      comments!.doc.commit();
      c.editing = null;
      h.changed();
    },
    /** A reviewer's Approve or Request Changes (Request Changes needs a comment of theirs first). */
    async decide(d: "approved" | "changes"): Promise<boolean> {
      const r = c.reviewer;
      if (!r || !h.review) return false;
      if (d === "changes" && !r.comments.some((x) => x.reviewer === r.me.id)) {
        h.toast("Add a comment that says what to change first: press C, then click the mix where it should change.");
        return false;
      }
      try { await decide(h.review.token, d); await refreshReview(); return true; } catch { h.toast("Couldn't send that. Check your connection and try again."); return false; }
    },
    saveVersion: () => void saveVersion(),
    restore: (id: string) => void restore(id),

    /** Called every frame with the canvas view; pins follow scroll and zoom. */
    frame(v: View) {
      if (lastView && v.scrollTick === lastView.scrollTick && v.pxPerTick === lastView.pxPerTick && v.scrollY === lastView.scrollY && v.width === lastView.width) return;
      lastView = { ...v };
      view.bump();
    },
  };

  // ---------- Placing a comment (PUX-130) ----------

  function placeComments() {

    h.canvasEl.addEventListener("pointerdown", (ev) => {
      if (!c.commentMode) return;
      ev.stopImmediatePropagation();
      ev.preventDefault();
      const r = h.canvasEl.getBoundingClientRect();
      const at = h.hit(ev.clientX - r.left, ev.clientY - r.top);
      c.setCommentMode(false);
      if (!at) return;
      const clipSpan = at.clipId ? peer.or(peer.span, model.clip(at.clipId)?.get("span"), undefined) : undefined;
      // A reviewer's comment is at a time in the mix: reviews keep times, not clips.
      c.draft = clipSpan && at.clipId && !c.reviewer
        ? { k: "clip", clip: at.clipId, dt: Math.max(0, Math.round(at.tick - clipSpan.s)) }
        : { k: "time", s: Math.max(0, Math.round(at.tick)), e: null, track: c.reviewer ? mixTrack() : at.trackId };
      c.openThread = null;
      c.panel = "comments";
      c.filter = "open";
      h.changed();
    }, { capture: true });

    addEventListener("keydown", (ev) => {
      const t = ev.target as HTMLElement;
      if (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT" || t.closest("[role=dialog]")) return;
      if (ev.altKey && ev.code === "KeyH" && !c.reviewer) { ev.preventDefault(); c.togglePanel("history"); return; }
      if (!ev.metaKey && !ev.ctrlKey && !ev.altKey && ev.key.toLowerCase() === "c" && c.canComment()) { ev.preventDefault(); c.setCommentMode(!c.commentMode); return; }
      if (ev.key === "Escape" && c.commentMode) c.setCommentMode(false);
    });
  }

  // ---------- Reviews ----------

  const secToTick = (sec: number) => model.framesToTicks(sec * model.rate());
  const tickToSec = (tick: number) => model.ticksToFrames(tick) / model.rate();
  /** The reviewer page's one track, where its pins' dots go. */
  const mixTrack = () => (c.reviewer ? model.tracks()[0]?.id ?? null : null);

  function reviewThreads(): Thread[] {
    type Row = { id: string; parent: string | null; reviewer: string | null; at: number | null; until: number | null; body: string; done: boolean; created: number; who: string };
    const make = (review: { id: string; n: number }, list: Row[]): Thread[] => list.filter((x) => !x.parent).map((x) => ({
      id: `rv:${x.id}`, author: x.who, at: x.created * 1000, body: x.body,
      anchor: { k: "time", s: Math.round(secToTick(x.at ?? 0)), e: x.until !== null ? Math.round(secToTick(x.until)) : null, track: mixTrack() },
      resolved: x.done ? { by: "", at: 0 } : null, editedAt: null, deleted: null,
      replies: list.filter((y) => y.parent === x.id).map((y) => ({ id: y.id, author: y.who, at: y.created * 1000, body: y.body, deleted: null })),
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
      else c.reviewer = r;
      h.changed();
    } catch { /* the next poll tries again */ }
  }

  async function reviewerPost(a: Anchor, body: string) {
    const s = c.tickOf(a), e = a.k === "time" ? a.e : null;
    try {
      await postComment(h.review!.token, { at: Math.max(0, tickToSec(s)), until: e !== null && e > s ? tickToSec(e) : null, body: body.slice(0, 4000) });
      c.draft = null;
      await refreshReview();
    } catch { h.toast("Couldn't send the comment. Check your connection and try again."); }
  }

  async function reviewReply(id: string, body: string) {
    const t = c.threads().find((x) => x.id === id);
    if (!t?.review) return;
    try {
      if (h.review) { await postComment(h.review.token, { at: null, body, parent: t.review.comment }); await refreshReview(); }
      else { await api(`/v1/projects/${project}/reviews/${t.review.id}/comments`, { method: "POST", body: { parent: t.review.comment, body }, project }); await loadReviews(); }
    } catch { h.toast("Couldn't send the reply. Check your connection and try again."); }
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

  // ---------- Project info, title, sign-in banner ----------

  async function loadInfo() {
    infoAt = Date.now();
    try {
      c.info = await api(`/v1/projects/${project}`, { project, schema: projectInfoReply });
      for (const p of c.info.people) names.set(p.id, p.name);
      document.title = `${c.info.name} · Togeda`;
    } catch (e) {
      if (e instanceof ApiError && (e.status === 401 || e.status === 403)) c.banner = { kind: e.status === 401 ? "signin" : "noaccess", text: "" };
    }
    h.changed();
  }

  // ---------- A reviewer's page ----------

  if (h.review) {
    const r = h.review.data;
    if (r.newer) c.banner = { kind: "review", text: `A newer version is here: v${r.newer.n}${r.newer.label ? ` · ${r.newer.label}` : ""}.` };
    placeComments();
    setInterval(() => { if (document.visibilityState === "visible") void refreshReview(); }, 20_000);
    c.panel = "comments";
    h.changed();
    return c;
  }

  // ---------- Version preview mode ----------

  if (h.version) {
    await loadInfo();
    let label = "";
    try {
      const list = (await api(`/v1/projects/${project}/versions`, { project, schema: versionsReply })).versions;
      const v = list.find((x) => x.id === h.version);
      if (v) label = `Viewing ${v.name ? `“${v.name}”, ` : ""}${new Date(v.at).toLocaleString()}.`;
    } catch { /* label stays empty */ }
    c.banner = { kind: "preview", text: label || "Viewing an earlier version." };
    h.changed();
    return c;
  }

  void loadInfo().then(loadReviews);

  // ---------- Comments doc (CD-18) ----------

  comments = await openProject<{ colorIdx: number }>({ project, relayUrl: h.relayUrl, devUser: devUser(), doc: "comments" }, {});
  cmap = comments.doc.getMap("comments");
  comments.onChange(() => h.changed());
  onBeforeReload(() => comments!.flush());
  comments.connect();
  sync.onChange((w) => { if (w.presence) watchRestores(); });

  placeComments();
  setInterval(() => { if (document.visibilityState === "visible" && (c.panel === "comments" || c.shareOpen)) void loadReviews(); }, 30_000);

  // ---------- History (section 11) ----------

  async function loadVersions() {
    try {
      c.versions = (await api(`/v1/projects/${project}/versions`, { project, schema: versionsReply })).versions;
    } catch { c.versions = []; }
    h.changed();
  }

  async function saveVersion() {
    const name = await askText({ title: "Save Version", label: "Version name", ok: "Save" });
    if (!name) return;
    await settle();
    try {
      await api(`/v1/projects/${project}/versions`, { method: "POST", body: { name, kind: "named" }, project });
      h.toast(`Saved version “${name}”.`);
    } catch (e) { console.warn(e); h.toast("Couldn't save the version. Check your connection and try again."); }
    await loadVersions();
  }

  /** Waits until every local edit is durable on the server. */
  async function settle(ms = 8000) {
    const end = performance.now() + ms;
    while (sync.unacked() > 0 && performance.now() < end) await new Promise((r) => setTimeout(r, 100));
  }

  // ---------- Restore (CD-72, PUX-143) ----------

  async function restore(id: string) {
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
      const bytes = new Uint8Array(await api(`/v1/projects/${project}/versions/${id}/snapshot`, { project, raw: true }));
      const target = new LoroDoc();
      target.import(bytes);
      applyState(sync.doc, target, c.nameOf(c.myId()));
      sync.doc.setNextCommitMessage(`restore ${id}`);
      sync.doc.commit();
      await settle();
      await api(`/v1/projects/${project}/versions`, { method: "POST", body: { kind: "restore", name: `Restored ${when}` }, project });
      sync.setPresence({ restored: { id, at: v.at, n: Date.now() } });
      h.toast(`Restored the version from ${when}. ${keyLabel("Mod+Z")} undoes it.`);
    } catch (e) {
      console.warn(e);
      h.toast("Couldn't restore the version. Check your connection and try again.");
    } finally {
      await api(`/v1/projects/${project}/restore-lock`, { method: "DELETE", project }).catch(() => {});
      void loadVersions();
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

  const roleCheck = setInterval(() => {
    if (sync.role() < 0) return;
    clearInterval(roleCheck);
    if (sync.role() === 3) { c.banner = { kind: "viewer", text: "" }; h.changed(); }
  }, 300);
  if (!signed && !new URLSearchParams(location.search).get("link")) {
    setTimeout(() => { if (sync.role() < 0) { c.banner = { kind: "signin", text: "" }; h.changed(); } }, 4000);
  }

  return c;
}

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
export function applyState(doc: LoroDoc, target: LoroDoc, by: string) {
  const deleted = { by, at: Date.now() };
  syncMap(doc.getMap("meta"), target.getMap("meta"));
  syncMap(doc.getMap("markers"), target.getMap("markers"));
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
  ttree.roots().forEach((tn, i) => {
    // By the track's kept id: a redone track has a new tree id (Model.node).
    const node = live.node(peer.or(peer.str, tn.data.get("id"), tn.id)) ?? tree.createNode(undefined, i);
    keep.add(node.id);
    syncMap(node.data, tn.data);
    if (node.index() !== i) tree.move(node.id, undefined, i);
  });
  for (const n of tree.roots()) {
    if (!keep.has(n.id) && n.data.get("kind") !== "master" && !n.data.get("deleted")) n.data.set("deleted", deleted);
  }
}
