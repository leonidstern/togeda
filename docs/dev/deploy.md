# CI and deploy

| Workflow | Runs | Does |
|---|---|---|
| `CI` | Every push and pull request, except changes to `bridge/` or Markdown only. Each job runs only when its part changed (the `changes` job; a manual run runs all) | Engine native tests and Wasm build (both from the cache while `engine/` is unchanged); Rust fmt, clippy and tests; web and edge builds; the web scripts' data tests (plug-in slots, Session View, launching, tempo guesses, warp markers, project folders); the whole-stack smoke test (smoke, two-browser sync, audio pipeline) |
| `Deploy staging` | After CI passes on `main` | Services to Railway, the web app to Cloudflare Pages (with the engine CI built, from the cache), the media edge worker, then a smoke test against the live app. See [deploy/STAGING.md](../../deploy/STAGING.md) |
| `Bridge` | Changes to `bridge/` | Builds, tests and publishes Togeda Bridge. See [bridge.md](bridge.md) |
| `Docs site` | Changes to `docs/guide/` or `docs/site/` on `main` | Builds the user guide and publishes it to the Pages project `togeda-site` |

UI and screenshot checks (`pnpm ui:check`, `scripts/menus-e2e.mjs`) run on
your own machine only, not in CI. So do the other browser end-to-end tests
and the workflow scenarios: `web/scripts/local-tests.sh` (see
[setup.md](setup.md#tests-on-your-computer)).

## Open pages after a deploy

Every web build has an id (a hash of its file names), written into the
pages' `togeda-build` meta and into `/version.json`. Open pages check that
file every 5 minutes and when the tab comes back, and show a bar with
**Reload** when the id has changed (`web/src/update.ts`). They never reload
on their own.

When a change means an open page can no longer work with the new services,
bump `PROTOCOL` in both `services/common/src/lib.rs` and `web/src/protocol.ts`.
Older pages are then turned away (the relay closes with 4426, the api answers
426 to their `X-Daw` header) and the bar says **Reload to keep working**.
Services deploy before the web app, so for those few minutes a reload still
gets the old page; the bar comes back until the new one is live. Pages keep
unsent edits in IndexedDB, so nothing is lost.

## Where things live

| Address | What | Host |
|---|---|---|
| https://studio.togeda.app | The app (also at https://browser-daw-staging.pages.dev) | Pages project `browser-daw-staging` (custom domain). The repo variable `STAGING_WEB_ORIGIN` tells the services which address to allow |
| https://togeda.app/docs | The user guide | Pages project `togeda-site` |
| https://bridge.togeda.app | Togeda Bridge downloads and update feeds | Pages project `togeda-bridge` (custom domain; https://togeda-bridge.pages.dev must keep working for older installs) |
| `*.up.railway.app` | api, relay, media-jobs | Railway project `daw-staging` |
| `daw-staging-media.stern-54b.workers.dev` | Media edge (the only way to R2) | Cloudflare Worker |
| | Postgres and sign-in (Google) | Supabase project `daw-staging` (EU) |

Use the studio address: sign-in is set up for it, and a sign-in does not carry
over to the `pages.dev` address.

## Attaching togeda.app to the guide (once)

After the first `Docs site` run: Cloudflare dashboard → Workers & Pages →
`togeda-site` → Custom domains → Set up a custom domain → `togeda.app`.
The domain is already on this Cloudflare account, so the DNS record is added
for you.
