// Media edge (CD-83). URLs: /<hex>, /<hex>/peaks-v1, /<hex>/opus-v1.
// The client sends X-Media-Token: "<expiry unix s>.<hex HMAC-SHA256 of
// '<hash>.<expiry>'>", issued by the api per CD-80. The token is checked
// before anything is read, and never travels in the URL, so the browser
// cache key stays stable.

export interface Env {
  AUDIO: R2Bucket;
  APP_ORIGIN: string;
  MEDIA_TOKEN_SECRET: string;
}

const PATH = /^\/([0-9a-f]{64})(?:\/(peaks-v1|opus-v1))?$/;

function cors(env: Env): Record<string, string> {
  return {
    "Access-Control-Allow-Origin": env.APP_ORIGIN,
    "Access-Control-Allow-Headers": "X-Media-Token, Range",
    "Access-Control-Allow-Methods": "GET, HEAD, OPTIONS",
    "Access-Control-Expose-Headers": "Content-Length, Content-Range, Accept-Ranges",
    "Access-Control-Max-Age": "86400",
    Vary: "Origin",
  };
}

async function validToken(env: Env, hash: string, token: string | null): Promise<boolean> {
  if (!token || !env.MEDIA_TOKEN_SECRET) return false;
  const [expiry, sig] = token.split(".");
  if (!expiry || !sig || Number(expiry) * 1000 < Date.now()) return false;
  const key = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(env.MEDIA_TOKEN_SECRET),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["verify"],
  );
  const bytes = sig.match(/^[0-9a-f]{64}$/) ? sig.match(/../g)!.map((h) => parseInt(h, 16)) : [];
  if (bytes.length !== 32) return false;
  return crypto.subtle.verify(
    "HMAC",
    key,
    new Uint8Array(bytes),
    new TextEncoder().encode(`${hash}.${expiry}`),
  );
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const headers = cors(env);
    if (request.method === "OPTIONS") return new Response(null, { status: 204, headers });
    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response("method not allowed", { status: 405, headers });
    }

    const url = new URL(request.url);
    if (url.pathname === "/healthz") {
      return Response.json({ service: "media-edge" }, { headers });
    }
    const m = PATH.exec(url.pathname);
    if (!m) return new Response("not found", { status: 404, headers });
    const [, hash, derived] = m;
    if (!(await validToken(env, hash, request.headers.get("X-Media-Token")))) {
      return new Response("forbidden", { status: 403, headers });
    }

    const key = derived
      ? `derived/${hash}/${derived}`
      : `blobs/sha256/${hash.slice(0, 2)}/${hash}`;
    const object = await env.AUDIO.get(key, { range: request.headers });
    if (!object) return new Response("not found", { status: 404, headers });

    const out = new Headers(headers);
    object.writeHttpMetadata(out);
    out.set("ETag", object.httpEtag);
    out.set("Accept-Ranges", "bytes");
    out.set("Cross-Origin-Resource-Policy", "cross-origin");
    out.set("Cache-Control", "private, max-age=31536000, immutable");

    let status = 200;
    const range = object.range as { offset?: number; length?: number; suffix?: number } | undefined;
    if (request.headers.has("Range") && range) {
      const offset = range.suffix !== undefined ? object.size - range.suffix : (range.offset ?? 0);
      const length = range.suffix ?? range.length ?? object.size - offset;
      out.set("Content-Range", `bytes ${offset}-${offset + length - 1}/${object.size}`);
      out.set("Content-Length", String(length));
      status = 206;
    } else {
      out.set("Content-Length", String(object.size));
    }
    return new Response(request.method === "HEAD" ? null : object.body, { status, headers: out });
  },
} satisfies ExportedHandler<Env>;
