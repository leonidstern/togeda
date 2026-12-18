//! The editor's core without GPUI: opening a project and handing it to the engine (`session`), clip edits and their
//! save jobs (`edit`), selected time and the clipboard (`ranges`), the geometry and edit plans of automation lanes,
//! the piano roll and the Session View, the mixer's values, timecode and position text, sample pages, imports and
//! per-person settings. No window, no drawing: it builds and tests on any computer, and `crates/app` (the GPUI
//! editor) re-exports each module under its old path.
pub mod alt_groups;
pub mod spot;
pub mod value_drag;
pub mod autosave;
pub mod bringin;
pub mod browse;
pub mod devices;
pub mod aaf;
pub mod dawproject;
pub mod als;
pub mod audio;
pub mod chains;
pub mod cli_shim;
pub mod clipprops;
pub mod clip_edit;
pub mod project_import;
pub mod folder_edits;
pub mod canrun;
pub mod clipverbs;
pub mod collections;
pub mod commit;
pub mod detail;
pub mod loader;
pub mod look;
pub mod offers;
pub mod looping;
pub mod menu_verbs;
pub mod midi;
pub mod qwerty;
pub mod movwrite;
pub mod code_picture;
pub mod midimap;
pub mod surface;
pub mod open_online;
pub mod migrate;
pub mod midimap_targets;
pub mod overview;
pub mod chat;
pub mod comment_export;
pub mod picture_cuts;
pub mod picture_conform;
pub mod picture_edit;
pub mod pins;
pub mod projects;
pub mod process;
pub mod hardware;
pub mod picture;
pub mod plugparams;
pub mod typo;
pub mod window_settings;
pub mod sections;
pub mod surf;
pub mod tempo_track;
pub mod picture_row;
pub mod edit;
pub mod hit;
pub mod gain_env;
pub mod drag_modes;
pub mod fade_dialog;
pub mod focus;
pub mod follow;
pub mod grid;
pub mod selhist;
pub mod track_layout;
pub mod nav;
pub mod keynav;
pub mod navgrab;
pub mod notes;
pub mod session_info;
pub mod shortcuts;
pub mod header;
pub mod export;
pub mod quick;
pub mod find_audio;
pub mod fixture;
pub mod demo;
pub mod import;
pub mod inserts;
pub mod fx_copy;
pub mod inside_taps;
pub mod missing;
pub mod kitpads;
pub mod lock;
pub mod mac_lock;
pub mod agentlink;
pub mod agent_say;
pub mod agent_hold;
pub mod agent_places;
pub mod agent_ask;
pub mod prefs;
pub mod tab_policy;
pub mod plugin_filters;
pub mod presets;
pub mod safe;
pub mod repair;
pub mod crash;
pub mod rack_view;
pub mod kit_update;
pub mod ranges;
pub mod ruler;
pub mod record;
pub mod rows;
pub mod samples;
pub mod session;
pub mod window_inbox;
pub mod review;
pub mod reviewback;
pub mod version_mix;
pub mod media_sync;
pub mod originals;
pub mod share;
pub mod account;
pub mod to_share;
pub mod share_copy;
pub mod stop_sharing;
pub mod timefmt;
pub mod trace;
pub mod toolbar;
pub mod warp_view;
pub mod warp_plan;
pub mod versions;
pub mod trackcopy;
pub mod templates;
pub mod save_as;
pub mod collect;
pub mod lanes {
    pub mod geo;
    pub mod plan;
    pub mod record;
    pub mod values;
}
pub mod roll {
    pub mod inspect;
    pub mod layout;
    pub mod ops;
    pub mod prefs;
    pub mod settings;
    pub mod view;
}
pub mod mixer {
    pub mod values;
}
pub mod session_view {
    pub mod launcher;
    pub mod layout;
    pub mod words;
}
pub mod panels {
    pub mod timecode;
}
