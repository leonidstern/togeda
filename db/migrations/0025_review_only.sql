-- Send for Review from a song that's only on a Mac (Leo 2026-11-09, cloud
-- upload pick 2): the song stays on the Mac, and only the mix, its cover and
-- the section names go up, under a review-only project with the song's own
-- id. It has no song doc: the relay never opens it, and Projects doesn't
-- list it. Putting the song online later (Include history) makes it a full
-- project in place, so its reviews and links stay.
alter table projects add column review_only boolean not null default false;
