//! A Standard MIDI File's bytes through the editor's import (read_smf, then the clips it would make).
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(parts) = editor_core::clip_edit::read_smf(data) {
        let _ = editor_core::clip_edit::midi_import_clips(&parts, 0.0);
        for p in &parts {
            for n in &p.notes { assert!((0..=127).contains(&n.p) && n.d.is_finite() && n.t.is_finite(), "a note that isn't MIDI: {n:?}"); }
        }
    }
});
