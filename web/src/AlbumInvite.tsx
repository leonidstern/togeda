// Invite People to an album (Leo 2026-11-09, album sharing A5): one invite
// to every project on the album now, as Share's Invite does for one. Projects
// added to the album later aren't shared by it; each project's Share still
// lists and changes who's in it.

import { useState } from "react";
import { api, ApiError } from "./account";
import type { AlbumRow } from "./AlbumSheet";
import { inviteUrl, label, Msg, muted, note } from "./ShareDialog";
import { cx, fieldClass, Push, Select, Sheet, sheetBody, sheetH2, sheetH3 } from "./ui/kit";

const ROLES = [{ id: "editor", label: "Can edit" }, { id: "commenter", label: "Can comment" }];
type Result = { id: string; name: string; ok: boolean; why: string };

export function AlbumInvite({ album, isOpen, onOpenChange }: { album: AlbumRow; isOpen: boolean; onOpenChange: (open: boolean) => void }) {
  const [email, setEmail] = useState("");
  const [role, setRole] = useState("editor");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ text: string; err: boolean } | null>(null);
  const [done, setDone] = useState<{ to: string; list: Result[] } | null>(null);
  const [copied, setCopied] = useState("");

  const invite = async () => {
    const to = email.trim();
    if (!to.includes("@")) { setMsg({ text: "Enter an email address.", err: true }); return; }
    if (!album.songs.length) { setMsg({ text: "The album has no projects yet.", err: true }); return; }
    setBusy(true);
    setMsg(null);
    const list: Result[] = [];
    for (const s of album.songs) {
      try {
        await api(`/v1/projects/${s.id}/members`, { method: "POST", body: { email: to, role }, project: s.id });
        list.push({ id: s.id, name: s.name, ok: true, why: "" });
      } catch (e) {
        const why = e instanceof ApiError && e.status === 403 ? "you can't invite people to it" : "it didn't go through";
        list.push({ id: s.id, name: s.name, ok: false, why });
      }
    }
    setBusy(false);
    const n = list.filter((r) => r.ok).length;
    setMsg(n ? { text: `${to} is invited to ${n === 1 && album.songs.length === 1 ? "the project" : n === album.songs.length ? (n === 2 ? "both projects" : `all ${n} projects`) : `${n} of ${album.songs.length} projects`}. Send them these links: they open each project once they sign in with that address.`, err: false }
      : { text: `Couldn't invite ${to} to any project on the album.`, err: true });
    setDone({ to, list });
    if (n) setEmail("");
  };
  const copy = (id: string) => void navigator.clipboard?.writeText(inviteUrl(id)).then(() => { setCopied(id); setTimeout(() => setCopied((k) => (k === id ? "" : k)), 1500); }, () => {});

  return (
    <Sheet isOpen={isOpen} onOpenChange={onOpenChange} id="album-invite" label="Invite People to Album" className="w-[min(480px,calc(100vw-32px))]">
      <div className={sheetBody}>
        <h2 className={sheetH2}>Invite People to “{album.name}”</h2>
        <form className="flex flex-col gap-2" onSubmit={(e) => { e.preventDefault(); if (!busy) void invite(); }}>
          <p className="m-0 text-sm text-text2">They're invited to each of the {album.songs.length === 1 ? "project" : `${album.songs.length} projects`} on the album now. Projects you add later aren't shared by this; each project's Share shows who's in it.</p>
          <div className="flex gap-2 items-center">
            <span className={label}>Email</span>
            <input className={cx(fieldClass, "flex-1")} name="album-invite-email" type="email" placeholder="Email address" aria-label="Email" autoComplete="off"
              value={email} onChange={(e) => setEmail(e.target.value)} />
            <Select name="album-invite-role" data-name="album-invite-role" label="Role" value={role} onChange={setRole} options={ROLES} />
            <Push primary type="submit" data-album-invite isDisabled={busy}>{busy ? "Inviting…" : "Invite"}</Push>
          </div>
          <Msg m={msg} />
        </form>
        {done && (
          <div className="flex flex-col gap-1" data-album-invited>
            <h3 className={cx(sheetH3, "!mb-0")}>Projects</h3>
            {done.list.map((r) => (
              <div key={r.id} data-album-invited-row={r.id} className="flex gap-2 items-center py-[3px]">
                <span className={cx("flex-1 min-w-0 flex flex-col", !r.ok && "text-text3")}>
                  <span className="break-words">{r.name}</span>
                  {!r.ok && <small className={muted}>Not invited: {r.why}.</small>}
                </span>
                {r.ok && <Push small data-album-invite-copy={r.id} onPress={() => copy(r.id)}>{copied === r.id ? "Copied" : "Copy Link"}</Push>}
              </div>
            ))}
          </div>
        )}
        {!done && <p className={cx(note, "m-0")}>Can edit: work on the projects and invite others. Can comment: listen and comment.</p>}
        <div className="foot flex justify-end"><Push slot="close">Done</Push></div>
      </div>
    </Sheet>
  );
}
