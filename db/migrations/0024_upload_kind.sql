-- What each upload says its file is (audio, video, voice), security review
-- 2026-11-09: before, the first claim of a hash fixed the blob's kind, so
-- someone who knew a file's hash could claim it as a voice note and every
-- later upload of it as audio was refused. Now the kind belongs to the
-- upload, and the first upload that checks out sets the blob's kind.
-- Null on older rows: the blob's kind.
alter table uploads add column kind text;
