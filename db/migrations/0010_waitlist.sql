-- The waitlist (Leo 2026-10-28): Togeda is invite-only for now. One row per
-- email that asked to join, from the home page form or by signing in before
-- being let in; let_in_at is set once an admin lets them in, or when an
-- allowed person invites them to a project. Admins (the api's ADMIN_EMAILS)
-- are always allowed. People who are not let in can still sign in and work
-- in projects shared with them, but can't make projects of their own.
create table waitlist (
  email      text primary key check (email = lower(email)),
  joined_at  timestamptz not null default now(),
  source     text not null check (source in ('form', 'sign-in', 'invite', 'admin', 'before')),
  let_in_at  timestamptz,
  let_in_by  uuid references users(id) on delete set null
);
create index waitlist_joined on waitlist (joined_at desc);

-- Everyone with an account or an open invite before the waitlist stays allowed.
insert into waitlist (email, source, let_in_at)
  select lower(email), 'before', now() from users where deleted_at is null and email <> ''
  on conflict do nothing;
insert into waitlist (email, source, let_in_at)
  select lower(email), 'before', now() from invites where expires_at > now()
  on conflict do nothing;
