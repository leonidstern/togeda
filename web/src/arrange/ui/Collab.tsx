// Banner, comments and history panel, ruler pins and the sign-in sheet
// (product-ux.md sections 3, 10 and 11). State and actions: ../collab.ts.

import { useState } from "react";
import { Button, Tab, TabList, Tabs } from "react-aria-components";
import { ago, homeUrl, signInWithGoogle } from "../../account";
import { personColor } from "../../palette";
import { ShareDialog } from "../../ShareDialog";
import { useSignal } from "../../ui/store";
import { Avatar, Checkbox, cx, fieldClass, Push, pushClass, Sheet, sheetBody, sheetH2, Tip, Tool } from "../../ui/kit";
import { RULER_H } from "../canvas";
import type { Collab, Thread } from "../collab";
import { whenAt } from "../browser";
import { useApp } from "./ctx";

const small = "text-text2 text-[11px]";
const linkBtn = "border-0 bg-transparent text-accent px-0.5 text-[11px]";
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
    <div id="collab-banner" className="flex-none flex items-center gap-2.5 px-3 py-1.5 bg-seg border-b border-line text-[12px]">
      {b.kind === "preview" && <>
        <span>{b.text}</span><span className="flex-1" />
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
      {b.kind === "review" && <>
        <span id="review-banner">{b.text}</span><span className="flex-1" />
        {c.reviewer?.newer && <a className={cx(pushClass({ small: true, primary: true }), "no-underline inline-flex items-center")} href={`/r/${c.reviewer.newer.token}`}>Open v{c.reviewer.newer.n}</a>}
      </>}
    </div>
  );
}

export function CollabSheets({ project }: { project: string }) {
  const { ui, collab, model, act, picture } = useApp();
  useSignal(ui);
  const c = collab();
  if (!c) return null;
  return (
    <>
      <ShareDialog project={project} isOpen={c.shareOpen} onOpenChange={c.setShareOpen} onChange={c.reloadInfo} initial={c.info}
        review={c.canEditProject() ? { reviews: c.reviews, hasPicture: !!model.videoCopy(), pictureUnshared: !!model.video() && !model.videoCopy(),
          sharePicture: () => picture.edit.openShare(), tab: c.shareTab, setTab: c.setShareTab, job: c.reviewJob, sent: c.reviewSent,
          clearSent: () => c.setReviewSent(null), send: act.sendReview, setOff: c.setReviewerOff } : undefined} />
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
        <p className="msg my-3 text-[12px] min-h-4 text-text2" role="status">{msg}</p>
        <div className="foot flex gap-2 justify-end items-center"><Push slot="close">Cancel</Push></div>
      </div>
    </Sheet>
  );
}

export function SidePanel() {
  const { ui, collab } = useApp();
  useSignal(ui);
  const c = collab();
  if (!c || !c.panel) return null;
  return (
    <aside id="panel" className="w-[300px] flex-none flex flex-col bg-side border-l border-line min-h-0">
      {c.panel === "comments" ? <Comments c={c} /> : <History c={c} />}
    </aside>
  );
}

function PanelHead({ c, title, children }: { c: Collab; title: string; children?: React.ReactNode }) {
  return (
    <div className="ph flex items-center gap-1.5 pt-2.5 pr-2.5 pb-1.5 pl-3">
      <h2 className="m-0 text-[13px] font-medium">{title}</h2><span className="flex-1" />
      {children}
      <Tool data-close aria-label="Close" className="close !text-text2 !min-w-6 !h-6" onPress={() => c.closePanel()}>✕</Tool>
    </div>
  );
}

const panelBody = "pb flex-1 overflow-auto px-2.5 pt-1.5 pb-4 flex flex-col gap-2";
const card = "rounded-lg bg-head px-[9px] py-2 flex flex-col";

