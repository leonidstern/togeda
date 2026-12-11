// bridge.togeda.app: Cloudflare Pages takes files up to 25 MiB and the Mac app's zip (and the Linux AppImage) is
// larger, so the publish job (.github/workflows/bridge.yml) uploads each in parts and this worker hands them back as
// the one file. _routes.json sends only their addresses here; everything else is served as plain files.
const FILES = __FILES__;

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    const file = FILES[url.pathname];
    if (!file) return env.ASSETS.fetch(request);
    if (request.method !== "GET" && request.method !== "HEAD") return new Response(null, { status: 405 });
    const headers = {
      "Content-Type": file.type || "application/zip",
      "Content-Length": String(file.size),
      "Cache-Control": file.cache,
    };
    if (request.method === "HEAD") return new Response(null, { headers });
    const { readable, writable } = new FixedLengthStream(file.size);
    ctx.waitUntil(
      (async () => {
        try {
          for (const part of file.parts) {
            const got = await env.ASSETS.fetch(new URL(part, url));
            if (!got.ok || !got.body) throw new Error(`${part}: ${got.status}`);
            await got.body.pipeTo(writable, { preventClose: true });
          }
          await writable.close();
        } catch (e) {
          await writable.abort(e).catch(() => {});
        }
      })(),
    );
    return new Response(readable, { headers });
  },
};
