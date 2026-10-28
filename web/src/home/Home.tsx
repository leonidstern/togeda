// Home: sign-in (product-ux.md 2.1). Signed out: the waitlist (Leo
// 2026-10-28), with a small Google sign-in for people who have access, back
// to this page (Leo 2026-10-27 dropped the email link). Signed in there is no projects page (Leo
// 2026-10-27): ./main.tsx opens a project straight away, and projects are
// managed in the arranger's browser panel (Projects section).

import { useState } from "react";
import { api, ApiError, signInWithGoogle, signOut, type Me } from "../account";
import { personColor } from "../palette";
import { Avatar, cx, fieldClass, Push } from "../ui/kit";

const GOOGLE = (
  <svg width="16" height="16" viewBox="0 0 48 48" aria-hidden="true"><path fill="#FFC107" d="M43.6 20.5H42V20H24v8h11.3C33.7 32.7 29.2 36 24 36c-6.6 0-12-5.4-12-12s5.4-12 12-12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 12.9 4 4 12.9 4 24s8.9 20 20 20 20-8.9 20-20c0-1.3-.1-2.4-.4-3.5z" /><path fill="#FF3D00" d="M6.3 14.7l6.6 4.8C14.7 15.1 19 12 24 12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 16.3 4 9.7 8.3 6.3 14.7z" /><path fill="#4CAF50" d="M24 44c5.2 0 9.9-2 13.4-5.2l-6.2-5.2C29.2 35.1 26.7 36 24 36c-5.2 0-9.6-3.3-11.3-7.9l-6.5 5C9.5 39.6 16.2 44 24 44z" /><path fill="#1976D2" d="M43.6 20.5H42V20H24v8h11.3c-.8 2.2-2.2 4.2-4.1 5.6l6.2 5.2C37 39.2 44 34 44 24c0-1.3-.1-2.4-.4-3.5z" /></svg>
);

/** Sign in with Google, back to this page (the Session app's connect page). */
export function SignIn() {
  const [msg, setMsg] = useState({ text: "", err: false });
  return (
    <section className="signin max-w-[360px] mx-auto mt-[10vh] flex flex-col gap-3 text-center">
      <h1 className="m-0 text-[22px] font-medium">Make music together</h1>
      <p className="m-0 text-text2">Sign in to open your projects. The first time, you start in a demo song of your own.</p>
      <Push id="google" className="!h-ctl-lg !bg-white !text-ink font-medium"
        onPress={async () => { const e = await signInWithGoogle(); if (e) setMsg({ text: e, err: true }); }}>{GOOGLE}Continue with Google</Push>
      <p className={cx("msg m-0", msg.err ? "text-red" : "text-text2")} role="status" id="msg">{msg.text}</p>
    </section>
  );
}

/** Home, signed out (Leo 2026-10-28): the waitlist form, and a small sign-in
    for people who have access. services/api/src/waitlist.rs. */
export function Waitlist() {
  const [email, setEmail] = useState("");
  const [website, setWebsite] = useState(""); // never shown: only bots fill it in
  const [joined, setJoined] = useState(false);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState({ text: "", err: false });
  const join = async () => {
    if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email.trim())) { setMsg({ text: "Enter your email, like name@example.com.", err: true }); return; }
    setBusy(true);
    try {
      await api("/v1/waitlist", { method: "POST", body: { email: email.trim(), website } });
      setJoined(true);
      setMsg({ text: "", err: false });
    } catch (e) {
      setMsg({ err: true, text: e instanceof ApiError && e.status === 429
        ? "Lots of people are joining right now. Try again in a minute."
        : e instanceof ApiError && e.status === 400 ? "Enter your email, like name@example.com." : "Can't reach Togeda. Check your connection and try again." });
    }
    setBusy(false);
  };
  return (
    <section className="signin max-w-[320px] mx-auto mt-[10vh] px-2 flex flex-col gap-3 text-center">
      <h1 className="m-0 text-[22px] font-medium">Togeda is in private beta</h1>
      {joined ? (
        <p id="joined" className="m-0 text-text2" role="status">You're on the list. We'll email {email.trim()} when it's your turn.</p>
      ) : (
        <>
          <p className="m-0 text-text2">Make music together in the browser. Leave your email and we'll let you know when it's your turn.</p>
          <form noValidate className="flex flex-col gap-2" onSubmit={(e) => { e.preventDefault(); void join(); }}>
            <input id="waitlist-email" className={fieldClass} type="email" name="email" autoComplete="email"
              placeholder="name@example.com" aria-label="Email" value={email} maxLength={254} onChange={(e) => setEmail(e.target.value)} />
            <input name="website" tabIndex={-1} autoComplete="off" aria-hidden="true" value={website}
              onChange={(e) => setWebsite(e.target.value)} className="absolute -left-[9999px] w-px h-px opacity-0" />
            <Push primary type="submit" id="join" isDisabled={busy}>Join the Waitlist</Push>
          </form>
        </>
      )}
      <p className={cx("msg m-0", msg.err ? "text-red" : "text-text2")} role="status" id="msg">{msg.text}</p>
      <div className="mt-6 pt-4 border-t border-line flex flex-col items-center gap-2">
        <p className="m-0 text-[12px] text-text3">Already have access?</p>
        <Push small id="google" onPress={async () => { const e = await signInWithGoogle(); if (e) setMsg({ text: e, err: true }); }}>{GOOGLE}Sign In with Google</Push>
      </div>
    </section>
  );
}

/** Signed in, not let in yet, and nothing shared with them. */
export function OnWaitlist({ me }: { me: Me }) {
  return (
    <>
      <Bar me={me} />
      <main id="app" className="max-w-[340px] mx-auto px-6 mt-[10vh] flex flex-col gap-3 text-center">
        <h1 className="m-0 text-[22px] font-medium">You're on the waitlist</h1>
        <p id="on-waitlist" className="m-0 text-text2">Togeda is in private beta. We added <span className="whitespace-nowrap">{me.email || "your email"}</span> to the list and we'll email you when it's your turn.</p>
        <p className="m-0 text-text2">If someone shares a project with you, sign in again and it opens here.</p>
      </main>
    </>
  );
}

/** While ./main.tsx picks a project to open, and what went wrong if it can't. */
export function Opening({ me, problem, onRetry }: { me: Me; problem: string; onRetry: () => void }) {
  return (
    <>
      <Bar me={me} />
      <main id="app" className="max-w-[420px] mx-auto px-4 mt-[10vh] flex flex-col gap-3 text-center">
        <p id="opening" className="m-0 text-text2" role="status">{problem || "Opening your project…"}</p>
        {problem && <Push primary id="retry" className="!h-ctl-lg" onPress={onRetry}>Try Again</Push>}
      </main>
    </>
  );
}

// The Togeda mark, also the favicon and the Togeda Bridge icon (bridge/tools/make-icon.py).
const Logo = () => (
  <svg viewBox="0 4 20 12" width="20" height="12" fill="currentColor" aria-hidden="true">
    <path d="M0 4.4H20V16H15.23A5.6 5.6 0 1 0 4.77 16H0Z" />
  </svg>
);

export function Bar({ me }: { me: Me | null }) {
  return (
    <header id="bar" className="h-[52px] flex items-center gap-3 px-4 bg-toolbar border-b border-line shadow-[inset_0_-1px_0_rgba(255,255,255,0.04)]">
      <span className="brand flex items-center gap-2 font-medium tracking-[0.3px]"><Logo />Togeda</span>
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
