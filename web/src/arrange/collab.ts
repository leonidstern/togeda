// Accounts, sharing, comments and versions in the arrangement view
// (product-ux.md sections 3, 10 and 11; collab-data.md CD-18, CD-19, CD-69
// to CD-74). Kept apart from main.ts, which only hands over a few hooks.
//
// - Toolbar: Share, Comments and History; a banner for signed-out visitors.
// - Comments live in the separate comments doc on its own socket (CD-7).
//   Press C (or the + in the panel), then click a clip or a spot. Pins sit
//   on the ruler, with a dot on the track. Threads: replies, edit and
//   delete own, resolve (commenters only their own; CD-90 on the relay).
// - History lists versions; Preview opens one read-only in place
//   (?version=); Restore commits the difference as one undoable commit.

import { isContainer, LoroDoc, LoroMap, LoroTree, type Container, type TreeID } from "loro-crdt/web";
import { ago, api, ApiError, devUser, esc, homeUrl, projectUrl, signedIn, signInWithEmail, signInWithGoogle, type ProjectInfo } from "../account";
import { openShareDialog, personColor } from "../share";
import { openProject, type SyncClient } from "../sync/client";
import { RULER_H, type Row, type View } from "./canvas";
import { Model } from "./model";
import "../ui.css";
import "./collab.css";

type Anchor = { k: "clip"; clip: string; dt: number } | { k: "time"; s: number; e: number | null; track: string | null };
type Reply = { id: string; author: string; at: number; body: string; deleted: unknown };
type Thread = {
  id: string; author: string; at: number; body: string; anchor: Anchor; resolved: { by: string; at: number } | null;
  editedAt: number | null; deleted: unknown; replies: Reply[];
};
type Version = { id: string; kind: "auto" | "named" | "restore"; name: string | null; note: string | null; summary: string; at: number; authors: string[] };
type HitInfo = { tick: number; trackId: string | null; clipId: string | null } | null;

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
  timeline: HTMLElement;
  rows: () => Row[];
  hit: (x: number, y: number) => HitInfo;
  reveal: (tick: number) => void;
  fmtPos: (tick: number) => string;
  invalidate: () => void;
};

const $ = <T extends HTMLElement = HTMLElement>(s: string) => document.querySelector(s) as T;

