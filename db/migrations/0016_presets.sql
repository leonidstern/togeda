-- Rack and plug-in presets (Leo 2026-10-29, picks A1 B1 C1): saved to the
-- person's account and shown in their browser panel, in every project.
-- `body` is the rack or plug-in as JSON (web/src/arrange/presets.ts) with
-- each plug-in's settings named by hash; the settings themselves sit in the
-- bucket under preset/<user>/<hash> (api presets.rs). `plugins` lists what
-- is inside ({name, vendor, format}) so the browser can show it and tell a
-- missing plug-in without loading the body; `plugin` is the one plug-in's
-- key (maker and name, collections.ts pluginKey) for a plug-in preset.
-- `colors` puts it in the browser's colored collections, a bit for each.
create table presets (
  id         uuid primary key default gen_random_uuid(),
  "user"     uuid not null references users(id) on delete cascade,
  kind       text not null check (kind in ('rack', 'plugin')),
  name       text not null,
  plugin     text,
  plugins    jsonb not null default '[]',
  body       jsonb not null,
  colors     smallint not null default 0,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);
create index presets_user on presets ("user", kind, name);
