-- Accounts, sharing, comments and versions (collab-data.md sections 8 and
-- 10, product-ux.md sections 2.1, 3, 10 and 11).

-- The comments doc gets its own room, so leases are per (project, doc).
alter table room_leases add column doc doc_kind not null default 'project';
alter table room_leases drop constraint room_leases_pkey;
alter table room_leases add primary key (project, doc);

-- Last edit time for the home grid (PUX-10), bumped by the relay.
alter table projects add column edited_at timestamptz not null default now();

-- Share link (CD-89). The token is HMAC(secret, project:generation), so the
-- api can show it again without storing it; only its SHA-256 is kept.
alter table share_links add column generation integer not null default 1;

-- Signed-in users who opened a comment or edit link. They hold the link's
-- role while the link stays on; "Reset link" clears them (CD-89, CD-91).
create table link_users (
  project     uuid not null references projects(id) on delete cascade,
  "user"      uuid not null references users(id),
  first_at    timestamptz not null default now(),
  primary key (project, "user")
);

-- Invites wait for the invited email to sign in (CD-88).
create unique index invites_project_email on invites (project, lower(email));

-- Versions (CD-69, CD-70): seq is the last update_log row of the project
-- doc that the version includes.
alter table versions
  add column kind    text not null default 'auto' check (kind in ('auto', 'named', 'restore')),
  add column note    text,
  add column authors uuid[] not null default '{}',
  add column summary text not null default '';
create index versions_list on versions (project, created_at desc);

-- One restore at a time per project (CD-72), released after 30 s at most.
create table restore_locks (
  project     uuid primary key references projects(id) on delete cascade,
  "user"      uuid not null references users(id),
  until       timestamptz not null
);
