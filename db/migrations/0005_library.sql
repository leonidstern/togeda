-- My Library (browser panel, Leo 2026-10-27): the audio each person brought
-- into any of their projects, with the name it had, so it can go into another
-- project without uploading again (CD-80 lets a verified copy be reused).
create table library_items (
  "user"     uuid not null references users(id) on delete cascade,
  hash       bytea not null references blobs(hash),
  name       text not null,
  project    uuid references projects(id) on delete set null, -- where it first came in
  added_at   timestamptz not null default now(),
  primary key ("user", hash)
);
create index library_recent on library_items ("user", added_at desc);
