-- A voice note with feedback (Leo 2026-10-31: "record voice", no speech to
-- text for now): the person records up to a minute in Send Feedback, the
-- same recorder as comments' voice notes (Opus, or AAC on Safari, 32 kbps,
-- about 240 KB). Kept in the row, read only by admins on /waitlist, and
-- deleted with the context after 180 days (media-jobs cleanup.rs) or when
-- the account is deleted.
alter table feedback
  add column voice bytea check (octet_length(voice) <= 524288),
  add column voice_type text check (voice_type in ('audio/webm', 'audio/ogg', 'audio/mp4')),
  add column voice_secs real,
  add column voice_wave text check (voice_wave ~ '^[0-9]{0,64}$');

create or replace function feedback_forget_context() returns trigger
language plpgsql set search_path from current as $$
begin
  if new."user" is null and old."user" is not null then
    new.context := null;
    new.context_expires_at := null;
    new.voice := null;
    new.voice_type := null;
    new.voice_secs := null;
    new.voice_wave := null;
  end if;
  return new;
end $$;
