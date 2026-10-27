-- Smaller database (Leo 2026-10-27): the edit history is packed into Loro
-- snapshots in the bucket and trimmed from update_log (CD-58), and plug-in
-- settings live in the bucket by hash (fx/<project>/<sha256>).

-- The version vector of everything a snapshot holds, so versions cut before
-- it can still be found in its history.
alter table snapshots add column vv bytea not null;

-- A version's place in the history (CD-69): set when the relay cuts it, or
-- by compaction from the update rows before they are trimmed. Null means
-- "update_log up to seq", which compaction always fills before trimming.
alter table versions add column vv bytea;
