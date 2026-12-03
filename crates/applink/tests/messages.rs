//! Messages recorded from the C++ app (daw-bridge-headless, see README "Recorded messages") parse into typed
//! values, and what the client sends has the shape the app's handlers read.

use serde_json::{json, Value};
use togeda_applink::msg::{ChainSlot, RenderSpec};
use togeda_applink::{ClientMsg, ServerMsg};

fn recorded() -> Vec<String> {
    include_str!("recorded.jsonl").lines().map(str::to_owned).collect()
}

#[test]
fn every_recorded_message_has_a_type() {
    let lines = recorded();
    assert!(lines.len() >= 15, "the recording is there");
    for l in &lines {
        let m = ServerMsg::parse(l).unwrap();
        assert!(!matches!(m, ServerMsg::Unknown(_)), "typed: {l}");
    }
}

#[test]
fn recorded_values() {
    let all: Vec<ServerMsg> = recorded().iter().map(|l| ServerMsg::parse(l).unwrap()).collect();
    let find = |f: &dyn Fn(&ServerMsg) -> bool| all.iter().find(|m| f(m)).cloned().expect("in the recording");

    match find(&|m| matches!(m, ServerMsg::Hello { .. })) {
        ServerMsg::Hello { nonce, formats, can, .. } => {
            assert_eq!(nonce.len(), 32);
            assert_eq!(formats, vec!["Test"]);
            assert!(can.contains(&"exportRun".to_string()));
        }
        _ => unreachable!(),
    }
    match find(&|m| matches!(m, ServerMsg::Plugins { .. })) {
        ServerMsg::Plugins { list, .. } => assert!(list.iter().any(|p| p.id == "Test:Bridge:Gain:1" && p.name == "Test Gain")),
        _ => unreachable!(),
    }
    match find(&|m| matches!(m, ServerMsg::Native { .. })) {
        ServerMsg::Native { on, rate, out } => {
            let out = out.unwrap();
            assert!(on && rate == 48000 && out.buffer == 256 && out.min == 32 && out.max == 4096 && out.device_ms == 0.0);
        }
        _ => unreachable!(),
    }
    match find(&|m| matches!(m, ServerMsg::NativeState { playing: true, .. })) {
        ServerMsg::NativeState { pos, peaks, loud, .. } => {
            assert!(pos > 48000.0);
            assert_eq!(peaks.len(), 4);
            assert_eq!(loud.unwrap(), vec![None; 4], "-inf is null");
        }
        _ => unreachable!(),
    }
    match find(&|m| matches!(m, ServerMsg::NativeState { playing: false, .. })) {
        ServerMsg::NativeState { missing, .. } => assert_eq!(missing, vec!["a".repeat(64)]),
        _ => unreachable!(),
    }
    match find(&|m| matches!(m, ServerMsg::Song { .. })) {
        ServerMsg::Song { req, project, folder, locked, .. } => {
            assert_eq!((req, project.as_str(), locked), (2, "rec-song", Some(false)));
            assert!(folder.ends_with("Rec Song"));
        }
        _ => unreachable!(),
    }
    match find(&|m| matches!(m, ServerMsg::MediaKey { .. })) {
        ServerMsg::MediaKey { req, key } => assert_eq!((req, key.len()), (Some(1), 64)),
        _ => unreachable!(),
    }
    match find(&|m| matches!(m, ServerMsg::Error { .. })) {
        ServerMsg::Error { code, for_, .. } => assert_eq!((code.as_deref(), for_.as_deref()), (Some("bad-request"), Some("nope"))),
        _ => unreachable!(),
    }
    // The plug-in side: a chain, its parameters, one moved, its settings and presets.
    match find(&|m| matches!(m, ServerMsg::Chain { .. })) {
        ServerMsg::Chain { track, stream, slots, realign, .. } => {
            assert_eq!((track.as_str(), stream, realign), ("t1", 1, Some(true)));
            assert_eq!((slots[0].status.as_str(), slots[0].name.as_deref()), ("ok", Some("Test Gain")));
        }
        _ => unreachable!(),
    }
    match find(&|m| matches!(m, ServerMsg::Params { .. })) {
        ServerMsg::Params { list, .. } => assert_eq!((list[0].id.as_str(), list[0].v, list[0].text.as_str()), ("gain", 0.5, "1.00x")),
        _ => unreachable!(),
    }
    match find(&|m| matches!(m, ServerMsg::Param { .. })) {
        ServerMsg::Param { v, echo, .. } => assert_eq!((v, echo), (0.25, Some(true))),
        _ => unreachable!(),
    }
    match find(&|m| matches!(m, ServerMsg::State { .. })) {
        ServerMsg::State { data, params, .. } => assert_eq!((data.as_str(), params.len()), ("AACAPgA=", 1)),
        _ => unreachable!(),
    }
    match find(&|m| matches!(m, ServerMsg::Presets { .. })) {
        ServerMsg::Presets { list, .. } => assert_eq!(list.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Unity", "Half"]),
        _ => unreachable!(),
    }
}

#[test]
fn null_numbers_are_zero_and_unknown_kinds_are_kept() {
    // A plug-in's NaN is written as null.
    match ServerMsg::parse(r#"{"t":"param","track":"t","key":"k","i":3,"v":null,"text":"?"}"#).unwrap() {
        ServerMsg::Param { v, .. } => assert_eq!(v, 0.0),
        m => panic!("{m:?}"),
    }
    match ServerMsg::parse(r#"{"t":"exportProgress","job":1,"p":0.5}"#).unwrap() {
        ServerMsg::Unknown(v) => assert_eq!(v["job"], 1),
        m => panic!("{m:?}"),
    }
    assert!(ServerMsg::parse("not json").is_err());
}

fn to_value(m: &ClientMsg) -> Value {
    serde_json::from_str(&m.to_text()).unwrap()
}

#[test]
fn client_messages_have_the_apps_shapes() {
    assert_eq!(to_value(&ClientMsg::NativePlay { from: 48000, bpm: 120.0, num: 4, den: 4, count: None }), json!({"t": "nativePlay", "from": 48000, "bpm": 120.0, "num": 4, "den": 4}));
    assert_eq!(to_value(&ClientMsg::NativeStop), json!({"t": "nativeStop"}));
    assert_eq!(to_value(&ClientMsg::Panic), json!({"t": "panic"}));
    assert_eq!(to_value(&ClientMsg::NativeLoop { on: true, start: 0, end: 96000 }), json!({"t": "nativeLoop", "on": true, "start": 0, "end": 96000}));
    assert_eq!(to_value(&ClientMsg::NativeOn { project: "p".into(), buffer: None, exclusive: false, rate: None, device: None }), json!({"t": "nativeOn", "project": "p", "exclusive": false}));
    assert_eq!(to_value(&ClientMsg::NativeBuffer { frames: 128 }), json!({"t": "nativeBuffer", "frames": 128}));
    assert_eq!(to_value(&ClientMsg::NativeDevice { uid: "BuiltInSpeakerDevice".into() }), json!({"t": "nativeDevice", "uid": "BuiltInSpeakerDevice"}));
    assert_eq!(to_value(&ClientMsg::NativeLive { i: -1, what: 0, v: 0.5 }), json!({"t": "nativeLive", "i": -1, "what": 0, "v": 0.5}));
    assert_eq!(to_value(&ClientMsg::MediaAuth { key: "k".into() }), json!({"t": "mediaAuth", "key": "k"}));
    assert_eq!(
        to_value(&ClientMsg::SongOpen { req: 3, project: "p".into(), name: "N".into(), alt_of: None, dir: None }),
        json!({"t": "songOpen", "req": 3, "project": "p", "name": "N"})
    );
    assert_eq!(
        to_value(&ClientMsg::Set { track: "t".into(), key: "k".into(), i: Some(2), id: None, v: 0.5 }),
        json!({"t": "set", "track": "t", "key": "k", "i": 2, "v": 0.5})
    );
    let song = ClientMsg::NativeSong {
        snap: "AA==".into(),
        sources: vec![(0, "h".into())],
        links: [("t1".to_string(), 0u32)].into(),
        renders: vec![RenderSpec { key: "warp:x".into(), blob: "b".into(), map: vec![0.0, 0.0, 1.0, 1.0], mode: 0, transpose: 0.0, formants: false }],
    };
    assert_eq!(
        to_value(&song),
        json!({"t": "nativeSong", "snap": "AA==", "sources": [[0, "h"]], "links": {"t1": 0},
               "renders": [{"key": "warp:x", "blob": "b", "map": [0.0, 0.0, 1.0, 1.0], "mode": 0, "transpose": 0.0, "formants": false}]})
    );
    let chain = ClientMsg::Chain {
        track: "t1".into(),
        track_name: "T".into(),
        project: "p".into(),
        project_name: "P".into(),
        rate: 48000.0,
        slots: vec![ChainSlot { key: "a".into(), plugin: "X".into(), bypass: false, state: None, by: "me".into(), params: Default::default(), auto: json!({}), mods: Value::Null }],
    };
    let v = to_value(&chain);
    assert_eq!((v["t"].as_str(), v["trackName"].as_str(), v["projectName"].as_str()), (Some("chain"), Some("T"), Some("P")));
    assert_eq!(v["slots"][0]["state"], Value::Null);
}