function Comments({ c }: { c: Collab }) {
  const all = c.threads();
  const me = c.myId();
  const list = all.filter((t) => c.filter === "resolved" ? t.resolved : c.filter === "mine" ? t.author === me || t.replies.some((r) => r.author === me)
    : c.filter === "reviewers" ? t.review && !t.resolved : !t.resolved);
  // The team's Reviewers tab, once something was sent for review.
  const filters = ["open", "resolved", "mine", ...(!c.reviewer && c.reviews.length ? ["reviewers" as const] : [])] as const;
  const label = { open: "Open", resolved: "Resolved", mine: "Mine", reviewers: "Reviewers" };
  return (
    <>
      <PanelHead c={c} title="Comments">
        {c.canComment() && <Push small data-new-comment onPress={() => c.setCommentMode(true)}>+ Comment</Push>}
      </PanelHead>
      <Tabs selectedKey={c.filter} onSelectionChange={(k) => c.setFilter(k as typeof c.filter)}>
        <TabList aria-label="Show" className="seg-sm flex gap-0.5 p-0.5 mx-2.5 mb-1.5 rounded-[7px] bg-seg">
          {filters.map((f) => (
            <Tab key={f} id={f} data-cfilter={f} className={({ isSelected }) => cx("flex-1 h-ctl-sm rounded-[5px] text-[12px] grid place-items-center outline-none", isSelected && "bg-sel")}>
              <span className="lbl">{label[f]}</span>
            </Tab>
          ))}
        </TabList>
      </Tabs>
      <div className={panelBody}>
        {!c.canComment() && <p className={cx(small, "my-[11px]")}>{c.signed ? "You can read comments. Ask for comment access to add yours." : "Sign in to add comments."}</p>}
        {c.draft && <Draft c={c} />}
        {list.map((t) => <ThreadCard key={t.id} c={c} t={t} n={all.indexOf(t) + 1} />)}
        {!list.length && !c.draft && <p className={cx(small, "my-[11px]")}>{c.filter !== "open" ? "Nothing here."
          : c.reviewer ? "No comments yet. Press C, or + Comment, then click the mix where something should change." : "No open comments. Press C, then click the timeline."}</p>}
      </div>
    </>
  );
}

/** Enter sends and Shift+Enter starts a new line, as in chat apps; Esc cancels (C6). */
const sendKeys = (fn: () => void, cancel: () => void) => (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
  if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); fn(); }
  if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); cancel(); }
};

function Draft({ c }: { c: Collab }) {
  const [body, setBody] = useState("");
  const post = () => c.post(body);
  return (
    <div className={cx(card, "thread new gap-1.5 shadow-[inset_0_0_0_1px_rgba(255,255,255,0.05)]")}>
      <div className={cx("where flex items-center gap-1.5", small)}>{c.fmtPos(c.tickOf(c.draft!))}{c.trackName(c.trackOf(c.draft!))}</div>
      <textarea className={cx(textarea, "min-h-[4.5em]")} id="draft-body" rows={3} placeholder="Add a comment…" maxLength={4000} autoFocus
        value={body} onChange={(e) => { setBody(e.target.value); grow(e.target); }} onKeyDown={sendKeys(post, () => c.cancelDraft())} />
      <div className="acts flex gap-1.5 justify-end">
        <Push small data-cancel-draft onPress={() => c.cancelDraft()}>Cancel</Push>
        <Push small primary data-post onPress={post}>Comment</Push>
      </div>
    </div>
  );
}

function ThreadCard({ c, t, n }: { c: Collab; t: Thread; n: number }) {
  const open = c.openThread === t.id;
  const canResolve = c.canResolve(t);
  const [reply, setReply] = useState("");
  const send = () => { c.reply(t.id, reply); setReply(""); };
  return (
    <div data-open-thread={t.id}
      className={cx(card, "thread gap-1.5", open ? "open shadow-[inset_0_0_0_1px_rgba(255,255,255,0.22)]" : "shadow-[inset_0_0_0_1px_rgba(255,255,255,0.05)]", t.resolved && "resolved opacity-70")}
      onClick={(e) => { if (!(e.target as HTMLElement).closest("button, textarea, a")) c.toggleThread(t.id); }}>
      <div className={cx("where flex items-center gap-1.5", small)}>
        <span className="num min-w-4 h-4 rounded-lg bg-ctl text-text grid place-items-center text-[10px] font-medium">{n}</span>
        {c.fmtPos(c.tickOf(t.anchor))}{t.review && !c.reviewer ? ` · Review v${t.review.n}` : c.trackName(c.trackOf(t.anchor))}{c.clipGone(t.anchor) && <> · <i>Clip deleted</i></>}
        <span className="flex-1" />
        {canResolve ? <Button className={linkBtn} data-resolve={t.id} onPress={() => c.resolve(t.id)}>{t.resolved ? "Reopen" : "Resolve"}</Button>
          : t.resolved && <small>Resolved</small>}
      </div>
      <Message c={c} t={t} id={t.id} author={t.author} at={t.at} body={t.body} edited={Boolean(t.editedAt)} kind="c" open={open} />
      {open ? t.replies.map((r) => <Message key={r.id} c={c} t={t} id={r.id} author={r.author} at={r.at} body={r.body} edited={false} kind="r" open />)
        : t.replies.length > 0 && <div className="more text-[11px] text-accent pl-7">{t.replies.length} repl{t.replies.length === 1 ? "y" : "ies"}</div>}
      {open && c.canComment() && (
        <div className="reply flex gap-1.5 items-end">
          <textarea className={textarea} id="reply-body" rows={1} placeholder="Reply…" maxLength={4000}
            value={reply} onChange={(e) => { setReply(e.target.value); grow(e.target); }} onKeyDown={sendKeys(send, () => { setReply(""); (document.activeElement as HTMLElement | null)?.blur(); })} />
          <Push small primary data-reply={t.id} onPress={send}>Reply</Push>
        </div>
      )}
    </div>
  );
}

