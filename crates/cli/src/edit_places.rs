//! Where an agent's edit changed the music, as `togeda tui` tints it and `taste learn` reads it: the notes it wrote or
//! took out give only their own bars (`project::edit::agent_edits::edit_places`, shared with the editor).
use togeda_project::edit::agent_edits::{edit_places as places_of, AgentEdit, EditPlace};
use togeda_project::types::Song;

pub type Place = EditPlace;

pub fn edit_places(doc: &loro::LoroDoc, song: &Song, e: &AgentEdit) -> Vec<Place> { places_of(doc, song, e, true) }
