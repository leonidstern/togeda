// OAuth consent page for AI assistants (Claude and other MCP clients) that
// connect to the relay's /mcp server. Supabase Auth is the authorization
// server: it sends the user here with ?authorization_id=; we show who is
// asking and approve or deny, and Supabase redirects back to the client.
// Its access tokens are ordinary user tokens, so the assistant gets exactly
// the user's own roles. Set as the Authorization Path in Supabase.

import "../theme.css";
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { api, signedIn, supabase, type Me } from "../account";
import { Bar, SignIn } from "../home/Home";
import { Push } from "../ui/kit";

type Details = { authorization_id: string; client: { name: string; uri: string }; user: { email: string } };

const id = new URLSearchParams(location.search).get("authorization_id") ?? "";
const root = createRoot(document.getElementById("root")!);

function Consent({ me }: { me: Me }) {
  const [d, setD] = useState<Details | null>(null);
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    void (async () => {
      const sb = supabase();
      if (!sb) return setErr("Sign-in is not set up here.");
      if (!id) return setErr("This link is missing its request. Start connecting again from your assistant.");
      const { data, error } = await sb.auth.oauth.getAuthorizationDetails(id);
      if (error) return setErr(error.message);
      if ("authorization_id" in data) setD(data as Details);
      else location.href = data.redirect_url; // approved before
    })();
  }, []);
  const decide = async (ok: boolean) => {
    setBusy(true);
    const sb = supabase()!;
    const { data, error } = ok
      ? await sb.auth.oauth.approveAuthorization(id, { skipBrowserRedirect: true })
      : await sb.auth.oauth.denyAuthorization(id, { skipBrowserRedirect: true });
    if (error) { setErr(error.message); setBusy(false); return; }
    location.href = data.redirect_url;
  };
  if (err) return <p className="text-red text-center mt-[10vh]" role="alert" id="msg">{err}</p>;
  if (!d) return <p className="text-text2 text-center mt-[10vh]">Loading…</p>;
  const name = d.client.name || "An assistant";
  return (
    <section id="consent" className="max-w-[400px] mx-auto mt-[10vh] flex flex-col gap-3">
      <h1 className="m-0 text-[20px] font-bold text-center">Connect {name}?</h1>
      <p className="m-0 text-text2">{name} will act as you ({me.name}, {d.user.email}) in the projects you can open:</p>
      <ul className="m-0 pl-5 text-text2 flex flex-col gap-1">
        <li>see your projects, their tracks and clips</li>
        <li>read comments, and add, reply to and resolve them where you can comment</li>
      </ul>
      <p className="m-0 text-text3 text-[12px]">It can't change the music, and it only has the access you have.</p>
      <div className="flex gap-2 justify-end mt-2">
        <Push id="deny" isDisabled={busy} onPress={() => void decide(false)}>Deny</Push>
        <Push primary id="allow" isDisabled={busy} onPress={() => void decide(true)}>Allow</Push>
      </div>
    </section>
  );
}

if (!(await signedIn())) {
  root.render(<><Bar me={null} /><main className="max-w-[1120px] mx-auto px-4 pt-5 pb-12"><SignIn backTo="here to finish connecting" /></main></>);
} else {
  const me = await api<Me>("/v1/me").catch(() => ({ id: "", email: "", name: "you" }) as Me);
  root.render(<><Bar me={me} /><main className="px-4 pb-12"><Consent me={me} /></main></>);
}
