-- A room in the Session app (iPhone and iPad) connected to a project: the
-- room's jam is recorded into it (jams.md). The connect page gives the app a
-- one-time code, which the app trades for a token for that project with the
-- secret behind the code's challenge. Only SHA-256 hashes are kept.

create table app_codes (
  hash        bytea primary key,
  "user"      uuid not null references users(id) on delete cascade,
  project     uuid not null references projects(id) on delete cascade,
  app         text not null,
  challenge   text not null,
  expires_at  timestamptz not null
);

create table app_links (
  id          uuid primary key default gen_random_uuid(),
  "user"      uuid not null references users(id) on delete cascade,
  project     uuid not null references projects(id) on delete cascade,
  app         text not null,
  room        text not null default '',
  hash        bytea not null unique,
  created_at  timestamptz not null default now(),
  used_at     timestamptz not null default now()
);
create index app_links_project on app_links (project, created_at desc);

-- A jam the app recorded and uploaded: its tracks go into the project in one
-- server commit from the relay (NOTIFY jam_import). One import per jam.
create table jam_imports (
  id          uuid primary key default gen_random_uuid(),
  project     uuid not null references projects(id) on delete cascade,
  "user"      uuid not null references users(id) on delete cascade,
  started     bigint not null,
  jam         jsonb not null,
  state       text not null default 'pending' check (state in ('pending', 'running', 'done', 'failed')),
  created_at  timestamptz not null default now(),
  unique (project, started)
);
