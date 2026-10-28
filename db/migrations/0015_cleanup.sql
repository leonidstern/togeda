-- Storage cleanup (CD-82, CD-95; Leo 2026-10-28), media-jobs cleanup.rs:
-- a blob is deleted once no project has referenced it for 30 days.
-- unref_since is when the daily pass first saw it with no reference.
alter table blobs add column unref_since timestamptz;
-- blob_refs' key starts with the project; the pass looks refs up by hash.
create index blob_refs_hash on blob_refs (hash);
