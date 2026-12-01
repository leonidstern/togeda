// Where sign-in on the web lands for the Togeda app on a Mac (Leo 2026-12-01, "move sign in to the web only"):
// the app opened Google's sign-in in this browser (native/old_app/mac/Studio.mm signInWith); Supabase sends the person
// here with a one-time code, and this page hands it to the app (togeda-bridge://auth). Only the app holds the
// verifier the code needs, so the code is worth nothing to anyone else. Nothing is signed in in this browser.
import "./theme.css";

const q = new URLSearchParams(location.search);
const code = q.get("code"), state = q.get("state");
const error = q.get("error_description") ?? q.get("error");

const back = new URL("togeda-bridge://auth");
if (code) back.searchParams.set("code", code);
if (state) back.searchParams.set("state", state);
if (error) back.searchParams.set("error_description", error);

const main = document.getElementById("app")!;
main.style.cssText = "min-height:100vh;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:12px;"
  + "background:var(--color-well);color:var(--color-text);font:var(--text-base)/1.4 var(--font-sans);text-align:center;padding:24px";
const line = (text: string, color = "var(--color-text)") => {
  const p = document.createElement("p");
  p.textContent = text;
  p.style.cssText = `margin:0;color:${color}`;
  main.append(p);
};

if (!state) {
  line("This page finishes signing in to the Togeda app. Start from Sign In in Togeda.");
} else if (!code) {
  line("Sign-in didn't finish.");
  if (error) line(error, "var(--color-text2)");
  line("Try again from Togeda.", "var(--color-text2)");
  location.href = back.href; // the app stops waiting
} else {
  line("You're signed in. Going back to Togeda…");
  const open = document.createElement("a");
  open.href = back.href;
  open.textContent = "Open Togeda";
  open.style.cssText = "color:var(--color-white);background:var(--color-accent);border-radius:var(--radius-2);padding:6px 14px;text-decoration:none";
  main.append(open);
  line("You can close this tab afterwards.", "var(--color-text2)");
  location.href = back.href;
}
