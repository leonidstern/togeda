# Staging

One region (EU) and free subdomains until we pick a domain.

| Part | Host | URL |
|---|---|---|
| web app | Cloudflare Pages, project `browser-daw-staging` | https://browser-daw-staging.pages.dev |
| api, relay, media-jobs | Railway project `daw-staging`, one service each | `*.up.railway.app` (printed by the deploy) |
| media edge | Cloudflare Worker `daw-staging-media` | `*.workers.dev` |
| Postgres and sign-in | Supabase project `daw-staging` | |
| audio | Cloudflare R2 bucket `daw-staging-audio` | via the media edge only |

Supabase Realtime is not used: sync goes through our relay.

## One-time setup (Leo)

1. Supabase: create project `daw-staging` in an EU region.
   - Authentication → URL Configuration: Site URL
     `https://browser-daw-staging.pages.dev`, and add the same URL to
     Redirect URLs.
   - Also add `https://browser-daw-staging.pages.dev/**` to Redirect URLs,
     so sign-in returns to the project page it started from (PUX-35).
   - Email sign-in is on by default; turn it off (Sign In / Providers →
     Email), since the app only offers Google.
   - Google: Google Cloud Console → APIs & Services → OAuth consent screen
     (External), then Credentials → OAuth client ID → Web application with
     the redirect URI `https://<ref>.supabase.co/auth/v1/callback`. Paste
     its Client ID and Client Secret into Supabase → Authentication →
     Sign In / Providers → Google. The secret stays in Supabase.
2. Railway: create project `daw-staging` and a project token (Project
   settings → Tokens). The deploy creates the services `relay`, `api` and
   `media-jobs`; if that fails, create three empty services with those names.
3. Cloudflare: create R2 bucket `daw-staging-audio` (location hint: Western
   Europe), an R2 API token (Object Read & Write on that bucket), and an
   account API token with Cloudflare Pages Edit, Workers Scripts Edit and
   Workers R2 Storage Edit. The account needs a workers.dev subdomain
   (Workers & Pages → Overview, once).
4. GitHub repo → Settings → Secrets and variables → Actions → Secrets:

| Secret | From |
|---|---|
| `SUPABASE_URL` | Supabase → Project Settings → API (Project URL, `https://<ref>.supabase.co`; not the Pages URL) |
| `SUPABASE_ANON_KEY` | same page: anon or publishable key |
| `SUPABASE_SERVICE_ROLE_KEY` | same page: service_role or secret key |
| `DATABASE_URL` | Connect → Session pooler string (port 5432), with the password filled in. The direct string is IPv6 only and unreachable from GitHub and Railway |
| `RAILWAY_TOKEN` | Railway project token |
| `CLOUDFLARE_ACCOUNT_ID` | Cloudflare dashboard, right column |
| `CLOUDFLARE_API_TOKEN` | the account API token above |
| `R2_ACCESS_KEY_ID`, `R2_SECRET_ACCESS_KEY` | the R2 API token above (not used now: every service reaches R2 through the media edge) |

Variables (same page, Variables tab): `ADMIN_EMAILS`, the waitlist admins
(comma-separated; services/api/src/waitlist.rs). Admins can always make
projects and open https://studio.togeda.app/waitlist to let people in and read
feedback. Without the variable the deploy uses `stern@hey.com`. Set it here,
not in Railway: each deploy writes it again.

Until `RAILWAY_TOKEN`, `CLOUDFLARE_API_TOKEN` and `DATABASE_URL` exist, the
deploy workflow skips with a notice instead of failing.

## What a deploy does

1. Sets Railway service variables from the GitHub secrets, then builds and
   deploys each service from `services/Dockerfile` (`railway up`, configs in
   `deploy/railway/`). The api applies `db/migrations` at start-up.
2. Builds the engine (emsdk 4.0.10) and the web app with the api and relay
   URLs baked in, and deploys it to Pages. `web/public/_headers` sets
   COOP `same-origin` and COEP `require-corp` on every response (CD-93).
3. Deploys the media edge worker with its token key. Its URL is
   `https://daw-staging-media.stern-54b.workers.dev`; if the account's
   workers.dev subdomain changes, set the repo variable `STAGING_MEDIA_URL`.
4. Runs `web/scripts/smoke.mjs` against the live web app.

The media token key is derived from `SUPABASE_SERVICE_ROLE_KEY`, so there is
no extra secret. Our tables live in Postgres schema `daw`, which Supabase's
REST API does not expose.

## Pages

`/` is sign-in (signed in, it opens a project; there is no projects page), `/p/<id>` a project
(`&link=<token>` for share links, `&version=<id>` for a read-only earlier
version), `/check.html` the staging check that the deploy smoke test opens.
The app is also served at https://studio.togeda.app, a custom domain on the
same Pages project; see [docs/dev/deploy.md](../docs/dev/deploy.md).

## Open points

- Sign-in: the spec wants an HttpOnly session cookie (CD-93 auth); Supabase
  keeps its session in browser storage. Decide when real auth lands.
- Custom domain: the app has studio.togeda.app; the media edge still runs
  on workers.dev (CD-83 media URLs).
- Railway region: set each service to EU West in its settings if Railway
  does not default to it.
