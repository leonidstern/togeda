// Banner, comments and history panel, ruler pins and the sign-in sheet
// (product-ux.md sections 3, 10 and 11). State and actions: ../collab.ts.

import { useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { Button } from "react-aria-components";
import { ago, homeUrl, signInWithGoogle } from "../../account";
import { personColor } from "../../palette";
import { ShareDialog } from "../../ShareDialog";
import { useSignal } from "../../ui/store";
import { Icon } from "../../ui/Icon";
import { Avatar, Checkbox, cx, fieldClass, menuItem, menuPop, Push, pushClass, Seg, segItemSm, segOn, Select, Sheet, sheetBody, sheetH2, Tip, Tool } from "../../ui/kit";
import { RULER_H } from "../canvas";
import { FrameStill } from "./PicturePins";
import { pinShift, type ChatEntry, type Collab, type Reply, type Spot, type Thread } from "../collab";
import { whenAt } from "../browser";
import { COMMENT_NEXT, COMMENT_PREV, keyLabel } from "../keys";
import { commentKey } from "../keySet";
import { lifted, useApp } from "./ctx";
import { notesBeforeAll, revertAgentEdits, withoutEdit } from "./agentRevert";
import { editPlaces, keepEdits, noteDecision, type AgentEdit } from "../agentEdits";
import { sayEdit } from "../agentSay";
import { albumMix, albumMixChanged, setAlbumMix } from "../../albumMix";
import { ButtonMenu } from "./ContextMenu";
import { leaveVoice, RecordButton, TakeBar, useRecorder, VoiceNote } from "./VoiceNote";
import { spoken, type Take } from "../voice";
import { newerUrl } from "../../review/data";
import { isLocalProject } from "../../localProjects";
import { agentAsked, agentFailed, agentWorking, askAgent, canAskAgent, stopAgent } from "../agentAsk";

const small = "text-text2 text-xs";
const linkBtn = "border-0 bg-transparent text-accent px-0.5 text-xs";
// Comment boxes grow with their text up to about eight lines (N8), so they
// need no resize corner, and a scroll bar only past that (Leo 2026-10-27: a
// one-line Reply box showed both). fieldClass's fixed h-ctl is left out.
const textarea = cx(fieldClass.replace("h-ctl ", ""), "w-full min-h-ctl resize-none overflow-y-hidden px-2 py-1.5 leading-[1.35] max-h-[11.5em]");
/** Grows the box to its text (an inline height). */
const grow = (el: HTMLTextAreaElement) => {
  el.style.height = "auto";
  el.style.height = `${Math.min(el.scrollHeight + 2, 180)}px`;
  el.style.overflowY = el.scrollHeight + 2 > 180 ? "auto" : "hidden";
};

export function CollabBanner() {
  const { ui, collab } = useApp();
  useSignal(ui);
  const c = collab();
  const b = c?.banner;
  if (!c || !b) return null;
  const signIn = <Push small primary data-signin onPress={() => c.setSignInOpen(true)}>Sign In</Push>;
  return (
    <div id="collab-banner" className="flex-none flex items-center gap-2.5 px-3 py-1.5 bg-seg border-b border-line text-sm">
      {b.kind === "preview" && <>
        <span>{b.text}</span><span className="flex-1" />
        {b.text && c.canRestore() && <Push small data-bring-back-preview onPress={() => { location.href = c.bringBackUrl(); }}>Bring Back Tracks…</Push>}
        {b.text && c.canRestore() && <Push small primary data-restore-preview onPress={() => { location.href = c.restorePreviewUrl(); }}>Restore This Version</Push>}
        <a className={cx(pushClass({ small: true }), "no-underline inline-flex items-center")} href={c.currentUrl()}>Back to Current</a>
      </>}
      {b.kind === "noaccess" && <>
        <span>You don't have access to this project. Ask the owner to share it with you.</span><span className="flex-1" />
        <a className={cx(pushClass({ small: true }), "no-underline inline-flex items-center")} href={homeUrl()}>Projects</a>
      </>}
      {b.kind === "viewer" && <>
        <span>You can view this project.{c.signed ? "" : " Sign in to comment if the link allows it."}</span><span className="flex-1" />
        {!c.signed && signIn}
      </>}
      {b.kind === "signin" && <><span>Sign in to open this project.</span><span className="flex-1" />{signIn}</>}
      {b.kind === "retry" && <span id="retry-banner">Can't reach Togeda, retrying. Your changes are kept in this browser.</span>}
      {b.kind === "review" && <>
        <span id="review-banner">{b.text}</span><span className="flex-1" />
        {c.reviewer?.newer && <a className={cx(pushClass({ small: true, primary: true }), "no-underline inline-flex items-center")} href={newerUrl(c.reviewer) ?? ""}>Open v{c.reviewer.newer.n}</a>}
      </>}
    </div>
  );
}

export function CollabSheets({ project }: { project: string }) {
  const { ui, collab, model, act, picture } = useApp();
  useSignal(ui);
  useSignal(albumMixChanged);
  const mix = albumMix();
  const c = collab();
  if (!c) return null;
  // A song only on this computer sends only the mix for review, never the picture (cloud upload pick 2).
  const here = isLocalProject(project);
  return (
    <>
      <ShareDialog project={project} isOpen={c.shareOpen} onOpenChange={c.setShareOpen} onChange={c.reloadInfo} initial={c.info} card={act.shareCard} copyOnline={act.copyOnline} stopSharing={act.stopSharing}
        review={c.canEditProject() ? { reviews: c.reviews, hasPicture: !here && !!model.videoCopy(), pictureUnshared: !here && !!model.video() && !model.videoCopy(),
          sharePicture: () => picture.edit.openShare(), tab: c.shareTab, setTab: c.setShareTab, job: c.reviewJob, sent: c.reviewSent,
          clearSent: () => c.setReviewSent(null), send: act.sendReview, loadCover: act.reviewCover, setOff: c.setReviewerOff,
          albums: (lifted.albums?.() ?? []).filter((a) => a.songs.some((x) => x.id === project)).map((a) => ({ id: a.id, name: a.name, count: a.songs.length })),
          openAlbum: (id) => lifted.openAlbum?.(id),
          forAlbum: mix?.project === project ? { id: mix.album, name: mix.name } : null, endAlbum: () => setAlbumMix(null) } : undefined} />
      <SignInSheet c={c} />
    </>
  );
}

function SignInSheet({ c }: { c: Collab }) {
  const [msg, setMsg] = useState("");
  return (
    <Sheet isOpen={c.signInOpen} onOpenChange={c.setSignInOpen} label="Sign In" className="w-[min(480px,calc(100vw-32px))]">
      <div className={sheetBody}>
        <h2 className={sheetH2}>Sign In</h2>
        <Push data-google onPress={async () => { const e = await signInWithGoogle(); if (e) setMsg(e); }}>Continue with Google</Push>
        <p className="msg my-3 text-sm min-h-4 text-text2" role="status">{msg}</p>
        <div className="foot flex gap-2 justify-end items-center"><Push slot="close">Cancel</Push></div>
      </div>
    </Sheet>
  );
}

/** New Comment…: a box at the panel's foot that says where the comment goes (Leo 2026-10-28). */
function NewComment({ c, spots }: { c: Collab; spots: Spot[] }) {
  const app = useApp(), { keySet } = app;
  // Ask Agent… from a right-click (rec 1): in the Togeda app the agent starts on it; elsewhere it's a comment to
  // @Claude, which an agent at work reads (`togeda comments --for Claude`).
  const asksHere = canAskAgent() && !c.reviewer && app.canEdit();
  const [body, setBody] = useState(c.asking && !asksHere ? "@Claude " : "");
  const rec = useRecorder("new", "for the new comment");
  const ready = (!!body.trim() || rec.state === "done") && rec.state !== "recording" && !c.sending;
  const asking = c.asking && asksHere;
  const post = () => { if (asking) void askWith(app, c, body, ready, rec.take); else if (ready) void c.post(body, rec.take); };
  const voice = rec.state !== "idle" || !!rec.error;
  return (
    <div id="new-comment" className="flex-none border-t border-line px-2.5 py-2 flex flex-col gap-1.5">
      <Select label="Where" data-where="" value={c.newSpot} onChange={(v) => { if (v === "timeline") c.pickOnTimeline(); else c.pickSpot(v as Spot["id"]); }}
        options={[...spots.map((s) => ({ id: s.id, label: s.label })), { id: "timeline", label: `Pick a Spot on the Timeline… (${keyLabel(commentKey(keySet()))})` }]} />
      {c.canVoice() && <TakeBar rec={rec} />}
      <MentionBox c={c} above className={cx(textarea, voice ? "min-h-ctl" : "min-h-[4.5em]")} id="new-comment-body" rows={voice ? 1 : 3}
        placeholder={voice ? "Add a line (optional)…" : c.reviewer ? "Your comment…" : "Your comment… Type @ to name someone."} autoFocus
        value={body} onChange={setBody} onSend={post} onCancel={() => c.closeNewComment()} />
      {/* One row that fits the 300 px panel with Ask Agent (Leo 2026-11-28, "skewed"): the mic alone, as beside a
          reply, and the row wraps to the right rather than push Comment past the edge. */}
      <div className="acts flex flex-wrap items-center justify-end gap-1.5">
        {c.canVoice() && <span className="mr-auto"><RecordButton rec={rec} disabled={!!c.sending} icon /></span>}
        <Push small data-cancel-new onPress={() => c.closeNewComment()}>Cancel</Push>
        <AskAgentButton c={c} body={body} ready={ready} take={rec.take} primary={asking} />
        <Push small primary={!asking} data-post-new isDisabled={!ready} onPress={() => { if (ready) void c.post(body, rec.take); }}>{c.sending === "new" ? "Sending…" : "Comment"}</Push>
      </div>
    </div>
  );
}

export function SidePanel() {
  const { ui, collab } = useApp();
  useSignal(ui);
  const c = collab();
  if (!c || !c.panel) return null;
  return (
    <aside id="panel" className="w-[300px] flex-none flex flex-col bg-side border-l border-line min-h-0 max-[699px]:absolute max-[699px]:inset-0 max-[699px]:w-auto max-[699px]:z-30 max-[699px]:border-l-0">
      {c.panel === "comments" ? (c.commentsTab === "notes" ? <Notes c={c} /> : <Comments c={c} />) : <History c={c} />}
    </aside>
  );
}

/** `fill` takes the room between the title and the buttons (Comments: Find). */
function PanelHead({ c, title, fill, children }: { c: Collab; title: string; fill?: React.ReactNode; children?: React.ReactNode }) {
  return (
    <div className={cx("ph flex items-center gap-1.5 pt-2.5 pr-2.5 pb-1.5", fill ? "pl-2.5" : "pl-3")}>
      {/* With a fill, the title takes the Show pop-up's width below, so Find lines up with the person pop-up (Leo 2026-10-28). */}
      <h2 className={cx("m-0 text-base font-medium", fill ? "w-[86px] flex-none" : null)}>{title}</h2>{fill ?? <span className="flex-1" />}
      {children}
      <Tool dim small data-close aria-label="Close" className="close" onPress={() => c.closePanel()}><Icon name="close" /></Tool>
    </div>
  );
}

const panelBody = "pb flex-1 overflow-auto px-2.5 pt-1.5 pb-4 flex flex-col gap-2";
const card = "rounded-2 bg-panel px-[9px] py-2 flex flex-col";

function Comments({ c }: { c: Collab }) {
  const { keySet } = useApp();
  const all = c.threads();
  const list = c.visible();
  const unread = c.unreadCount();
  const chat = c.commentsTab === "chat";
  const pins = c.pins();
  return (
    <>
      <PanelHead c={c} title="Comments" fill={
        <label className={cx(fieldClass, "flex-1 min-w-0 flex items-center gap-1.5 pl-2")}>
          <Icon name="search" className="flex-none text-text2" />
          {/* type="text": a search field brings the browser's own clear button; ours is below. */}
          <input id="comment-search" type="text" aria-label="Find in comments" placeholder="Find" value={c.search}
            className="flex-1 w-0 min-w-0 bg-transparent border-0 outline-none text-text p-0" onChange={(e) => c.setSearch(e.target.value)}
            onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); c.setSearch(""); } }} />
          {c.search && <Button data-clear-search aria-label="Clear Find" className="flex-none size-5 -mr-1 grid place-items-center text-text2 outline-none"
            onPress={() => c.setSearch("")}><Icon name="clear" /></Button>}
        </label>
        }>
        <ButtonMenu label="More for comments" placement="bottom end" className="w-[350px]" items={[
          { id: "prev", label: "Go to Previous Comment", keys: keyLabel(COMMENT_PREV), data: { "comments-prev": "" }, run: () => c.stepThread(-1) },
          { id: "next", label: "Go to Next Comment", keys: keyLabel(COMMENT_NEXT), data: { "comments-next": "" }, run: () => c.stepThread(1) },
          { id: "read", label: `Mark All Read${unread ? ` (${unread} New)` : ""}`, disabled: !unread, data: { "mark-read": "" }, run: () => c.markAllRead() },
          "-",
          { id: "export", label: list.length === 1 ? "Export the Comment Shown" : `Export the ${list.length} Comments Shown`, header: true, run: () => {} },
          { id: "midi", label: "As Markers for Pro Tools, Cubase or Logic (.mid)", disabled: !list.length, data: { export: "midi" }, run: () => c.exportComments("midi") },
          { id: "csv", label: "As a Spreadsheet (.csv)", disabled: !list.length, data: { export: "csv" }, run: () => c.exportComments("csv") },
        ]}>
          <Tool dim small data-comments-more aria-label="More for comments"><Icon name="dots" /></Tool>
        </ButtonMenu>
      </PanelHead>
      <CommentsTabs c={c} />
      {chat ? <ChatList c={c} /> : <>
        <PinFilters c={c} />
        <div className={panelBody}>
          {!c.canComment() && <p className={cx(small, "my-3")}>{c.signed ? "You can read comments. Ask for comment access to add yours." : "Sign in to add comments."}</p>}
          {c.draft && c.draft.k !== "song" && !c.newComment && <Draft c={c} />}
          {pins.map((t) => <ThreadCard key={t.id} c={c} t={t} n={all.findIndex((x) => x.id === t.id) + 1} />)}
          {!pins.length && (!c.draft || c.newComment) && <p className={cx(small, "my-3")}>{c.person || c.search.trim() ? "No pins match. Choose Everyone, or clear Find." : c.onlyNew ? "Nothing new. You've read every pin." : c.reviewer ? "No comments yet. Press C, or + Comment, then click the mix where something should change." : `No pins${c.showDone ? "" : " open"}. Press ${keyLabel(commentKey(keySet()))} and click a clip, a track or some bars to pin a comment there.`}</p>}
        </div>
      </>}
      {/* At the foot, as Frame.io's comment box; in Chat the chat's own box (rec 1). */}
      {c.canComment() && (c.newComment ? <NewComment key={`${c.newBox}|${c.newComment.map((s) => s.label).join()}`} c={c} spots={c.newComment} /> : chat ? <ChatBox c={c} /> : (
        <div className="flex-none border-t border-line px-2.5 py-2">
          <Push data-new-comment className="w-full" onPress={() => c.openNewComment()}>New Comment…</Push>
        </div>
      ))}
    </>
  );
}

