// Media edge (CD-78, CD-83): the only way in and out of the audio bucket.
//
// Downloads: GET /<hex>, /<hex>/peaks-v1, /<hex>/opus-v1 with
//   X-Media-Token: "<expiry>.<hex HMAC of '<hash>.<expiry>'>", issued by the
//   api per CD-80. Checked before anything is read; never in the URL, so the
//   browser cache key stays stable. The review page (api reviews.rs) plays
//   its mix and picture in <audio> and <video>, which can't send headers, so
//   a download also takes the token as ?t=<token>.
// Uploads (always to staging/<uploadId>, never a content key) with
//   X-Upload-Token: "<expiry>.<size>.<hex HMAC of 'up:<uploadId>.<size>.<expiry>'>":
//   PUT  /upload/<id>                         whole file, up to 16 MiB
//   POST /upload/<id>/mpu                     start a multipart upload -> {mpu}
//   PUT  /upload/<id>/mpu/<mpu>/<part>        one 8 MiB part -> {part, etag}
//   POST /upload/<id>/mpu/<mpu>/complete      {parts: [{part, etag}]}
// A staged file is written once: a second PUT, multipart start or complete
// for the same upload id is refused (409), so the bytes media-jobs hashed are
// the bytes it promotes.
// Internal, for media-jobs, with X-Internal-Key: <hex HMAC of 'internal'>:
//   GET|DELETE /internal/staging/<id>         GET answers the staged file's ETag
//   POST /internal/promote/<id>/<hex>?etag=<etag>   copy staging to the content key if empty,
//                                             only while it still has that ETag (412 if not)
//   DELETE /internal/staging-stale            staged files older than 9 days -> {more, cursor}; ask again with ?cursor=<cursor> while more
//   PUT  /internal/derived/<hex>/<peaks-v1|opus-v1>
// and for the api (services/common/src/store.rs):
//   GET|PUT|DELETE /internal/doc/<project>/<project|comments>/<seq>   packed history (CD-58)
//   GET|PUT        /internal/fx/<project>/<hex>                       plug-in settings, written once
//   GET|PUT        /internal/preset/<user>/<hex>                      a preset's plug-in settings, written once
//   GET|PUT|DELETE /internal/card/<project>/<song|review id>[.cover]   a share link's preview card, or a review's cover (api links.rs)
// and for media-jobs' storage cleanup (services/media-jobs/src/cleanup.rs):
//   DELETE /internal/project/<project>   a purged project's doc/, fx/ and card/ files -> {more}
//   DELETE /internal/blob/<hex>          an unused blob's original and derived files
// Tokens are made in services/common/src/tokens.rs.

export interface Env {
  AUDIO: R2Bucket;
  APP_ORIGIN: string;
  MEDIA_TOKEN_SECRET: string;
}

const HASH = "[0-9a-f]{64}";
const UUID = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";
const DOWNLOAD = new RegExp(`^/(${HASH})(?:/(peaks-v1|opus-v1))?$`);
const UPLOAD = new RegExp(`^/upload/(${UUID})(?:/mpu(?:/([^/]+)/(\\d+|complete))?)?$`);
const INTERNAL = new RegExp(`^/internal/(staging|promote|derived)/(${UUID}|${HASH})(?:/(${HASH}|peaks-v1|opus-v1))?$`);
const CLEANUP = new RegExp(`^/internal/(?:project/(${UUID})|blob/(${HASH})|(staging-stale))$`);
const PROJECT_FILE = new RegExp(`^/internal/(doc/${UUID}/(?:project|comments)/\\d{1,18}|(?:fx|preset)/${UUID}/${HASH}|card/${UUID}/(?:song|${UUID}(?:\\.cover)?))$`);
const SINGLE_PUT_MAX = 16 << 20;
const PROJECT_FILE_MAX = 95 << 20; // services/common history.rs PACK_MAX_BYTES; Workers take request bodies up to 100 MB
const MAX_FILE = 2_000_000_000;
// R2's smallest part (all but the last): a file of `size` needs at most this many.
const MIN_PART = 5 << 20;
// An upload id takes writes for 7 days (uploads.expires_at; each claim
// hands out a 24 h token for it): a staged file older than 9 days can't be
// written again and no job still needs it.
const STALE_STAGING_MS = 9 * 86_400_000;

