-- Opus proxies only for shared projects (Leo 2026-10-29, solo server use
-- option 4): media-jobs gives every audio upload its peaks, but builds the
-- Opus proxy (which only helps other computers load fast) once a project
-- that has the file can be opened by someone else. Until then everyone
-- loads the original.

-- The proxy has been made: stored, or too long to store (MAX_DERIVED).
alter table blobs add column proxy boolean not null default false;
-- Files verified before this got their proxy with their peaks.
update blobs set proxy = true where kind = 'audio' and state = 'ready';

-- Proxies to build for files that already have their peaks. media-jobs
-- claims them like media_jobs, once the file is ready.
create table proxy_jobs (
  hash         bytea primary key references blobs(hash) on delete cascade,
  attempts     integer not null default 0,
  locked_until timestamptz,
  created_at   timestamptz not null default now()
);

-- Someone besides the owner can open the project: another member, or a
-- share link that is on (link users only hold a role while it is).
-- Reviewers don't count: the review page plays the printed mix, not the
-- project's files.
create function project_shared(p uuid) returns boolean
language sql stable set search_path from current as $$
  select exists (select 1 from members where project = p and role <> 'owner')
      or exists (select 1 from share_links where project = p and mode <> 'off')
$$;

-- Queues a proxy for each audio file of a shared project that has none.
-- Safe to call after any sharing change: it does nothing for a solo project.
create function queue_proxies(p uuid) returns void
language plpgsql set search_path from current as $$
begin
  if not project_shared(p) then
    return;
  end if;
  insert into proxy_jobs (hash)
  select b.hash from blob_refs r join blobs b on b.hash = r.hash
  where r.project = p and b.kind = 'audio' and not b.proxy
    and b.state in ('pending', 'uploading', 'ready')
  on conflict do nothing;
  if found then
    perform pg_notify('media_jobs', '');
  end if;
end
$$;
