// Share dialog (product-ux.md section 3.2, PUX-34): invite by email with a
// role, people and their roles, link sharing with Copy and Reset. Used by
// the home page card menu and the arrangement toolbar.
//
// Roles (Leo 2026-10-28): Can edit, Can comment, and Can review for people
// outside the project. A reviewer gets their own link to one version: the
// project page in review mode with the picture and the printed mix only
// (../review/). Inviting the first reviewer of a version makes that mix
// (the arranger's `review.send`); later ones can join a version already sent.

import { useEffect, useRef, useState } from "react";
import { whenAt } from "./arrange/browser";
import type { TeamReview } from "./arrange/collab";
import { api, ApiError, type ProjectInfo } from "./account";
import { inviteReply, projectInfoReply } from "./replies";
import { personColor } from "./palette";
import { Avatar, Checkbox, cx, fieldClass, Push, Select, Sheet, sheetBody, sheetH2, sheetH3 } from "./ui/kit";
import { askConfirm } from "./ui/ask";

// "Can view" is no longer given (Leo 2026-10-28): people in the project comment, people outside it review.
const ROLES = ["editor", "commenter"] as const;
const ROLE_NAME: Record<string, string> = { owner: "Owner", editor: "Can edit", commenter: "Can comment", reviewer: "Can review", viewer: "Can view", link: "Via link" };
const LINK_NAME = { off: "Off: only people you invite", view: "Anyone with the link can view", comment: "Anyone with the link can comment", edit: "Anyone with the link can edit" };

export function linkUrl(project: string, token: string): string {
  return `${location.origin}/p/${project}?link=${token}`;
}

const muted = "text-text2 text-[11px]";
const note = "text-[11px] text-text3";

function RoleSelect({ name, value, onChange, disabled, review }: { name: string; value: string; onChange?: (v: string) => void; disabled?: boolean; review?: boolean }) {
  return <Select name={name} data-name={name} label="Role" value={value} isDisabled={disabled} onChange={(v) => onChange?.(v)}
    options={[...ROLES, ...(review ? ["reviewer" as const] : [])].map((r) => ({ id: r, label: ROLE_NAME[r] }))} />;
}

/** What the arranger gives the Share window for Can review (the home page has none: no mix to make there). */
export type ReviewSender = {
  reviews: TeamReview[];
  hasPicture: boolean;
  /** The project has a picture nobody shared a copy of: reviewers wouldn't see it. */
  pictureUnshared: boolean;
  /** Makes and uploads the mix, then the review for these people; or adds them to the review `to`. Progress in words. */
  send(o: { to: string | null; label: string; days: number; times: string; reviewers: { name: string; email: string; approve: boolean }[] },
    progress: (text: string) => void): Promise<void>;
  setOff(reviewer: string, off: boolean): Promise<void>;
};
export const reviewUrl = (token: string) => `${location.origin}/r/${token}`;
const DAYS = [{ id: "7", label: "7 days" }, { id: "14", label: "14 days" }, { id: "30", label: "30 days" }, { id: "90", label: "90 days" }];

function Person({ color, initial, name, sub, children }: { color: string; initial: string; name: string; sub: string; children: React.ReactNode }) {
  return (
    <div className="person flex gap-2.5 items-center py-[5px]">
      {initial === "@"
        ? <span className="avatar size-6 rounded-full inline-grid place-items-center text-[11px] font-medium flex-none bg-ctl text-text">@</span>
        : <Avatar name={initial} color={color} />}
      <span className="flex-1 min-w-0 flex flex-col">
        <span className="overflow-hidden text-ellipsis whitespace-nowrap">{name}</span>
        <small className={muted}>{sub}</small>
      </span>
      {children}
    </div>
  );
}

/** Last reply per project, so the sheet opens at once and refreshes behind. */
const seen = new Map<string, ProjectInfo>();

