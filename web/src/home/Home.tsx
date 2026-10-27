// Home: sign-in and the project list (product-ux.md 2.1, PUX-10 to PUX-12,
// PUX-160). Signed out: Google or an email magic link, back to this page.
// Signed in: my projects, shared with me, trash; New Project; card menu
// with rename, share, trash/restore and leave.

import { useEffect, useState } from "react";
import { Button, Menu, MenuItem, MenuTrigger, Popover, Tab, TabList, Tabs } from "react-aria-components";
import { ago, api, ApiError, projectUrl, signInWithEmail, signInWithGoogle, signOut, type Me } from "../account";
import { createdReply, projectsReply } from "../replies";
import { personColor } from "../palette";
import { askConfirm, askText } from "../ui/ask";
import { ShareDialog } from "../ShareDialog";
import { Avatar, cx, fieldClass, Push, segItem, segOn } from "../ui/kit";

type Card = { id: string; name: string; editedAt: number; trashedAt: number | null; role: string; owner: string; people: string[] };
type Filter = "mine" | "shared" | "trash";

const TABS: [Filter, string][] = [["mine", "My Projects"], ["shared", "Shared with Me"], ["trash", "Trash"]];

function roleName(r: string) { return ({ owner: "Owner", editor: "Can edit", commenter: "Can comment", viewer: "Can view" } as Record<string, string>)[r] ?? r; }
function hue(id: string) { let h = 0; for (const ch of id) h = (h * 31 + ch.charCodeAt(0)) >>> 0; return h % 360; }

const GOOGLE = (
  <svg width="16" height="16" viewBox="0 0 48 48" aria-hidden="true"><path fill="#FFC107" d="M43.6 20.5H42V20H24v8h11.3C33.7 32.7 29.2 36 24 36c-6.6 0-12-5.4-12-12s5.4-12 12-12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 12.9 4 4 12.9 4 24s8.9 20 20 20 20-8.9 20-20c0-1.3-.1-2.4-.4-3.5z" /><path fill="#FF3D00" d="M6.3 14.7l6.6 4.8C14.7 15.1 19 12 24 12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 16.3 4 9.7 8.3 6.3 14.7z" /><path fill="#4CAF50" d="M24 44c5.2 0 9.9-2 13.4-5.2l-6.2-5.2C29.2 35.1 26.7 36 24 36c-5.2 0-9.6-3.3-11.3-7.9l-6.5 5C9.5 39.6 16.2 44 24 44z" /><path fill="#1976D2" d="M43.6 20.5H42V20H24v8h11.3c-.8 2.2-2.2 4.2-4.1 5.6l6.2 5.2C37 39.2 44 34 44 24c0-1.3-.1-2.4-.4-3.5z" /></svg>
);

export function SignIn({ backTo = "here" }: { backTo?: string }) {
  const [email, setEmail] = useState("");
  const [msg, setMsg] = useState({ text: "", err: false });
  return (
    <section className="signin max-w-[360px] mx-auto mt-[10vh] flex flex-col gap-3 text-center">
      <h1 className="m-0 text-[22px] font-medium">Make music together</h1>
      <p className="m-0 text-text2">Sign in to see your projects and the ones shared with you.</p>
      <Push id="google" className="!h-ctl-lg !bg-white !text-ink font-medium"
        onPress={async () => { const e = await signInWithGoogle(); if (e) setMsg({ text: e, err: true }); }}>{GOOGLE}Continue with Google</Push>
      <div className="flex items-center gap-2 text-text3 text-[11px] before:flex-1 before:h-px before:bg-seg after:flex-1 after:h-px after:bg-seg"><span>or</span></div>
      <form id="email-form" className="flex flex-col gap-2" onSubmit={async (ev) => {
        ev.preventDefault();
        const e = await signInWithEmail(email.trim());
        setMsg({ text: e ?? `Check ${email.trim()} for a sign-in link. It brings you back ${backTo}.`, err: Boolean(e) });
      }}>
        <input className={cx(fieldClass, "!h-ctl-lg")} id="email" type="email" placeholder="name@example.com" aria-label="Email" required autoComplete="email"
          value={email} onChange={(e) => setEmail(e.target.value)} />
        <Push primary type="submit" className="!h-ctl-lg">Email Me a Sign-in Link</Push>
      </form>
      <p className={cx("msg m-0", msg.err ? "text-red" : "text-text2")} role="status" id="msg">{msg.text}</p>
    </section>
  );
}

