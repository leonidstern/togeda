//! The page's checks on collaborators' values, one for one (web/src/arrange/peer.ts).
use crate::schema::*;
use serde_json::Value;
use std::sync::LazyLock;

pub struct Peer {
    pub span: S, pub fades: S, pub frames: S, pub lane: S, pub comp: S, pub send: S, pub warp: S, pub gain_pts: S,
    pub auto_pt: S, pub auto_wr: S, pub auto_meta: S, pub marker: S, pub file: S, pub folder: S,
    pub video: S, pub video_rate: S, pub start_tc: S, pub video_cuts: S, pub video_copy: S, pub video_versions: S,
    pub video_guide: S, pub video_pops: S, pub param_info: S, pub range: S, pub preset_body: S, pub preset_ref: S,
    pub surf_was: S, pub sound_offers: S, pub pad_on: S, pub legacy_fx: S, pub proc_: S, pub str_: S, pub sha256: S,
    pub knobs: S, pub keys: S, pub num: S, pub unit: S, pub pan: S, pub bpm: S, pub rate: S, pub sig: S,
    pub tempo_pt: S, pub sig_change: S, pub time_anchor: S, pub thread: S, pub reply: S,
    pub mention_list: S, pub int: S, pub boolean: S,
}

fn shape() -> S { S::Union(vec![S::Enum(&["lin", "eqp"]), num_r(Some(-1.0), Some(1.0))]) }
fn finite() -> S { num() }
fn ge0() -> S { num_r(Some(0.0), None) }

pub static PEER: LazyLock<Peer> = LazyLock::new(build);

