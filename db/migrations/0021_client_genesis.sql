-- Songs made in the Togeda window with no network (Leo 2026-11-08, plan item
-- 8): the window makes the empty song itself and the api makes the project
-- later with the window's id. The relay then must not make its own start
-- (services/relay/src/room.rs genesis), or the song would have two Mains.
alter table projects
  add column client_genesis boolean not null default false;