function ProjectCard({ c, filter, onAct }: { c: Card; filter: Filter; onAct: (a: string, c: Card) => void }) {
  const items: [string, string][] = filter === "trash" ? [["restore", "Restore"]] : [
    ["open", "Open"],
    ["tab", "Open in New Tab"],
    ...(c.role === "owner" || c.role === "editor" ? [["rename", "Rename…"] as [string, string]] : []),
    ["share", "Share…"],
    c.role === "owner" ? ["trash", "Move to Trash"] : ["leave", "Leave Project"],
  ];
  const open = () => { if (filter !== "trash") location.href = projectUrl(c.id); };
  const [menu, setMenu] = useState(false);
  const shown = c.people.slice(0, 4);
  return (
    <article className="card relative rounded-[10px] bg-side outline-none shadow-[inset_0_0_0_1px_rgba(255,255,255,0.06)] hover:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.14),0_0_0_3px_color-mix(in_srgb,var(--color-accent)_30%,transparent)] focus-visible:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.14),0_0_0_3px_color-mix(in_srgb,var(--color-accent)_30%,transparent)]"
      data-open={c.id} tabIndex={0} aria-label={c.name}
      onClick={(e) => { if (!(e.target as HTMLElement).closest("button")) open(); }}
      onKeyDown={(e) => {
        if (e.key === "Enter" && e.target === e.currentTarget) open();
        if (e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) { e.preventDefault(); setMenu(true); }
      }}
      onContextMenu={(e) => { e.preventDefault(); setMenu(true); }}>
      <div className="art h-[110px] max-[520px]:h-20 rounded-t-[10px] grid place-items-center"
        style={{ background: `linear-gradient(135deg, hsl(${hue(c.id)} 45% 34%), hsl(${hue(c.id) + 40} 45% 22%))` }}>
        <span className="text-[34px] font-medium text-white/85">{(c.name[0] ?? "?").toUpperCase()}</span>
      </div>
      <div className="meta px-3 pt-2.5 pb-3 flex flex-col gap-1.5">
        <div className="flex items-center gap-1.5">
          <h2 className="m-0 text-[13px] font-medium flex-1 overflow-hidden text-ellipsis whitespace-nowrap">{c.name}</h2>
          <MenuTrigger isOpen={menu} onOpenChange={setMenu}>
            <Button className="dots border-0 bg-transparent text-text2 rounded-[5px] h-ctl-sm px-1.5 text-[10px] tracking-[1px] hover:bg-white/8 data-pressed:bg-white/8"
              data-menu={c.id} aria-label={`More for ${c.name}`}>•••</Button>
            <Popover placement="bottom end" className="min-w-[170px] p-[5px] rounded-lg bg-sheet outline-none shadow-[0_10px_30px_rgba(0,0,0,0.55),inset_0_0_0_1px_rgba(255,255,255,0.1)]">
              <Menu className="flex flex-col outline-none" onAction={(k) => onAct(String(k), c)}>
                {items.map(([a, label]) => (
                  <MenuItem key={a} id={a} data-act={a}
                    className="text-text text-left px-2.5 py-[5px] rounded outline-none cursor-default data-focused:bg-accent data-focused:text-white">{label}</MenuItem>
                ))}
              </Menu>
            </Popover>
          </MenuTrigger>
        </div>
        <p className="m-0 text-text2 text-[11px] overflow-hidden text-ellipsis whitespace-nowrap">
          {filter === "trash" ? `Trashed ${ago(c.trashedAt ?? 0)}` : `Edited ${ago(c.editedAt)}`}{filter === "shared" ? ` · ${c.owner} · ${roleName(c.role)}` : ""}
        </p>
        <div className="people flex min-h-ctl-sm">
          {shown.map((n, i) => <Avatar key={i} name={n} title={n} color={personColor(n)} size={22} ring="var(--color-side)" className={i ? "-ml-[5px]" : ""} />)}
          {c.people.length > 4 && <span className="avatar more -ml-[5px] size-[22px] rounded-full inline-grid place-items-center text-[10px] font-medium bg-ctl text-text border-2 border-side">+{c.people.length - 4}</span>}
        </div>
      </div>
    </article>
  );
}