function Message({ c, t, id, author, at, body, edited, kind, open }: {
  c: Collab; t: Thread; id: string; author: string; at: number; body: string; edited: boolean; kind: "c" | "r"; open: boolean;
}) {
  const key = `${kind}:${t.id}:${id}`;
  const own = author === c.myId() && c.canComment() && c.canEditOwn(t);
  const isEditing = c.editing === key;
  const [text, setText] = useState(body);
  const name = c.nameOf(author);
  return (
    <div className="msg flex gap-2">
      <Avatar name={name} color={personColor(name)} size={20} />
      <div className="mb flex-1 min-w-0">
        <div className="mh flex items-baseline gap-1.5">
          <b className="font-medium">{name}</b><small className={small}>{ago(at)}{edited ? " · edited" : ""}</small>
          {own && open && !isEditing && <>
            <span className="flex-1" />
            <Button className={linkBtn} data-edit={key} onPress={() => { setText(body); c.setEditing(key); }}>Edit</Button>
            <Button className={linkBtn} data-delete={key} onPress={() => c.edit(key, null)}>Delete</Button>
          </>}
        </div>
        {isEditing ? <>
          <textarea className={cx(textarea, "min-h-[4.5em]")} id="edit-body" rows={3} maxLength={4000} autoFocus value={text}
            onChange={(e) => { setText(e.target.value); grow(e.target); }} onKeyDown={sendKeys(() => c.edit(key, text), () => c.setEditing(null))} />
          <div className="acts flex gap-1.5 justify-end">
            <Push small data-edit-cancel onPress={() => c.setEditing(null)}>Cancel</Push>
            <Push small primary data-edit-save={key} onPress={() => c.edit(key, text)}>Save</Push>
          </div>
        </> : <p className="mt-0.5 mb-0 whitespace-pre-wrap [overflow-wrap:anywhere]">{withMentions(body)}</p>}
      </div>
    </div>
  );
}

function withMentions(body: string) {
  return body.split(/((?:^|\s)@[\w.-]+)/g).map((part, i) => {
    const m = /^(\s?)(@[\w.-]+)$/.exec(part);
    return m ? <span key={i}>{m[1]}<span className="mention text-accent">{m[2]}</span></span> : part;
  });
}

function History({ c }: { c: Collab }) {
  const list = c.versions.filter((v) => !c.namedOnly || v.kind === "named");
  return (
    <>
      <PanelHead c={c} title="Version History">
        {c.canEditProject() && <Push small data-save-version onPress={() => c.saveVersion()}>Save Version…</Push>}
      </PanelHead>
      <Checkbox className="check px-3 pb-1.5 text-text2 text-[12px]" data-named="" isSelected={c.namedOnly} onChange={(on) => c.setNamedOnly(on)}>
        Named versions only
      </Checkbox>
      <div className={panelBody}>
        {list.map((v) => (
          <div key={v.id} className={cx(card, "version gap-[3px]", v.kind)}>
            <div className="vt">{v.kind === "named" ? <b className="font-medium">{v.name ?? ""}</b> : v.kind === "restore" ? <b className="font-medium">{v.name ?? "Restored"}</b> : <span>{whenAt(v.at)}</span>}</div>
            {/* Who and when only (Leo 2026-10-27): an edit count says little. */}
            <small className={small}>{v.kind === "auto" ? "" : `${whenAt(v.at)} · `}{v.authors.length ? v.authors.join(", ") : v.summary.split(":")[0]}</small>
            {v.note && <p className="my-0.5 text-text2">{v.note}</p>}
            <div className="acts flex gap-1.5 justify-end">
              <a className={cx(pushClass({ small: true }), "no-underline inline-flex items-center")} href={c.previewUrl(v.id)}>Preview</a>
              {c.canEditProject() && <Push small data-restore={v.id} onPress={() => c.restore(v.id)}>Restore</Push>}
            </div>
          </div>
        ))}
        {!list.length && <p className={cx(small, "my-[11px]")}>No versions yet. One is saved 2 minutes after people stop editing.</p>}
      </div>
    </>
  );
}

