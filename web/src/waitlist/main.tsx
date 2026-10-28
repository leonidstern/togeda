// The waitlist, for admins (Leo 2026-10-28; services/api/src/waitlist.rs):
// everyone who asked to join, newest first, with Let In and Remove, and a
// field to let in any email by hand; below, the reviews people sent from the
// arranger's info bar (services/api/src/reviews.rs). Togeda sends no emails yet, so the page
// says to write to people yourself. Opened from the Projects section of the
// arranger's browser panel (Waitlist), or /waitlist.

import "../theme.css";
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { ago, api, ApiError, signedIn, type Me } from "../account";
import { Bar, SignIn } from "../home/Home";
import { meReply, reviewsReply, waitlistReply } from "../replies";
import { AskHost, askConfirm } from "../ui/ask";
import { cx, fieldClass, Push } from "../ui/kit";

type Review = { id: number; at: number; stars: number | null; body: string; name: string; email: string; project: string | null };

function Reviews() {
  const [reviews, setReviews] = useState<Review[] | null>(null);
  const [problem, setProblem] = useState("");
  useEffect(() => {
    api("/v1/reviews", { schema: reviewsReply }).then((r) => setReviews(r.reviews), () => setProblem("Can't load the reviews. Check your connection, then reload."));
  }, []);
  const rated = (reviews ?? []).filter((r) => r.stars);
  const average = rated.length ? (rated.reduce((a, r) => a + (r.stars ?? 0), 0) / rated.length).toFixed(1) : null;
  return (
    <section className="max-w-[640px] mx-auto mt-10 flex flex-col gap-3">
      <h1 className="m-0 text-[22px] font-medium">Reviews</h1>
      <p className="m-0 text-text2" id="reviews-summary">
        {problem || (reviews === null ? "Loading…" : reviews.length === 0 ? "No reviews yet. People send them with Leave a Review at the bottom of a project."
          : `${reviews.length} ${reviews.length === 1 ? "review" : "reviews"}${average ? `, ${average} of 5 stars on average` : ""}`)}
      </p>
      <ul id="reviews" className="m-0 p-0 list-none">
        {(reviews ?? []).map((r) => (
          <li key={r.id} className="py-2.5 border-b border-line flex flex-col gap-1" data-review={r.id}>
            <span className="text-[12px] text-text2 break-all">
              {r.name || "Someone"}{r.email ? ` (${r.email})` : ""}, {ago(r.at)}{r.project ? `, in “${r.project}”` : ""}
            </span>
            {r.stars && <span className="text-yellow" aria-label={`${r.stars} of 5 stars`}>{"★".repeat(r.stars)}<span className="text-text3">{"★".repeat(5 - r.stars)}</span><span className="ml-2 text-text2">{r.stars} of 5</span></span>}
            {r.body && <p className="m-0 whitespace-pre-wrap break-words">{r.body}</p>}
          </li>
        ))}
      </ul>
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
        <span className="text-[12px] text-text2">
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
  const h2 = "m-0 mt-4 text-[13px] font-medium text-text2";
  return (
    <section className="max-w-[640px] mx-auto mt-8 flex flex-col gap-3">
      <h1 className="m-0 text-[22px] font-medium">Waitlist</h1>
      <p className="m-0 text-text2">
        Only people you let in can make projects. Anyone can still open a project through a share link or an invite.
        Togeda doesn't send emails yet, so write to people yourself when you let them in.
      </p>
      <p className="m-0 text-[12px] text-text2" id="admins">Admins, always let in: {admins.join(", ") || "none"}</p>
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
        {me?.admin ? <><Waitlist /><Reviews /></> : (
          <p id="not-admin" className="max-w-[420px] mx-auto mt-[10vh] text-center text-text2">
            {me ? "Only Togeda admins can see the waitlist." : "Can't reach Togeda. Check your connection, then reload."}
          </p>
        )}
      </main>
      <AskHost />
    </>,
  );
}
