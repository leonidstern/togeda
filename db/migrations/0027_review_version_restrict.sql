-- A version a review was sent from stays while the review exists, enforced
-- here instead of by a check in the api: Send for Review saves the version
-- before it inserts the review, so a delete that checked in between used to
-- detach the review from the version it was sent from (on delete set null).
-- The check runs at commit, after a project's own delete has removed its
-- reviews and versions together; deleting a version nobody sent a review
-- from works as before.
alter table reviews drop constraint reviews_version_fkey,
  add constraint reviews_version_fkey foreign key (version) references versions(id)
    deferrable initially deferred;
