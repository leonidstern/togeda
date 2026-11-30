// Staging check page (/check.html): it shows that the services answer and
// sign-in works.
import { createClient, type SupabaseClient } from "@supabase/supabase-js";
import "./style.css";

const env = {
  api: import.meta.env.VITE_API_URL as string | undefined,
  relay: import.meta.env.VITE_RELAY_URL as string | undefined,
  supabaseUrl: import.meta.env.VITE_SUPABASE_URL as string | undefined,
  supabaseKey: import.meta.env.VITE_SUPABASE_ANON_KEY as string | undefined,
};

const app = document.querySelector<HTMLElement>("#app")!;
app.innerHTML = `
  <h1>DAW staging check</h1>
  <ul class="checks">
    <li data-check="api">API</li>
    <li data-check="relay">Sync relay</li>
    <li data-check="auth">Signed in</li>
  </ul>
  <p><button id="signin" hidden>Continue with Google</button></p>
  <p id="note" class="note"></p>
`;

function mark(check: string, ok: boolean, detail = ""): void {
  const li = app.querySelector<HTMLElement>(`[data-check="${check}"]`)!;
  li.dataset.ok = String(ok);
  li.title = detail;
  const extra = li.querySelector(".detail") ?? li.appendChild(document.createElement("span"));
  extra.className = "detail";
  extra.textContent = detail ? ` (${detail})` : "";
}

async function checkApi(): Promise<void> {
  if (!env.api) return mark("api", false, "VITE_API_URL not set");
  try {
    const res = await fetch(`${env.api}/healthz`);
    const body = (await res.json()) as { version?: string; db?: string };
    mark("api", res.ok, `version ${body.version ?? "?"}, db ${body.db ?? "?"}`);
  } catch (e) {
    mark("api", false, String(e));
  }
}

function checkRelay(): void {
  if (!env.relay) return mark("relay", false, "VITE_RELAY_URL not set");
  const ws = new WebSocket(`${env.relay}?project=00000000-0000-0000-0000-000000000000`);
  const timer = setTimeout(() => {
    mark("relay", false, "timeout");
    ws.close();
  }, 5000);
  ws.onopen = () => {
    clearTimeout(timer);
    mark("relay", true, "connected");
    ws.close();
  };
  ws.onerror = () => {
    clearTimeout(timer);
    mark("relay", false, "connection failed");
  };
}

async function setupAuth(): Promise<void> {
  if (!env.supabaseUrl || !env.supabaseKey) return mark("auth", false, "Supabase not configured");
  const supabase: SupabaseClient = createClient(env.supabaseUrl, env.supabaseKey);
  const { data } = await supabase.auth.getSession();
  const email = data.session?.user.email;
  mark("auth", Boolean(email), email ?? "not signed in");
  if (email) return;

  const button = app.querySelector<HTMLButtonElement>("#signin")!;
  button.hidden = false;
  button.onclick = async () => {
    const { error } = await supabase.auth.signInWithOAuth({
      provider: "google",
      options: { redirectTo: window.location.href },
    });
    if (error) app.querySelector("#note")!.textContent = error.message;
  };
}

void checkApi();
checkRelay();
void setupAuth();
