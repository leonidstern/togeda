-- Apps connected to an account, such as the Session app on iPhone and iPad
-- (jams.md, recording a jam into a project). The connect page gives the app
-- a one-time code, which the app trades for its own token with the secret
-- behind the code's challenge. Only SHA-256 hashes are kept.

create table app_codes (
  hash        bytea primary key,
  "user"      uuid not null references users(id) on delete cascade,
  app         text not null,
  challenge   text not null,
  expires_at  timestamptz not null
);

create table app_links (
  id          uuid primary key default gen_random_uuid(),
  "user"      uuid not null references users(id) on delete cascade,
  app         text not null,
  device      text not null default '',
  hash        bytea not null unique,
  created_at  timestamptz not null default now(),
  used_at     timestamptz not null default now()
);
create index app_links_user on app_links ("user", created_at desc);
