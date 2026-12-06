//! Positions and lengths in words, as the web writes them (values.ts fmtBars/parseBars, main.tsx fmtPos): a position
//! is "bar.beat.sixteenth" from 1 under the tempo map's signatures, a length the same from 0, a time "m:ss:mmm".
// The one copy is in project, so the CLI writes positions the same way.
pub use project::timefmt::*;
