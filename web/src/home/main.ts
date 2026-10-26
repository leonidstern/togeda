// Home: sign-in and the project list (product-ux.md 2.1, PUX-10 to PUX-12,
// PUX-160). Signed out: Google or an email magic link, back to this page.
// Signed in: my projects, shared with me, trash; New Project; card menu
// with rename, share, trash/restore and leave.

import { ago, api, ApiError, displayName, esc, projectUrl, signedIn, signInWithEmail, signInWithGoogle, signOut, type Me } from "../account";
import { openShareDialog, personColor } from "../share";
import "../ui.css";
import "./home.css";

type Card = { id: string; name: string; editedAt: number; trashedAt: number | null; role: string; owner: string; people: string[] };
type Filter = "mine" | "shared" | "trash";

const app = document.querySelector<HTMLElement>("#app")!;
const who = document.querySelector<HTMLElement>("#who")!;
let filter: Filter = "mine";
let cards: Card[] = [];
let me: Me | null = null;
let menuFor: string | null = null;
let note = "";

const TABS: [Filter, string][] = [["mine", "My Projects"], ["shared", "Shared with Me"], ["trash", "Trash"]];

function signInView() {
  who.innerHTML = "";
  app.innerHTML = `<section class="signin">
    <h1>Make music together</h1>
    <p>Sign in to see your projects and the ones shared with you.</p>
    <button class="push google" id="google"><svg width="16" height="16" viewBox="0 0 48 48" aria-hidden="true"><path fill="#FFC107" d="M43.6 20.5H42V20H24v8h11.3C33.7 32.7 29.2 36 24 36c-6.6 0-12-5.4-12-12s5.4-12 12-12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 12.9 4 4 12.9 4 24s8.9 20 20 20 20-8.9 20-20c0-1.3-.1-2.4-.4-3.5z"/><path fill="#FF3D00" d="M6.3 14.7l6.6 4.8C14.7 15.1 19 12 24 12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 16.3 4 9.7 8.3 6.3 14.7z"/><path fill="#4CAF50" d="M24 44c5.2 0 9.9-2 13.4-5.2l-6.2-5.2C29.2 35.1 26.7 36 24 36c-5.2 0-9.6-3.3-11.3-7.9l-6.5 5C9.5 39.6 16.2 44 24 44z"/><path fill="#1976D2" d="M43.6 20.5H42V20H24v8h11.3c-.8 2.2-2.2 4.2-4.1 5.6l6.2 5.2C37 39.2 44 34 44 24c0-1.3-.1-2.4-.4-3.5z"/></svg>Continue with Google</button>
    <div class="or"><span>or</span></div>
    <form id="email-form" class="email">
      <input class="field" id="email" type="email" placeholder="name@example.com" aria-label="Email" required autocomplete="email">
      <button class="push primary">Email Me a Sign-in Link</button>
    </form>
    <p class="msg" role="status" id="msg"></p>
  </section>`;
  const msg = app.querySelector<HTMLElement>("#msg")!;
  app.querySelector<HTMLButtonElement>("#google")!.onclick = async () => {
    const e = await signInWithGoogle();
    if (e) { msg.textContent = e; msg.classList.add("err"); }
  };
  app.querySelector<HTMLFormElement>("#email-form")!.onsubmit = async (ev) => {
    ev.preventDefault();
    const email = app.querySelector<HTMLInputElement>("#email")!.value.trim();
    const e = await signInWithEmail(email);
    msg.classList.toggle("err", Boolean(e));
    msg.textContent = e ?? `Check ${email} for a sign-in link. It brings you back here.`;
  };
}

function initials(name: string) { return esc((name[0] ?? "?").toUpperCase()); }

function render() {
  who.innerHTML = `<span class="avatar" style="background:${personColor(me?.name ?? "")}">${initials(me?.name ?? "")}</span>
    <span class="name">${esc(me?.name ?? "")}</span><button class="push small" id="signout">Sign Out</button>`;
  who.querySelector<HTMLButtonElement>("#signout")!.onclick = async () => { await signOut(); location.href = "/"; };
  const grid = cards.map((c) => {
    const shown = c.people.slice(0, 4);
    const more = c.people.length > 4 ? `<span class="avatar more">+${c.people.length - 4}</span>` : "";
    const menu = menuFor === c.id ? menuHtml(c) : "";
    return `<article class="card" data-open="${c.id}" tabindex="0" aria-label="${esc(c.name)}">
      <div class="art" style="--hue:${hue(c.id)}"><span>${initials(c.name)}</span></div>
      <div class="meta"><div class="top"><h2>${esc(c.name)}</h2>
        <button class="dots" data-menu="${c.id}" aria-label="More for ${esc(c.name)}" aria-haspopup="menu">•••</button></div>
        <p>${filter === "trash" ? `Trashed ${ago(c.trashedAt ?? 0)}` : `Edited ${ago(c.editedAt)}`}${filter === "shared" ? ` · ${esc(c.owner)} · ${roleName(c.role)}` : ""}</p>
        <div class="people">${shown.map((n) => `<span class="avatar" title="${esc(n)}" style="background:${personColor(n)}">${initials(n)}</span>`).join("")}${more}</div>
      </div>${menu}</article>`;
  }).join("");
  const empty = filter === "mine" ? "No projects yet. Make one to start."
    : filter === "shared" ? "Projects others share with you show up here."
    : "Trash is empty. Trashed projects stay here for 30 days.";
  app.innerHTML = `<div class="head">
      <div class="seg" role="tablist">${TABS.map(([f, label]) => `<button role="tab" data-filter="${f}" aria-selected="${f === filter}">${label}</button>`).join("")}</div>
      <span class="flex"></span>
      <button class="push primary" id="new">New Project</button>
    </div>
    ${note ? `<p class="msg">${esc(note)}</p>` : ""}
    ${cards.length ? `<div class="grid">${grid}</div>` : `<p class="empty">${empty}</p>`}`;
}