/** The Pins tab's switches (rec 4, as labit's pins panel): New and Show Done; From picks a person or the reviewers. */
function PinFilters({ c }: { c: Collab }) {
  const all = c.threads();
  const unread = all.filter((t) => t.anchor.k !== "song" && c.newIn(t).length > 0).length;
  const people = c.people().filter((p) => all.some((t) => [t, ...t.replies].some((m) => m.author === p.id)));
  const toggle = (on: boolean, label: string, data: string, set: (on: boolean) => void, info: string) => (
    <Button aria-pressed={on} {...{ [`data-pins-${data}`]: "" }} onPress={() => set(!on)} data-info={info}
      className={cx(segItemSm, "border border-line flex-none", on && segOn)}>{label}</Button>
  );
  return (
    <div className="flex items-center gap-1.5 mx-2.5 mb-1.5">
      {toggle(c.onlyNew, unread ? `New (${unread})` : "New", "new", c.setOnlyNew, "Only pins with something you haven't read")}
      {toggle(c.showDone, "Show Done", "done", c.setShowDone, "Resolved pins too, and agent edits kept or reverted")}
      <Select label="From" data-cperson="" className="flex-1 min-w-0" prefix={<Icon name="person" className="flex-none text-text2" />} value={c.person} onChange={(v) => c.setPerson(v)}
        options={[{ id: "", label: "Everyone" }, ...(!c.reviewer && c.reviews.length ? [{ id: "reviewers", label: "Reviewers" }] : []),
          ...people.map((p) => ({ id: p.id, label: p.id === c.myId() ? `${p.name} (You)` : p.name }))]} />
    </div>
  );
}

/**
 * The Chat tab (Leo 2026-11-30, recs 1, 3 and 5 of the chat page, then "answer similar behaviour as in labit"): the
 * whole project's conversation as labit's chat has it, every message on its own in time order (yours on the right),
 * an answer quoting what it answers (a click there goes to it), your message ticked once it's answered, a New line
 * over the first one you haven't read. An ask's edits and the agent's line while it works come after its newest
 * message; a terminal agent's runs are one entry at their time.
 */
function ChatList({ c }: { c: Collab }) {
  const app = useApp();
  const list = c.chat();
  type Row = { k: "m"; t: Thread; m: Thread | Reply; at: number; end: boolean } | { k: "runs"; x: Extract<ChatEntry, { kind: "agent" }>; at: number };
  const rows: Row[] = [];
  for (const x of list) {
    if (x.kind === "agent") { rows.push({ k: "runs", x, at: x.at }); continue; }
    const ms = [x.t, ...x.t.replies];
    ms.forEach((m, i) => rows.push({ k: "m", t: x.t, m, at: m.at, end: i === ms.length - 1 }));
  }
  rows.sort((a, b) => a.at - b.at);
  const box = useRef<HTMLDivElement>(null);
  // The New line: over the first message you hadn't read when the chat came into view (kept while it's open).
  const [newFrom, setNewFrom] = useState<string | null>(() => {
    const first = rows.find((r) => r.k === "m" && c.newIn(r.t).includes(r.m));
    return first?.k === "m" ? first.m.id : null;
  });
  const last = rows.length ? `${rows.length}|${rows[rows.length - 1].at}` : "";
  // Kept at the newest, unless you scrolled up to read (then it stays where you are); what's here is read.
  const atEnd = useRef(true);
  useLayoutEffect(() => {
    const el = box.current;
    if (el && atEnd.current) el.scrollTop = el.scrollHeight;
    c.markChatRead();
  }, [last]);
  // A message's own thread asked for (a pin's "Part of an ask in the Chat ›"): it comes into view and lights once.
  useLayoutEffect(() => {
    if (!c.chatShow || c.chatShow.n === chatShown) return;
    chatShown = c.chatShow.n;
    goTo(box.current, c.chatShow.id);
  }, [c.chatShow?.n]);
  useLayoutEffect(() => { if (newFrom && !rows.some((r) => r.k === "m" && r.m.id === newFrom)) setNewFrom(null); }, [last]);
  return (
    <div ref={box} id="chat-list" className={cx(panelBody, "!gap-1.5")} onScroll={(e) => { const el = e.currentTarget; atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40; }}>
      {!c.canComment() && <p className={cx(small, "my-3")}>{c.signed ? "You can read the chat. Ask for comment access to write." : "Sign in to write."}</p>}
      <span className="flex-1" />
      {rows.map((r) => r.k === "runs" ? <AgentRuns key={r.x.id} c={c} x={r.x} /> : <ChatMsg key={r.m.id} c={c} t={r.t} m={r.m} end={r.end} fresh={r.m.id === newFrom} app={app} />)}
      {!rows.length && <p className={cx(small, "my-3")}>{c.search.trim() ? "Nothing in the chat matches Find." : "Talk about the whole project here, or ask the agent. Comments on a clip, a track or some bars go there as pins (the Pins tab)."}</p>}
    </div>
  );
}

