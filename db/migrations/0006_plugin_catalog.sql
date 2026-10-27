-- Plug-ins as people's Togeda Bridge finds them (Leo 2026-10-27: sent by
-- default, with a notice and a switch to turn it off): what each one calls its
-- parameters, so device pictures can be mapped for the most used plug-ins
-- first. No user, no project, no audio, no settings.
create table plugin_catalog (
  id          text not null,             -- the bridge's id, e.g. VST3:<class id>
  version     text not null,
  format      text not null,
  name        text not null,
  vendor      text not null,
  tags        text not null default '',
  params      jsonb not null,            -- [{name, unit, steps, text}]
  installs    integer not null default 1, -- browsers that sent it
  first_seen  timestamptz not null default now(),
  last_seen   timestamptz not null default now(),
  primary key (id, version)
);
create index plugin_catalog_installs on plugin_catalog (installs desc);