export function ShareDialog({ project, isOpen, onOpenChange, onChange, initial, review }: {
  project: string; isOpen: boolean; onOpenChange: (open: boolean) => void; onChange?: () => void;
  /** Info the page already has (the arranger loads it on start). */
  initial?: ProjectInfo | null;
  /** Can review: only where the mix can be made (the arranger). */
  review?: ReviewSender;
}) {
  const [info, setInfo] = useState<ProjectInfo | null>(null);
  const [msg, setMsg] = useState({ text: "", err: false });
  const [email, setEmail] = useState("");
  const [inviteRole, setInviteRole] = useState("editor");
  const [rv, setRv] = useState({ name: "", approve: true, to: "new", label: "", days: "14", times: "" });
  const [sending, setSending] = useState(false);
  const linkRef = useRef<HTMLInputElement>(null);
  const reviewing = inviteRole === "reviewer" && !!review;
  const open = (review?.reviews ?? []).filter((r) => r.expires * 1000 > Date.now());
  const times = rv.times || (review?.hasPicture ? "timecode" : "bars");

  const load = async () => {
    const i = await api(`/v1/projects/${project}`, { project, schema: projectInfoReply });
    seen.set(project, i);
    setInfo(i);
  };

  useEffect(() => {
    if (!isOpen) { setInfo(null); setMsg({ text: "", err: false }); setEmail(""); return; }
    setInfo(seen.get(project) ?? (initial?.id === project ? initial : null));
    load().catch((e) => {
      onOpenChange(false);
      void askConfirm({ title: e instanceof ApiError && e.status === 401 ? "Sign in to share this project." : (e instanceof TypeError ? "Can't open sharing while offline. Check your connection and try again." : "Couldn't open sharing. Try again in a moment."), cancel: null });
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isOpen, project]);

  async function act(fn: () => Promise<unknown>, ok = ""): Promise<boolean> {
    try {
      await fn();
      setMsg({ text: ok, err: false });
      await load();
      onChange?.();
      return true;
    } catch (e) {
      setMsg({ text: "Couldn't save the change. Try again.", err: true });
      return false;
    }
  }

  async function inviteReviewer() {
    const name = rv.name.trim(), mail = email.trim();
    if (!review || sending) return;
    if (!name) { setMsg({ text: "Enter the reviewer's name. The email is optional.", err: true }); return; }
    if (mail && !mail.includes("@")) { setMsg({ text: "Enter an email address, or leave it empty.", err: true }); return; }
    setSending(true);
    try {
      await review.send({ to: rv.to === "new" || !open.some((r) => r.id === rv.to) ? null : rv.to, label: rv.label.trim(), days: Number(rv.days), times,
        reviewers: [{ name, email: mail, approve: rv.approve }] }, (text) => setMsg({ text, err: false }));
      setMsg({ text: `${name} can open the review now. Copy their link below and send it to them.`, err: false });
      setRv({ ...rv, name: "", label: "" });
      setEmail("");
    } catch (e) {
      setMsg({ text: `Couldn't send the review: ${e instanceof Error ? e.message : String(e)}`, err: true });
    } finally { setSending(false); }
  }

  async function invite() {
    if (reviewing) { await inviteReviewer(); return; }
    const to = email.trim();
    if (!to.includes("@")) { setMsg({ text: "Enter an email address.", err: true }); return; }
    let status = "";
    const done = await act(async () => {
      status = (await api(`/v1/projects/${project}/members`, { method: "POST", body: { email: to, role: inviteRole }, project, schema: inviteReply })).status;
    });
    if (done) setMsg({ text: status === "added" ? `${to} can open the project now.` : `Invited ${to}. They join when they sign in with that email; send them the project link.`, err: false });
  }

  function copy() {
    const input = linkRef.current;
    if (!input) return;
    input.select();
    void navigator.clipboard?.writeText(input.value).then(() => setMsg({ text: "Link copied.", err: false }), () => {});
  }

  const owner = info?.role === "owner";
  const canInvite = owner || info?.role === "editor";
  const link = info?.link;

  return (
    <Sheet isOpen={isOpen} onOpenChange={onOpenChange} label="Share" className={cx(review ? "w-[min(560px,calc(100vw-32px))]" : "w-[min(480px,calc(100vw-32px))]")}>
      {!info && (
        <div className={sheetBody}>
          <h2 className={sheetH2}>Share</h2>
          <p className={muted}>Loading people and link…</p>
          <div className="foot flex justify-end"><Push slot="close">Cancel</Push></div>
        </div>
      )}
      {info && (
        <div className={cx(sheetBody, "in")}>
          <h2 className={sheetH2}>Share “{info.name}”</h2>
          {canInvite && (
            <div>
              <h3 className={sheetH3}>{reviewing ? "Invite a reviewer" : "Invite by email"}</h3>
              <form className="flex flex-col gap-2" onSubmit={(e) => { e.preventDefault(); void invite(); }}>
                <div className="flex gap-2 items-center">
                  {reviewing && <input className={cx(fieldClass, "w-[120px]")} name="reviewer-name" placeholder="Name" aria-label="Reviewer's name" autoComplete="off" maxLength={80}
                    value={rv.name} onChange={(e) => setRv({ ...rv, name: e.target.value })} />}
                  <input className={cx(fieldClass, "flex-1")} name="email" type="email" placeholder={reviewing ? "Email (optional)" : "name@example.com"} aria-label="Email" autoComplete="off"
                    value={email} onChange={(e) => setEmail(e.target.value)} />
                  <RoleSelect name="invite-role" value={inviteRole} onChange={setInviteRole} review={!!review} />
                  <Push primary type="submit" data-invite isDisabled={sending}>Invite</Push>
                </div>
                {reviewing && <>
                  <div className="flex gap-2 items-center">
                    <span className={cx(muted, "w-[64px]")}>Version</span>
                    <Select className="flex-1" name="review-to" data-name="review-to" label="Version" value={open.some((r) => r.id === rv.to) ? rv.to : "new"} onChange={(v) => setRv({ ...rv, to: v })}
                      options={[{ id: "new", label: "A new mix of the project as it is now" },
                        ...open.map((r) => ({ id: r.id, label: `v${r.n}${r.label ? ` · ${r.label}` : ""}, sent ${whenAt(r.at * 1000)}` }))]} />
                  </div>
                  {(rv.to === "new" || !open.some((r) => r.id === rv.to)) && <>
                    <div className="flex gap-2 items-center">
                      <span className={cx(muted, "w-[64px]")}>Name</span>
                      <input className={cx(fieldClass, "flex-1")} name="review-label" placeholder={`v${(review!.reviews[0]?.n ?? 0) + 1}, or a name such as Final Mix`} aria-label="Version name"
                        autoComplete="off" maxLength={120} value={rv.label} onChange={(e) => setRv({ ...rv, label: e.target.value })} />
                    </div>
                    <div className="flex gap-2 items-center">
                      <span className={cx(muted, "w-[64px]")}>Times</span>
                      <Select className="flex-1" name="review-times" data-name="review-times" label="Times in comments" value={times} onChange={(v) => setRv({ ...rv, times: v })}
                        options={[{ id: "bars", label: "Bars" }, { id: "minutes", label: "Minutes and seconds" }, ...(review!.hasPicture ? [{ id: "timecode", label: "Timecode" }] : [])]} />
                      <Select name="review-days" data-name="review-days" label="Link works for" value={rv.days} onChange={(v) => setRv({ ...rv, days: v })}
                        options={DAYS} prefix={<span className="lbl text-text2">Link works</span>} />
                    </div>
                  </>}
                  <Checkbox className="text-[12px]" data-must-approve="" isSelected={rv.approve} onChange={(on) => setRv({ ...rv, approve: on })}>
                    Must approve: they get Approve and Request Changes
                  </Checkbox>
                  <p className={cx(note, "m-0")}>{rv.to === "new" || !open.some((r) => r.id === rv.to)
                    ? `Togeda makes the mix as you hear it now and uploads it. The reviewer sees ${review!.hasPicture ? "the picture and this mix" : "this mix"}, no tracks, and needs no account.${review!.pictureUnshared ? " The picture isn't shared yet, so they won't see it: choose Share Picture Copy in the picture track's menu first." : ""}`
                    : "They hear the same mix as the others on this version."}</p>
                </>}
              </form>
            </div>
          )}
          <div>
            <h3 className={sheetH3}>People</h3>
            {info.people.map((p) => (
              <Person key={p.id} color={personColor(p.name)} initial={p.name} name={`${p.name}${p.id === info.me ? " (you)" : ""}`} sub={p.email}>
                {p.role === "owner" || p.role === "link" || !owner
                  ? <span className={muted}>{ROLE_NAME[p.role] ?? p.role}</span>
                  : <>
                    <RoleSelect name={`role:${p.id}`} value={p.role}
                      onChange={(role) => void act(() => api(`/v1/projects/${project}/members/${p.id}`, { method: "PATCH", body: { role }, project }), "Role changed.")} />
                    <Push small aria-label={`Remove ${p.name}`} data-remove={p.id}
                      onPress={() => void act(() => api(`/v1/projects/${project}/members/${p.id}`, { method: "DELETE", project }), "Removed.")}>Remove</Push>
                  </>}
              </Person>
            ))}
            {(info.invites ?? []).map((i) => (
              <Person key={i.email} color="" initial="@" name={i.email} sub="Invited · joins when they sign in with this email">
                <span className={muted}>{ROLE_NAME[i.role]}</span>
                {canInvite && <Push small data-uninvite={i.email}
                  onPress={() => void act(() => api(`/v1/projects/${project}/invites/${encodeURIComponent(i.email)}`, { method: "DELETE", project }), "Invite canceled.")}>Cancel</Push>}
              </Person>
            ))}
          </div>
          {review && open.length > 0 && (
            <div id="share-reviewers">
              <h3 className={sheetH3}>Reviewers</h3>
              {open.slice(0, 4).map((r) => {
                const need = r.reviewers.filter((p) => p.approve), ok = need.filter((p) => p.decision === "approved").length;
                return (
                  <div key={r.id} data-review={r.n} className="mb-2">
                    <div className={cx(muted, "py-0.5")}>v{r.n}{r.label ? ` · ${r.label}` : ""} · sent {whenAt(r.at * 1000)}{r.by ? ` by ${r.by}` : ""}{need.length ? ` · ${ok} of ${need.length} approved` : ""}</div>
                    {r.reviewers.map((p) => (
                      <Person key={p.id} color={personColor(p.name)} initial={p.name} name={p.name}
                        sub={[p.approve ? "Must approve" : "Comments only", p.off ? "Link off" : p.opens ? `Opened ${p.opens === 1 ? "once" : `${p.opens} times`}` : "Not opened yet",
                          p.decision === "approved" ? "Approved" : p.decision === "changes" ? "Wants changes" : ""].filter(Boolean).join(" · ")}>
                        <Push small data-copy-review={p.id} isDisabled={p.off}
                          onPress={() => void navigator.clipboard?.writeText(reviewUrl(p.token)).then(() => setMsg({ text: `${p.name}'s link copied.`, err: false }), () => {})}>Copy Link</Push>
                        {canInvite && <Push small data-review-off={p.id}
                          onPress={() => void review.setOff(p.id, !p.off).then(() => setMsg({ text: p.off ? "Link on again." : `${p.name}'s link is off.`, err: false }), () => setMsg({ text: "Couldn't save the change. Try again.", err: true }))}>
                          {p.off ? "Turn On" : "Turn Off"}</Push>}
                      </Person>
                    ))}
                  </div>
                );
              })}
            </div>
          )}
          {link && (
            <div>
              <h3 className={sheetH3}>Link sharing</h3>
              <div className="flex gap-2 items-center">
                <Select className="flex-1" name="link" data-name="link" label="Link sharing" value={link.mode} isDisabled={!owner}
                  onChange={(v) => void act(() => api(`/v1/projects/${project}/link`, { method: "PUT", body: { mode: v }, project }), "Link sharing updated.")}
                  options={(Object.keys(LINK_NAME) as (keyof typeof LINK_NAME)[]).map((m) => ({ id: m, label: LINK_NAME[m] }))} />
              </div>
              {link.token && <>
                <div className="linkbox flex gap-2 mt-2">
                  <input ref={linkRef} className={cx(fieldClass, "flex-1 text-[11px] text-text2")} readOnly value={linkUrl(project, link.token)} aria-label="Share link" />
                  <Push small primary data-copy onPress={copy}>Copy Link</Push>
                  {owner && <Push small data-reset
                    onPress={() => void act(() => api(`/v1/projects/${project}/link/reset`, { method: "POST", project }), "New link made. The old link no longer works.")}>Reset Link</Push>}
                </div>
                <p className={cx(note, "my-[11px]")}>{link.mode === "view" ? "No account needed to listen." : "People sign in, then land in the project."}</p>
              </>}
            </div>
          )}
          <p className={cx("msg my-3 text-[12px] min-h-4", msg.err ? "text-red" : "text-text2")} role="status">{msg.text}</p>
          <div className="foot flex gap-2 justify-end items-center">
            <span className={cx(note, "flex-1")}>People who had access may keep a copy of what they already opened.</span>
            <Push slot="close">Done</Push>
          </div>
        </div>
      )}
    </Sheet>
  );
}