/** An agent's edits in the Chat: a message of its own on the left, its rows flush with the words (no avatar indent). */
const chatEdits = "self-start w-[88%] min-w-0 rounded-2 bg-panel px-[9px] py-1.5 flex flex-col gap-1 [&_.indent]:!pl-0";

/** The last `chatShow` the Chat went to (so opening the tab again doesn't go there again). */
let chatShown = 0;

/** Scrolls the chat to a message (by its id or its thread's) and lights it once, as labit's quote does. */
function goTo(list: HTMLElement | null, id: string) {
  const el = list?.querySelector<HTMLElement>(`[data-chat-msg="${CSS.escape(id)}"]`);
  if (!list || !el) return;
  list.scrollTop += el.getBoundingClientRect().top - list.getBoundingClientRect().top - 12;
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  el.animate([{ boxShadow: "0 0 0 1px var(--color-accent)" }, { boxShadow: "0 0 0 1px transparent" }], { duration: still ? 1 : 1200 });
}

/** A message's author as the chat names them: an agent by its name ("Claude"), a person as everywhere else. */
const who = (c: Collab, author: string) => (author.startsWith("agent:") ? agentName(author) : c.nameOf(author));

/** A chat message's time, as labit's: the time today, else the day and the time. */
function chatTime(ms: number) {
  const d = new Date(ms), time = d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  return d.toDateString() === new Date().toDateString() ? time : `${d.toLocaleDateString([], { day: "numeric", month: "short" })}, ${time}`;
}

/** The message an answer answers: the newest one before it in its thread written by someone else. */
function answers(t: Thread, m: Thread | Reply): Thread | Reply | null {
  if (m === t) return null;
  const before = [t, ...t.replies].filter((x) => x.at <= m.at && x !== m);
  return before.reverse().find((x) => x.author !== m.author) ?? t;
}

/**
 * One message in the Chat, as labit's bubbles: yours on the right in a lighter grey, the others' on the left with
 * their name; the time in its line, and on yours a ✓ once someone answered it (or the thread was resolved after it).
 * The thread's newest message carries the agent's choices, its line while it works and the edits it made.
 */
function ChatMsg({ c, t, m, end, fresh, app }: { c: Collab; t: Thread; m: Thread | Reply; end: boolean; fresh: boolean; app: ReturnType<typeof useApp> }) {
  const root = m === t;
  const key = `${root ? "c" : "r"}:${t.id}:${m.id}`;
  const mine = m.author === c.myId();
  const own = mine && c.canComment() && c.canEditOwn(t);
  const isEditing = c.editing === key;
  const [text, setText] = useState(m.body);
  const to = answers(t, m);
  const ms = [t, ...t.replies];
  const answered = mine && (ms.some((x) => x.at > m.at && x.author !== c.myId()) || (!!t.resolved && !ms.some((x) => x.at > m.at)));
  const busy = agentWorking(t.id), whyNot = agentFailed(t.id);
  const agentOk = canAskAgent() && !c.reviewer && app.canEdit() && !t.id.startsWith("rv:");
  const liveProgress = t.progress && !t.resolved && (busy || Date.now() - t.progress.at < 10 * 60_000) ? t.progress : null;
  const pick = end && !root && !t.resolved && (m as Reply).choices?.length && m.author.startsWith("agent:") ? m as Reply : null;
  const choose = async (i: number) => {
    const text = `Picked ${String.fromCharCode(65 + i)}: ${pick!.choices![i].label}`;
    if (await c.reply(t.id, text)) await askAgent(app.projectId(), t.id, text).catch((e) => app.toast(`Couldn't ask the agent: ${(e as Error).message}`));
  };
  const time = chatTime(m.at);
  return <>
    {fresh && <div className="chat-new flex items-center gap-1.5 text-micro text-accent before:flex-1 before:h-px before:bg-accent after:flex-1 after:h-px after:bg-accent" data-chat-new>New</div>}
    <div data-chat-msg={m.id} {...(root ? { "data-open-thread": t.id } : {})} data-mine={mine || undefined}
      className={cx("chat-msg rounded-2 px-[9px] py-1.5 flex flex-col gap-0.5 max-w-[88%] min-w-0", mine ? "self-end bg-ctl" : "self-start bg-panel", t.resolved && "opacity-80")}>
      <div className="mh flex items-center gap-1.5 min-h-4">
        {!mine && <b className="font-medium min-w-0 truncate">{who(c, m.author)}</b>}
        <small className={cx(small, "flex-none", mine && "ml-auto")} title={new Date(m.at).toLocaleString()}>{time}{root && (m as Thread).editedAt ? " · edited" : ""}</small>
        {mine && (answered
          ? <span className="tick text-text text-xs leading-none" role="img" aria-label="Answered" data-answered>✓</span>
          : busy && end ? <span className="tick text-text2 text-xs leading-none" role="img" aria-label="The agent is on it">…</span> : null)}
        {own && !isEditing && (
          <ButtonMenu label="More for this message" placement="bottom end" items={[
            { id: "edit", label: "Edit", data: { edit: key }, run: () => { setText(m.body); c.setEditing(key); } },
            "-",
            { id: "delete", label: "Delete", danger: true, data: { delete: key }, run: () => c.edit(key, null) },
          ]}>
            <Tool dim small data-comment-more={key} aria-label="More for this message" data-info="Edit or delete your message" className="!h-4 !min-w-4 !px-0.5 -my-0.5"><Icon name="dots" /></Tool>
          </ButtonMenu>
        )}
      </div>
      {to && <Button className="quote self-stretch text-left border-0 border-l-2 border-text3 bg-transparent pl-1.5 py-0 text-xs text-text2 min-w-0" data-chat-quote={to.id}
        onPress={() => goTo(document.getElementById("chat-list"), to.id)}>
        <b className="font-medium text-text">{who(c, to.author)}</b> {spoken(to.body, to.voice).replace(/\s+/g, " ").slice(0, 90) || "Voice note"}
      </Button>}
      {isEditing ? <>
        <MentionBox c={c} className={cx(textarea, "min-h-[4.5em]")} id="edit-body" rows={3} autoFocus value={text}
          onChange={setText} onSend={() => c.edit(key, text)} onCancel={() => c.setEditing(null)} />
        <div className="acts flex gap-1.5 justify-end">
          <Push small data-edit-cancel onPress={() => c.setEditing(null)}>Cancel</Push>
          <Push small primary data-edit-save={key} onPress={() => c.edit(key, text)}>Save</Push>
        </div>
      </> : m.body && <p className="m-0 whitespace-pre-wrap [overflow-wrap:anywhere]">{withMentions(m.body, m.mentions.map((id) => c.nameOf(id)), c.search.trim())}</p>}
      {m.voice && !isEditing && <VoiceNote c={c} v={m.voice} k={key} />}
    </div>
    {/* The agent's question: its rows under it, the tap is the answer and the next ask (labit's --choice). */}
    {pick && (
      <div className="agent-choices self-start w-[88%] flex flex-col gap-1" role="group" aria-label="The agent's choices">
        {pick.choices!.map((ch, i) => (
          <Push key={i} small primary={i === pick.recommend} data-agent-choice={String.fromCharCode(65 + i)} isDisabled={busy || !agentOk}
            className="w-full !justify-start text-left !h-auto min-h-ctl-sm py-1 !whitespace-normal" onPress={() => void choose(i)}>
            <span className="flex flex-col items-start min-w-0">
              <span>{String.fromCharCode(65 + i)}. {ch.label}{i === pick.recommend ? " (recommended)" : ""}</span>
              {ch.hint && <span className="text-micro opacity-70">{ch.hint}</span>}
            </span>
          </Push>
        ))}
      </div>
    )}
    {end && t.edits?.length ? <div className={chatEdits}><EditGroup c={c} edits={t.edits} pins={c.threads().filter((x) => x.askedIn === t.id)} comment={t.id} /></div> : null}
    {end && (busy || liveProgress) && (
      <div className={cx("agent-run self-start flex items-center gap-1.5", small)} data-agent-progress={t.id}>
        <span className="flex-1">{liveProgress ? <><b className="font-medium">{agentName(liveProgress.by)}</b> · {liveProgress.text}</> : "The agent is on it. Its answer and edits show here."}</span>
        {busy && <Push small data-agent-stop={t.id} onPress={() => stopAgent(t.id)}>Stop</Push>}
      </div>
    )}
    {end && !busy && whyNot && <div className={cx("agent-run self-start", small)}>The agent stopped: {whyNot}</div>}
  </>;
}

/**
 * The Chat's box (rec 1): Send is a message to the whole project. Ask Agent sends it and asks the agent; while the
 * newest message is the agent's answer, it answers that (the agent goes on where it was), as in labit's chat.
 */
function ChatBox({ c }: { c: Collab }) {
  const app = useApp();
  const [body, setBody] = useState("");
  const rec = useRecorder("new", "for the chat");
  const ready = (!!body.trim() || rec.state === "done") && rec.state !== "recording" && !c.sending;
  const asks = canAskAgent() && !c.reviewer && app.canEdit();
  const answering = asks ? c.chatAnswering() : null;
  const busy = !!answering && agentWorking(answering.id);
  const send = async () => { if (ready && (await c.say(body, rec.take))) { setBody(""); rec.discard(); } };
  const ask = async () => {
    const text = body.trim();
    if (!ready || !text) return;
    const id = answering ? ((await c.reply(answering.id, body, rec.take)) ? answering.id : null) : await c.say(body, rec.take);
    if (!id) return;
    setBody(""); rec.discard();
    await askAgent(app.projectId(), id, text).catch((e) => app.toast(`Couldn't ask the agent: ${(e as Error).message}`));
  };
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => { if (c.chatFocus) ref.current?.querySelector("textarea")?.focus(); }, [c.chatFocus]);
  const voice = rec.state !== "idle" || !!rec.error;
  const who = answering ? agentName(answering.replies[answering.replies.length - 1].author) : "";
  return (
    <div ref={ref} id="chat-box" className="flex-none border-t border-line px-2.5 py-2 flex flex-col gap-1.5">
      {c.canVoice() && <TakeBar rec={rec} />}
      <MentionBox c={c} above className={cx(textarea, "min-h-ctl")} id="chat-body" rows={voice ? 1 : 2}
        placeholder={voice ? "Add a line (optional)…" : answering ? `Message the project, or answer ${who}…` : asks ? "Message the project, or ask the agent…" : "Message the project… Type @ to name someone."}
        value={body} onChange={setBody} onSend={() => void send()} onCancel={() => { setBody(""); rec.discard(); (document.activeElement as HTMLElement | null)?.blur(); }} />
      <div className="acts flex flex-wrap items-center justify-end gap-1.5">
        {c.canVoice() && <span className="mr-auto"><RecordButton rec={rec} disabled={!!c.sending} icon /></span>}
        <Push small primary={!asks} data-chat-send isDisabled={!ready} onPress={() => void send()}>{c.sending === "new" ? "Sending…" : "Send"}</Push>
        {asks && <Push small primary data-chat-ask data-answering={answering?.id} isDisabled={!ready || !body.trim() || busy} onPress={() => void ask()}
          data-info={answering ? `Answer ${who}: sends it to ${who}, who goes on where it was` : "Ask Agent: sends it and starts Claude Code on this project to answer (its edits come in here, to Revert or Keep)"}>
          {answering ? `Answer ${who}` : "Ask Agent"}</Push>}
      </div>
    </div>
  );
}