export async function mountCollab(h: CollabHooks) {
  const { project, sync, model } = h;
  const signed = await signedIn();
  let info: ProjectInfo | null = null;
  const names = new Map<string, string>();
  let panel: "comments" | "history" | null = null;
  let commentMode = false;
  let draft: Anchor | null = null;
  let openThread: string | null = null;
  let editing: string | null = null;
  let filter: "open" | "resolved" | "mine" = "open";
  let versions: Version[] = [];
  let namedOnly = false;
  let toastTimer = 0;
  let lastPanelHtml = "";
  const seenRestores = new Set<string>();

  // ---------- Project info, title, sign-in banner ----------

  async function loadInfo() {
    try {
      info = await api<ProjectInfo>(`/v1/projects/${project}`, { project });
      for (const p of info.people) names.set(p.id, p.name);
      $("#project-name").textContent = info.name;
      document.title = info.name;
    } catch (e) {
      if (e instanceof ApiError && (e.status === 401 || e.status === 403)) banner(e.status === 401 ? "signin" : "noaccess");
    }
  }
  const nameOf = (id: string) => names.get(id) ?? (id === info?.me ? "You" : "Someone");

  function banner(kind: "signin" | "noaccess" | "viewer" | "preview", text = "") {
    $("#collab-banner")?.remove();
    const el = document.createElement("div");
    el.id = "collab-banner";
    if (kind === "preview") {
      el.innerHTML = `<span>${esc(text)}</span><span class="flex"></span>
        ${text && info && (info.role === "owner" || info.role === "editor") ? `<button class="push small primary" data-restore-preview>Restore This Version</button>` : ""}
        <a class="push small" href="${projectUrl(project)}">Back to Current</a>`;
    } else if (kind === "noaccess") {
      el.innerHTML = `<span>You have no access to this project. Ask the owner to share it with you.</span><span class="flex"></span><a class="push small" href="${homeUrl()}">Your Projects</a>`;
    } else if (kind === "viewer") {
      el.innerHTML = `<span>You can view this project.${signed ? "" : " Sign in to comment if the link allows it."}</span><span class="flex"></span>${signed ? "" : `<button class="push small primary" data-signin>Sign In</button>`}`;
    } else {
      el.innerHTML = `<span>Sign in to open this project.</span><span class="flex"></span><button class="push small primary" data-signin>Sign In</button>`;
    }
    document.body.insertBefore(el, $("#middle"));
  }

  function signInSheet() {
    const dlg = document.createElement("dialog");
    dlg.className = "sheet";
    dlg.innerHTML = `<form method="dialog" class="in"><h2>Sign in</h2>
      <button type="button" class="push" data-google>Continue with Google</button>
      <div class="row"><input class="field" type="email" name="email" placeholder="name@example.com" aria-label="Email"><button type="button" class="push primary" data-email>Email Me a Link</button></div>
      <p class="msg" role="status"></p><div class="foot"><button class="push">Cancel</button></div></form>`;
    document.body.append(dlg);
    dlg.addEventListener("close", () => dlg.remove());
    const msg = dlg.querySelector<HTMLElement>(".msg")!;
    dlg.querySelector<HTMLButtonElement>("[data-google]")!.onclick = async () => { const e = await signInWithGoogle(); if (e) msg.textContent = e; };
    dlg.querySelector<HTMLButtonElement>("[data-email]")!.onclick = async () => {
      const email = dlg.querySelector<HTMLInputElement>("[name=email]")!.value.trim();
      const e = await signInWithEmail(email);
      msg.textContent = e ?? `Check ${email} for a sign-in link. It brings you back to this project.`;
    };
    dlg.showModal();
  }

  document.addEventListener("click", (ev) => {
    const t = ev.target as HTMLElement;
    if (t.closest("[data-signin]")) signInSheet();
    if (t.closest("[data-restore-preview]")) location.href = projectUrl(project, `&restore=${h.version}`);
  });

  // ---------- Toolbar ----------

  const mixerBtn = $("#mixer-toggle");
  mixerBtn.insertAdjacentHTML("afterend", `
    <button id="comments-toggle" class="tool" aria-pressed="false" title="Comments (C to add one)">Comments</button>
    <button id="history-toggle" class="tool" aria-pressed="false" title="Version history (Alt+H)">History</button>
    <button id="share" class="push primary">Share</button>`);
  $("#middle").insertAdjacentHTML("beforeend", `<aside id="panel" hidden></aside>`);
  h.timeline.insertAdjacentHTML("beforeend", `<div id="pins"></div><div id="comment-hint" hidden>Click a clip or a spot on the timeline to comment. Esc cancels.</div>`);
  $("#share").onclick = () => void openShareDialog(project, () => void loadInfo());
  $("#comments-toggle").onclick = () => togglePanel("comments");
  $("#history-toggle").onclick = () => togglePanel("history");

  function togglePanel(p: "comments" | "history") {
    panel = panel === p ? null : p;
    if (panel === "history") void loadVersions();
    renderPanel();
    dispatchEvent(new Event("resize"));
  }

  // ---------- Version preview mode ----------

  if (h.version) {
    $("#share").hidden = true;
    $("#comments-toggle").hidden = true;
    await loadInfo();
    let label = "";
    try {
      const list = (await api<{ versions: Version[] }>(`/v1/projects/${project}/versions`, { project })).versions;
      const v = list.find((x) => x.id === h.version);
      if (v) label = `Viewing ${v.name ? `“${v.name}”, ` : ""}${new Date(v.at).toLocaleString()}.`;
    } catch { /* label stays empty */ }
    banner("preview", label || "Viewing an earlier version.");
    return { frame: () => {} };
  }

  void loadInfo();

  // ---------- Comments doc (CD-18) ----------

  const comments = await openProject<{ colorIdx: number }>({ project, relayUrl: h.relayUrl, devUser: devUser(), doc: "comments" }, {});
  const cmap = comments.doc.getMap("comments");
  comments.onChange(() => { renderPins(); if (panel === "comments") renderPanel(); });
  comments.connect();
  sync.onChange(() => { renderPins(); watchRestores(); if (panel === "comments") renderPanel(); });
  const canComment = () => comments.role() >= 0 && comments.role() <= 2;
  const canEditProject = () => sync.canEdit();
  const myId = () => info?.me ?? "";

  function threads(): Thread[] {
    const out: Thread[] = [];
    for (const id of cmap.keys()) {
      const c = cmap.get(id);
      if (!(c instanceof LoroMap)) continue;
      const v = c.toJSON() as Omit<Thread, "id" | "replies"> & { replies?: Record<string, Omit<Reply, "id">> };
      if (!v.anchor || v.deleted) continue;
      const replies = Object.entries(v.replies ?? {}).map(([rid, r]) => ({ id: rid, ...r })).filter((r) => !r.deleted).sort((a, b) => a.at - b.at);
      out.push({ ...v, id, replies });
    }
    return out.sort((a, b) => tickOf(a.anchor) - tickOf(b.anchor) || a.at - b.at);
  }

  /** Clip anchors follow the clip; a deleted clip keeps its last span (CD-19). */
  function tickOf(a: Anchor): number {
    if (a.k === "time") return a.s;
    const span = model.clip(a.clip)?.get("span") as { s: number } | undefined;
    return (span?.s ?? 0) + a.dt;
  }
  function trackOf(a: Anchor): string | null {
    if (a.k === "time") return a.track;
    return (model.clip(a.clip)?.get("span") as { t: string } | undefined)?.t ?? null;
  }
  const clipGone = (a: Anchor) => a.k === "clip" && (!model.clip(a.clip) || Boolean(model.clip(a.clip)!.get("deleted")));

  function addComment(anchor: Anchor, body: string) {
    const id = newId();
    const c = cmap.setContainer(id, new LoroMap());
    c.set("author", myId());
    c.set("at", Date.now());
    c.set("body", body.slice(0, 4000));
    c.set("mentions", []);
    c.set("anchor", anchor);
    c.set("resolved", null);
    c.set("editedAt", null);
    c.set("deleted", null);
    c.setContainer("replies", new LoroMap());
    comments.doc.commit();
    openThread = id;
  }
  function thread(id: string): LoroMap | null {
    const c = cmap.get(id);
    return c instanceof LoroMap ? c : null;
  }

  // ---------- Pins on the ruler (PUX-131) ----------

  let lastView: View | null = null;
  function renderPins() {
    const v = lastView;
    const el = $("#pins");
    if (!v || !el) return;
    const rows = h.rows();
    const list = threads().filter((t) => !t.resolved);
    el.innerHTML = list.map((t, i) => {
      const x = (tickOf(t.anchor) - v.scrollTick) * v.pxPerTick;
      if (x < -12 || x > v.width + 12) return "";
      const track = trackOf(t.anchor);
      const row = track ? rows.find((r) => r.kind === "track" && r.trackId === track) : undefined;
      const y = row ? RULER_H + row.y - v.scrollY + 4 : -1;
      const color = personColor(nameOf(t.author));
      const sel = openThread === t.id ? " on" : "";
      return `<button class="pin${sel}" data-thread="${t.id}" style="left:${x}px;--c:${color}" title="${esc(nameOf(t.author))}: ${esc(t.body.slice(0, 80))}">${i + 1}</button>`
        + (y >= RULER_H ? `<span class="pin-dot" style="left:${x}px;top:${y}px;--c:${color}"></span>` : "");
    }).join("");
  }
  $("#pins").addEventListener("click", (ev) => {
    const b = (ev.target as HTMLElement).closest<HTMLElement>("[data-thread]");
    if (!b) return;
    openThread = b.dataset.thread!;
    filter = threads().find((t) => t.id === openThread)?.resolved ? "resolved" : "open";
    panel = "comments";
    renderPanel();
    dispatchEvent(new Event("resize"));
    renderPins();
  });

  // ---------- Placing a comment (PUX-130) ----------

  function setCommentMode(on: boolean) {
    commentMode = on && canComment();
    $("#comment-hint").hidden = !commentMode;
    h.canvasEl.style.cursor = commentMode ? "crosshair" : "";
  }
  h.canvasEl.addEventListener("pointerdown", (ev) => {
    if (!commentMode) return;
    ev.stopImmediatePropagation();
    ev.preventDefault();
    const r = h.canvasEl.getBoundingClientRect();
    const at = h.hit(ev.clientX - r.left, ev.clientY - r.top);
    setCommentMode(false);
    if (!at) return;
    const clipSpan = at.clipId ? (model.clip(at.clipId)?.get("span") as { s: number } | undefined) : undefined;
    draft = clipSpan && at.clipId
      ? { k: "clip", clip: at.clipId, dt: Math.max(0, Math.round(at.tick - clipSpan.s)) }
      : { k: "time", s: Math.max(0, Math.round(at.tick)), e: null, track: at.trackId };
    openThread = null;
    panel = "comments";
    filter = "open";
    renderPanel();
    dispatchEvent(new Event("resize"));
    $<HTMLTextAreaElement>("#draft-body")?.focus();
  }, { capture: true });

  addEventListener("keydown", (ev) => {
    const t = ev.target as HTMLElement;
    if (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT") return;
    if (ev.altKey && ev.code === "KeyH") { ev.preventDefault(); togglePanel("history"); return; }
    if (!ev.metaKey && !ev.ctrlKey && !ev.altKey && ev.key.toLowerCase() === "c" && canComment()) { ev.preventDefault(); setCommentMode(!commentMode); return; }
    if (ev.key === "Escape" && commentMode) setCommentMode(false);
  });

  // ---------- Panel ----------

  function renderPanel() {
    const el = $("#panel");
    el.hidden = panel === null;
    $("#comments-toggle").setAttribute("aria-pressed", String(panel === "comments"));
    $("#history-toggle").setAttribute("aria-pressed", String(panel === "history"));
    const html = panel === "comments" ? commentsHtml() : panel === "history" ? historyHtml() : "";
    if (html === lastPanelHtml) return;
    lastPanelHtml = html;
    // Keep what is being typed when others' comments arrive.
    const kept = ["draft-body", "reply-body", "edit-body"].map((id) => [id, document.getElementById(id) as HTMLTextAreaElement | null] as const)
      .filter(([, t]) => t?.value).map(([id, t]) => ({ id, value: t!.value, focus: document.activeElement === t, at: t!.selectionStart }));
    el.innerHTML = html;
    for (const k of kept) {
      const t = document.getElementById(k.id) as HTMLTextAreaElement | null;
      if (!t) continue;
      t.value = k.value;
      if (k.focus) { t.focus(); t.setSelectionRange(k.at, k.at); }
    }
  }

  function commentsHtml(): string {
    const all = threads();
    const list = all.filter((t) => filter === "resolved" ? t.resolved : filter === "mine" ? t.author === myId() || t.replies.some((r) => r.author === myId()) : !t.resolved);
    const head = `<div class="ph"><h2>Comments</h2><span class="flex"></span>
      ${canComment() ? `<button class="push small" data-new-comment title="Add a comment (C)">+ Comment</button>` : ""}
      <button class="tool close" data-close aria-label="Close">✕</button></div>
      <div class="seg-sm" role="tablist">${(["open", "resolved", "mine"] as const).map((f) => `<button role="tab" data-cfilter="${f}" aria-selected="${f === filter}">${f === "open" ? "Open" : f === "resolved" ? "Resolved" : "Mine"}</button>`).join("")}</div>`;
    const draftHtml = draft ? `<div class="thread new"><div class="where">${esc(h.fmtPos(tickOf(draft)))}${trackName(trackOf(draft))}</div>
      <textarea class="field" id="draft-body" rows="3" placeholder="Add a comment…" maxlength="4000"></textarea>
      <div class="acts"><button class="push small" data-cancel-draft>Cancel</button><button class="push small primary" data-post>Comment</button></div></div>` : "";
    const note = !canComment() ? `<p class="muted">${signed ? "You can read comments. Ask for comment access to add yours." : "Sign in to add comments."}</p>` : "";
    const body = list.map((t) => threadHtml(t, all.indexOf(t) + 1)).join("") || (draft ? "" : `<p class="muted">${filter === "open" ? "No open comments. Press C, then click the timeline." : "Nothing here."}</p>`);
    return `${head}<div class="pb">${note}${draftHtml}${body}</div>`;
  }

  function trackName(id: string | null): string {
    if (!id) return "";
    const t = model.tracks().find((x) => x.id === id);
    return t ? ` · ${esc(t.name)}` : "";
  }

  function threadHtml(t: Thread, n: number): string {
    const open = openThread === t.id;
    const mine = t.author === myId();
    const canResolve = canEditProject() || (mine && canComment());
    const msg = (id: string, author: string, at: number, body: string, edited: boolean, kind: "c" | "r") => {
      const own = author === myId() && canComment();
      const isEditing = editing === `${kind}:${t.id}:${id}`;
      return `<div class="msg"><span class="avatar" style="background:${personColor(nameOf(author))}">${esc((nameOf(author)[0] ?? "?").toUpperCase())}</span>
        <div class="mb"><div class="mh"><b>${esc(nameOf(author))}</b><small>${ago(at)}${edited ? " · edited" : ""}</small>
          ${own && open && !isEditing ? `<span class="flex"></span><button class="link" data-edit="${kind}:${t.id}:${id}">Edit</button><button class="link" data-delete="${kind}:${t.id}:${id}">Delete</button>` : ""}</div>
          ${isEditing ? `<textarea class="field" id="edit-body" rows="3" maxlength="4000">${esc(body)}</textarea><div class="acts"><button class="push small" data-edit-cancel>Cancel</button><button class="push small primary" data-edit-save="${kind}:${t.id}:${id}">Save</button></div>`
            : `<p>${esc(body).replace(/(^|\s)(@[\w.-]+)/g, "$1<span class=\"mention\">$2</span>")}</p>`}</div></div>`;
    };
    return `<div class="thread${open ? " open" : ""}${t.resolved ? " resolved" : ""}" data-open-thread="${t.id}">
      <div class="where"><span class="num">${n}</span>${esc(h.fmtPos(tickOf(t.anchor)))}${trackName(trackOf(t.anchor))}${clipGone(t.anchor) ? ` · <i>Clip deleted</i>` : ""}
        <span class="flex"></span>${canResolve ? `<button class="link" data-resolve="${t.id}">${t.resolved ? "Reopen" : "Resolve"}</button>` : t.resolved ? `<small>Resolved</small>` : ""}</div>
      ${msg(t.id, t.author, t.at, t.body, Boolean(t.editedAt), "c")}
      ${open ? t.replies.map((r) => msg(r.id, r.author, r.at, r.body, false, "r")).join("") : t.replies.length ? `<div class="more">${t.replies.length} repl${t.replies.length === 1 ? "y" : "ies"}</div>` : ""}
      ${open && canComment() ? `<div class="reply"><textarea class="field" id="reply-body" rows="1" placeholder="Reply…" maxlength="4000"></textarea><button class="push small primary" data-reply="${t.id}">Reply</button></div>` : ""}
    </div>`;
  }

  // ---------- History (section 11) ----------

  async function loadVersions() {
    try {
      versions = (await api<{ versions: Version[] }>(`/v1/projects/${project}/versions`, { project })).versions;
    } catch { versions = []; }
    if (panel === "history") renderPanel();
  }

  function historyHtml(): string {
    const list = versions.filter((v) => !namedOnly || v.kind === "named");
    const head = `<div class="ph"><h2>Version History</h2><span class="flex"></span>
      ${canEditProject() ? `<button class="push small" data-save-version>Save Version…</button>` : ""}
      <button class="tool close" data-close aria-label="Close">✕</button></div>
      <label class="check"><input type="checkbox" data-named ${namedOnly ? "checked" : ""}> Named versions only</label>`;
    const items = list.map((v) => `<div class="version ${v.kind}">
      <div class="vt">${v.kind === "named" ? `<b>${esc(v.name ?? "")}</b>` : v.kind === "restore" ? `<b>${esc(v.name ?? "Restored")}</b>` : `<span>${esc(new Date(v.at).toLocaleString())}</span>`}</div>
      <small>${v.kind === "auto" ? "" : `${esc(new Date(v.at).toLocaleString())} · `}${esc(v.summary)}</small>
      ${v.note ? `<p>${esc(v.note)}</p>` : ""}
      <div class="acts"><a class="push small" href="${projectUrl(project, `&version=${v.id}`)}">Preview</a>
        ${canEditProject() ? `<button class="push small" data-restore="${v.id}">Restore</button>` : ""}</div></div>`).join("");
    return `${head}<div class="pb">${items || `<p class="muted">No versions yet. One is saved 2 minutes after people stop editing.</p>`}</div>`;
  }

  async function saveVersion() {
    const name = prompt("Name this version")?.trim();
    if (!name) return;
    await settle();
    try {
      await api(`/v1/projects/${project}/versions`, { method: "POST", body: { name, kind: "named" }, project });
      toast(`Saved version “${name}”.`);
    } catch (e) { toast(`Could not save the version: ${String(e)}`); }
    await loadVersions();
  }

  /** Waits until every local edit is durable on the server. */
  async function settle(ms = 8000) {
    const end = performance.now() + ms;
    while (sync.unacked() > 0 && performance.now() < end) await new Promise((r) => setTimeout(r, 100));
  }

  // ---------- Restore (CD-72, PUX-143) ----------

  async function restore(id: string) {
    const v = versions.find((x) => x.id === id) ?? (await api<{ versions: Version[] }>(`/v1/projects/${project}/versions`, { project })).versions.find((x) => x.id === id);
    if (!v || !canEditProject()) return;
    const when = new Date(v.at).toLocaleString();
    if (!confirm(`Restore the version from ${when}? Everyone sees the project change. You can undo it.`)) return;
    try {
      await api(`/v1/projects/${project}/restore-lock`, { method: "POST", project });
    } catch (e) {
      if (e instanceof ApiError && e.status === 409) toast(`${String(e.body.by ?? "Someone")} is restoring a version. Try again in a moment.`);
      else toast(`Could not restore: ${String(e)}`);
      return;
    }
    try {
      const bytes = new Uint8Array(await api<ArrayBuffer>(`/v1/projects/${project}/versions/${id}/snapshot`, { project, raw: true }));
      const target = new LoroDoc();
      target.import(bytes);
      applyState(sync.doc, target, nameOf(myId()));
      sync.doc.setNextCommitMessage(`restore ${id}`);
      sync.doc.commit();
      await settle();
      await api(`/v1/projects/${project}/versions`, { method: "POST", body: { kind: "restore", name: `Restored ${when}` }, project });
      sync.setPresence({ restored: { id, at: v.at, n: Date.now() } });
      toast(`Restored the version from ${when}. Press ${navigator.platform.startsWith("Mac") ? "Cmd" : "Ctrl"}+Z to undo.`);
    } catch (e) {
      toast(`Could not restore: ${String(e)}`);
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
      if (Date.now() - r.n < 60_000) toast(`${(p as { user?: string }).user ?? "Someone"} restored the version from ${new Date(r.at).toLocaleString()}.`);
    }
  }
  watchRestores();

  const restoreParam = new URLSearchParams(location.search).get("restore");
  if (restoreParam) {
    history.replaceState(null, "", location.href.replace(/[&?]restore=[^&]*/, ""));
    const wait = () => sync.joined() && info ? restore(restoreParam) : setTimeout(wait, 200);
    wait();
  }

  // ---------- Panel events ----------

  const panelEl = $("#panel");
  panelEl.addEventListener("click", (ev) => {
    const t = ev.target as HTMLElement;
    const d = (sel: string) => t.closest<HTMLElement>(sel);
    if (d("[data-close]")) { panel = null; renderPanel(); dispatchEvent(new Event("resize")); return; }
    if (d("[data-cfilter]")) { filter = d("[data-cfilter]")!.dataset.cfilter as typeof filter; renderPanel(); return; }
    if (d("[data-new-comment]")) { setCommentMode(true); return; }
    if (d("[data-cancel-draft]")) { draft = null; renderPanel(); return; }
    if (d("[data-post]") && draft) {
      const body = $<HTMLTextAreaElement>("#draft-body").value.trim();
      if (!body) return;
      addComment(draft, body);
      draft = null;
      renderPanel();
      renderPins();
      return;
    }
    if (d("[data-resolve]")) {
      const c = thread(d("[data-resolve]")!.dataset.resolve!);
      if (!c) return;
      c.set("resolved", c.get("resolved") ? null : { by: myId(), at: Date.now() });
      comments.doc.commit();
      return;
    }
    if (d("[data-reply]")) {
      const id = d("[data-reply]")!.dataset.reply!;
      const body = $<HTMLTextAreaElement>("#reply-body").value.trim();
      const c = thread(id);
      if (!body || !c) return;
      const replies = c.get("replies");
      if (!(replies instanceof LoroMap)) return;
      replies.set(newId(), { author: myId(), at: Date.now(), body: body.slice(0, 4000), mentions: [], deleted: null });
      comments.doc.commit();
      return;
    }
    if (d("[data-edit]")) { editing = d("[data-edit]")!.dataset.edit!; renderPanel(); $<HTMLTextAreaElement>("#edit-body")?.focus(); return; }
    if (d("[data-edit-cancel]")) { editing = null; renderPanel(); return; }
    if (d("[data-edit-save]") || d("[data-delete]")) {
      const del = Boolean(d("[data-delete]"));
      const [kind, tid, id] = (del ? d("[data-delete]")!.dataset.delete! : d("[data-edit-save]")!.dataset.editSave!).split(":");
      const c = thread(tid);
      if (!c) return;
      if (del && !confirm("Delete this comment?")) return;
      const body = del ? "" : $<HTMLTextAreaElement>("#edit-body").value.trim().slice(0, 4000);
      if (kind === "c") {
        if (del) c.set("deleted", { by: myId(), at: Date.now() });
        else { c.set("body", body); c.set("editedAt", Date.now()); }
      } else {
        const replies = c.get("replies");
        if (replies instanceof LoroMap) {
          const r = replies.get(id) as Record<string, unknown> | undefined;
          if (r) replies.set(id, del ? { ...r, deleted: { by: myId(), at: Date.now() } } : { ...r, body });
        }
      }
      comments.doc.commit();
      editing = null;
      return;
    }
    if (d("[data-save-version]")) { void saveVersion(); return; }
    if (d("[data-restore]")) { void restore(d("[data-restore]")!.dataset.restore!); return; }
    const th = d("[data-open-thread]");
    if (th && !d("button, textarea, a")) {
      openThread = openThread === th.dataset.openThread ? null : th.dataset.openThread!;
      const tt = threads().find((x) => x.id === openThread);
      if (tt) h.reveal(tickOf(tt.anchor)); // PUX-133: view and playhead go to the comment
      renderPanel();
      renderPins();
    }
  });
  panelEl.addEventListener("change", (ev) => {
    if ((ev.target as HTMLElement).closest("[data-named]")) { namedOnly = (ev.target as HTMLInputElement).checked; renderPanel(); }
  });
  panelEl.addEventListener("keydown", (ev) => {
    if (ev.key !== "Enter" || ev.shiftKey || !(ev.metaKey || ev.ctrlKey)) return;
    const t = ev.target as HTMLElement;
    const btn = t.id === "draft-body" ? "[data-post]" : t.id === "reply-body" ? "[data-reply]" : t.id === "edit-body" ? "[data-edit-save]" : null;
    if (btn) { ev.preventDefault(); panelEl.querySelector<HTMLElement>(btn)?.click(); }
  });

  // ---------- Toast ----------

  function toast(text: string) {
    let el = document.getElementById("toast");
    if (!el) { el = document.createElement("div"); el.id = "toast"; el.setAttribute("role", "status"); document.body.append(el); }
    el.textContent = text;
    el.classList.add("show");
    clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => el!.classList.remove("show"), 6000);
  }

  // ---------- Viewer banner ----------

  const roleCheck = setInterval(() => {
    if (sync.role() < 0) return;
    clearInterval(roleCheck);
    if (sync.role() === 3) banner("viewer");
  }, 300);
  if (!signed && !new URLSearchParams(location.search).get("link")) {
    setTimeout(() => { if (sync.role() < 0) banner("signin"); }, 4000);
  }

  return {
    /** Called every frame with the canvas view; pins follow scroll and zoom. */
    frame(v: View) {
      if (lastView && v.scrollTick === lastView.scrollTick && v.pxPerTick === lastView.pxPerTick && v.scrollY === lastView.scrollY && v.width === lastView.width) return;
      lastView = { ...v };
      renderPins();
    },
  };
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
  ttree.roots().forEach((tn, i) => {
    keep.add(tn.id);
    const id = tn.id as TreeID;
    const node = tree.has(id) && !tree.isNodeDeleted(id) ? tree.getNodeByID(id)! : tree.createNode(undefined, i);
    syncMap(node.data, tn.data);
    if (node.index() !== i) tree.move(node.id, undefined, i);
  });
  for (const n of tree.roots()) {
    if (!keep.has(n.id) && n.data.get("kind") !== "master" && !n.data.get("deleted")) n.data.set("deleted", deleted);
  }
}
