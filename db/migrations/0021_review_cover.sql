-- A review's cover picture (Leo 2026-11-08, song and album reviews, option 3):
-- a square JPEG or PNG the sender picks in the Review tab, shown on the
-- reviewer's page and drawn into the link's preview card. Kept next to the
-- card in the audio bucket (card/<project>/<review>.cover); `cover` is its
-- media type, null when the review has none.
alter table reviews add column cover text check (cover in ('image/jpeg', 'image/png'));