/** Enter sends and Shift+Enter starts a new line, as in chat apps; Esc cancels (C6). */
const sendKeys = (fn: () => void, cancel: () => void) => (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
  if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); fn(); }
  if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); cancel(); }
};

/** A comment box that lists the project's people after @ (arrows and Enter or Tab pick one; Esc closes the list). */
function MentionBox({ c, value, onChange, onSend, onCancel, className, above, ...ta }: {
  c: Collab; value: string; onChange: (v: string) => void; onSend: () => void; onCancel: () => void; className: string;
  id: string; rows: number; placeholder?: string; autoFocus?: boolean;
  /** The @ list opens above the field (the New Comment box sits at the panel's foot). */
  above?: boolean;
}) {
  const ref = useRef<HTMLTextAreaElement>(null);
  const [q, setQ] = useState<{ start: number; text: string } | null>(null);
  const [sel, setSel] = useState(0);
  const people = q ? c.people().filter((p) => p.id !== c.myId() && p.name.toLowerCase().startsWith(q.text.toLowerCase())).slice(0, 6) : [];
  const look = (el: HTMLTextAreaElement) => {
    const m = /(^|\s)@([^\s@]{0,40})$/u.exec(el.value.slice(0, el.selectionStart));
    setQ(m ? { start: el.selectionStart - m[2].length - 1, text: m[2] } : null);
    setSel(0);
  };
  const pick = (name: string) => {
    const el = ref.current;
    if (!el || !q) return;
    const at = q.start + name.length + 2;
    onChange(`${value.slice(0, q.start)}@${name} ${value.slice(el.selectionStart)}`);
    setQ(null);
    caret.current = at;
  };
  // After the picked name is in the box: the caret goes right after it.
  const caret = useRef<number | null>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (caret.current === null || !el) return;
    el.focus();
    el.setSelectionRange(caret.current, caret.current);
    caret.current = null;
    grow(el);
  });
  return (
    <div className="relative w-full min-w-0">
      <textarea {...ta} ref={ref} className={className} maxLength={4000} value={value}
        onChange={(e) => { onChange(e.target.value); grow(e.target); look(e.target); }}
        onClick={(e) => look(e.currentTarget)}
        onBlur={() => setQ(null)}
        onKeyDown={(e) => {
          if (people.length) {
            if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); setSel((sel + (e.key === "ArrowDown" ? 1 : people.length - 1)) % people.length); return; }
            if ((e.key === "Enter" || e.key === "Tab") && !e.nativeEvent.isComposing) { e.preventDefault(); pick(people[sel].name); return; }
            if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); setQ(null); return; }
          }
          sendKeys(onSend, onCancel)(e);
        }} />
      {people.length > 0 && (
        <div role="listbox" aria-label="People" id="mention-list" className={cx(menuPop, "absolute left-0 z-20 min-w-[200px]", above ? "bottom-full mb-1" : "top-full mt-1")}>
          {people.map((p, i) => (
            <div key={p.id} role="option" aria-selected={i === sel} data-mention={p.name}
              className={cx(menuItem, i === sel && "bg-accent text-white")} onMouseDown={(e) => { e.preventDefault(); pick(p.name); }}>
              <Avatar name={p.name} color={personColor(p.name)} size={16} /><span className="flex-1 whitespace-nowrap">{p.name}</span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

/**
 * Ask Agent beside Comment (../agentAsk.ts): the comment goes in as usual, then the Togeda app starts an agent
 * on it. Only in the app, for people who can edit, with words to ask.
 */
/** Posts the new comment, then asks the agent in its thread (Ask Agent beside Comment, and Return when asking). */
async function askWith(app: ReturnType<typeof useApp>, c: Collab, body: string, ready: boolean, take: Take | null) {
  const text = body.trim();
  if (!ready || !text || !(await c.post(body, take)) || !c.openThread) return;
  await askAgent(app.projectId(), c.openThread, text).catch((e) => app.toast(`Couldn't ask the agent: ${(e as Error).message}`));
}

function AskAgentButton({ c, body, ready, take, primary }: { c: Collab; body: string; ready: boolean; take: Take | null; primary?: boolean }) {
  const app = useApp();
  if (!canAskAgent() || c.reviewer || !app.canEdit()) return null;
  return <Push small primary={primary} data-ask-agent isDisabled={!ready || !body.trim()} onPress={() => void askWith(app, c, body, ready, take)}
    data-info="Ask Agent: posts the comment and starts Claude Code on this project to answer it (its edits come in as an agent's, to Revert or Keep)">Ask Agent</Push>;
}

function Draft({ c }: { c: Collab }) {
  const [body, setBody] = useState("");
  const rec = useRecorder("draft", "for the new comment");
  const ready = (!!body.trim() || rec.state === "done") && rec.state !== "recording" && !c.sending;
  const post = () => { if (ready) void c.post(body, rec.take); };
  return (
    <div className={cx(card, "thread new gap-1.5 shadow-[inset_0_0_0_1px_rgba(255,255,255,0.05)]")}>
      <div className={cx("where flex items-center gap-1.5", small)}>{c.whereOf(c.draft!)}{c.trackName(c.trackOf(c.draft!))}</div>
      {c.canVoice() && <TakeBar rec={rec} />}
      <MentionBox c={c} className={cx(textarea, "min-h-[4.5em]")} id="draft-body" rows={3} placeholder={c.reviewer ? "Add a comment…" : "Add a comment… Type @ to name someone."} autoFocus
        value={body} onChange={setBody} onSend={post} onCancel={() => c.cancelDraft()} />
      <div className="acts flex flex-wrap items-center justify-end gap-1.5">
        {c.canVoice() && <span className="mr-auto"><RecordButton rec={rec} disabled={!!c.sending} icon /></span>}
        <Push small data-cancel-draft onPress={() => c.cancelDraft()}>Cancel</Push>
        <AskAgentButton c={c} body={body} ready={ready} take={rec.take} />
        <Push small primary data-post isDisabled={!ready} onPress={post}>{c.sending === "new" ? "Sending…" : "Comment"}</Push>
      </div>
    </div>
  );
}

const tag = "h-4 px-1 rounded-2 text-micro font-medium leading-4 whitespace-nowrap";

/** "agent:claude" as people read it: Claude. */
const agentName = (author: string) => { const n = author.replace(/^agent:/, ""); return n.charAt(0).toUpperCase() + n.slice(1); };

/** A comment's card: in the Pins tab, or beside its pin on the track (`inPlace`, rec 2: always open, with Close). */
function ThreadCard({ c, t, n, inPlace }: { c: Collab; t: Thread; n: number; inPlace?: boolean }) {
  const app = useApp();
  const open = inPlace || (c.openThread === t.id && c.openIn === "panel");
  const canResolve = c.canResolve(t);
  const [reply, setReply] = useState("");
  const rec = useRecorder(`t:${t.id}`, `on comment ${n}`, open);
  const ready = (!!reply.trim() || rec.state === "done") && rec.state !== "recording" && !c.sending;
  const send = async () => {
    if (ready && (await c.reply(t.id, reply, rec.take))) { setReply(""); rec.discard(); }
  };
  const fresh = c.newIn(t);
  const busy = agentWorking(t.id), whyNot = agentFailed(t.id);
  const agentOk = canAskAgent() && !c.reviewer && app.canEdit() && !t.id.startsWith("rv:");
  // Shown while it works, and for 10 minutes after its last line (labit: then the line lapses).
  const liveProgress = t.progress && !t.resolved && (busy || Date.now() - t.progress.at < 10 * 60_000) ? t.progress : null;
  const last = t.replies[t.replies.length - 1];
  const pick = !t.resolved && last?.choices?.length && last.author.startsWith("agent:") ? last : null;
  const ask = (text: string) => askAgent(app.projectId(), t.id, text).catch((e) => app.toast(`Couldn't ask the agent: ${(e as Error).message}`));
  const choose = async (i: number) => {
    const text = `Picked ${String.fromCharCode(65 + i)}: ${pick!.choices![i].label}`;
    if (await c.reply(t.id, text)) await ask(text);
  };
  // A reply sent to the agent: in the thread as usual, then the agent goes on in its session for this thread.
  const askAgain = async () => {
    const text = reply.trim();
    if (!ready || !text || !(await c.reply(t.id, reply, rec.take))) return;
    setReply(""); rec.discard();
    await ask(text);
  };
  // A thread you're having with the agent (it answered here, or you asked it here): a plain Reply goes to it too, as
  // a reply to a person would (Leo 2026-11-28, "why agent not answered?" after a Reply on its thread).
  const withAgent = agentOk && (agentAsked(t.id) || t.replies.some((r) => r.author.startsWith("agent:")));
  // Opening a thread shows its latest reply and the reply field (Leo 2026-11-28, "when click unpack with replies
  // show last message not first"): the list scrolls so the card's foot is in view; a card taller than the panel
  // shows its end, the first message above it.
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = box.current, list = el?.closest<HTMLElement>(".pb");
    if (!open || !el || !list) return;
    const r = el.getBoundingClientRect(), l = list.getBoundingClientRect();
    const pad = parseFloat(getComputedStyle(list).paddingBottom) || 0;
    if (r.bottom > l.bottom - pad || r.top < l.top) list.scrollTop += r.bottom - (l.bottom - pad);
  }, [open]);
  return (
    <div ref={box} data-open-thread={t.id}
      className={cx(card, "thread gap-1.5", inPlace && "in-place shadow-pop", open ? "open shadow-[inset_0_0_0_1px_rgba(255,255,255,0.22)]" : "shadow-[inset_0_0_0_1px_rgba(255,255,255,0.05)]", t.resolved && "resolved opacity-70", fresh.length > 0 && "unread")}
      onClick={(e) => { if (!inPlace && !(e.target as HTMLElement).closest("button, textarea, a, [role=listbox], [role=group], .acts, .agent-run, .agent-edits")) c.toggleThread(t.id); }}>
      <div className={cx("where flex items-center gap-1.5", small)}>
        {/* The card opens with a click; this is the same thing for the keyboard and screen readers. */}
        {!inPlace && <Button data-toggle-thread={t.id} aria-expanded={open} aria-label={`Comment ${n}, ${open ? "close" : "open"} the thread`} onPress={() => c.toggleThread(t.id)}
          className="num flex-none min-w-4 h-4 p-0 border-0 rounded-2 bg-ctl text-text grid place-items-center text-micro font-medium">{n}</Button>}
        <span className="flex-1 min-w-0 [overflow-wrap:normal]">{c.whereOf(t.anchor)}{t.review && !c.reviewer ? ` · Review v${t.review.n}${c.sectionOf(t.anchor) ? ` · ${c.sectionOf(t.anchor)}` : ""}${c.albumOf(t.review) ? ` · ${c.albumOf(t.review)}` : ""}` : c.trackName(c.trackOf(t.anchor))}{c.clipGone(t.anchor) && <> · <i>Clip deleted</i></>}</span>
        {/* Previous and Next (Leo 2026-10-29), as small arrows in this line (2026-11-28: a row of their own took room); only with more than one. */}
        {open && !inPlace && t.anchor.k !== "song" && (() => {
          const [at, of] = c.threadPlace();
          if (of <= 1) return null;
          return <span className="steps flex-none inline-flex items-center">
            <Tool dim small data-thread-prev isDisabled={at <= 1} onPress={() => c.stepThread(-1)} aria-label="Previous Comment" className="!h-5 !min-w-5 !px-0.5"
              data-info={`Go to Previous Comment (${keyLabel(COMMENT_PREV)}): goes there and selects its bars`}><Icon name="chevron" className="rotate-90" /></Tool>
            <span className="tabular-nums">{at}/{of}</span>
            <Tool dim small data-thread-next isDisabled={at >= of} onPress={() => c.stepThread(1)} aria-label="Next Comment" className="!h-5 !min-w-5 !px-0.5"
              data-info={`Go to Next Comment (${keyLabel(COMMENT_NEXT)}): goes there and selects its bars`}><Icon name="chevron" className="-rotate-90" /></Tool>
          </span>;
        })()}
        {open && canResolve && !t.agent && <Button className={linkBtn} data-resolve={t.id} onPress={() => c.resolve(t.id)}>{t.resolved ? "Reopen" : "Resolve"}</Button>}
        {open && c.inDoc(t) && (
          <ButtonMenu label="More for this thread" placement="bottom end" items={[
            { id: "link", label: "Copy Link", data: { "copy-link": t.id }, run: () => void c.copyLink(t.id) },
          ]}>
            <Tool dim small data-thread-more={t.id} aria-label="More for this thread" data-info="Copy a link to this comment" className="!h-5 !min-w-5 !px-1 -my-0.5"><Icon name="dots" /></Tool>
          </ButtonMenu>
        )}
        {!canResolve && t.resolved && <small>Resolved</small>}
        {inPlace && <Tool dim small data-close-pin aria-label="Close" className="!h-5 !min-w-5 !px-0.5 -my-0.5" onPress={() => c.closePin()}><Icon name="close" /></Tool>}
      </div>
      {/* A pin on the picture: its frame, small, with the pin on it (picture pins rec 3). */}
      {t.anchor.piece?.k === "spot" && <FrameStill tick={c.tickOf(t.anchor)} spot={t.anchor.piece} />}
      {/* Tags on a line of their own under the place (Leo 2026-11-28, "cluttered ui"); an agent at work shows
          only in its line below, with Stop. */}
      {(fresh.length > 0 || c.mentionsMe(t)) && <div className="tags flex flex-wrap gap-1 pl-[22px] -mt-0.5">
        {fresh.length > 0 && <span className={cx(tag, "new-tag bg-accent text-white")}>New</span>}
        {c.mentionsMe(t) && <span className={cx(tag, "mention-tag bg-ctl text-text")}>Mentions You</span>}
      </div>}
      <Message c={c} t={t} m={t} kind="c" open={open} />
      {open && t.replies.map((r) => <Message key={r.id} c={c} t={t} m={r} kind="r" open />)}
      {/* Part of an ask in the Chat (rec 3): the entry there lists the whole ask. */}
      {inPlace && t.askedIn && <Button className={cx(linkBtn, "self-start ml-[26px]")} data-pin-chat={t.askedIn} onPress={() => c.showThread(t.askedIn!)}>Part of an ask in the Chat ›</Button>}
      {inPlace && t.agent && !t.askedIn && <Button className={cx(linkBtn, "self-start ml-[26px]")} data-pin-chat="" onPress={() => c.showChat()}>{agentName(t.author)}'s edits in the Chat ›</Button>}
      {/* Its choices to tap (labit's --choice): the tap is a reply and the next ask. */}
      {open && pick && (
        <div className="agent-choices flex flex-col gap-1 pl-[26px]" role="group" aria-label="The agent's choices">
          {pick.choices!.map((ch, i) => (
            <Push key={i} small primary={i === pick.recommend} data-agent-choice={String.fromCharCode(65 + i)} isDisabled={busy || !agentOk}
              className="w-full !justify-start text-left !h-auto min-h-ctl-sm py-1 !whitespace-normal" onPress={() => void choose(i)}>
              {/* Under the reply's text and as wide as the card, each line wrapping between words (Leo 2026-11-28, "skewed"). */}
              <span className="flex flex-col items-start min-w-0">
                <span>{String.fromCharCode(65 + i)}. {ch.label}{i === pick.recommend ? " (recommended)" : ""}</span>
                {ch.hint && <span className="text-micro opacity-70">{ch.hint}</span>}
              </span>
            </Push>
          ))}
        </div>
      )}
      {/* What it's on now (labit's --progress), else a plain line while it starts. */}
      {(busy || liveProgress) && (
        <div className={cx("agent-run flex items-center gap-1.5 pl-7", small)} data-agent-progress={t.id}>
          <span className="flex-1">{liveProgress ? <><b className="font-medium">{agentName(liveProgress.by)}</b> · {liveProgress.text}</> : "The agent is listening and working on this. Its reply and edits show here when it's done."}</span>
          {busy && <Push small data-agent-stop={t.id} onPress={() => stopAgent(t.id)}>Stop</Push>}
        </div>
      )}
      {open && !busy && whyNot && <div className={cx("agent-run pl-7", small)}>The agent stopped: {whyNot}</div>}
      {/* An agent's suggestion on a spot (labit's own pins): Do It asks it to make the change. */}
      {t.suggest && !t.resolved && agentOk && !busy && (
        <div className="acts flex items-center gap-1.5 pl-7">
          <span className={cx("flex-1", small)}>Suggested by {agentName(t.author)}</span>
          <Push small primary data-agent-do-it={t.id} onPress={() => void ask(`Do it: ${t.body}`)}>Do It</Push>
        </div>
      )}
      {/* An agent's edit (Leo 2026-11-28): Revert or Keep instead of replies. */}
      {/* What the agent changed when asked here (rec 4 of the comment menu page): Revert and Keep in this thread. */}
      {t.edits?.length ? <EditGroup c={c} edits={t.edits} pins={c.threads().filter((x) => x.askedIn === t.id)} comment={t.id} /> : null}
      {t.agent ? <AgentActions edits={[t.agent]} {...(() => { const x = sayEdit(t.agent.what, app.model); return { steps: x.steps, n: x.n }; })()} comment={t.askedIn} /> :
      /* Resolve sits at the foot of the card (Leo 2026-10-28); open, beside Reply under the reply field. */
      open ? (c.canComment() || canResolve) && <>
        {c.canVoice(t) && <TakeBar rec={rec} />}
        {/* The field, the mic and Reply in one row (Leo 2026-11-28); Resolve is in the top line. With Ask Agent
            the field takes the whole width and the buttons one row under it, as in the new comment box
            (Leo 2026-11-28, "cluttered ui": Ask Agent had a row of its own). */}
        {c.canComment() && (() => {
          const field = <MentionBox c={c} className={cx(textarea, agentOk ? "w-full" : "flex-1 w-0")} id="reply-body" rows={1} placeholder={rec.state === "idle" ? "Reply…" : "Add a line (optional)…"} value={reply} onChange={setReply}
            onSend={() => void (withAgent ? askAgain() : send())} onCancel={() => void leaveVoice(() => { setReply(""); rec.discard(); (document.activeElement as HTMLElement | null)?.blur(); }, (o) => o === `t:${t.id}`)} />;
          const mic = c.canVoice(t) && <span className={cx("h-ctl flex items-center", agentOk && "mr-auto")}><RecordButton rec={rec} disabled={!!c.sending} icon /></span>;
          const replyBtn = <span className="h-ctl flex items-center"><Push small primary data-reply={t.id} isDisabled={!ready || (withAgent && (busy || !reply.trim()))}
            onPress={() => void (withAgent ? askAgain() : send())}
            data-info={withAgent ? "Reply: sends it, and the agent answers in this thread (it remembers what it did here)" : undefined}>{c.sending === t.id ? "Sending…" : "Reply"}</Push></span>;
          if (!agentOk) return <div className="acts flex items-end gap-1">{field}{mic}{replyBtn}</div>;
          return <>
            {field}
            <div className="acts flex flex-wrap items-center justify-end gap-1.5">
              {mic}
              {!withAgent && <Push small data-ask-agent={t.id} isDisabled={!ready || !reply.trim() || busy} onPress={() => void askAgain()}
                data-info="Ask Agent: sends the reply and asks the agent in this thread (it remembers what it did here)">Ask Agent</Push>}
              {replyBtn}
            </div>
          </>;
        })()}
      </> : (t.replies.length > 0 || canResolve) && (
        <div className="foot flex items-center gap-1.5 pl-7">
          {t.replies.length > 0 && <span className="more text-xs text-accent">{t.replies.length} repl{t.replies.length === 1 ? "y" : "ies"}{fresh.some((m) => m !== t) ? ", new" : ""}</span>}
          <span className="flex-1" />
          {canResolve && <Button className={linkBtn} data-resolve={t.id} onPress={() => c.resolve(t.id)}>{t.resolved ? "Reopen" : "Resolve"}</Button>}
        </div>
      )}
    </div>
  );
}

function Message({ c, t, m, kind, open }: { c: Collab; t: Thread; m: Thread | Reply; kind: "c" | "r"; open: boolean }) {
  const key = `${kind}:${t.id}:${m.id}`;
  const own = m.author === c.myId() && c.canComment() && c.canEditOwn(t);
  const isEditing = c.editing === key;
  const [text, setText] = useState(m.body);
  const name = c.nameOf(m.author);
  const edited = kind === "c" && Boolean((m as Thread).editedAt);
  return (
    <div className="msg flex gap-1.5">
      <Avatar name={name} color={personColor(name)} size={20} />
      <div className="mb flex-1 min-w-0">
        <div className="mh flex items-center gap-1.5 min-h-5">
          <b className="font-medium">{name}</b><small className={cx(small, "min-w-0 truncate")}>{ago(m.at)}{edited ? " · edited" : ""}{m.orig ? ` · Originally by ${m.orig.name ?? "someone else"}` : ""}</small>
          <span className="flex-1" />
          {own && open && !isEditing && (
            <ButtonMenu label="More for this comment" placement="bottom end" items={[
              { id: "edit", label: "Edit", data: { edit: key }, run: () => { setText(m.body); c.setEditing(key); } },
              "-",
              { id: "delete", label: "Delete", danger: true, data: { delete: key }, run: () => c.edit(key, null) },
            ]}>
              <Tool dim small data-comment-more={key} aria-label="More for this comment" data-info="Edit or delete your comment" className="!h-5 !min-w-5 !px-1 -my-0.5"><Icon name="dots" /></Tool>
            </ButtonMenu>
          )}
        </div>
        {isEditing ? <>
          <MentionBox c={c} className={cx(textarea, "min-h-[4.5em]")} id="edit-body" rows={3} autoFocus value={text}
            onChange={setText} onSend={() => c.edit(key, text)} onCancel={() => c.setEditing(null)} />
          <div className="acts flex gap-1.5 justify-end">
            <Push small data-edit-cancel onPress={() => c.setEditing(null)}>Cancel</Push>
            <Push small primary data-edit-save={key} onPress={() => c.edit(key, text)}>Save</Push>
          </div>
        </> : m.body && <p className="mt-0.5 mb-0 whitespace-pre-wrap [overflow-wrap:anywhere]">{withMentions(m.body, m.mentions.map((id) => c.nameOf(id)), c.search.trim())}</p>}
        {m.voice && !isEditing && <VoiceNote c={c} v={m.voice} k={key} />}
      </div>
    </div>
  );
}

const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Highlights the @Names this message names (longest first, so @Ana Silva wins over @Ana) and the words Find looks for. */
function withMentions(body: string, names: string[], find = "") {
  const list = [...new Set(names)].filter((n) => n && n !== "Someone").sort((a, b) => b.length - a.length);
  const hits = (text: string, key: number) => !find ? text : text.split(new RegExp(`(${escapeRe(find)})`, "giu")).map((part, i) =>
    i % 2 ? <mark key={`${key}.${i}`} className="find-hit bg-yellow/35 text-text rounded-1">{part}</mark> : part);
  if (!list.length) return hits(body, 0);
  const re = new RegExp(`(@(?:${list.map(escapeRe).join("|")}))`, "giu");
  return body.split(re).map((part, i) => i % 2 ? <span key={i} className="mention text-accent">{part}</span> : hits(part, i));
}

/**
 * Chat | Pins · N | Notes under the panel's title (Leo 2026-11-30, the chat page's recs 1 and 4; Notes 2026-10-29,
 * Logic's Project Notes). N counts the open pins.
 */
function CommentsTabs({ c }: { c: Collab }) {
  const open = c.threads().filter((t) => !t.resolved && !t.askedIn && t.anchor.k !== "song").length;
  const info = { chat: "The whole project's conversation, and asking the agent", pins: "Comments and agent edits on a clip, a track or some bars, in timeline order",
    notes: "One text for the whole project that everyone edits: lyrics, credits, mics, delivery specs, to-dos" };
  return (
    <Seg role="group" aria-label="Chat, Pins or Notes" className="mx-2.5 mb-1.5">
      {(["chat", "pins", "notes"] as const).map((t) => (
        <Button key={t} id={`comments-tab-${t}`} aria-pressed={c.commentsTab === t} onPress={() => c.setCommentsTab(t)} className={cx("flex-1", segItemSm, c.commentsTab === t && segOn)}
          data-info={info[t]}>
          {t === "chat" ? "Chat" : t === "pins" ? (open ? `Pins · ${open}` : "Pins") : "Notes"}
        </Button>
      ))}
    </Seg>
  );
}

/** One shared text for the project, edited live by everyone who can edit; Stems exports write it into Session info.txt. */
function Notes({ c }: { c: Collab }) {
  const { model } = useApp();
  // The field keeps its own copy, so a keystroke shows at once; typing goes to the doc as the change from it,
  // and a collaborator's typing comes back in through the doc (two people at once keep both).
  const [text, setText] = useState(() => c.notes());
  const ref = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    setText(c.notes());
    const sub = model.doc.getText("notes").subscribe(() => {
      const el = ref.current, at = el && document.activeElement === el ? [el.selectionStart, el.selectionEnd] as const : null;
      const next = c.notes();
      setText((cur) => (cur === next ? cur : next));
      if (at && el) requestAnimationFrame(() => { if (el.value === next) el.setSelectionRange(Math.min(at[0], next.length), Math.min(at[1], next.length)); });
    });
    return () => sub();
  }, [model, c]);
  const edit = c.canEditProject();
  return (
    <>
      <PanelHead c={c} title="Notes" />
      <CommentsTabs c={c} />
      <div className="flex-1 min-h-0 flex flex-col gap-1.5 px-2.5 pb-3">
        <textarea ref={ref} id="project-notes" aria-label="Project notes" value={text} readOnly={!edit}
          placeholder={edit ? "Lyrics, credits, the mic list, delivery specs, to-dos…" : "No notes yet."}
          onChange={(e) => { const v = e.target.value; c.typeNotes(text, v); setText(v); }}
          onKeyDown={(e) => e.stopPropagation()}
          className={cx(fieldClass.replace("h-ctl ", ""), "flex-1 min-h-0 w-full resize-none px-2 py-1.5 leading-[1.45] overflow-y-auto")} />
        <p className={cx(small, "m-0")}>{edit ? "Everyone in the project sees this as you type. Stems exports put it in Session info.txt." : "Only people who can edit the project change these notes."}</p>
      </div>
    </>
  );
}

function History({ c }: { c: Collab }) {
  // Editors get two tabs: this tab's undo steps and the saved versions (Leo 2026-10-29, design A).
  const tabs = c.canEditProject();
  const tab = tabs ? c.historyTab : "versions";
  return (
    <>
      <PanelHead c={c} title={tabs ? "History" : "Version History"}>
        {c.canEditProject() && <Push small data-save-version onPress={() => c.saveVersion()}>Save Version…</Push>}
      </PanelHead>
      {tabs && (
        <Seg role="group" aria-label="History" className="mx-2.5 mb-1.5">
          {(["undo", "versions"] as const).map((t) => (
            <Button key={t} id={`history-${t}`} aria-pressed={tab === t} onPress={() => c.setHistoryTab(t)} className={cx("flex-1", segItemSm, tab === t && segOn)}
              data-info={t === "undo" ? "Your undo steps in this tab, to go back or forward to" : "Every saved version of the project, and going back to one"}>
              {t === "undo" ? "Undo" : "Versions"}
            </Button>
          ))}
        </Seg>
      )}
      {tab === "undo" ? <UndoList /> : <Versions c={c} />}
    </>
  );
}

const clock = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

/**
 * The Undo History list, as Pro Tools' window and Logic's list: newest on
 * top, steps Redo can put back grayed above the "Now" line. A click goes back
 * (or forward) to just after that step. Name and time only, as Versions.
 */
function UndoList() {
  const { undo, undoTo } = useApp();
  useSyncExternalStore(undo.subscribe, undo.get);
  const { undo: back, redo } = undo.steps();
  const row = (id: number | null, name: string, at: number, kind: "redo" | "now" | "back" | "start", n: number) => (
    <Button key={id ?? "start"} data-step={id ?? "start"} onPress={() => undoTo(id)}
      data-info={kind === "now" ? `${name}: where the project is now` : kind === "redo" ? `Click to redo up to “${name}”: ${n === 1 ? "1 step" : `${n} steps`}`
        : kind === "start" ? `Click to undo all ${n === 1 ? "1 step" : `${n} steps`} made in this tab` : `Click to go back to just after “${name}”: undoes ${n === 1 ? "1 step" : `${n} steps`}`}
      className={cx("undo-step w-full flex items-baseline gap-2 px-[9px] py-[5px] border-0 rounded-2 text-left text-base cursor-default",
        kind === "redo" ? "redo bg-transparent text-text3" : kind === "start" ? "bg-transparent text-text2 text-sm" : "bg-panel text-text",
        kind === "now" && "now shadow-[inset_2px_0_0_var(--color-accent)]")}>
      <span className="flex-1 [overflow-wrap:anywhere]">{name}</span>
      <span className={cx("text-xs flex-none", kind === "redo" ? "text-text3" : "text-text2")}>{clock(at)}</span>
    </Button>
  );
  return (
    <>
      <div id="undo-list" className="pb flex-1 overflow-auto px-2.5 pt-0.5 pb-3 flex flex-col gap-0.5">
        {[...redo].reverse().map((s, i) => row(s.id, s.name, s.at, "redo", redo.length - i))}
        {/* "Now": where the song is; what's above it, Redo can put back. */}
        <div className="relative h-px bg-accent my-1 flex-none" aria-hidden>
          <span className="absolute right-0 -top-[7px] px-1 bg-side text-micro text-accent leading-[14px]">Now</span>
        </div>
        {[...back].reverse().map((s, i) => row(s.id, s.name, s.at, i === 0 ? "now" : "back", i))}
        {row(null, "Opened in this tab", undo.since, "start", back.length)}
        {!back.length && !redo.length && <p className={cx(small, "my-2 px-1")}>Your edits will show here. Click one to go back to it.</p>}
      </div>
      <p className={cx(small, "flex-none m-0 px-3 pb-3")}>Your own edits in this tab, up to 200. To go further back, use Versions.</p>
    </>
  );
}

function Versions({ c }: { c: Collab }) {
  const { copy } = useApp();
  const list = c.versions.filter((v) => !c.namedOnly || v.kind === "named");
  return (
    <>
      <Checkbox className="check px-3 pb-1.5 text-text2 text-sm" data-named="" isSelected={c.namedOnly} onChange={(on) => c.setNamedOnly(on)}>
        Named versions only
      </Checkbox>
      <div className={panelBody}>
        {list.map((v) => (
          <div key={v.id} className={cx(card, "version gap-1", v.kind)}>
            <div className="vt">{v.kind === "named" ? <b className="font-medium">{v.name ?? ""}</b> : v.kind === "restore" ? <b className="font-medium">{v.name ?? "Restored"}</b> : <span>{whenAt(v.at)}</span>}</div>
            {/* Who and when only (Leo 2026-10-27): an edit count says little. */}
            <small className={small}>{v.kind === "auto" ? "" : `${whenAt(v.at)} · `}{v.waiting === "local" ? "Only on this computer" : v.waiting ? "Waiting to upload" : v.authors.length ? v.authors.join(", ") : v.summary.split(":")[0]}</small>
            {v.note && <p className="my-0.5 text-text2">{v.note}</p>}
            {/* Saved here with no network (../../outbox.ts): Preview and Restore once it's up. */}
            {!v.waiting && <div className="acts flex gap-1.5 justify-end">
              <a className={cx(pushClass({ small: true }), "no-underline inline-flex items-center")} href={c.previewUrl(v.id)}>Preview</a>
              {c.canEditProject() && <Push small data-restore={v.id} onPress={() => c.restore(v.id)}>Restore</Push>}
              {c.canEditProject() && (
                <ButtonMenu label="More for this version" placement="bottom end" items={[
                  { id: "bring", label: "Bring Back Tracks…", data: { "version-bring": v.id }, run: () => copy.bringBack(v.id) },
                  { id: "rename", label: "Rename Version…", data: { "version-rename": v.id }, run: () => c.renameVersion(v.id) },
                  "-",
                  { id: "delete", label: "Delete Version…", danger: true, data: { "version-delete": v.id }, run: () => c.deleteVersion(v.id) },
                ]}>
                  <Tool dim small data-version-more={v.id} aria-label="More for this version" data-info="Bring back tracks from this version, rename it or delete it"><Icon name="dots" /></Tool>
                </ButtonMenu>
              )}
            </div>}
          </div>
        ))}
        {!list.length && <p className={cx(small, "my-3")}>No versions yet. One is saved 2 minutes after people stop editing.</p>}
      </div>
    </>
  );
}

/**
 * Comment pins (PUX-131). On a track (Leo 2026-11-30, rec 2 of the chat page): the author's dot at its start on that
 * track, a line to its end, and a click opens its card right there. With no track shown for it: on the ruler.
 */
export function Pins() {
  const { ui, collab, layout } = useApp();
  useSignal(ui);
  useSignal(layout); // a track height being dragged moves the dots
  const c = collab();
  useSignal(c?.view ?? ui);
  const v = c?.lastView();
  if (!c || c.preview) return null;
  const rows = c.rows();
  // Numbered as in the panel, whole-song comments included (they have no pin).
  const all = v ? c.threads() : [];
  const list = all.filter((t) => !t.resolved && t.anchor.k !== "song");
  // A track's pin line, under the ruler (null: no track, or it isn't shown).
  const rowY = (track: string | null | undefined) => {
    const row = track ? rows.find((r) => r.kind === "track" && r.trackId === track) : undefined;
    return row ? row.y + 3 : null;
  };
  const lane = list.filter((t) => rowY(c.trackOf(t.anchor)) !== null), ruler = list.filter((t) => rowY(c.trackOf(t.anchor)) === null);
  // Where the comment being written will sit (C6).
  const draft = v && c.draft && c.draft.k !== "song" ? (() => {
    const x = c.tickOf(c.draft!) * v.pxPerTick, end = c.endOf(c.draft!);
    return { x, w: end === null ? 0 : Math.max(1, end * v.pxPerTick - x), y: rowY(c.trackOf(c.draft!)) };
  })() : null;
  // The card open beside its pin (PinCard keeps it in view).
  const open = v && c.openIn === "pin" ? all.find((t) => t.id === c.openThread) : undefined;
  const card = open && v ? { x: c.tickOf(open.anchor) * v.pxPerTick, y: rowY(c.trackOf(open.anchor)) ?? 2 } : null;
  return (
    <>
      {/* In song pixels, moved by --sx and --sy as the view scrolls (collab.ts frame); the pins on the tracks are clipped under the ruler. */}
      <div id="pins" className="absolute inset-0 pointer-events-none overflow-hidden" style={v ? pinShift(v) as React.CSSProperties : undefined}>
        <div className="absolute inset-0" style={{ transform: "translateX(var(--sx))" }}>
          {v && ruler.map((t) => {
            const n = all.indexOf(t) + 1;
            const x = c.tickOf(t.anchor) * v.pxPerTick, end = c.endOf(t.anchor);
            const color = personColor(c.nameOf(t.author));
            return [
              // A range: a band on the ruler.
              end !== null && <span key={`${t.id}.span`} className="pin-span absolute top-[23px] h-3 opacity-35 rounded-1" style={{ left: x, width: Math.max(1, end * v.pxPerTick - x), background: color }} />,
              <Tip key={t.id} text={`${c.nameOf(t.author)}: ${spoken(t.body, t.voice).slice(0, 80)}`}><Button data-thread={t.id} aria-label={`Comment ${n} by ${c.nameOf(t.author)}`} onPress={() => c.openPin(t.id)}
                className={cx("pin absolute top-5 -translate-x-1/2 pointer-events-auto min-w-[18px] h-ctl-xs px-1 border-0 rounded-[9px_9px_9px_2px] text-ink text-micro font-medium shadow-[0_1px_3px_rgba(0,0,0,0.5)]",
                  c.openThread === t.id && "on outline-2 outline-solid outline-white")}
                style={{ left: x, background: color }}>{n}{t.anchor.piece?.k === "spot" && <span aria-hidden data-pin-spot className="inline-block ml-0.5 w-[7px] h-[5px] border border-current rounded-[1px] align-[0px]" />}</Button></Tip>,
            ];
          })}
          {v && draft && draft.y === null && <>
            {draft.w > 0 && <span id="draft-span" className="pin-span absolute top-[23px] h-3 bg-accent opacity-40 rounded-1" style={{ left: draft.x, width: draft.w }} />}
            <span id="draft-pin" className="pin absolute top-5 -translate-x-1/2 min-w-[18px] h-ctl-xs px-1 rounded-[9px_9px_9px_2px] bg-accent text-white text-xs font-medium leading-[18px] text-center outline-2 outline-dashed outline-white/70" style={{ left: draft.x }}>+</span>
          </>}
        </div>
        <div className="absolute inset-x-0 bottom-0 overflow-hidden" style={{ top: RULER_H }}>
          <div className="absolute inset-0" style={{ transform: "translate(var(--sx), var(--sy))" }}>
            {v && lane.map((t) => {
              const y = rowY(c.trackOf(t.anchor))!;
              const n = all.indexOf(t) + 1, who = c.nameOf(t.author);
              const x = c.tickOf(t.anchor) * v.pxPerTick, end = c.endOf(t.anchor);
              const color = personColor(who);
              return [
                end !== null && <span key={`${t.id}.line`} className="pin-line absolute h-0.5 opacity-80" style={{ left: x, top: y + 8, width: Math.max(1, end * v.pxPerTick - x), background: color }} />,
                <Tip key={t.id} text={`${who}: ${spoken(t.body, t.voice).slice(0, 80)}`}><Button data-thread={t.id} data-lane-pin aria-label={`Comment ${n} by ${who}`} onPress={() => c.openPin(t.id)}
                  data-info={`${who}'s ${t.agent ? "edit" : "comment"}: click to open it here`}
                  className={cx("pin absolute -translate-x-1/2 pointer-events-auto size-[18px] p-0 border-0 rounded-full text-ink text-micro font-medium leading-[18px] text-center shadow-[0_1px_3px_rgba(0,0,0,0.6)]",
                    c.openThread === t.id && c.openIn === "pin" && "on outline-2 outline-solid outline-white")}
                  style={{ left: x, top: y, background: color }}>{who.charAt(0).toUpperCase()}</Button></Tip>,
              ];
            })}
            {v && draft && draft.y !== null && <>
              {draft.w > 0 && <span className="pin-line absolute h-0.5 bg-accent" style={{ left: draft.x, top: draft.y + 8, width: draft.w }} />}
              <span id="draft-pin" className="pin absolute -translate-x-1/2 size-[18px] rounded-full bg-accent text-white text-xs font-medium leading-[18px] text-center outline-2 outline-dashed outline-white/70" style={{ left: draft.x, top: draft.y }}>+</span>
            </>}
            {open && card && <PinCard c={c} t={open} n={all.indexOf(open) + 1} at={card} />}
          </div>
        </div>
      </div>
      {c.commentMode && (
        <div id="comment-hint" className="absolute left-1/2 top-12 -translate-x-1/2 flex items-center gap-2.5 bg-panel/95 text-text pl-3 pr-1.5 py-1.5 rounded-2 text-sm shadow-pop pointer-events-none whitespace-nowrap">
          <span>Click a clip or a spot on the timeline, or drag across a range. Esc cancels.</span>
          <Push small data-song-comment className="pointer-events-auto" onPress={() => c.startSongComment()}>Comment on Whole Project</Push>
        </div>
      )}
    </>
  );
}

/** "Tick, bars 1–4" for a place on a track. */
function barsText(model: ReturnType<typeof useApp>["model"], track: string | null, s: number, e: number | null): string {
  const map = model.tempoMap(), a = Math.round(map.barAt(s)) + 1, b = e === null ? a : Math.round(map.barAt(e));
  return `${track ? `${model.track(track)?.name ?? "a track"}, ` : ""}${b > a ? `bars ${a}–${b}` : `bar ${a}`}`;
}

/**
 * An agent's runs from a terminal as one Chat entry (rec 5): its name and when, then the list of what changed with
 * one Listen, Before / After, Revert All and Keep All.
 */
function AgentRuns({ c, x }: { c: Collab; x: Extract<ChatEntry, { kind: "agent" }> }) {
  const name = agentName(`agent:${x.by}`);
  const at = Math.max(x.at, ...x.edits.map((e) => e.at));
  return (
    <div className={cx("agent-runs", chatEdits)} data-agent-runs={x.id} data-chat-msg={x.id}>
      <div className="mh flex items-center gap-1.5 min-h-4">
        <b className="font-medium">{name}</b><small className={small}>{chatTime(at)}{x.edits.length > 1 ? ` · ${x.edits.length} runs` : ""}</small>
      </div>
      <EditGroup c={c} edits={x.edits} pins={x.pins} />
    </div>
  );
}

/**
 * What an agent changed for one ask, as one list (rec 5): each thing once, the pins it left on the tracks (rec 3, a
 * click opens that pin's card), and Listen, Before / After, Revert All, Keep All. Each pin keeps its own Revert and
 * Keep, so one sound can stay and another go.
 */
function EditGroup({ c, edits, pins, comment }: { c: Collab; edits: AgentEdit[]; pins: Thread[]; comment?: string }) {
  const { model } = useApp();
  const said = edits.map((e) => (e.build ? { phrases: [`Made the project (${e.build} steps)`], steps: [e.what], n: 1 } : sayEdit(e.what, model)));
  const rows = [...new Set(said.flatMap((x) => x.phrases))];
  const [all, setAll] = useState(false);
  const MAX = 6;
  return (
    <div className="agent-edits flex flex-col gap-1" data-agent-edits={edits.map((e) => e.id).join(" ")}>
      <div className="indent flex flex-col gap-1 pl-[26px]">
      <ul className="m-0 p-0 list-none flex flex-col gap-0.5 [overflow-wrap:anywhere]">
        {(all ? rows : rows.slice(0, MAX)).map((r) => <li key={r} className="pl-2 relative before:content-[''] before:absolute before:left-0 before:top-[0.6em] before:size-[3px] before:rounded-full before:bg-text2">{r}</li>)}
      </ul>
      {rows.length > MAX && <Button className={cx(linkBtn, "self-start")} data-agent-more onPress={() => setAll(!all)}>{all ? "Show Fewer" : `Show ${rows.length - MAX} More`}</Button>}
      {pins.length > 0 && <div className="flex flex-wrap gap-x-2 gap-y-0.5">
        {pins.map((p) => <Button key={p.id} className={linkBtn} data-pin-link={p.id} onPress={() => c.openPin(p.id)}
          data-info="Opens this edit's pin on the track">{barsText(model, c.trackOf(p.anchor), c.tickOf(p.anchor), c.endOf(p.anchor))} ›</Button>)}
      </div>}
      </div>
      <AgentActions edits={edits} steps={said.flatMap((x) => x.steps)} n={said.reduce((k, x) => k + x.n, 0)} comment={comment} />
    </div>
  );
}

/**
 * A pin's card in place (rec 2): level with the pin, moved up as far as it takes to stay above the timeline's foot,
 * never over the ruler; taller than the room, it scrolls.
 */
function PinCard({ c, t, n, at }: { c: Collab; t: Thread; n: number; at: { x: number; y: number } }) {
  const ref = useRef<HTMLDivElement>(null);
  const [h, setH] = useState(0);
  // The view scrolls without a render (Collab.frame moves the layer): follow it here, a frame at a time while open.
  const [view, setView] = useState(() => c.lastView());
  useLayoutEffect(() => {
    let raf = 0;
    const tick = () => {
      const v = c.lastView();
      setView((o) => (o && v && o.scrollTick === v.scrollTick && o.scrollY === v.scrollY && o.width === v.width && o.height === v.height ? o : v));
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [c]);
  useLayoutEffect(() => { const el = ref.current; if (el && el.offsetHeight !== h) setH(el.offsetHeight); });
  if (!view) return null;
  // Right of the pin, or left of it near the window's right edge; level with it, moved up to stay above the foot.
  const W = 300, left0 = view.scrollTick * view.pxPerTick, room = (ref.current?.parentElement?.parentElement?.clientWidth ?? view.width);
  const left = at.x - left0 + 14 + W < room ? Math.max(at.x + 14, left0 + 4) : Math.max(at.x - 14 - W, left0 + 4);
  const H = (ref.current?.parentElement?.parentElement?.clientHeight ?? view.height - RULER_H), max = Math.max(120, H - 8);
  const top = Math.max(view.scrollY + 4, Math.min(at.y, view.scrollY + H - 4 - Math.min(h, max)));
  return (
    <div ref={ref} id="pin-card" className="absolute w-[300px] overflow-auto pointer-events-auto rounded-2 shadow-pop" style={{ left, top, maxHeight: max, visibility: h ? undefined : "hidden" }}
      onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); c.closePin(); } }}>
      <ThreadCard c={c} t={t} n={n} inPlace />
    </div>
  );
}

