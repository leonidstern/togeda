-- A reviewer's pin on the picture (Leo 2026-11-29, pins on the picture): {k: "spot", x, y, w, h}, parts of the
-- picture's width and height from the top left; null for a comment without one.
alter table review_comments add column spot jsonb;
