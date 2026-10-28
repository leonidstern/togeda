-- Send for Review (video design v9, sections F to H): a version of the mix
-- (and the picture's shared copy) sent to people outside the project. Each
-- reviewer has their own link, no account; the link is how Togeda knows who
-- commented and who approved. Reviewers are never members of the project.

create table reviews (
  id          uuid primary key default gen_random_uuid(),
  project     uuid not null references projects(id) on delete cascade,
  -- v1, v2, ... per project.
  n           integer not null,
  label       text not null default '',
  -- The project as it was when sent (History), so comments point at what was heard.
  version     uuid references versions(id) on delete set null,
  -- The printed mix as a small MP4 (AAC or Opus), a verified blob of the project.
  mix         bytea not null references blobs(hash),
  -- The picture's shared copy (blob kind video), or none for a review without picture.
  picture     bytea references blobs(hash),
  -- What the review page draws besides the mix: {bpm, sig} for bars, and with
  -- a picture {video, rate, at, cuts, copy} as the project's meta keys hold them.
  info        jsonb not null default '{}',
  -- Where the mix starts in the song (seconds) and how long it is.
  start_sec   double precision not null default 0,
  duration    double precision not null,
  -- The mix's waveform for the phone's scrub bar: up to 2,000 levels 0..255.
  peaks       bytea not null default '',
  times       text not null default 'minutes' check (times in ('bars', 'minutes', 'timecode')),
  expires_at  timestamptz not null,
  created_by  uuid not null references users(id),
  created_at  timestamptz not null default now(),
  unique (project, n)
);

create table reviewers (
  id          uuid primary key default gen_random_uuid(),
  review      uuid not null references reviews(id) on delete cascade,
  name        text not null,
  email       text,
  must_approve boolean not null default true,
  -- SHA-256 of the link token; the token is HMAC(secret, review:<id>) so it can be copied again.
  token_hash  bytea not null unique,
  off         boolean not null default false,
  opens       integer not null default 0,
  last_open   timestamptz,
  decision    text check (decision in ('approved', 'changes')),
  decided_at  timestamptz,
  position    integer not null default 0
);
create index reviewers_review on reviewers (review);

-- Reviewers' comments and the team's replies. `at`/`until` are seconds into the
-- review's mix (null: no time). Internal replies are never shown to reviewers.
create table review_comments (
  id          uuid primary key default gen_random_uuid(),
  review      uuid not null references reviews(id) on delete cascade,
  parent      uuid references review_comments(id) on delete cascade,
  reviewer    uuid references reviewers(id) on delete cascade,
  author      uuid references users(id),
  at          double precision,
  until       double precision,
  body        text not null,
  internal    boolean not null default false,
  done_by     uuid references users(id),
  done_at     timestamptz,
  -- Reviewers who gave it a thumbs up.
  likes       uuid[] not null default '{}',
  created_at  timestamptz not null default now(),
  check ((reviewer is null) <> (author is null))
);
create index review_comments_review on review_comments (review, created_at);

-- "Can view" is no longer offered when inviting (Leo 2026-10-28): reviewers
-- get review links, and people in the project can comment. Viewers become
-- commenters; anyone-with-the-link view stays as it is.
update members set role = 'commenter' where role = 'viewer';
update invites set role = 'commenter' where role = 'viewer';