/**
 * Listen, Before / After, Revert and Keep on agents' edits (../agentEdits.ts): one run on its pin, or every run of
 * an ask in the Chat (Revert All, Keep All). Listen loops the bars they changed and plays; Before plays the project
 * without them, in place and unsaved (st.tryEdit for what's heard, st.notesOver for the notes shown), After as it
 * is; both flip while playing (live agent edits 3). Revert or Keep takes them off the list.
 */
function AgentActions({ edits, steps, n, comment }: { edits: AgentEdit[]; steps: string[]; n: number; comment?: string }) {
  const app = useApp();
  const { st, act, model, ui } = app;
  const places = edits.flatMap((e) => editPlaces(model.doc, model, e));
  const key = edits.map((e) => e.id).join(" ");
  const before = st.notesOver?.key === key;
  const hear = (prior: boolean) => {
    st.notesOver = prior ? { key, map: notesBeforeAll(model, edits) } : null;
    st.tryEdit = prior ? { edit: edits, key, model: withoutEdit(model, edits), at: JSON.stringify(model.doc.frontiers()) } : null;
    act.invalidate(); ui.bump();
  };
  const listen = () => {
    // Main's or a return's settings have no bars of their own: Listen plays from where you are.
    if (!places.length) { if (!app.playing()) act.play(); return; }
    const a = Math.min(...places.map((x) => x.s)), b = Math.max(...places.map((x) => x.e));
    act.setLoop(a, b); act.locate(a); act.play();
  };
  const done = () => { if (before) { st.notesOver = null; st.tryEdit = null; } act.invalidate(); ui.bump(); };
  // The command lines behind the short lines (Leo 2026-11-30, "no need to say each detail"): only when asked for.
  const [showSteps, setShowSteps] = useState(false);
  const hasSteps = steps.length > 1 || edits.length > 1 || steps[0] !== sayEdit(edits[0].what, model).say;
  const many = edits.length > 1;
  const keep = () => {
    keepEdits(app.projectId(), edits.map((e) => e.id));
    for (const e of edits) noteDecision(model.doc, { kind: "keep", edit: e.id, by: e.by, what: e.what, at: Date.now(), ...(comment ? { comment } : {}) });
    model.doc.commit(); done();
  };
  return (
    <>
    {hasSteps && <div className="agent-steps indent flex flex-col items-start gap-0.5 pl-[26px]">
      <Button className={linkBtn} data-agent-steps={key} aria-expanded={showSteps} onPress={() => setShowSteps(!showSteps)}
        data-info="The commands the agent ran">{showSteps ? "Hide Steps" : n > 1 ? `Show ${n} Steps` : "Show Step"}</Button>
      {showSteps && <ol className={cx("m-0 p-0 list-none text-text2 [overflow-wrap:anywhere]", small)}>{steps.map((x, i) => <li key={i}>{x}</li>)}</ol>}
    </div>}
    <div className="acts indent flex flex-wrap items-center gap-1.5 pl-[26px]">
      <Push small data-agent-listen={key} onPress={listen}>Listen</Push>
      <Seg role="radiogroup" aria-label="Hear before or after the agent's edit" className="w-fit">
        {[false, true].map((prior) => (
          <button key={String(prior)} type="button" role="radio" aria-checked={before === prior} data-agent-hear={prior ? "before" : "after"}
            className={cx(segItemSm, before === prior && segOn)} onClick={() => hear(prior)}>{prior ? "Before" : "After"}</button>
        ))}
      </Seg>
      <span className="flex-1" />
      {app.canEdit() && <>
        <Push small data-agent-revert={key} onPress={() => { app.toast(revertAgentEdits(app, [...edits].sort((a, b) => b.order - a.order))); done(); }}>{many ? "Revert All" : "Revert"}</Push>
        <Push small data-agent-keep={key} onPress={keep}>{many ? "Keep All" : "Keep"}</Push>
      </>}
    </div>
    </>
  );
}
