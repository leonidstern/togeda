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
