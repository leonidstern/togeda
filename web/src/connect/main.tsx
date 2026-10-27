// Connect an app to this account (services/api/src/apps.rs). The Session
// app on iPhone and iPad opens /connect?app=session&challenge=<hex>&state=<s>
// in the system's sign-in sheet. Signed out: the home sign-in, back here.
// Signed in: Connect gets a one-time code and returns it to the app's own
// address, which closes the sheet; Cancel returns without one. Below, the
// apps already connected, each with Disconnect.

import "../theme.css";
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { ago, api, ApiError, displayName, signedIn, signOut, type Me } from "../account";
import { Bar, SignIn } from "../home/Home";
import { Push } from "../ui/kit";

/** Where each app gets its answer. Only these apps, so no one can borrow the page. */
const RETURN: Record<string, { name: string; url: string; what: string }> = {
  session: {
    name: "Session",
    url: "com.leonidstern.session://daw-connect",
    what: "Session on your iPhone or iPad can then save the jams you record to your projects.",
  },
};

type Linked = { id: string; app: string; device: string; createdAt: number; usedAt: number };

const q = new URLSearchParams(location.search);
const app = RETURN[q.get("app") ?? ""];
const challenge = q.get("challenge") ?? "";
const state = q.get("state") ?? "";
const valid = Boolean(app) && /^[0-9a-f]{64}$/.test(challenge) && /^[A-Za-z0-9_-]{8,128}$/.test(state);

function back(params: Record<string, string>) {
  location.href = `${app!.url}?${new URLSearchParams({ ...params, state })}`;
}

function Linked({ onError }: { onError: (e: string) => void }) {
  const [apps, setApps] = useState<Linked[]>([]);
  const load = () => api<{ apps: Linked[] }>("/v1/apps").then((r) => setApps(r.apps), () => {});
  useEffect(() => { void load(); }, []);
  if (!apps.length) return null;
  return (
    <section className="mt-8 text-left">
      <h2 className="m-0 mb-2 text-[13px] font-semibold text-text2">Connected apps</h2>
      <ul className="m-0 p-0 list-none flex flex-col gap-1.5">
        {apps.map((a) => (
          <li key={a.id} className="flex items-center gap-2 rounded-lg bg-side px-3 py-2" data-app={a.id}>
            <span className="flex-1 min-w-0">
              <span className="block overflow-hidden text-ellipsis whitespace-nowrap">{RETURN[a.app]?.name ?? a.app}{a.device ? ` on ${a.device}` : ""}</span>
              <span className="block text-[11px] text-text3">Last used {ago(a.usedAt)}</span>
            </span>
            <Push small danger onPress={async () => {
              try { await api(`/v1/apps/${a.id}`, { method: "DELETE" }); await load(); } catch (e) { onError(String(e)); }
            }}>Disconnect</Push>
          </li>
        ))}
      </ul>
    </section>
  );
}

function Connect({ me }: { me: Me }) {
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState("");
  return (
    <section id="connect" className="max-w-[400px] mx-auto mt-[8vh] flex flex-col gap-3 text-center">
      <h1 className="m-0 text-[22px] font-bold">Connect {app!.name}</h1>
      <p className="m-0 text-text2">{app!.what}</p>
      <p className="m-0">Connecting as <b>{me.name}</b>{me.email ? <span className="text-text2"> ({me.email})</span> : null}.</p>
      <Push primary id="connect-go" className="!h-[38px]" isDisabled={busy} onPress={async () => {
        setBusy(true);
        try {
          const { code } = await api<{ code: string }>("/v1/apps/code", { method: "POST", body: { app: q.get("app"), challenge } });
          setMsg(`Going back to ${app!.name}…`);
          back({ code });
        } catch (e) {
          setBusy(false);
          setMsg(e instanceof ApiError && e.status === 401 ? "Your sign-in ran out. Sign out and sign in again." : `Could not connect: ${String(e)}`);
        }
      }}>Connect</Push>
      <Push id="connect-cancel" className="!h-[38px]" onPress={() => back({ error: "cancelled" })}>Cancel</Push>
      <p className="m-0 text-[12px] text-text3">
        Not you? <button className="border-0 bg-transparent p-0 text-accent underline cursor-pointer" onClick={async () => { await signOut(); location.reload(); }}>Sign out</button>
      </p>
      <p className="m-0 text-text2" role="status" id="msg">{msg}</p>
      <Linked onError={setMsg} />
    </section>
  );
}

const root = createRoot(document.getElementById("root")!);

if (!valid) {
  root.render(<><Bar me={null} /><main className="max-w-[400px] mx-auto mt-[10vh] px-4 text-center">
    <h1 className="m-0 mb-2 text-[22px] font-bold">Nothing to connect</h1>
    <p className="m-0 text-text2">Open Session on your iPhone or iPad and tap Connect with DAW.</p>
  </main></>);
} else if (!(await signedIn())) {
  root.render(<><Bar me={null} /><main className="max-w-[1120px] mx-auto px-4 pt-5 pb-12"><SignIn backTo={`here to connect ${app!.name}`} /></main></>);
} else {
  let me: Me;
  try {
    me = await api<Me>("/v1/me");
  } catch {
    me = { id: "", email: "", name: await displayName() };
  }
  root.render(<><Bar me={me} /><main className="px-4 pb-12"><Connect me={me} /></main></>);
}
