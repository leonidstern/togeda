-- What each person has read in a project's comments: the unread dots and
-- "mentions you" in the Comments panel, and later what an email digest can
-- leave out. thread '*' is Mark All Read; at is milliseconds, like the
-- comments doc's own times.
create table comment_reads (
  "user"   uuid not null references users(id) on delete cascade,
  project  uuid not null references projects(id) on delete cascade,
  thread   text not null,
  at       bigint not null,
  primary key ("user", project, thread)
);

-- Voice notes on comments and replies (Leo 2026-10-28): short recordings
-- (WebM/Ogg Opus or MP4 AAC, at most a minute), stored like audio by their
-- SHA-256. Commenters may upload them; media-jobs checks the container and
-- makes no peaks or proxy.
alter table blobs drop constraint blobs_kind_check,
  add constraint blobs_kind_check check (kind in ('audio', 'video', 'voice'));
