// The waitlist, for admins (Leo 2026-10-28; services/api/src/waitlist.rs):
// everyone who asked to join, newest first, with Let In and Remove, and a
// field to let in any email by hand; below, the feedback people sent from
// the arranger's info bar (services/api/src/feedback.rs), as tasks: tick
// Done and an item moves to Done below, untick to bring it back (Leo
// 2026-10-28, "complete feedback as a tasks"). Togeda sends no
// emails yet, so the page says to write to people yourself. Nothing in the
// app links here (Leo 2026-10-28: "just give me a link"): admins open
// studio.togeda.app/waitlist. Each item can unfold what the person was
// doing when they sent it (issue #218), and says when other reports share
// its fingerprint (the same problem).

import "../theme.css";
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { ago, api, ApiError, signedIn, type Me } from "../account";
import { Bar, SignIn } from "../home/Home";
import { feedbackReply, meReply, waitlistReply } from "../replies";
import { AskHost, askConfirm } from "../ui/ask";
import { Checkbox, cx, fieldClass, Push } from "../ui/kit";
import { TakePlayer } from "../arrange/ui/VoiceNote";

type Note = { id: number; at: number; body: string; name: string; email: string; project: string | null; doneAt: number | null;
  context: Record<string, unknown> | null; fingerprint: string | null; same: number; voice: { secs: number; wave: string } | null };

/** Their voice note: the audio is fetched once the page shows it (it needs an admin's sign-in, so no plain src). */
function NoteVoice({ id, secs, wave }: { id: number; secs: number; wave: string }) {
  const [url, setUrl] = useState<string | null>(null);
  const [problem, setProblem] = useState(false);
  useEffect(() => {
    let made: string | null = null;
    api(`/v1/feedback/${id}/voice`, { raw: true })
      .then((b) => { made = URL.createObjectURL(new Blob([b])); setUrl(made); }, () => setProblem(true));
    return () => { if (made) URL.revokeObjectURL(made); };
  }, [id]);
  if (problem) return <span className="text-sm text-red">Can't load the voice note. Reload to try again.</span>;
  return url ? <div className="max-w-[360px]"><TakePlayer url={url} secs={secs} wave={wave} /></div> : <span className="text-sm text-text2">Loading the voice note…</span>;
}

const lines = (v: unknown): string[] => (Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);
const mono = "m-0 max-h-[260px] overflow-auto rounded-2 bg-lane px-2 py-1.5 text-xs leading-[1.4] whitespace-pre-wrap break-all select-text";

/** What they were doing when they sent it (web/src/trace/trace.ts, issue #218): folded under the item. */
function Context({ c }: { c: Record<string, unknown> }) {
  const [session, setSession] = useState(false);
  const env = (c.env ?? {}) as Record<string, unknown>;
  const s = c.session as { from?: number; to?: number; events?: number; lines?: unknown } | undefined;
  const flags = lines(c.flags), events = lines(c.events);
  const h = "m-0 text-xs font-medium text-text2";
  return (
    <div className="flex flex-col gap-2 mt-1" data-context="">
      <span className="text-sm text-text2">Togeda {String(c.build ?? "?")} · {String(env.browser ?? "?")} · {String(env.os ?? "?")} · {String(env.screen ?? "")}{env.memoryGB ? ` · ${String(env.memoryGB)} GB` : ""}</span>
      {flags.length > 0 && (<><h4 className={h}>Look here first</h4><pre className={cx(mono, "text-red")} data-flags="">{flags.join("\n")}</pre></>)}
      <h4 className={h}>Where they were</h4>
      <pre className={mono}>{JSON.stringify(c.state ?? {}, null, 1)}</pre>
      <h4 className={h}>What they did last</h4>
      <pre className={mono} data-events="">{events.join("\n") || "Nothing yet."}</pre>
      {(c.pointer as { now?: string } | undefined)?.now && <span className="text-sm text-text2">Pointer over: {String((c.pointer as { now: string }).now)}</span>}
      {s && (
        <div className="flex flex-col gap-2">
          <div><Push small onPress={() => setSession(!session)}>{session ? "Hide Their Session" : `Show Their Session (${s.events ?? 0} events)`}</Push></div>
          {session && <pre className={mono} data-session="">{lines(s.lines).join("\n")}</pre>}
        </div>
      )}
      {c.names != null && (<><h4 className={h}>Names</h4><pre className={mono}>{JSON.stringify(c.names, null, 1)}</pre></>)}
    </div>
  );
}

