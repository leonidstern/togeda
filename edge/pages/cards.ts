// What a Togeda link shows when it's pasted in Messages, Slack or WhatsApp
// (Leo 2026-10-29, prettier links, picks 1, 3 and 6). Chat apps read the
// page's preview tags without running its scripts, so these Pages Functions
// (functions/p and functions/r) serve the page with the tags filled in:
// the song's name, what the link lets people do, and its card, a picture
// the sharer's page drew (web/src/shareCard.ts) that the api keeps
// (services/api/src/links.rs).
//
// /p/<song-name>/<code>          the project page, named after the link's song
// /p/<song-name>/<code>/card.png the link's card
// /r/<song-name>-v<n>/<code>     a reviewer's page (or the older /r/<token>)
// /r/.../card.png                the review's card
// Anything else under /p/ and /r/ is the page as it was. A link that is off
// or ended shows a plain Togeda card and says so. The api's address comes
// from the build's /version.json (web/vite.config.ts), or the API_URL
// binding when there is one (web/scripts/share-links-e2e.mjs).

export type Env = { ASSETS: { fetch: (r: Request) => Promise<Response> }; API_URL?: string };
type Ctx = { request: Request; env: Env };

const CODE = "[0-9A-Za-z]{16}";
const TOKEN = "[0-9a-f]{32}";
const PROJECT = new RegExp(`^/p/([^/]+)/(${CODE})(/card\\.png)?/?$`);
const REVIEW = new RegExp(`^/r/(?:[^/]+/(${CODE})|(${TOKEN}))(/card\\.png)?/?$`);
/** The api has this long to say what a link is before the page goes without tags. */
const WAIT_MS = 2000;

// The page's own headers (web/public/_headers): _headers doesn't reach a Function's answers.
const PAGE_HEADERS: Record<string, string> = {
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
  "Cross-Origin-Resource-Policy": "same-origin",
  "X-Content-Type-Options": "nosniff",
  "Referrer-Policy": "strict-origin-when-cross-origin",
};

const LINK_MODE: Record<string, string> = {
  view: "Anyone with the link can listen",
  comment: "Anyone with the link can comment",
  edit: "Anyone with the link can edit",
};

type Tags = { title: string; description: string; image: string };

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** "4:12", or "1:02:03" past an hour (web/src/shareCard.ts clock). */
function clock(secs: number): string {
  const s = Math.max(0, Math.round(secs)), h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
  return h ? `${h}:${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}` : `${m}:${String(r).padStart(2, "0")}`;
}

async function apiUrl(ctx: Ctx): Promise<string | null> {
  if (ctx.env.API_URL) return ctx.env.API_URL.replace(/\/$/, "");
  try {
    const v = await ctx.env.ASSETS.fetch(new Request(new URL("/version.json", ctx.request.url)));
    const api = ((await v.json()) as { api?: string }).api;
    return api ? api.replace(/\/$/, "") : null;
  } catch {
    return null;
  }
}

async function getJson<T>(url: string): Promise<{ status: number; body: T | null }> {
  try {
    const r = await fetch(url, { signal: AbortSignal.timeout(WAIT_MS), headers: { Accept: "application/json" } });
    return { status: r.status, body: r.ok ? ((await r.json()) as T) : null };
  } catch {
    return { status: 0, body: null };
  }
}

/** The page file with our headers, and the preview tags when there are any. */
async function page(ctx: Ctx, file: string, tags: Tags | null): Promise<Response> {
  // A page with tags is not the asset: the tags change without the file
  // changing, so the client's validators for an earlier copy mean nothing to
  // the asset (its 304 would drop the fresh tags), and the asset's own
  // validators must not stand for the page we build from it.
  const sent = new Headers(ctx.request.headers);
  if (tags) for (const h of ["If-None-Match", "If-Modified-Since", "If-Match", "If-Unmodified-Since", "If-Range"]) sent.delete(h);
  const res = await ctx.env.ASSETS.fetch(new Request(new URL(file, ctx.request.url), { headers: sent }));
  const headers = new Headers(res.headers);
  for (const [k, v] of Object.entries(PAGE_HEADERS)) headers.set(k, v);
  if (tags && res.ok) {
    headers.delete("ETag");
    headers.delete("Last-Modified");
  }
  const out = new Response(res.body, { status: res.status, headers });
  if (!tags || !res.ok) return out;
  const meta = [
    ["og:site_name", "Togeda"], ["og:type", "website"], ["og:title", tags.title], ["og:description", tags.description],
    ["og:image", tags.image], ["og:image:width", "1200"], ["og:image:height", "630"], ["og:url", ctx.request.url],
  ].map(([p, c]) => `<meta property="${p}" content="${esc(c)}" />`).join("")
    + `<meta name="twitter:card" content="summary_large_image" /><meta name="description" content="${esc(tags.description)}" />`;
  return new HTMLRewriter()
    .on("title", { element: (e) => { e.setInnerContent(tags.title === "Togeda" ? "Togeda" : `${tags.title} · Togeda`); } })
    .on("head", { element: (e) => { e.append(meta, { html: true }); } })
    .transform(out);
}

