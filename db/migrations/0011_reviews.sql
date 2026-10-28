-- Reviews from the beta (Leo 2026-10-28): Leave a Review in the arranger's
-- info bar sends stars and words; admins read them on the Waitlist page.
create table reviews (
  id          bigserial primary key,
  "user"      uuid references users(id) on delete set null,
  project     uuid references projects(id) on delete set null,
  stars       smallint check (stars between 1 and 5),
  body        text not null default '' check (char_length(body) <= 4000),
  created_at  timestamptz not null default now(),
  check (stars is not null or body <> '')
);
create index reviews_created on reviews (created_at desc);
create index reviews_user on reviews ("user", created_at);
