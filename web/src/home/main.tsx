// In the Togeda window no account is needed: see below.
// studio.togeda.app: signed out shows the waitlist (Leo 2026-10-28) with a
// small sign-in; signed in opens a project at once, as there is no projects
// page (Leo 2026-10-27). The project this browser had open last, else the
// most recently edited one; with none at all, a new "Demo Song" that the
// arranger fills with the demo (?demo=1). Someone not let in yet with
// nothing shared sees "You're on the waitlist".

import "../theme.css";
import { createRoot } from "react-dom/client";
import { api, ApiError, displayName, lastProject, projectUrl, signedIn, type Me } from "../account";
import { createdReply, meReply, projectsReply } from "../replies";
import { Bar, OnWaitlist, Opening, Waitlist } from "./Home";
import { registerServiceWorker } from "../offline";
import { blockNativeMenu } from "../ui/nativeMenu";
import { inApp } from "../app";
import { addLocalProject, localProjects } from "../localProjects";

registerServiceWorker();
blockNativeMenu();
const root = createRoot(document.getElementById("root")!);

async function open(me: Me) {
  root.render(<Opening me={me} problem="" onRetry={() => void open(me)} />);
  // The Togeda window opens where you left off at once, with or without a
  // network (Leo 2026-11-08, best practices): the last song, else the newest
  // song made on this computer. The server is asked only when there's neither.
  const here = lastProject() ?? [...localProjects()].filter((p) => !p.trashed).sort((a, b) => b.at - a.at)[0]?.id ?? null;
  if (inApp && here) { location.replace(projectUrl(here)); return; }
  try {
    const get = async (f: string) => (await api(`/v1/projects?filter=${f}`, { schema: projectsReply })).projects;
    const all = [...(await get("mine")), ...(await get("shared"))].filter((p) => !p.trashedAt);
    const last = lastProject();
    // The Togeda window's last song may be one only on this computer.
    if (inApp && last && localProjects().some((p) => p.id === last)) { location.replace(projectUrl(last)); return; }
    const pick = all.find((p) => p.id === last) ?? all.sort((a, b) => b.editedAt - a.editedAt)[0];
    if (pick) { location.replace(projectUrl(pick.id)); return; }
    if (inApp) { location.replace(projectUrl(addLocalProject("Demo Song").id, { demo: "1" })); return; }
    if (me.allowed === false) { root.render(<OnWaitlist me={me} />); return; }
    const made = await api("/v1/projects", { method: "POST", body: { name: "Demo Song" }, schema: createdReply });
    location.replace(projectUrl(made.id, { demo: "1" }));
  } catch (e) {
    if (e instanceof ApiError && e.status === 403 && e.message === "waitlist") { root.render(<OnWaitlist me={me} />); return; }
    // No network: the last song still opens, from this computer.
    if (!(e instanceof ApiError) && here) { location.replace(projectUrl(here)); return; }
    const problem = e instanceof ApiError && e.status === 401
      ? "The server did not accept your sign-in. Sign out and sign in again."
      : "Can't reach Togeda. Check your connection, then reload.";
    root.render(<Opening me={me} problem={problem} onRetry={() => void open(me)} />);
  }
}

// Offline, an hour after sign-in Supabase can't refresh the token and says
// "signed out"; the window still has the session it keeps on disk, so the
// last song opens (the token is refreshed once the network is back).
const keptSession = () => { try { return Object.keys(localStorage).some((k) => /^sb-.*-auth-token$/.test(k)); } catch { return false; } };
if (inApp && !navigator.onLine && keptSession() && (lastProject() || localProjects().length)) {
  await open({ id: "", email: "", name: await displayName() });
} else if (inApp && !(await signedIn())) {
  // The Togeda window needs no account (Leo 2026-11-08, "login only on share"):
  // the last song on this computer, else a new local Demo Song.
  const local = localProjects();
  const last = lastProject();
  const pick = local.find((p) => p.id === last) ?? [...local].filter((p) => !p.trashed).sort((a, b) => b.at - a.at)[0];
  if (pick) location.replace(projectUrl(pick.id));
  else location.replace(projectUrl(addLocalProject("Demo Song").id, { demo: "1" }));
} else if (!(await signedIn())) {
  root.render(<><Bar me={null} /><main id="app" className="max-w-[1120px] mx-auto px-4 pt-5 pb-12"><Waitlist /></main></>);
} else {
  let me: Me;
  try {
    me = await api("/v1/me", { schema: meReply });
  } catch {
    me = { id: "", email: "", name: await displayName() };
  }
  await open(me);
}
