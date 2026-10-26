-- First schema, from collab-data.md sections 6 to 11 (CD-55, CD-57, CD-80,
-- CD-88, CD-89, CD-93, CD-109, CD-125). Lives in schema "daw", which
-- Supabase does not expose through its public REST API. The api connects
-- with search_path = daw.

create table users (
  id          uuid primary key,          -- Supabase auth user id
  email       text not null unique,
  name        text not null default '',
  email_mentions boolean not null default true,
  created_at  timestamptz not null default now(),
  deleted_at  timestamptz                -- CD-111: anonymised, row kept
);

create table projects (
  id          uuid primary key default gen_random_uuid(),
  owner       uuid not null references users(id),
  name        text not null,
  created_at  timestamptz not null default now(),
  trashed_at  timestamptz                -- CD-95
);

create type role as enum ('owner', 'editor', 'commenter', 'viewer');

create table members (
  project     uuid not null references projects(id) on delete cascade,
  "user"      uuid not null references users(id),
  role        role not null,
  primary key (project, "user")
);
-- R1 has exactly one owner per project (CD-92).
create unique index one_owner on members (project) where role = 'owner';

create table invites (
  token_hash  bytea primary key,         -- SHA-256 of a 128-bit token (CD-88)
  project     uuid not null references projects(id) on delete cascade,
  email       text not null,
  role        role not null check (role <> 'owner'),
  invited_by  uuid not null references users(id),
  expires_at  timestamptz not null
);

create type link_mode as enum ('off', 'view', 'comment', 'edit');

create table share_links (
  project     uuid primary key references projects(id) on delete cascade,
  mode        link_mode not null default 'off',
  token_hash  bytea not null             -- CD-89; reset replaces it
);

-- Loro peer id bound to the first user seen with it (CD-55).
create table peers (
  project     uuid not null references projects(id) on delete cascade,
  peer        bigint not null,
  "user"      uuid not null references users(id),
  primary key (project, peer)
);

-- Room ownership lease; every write is conditional on the epoch (CD-57).
create table room_leases (
  project     uuid primary key references projects(id) on delete cascade,
  node        text not null,
  epoch       bigint not null
);

create type doc_kind as enum ('project', 'comments');

-- Durable update log, written before any forward or ack (CD-54),
-- trimmed after compaction (CD-58).
create table update_log (
  project     uuid not null references projects(id) on delete cascade,
  doc         doc_kind not null,
  seq         bigint not null,
  epoch       bigint not null,
  peer        bigint not null,
  bytes       bytea not null,
  created_at  timestamptz not null default now(),
  primary key (project, doc, seq)
);

-- Compacted snapshots in object storage (CD-58) and named versions (section 8).
create table snapshots (
  project     uuid not null references projects(id) on delete cascade,
  doc         doc_kind not null,
  seq         bigint not null,           -- last update included
  object_key  text not null,
  created_at  timestamptz not null default now(),
  primary key (project, doc, seq)
);

create table versions (
  id          uuid primary key default gen_random_uuid(),
  project     uuid not null references projects(id) on delete cascade,
  seq         bigint not null,
  label       text,
  created_by  uuid references users(id),
  created_at  timestamptz not null default now()
);

create type blob_state as enum ('pending', 'uploading', 'ready', 'invalid', 'failed');

-- One row per stored audio file, by SHA-256 of its bytes (CD-76, CD-81).
create table blobs (
  hash        bytea primary key check (length(hash) = 32),
  size        bigint not null,
  state       blob_state not null default 'pending',
  holder      uuid references users(id), -- who has the missing audio (CD-86)
  created_at  timestamptz not null default now()
);

create type ref_state as enum ('pending', 'verified');

-- Possession proof per project (CD-80).
create table blob_refs (
  project     uuid not null references projects(id) on delete cascade,
  hash        bytea not null references blobs(hash),
  state       ref_state not null default 'pending',
  first_seen  timestamptz not null default now(),
  primary key (project, hash)
);

create table notifications (
  id          uuid primary key default gen_random_uuid(),
  "user"      uuid not null references users(id),
  kind        text not null,
  project     uuid references projects(id) on delete cascade,
  ref         text,
  created_at  timestamptz not null default now(),
  read_at     timestamptz
);
create index notifications_inbox on notifications ("user", created_at desc);

-- Audit log, kept 1 year (CD-109).
create table audit_log (
  id          bigint generated always as identity primary key,
  at          timestamptz not null default now(),
  "user"      uuid,
  project     uuid,
  event       text not null,
  ip          inet,
  detail      jsonb
);
