// Connect a Session room to a project (services/api/src/apps.rs). The host
// of a room in the Session app on iPhone or iPad opens
// /connect?app=session&challenge=<hex>&state=<s>&room=<name> in the system's
// sign-in sheet. Signed out: the home sign-in, back here. Signed in: pick one
// of your projects or a new one; Connect gets a one-time code and returns it
// to the app's own address, which closes the sheet. Cancel returns without
// one. Everyone in the room then gets the project's link, to view.

import "../theme.css";
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { api, ApiError, displayName, signedIn, signOut, type Me } from "../account";
import { Bar, SignIn } from "../home/Home";
import { appCodeReply, createdReply, meReply, projectsReply } from "../replies";
import { cx, fieldClass, Push } from "../ui/kit";

/** Where each app gets its answer. Only these apps, so no one can borrow the page. */
const RETURN: Record<string, { name: string; url: string }> = {
  session: { name: "Session", url: "com.leonidstern.session://daw-connect" },
};

type Card = { id: string; name: string; role: string; trashedAt: number | null };

const q = new URLSearchParams(location.search);
const app = RETURN[q.get("app") ?? ""];
const challenge = q.get("challenge") ?? "";
const state = q.get("state") ?? "";
const room = (q.get("room") ?? "").trim().slice(0, 80);
const valid = Boolean(app) && /^[0-9a-f]{64}$/.test(challenge) && /^[A-Za-z0-9_-]{8,128}$/.test(state);

function back(params: Record<string, string>) {
  location.href = `${app!.url}?${new URLSearchParams({ ...params, state })}`;
}

function jamName() {
  return `Jam ${new Date().toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" })}`;
}

function Connect({ me }: { me: Me }) {
  const [projects, setProjects] = useState<Card[]>([]);
  const [pick, setPick] = useState("new");
  const [name, setName] = useState(jamName());
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState("");
  useEffect(() => {
    api("/v1/projects?filter=mine", { schema: projectsReply })
      .then((r) => setProjects(r.projects.filter((p) => p.role === "owner" && !p.trashedAt)), () => {});
  }, []);
  const row = "flex items-center gap-2.5 rounded-lg bg-side px-3 py-2.5 text-left cursor-pointer has-[:checked]:shadow-[inset_0_0_0_2px_var(--color-accent)]";
  return (
    <section id="connect" className="max-w-[420px] mx-auto mt-[6vh] flex flex-col gap-3 text-center">
      <h1 className="m-0 text-[22px] font-bold">Record {room || "this room"}</h1>
      <p className="m-0 text-text2">The jam is recorded into the project you pick. Everyone in the room gets its link to view and export; you can make them editors from Share.</p>
      <fieldset className="m-0 p-0 border-0 flex flex-col gap-1.5" aria-label="Project">
        <label className={row}>
          <input type="radio" name="project" value="new" checked={pick === "new"} onChange={() => setPick("new")} />
          <span className="flex-1">New project</span>
        </label>
        {pick === "new" && (
          <input className={cx(fieldClass, "!h-[34px]")} id="new-name" aria-label="New project's name" value={name} maxLength={120}
            onChange={(e) => setName(e.target.value)} />
        )}
        {projects.map((p) => (
          <label key={p.id} className={row} data-project={p.id}>
            <input type="radio" name="project" value={p.id} checked={pick === p.id} onChange={() => setPick(p.id)} />
            <span className="flex-1 overflow-hidden text-ellipsis whitespace-nowrap">{p.name}</span>
          </label>
        ))}
      </fieldset>
      <Push primary id="connect-go" className="!h-[38px]" isDisabled={busy || (pick === "new" && !name.trim())} onPress={async () => {
        setBusy(true);
        try {
          const project = pick === "new"
            ? (await api("/v1/projects", { method: "POST", body: { name: name.trim() }, schema: createdReply })).id
            : pick;
          const { code } = await api("/v1/apps/code", { method: "POST", body: { app: q.get("app"), challenge, project, room }, schema: appCodeReply });
          setMsg(`Going back to ${app!.name}…`);
          back({ code });
        } catch (e) {
          setBusy(false);
          setMsg(e instanceof ApiError && e.status === 401 ? "Your sign-in ran out. Sign out and sign in again." : `Could not connect: ${String(e)}`);
        }
      }}>Connect</Push>
      <Push id="connect-cancel" className="!h-[38px]" onPress={() => back({ error: "cancelled" })}>Cancel</Push>
      <p className="m-0 text-[12px] text-text3">
        Signed in as {me.name}. Not you? <button className="border-0 bg-transparent p-0 text-accent underline cursor-pointer" onClick={async () => { await signOut(); location.reload(); }}>Sign out</button>
      </p>
      <p className="m-0 text-text2" role="status" id="msg">{msg}</p>
    </section>
  );
}

const root = createRoot(document.getElementById("root")!);

if (!valid) {
  root.render(<><Bar me={null} /><main className="max-w-[400px] mx-auto mt-[10vh] px-4 text-center">
    <h1 className="m-0 mb-2 text-[22px] font-bold">Nothing to connect</h1>
    <p className="m-0 text-text2">Host a room in Session on your iPhone or iPad, then tap Connect with DAW in the Room screen.</p>
  </main></>);
} else if (!(await signedIn())) {
  root.render(<><Bar me={null} /><main className="max-w-[1120px] mx-auto px-4 pt-5 pb-12"><SignIn backTo={`here to record ${room || "the room"}`} /></main></>);
} else {
  let me: Me;
  try {
    me = await api("/v1/me", { schema: meReply });
  } catch {
    me = { id: "", email: "", name: await displayName() };
  }
  root.render(<><Bar me={me} /><main className="px-4 pb-12"><Connect me={me} /></main></>);
}
