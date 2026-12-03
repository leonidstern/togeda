-- No relay, no co-editing (Leo 2026-12-03: sharing is for listening and
-- reviewing; nobody else edits a project). The project doc and the comments
-- doc go over plain api calls (api docs.rs); update_log, snapshots and peers
-- stay as they are, so projects already online read unchanged.

-- Everyone but the owner comments: editors and invites to edit become commenters,
-- and a link set to edit lets people comment.
update members set role = 'commenter' where role = 'editor';
update invites set role = 'commenter' where role = 'editor';
update share_links set mode = 'comment' where mode = 'edit';

-- The relay's room leases and the restore lock go with it.
drop table room_leases;
drop table restore_locks;
