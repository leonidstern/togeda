-- Feedback as tasks (Leo 2026-10-28, "allow to complete feedback as a
-- tasks"): an admin ticks an item Done on the Waitlist page; unticking puts
-- it back. done_by is the admin who ticked it.
alter table feedback
  add column done_at timestamptz,
  add column done_by uuid references users(id) on delete set null;