fn build() -> Peer {
    let sha = || str_re(is_sha);
    let video = || S::Obj(vec![
        ("id", str_()), ("name", str_max(255)), ("size", ge0()), ("dur", num_r(Some(0.0), Some(86400.0))),
        ("w", int_r(Some(0.0), None)), ("h", int_r(Some(0.0), None)),
        ("tc", S::Num { gte: Some(0.0), gt: None, lte: None, lt: Some(86400.0 * 60.0), int: true }),
        ("by", str_()),
        ("code", catch(opt(S::Enum(&["svg", "html", "cut"])), None)),
        ("src", catch(opt(S::Str { max: Some(2000), re: Some(|s| s.starts_with("https://")) }), None)),
    ]);
    let video_copy = || S::Obj(vec![
        ("id", str_()), ("hash", sha()), ("size", S::Num { gte: None, gt: Some(0.0), lte: Some(2e9), lt: None, int: false }),
        ("w", S::Num { gte: None, gt: Some(0.0), lte: Some(4096.0), lt: None, int: true }),
        ("h", S::Num { gte: None, gt: Some(0.0), lte: Some(4096.0), lt: None, int: true }), ("by", str_()),
    ]);
    let param_info = || arr(S::Obj(vec![("id", str_()), ("name", str_()), ("unit", str_()), ("text", str_()),
        ("steps", opt(int_r(Some(2.0), Some((1 << 20) as f64))))]), usize::MAX);
    let unit = || num_r(Some(0.0), Some(1.0));
    let preset_slot = || S::Obj(vec![
        ("plugin", str_()), ("name", str_()), ("vendor", str_()), ("format", str_()), ("bypass", S::Bool),
        ("sh", nullable(sha())), ("params", rec(unit())), ("info", nullable(param_info())),
        ("look", S::Obj(vec![("kind", nullable(str_())), ("knobs", nullable(arr(str_(), 16)))])),
    ]);
    let preset_macro = || S::Obj(vec![
        ("v", unit()), ("name", nullable(str_())),
        ("maps", arr(S::Obj(vec![("slot", int_r(Some(0.0), None)), ("param", str_()), ("min", unit()), ("max", unit())]), 512)),
    ]);
    let preset_body = || S::Obj(vec![
        ("v", S::Lit(vec![Value::from(1)])),
        ("slots", arr_min(preset_slot(), 1, 64)),
        ("rack", nullable(S::Obj(vec![("name", str_()), ("bypass", S::Bool), ("showMacros", S::Bool), ("macros", arr(preset_macro(), 8))]))),
    ]);
    let sound_offer = || S::Obj(vec![
        ("id", str_max(64)), ("name", str_max(120)), ("by", str_max(120)), ("at", finite()),
        ("why", opt(str_max(300))), ("credit", opt(str_max(300))),
        ("st", opt(str_())), ("sh", opt(sha())), ("p", opt(rec(unit()))),
        ("pad", opt(int_r(Some(0.0), Some(127.0)))),
        ("b", opt(sha())), ("o", opt(ge0())),
        ("wb", opt(nullable(num_r(Some(20.0), Some(999.0))))), ("ch", opt(nullable(int_r(Some(0.0), None)))),
        ("wm", opt(arr(S::Obj(vec![("f", ge0()), ("b", finite())]), 1000))),
        ("db", opt(num_r(Some(-60.0), Some(60.0)))),
        ("bars", opt(S::Tuple(vec![finite(), finite()]))),
    ]);
    let proc_step = || S::Obj(vec![
        ("b", str_()), ("at", ge0()), ("n", num_gt(0.0)),
        ("p", S::Obj(vec![("id", str_()), ("name", str_()), ("vendor", str_()), ("format", str_())])),
        ("sh", nullable(str_())), ("st", nullable(str_())), ("v", rec(num())), ("by", str_()), ("t", num()),
    ]);
    // Comments (collab.ts): a place, and what is in it.
    let piece_name = || str_max(200);
    let piece = || catch(opt(S::Disc("k", vec![
        ("notes", S::Obj(vec![("ids", arr_min(str_max(40), 1, 2000))])),
        ("track", S::Obj(vec![])),
        ("fx", S::Obj(vec![("slot", piece_name()), ("name", piece_name())])),
        ("lane", S::Obj(vec![("target", piece_name()), ("name", piece_name())])),
        ("slot", S::Obj(vec![("track", piece_name()), ("scene", piece_name()), ("name", piece_name())])),
        ("scene", S::Obj(vec![("scene", piece_name()), ("name", piece_name())])),
        ("spot", S::Obj(vec![("x", unit()), ("y", unit()), ("w", unit()), ("h", unit())])),
    ])), None);
    let anchor = || S::Disc("k", vec![
        ("clip", S::Obj(vec![("clip", str_()), ("dt", finite()), ("dl", opt(nullable(finite()))), ("piece", piece())])),
        ("time", S::Obj(vec![("s", ge0()), ("e", nullable(finite())), ("track", nullable(str_())), ("piece", piece())])),
        ("song", S::Obj(vec![("piece", piece())])),
    ]);
    let mentions = || opt(arr(str_(), usize::MAX));
    let voice = || catch(nullable(opt(S::Obj(vec![
        ("h", sha()), ("s", S::Num { gte: None, gt: Some(0.0), lte: Some(61.0), lt: None, int: false }),
        ("t", str_re(|s| matches!(s, "audio/webm" | "audio/ogg" | "audio/mp4"))),
        ("w", str_re(|s| (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()))),
    ]))), Some(Value::Null));
    let orig = || catch(opt(S::Obj(vec![("id", str_()), ("name", nullable(str_()))])), None);
    let choices = || catch(opt(arr(S::Obj(vec![("label", str_max(200)), ("hint", opt(str_max(200)))]), 6)), None);
    let images = || catch(opt(arr(str_re(crate::chat_images::name_ok), crate::chat_images::MAX)), None);
    let reply = || S::Obj(vec![
        ("author", str_()), ("at", finite()), ("body", str_()), ("mentions", mentions()), ("voice", voice()), ("orig", orig()),
        ("deleted", opt(S::Any)), ("choices", choices()), ("recommend", catch(opt(int()), None)),
        ("images", images()),
    ]);
    let thread = S::Obj(vec![
        ("author", str_()), ("at", finite()), ("body", str_()), ("anchor", anchor()), ("mentions", mentions()),
        ("voice", voice()), ("orig", orig()),
        ("reactions", opt(rec(nullable(str_())))),
        ("resolved", nullable(opt(S::Obj(vec![("by", str_()), ("at", finite())])))),
        ("editedAt", nullable(opt(finite()))), ("deleted", opt(S::Any)),
        ("replies", opt(rec(S::Any))),
        ("progress", catch(nullable(opt(S::Obj(vec![("by", str_()), ("text", str_max(300)), ("at", finite())]))), Some(Value::Null))),
        ("suggest", catch(opt(S::Bool), None)),
        ("heard", catch(opt(arr(S::Obj(vec![("peer", str_max(40)), ("counter", int())]), 64)), None)),
        ("images", images()),
    ]);
    Peer {
        span: S::Obj(vec![("t", str_()), ("s", finite()), ("o", ge0()), ("n", num_gt(0.0))]),
        fades: S::Tuple(vec![ge0(), ge0(), shape(), shape()]),
        frames: ge0(),
        lane: S::Obj(vec![("name", str_()), ("by", str_()), ("src", str_()), ("n", finite())]),
        comp: S::Obj(vec![("s", finite()), ("e", finite()), ("lane", str_()), ("at", finite())]),
        send: S::Tuple(vec![finite(), opt(S::Any)]),
        warp: S::Tuple(vec![S::Bool, str_(), num_r(Some(-48.0), Some(48.0)), S::Bool]),
        gain_pts: arr(S::Tuple(vec![ge0(), num_r(Some(-96.0), Some(48.0))]), 1000),
        auto_pt: S::Tuple(vec![str_(), int(), finite(), opt(int_r(Some(0.0), Some(3.0)))]),
        auto_wr: S::Tuple(vec![str_(), finite(), finite(), arr(str_(), usize::MAX)]),
        auto_meta: S::Obj(vec![("read", opt(S::Bool))]),
        marker: S::Obj(vec![("tick", finite()), ("name", str_()), ("lock", opt(S::Bool)), ("color", opt(num())), ("about", opt(str_())), ("noAgent", opt(S::Bool))]),
        file: S::Obj(vec![
            ("name", str_()), ("frames", ge0()), ("folder", nullable(str_())), ("by", str_()), ("at", num()),
            ("deleted", opt(S::Bool)), ("stamp", opt(num_r(Some(0.0), Some(86400.0 * 2.0)))),
        ]),
        folder: S::Obj(vec![("name", str_()), ("pos", num())]),
        video: video(),
        video_rate: S::Tuple(vec![num_r(Some(10.0), Some(120.0)), S::Bool]),
        start_tc: S::Tuple(vec![num_r(Some(0.0), Some(120.0 * 86400.0)), num_r(Some(10.0), Some(120.0)), S::Bool]),
        video_cuts: S::Obj(vec![("id", str_()), ("at", arr(ge0(), 5000))]),
        video_copy: video_copy(),
        video_versions: arr(S::Obj(vec![("v", video()), ("cuts", nullable(arr(ge0(), 5000))), ("copy", nullable(video_copy()))]), 50),
        video_guide: S::Obj(vec![("id", str_()), ("track", str_())]),
        video_pops: S::Obj(vec![("track", str_())]),
        param_info: param_info(),
        range: S::Tuple(vec![unit(), unit()]),
        preset_body: preset_body(),
        preset_ref: S::Obj(vec![
            ("id", nullable(str_())), ("name", str_()), ("by", str_()), ("factory", opt(S::Bool)), ("base", nullable(preset_body())), ("folder", opt(str_())),
        ]),
        surf_was: S::Obj(vec![("sh", nullable(sha())), ("st", nullable(str_())), ("p", rec(unit())), ("name", nullable(str_()))]),
        sound_offers: arr(sound_offer(), 9),
        pad_on: rec(str_()),
        legacy_fx: arr(S::Obj(vec![
            ("key", str_()), ("plugin", str_()), ("name", str_()), ("vendor", str_()), ("format", str_()),
            ("bypass", S::Bool), ("state", nullable(str_())), ("by", str_()),
        ]), usize::MAX),
        proc_: S::Obj(vec![
            ("ob", str_()), ("ch", opt(nullable(int_r(Some(0.0), None)))), ("on", int_r(Some(0.0), None)), ("steps", arr(proc_step(), 32)),
        ]),
        str_: str_(),
        sha256: sha(),
        knobs: arr(str_(), 16),
        keys: arr(int_r(Some(0.0), Some(127.0)), 128),
        num: num(),
        unit: unit(),
        pan: num_r(Some(-1.0), Some(1.0)),
        bpm: num_r(Some(20.0), Some(999.0)),
        rate: num_r(Some(8000.0), Some(384_000.0)),
        sig: S::Tuple(vec![int_r(Some(1.0), Some(32.0)), lits(&[1, 2, 4, 8, 16, 32])]),
        tempo_pt: S::Tuple(vec![S::Num { gte: None, gt: Some(0.0), lte: Some(2f64.powi(40)), lt: None, int: false }, num_r(Some(20.0), Some(999.0)), opt(int_r(Some(0.0), Some(1.0)))]),
        sig_change: S::Tuple(vec![int_r(Some(1.0), Some(1_000_000.0)), int_r(Some(1.0), Some(32.0)), lits(&[1, 2, 4, 8, 16, 32])]),
        time_anchor: S::Tuple(vec![num(), ge0(), str_max(16)]),
        thread,
        reply: reply(),
        mention_list: arr(str_(), usize::MAX),
        int: int(),
        boolean: S::Bool,
    }
}
