-- A mix with every named version (Leo 2026-11-30, B4 of "browser will be now
-- just for listening mostly or reviewing"): the Togeda app makes the mix when
-- a version is saved, Put Online and Send for Review, and uploads it as a small
-- MP4 (AAC) as reviews do. Browsers' listen view plays the newest one and the
-- Versions list plays each. Auto versions get none (Q2).
alter table versions
  add column mix          bytea references blobs(hash),
  -- Seconds, the waveform's levels (0..255, up to 2,000) and what the listen
  -- view draws besides (sections, bpm, sig), as a review's own columns hold them.
  add column mix_duration double precision,
  add column mix_peaks    bytea,
  add column mix_info     jsonb,
  add column mix_by       uuid references users(id),
  add column mix_at       timestamptz;
