-- Voice notes from reviewers (video design, Leo 2026-10-28): a review
-- comment or reply can carry one, as the project's comments do:
-- {h, s, t, w}, the blob's sha256 (kind voice), its seconds, media type and
-- wave. Reviewers have no account, so their note uploads in the name of the
-- person who sent the review (reviews.rs).
alter table review_comments add column voice jsonb;
