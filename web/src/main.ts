// Thin shell. For now this is the staging check page: it shows that the
// page is cross-origin isolated, the services answer, sign-in works and the
// Wasm engine plays on its Audio Worklet thread. No audio or drawing in JS.
import { createClient, type SupabaseClient } from "@supabase/supabase-js";
import "./style.css";

const env = {
  api: import.meta.env.VITE_API_URL as string | undefined,
  relay: import.meta.env.VITE_RELAY_URL as string | undefined,
  supabaseUrl: import.meta.env.VITE_SUPABASE_URL as string | undefined,
  supabaseKey: import.meta.env.VITE_SUPABASE_ANON_KEY as string | undefined,
};

type Engine = {
  _daw_start(): void;
  _daw_set_gain(track: number, gain: number): void;
  _daw_quanta(): number;
};

declare global {
  interface Window {
    createDawEngine?: () => Promise<Engine>;
  }
}

const app = document.querySelector<HTMLElement>("#app")!;
app.innerHTML = `
  <h1>DAW staging check</h1>
  <ul class="checks">
    <li data-check="isolated">Cross-origin isolated</li>
    <li data-check="api">API</li>
    <li data-check="relay">Sync relay</li>
    <li data-check="engine">Engine</li>
    <li data-check="auth">Signed in</li>
  </ul>
  <p><button id="play" disabled>Play test tone</button></p>
  <form id="signin" hidden>
    <input id="email" type="email" placeholder="you@example.com" required />
    <button>Email me a sign-in link</button>
  </form>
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

mark("isolated", window.crossOriginIsolated);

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

function loadEngine(): Promise<Engine> {
  return new Promise((resolve, reject) => {
    const script = document.createElement("script");
    script.src = "/engine/daw_engine.js";
    script.onload = () =>
      window.createDawEngine ? window.createDawEngine().then(resolve, reject) : reject("no factory");
    script.onerror = () => reject("engine files missing");
    document.head.appendChild(script);
  });
}

async function setupEngine(): Promise<void> {
  try {
    const engine = await loadEngine();
    mark("engine", true, "loaded");
    const button = app.querySelector<HTMLButtonElement>("#play")!;
    button.disabled = false;
    button.onclick = () => {
      engine._daw_start();
      // The worklet thread starts asynchronously; report what it rendered.
      setTimeout(() => {
        const n = engine._daw_quanta();
        mark("engine", n > 0, `rendered ${n} blocks`);
      }, 1500);
    };
  } catch (e) {
    mark("engine", false, String(e));
  }
}

async function setupAuth(): Promise<void> {
  if (!env.supabaseUrl || !env.supabaseKey) return mark("auth", false, "Supabase not configured");
  const supabase: SupabaseClient = createClient(env.supabaseUrl, env.supabaseKey);
  const { data } = await supabase.auth.getSession();
  const email = data.session?.user.email;
  mark("auth", Boolean(email), email ?? "not signed in");
  if (email) return;

  const form = app.querySelector<HTMLFormElement>("#signin")!;
  form.hidden = false;
  form.onsubmit = async (ev) => {
    ev.preventDefault();
    const input = app.querySelector<HTMLInputElement>("#email")!;
    const { error } = await supabase.auth.signInWithOtp({
      email: input.value,
      options: { emailRedirectTo: window.location.origin },
    });
    app.querySelector("#note")!.textContent = error ? error.message : "Check your email.";
  };
}

void checkApi();
checkRelay();
void setupEngine();
void setupAuth();