function roleName(r: string) { return ({ owner: "Owner", editor: "Can edit", commenter: "Can comment", viewer: "Can view" } as Record<string, string>)[r] ?? r; }
function hue(id: string) { let h = 0; for (const ch of id) h = (h * 31 + ch.charCodeAt(0)) >>> 0; return h % 360; }

function menuHtml(c: Card): string {
  const items: [string, string][] = [];
  if (filter === "trash") items.push(["restore", "Restore"]);
  else {
    items.push(["open", "Open"]);
    if (c.role === "owner" || c.role === "editor") items.push(["rename", "Rename…"]);
    items.push(["share", "Share…"]);
    if (c.role === "owner") items.push(["trash", "Move to Trash"]);
    else items.push(["leave", "Leave Project"]);
  }
  return `<div class="menu" role="menu">${items.map(([a, l]) => `<button role="menuitem" data-act="${a}" data-id="${c.id}">${l}</button>`).join("")}</div>`;
}

async function load() {
  try {
    const r = await api<{ projects: Card[] }>(`/v1/projects?filter=${filter}`);
    cards = r.projects;
  } catch (e) {
    note = e instanceof ApiError ? `Could not load projects: ${e.message}` : `Could not reach the server: ${String(e)}`;
    cards = [];
  }
  render();
}

app.addEventListener("click", async (ev) => {
  const t = ev.target as HTMLElement;
  const tab = t.closest<HTMLElement>("[data-filter]");
  if (tab) { filter = tab.dataset.filter as Filter; menuFor = null; note = ""; await load(); return; }
  if (t.closest("#new")) {
    try {
      const p = await api<{ id: string }>("/v1/projects", { method: "POST", body: { name: "Untitled project" } });
      location.href = projectUrl(p.id);
    } catch (e) { note = `Could not make a project: ${String(e)}`; render(); }
    return;
  }
  const dots = t.closest<HTMLElement>("[data-menu]");
  if (dots) { ev.stopPropagation(); menuFor = menuFor === dots.dataset.menu ? null : dots.dataset.menu!; render(); return; }
  const item = t.closest<HTMLElement>("[data-act]");
  if (item) { menuFor = null; await act(item.dataset.act!, item.dataset.id!); return; }
  if (menuFor) { menuFor = null; render(); return; }
  const card = t.closest<HTMLElement>("[data-open]");
  if (card && filter !== "trash") location.href = projectUrl(card.dataset.open!);
});
app.addEventListener("keydown", (ev) => {
  const card = (ev.target as HTMLElement).closest<HTMLElement>("[data-open]");
  if (card && ev.key === "Enter" && ev.target === card && filter !== "trash") location.href = projectUrl(card.dataset.open!);
});

async function act(a: string, id: string) {
  const c = cards.find((x) => x.id === id)!;
  try {
    if (a === "open") location.href = projectUrl(id);
    else if (a === "share") await openShareDialog(id, () => void load());
    else if (a === "rename") {
      const name = prompt("Project name", c.name)?.trim();
      if (name && name !== c.name) await api(`/v1/projects/${id}`, { method: "PATCH", body: { name } });
    } else if (a === "trash") {
      await api(`/v1/projects/${id}`, { method: "PATCH", body: { trashed: true } });
      note = `Moved “${c.name}” to Trash. You can restore it for 30 days.`;
    } else if (a === "restore") {
      await api(`/v1/projects/${id}`, { method: "PATCH", body: { trashed: false } });
      note = `Restored “${c.name}”.`;
    } else if (a === "leave") {
      if (!me || !confirm(`Leave “${c.name}”? You lose access until someone shares it again.`)) return;
      await api(`/v1/projects/${id}/members/${me.id}`, { method: "DELETE", project: id });
    }
  } catch (e) { note = `That did not work: ${String(e)}`; }
  await load();
}

document.addEventListener("click", (ev) => {
  if (menuFor && !(ev.target as HTMLElement).closest(".menu, [data-menu]")) { menuFor = null; render(); }
});

if (!(await signedIn())) {
  signInView();
} else {
  try {
    me = await api<Me>("/v1/me");
  } catch (e) {
    me = { id: "", email: "", name: await displayName() };
    note = e instanceof ApiError && e.status === 401
      ? "The server did not accept your sign-in. Sign out and sign in again."
      : `Could not reach the server: ${String(e)}`;
  }
  if (me.id) await load(); else render();
}