function NoteRow({ n, onDone }: { n: Note; onDone: (done: boolean) => void }) {
  const [open, setOpen] = useState(false);
  return (
    <li className={cx("py-2.5 border-b border-line flex gap-3 items-start", n.doneAt != null && "text-text2")} data-feedback={n.id}>
      <span className="flex-1 min-w-0 flex flex-col gap-1">
        <span className="text-sm text-text2 break-all">
          {n.name || "Someone"}{n.email ? ` (${n.email})` : ""}, {ago(n.at)}{n.project ? `, in “${n.project}”` : ""}
          {n.doneAt != null ? `. Done ${ago(n.doneAt)}` : ""}
        </span>
        <p className="m-0 whitespace-pre-wrap break-words">{n.body}</p>
        {n.voice && <NoteVoice id={n.id} secs={n.voice.secs} wave={n.voice.wave} />}
        {(n.same > 1 || n.context) && (
          <span className="flex flex-wrap items-center gap-2">
            {n.same > 1 && <span className="text-sm text-text2" data-same={n.same}>Same problem in {n.same - 1} other {n.same === 2 ? "report" : "reports"} ({n.fingerprint})</span>}
            {n.context && <Push small onPress={() => setOpen(!open)}>{open ? "Hide What They Did" : "Show What They Did"}</Push>}
          </span>
        )}
        {open && n.context && <Context c={n.context} />}
      </span>
      <Checkbox className="flex-none mt-0.5" isSelected={n.doneAt != null} onChange={onDone} data-done-box="">Done</Checkbox>
    </li>
  );
}

function Feedback() {
  const [notes, setNotes] = useState<Note[] | null>(null);
  const [problem, setProblem] = useState("");
  useEffect(() => {
    api("/v1/feedback", { schema: feedbackReply }).then((r) => setNotes(r.feedback), () => setProblem("Can't load the feedback. Check your connection, then reload."));
  }, []);
  // Ticked here at once; put back if the api says no.
  const mark = async (n: Note, done: boolean) => {
    const set = (doneAt: number | null) => setNotes((all) => all && all.map((x) => (x.id === n.id ? { ...x, doneAt } : x)));
    set(done ? Date.now() : null);
    try {
      await api("/v1/feedback/done", { method: "POST", body: { id: n.id, done } });
      setProblem("");
    } catch {
      set(n.doneAt);
      setProblem("That did not save. Check your connection and try again.");
    }
  };
  const open = (notes ?? []).filter((n) => n.doneAt == null);
  const done = (notes ?? []).filter((n) => n.doneAt != null).sort((a, b) => b.doneAt! - a.doneAt!);
  const h2 = "m-0 mt-4 text-base font-medium text-text2";
  return (
    <section className="max-w-[640px] mx-auto mt-10 flex flex-col gap-3">
      <h1 className="m-0 text-display font-medium">Feedback</h1>
      <p className={cx("m-0", problem ? "text-red" : "text-text2")} id="feedback-summary" role="status">
        {problem || (notes === null ? "Loading…" : notes.length === 0 ? "No feedback yet. People send it with the bug button at the bottom right of a project."
          : "From people using Togeda, newest first. Tick Done when you've dealt with one; untick to bring it back.")}
      </p>
      {notes !== null && notes.length > 0 && (
        <>
          <h2 className={h2}>To Do · {open.length}</h2>
          {open.length === 0 && <p className="m-0 text-text2">Nothing left to do.</p>}
          <ul id="feedback" className="m-0 p-0 list-none">
            {open.map((n) => <NoteRow key={n.id} n={n} onDone={(d) => void mark(n, d)} />)}
          </ul>
          <h2 className={h2}>Done · {done.length}</h2>
          <ul id="feedback-done" className="m-0 p-0 list-none">
            {done.map((n) => <NoteRow key={n.id} n={n} onDone={(d) => void mark(n, d)} />)}
          </ul>
        </>
      )}
    </section>
  );
}

type Person = { email: string; joinedAt: number; source: string; letInAt: number | null; account: boolean };

const FROM: Record<string, string> = {
  form: "joined with the form",
  "sign-in": "signed in with Google",
  invite: "invited to a project",
  admin: "added by an admin",
  before: "had access before the waitlist",
};

function Row({ p, busy, onLetIn, onRemove }: { p: Person; busy: boolean; onLetIn: () => void; onRemove: () => void }) {
  return (
    <li className="flex flex-wrap items-center gap-x-3 gap-y-2 py-2.5 border-b border-line" data-email={p.email}>
      <span className="flex-1 min-w-[200px] flex flex-col gap-0.5">
        <span className="break-all">{p.email}</span>
        <span className="text-sm text-text2">
          {p.letInAt ? `Let in ${ago(p.letInAt)}` : `Asked ${ago(p.joinedAt)}`}, {FROM[p.source] ?? p.source}
          {p.account ? ", has an account" : ""}
        </span>
      </span>
      <span className="flex gap-2">
        {!p.letInAt && <Push small primary isDisabled={busy} onPress={onLetIn} data-let-in>Let In</Push>}
        <Push small isDisabled={busy} onPress={onRemove} data-remove>Remove</Push>
      </span>
    </li>
  );
}

