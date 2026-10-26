// Share dialog (product-ux.md section 3.2, PUX-34): invite by email with a
// role, people and their roles, link sharing with Copy and Reset. Used by
// the home page card menu and the arrangement toolbar.

import { api, ApiError, esc, type ProjectInfo } from "./account";
import "./ui.css";

const ROLES = ["editor", "commenter", "viewer"] as const;
const ROLE_NAME: Record<string, string> = { owner: "Owner", editor: "Can edit", commenter: "Can comment", viewer: "Can view", link: "Via link" };
const LINK_NAME = { off: "Off: only people added", view: "Anyone with the link can view", comment: "Anyone with the link can comment", edit: "Anyone with the link can edit" };
const PEOPLE = ["#0a84ff", "#ff375f", "#30d158", "#ffd60a", "#bf5af2", "#ff9f0a", "#64d2ff", "#5e5ce6", "#ff453a", "#ac8e68", "#66d4cf", "#ff6482"];

export function personColor(name: string): string {
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return PEOPLE[h % PEOPLE.length];
}

export function linkUrl(project: string, token: string): string {
  return `${location.origin}/arrange.html?project=${project}&link=${token}`;
}

export async function openShareDialog(project: string, onChange?: () => void): Promise<void> {
  const dlg = document.createElement("dialog");
  dlg.className = "sheet";
  document.body.append(dlg);
  dlg.addEventListener("close", () => dlg.remove());
  let info: ProjectInfo;
  let msg = "";
  let err = false;

  async function load() {
    info = await api<ProjectInfo>(`/v1/projects/${project}`, { project });
    render();
  }

  function render() {
    const owner = info.role === "owner";
    const canInvite = owner || info.role === "editor";
    const roleSelect = (name: string, value: string, disabled = false) =>
      `<select class="field" name="${name}" ${disabled ? "disabled" : ""}>${ROLES.map((r) => `<option value="${r}" ${r === value ? "selected" : ""}>${ROLE_NAME[r]}</option>`).join("")}</select>`;
    const people = info.people.map((p) => {
      const mine = p.id === info.me;
      const control = p.role === "owner" || p.role === "link" || !owner
        ? `<span class="muted">${ROLE_NAME[p.role] ?? p.role}</span>`
        : `${roleSelect(`role:${p.id}`, p.role)}<button class="push small" data-remove="${p.id}" aria-label="Remove ${esc(p.name)}">Remove</button>`;
      return `<div class="person"><span class="avatar" style="background:${personColor(p.name)}">${esc((p.name[0] ?? "?").toUpperCase())}</span>
        <span class="who"><span>${esc(p.name)}${mine ? " (you)" : ""}</span><small>${esc(p.email)}</small></span>${control}</div>`;
    }).join("");
    const invites = (info.invites ?? []).map((i) => `<div class="person"><span class="avatar" style="background:#48484a;color:#e5e5e7">@</span>
      <span class="who"><span>${esc(i.email)}</span><small>Invited · joins when they sign in with this email</small></span>
      <span class="muted">${ROLE_NAME[i.role]}</span>${canInvite ? `<button class="push small" data-uninvite="${esc(i.email)}">Cancel</button>` : ""}</div>`).join("");
    const link = info.link;
    const linkPart = link ? `
      <div><h3>Link sharing</h3>
        <div class="row"><select class="field" name="link" ${owner ? "" : "disabled"} style="flex:1">${(Object.keys(LINK_NAME) as (keyof typeof LINK_NAME)[]).map((m) => `<option value="${m}" ${m === link.mode ? "selected" : ""}>${LINK_NAME[m]}</option>`).join("")}</select></div>
        ${link.token ? `<div class="linkbox" style="margin-top:8px"><input class="field" readonly value="${esc(linkUrl(project, link.token))}" aria-label="Share link">
          <button class="push small primary" data-copy>Copy Link</button>${owner ? `<button class="push small" data-reset>Reset Link</button>` : ""}</div>
          <p class="note">${link.mode === "view" ? "No account needed to listen." : "People sign in, then land in the project."}</p>` : ""}
      </div>` : "";
    dlg.innerHTML = `<form method="dialog" class="in">
      <h2>Share “${esc(info.name)}”</h2>
      ${canInvite ? `<div><h3>Invite by email</h3><div class="row"><input class="field" name="email" type="email" placeholder="name@example.com" aria-label="Email" autocomplete="off">${roleSelect("invite-role", "editor")}<button class="push primary" data-invite>Invite</button></div></div>` : ""}
      <div><h3>People</h3>${people}${invites}</div>
      ${linkPart}
      <p class="msg${err ? " err" : ""}" role="status">${esc(msg)}</p>
      <div class="foot"><span class="note" style="flex:1">People who had access may keep a copy of what they already opened.</span><button class="push">Done</button></div>
    </form>`;
  }

  async function act(fn: () => Promise<unknown>, ok = "") {
    try {
      await fn();
      msg = ok; err = false;
      await load();
      onChange?.();
    } catch (e) {
      msg = e instanceof ApiError ? `Could not save: ${e.message}` : String(e); err = true;
      render();
    }
  }

  dlg.addEventListener("click", (ev) => {
    const t = ev.target as HTMLElement;
    if (t.closest("[data-invite]")) {
      ev.preventDefault();
      const email = (dlg.querySelector<HTMLInputElement>("[name=email]")!.value ?? "").trim();
      const role = dlg.querySelector<HTMLSelectElement>("[name=invite-role]")!.value;
      if (!email.includes("@")) { msg = "Enter an email address."; err = true; render(); return; }
      let status = "";
      void act(async () => {
        status = (await api<{ status: string }>(`/v1/projects/${project}/members`, { method: "POST", body: { email, role }, project })).status;
      }).then(() => {
        if (err) return;
        msg = status === "added" ? `${email} can open the project now.` : `Invited ${email}. They join when they sign in with that email; send them the project link.`;
        render();
      });
    } else if (t.closest("[data-remove]")) {
      ev.preventDefault();
      const id = t.closest<HTMLElement>("[data-remove]")!.dataset.remove!;
      void act(() => api(`/v1/projects/${project}/members/${id}`, { method: "DELETE", project }), "Removed.");
    } else if (t.closest("[data-uninvite]")) {
      ev.preventDefault();
      const email = t.closest<HTMLElement>("[data-uninvite]")!.dataset.uninvite!;
      void act(() => api(`/v1/projects/${project}/invites/${encodeURIComponent(email)}`, { method: "DELETE", project }), "Invite cancelled.");
    } else if (t.closest("[data-copy]")) {
      ev.preventDefault();
      const input = dlg.querySelector<HTMLInputElement>(".linkbox input")!;
      input.select();
      void navigator.clipboard?.writeText(input.value).then(() => { msg = "Link copied."; err = false; render(); }, () => {});
    } else if (t.closest("[data-reset]")) {
      ev.preventDefault();
      void act(() => api(`/v1/projects/${project}/link/reset`, { method: "POST", project }), "New link made. The old link no longer works.");
    }
  });
  dlg.addEventListener("change", (ev) => {
    const t = ev.target as HTMLSelectElement;
    if (t.name === "link") {
      void act(() => api(`/v1/projects/${project}/link`, { method: "PUT", body: { mode: t.value }, project }), "Link sharing updated.");
    } else if (t.name.startsWith("role:")) {
      void act(() => api(`/v1/projects/${project}/members/${t.name.slice(5)}`, { method: "PATCH", body: { role: t.value }, project }), "Role changed.");
    }
  });

  try {
    await load();
    dlg.showModal();
  } catch (e) {
    dlg.remove();
    alert(e instanceof ApiError && e.status === 401 ? "Sign in to share this project." : `Could not open sharing: ${String(e)}`);
  }
}
