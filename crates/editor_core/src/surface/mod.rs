//! Controller surfaces (Leo 2026-12-02, "ok do 1-5" on the controller scripts page): a controller's own layout in
//! Togeda, from a file instead of a script. [`file`] reads controller files, [`automap`] and [`maps`] say what's on
//! the knobs for a plug-in, [`core`] turns messages into edits and lights, and [`link`] tells a companion app (the
//! o11 app) what the controller shows.
pub mod automap;
pub mod core;
pub mod file;
pub mod link;
pub mod maps;
