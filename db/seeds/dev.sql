-- Dev and CI only, never staging: fixed dev users and one dev project.
-- The relay maps ?dev_user=<name> to md5('dev:' || name)::uuid when
-- SUPABASE_URL is unset, so these rows match what it creates on first sight.
-- Apply after the api has run the migrations:
--   psql "$DATABASE_URL" -f db/seeds/dev.sql

set search_path = daw;

insert into users (id, email, name)
select md5('dev:' || n)::uuid, n || '@dev.local', n
from unnest(array['anna', 'ben', 'carl']) as n
on conflict (id) do nothing;

-- Open http://localhost:5173/sync.html?dev_user=anna (and ben, carl).
insert into projects (id, owner, name)
values ('00000000-0000-4000-8000-00000000da00', md5('dev:anna')::uuid, 'Dev project')
on conflict (id) do nothing;

insert into members (project, "user", role)
values
  ('00000000-0000-4000-8000-00000000da00', md5('dev:anna')::uuid, 'owner'),
  ('00000000-0000-4000-8000-00000000da00', md5('dev:ben')::uuid, 'editor'),
  ('00000000-0000-4000-8000-00000000da00', md5('dev:carl')::uuid, 'commenter')
on conflict do nothing;
