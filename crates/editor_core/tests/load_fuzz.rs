//! Projects with odd values open (Leo 2026-12-06, "yes" to fuzzing project loading): corpus.rs cuts and flips a
//! .togeda's bytes, which mostly stops at Loro's own checks, so the reader rarely sees a well-formed project holding
//! values no Togeda wrote (a clip's start as text, a NaN volume, a track moved under a clip, a key gone). Here
//! proptest takes a fixture, writes such values into its document (any key of any map, tree nodes moved or deleted),
//! saves it as a .togeda and opens it the way the app does: read the file, the song, the timeline and the engine's
//! snapshot. Each must finish within its time without a panic; an error with words is fine. A failure is shrunk to
//! the fewest writes that still break it and kept in proptest-regressions/ so it reruns first.
//!
//! `PROPTEST_CASES` (default 32 here) sets how many projects; the nightly's torture step gives it more.
use editor_core::edit::EditDoc;
use editor_core::session;
use loro::{LoroDoc, LoroMap, LoroValue, TreeID};
use project::file::{read_parts, write_parts};
use proptest::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

const PROJECTS: [&str; 9] = ["automation", "bare", "comments", "demo", "hostile", "midi", "mix", "takes-session", "tempo"];
/// Keys a reader looks for that a map may not have yet (besides the map's own keys).
const KEYS: [&str; 24] = ["s", "o", "n", "t", "id", "name", "bpm", "rate", "sig", "gain", "vol", "pan", "mute", "midi", "notes", "ml", "wb",
    "fades", "lane", "blob", "fx", "group", "tempo", "kind"];

#[derive(Clone, Debug)]
enum Odd { Null, Bool(bool), Int(i64), Num(f64), Text(String), List(Vec<Odd>), Map(Vec<(String, Odd)>) }

impl Odd {
    fn value(&self) -> LoroValue {
        match self {
            Odd::Null => LoroValue::Null,
            Odd::Bool(b) => (*b).into(),
            Odd::Int(i) => (*i).into(),
            Odd::Num(f) => (*f).into(),
            Odd::Text(s) => s.as_str().into(),
            Odd::List(v) => v.iter().map(Odd::value).collect::<Vec<_>>().into(),
            Odd::Map(m) => m.iter().map(|(k, v)| (k.clone(), v.value())).collect::<HashMap<_, _>>().into(),
        }
    }
}

fn odd() -> impl Strategy<Value = Odd> {
    let leaf = prop_oneof![
        Just(Odd::Null),
        any::<bool>().prop_map(Odd::Bool),
        prop_oneof![Just(0i64), Just(-1), Just(1), Just(i64::MAX), Just(i64::MIN), Just(1 << 53), -1000i64..100_000].prop_map(Odd::Int),
        prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY), Just(-0.0), Just(1e300), Just(-1e300), Just(5e-324),
            -1e6f64..1e9].prop_map(Odd::Num),
        prop_oneof![Just(String::new()), Just("nan".to_string()), Just("x".repeat(70_000)), "[a-z0-9:]{0,12}", ".{0,8}"].prop_map(Odd::Text),
    ];
    leaf.prop_recursive(2, 12, 4, |inner| prop_oneof![
        prop::collection::vec(inner.clone(), 0..4).prop_map(Odd::List),
        prop::collection::vec(("[a-z]{1,4}", inner), 0..4).prop_map(Odd::Map),
    ])
}

/// One write into the document. Indexes pick among what is there, wrapping round.
#[derive(Clone, Debug)]
enum Write {
    /// `map` among the root maps and the tree nodes' maps; `key` among its keys, then KEYS.
    Put { map: u16, key: u16, value: Odd },
    Delete { map: u16, key: u16 },
    DeleteNode(u16),
    MoveNode(u16, Option<u16>),
}

fn write() -> impl Strategy<Value = Write> {
    prop_oneof![
        8 => (any::<u16>(), any::<u16>(), odd()).prop_map(|(map, key, value)| Write::Put { map, key, value }),
        2 => (any::<u16>(), any::<u16>()).prop_map(|(map, key)| Write::Delete { map, key }),
        1 => any::<u16>().prop_map(Write::DeleteNode),
        1 => (any::<u16>(), any::<Option<u16>>()).prop_map(|(a, b)| Write::MoveNode(a, b)),
    ]
}

