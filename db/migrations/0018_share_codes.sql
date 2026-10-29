-- Prettier links (Leo 2026-10-29): /p/<song-name>/<code> and
-- /r/<song-name>-v<n>/<code>. The code is 16 letters and digits, HMAC of the
-- same secret as the older 32-letter tokens, which keep working. Only its
-- SHA-256 is kept, as with the tokens. A link's preview card (the picture a
-- chat app shows) is a PNG in the audio bucket, card/<project>/song and
-- card/<project>/<review>; `card` holds what its text says.
alter table share_links add column code_hash bytea unique;
alter table share_links add column card jsonb;
alter table reviewers add column code_hash bytea unique;
alter table reviews add column card boolean not null default false;
