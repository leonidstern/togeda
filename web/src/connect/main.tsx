// Connect a Session room to a project (services/api/src/apps.rs). The host
// of a room in the Session app on iPhone or iPad opens
// /connect?app=session&challenge=<hex>&state=<s>&room=<name> in the system's
// sign-in sheet. Signed out: Google sign-in, back here (hosts already have
// access; someone on the waitlist sees that instead). Signed in: pick one
// of your projects or a new one; Connect gets a one-time code and returns it
// to the app's own address, which closes the sheet. Cancel returns without
// one. Everyone in the room then gets the project's link, to view.

import "../theme.css";
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { api, ApiError, displayName, signedIn, signOut, type Me } from "../account";
import { Bar, OnWaitlist, SignIn } from "../home/Home";
import { appCodeReply, createdReply, meReply, projectsReply } from "../replies";
import { cx, fieldClass, Push, Radio, RadioGroup } from "../ui/kit";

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
  const row = "flex items-center gap-2.5 rounded-[2px] bg-side px-3 py-2.5 text-left data-selected:shadow-[inset_0_0_0_2px_var(--color-accent)]";
  return (
    <section id="connect" className="max-w-[420px] mx-auto mt-[6vh] flex flex-col gap-3 text-center">
      <h1 className="m-0 text-[22px] font-medium">Record {room || "this room"}</h1>
      <p className="m-0 text-text2">The jam is recorded into the project you pick. Everyone in the room gets its link to view and export; you can make them editors from Share.</p>
      <RadioGroup aria-label="Project" value={pick} onChange={setPick} className="flex flex-col gap-1.5">
        <Radio value="new" className={row}><span className="flex-1">New Project</span></Radio>
        {pick === "new" && (
          <input className={cx(fieldClass, "!h-ctl-lg")} id="new-name" aria-label="New project's name" value={name} maxLength={120}
            onChange={(e) => setName(e.target.value)} />
        )}
        {projects.map((p) => (
          <Radio key={p.id} value={p.id} className={row} data-project={p.id}>
            <span className="flex-1 overflow-hidden text-ellipsis whitespace-nowrap">{p.name}</span>
          </Radio>
        ))}
      </RadioGroup>
      <Push primary id="connect-go" className="!h-ctl-lg" isDisabled={busy || (pick === "new" && !name.trim())} onPress={async () => {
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
          setMsg(e instanceof ApiError && e.status === 401 ? "Your sign-in ran out. Sign out and sign in again." : "Couldn't connect the room. Check your connection and try again.");
        }
      }}>Connect</Push>
      <Push id="connect-cancel" className="!h-ctl-lg" onPress={() => back({ error: "cancelled" })}>Cancel</Push>
      <p className="m-0 text-[12px] text-text3">
        Signed in as {me.name}. Not you? <button className="border-0 bg-transparent p-0 text-accent underline cursor-pointer" onClick={async () => { await signOut(); location.reload(); }}>Sign Out</button>
      </p>
      <p className="m-0 text-text2" role="status" id="msg">{msg}</p>
    </section>
  );
}

const root = createRoot(document.getElementById("root")!);

if (!valid) {
  root.render(<><Bar me={null} /><main className="max-w-[400px] mx-auto mt-[10vh] px-4 text-center">
    <h1 className="m-0 mb-2 text-[22px] font-medium">Nothing to connect</h1>
    <p className="m-0 text-text2">Host a room in Session on your iPhone or iPad, then tap Connect with Togeda in the Room screen.</p>
  </main></>);
} else if (!(await signedIn())) {
  root.render(<><Bar me={null} /><main className="max-w-[1120px] mx-auto px-4 pt-5 pb-12"><SignIn /></main></>);
} else {
  let me: Me;
  try {
    me = await api("/v1/me", { schema: meReply });
  } catch {
    me = { id: "", email: "", name: await displayName() };
  }
  // Connecting makes or uses a project of your own: not while on the waitlist.
  root.render(me.allowed === false ? <OnWaitlist me={me} /> : <><Bar me={me} /><main className="px-4 pb-12"><Connect me={me} /></main></>);
}