// APP_ORIGIN may list several origins, comma-separated (staging also lets in
// the local dev server); the one the request came from is echoed back.
function cors(env: Env, request: Request): Record<string, string> {
  const allowed = env.APP_ORIGIN.split(",").map((o) => o.trim()).filter(Boolean);
  const origin = request.headers.get("Origin") ?? "";
  return {
    "Access-Control-Allow-Origin": allowed.includes(origin) ? origin : allowed[0] ?? "",
    "Access-Control-Allow-Headers": "X-Media-Token, X-Upload-Token, Range, Content-Type",
    "Access-Control-Allow-Methods": "GET, HEAD, PUT, POST, OPTIONS",
    "Access-Control-Expose-Headers": "Content-Length, Content-Range, Accept-Ranges, ETag",
    "Access-Control-Max-Age": "86400",
    Vary: "Origin",
  };
}

async function hmac(env: Env, message: string): Promise<Uint8Array> {
  const key = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(env.MEDIA_TOKEN_SECRET),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  return new Uint8Array(await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(message)));
}

function fromHex(hex: string): Uint8Array | null {
  if (!/^[0-9a-f]{64}$/.test(hex)) return null;
  return new Uint8Array(hex.match(/../g)!.map((h) => parseInt(h, 16)));
}

// Constant-time compare of an HMAC with a hex string.
async function signed(env: Env, message: string, hex: string | undefined): Promise<boolean> {
  const want = hex ? fromHex(hex) : null;
  if (!want || !env.MEDIA_TOKEN_SECRET) return false;
  const got = await hmac(env, message);
  let diff = 0;
  for (let i = 0; i < 32; i++) diff |= got[i] ^ want[i];
  return diff === 0;
}

function expired(expiry: string | undefined): boolean {
  return !expiry || !/^\d+$/.test(expiry) || Number(expiry) * 1000 < Date.now();
}

async function downloadAllowed(env: Env, hash: string, token: string | null): Promise<boolean> {
  const [expiry, sig] = (token ?? "").split(".");
  return !expired(expiry) && signed(env, `${hash}.${expiry}`, sig);
}

// Returns the size the token allows, or 0.
async function uploadAllowed(env: Env, id: string, token: string | null): Promise<number> {
  const [expiry, size, sig] = (token ?? "").split(".");
  if (expired(expiry) || !/^\d+$/.test(size ?? "")) return 0;
  return (await signed(env, `up:${id}.${size}.${expiry}`, sig)) ? Number(size) : 0;
}

const contentKey = (hash: string) => `blobs/sha256/${hash.slice(0, 2)}/${hash}`;
const stagingKey = (id: string) => `staging/${id}`;

function json(body: unknown, headers: Record<string, string>, status = 200): Response {
  return Response.json(body, { status, headers });
}

async function download(request: Request, env: Env, headers: Record<string, string>, hash: string, derived?: string): Promise<Response> {
  const token = request.headers.get("X-Media-Token") ?? new URL(request.url).searchParams.get("t");
  if (!(await downloadAllowed(env, hash, token))) {
    return new Response("forbidden", { status: 403, headers });
  }
  const key = derived ? `derived/${hash}/${derived}` : contentKey(hash);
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
}

