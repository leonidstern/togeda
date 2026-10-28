-- Feedback from the beta (Leo 2026-10-28: "review as feedback for features,
-- no stars"): Send Feedback in the arranger's info bar; admins read it on
-- the Waitlist page.
create table feedback (
  id          bigserial primary key,
  "user"      uuid references users(id) on delete set null,
  project     uuid references projects(id) on delete set null,
  body        text not null check (body <> '' and char_length(body) <= 4000),
  created_at  timestamptz not null default now()
);
create index feedback_created on feedback (created_at desc);
create index feedback_user on feedback ("user", created_at);