/** Comment pins on the ruler with a dot on the track (PUX-131). */
export function Pins() {
  const { ui, collab } = useApp();
  useSignal(ui);
  const c = collab();
  useSignal(c?.view ?? ui);
  const v = c?.lastView();
  if (!c || c.preview) return null;
  const rows = c.rows();
  const list = v ? c.threads().filter((t) => !t.resolved) : [];
  return (
    <>
      <div id="pins" className="absolute inset-0 pointer-events-none overflow-hidden">
        {v && list.map((t, i) => {
          const x = (c.tickOf(t.anchor) - v.scrollTick) * v.pxPerTick;
          if (x < -12 || x > v.width + 12) return null;
          const track = c.trackOf(t.anchor);
          const row = track ? rows.find((r) => r.kind === "track" && r.trackId === track) : undefined;
          const y = row ? RULER_H + row.y - v.scrollY + 4 : -1;
          const color = personColor(c.nameOf(t.author));
          return [
            <Tip key={t.id} text={`${c.nameOf(t.author)}: ${t.body.slice(0, 80)}`}><Button data-thread={t.id} aria-label={`Comment ${i + 1} by ${c.nameOf(t.author)}`} onPress={() => c.showThread(t.id)}
              className={cx("pin absolute top-5 -translate-x-1/2 pointer-events-auto min-w-[18px] h-[18px] px-1 border-0 rounded-[9px_9px_9px_2px] text-ink text-[10px] font-medium shadow-[0_1px_3px_rgba(0,0,0,0.5)]",
                c.openThread === t.id && "on outline-2 outline-solid outline-white")}
              style={{ left: x, background: color }}>{i + 1}</Button></Tip>,
            y >= RULER_H && <span key={`${t.id}.dot`} className="pin-dot absolute size-1.5 rounded-[3px] -translate-x-1/2 shadow-[0_0_0_1.5px_rgba(0,0,0,0.6)]" style={{ left: x, top: y, background: color }} />,
          ];
        })}
        {v && c.draft && (() => {
          // Where the comment being written will sit (C6).
          const x = (c.tickOf(c.draft) - v.scrollTick) * v.pxPerTick;
          const track = c.trackOf(c.draft);
          const row = track ? rows.find((r) => r.kind === "track" && r.trackId === track) : undefined;
          const y = row ? RULER_H + row.y - v.scrollY + 4 : -1;
          return <>
            <span id="draft-pin" className="pin absolute top-5 -translate-x-1/2 min-w-[18px] h-[18px] px-1 rounded-[9px_9px_9px_2px] bg-accent text-white text-[11px] font-medium leading-[18px] text-center outline-2 outline-dashed outline-white/70" style={{ left: x }}>+</span>
            {y >= RULER_H && <span className="pin-dot absolute size-1.5 rounded-[3px] -translate-x-1/2 bg-accent shadow-[0_0_0_1.5px_rgba(0,0,0,0.6)]" style={{ left: x, top: y }} />}
          </>;
        })()}
      </div>
      {c.commentMode && (
        <div id="comment-hint" className="absolute left-1/2 top-12 -translate-x-1/2 bg-[rgba(44,44,46,0.95)] text-text px-3 py-1.5 rounded-lg text-[12px] shadow-[0_4px_14px_rgba(0,0,0,0.5)] pointer-events-none">
          Click a clip or a spot on the timeline to comment. Esc cancels.
        </div>
      )}
    </>
  );
}