async function upload(request: Request, env: Env, headers: Record<string, string>, m: RegExpExecArray): Promise<Response> {
  const [, id, mpu, part] = m;
  const size = await uploadAllowed(env, id, request.headers.get("X-Upload-Token"));
  if (!size || size > MAX_FILE) return new Response("forbidden", { status: 403, headers });
  const length = Number(request.headers.get("Content-Length") ?? "-1");
  const key = stagingKey(id);
  const root = new URL(request.url).pathname.endsWith("/mpu");

  if (!mpu && !root && request.method === "PUT") {
    if (size > SINGLE_PUT_MAX || length !== size || !request.body) {
      return new Response("size mismatch", { status: 400, headers });
    }
    if (await env.AUDIO.head(key)) return new Response("already uploaded", { status: 409, headers });
    // Written only if nothing is there yet: two overlapping PUTs for one id can
    // both pass the check above, and the loser of this write must get its 409.
    const stored = await env.AUDIO.put(key, request.body, { onlyIf: { etagDoesNotMatch: "*" } });
    if (!stored) return new Response("already uploaded", { status: 409, headers });
    return json({ ok: true }, headers);
  }
  if (root && request.method === "POST") {
    if (await env.AUDIO.head(key)) return new Response("already uploaded", { status: 409, headers });
    const created = await env.AUDIO.createMultipartUpload(key);
    return json({ mpu: created.uploadId }, headers);
  }
  if (mpu && part === "complete" && request.method === "POST") {
    const body = (await request.json()) as { parts: { part: number; etag: string }[] };
    if (!Array.isArray(body?.parts) || body.parts.length > Math.ceil(size / MIN_PART)) {
      return new Response("bad parts", { status: 400, headers });
    }
    if (await env.AUDIO.head(key)) {
      await env.AUDIO.resumeMultipartUpload(key, mpu).abort().catch(() => {});
      return new Response("already uploaded", { status: 409, headers });
    }
    const done = await env.AUDIO.resumeMultipartUpload(key, mpu).complete(
      body.parts.map((p) => ({ partNumber: p.part, etag: p.etag })),
    );
    if (done.size !== size) {
      await env.AUDIO.delete(key);
      return new Response("size mismatch", { status: 400, headers });
    }
    return json({ ok: true }, headers);
  }
  if (mpu && part && request.method === "PUT") {
    const n = Number(part);
    if (n < 1 || n > Math.ceil(size / MIN_PART) || length <= 0 || length > SINGLE_PUT_MAX || !request.body) {
      return new Response("bad part", { status: 400, headers });
    }
    const uploaded = await env.AUDIO.resumeMultipartUpload(key, mpu).uploadPart(n, request.body);
    return json({ part: n, etag: uploaded.etag }, headers);
  }
  return new Response("not found", { status: 404, headers });
}

// Project files only the services touch: the key is the path itself.
async function projectFile(request: Request, env: Env, path: string): Promise<Response> {
  if (!(await signed(env, "internal", request.headers.get("X-Internal-Key") ?? undefined))) {
    return new Response("forbidden", { status: 403 });
  }
  const fx = path.startsWith("fx/") || path.startsWith("preset/");
  if (request.method === "GET") {
    const object = await env.AUDIO.get(path);
    if (!object) return new Response("not found", { status: 404 });
    return new Response(object.body, { headers: { "Content-Length": String(object.size) } });
  }
  if (request.method === "PUT" && request.body) {
    const length = Number(request.headers.get("Content-Length") ?? "-1");
    if (length < 0 || length > PROJECT_FILE_MAX) return new Response("too big", { status: 413 });
    // Settings are named by their hash: the same name always holds the same bytes.
    if (fx && (await env.AUDIO.head(path))) return new Response(null, { status: 204 });
    await env.AUDIO.put(path, request.body);
    return new Response(null, { status: 204 });
  }
  if (request.method === "DELETE" && !fx) {
    await env.AUDIO.delete(path);
    return new Response(null, { status: 204 });
  }
  return new Response("not found", { status: 404 });
}

// R2 lists and deletes at most 1,000 keys per call; a project with more
// answers {more: true} and the caller asks again.
const CLEANUP_PAGES = 10;

