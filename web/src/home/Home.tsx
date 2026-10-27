// Home: sign-in (product-ux.md 2.1). Signed out: Google or an email magic
// link, back to this page. Signed in there is no projects page (Leo
// 2026-10-27): ./main.tsx opens a project straight away, and projects are
// managed in the arranger's browser panel (Projects section).

import { useState } from "react";
import { signInWithEmail, signInWithGoogle, signOut, type Me } from "../account";
import { personColor } from "../palette";
import { Avatar, cx, fieldClass, Push } from "../ui/kit";

const GOOGLE = (
  <svg width="16" height="16" viewBox="0 0 48 48" aria-hidden="true"><path fill="#FFC107" d="M43.6 20.5H42V20H24v8h11.3C33.7 32.7 29.2 36 24 36c-6.6 0-12-5.4-12-12s5.4-12 12-12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 12.9 4 4 12.9 4 24s8.9 20 20 20 20-8.9 20-20c0-1.3-.1-2.4-.4-3.5z" /><path fill="#FF3D00" d="M6.3 14.7l6.6 4.8C14.7 15.1 19 12 24 12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 16.3 4 9.7 8.3 6.3 14.7z" /><path fill="#4CAF50" d="M24 44c5.2 0 9.9-2 13.4-5.2l-6.2-5.2C29.2 35.1 26.7 36 24 36c-5.2 0-9.6-3.3-11.3-7.9l-6.5 5C9.5 39.6 16.2 44 24 44z" /><path fill="#1976D2" d="M43.6 20.5H42V20H24v8h11.3c-.8 2.2-2.2 4.2-4.1 5.6l6.2 5.2C37 39.2 44 34 44 24c0-1.3-.1-2.4-.4-3.5z" /></svg>
);

export function SignIn({ backTo = "here" }: { backTo?: string }) {
  const [email, setEmail] = useState("");
  const [msg, setMsg] = useState({ text: "", err: false });
  return (
    <section className="signin max-w-[360px] mx-auto mt-[10vh] flex flex-col gap-3 text-center">
      <h1 className="m-0 text-[22px] font-medium">Make music together</h1>
      <p className="m-0 text-text2">Sign in to open your projects. The first time, you start in a demo song of your own.</p>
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
        <Push primary type="submit" className="!h-ctl-lg">Email Me a Sign-In Link</Push>
      </form>
      <p className={cx("msg m-0", msg.err ? "text-red" : "text-text2")} role="status" id="msg">{msg.text}</p>
    </section>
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
