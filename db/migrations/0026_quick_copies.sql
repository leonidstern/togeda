-- Quick copies first (Leo 2026-11-09, cloud upload pick 5): when a song
-- goes online from a Mac, the Mac makes each file's Opus copy (opus-v1, as
-- media-jobs does) and uploads it before the originals, so collaborators
-- hear the song in minutes. A quick copy is a blob of its own (kind
-- `proxy`, its own hash) checked like any upload, and kept per project: it
-- never stands in for the file's own proxy (derived/<hash>/opus-v1), is
-- never "have" for another project, never adopted and never in My Library.
-- Collaborators play it until the original (or its proxy) is ready.
alter table blobs drop constraint blobs_kind_check,
  add constraint blobs_kind_check check (kind in ('audio', 'video', 'voice', 'proxy'));
-- The original an upload of a quick copy is for.
alter table uploads add column quick_of bytea;
create table client_proxies (
  project    uuid not null references projects(id) on delete cascade,
  -- The original's hash, as the song names it.
  hash       bytea not null,
  -- The quick copy (blob kind proxy).
  proxy      bytea not null references blobs(hash),
  created_at timestamptz not null default now(),
  primary key (project, hash)
);