function Waitlist() {
  const [people, setPeople] = useState<Person[] | null>(null);
  const [admins, setAdmins] = useState<string[]>([]);
  const [email, setEmail] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState({ text: "", err: false });
  const load = async () => {
    try {
      const r = await api("/v1/waitlist", { schema: waitlistReply });
      setPeople(r.people);
      setAdmins(r.admins);
    } catch {
      setMsg({ text: "Can't load the waitlist. Check your connection, then reload.", err: true });
    }
  };
  useEffect(() => { void load(); }, []);
  const act = async (what: () => Promise<unknown>, done: string) => {
    setBusy(true);
    try {
      await what();
      setMsg({ text: done, err: false });
    } catch (e) {
      setMsg({ text: e instanceof ApiError && e.status === 400 ? "That isn't an email address." : "That did not work. Check your connection and try again.", err: true });
    }
    await load();
    setBusy(false);
  };
  const letIn = (to: string) => act(() => api("/v1/waitlist/let-in", { method: "POST", body: { email: to } }),
    `${to} can sign in and make projects now. Togeda doesn't send emails yet, so let them know yourself.`);
  const remove = async (p: Person) => {
    const ok = await askConfirm({
      title: `Remove ${p.email}?`, ok: "Remove", danger: true,
      message: p.letInAt
        ? "They can't make new projects any more. Projects they own or that are shared with them stay open to them."
        : "They leave the waitlist. They can join it again.",
    });
    if (ok) await act(() => api("/v1/waitlist/remove", { method: "POST", body: { email: p.email } }), `Removed ${p.email}.`);
  };
  const waiting = (people ?? []).filter((p) => !p.letInAt);
  const letInList = (people ?? []).filter((p) => p.letInAt);
  const h2 = "m-0 mt-4 text-base font-medium text-text2";
  return (
    <section className="max-w-[640px] mx-auto mt-8 flex flex-col gap-3">
      <h1 className="m-0 text-display font-medium">Waitlist</h1>
      <p className="m-0 text-text2">
        Only people you let in can make projects. Anyone can still open a project through a share link or an invite.
        Togeda doesn't send emails yet, so write to people yourself when you let them in.
      </p>
      <p className="m-0 text-sm text-text2" id="admins">Admins, always let in: {admins.join(", ") || "none"}</p>
      <form noValidate className="flex flex-wrap gap-2" onSubmit={(e) => { e.preventDefault(); if (email.trim()) { void letIn(email.trim()); setEmail(""); } }}>
        <input id="let-in-email" className={cx(fieldClass, "flex-1 min-w-[200px]")} type="email" placeholder="name@example.com"
          aria-label="Email to let in" autoComplete="off" value={email} onChange={(e) => setEmail(e.target.value)} />
        <Push primary type="submit" id="let-in" isDisabled={busy || !email.trim()}>Let In</Push>
      </form>
      <p className={cx("m-0", msg.err ? "text-red" : "text-text2")} role="status" id="msg">{msg.text}</p>
      {people === null ? <p className="m-0 text-text2">Loading…</p> : (
        <>
          <h2 className={h2}>Waiting · {waiting.length}</h2>
          {waiting.length === 0 ? <p className="m-0 text-text2">Nobody is waiting.</p> : (
            <ul id="waiting" className="m-0 p-0 list-none">
              {waiting.map((p) => <Row key={p.email} p={p} busy={busy} onLetIn={() => void letIn(p.email)} onRemove={() => void remove(p)} />)}
            </ul>
          )}
          <h2 className={h2}>Let In · {letInList.length}</h2>
          <ul id="let-in-list" className="m-0 p-0 list-none">
            {letInList.map((p) => <Row key={p.email} p={p} busy={busy} onLetIn={() => {}} onRemove={() => void remove(p)} />)}
          </ul>
        </>
      )}
    </section>
  );
}

const root = createRoot(document.getElementById("root")!);

if (!(await signedIn())) {
  root.render(<><Bar me={null} /><main className="max-w-[1120px] mx-auto px-4 pt-5 pb-12"><SignIn /></main></>);
} else {
  let me: Me | null = null;
  try { me = await api("/v1/me", { schema: meReply }); } catch { /* shown below */ }
  root.render(
    <>
      <Bar me={me} />
      <main className="px-4 pb-12">
        {me?.admin ? <><Waitlist /><Feedback /></> : (
          <p id="not-admin" className="max-w-[420px] mx-auto mt-[10vh] text-center text-text2">
            {me ? "Only Togeda admins can see the waitlist." : "Can't reach Togeda. Check your connection, then reload."}
          </p>
        )}
      </main>
      <AskHost />
    </>,
  );
}
