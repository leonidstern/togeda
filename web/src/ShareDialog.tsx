// Share dialog (product-ux.md section 3.2, PUX-34): invite by email with a
// role, people and their roles, link sharing with Copy and Reset. Used by
// the home page card menu and the arrangement toolbar.

import { useEffect, useRef, useState } from "react";
import { api, ApiError, type ProjectInfo } from "./account";
import { inviteReply, projectInfoReply } from "./replies";
import { personColor } from "./palette";
import { Avatar, cx, fieldClass, Push, Select, Sheet, sheetBody, sheetH2, sheetH3 } from "./ui/kit";
import { askConfirm } from "./ui/ask";

const ROLES = ["editor", "commenter", "viewer"] as const;
const ROLE_NAME: Record<string, string> = { owner: "Owner", editor: "Can edit", commenter: "Can comment", viewer: "Can view", link: "Via link" };
const LINK_NAME = { off: "Off: only people you invite", view: "Anyone with the link can view", comment: "Anyone with the link can comment", edit: "Anyone with the link can edit" };

export function linkUrl(project: string, token: string): string {
  return `${location.origin}/p/${project}?link=${token}`;
}

const muted = "text-text2 text-[11px]";
const note = "text-[11px] text-text3";

function RoleSelect({ name, value, onChange, disabled }: { name: string; value: string; onChange?: (v: string) => void; disabled?: boolean }) {
  return <Select name={name} data-name={name} label="Role" value={value} isDisabled={disabled} onChange={(v) => onChange?.(v)}
    options={ROLES.map((r) => ({ id: r, label: ROLE_NAME[r] }))} />;
}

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

export function ShareDialog({ project, isOpen, onOpenChange, onChange, initial }: {
  project: string; isOpen: boolean; onOpenChange: (open: boolean) => void; onChange?: () => void;
  /** Info the page already has (the arranger loads it on start). */
  initial?: ProjectInfo | null;
}) {
  const [info, setInfo] = useState<ProjectInfo | null>(null);
  const [msg, setMsg] = useState({ text: "", err: false });
  const [email, setEmail] = useState("");
  const [inviteRole, setInviteRole] = useState("editor");
  const linkRef = useRef<HTMLInputElement>(null);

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

  async function invite() {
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
    <Sheet isOpen={isOpen} onOpenChange={onOpenChange} label="Share" className="w-[min(480px,calc(100vw-32px))]">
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
              <h3 className={sheetH3}>Invite by email</h3>
              <form className="flex gap-2 items-center" onSubmit={(e) => { e.preventDefault(); void invite(); }}>
                <input className={cx(fieldClass, "flex-1")} name="email" type="email" placeholder="name@example.com" aria-label="Email" autoComplete="off"
                  value={email} onChange={(e) => setEmail(e.target.value)} />
                <RoleSelect name="invite-role" value={inviteRole} onChange={setInviteRole} />
                <Push primary type="submit" data-invite>Invite</Push>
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