fn fixture(name: &str) -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity").join(format!("{name}.togeda")) }

fn maps(doc: &LoroDoc) -> (Vec<LoroMap>, Vec<TreeID>) {
    let mut out = vec![];
    if let LoroValue::Map(m) = doc.get_value() {
        let mut names: Vec<&String> = m.iter().filter(|(_, v)| matches!(v, LoroValue::Container(c) if c.container_type() == loro::ContainerType::Map)).map(|(k, _)| k).collect();
        names.sort();
        for k in names { out.push(doc.get_map(k.as_str())); }
    }
    let tree = doc.get_tree("structure");
    let nodes = tree.nodes();
    for n in &nodes { if let Ok(m) = tree.get_meta(*n) { out.push(m); } }
    (out, nodes)
}

fn keys_of(m: &LoroMap) -> Vec<String> {
    let mut k: Vec<String> = match m.get_value() { LoroValue::Map(v) => v.keys().cloned().collect(), _ => vec![] };
    k.sort();
    k.extend(KEYS.iter().map(|s| s.to_string()));
    k
}

fn apply(doc: &LoroDoc, writes: &[Write]) {
    for w in writes {
        let (maps, nodes) = maps(doc);
        let tree = doc.get_tree("structure");
        match w {
            Write::Put { map, key, value } if !maps.is_empty() => {
                let m = &maps[*map as usize % maps.len()];
                let ks = keys_of(m);
                let _ = m.insert(&ks[*key as usize % ks.len()], value.value());
            }
            Write::Delete { map, key } if !maps.is_empty() => {
                let m = &maps[*map as usize % maps.len()];
                let ks = keys_of(m);
                let _ = m.delete(&ks[*key as usize % ks.len()]);
            }
            Write::DeleteNode(i) if !nodes.is_empty() => { let _ = tree.delete(nodes[*i as usize % nodes.len()]); }
            Write::MoveNode(a, b) if !nodes.is_empty() => {
                let to = b.map(|b| nodes[b as usize % nodes.len()]);
                let _ = tree.mov(nodes[*a as usize % nodes.len()], to);
            }
            _ => {}
        }
        doc.commit();
    }
}

/// Opens the file as the app does: Ok(tracks), Err(its words), or a panic / time limit as the failure.
fn open(path: PathBuf) -> Result<Result<usize, String>, String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(move || {
            let d = match EditDoc::open(&path, "t") { Ok(d) => d, Err(e) => return Err(e.to_string()) };
            let song = d.song();
            let tl = song.timeline();
            let offsets = session::offsets_of(&song);
            let frames: HashMap<String, f64> = song.clips.iter().filter_map(|c| c.blob.clone().map(|b| (b, 480_000.0))).collect();
            let built = session::build_snapshot(&song, &tl, 48_000, &frames);
            assert!(!built.bytes.is_empty(), "an empty snapshot");
            let _ = offsets;
            Ok(song.tracks.len())
        });
        let _ = tx.send(r.map_err(|e| e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()));
    });
    match rx.recv_timeout(Duration::from_secs(20)) {
        Ok(Ok(r)) => Ok(r),
        Ok(Err(m)) => Err(format!("panicked: {m}")),
        Err(_) => Err("took longer than 20 s".into()),
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(32),
        ..ProptestConfig::default()
    })]

    #[test]
    fn projects_with_odd_values_open_or_say_why(project in 0..PROJECTS.len(), writes in prop::collection::vec(write(), 1..12)) {
        let name = PROJECTS[project];
        let mut parts = read_parts(&fixture(name)).unwrap();
        let doc = LoroDoc::new();
        doc.import(&parts.song).unwrap();
        apply(&doc, &writes);
        parts.song = doc.export(loro::ExportMode::Snapshot).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(format!("{name}.togeda"));
        write_parts(&path, &parts, 1_700_000_000_000.0).unwrap();
        if let Err(e) = open(path) { prop_assert!(false, "{name}: {e}"); }
    }
}