export function Projects({ initialMe, initialNote }: { initialMe: Me; initialNote: string }) {
  const me = initialMe;
  const [filter, setFilter] = useState<Filter>("mine");
  const [cards, setCards] = useState<Card[]>([]);
  const [note, setNote] = useState(initialNote);
  const [sharing, setSharing] = useState<string | null>(null);

  async function load(f = filter) {
    try {
      setCards((await api(`/v1/projects?filter=${f}`, { schema: projectsReply })).projects);
    } catch (e) {
      setNote(e instanceof ApiError ? `Could not load projects: ${e.message}` : `Could not reach the server: ${String(e)}`);
      setCards([]);
    }
  }
  useEffect(() => { if (me.id) void load(); }, []); // eslint-disable-line react-hooks/exhaustive-deps

  async function act(a: string, c: Card) {
    try {
      if (a === "open") location.href = projectUrl(c.id);
      else if (a === "tab") { window.open(projectUrl(c.id), "_blank", "noopener"); return; }
      else if (a === "share") { setSharing(c.id); return; }
      else if (a === "rename") {
        const name = await askText({ title: "Rename Project", label: "Project name", value: c.name, ok: "Rename" });
        if (name && name !== c.name) await api(`/v1/projects/${c.id}`, { method: "PATCH", body: { name } });
      } else if (a === "trash") {
        await api(`/v1/projects/${c.id}`, { method: "PATCH", body: { trashed: true } });
        setNote(`Moved “${c.name}” to Trash. You can restore it for 30 days.`);
      } else if (a === "restore") {
        await api(`/v1/projects/${c.id}`, { method: "PATCH", body: { trashed: false } });
        setNote(`Restored “${c.name}”.`);
      } else if (a === "leave") {
        if (!me.id || !(await askConfirm({ title: `Leave “${c.name}”?`, message: "You lose access until someone shares it again.", ok: "Leave", danger: true }))) return;
        await api(`/v1/projects/${c.id}/members/${me.id}`, { method: "DELETE", project: c.id });
      }
    } catch (e) { setNote(`That did not work: ${String(e)}`); }
    await load();
  }

  async function newProject() {
    try {
      const p = await api("/v1/projects", { method: "POST", body: { name: "Untitled project" }, schema: createdReply });
      location.href = projectUrl(p.id);
    } catch (e) { setNote(`Could not make a project: ${String(e)}`); }
  }

  const empty = filter === "mine" ? "No projects yet. Make one to start."
    : filter === "shared" ? "Projects others share with you show up here."
    : "Trash is empty. Trashed projects stay here for 30 days.";

  return (
    <>
      <Bar me={me} />
      <main id="app" className="max-w-[1120px] mx-auto px-4 pt-5 pb-12">
        <div className="head flex items-center gap-3 mb-4 max-[520px]:flex-wrap">
          <Tabs selectedKey={filter} onSelectionChange={(k) => { const f = k as Filter; setFilter(f); setNote(""); void load(f); }}
            className="max-[520px]:order-2 max-[520px]:w-full">
            <TabList aria-label="Projects" className="seg flex gap-0.5 p-0.5 rounded-[7px] bg-seg">
              {TABS.map(([f, label]) => (
                <Tab key={f} id={f} data-filter={f} className={({ isSelected }) => cx(segItem, "outline-none max-[520px]:flex-1 max-[520px]:px-1.5", isSelected && segOn)}><span className="lbl">{label}</span></Tab>
              ))}
            </TabList>
          </Tabs>
          <span className="flex-1" />
          <Push primary id="new" onPress={() => void newProject()}>New Project</Push>
        </div>
        {note && <p className="msg my-[1em] text-text2">{note}</p>}
        {cards.length
          ? <div className="grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-4 max-[520px]:grid-cols-2 max-[520px]:gap-2.5">
            {cards.map((c) => <ProjectCard key={c.id} c={c} filter={filter} onAct={(a, card) => void act(a, card)} />)}
          </div>
          : <p className="empty my-[1em] text-text2">{empty}</p>}
      </main>
      <ShareDialog project={sharing ?? ""} isOpen={sharing !== null} onOpenChange={(o) => { if (!o) setSharing(null); }} onChange={() => void load()} />
    </>
  );
}

export function Bar({ me }: { me: Me | null }) {
  return (
    <header id="bar" className="h-[52px] flex items-center gap-3 px-4 bg-toolbar border-b border-line shadow-[inset_0_-1px_0_rgba(255,255,255,0.04)]">
      <span className="brand font-medium tracking-[0.3px]">Togeda</span>
      <span className="flex-1" />
      {me && (
        <span id="who" className="flex items-center gap-2">
          <Avatar name={me.name} color={personColor(me.name)} />
          <span className="name text-text2 max-w-[30vw] overflow-hidden text-ellipsis whitespace-nowrap">{me.name}</span>
          <Push small id="signout" onPress={async () => { await signOut(); location.href = "/"; }}>Sign Out</Push>
        </span>
      )}
    </header>
  );
}