/** A card from the api, as the chat app fetches it. */
async function image(url: string): Promise<Response> {
  try {
    const r = await fetch(url, { signal: AbortSignal.timeout(5000) });
    if (!r.ok) return new Response("no card", { status: 404 });
    return new Response(r.body, {
      headers: {
        "Content-Type": "image/png",
        "Cache-Control": "public, max-age=300",
        // Chat apps show it in pages of their own.
        "Cross-Origin-Resource-Policy": "cross-origin",
        "X-Content-Type-Options": "nosniff",
      },
    });
  } catch {
    return new Response("no card", { status: 502 });
  }
}

const plain = (origin: string, description: string): Tags => ({ title: "Togeda", description, image: `${origin}/og.png` });

type LinkInfo = { name: string; mode: string; owner: string; card: { by: string; secs: number; tracks: number; bpm: number; at: number } | null };

export async function projectLink(ctx: Ctx): Promise<Response> {
  const url = new URL(ctx.request.url), m = PROJECT.exec(url.pathname);
  if (!m) return page(ctx, "/arrange", null);
  const [, name, code, png] = m;
  const api = await apiUrl(ctx);
  if (png) return api ? image(`${api}/v1/links/${code}/card.png`) : new Response("no card", { status: 404 });
  const r = api ? await getJson<LinkInfo>(`${api}/v1/links/${code}`) : { status: 0, body: null };
  if (!r.body) {
    return page(ctx, "/arrange", r.status === 404 ? plain(url.origin, "This link is off, or a newer link replaced it.") : null);
  }
  const { card } = r.body, mode = LINK_MODE[r.body.mode] ?? "";
  const facts = card
    ? [`${card.by || r.body.owner} shared a project`, clock(card.secs), `${card.tracks} track${card.tracks === 1 ? "" : "s"}`, `${card.bpm} BPM`]
    : [`A project by ${r.body.owner}`];
  return page(ctx, "/arrange", {
    title: r.body.name,
    description: [...facts, mode].filter(Boolean).join(" · "),
    image: card ? `${url.origin}/p/${name}/${code}/card.png?v=${card.at}` : `${url.origin}/og.png`,
  });
}

type ReviewInfo =
  | { expired: true; by: string | null }
  | { expired?: undefined; project: string; n: number; label: string; by: string; duration: number; comments: number; card: boolean; at: number };

export async function reviewLink(ctx: Ctx): Promise<Response> {
  const url = new URL(ctx.request.url), m = REVIEW.exec(url.pathname);
  if (!m) return page(ctx, "/review", null);
  const token = m[1] ?? m[2], png = m[3];
  const api = await apiUrl(ctx);
  if (png) return api ? image(`${api}/v1/review/${token}/card.png`) : new Response("no card", { status: 404 });
  const r = api ? await getJson<ReviewInfo>(`${api}/v1/review/${token}/card`) : { status: 0, body: null };
  const b = r.body;
  if (!b || b.expired) {
    return page(ctx, "/review", b?.expired || r.status === 404 ? plain(url.origin, "This review link has ended.") : null);
  }
  const base = url.pathname.replace(/\/$/, "");
  return page(ctx, "/review", {
    title: `${b.project} v${b.n}${b.label ? ` · ${b.label}` : ""}`,
    description: [`${b.by} sent this for review`, clock(b.duration), b.comments ? `${b.comments} comment${b.comments === 1 ? "" : "s"}` : ""]
      .filter(Boolean).join(" · "),
    image: b.card ? `${url.origin}${base}/card.png?v=${b.at}` : `${url.origin}/og.png`,
  });
}
