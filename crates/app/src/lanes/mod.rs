//! Automation lanes in the GPUI timeline (M5b; web/src/arrange/autoEdit.ts (deleted with the web editor), automation.ts, ui/Headers.tsx). A track's first
//! lane is drawn over its own clips (Live, Logic: no track changes height), a picker in the header chooses which lane
//! (Volume, Pan, a plug-in's parameter) and its Read or Off switch; points are added, moved and deleted with the pointer,
//! snapped to the grid, each edit one named undo step written through `project::edit::Editor::edit_auto`. Volume and pan
//! lanes in Read reach the engine through `snapshot::autos` (called from `session::build_snapshot_with`).
//!
//! - `values`: a lane's numbers (fader law, pan, parameters), `value_at`.
//! - `geo`: where a lane sits in a track row, hit testing, the line as screen points. Pure.
//! - `plan`: what a drag writes (`LaneEdit`), Hold, typed Time and Value. Pure.
//! - `ops`: the writes (`apply` without a window, `commit` through the `Doc`), what the picker lists.
//! - `state`: the `Lanes` entity (pointer, keys, picker menu) and its `Frame`.
//! - `paint`: the line, points, the header chip and the header of a lane in its own row.
//! - `record` (pure, editor_core): Touch and Latch recording; the Mix owns the recorder and each track's mode, the lane
//!   picker's menu sets it (Read, Touch, Latch), volume and pan drags feed it, `mixer::flush_auto` writes finished passes.
//! Other lanes open in rows of their own under the track (picker or right-click: Show in Own Lane; `Lanes::own`, per person).
//! A drag in empty lane space selects a time range (Delete clears the points in it; Write Current Value to Selection in the
//! picker menu), Option-drag draws freehand, Show Plug-in Lane lists any parameter of the track's plug-ins.
//! Not here yet: sliding or raising a time selection's points (Ardour's inside drag).
pub use editor_core::lanes::geo;
pub mod ops;
pub mod paint;
pub use editor_core::lanes::plan;
pub use editor_core::lanes::record;
pub mod state;
pub use editor_core::lanes::values;

pub use geo::Geo;
pub use paint::{Frame, RowFrame};
pub use plan::LaneEdit;
pub use state::{Env, FxLanes, LaneSpot, Lanes, Mods};
