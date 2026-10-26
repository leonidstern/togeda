-- Audio pipeline (collab-data.md section 9: CD-77 to CD-86).

-- What media-jobs learned about a verified file (CD-79).
alter table blobs
  add column format     text,
  add column rate       integer,
  add column channels   integer,
  add column frames     bigint,
  add column error      text,
  add column updated_at timestamptz not null default now();

-- Upload sessions (CD-78). Bytes go to staging/<id> through the media edge,
-- never to a content key. Kept 7 days for resume.
create table uploads (
  id          uuid primary key default gen_random_uuid(),
  hash        bytea not null references blobs(hash),
  project     uuid not null references projects(id) on delete cascade,
  "user"      uuid not null references users(id),
  size        bigint not null,
  state       text not null default 'open'
              check (state in ('open', 'complete', 'verified', 'failed')),
  created_at  timestamptz not null default now(),
  expires_at  timestamptz not null default now() + interval '7 days'
);
create index uploads_resume on uploads (project, hash, "user") where state = 'open';

-- Verification queue (CD-79). media-jobs claims rows with skip locked.
create table media_jobs (
  upload       uuid primary key references uploads(id) on delete cascade,
  attempts     integer not null default 0,
  locked_until timestamptz,
  created_at   timestamptz not null default now()
);
