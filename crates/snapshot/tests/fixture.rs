//! The writer makes exactly native/tests/engine/snapshot_v1.bin (the song web/scripts/snapshot-test.mjs writes).
use togeda_snapshot::SnapshotWriter;

#[test]
fn writer_matches_the_engine_fixture() {
    let mut w = SnapshotWriter::new();
    w.begin(3, 2);
    w.track(0, 0.5, -0.25, false, true, -1);
    w.track(1, 1.0, 0.0, true, false, 3);
    w.track(2, 0.25, 0.5, false, false, -1);
    w.vca(0, 0.75);
    w.ret(2, 1);
    w.send(0, 1, 0.375, true);
    w.out(1, 0);
    w.auto(0, 0, &[(0.0, 0.8), (48000.0, 0.5)]);
    w.auto(-1, 0, &[(100.0, 0.625)]);
    w.master(0.875);
    w.master_link(-1);
    let e = w.env(&[(1000.0, -6.0), (2000.0, 3.0)]);
    assert_eq!(e, 0);
    w.clip(0, 48000.0, 96000.0, 4, 120.0, -1, 0.5, 480, 960, 2.0, -0.5, 7.0, e, 3, 5, 77.0);
    w.clip(1, 0.0, 2f64.powi(33), 0, 0.0, 1, 1.0, 0, 0, 0.25, 0.0, 1.0, -1, 0, -1, 0.0);
    let want = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../native/tests/engine/snapshot_v1.bin")).unwrap();
    assert_eq!(w.bytes(), &want[..]);
}
