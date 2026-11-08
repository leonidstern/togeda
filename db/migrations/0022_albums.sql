-- Albums (Leo 2026-11-08, song and album reviews, options 7, 8, 10, 11, 12).
-- An album is one person's group of their projects, in order, shown in the
-- Projects panel; a project can be in more than one. Sending an album for
-- review makes one link per reviewer for several songs, each song the mix
-- already sent from its project (a review). Behind an album reviewer's link
-- sits one reviewer row per song (reviewers.album_reviewer), so their
-- comments on a song are that song's review comments, in its project; album
-- comments (about the whole album, not a time) are kept here.

create table albums (
  id          uuid primary key default gen_random_uuid(),
  owner       uuid not null references users(id) on delete cascade,
  name        text not null check (char_length(name) between 1 and 120),
  -- The projects, in order.
  songs       uuid[] not null default '{}',
  created_at  timestamptz not null default now()
);
create index albums_owner on albums (owner);

create table album_reviews (
  id          uuid primary key default gen_random_uuid(),
  album       uuid not null references albums(id) on delete cascade,
  -- v1, v2, ... per album.
  n           integer not null,
  -- The album's name when it was sent.
  name        text not null,
  -- [{review, gap}]: each song's review (its mix) in order, and the seconds of silence after it.
  songs       jsonb not null,
  -- The cover's media type, kept at card/<album>/<album review>.cover; null without one.
  cover       text check (cover in ('image/jpeg', 'image/png')),
  expires_at  timestamptz not null,
  created_by  uuid not null references users(id),
  created_at  timestamptz not null default now(),
  unique (album, n)
);

create table album_reviewers (
  id            uuid primary key default gen_random_uuid(),
  album_review  uuid not null references album_reviews(id) on delete cascade,
  name          text not null,
  email         text,
  off           boolean not null default false,
  opens         integer not null default 0,
  last_open     timestamptz,
  -- SHA-256 of the link's code (/a/<album-name>/<code>).
  code_hash     bytea not null unique,
  position      integer not null default 0
);

-- A song's reviewer row made for an album reviewer: its link is never shown;
-- the album's page reads the song through it.
alter table reviewers add column album_reviewer uuid references album_reviewers(id) on delete cascade;
create index reviewers_album on reviewers (album_reviewer) where album_reviewer is not null;

create table album_comments (
  id            uuid primary key default gen_random_uuid(),
  album_review  uuid not null references album_reviews(id) on delete cascade,
  parent        uuid references album_comments(id) on delete cascade,
  reviewer      uuid references album_reviewers(id) on delete set null,
  author        uuid references users(id) on delete set null,
  body          text not null check (char_length(body) between 1 and 4000),
  done_at       timestamptz,
  done_by       uuid references users(id) on delete set null,
  created_at    timestamptz not null default now()
);
create index album_comments_review on album_comments (album_review);