async function cleanup(request: Request, env: Env, project?: string, hash?: string, stale?: string): Promise<Response> {
  if (!(await signed(env, "internal", request.headers.get("X-Internal-Key") ?? undefined))) {
    return new Response("forbidden", { status: 403 });
  }
  if (request.method !== "DELETE") return new Response("not found", { status: 404 });
  if (stale) {
    // Files written to staging after their job (a token still valid) or
    // never completed: past the token's life nobody writes or reads them.
    const before = Date.now() - STALE_STAGING_MS;
    // R2 lists in key order and the recent files sort anywhere among the old
    // ones, so a sweep that stops early hands back where it got to: the caller
    // asks again with ?cursor= and carries on from there.
    let cursor = new URL(request.url).searchParams.get("cursor") || undefined;
    for (let page = 0; page < CLEANUP_PAGES; page++) {
      const list = await env.AUDIO.list({ prefix: "staging/", limit: 1000, cursor });
      const old = list.objects.filter((o) => o.uploaded.getTime() < before).map((o) => o.key);
      if (old.length) await env.AUDIO.delete(old);
      if (!list.truncated) return Response.json({ more: false });
      cursor = list.cursor;
    }
    return Response.json({ more: true, cursor });
  }
  if (hash) {
    await env.AUDIO.delete([contentKey(hash), `derived/${hash}/peaks-v1`, `derived/${hash}/opus-v1`]);
    return new Response(null, { status: 204 });
  }
  let more = false;
  for (const prefix of [`doc/${project}/`, `fx/${project}/`, `card/${project}/`]) {
    for (let page = 0; ; page++) {
      if (page === CLEANUP_PAGES) {
        more = true;
        break;
      }
      const list = await env.AUDIO.list({ prefix, limit: 1000 });
      if (list.objects.length) await env.AUDIO.delete(list.objects.map((o) => o.key));
      if (!list.truncated) break;
    }
  }
  return Response.json({ more });
}

async function internal(request: Request, env: Env, m: RegExpExecArray): Promise<Response> {
  if (!(await signed(env, "internal", request.headers.get("X-Internal-Key") ?? undefined))) {
    return new Response("forbidden", { status: 403 });
  }
  const [, kind, id, extra] = m;
  if (kind === "staging") {
    if (request.method === "DELETE") {
      await env.AUDIO.delete(stagingKey(id));
      return new Response(null, { status: 204 });
    }
    const object = await env.AUDIO.get(stagingKey(id));
    if (!object) return new Response("not found", { status: 404 });
    return new Response(object.body, { headers: { "Content-Length": String(object.size), ETag: object.etag } });
  }
  if (kind === "promote" && extra && request.method === "POST") {
    // The ETag media-jobs read with the bytes it hashed: anything else in
    // staging now isn't what was checked, so it never reaches a content key.
    const etag = new URL(request.url).searchParams.get("etag");
    if (!etag) return new Response("etag needed", { status: 400 });
    // Content keys are written once: identical bytes need no second copy (CD-81).
    if (await env.AUDIO.head(contentKey(extra))) return Response.json({ copied: false });
    const object = await env.AUDIO.get(stagingKey(id), { onlyIf: { etagMatches: etag } });
    if (!object) return new Response("not found", { status: 404 });
    if (!("body" in object)) return new Response("changed since it was checked", { status: 412 });
    const { readable, writable } = new FixedLengthStream(object.size);
    const pipe = object.body.pipeTo(writable);
    await env.AUDIO.put(contentKey(extra), readable);
    await pipe;
    return Response.json({ copied: true });
  }
  if (kind === "derived" && extra && request.method === "PUT" && request.body) {
    await env.AUDIO.put(`derived/${id}/${extra}`, request.body);
    return new Response(null, { status: 204 });
  }
  return new Response("not found", { status: 404 });
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const headers = cors(env, request);
    if (request.method === "OPTIONS") return new Response(null, { status: 204, headers });
    const url = new URL(request.url);
    if (url.pathname === "/healthz") return json({ service: "media-edge" }, headers);

    let m = DOWNLOAD.exec(url.pathname);
    if (m && (request.method === "GET" || request.method === "HEAD")) {
      return download(request, env, headers, m[1], m[2]);
    }
    m = UPLOAD.exec(url.pathname);
    if (m) return upload(request, env, headers, m);
    m = INTERNAL.exec(url.pathname);
    if (m) return internal(request, env, m);
    m = CLEANUP.exec(url.pathname);
    if (m) return cleanup(request, env, m[1], m[2], m[3]);
    m = PROJECT_FILE.exec(url.pathname);
    if (m) return projectFile(request, env, m[1]);
    return new Response("not found", { status: 404, headers });
  },
} satisfies ExportedHandler<Env>;
