-- What the person was doing when they sent feedback (issue #218, PR 1 of
-- the feedback trace; Leo 2026-10-31: "low level code", no screenshots or
-- recordings): the bundle web/src/trace/trace.ts makes at Send, only with
-- their consent in the sheet. Ids, kinds and short event lines; names only
-- when they ticked "Include names".
--
-- - context: the bundle (at most 192 KB, services/api/src/feedback.rs).
-- - fingerprint: the same problem gives the same 8 hex digits, so /waitlist
--   groups reports before anyone reads them; null for a wish.
-- - context_expires_at: 180 days on; media-jobs cleanup.rs empties it then.
alter table feedback
  add column context jsonb,
  add column fingerprint text check (fingerprint ~ '^[0-9a-f]{8}$'),
  add column context_expires_at timestamptz;
create index feedback_fingerprint on feedback (fingerprint) where fingerprint is not null;
create index feedback_context_expires on feedback (context_expires_at) where context is not null;

-- A deleted account takes the context of its feedback with it (the row
-- stays, as before, with no one named on it).
create function feedback_forget_context() returns trigger
language plpgsql set search_path from current as $$
begin
  if new."user" is null and old."user" is not null then
    new.context := null;
    new.context_expires_at := null;
  end if;
  return new;
end $$;
create trigger feedback_forget_context before update of "user" on feedback
  for each row execute function feedback_forget_context();
