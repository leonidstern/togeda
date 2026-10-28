-- Picture copies (video design, section B): the 720p copy of a project's
-- video that collaborators play, stored like audio by its SHA-256. media-jobs
-- checks the hash and that it is an MP4, and makes no peaks or proxy.
alter table blobs add column kind text not null default 'audio' check (kind in ('audio', 'video'));
