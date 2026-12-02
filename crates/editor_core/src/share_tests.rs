//! Share against a local server that answers as services/api and the media edge do, and crates/sync's in-process
//! relay. Nothing here reaches a real service.
use super::*;
use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use std::sync::Mutex;
use sync::fake::FakeRelay;
use sync::{ConnectRequest, Connection};

const P: &str = "11111111-1111-4111-8111-111111111111";
const NEW: &str = "22222222-2222-4222-8222-222222222222";

fn hash(c: char) -> String { std::iter::repeat_n(c, 64).collect() }

/// A project: Main, Drums (two clips, one deleted), a deleted track with a clip, a group with Bass in it; three files
/// in Project Audio (one nothing plays) and one deleted; automation for Bass and for the deleted track.
fn song(dir: &Path) -> (LoroDoc, HashMap<String, (PathBuf, u64)>, [String; 4]) {
    let doc = LoroDoc::new();
    doc.set_peer_id(7).unwrap();
    let tree = doc.get_tree("structure");
    let track = |parent: TreeParentId, kind: &str, name: &str| {
        let id = tree.create(parent).unwrap();
        let m = tree.get_meta(id).unwrap();
        m.insert("kind", kind).unwrap();
        m.insert("name", name).unwrap();
        id
    };
    let main = track(TreeParentId::Root, "master", "Master");
    doc.get_map("meta").insert("masterId", main.to_string()).unwrap();
    doc.get_map("meta").insert("name", "Night Drive").unwrap();
    let drums = track(TreeParentId::Root, "audio", "Drums");
    let old = track(TreeParentId::Root, "audio", "Old 12@34 idea");
    tree.get_meta(old).unwrap().insert("deleted", true).unwrap();
    let group = track(TreeParentId::Root, "audio", "Low");
    tree.get_meta(group).unwrap().insert("group", true).unwrap();
    let bass = track(TreeParentId::Node(group), "audio", "Bass");
    tree.get_meta(drums).unwrap().insert("out", group.to_string()).unwrap();

    let folder = dir.join("Audio Files");
    std::fs::create_dir_all(&folder).unwrap();
    let mut hashes = vec![];
    for (name, bytes) in [("kick.wav", &b"kick kick"[..]), ("bass.wav", b"bass"), ("spare.wav", b"spare take")] {
        std::fs::write(folder.join(name), bytes).unwrap();
        hashes.push(project::audio::sha256_hex(bytes));
    }
    let gone = hash('d');
    let files = doc.get_map("files");
    for (h, name) in hashes.iter().zip(["kick.wav", "bass.wav", "spare.wav"]) { files.insert(h, lv(&json!({ "name": name }))).unwrap(); }
    files.insert(&gone, lv(&json!({ "name": "gone.wav", "deleted": 1 }))).unwrap();

    let clips = doc.get_map("clips");
    let clip = |id: &str, t: TreeID, blob: &str, deleted: bool| {
        let m = clips.insert_container(id, LoroMap::new()).unwrap();
        m.insert("span", lv(&json!({ "t": t.to_string(), "s": 0, "n": 100, "o": 0 }))).unwrap();
        m.insert("blob", blob).unwrap();
        if deleted { m.insert("deleted", true).unwrap(); }
    };
    clip("c1", drums, &hashes[0], false);
    clip("c2", drums, &hashes[2], true);
    clip("c3", old, &hashes[2], false);
    clip("c4", bass, &hashes[1], false);
    doc.get_counter("dt:c1").increment(960.0).unwrap();
    doc.get_counter("dt:c3").increment(480.0).unwrap();
    let pts = doc.get_map("autoPts");
    pts.insert("p1", lv(&json!([format!("{bass}:vol"), 0, -6]))).unwrap();
    pts.insert("p2", lv(&json!([format!("{old}:vol"), 0, -3]))).unwrap();
    doc.get_text("notes").insert(0, "Louder kick").unwrap();
    doc.commit();
    let index = audio_index(&[folder]);
    (doc, index, [hashes[0].clone(), hashes[1].clone(), hashes[2].clone(), gone])
}

fn deep(d: &LoroDoc) -> Value { d.get_deep_value().to_json_value() }

#[test]
fn links_are_named_after_the_project() {
    assert_eq!(slug("Night Drive"), "night-drive");
    assert_eq!(slug("  Café & Crème  "), "cafe-and-creme");
    assert_eq!(slug("Cafe\u{301}"), "cafe");
    assert_eq!(slug("***"), "song");
    assert_eq!(slug(&"a".repeat(60)).len(), 48);
    let web = "https://studio.togeda.app";
    assert_eq!(project_link(web, "Night Drive", "AbCdEfGh12345678"), "https://studio.togeda.app/p/night-drive/AbCdEfGh12345678");
    let link = |code: Option<&str>, token: Option<&str>| LinkInfo { mode: "view".into(), token: token.map(String::from), code: code.map(String::from) };
    assert_eq!(link_url(web, P, "Night Drive", &link(Some("AbCdEfGh12345678"), Some("t"))).unwrap(), "https://studio.togeda.app/p/night-drive/AbCdEfGh12345678");
    assert_eq!(link_url(web, P, "Night Drive", &link(None, Some("tok"))).unwrap(), format!("{web}/p/{P}?link=tok"));
    assert_eq!(link_url(web, P, "Night Drive", &link(None, None)), None);
    assert_eq!(invite_url(web, P), format!("{web}/p/{P}"));
    assert_eq!(invite_email("  ben@example.com "), Ok("ben@example.com".into()));
    assert_eq!(invite_email("ben"), Err("Enter an email address.".into()));
    assert_eq!(
        invited_line("ben@example.com", "added"),
        "ben@example.com can open the project now. Send them this link:"
    );
    assert_eq!(
        invited_line("ben@example.com", "invited"),
        "Invited ben@example.com. They join when they sign in with that address. Send them this link:"
    );
}

#[test]
fn the_session_is_read_from_the_apps_state_and_never_printed() {
    let site = Site { api: String::new(), relay: String::new(), media: String::new(), web: "https://studio.togeda.app".into(), supabase: "https://abcdefgh.supabase.co".into(), supabase_key: "k".into(), dev_user: None };
    assert_eq!(site.session_key().as_deref(), Some("sb-abcdefgh-auth-token"));
    assert_eq!(site.landing(), "https://studio.togeda.app/signed-in");
    let kept = json!({ "access_token": "SECRET-ACCESS", "refresh_token": "SECRET-REFRESH", "expires_at": 2000, "user": { "email": "anna@example.com", "user_metadata": { "full_name": "Anna" } } }).to_string();
    let s = Session::parse(&kept).unwrap();
    assert_eq!(s.who(), "Anna (anna@example.com)");
    assert!(s.fresh(1000) && !s.fresh(1950));
    let printed = format!("{s:?}");
    assert!(!printed.contains("SECRET"), "{printed}");
    assert_eq!(Session::parse(r#"{"keychain":true}"#), None);
    assert_eq!(Session::parse(r#"{"access_token":"a"}"#), None);
}

#[test]
fn new_ids_are_uuids() {
    let (a, b) = (new_id(), new_id());
    assert!(is_uuid(&a) && is_uuid(&b) && a != b, "{a} {b}");
    assert_eq!(&a[14..15], "4");
    assert!(is_uuid(P) && !is_uuid("Night Drive") && !is_uuid(&P.replace('-', "x")));
}

#[test]
fn what_this_computer_knows() {
    let list = json!([{ "id": P, "name": "Night Drive", "at": 1, "locked": true }, { "id": NEW, "name": "Other", "at": 2 }]).to_string();
    assert!(is_locked(Some(&list), P) && !is_locked(Some(&list), NEW) && !is_locked(None, P));
    let left: Value = serde_json::from_str(&without_local(Some(&list), P).unwrap()).unwrap();
    assert_eq!(left, json!([{ "id": NEW, "name": "Other", "at": 2 }]));
    assert_eq!(without_local(Some(&list), "nope"), None);
    let shared = with_shared(None, P, NEW);
    assert_eq!(shared_as(Some(&shared), P).as_deref(), Some(NEW));
    assert_eq!(shared_as(Some(&with_shared(Some(&shared), "x", "y")), P).as_deref(), Some(NEW));
    assert_eq!(shared_as(None, P), None);
}

#[test]
fn a_review_only_mark_is_kept_and_cleared() {
    let marked = with_review_only(None, P);
    assert!(
        is_review_only(Some(&marked), P)
            && !is_review_only(Some(&marked), NEW)
            && !is_review_only(None, P)
    );
    let both = with_review_only(Some(&marked), NEW);
    assert!(is_review_only(Some(&both), P) && is_review_only(Some(&both), NEW));
    let left = without_review_only(Some(&both), P).unwrap();
    assert!(!is_review_only(Some(&left), P) && is_review_only(Some(&left), NEW));
    assert_eq!(without_review_only(Some(&left), P), None);
}

#[test]
fn projects_only_here_are_the_list_and_the_review_only_ones() {
    let list = json!([{ "id": P, "name": "Night Drive", "at": 1 }]).to_string();
    let review = with_review_only(None, NEW);
    let ids = local_ids(Some(&list), Some(&review));
    assert!(ids.contains(P) && ids.contains(NEW) && ids.len() == 2);
    assert!(local_ids(None, None).is_empty());
}

#[test]
fn the_plan_sends_what_plays_and_lists_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let (doc, index, [kick, bass, spare, gone]) = song(dir.path());
    let plan = plan(&doc, 2, &index).unwrap();
    // The deleted clip's and the deleted track's file isn't played; the deleted file isn't offered.
    let used: BTreeSet<&str> = plan.used.iter().map(|f| f.hash.as_str()).collect();
    assert_eq!(used, BTreeSet::from([kick.as_str(), bass.as_str()]));
    assert_eq!(plan.unused.iter().map(|f| (f.hash.as_str(), f.name.as_str(), f.size)).collect::<Vec<_>>(), vec![(spare.as_str(), "spare.wav", 10)]);
    assert!(!plan.all().iter().any(|f| f.hash == gone));
    assert!(plan.missing().is_empty());
    assert_eq!(plan.sends_line(&[]), "Sends 2 audio files, 1 MB.");
    assert_eq!(plan.not_sent_line(&[]).as_deref(), Some("Not sent: 1 unused file in Project Audio, 1 MB."));
    assert_eq!(plan.sends_line(&[spare.clone()]), "Sends 3 audio files, 1 MB.");
    assert_eq!(plan.not_sent_line(&[spare]), None);
    assert_eq!(plan.history_label(), "Include history (2 versions)");
    assert_eq!(SharePlan::file_label(&plan.unused[0]), "spare.wav · 1 MB");
    // A played file that isn't in Audio Files is known as missing, with no size.
    std::fs::remove_file(dir.path().join("Audio Files/bass.wav")).unwrap();
    let plan = super::plan(&doc, 0, &audio_index(&[dir.path().join("Audio Files")])).unwrap();
    assert_eq!(plan.missing().iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), vec!["bass.wav"]);
    assert_eq!(plan.history_label(), "Include history");
}

#[test]
fn tree_ids_are_swapped_only_where_they_stand_alone() {
    let ids = Ids::from([("12@34".to_string(), "0@99".to_string())]);
    let sw = |s: &str| tree_ids(s, |m| ids.get(m).cloned());
    assert_eq!(sw("12@34"), "0@99");
    assert_eq!(sw("12@34:vol"), "0@99:vol");
    assert_eq!(sw("a12@34 x12@34x 5@6 12@34"), "a12@34 x12@34x 5@6 0@99");
    assert_eq!(sw("mail me@12@34"), "mail me@0@99");
    assert!(dead_id("5@6:vol", &ids) && !dead_id("12@34:vol", &ids) && !dead_id("plain", &ids));
    // What a person typed is never rewritten.
    assert_eq!(swap_json(&json!({ "name": "12@34", "out": "12@34", "12@34": [{ "t": "12@34" }] }), &ids, None), json!({ "name": "12@34", "out": "0@99", "0@99": [{ "t": "0@99" }] }));
}

#[test]
fn the_clean_copy_is_the_project_as_it_is_now_with_no_history() {
    let dir = tempfile::tempdir().unwrap();
    let (doc, _, [kick, bass, spare, gone]) = song(dir.path());
    let played = played_audio(&clean_song(&doc, |_| true).unwrap().0);
    let (copy, ids) = clean_song(&doc, |h| played.contains(h)).unwrap();
    let v = deep(&copy);
    // Four tracks came (the deleted one didn't), in order, the group's child inside it, with new ids.
    assert_eq!(ids.len(), 4);
    let tree = copy.get_tree("structure");
    let name = |id: TreeID| field(&tree.get_meta(id).unwrap(), "name").unwrap().to_json_value();
    let roots = tree.roots();
    assert_eq!(roots.iter().map(|r| name(*r)).collect::<Vec<_>>(), vec![json!("Master"), json!("Drums"), json!("Low")]);
    assert_eq!(tree.children(roots[2]).unwrap().iter().map(|r| name(*r)).collect::<Vec<_>>(), vec![json!("Bass")]);
    // Everything that names a track names its copy.
    let src_tree = doc.get_tree("structure");
    let old_of = |n: &str| src_tree.roots().into_iter().chain(src_tree.roots().into_iter().flat_map(|r| src_tree.children(r).unwrap_or_default())).find(|id| field(&src_tree.get_meta(*id).unwrap(), "name").unwrap().to_json_value() == json!(n)).unwrap().to_string();
    let (drums, low, bass_t) = (&ids[&old_of("Drums")], &ids[&old_of("Low")], &ids[&old_of("Bass")]);
    assert_eq!(v["meta"]["masterId"], json!(ids[&old_of("Master")]));
    assert_eq!(field(&tree.get_meta(roots[1]).unwrap(), "out").unwrap().to_json_value(), json!(low));
    assert_eq!(v["clips"]["c1"]["span"]["t"], json!(drums));
    assert_eq!(v["clips"]["c4"]["span"]["t"], json!(bass_t));
    // Deleted clips, clips of deleted tracks, their Delete Time counters and automation stay behind.
    assert_eq!(v["clips"].as_object().unwrap().keys().collect::<Vec<_>>(), vec!["c1", "c4"]);
    assert_eq!(v["dt:c1"], json!(960.0));
    assert!(v.get("dt:c3").is_none());
    assert_eq!(v["autoPts"], json!({ "p1": [format!("{bass_t}:vol"), 0, -6] }));
    assert_eq!(v["notes"], json!("Louder kick"));
    assert_eq!(v["meta"]["name"], json!("Night Drive"));
    // Only the files it plays, unless ticked.
    assert_eq!(v["files"].as_object().unwrap().keys().cloned().collect::<BTreeSet<_>>(), BTreeSet::from([kick.clone(), bass.clone()]));
    let (kept, _) = clean_song(&doc, |h| played.contains(h) || h == spare).unwrap();
    assert!(deep(&kept)["files"].get(&spare).is_some() && deep(&kept)["files"].get(&gone).is_none());
    // No history in common: none of the project's peers wrote the copy.
    assert!(copy.oplog_vv().get(&7).is_none());
    assert!(copy.len_changes() < 5);
}

/// Built through the editor: the copy plays the same mix (a return with its send, a group, a mix group, markers, a
/// clip Delete Time moved) and leaves a deleted track's clips and lanes behind.
#[test]
fn the_clean_copy_plays_the_same_mix() {
    use project::edit::{auto::AutoPut, Editor, Env, NewClip};
    let doc = LoroDoc::new();
    doc.set_peer_id(3).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    let mut ed = Editor::new(doc, None, "anna", Env::fixed(1_700_000_000_000.0));
    let bar = 3840.0;
    let drums = ed.add_track("Drums", None, None);
    let bass = ed.add_track("Bass", None, None);
    let gone = ed.add_track("Scratch", None, None);
    let verb = ed.add_return("Verb").unwrap();
    ed.set_send(&drums, &verb, -6.0, false);
    let group = ed.group_tracks(&[drums.clone(), bass.clone()], "Rhythm", false).unwrap();
    ed.add_mix_group(&[drums.clone(), bass.clone()], "Band").unwrap();
    ed.add_clip(NewClip::audio(&drums, 8.0 * bar, &hash('a'), 48000.0, "Fill"), true);
    ed.add_clip(NewClip::audio(&bass, 0.0, &hash('b'), 48000.0, "Bass Line"), true);
    ed.add_clip(NewClip::audio(&gone, 0.0, &hash('d'), 48000.0, "Scratch Vox"), true);
    let put = |v: f64, tick: f64| AutoPut { id: None, tick, v, sub: None };
    ed.edit_auto(&gone, "vol", &[], &[put(-9.0, 0.0)]);
    ed.add_marker(4.0 * bar, "Chorus");
    ed.delete_track(&gone);
    ed.delete_time(2.0 * bar, 4.0 * bar);
    let (copy, ids) = clean_song(&ed.doc, |_| true).unwrap();
    let out = Editor::new(copy, None, "anna", Env::fixed(0.0));
    let s = out.song();
    let names: Vec<&str> = s.tracks.iter().filter(|t| t.kind == "audio").map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Rhythm", "Drums", "Bass"], "a deleted track stays behind");
    let t = |n: &str| s.tracks.iter().find(|t| t.name == n).unwrap();
    assert_eq!(t("Drums").id, ids[&drums]);
    assert_ne!(t("Drums").id, drums);
    assert_eq!(t("Drums").sends.keys().collect::<Vec<_>>(), vec![&ids[&verb]], "the send goes to the copy's return");
    assert_eq!(t("Drums").parent.as_ref(), Some(&ids[&group]), "still in its group");
    assert!(t("Drums").mix.is_some() && t("Drums").mix == t("Bass").mix, "one mix group");
    let at: Vec<(&str, f64)> = s.clips.iter().map(|c| (c.name.as_str(), c.span.s / bar)).collect();
    assert_eq!(at.len(), 2);
    assert!(at.contains(&("Fill", 6.0)), "Delete Time's move comes along: {at:?}");
    assert_eq!(s.markers.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Chorus"]);
    assert!(s.auto_lanes.is_empty(), "a deleted track's lane stays behind");
}

#[test]
fn the_copys_comments_are_the_sharers() {
    let c = LoroDoc::new();
    let m = c.get_map("comments").insert_container("k1", LoroMap::new()).unwrap();
    m.insert("author", "ben").unwrap();
    m.insert("body", "Too loud at 12@34").unwrap();
    m.insert("anchor", lv(&json!({ "track": "12@34" }))).unwrap();
    m.insert("resolved", lv(&json!({ "by": "ben", "at": 5 }))).unwrap();
    let r = m.insert_container("replies", LoroMap::new()).unwrap();
    r.insert("r1", lv(&json!({ "author": "anna", "body": "ok" }))).unwrap();
    r.insert("r2", lv(&json!({ "author": "ben", "body": "gone", "deleted": { "by": "ben" } }))).unwrap();
    m.insert_container("reactions", LoroMap::new()).unwrap().insert("👍|ben", 1).unwrap(); // likes were removed
    let d = c.get_map("comments").insert_container("k2", LoroMap::new()).unwrap();
    d.insert("author", "anna").unwrap();
    d.insert("deleted", lv(&json!({ "by": "anna" }))).unwrap();
    c.commit();
    let ids = HashMap::from([("12@34".to_string(), "0@99".to_string())]);
    let out = deep(&clean_comments(&c, &ids, "anna", |w| (w == "ben").then(|| "Ben".to_string())).unwrap());
    assert_eq!(out, json!({ "comments": { "k1": {
        "author": "anna", "orig": { "id": "ben", "name": "Ben" }, "body": "Too loud at 12@34", "anchor": { "track": "0@99" },
        "resolved": { "by": "anna", "at": 5 }, "replies": { "r1": { "author": "anna", "body": "ok", "deleted": null } } } } }));
}

#[test]
fn the_sharers_own_offline_comments_have_no_orig() {
    let c = LoroDoc::new();
    for (id, who) in [("k1", ""), ("k2", "gpui"), ("k3", "anna"), ("k4", "ben")] {
        let m = c.get_map("comments").insert_container(id, LoroMap::new()).unwrap();
        m.insert("author", who).unwrap();
        m.insert("body", "x").unwrap();
    }
    c.commit();
    let out = deep(&clean_comments(&c, &HashMap::new(), "anna", |_| None).unwrap());
    for id in ["k1", "k2", "k3"] { assert!(out["comments"][id].get("orig").is_none(), "{id}"); assert_eq!(out["comments"][id]["author"], "anna"); }
    assert_eq!(out["comments"]["k4"]["orig"]["id"], "ben");
}

// ---------- Put Online against a fake api, media edge and relay ----------

#[derive(Default)]
struct Srv {
    /// (method, path, JSON body or null)
    log: Mutex<Vec<(String, String, Value)>>,
    /// upload id -> bytes staged
    staged: Mutex<HashMap<String, Vec<u8>>>,
    /// POST /v1/projects answers 403 with this.
    refuse: Mutex<Option<String>>,
    /// A hash the server already has.
    have: Mutex<Option<String>>,
    /// A hash sent as a multipart upload.
    multipart: Mutex<Option<String>>,
    /// Plug-in settings kept per project: (project, hash) -> bytes.
    fx: Mutex<HashMap<(String, String), Vec<u8>>>,
    /// Hashes the server lists in `POST /v1/blobs/status`, with their state.
    status: Mutex<HashMap<String, String>>,
}

async fn handle(State(s): State<Arc<Srv>>, req: Request) -> Response {
    let (method, path) = (req.method().clone(), req.uri().path().to_string());
    let headers = req.headers().clone();
    let bytes = to_bytes(req.into_body(), 64 << 20).await.unwrap().to_vec();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    s.log.lock().unwrap().push((method.to_string(), path.clone(), body.clone()));
    let err = |code: u16, msg: &str| (StatusCode::from_u16(code).unwrap(), axum::Json(json!({ "error": msg }))).into_response();
    let ok = |v: Value| axum::Json(v).into_response();
    let token_ok = headers.get("x-upload-token").and_then(|v| v.to_str().ok()) == Some("tok");
    let part: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match (method, part.as_slice()) {
        // The media edge takes only the upload's token.
        (_, ["upload", ..]) if !token_ok => err(403, "that upload token isn't good"),
        (Method::PUT, ["upload", id]) => {
            if s.staged.lock().unwrap().insert(id.to_string(), bytes).is_some() { return err(409, "already staged"); }
            StatusCode::OK.into_response()
        }
        (Method::POST, ["upload", _, "mpu"]) => ok(json!({ "mpu": "m/1" })),
        (Method::PUT, ["upload", id, "mpu", "m%2F1", n]) => {
            s.staged.lock().unwrap().entry(id.to_string()).or_default().extend(bytes);
            ok(json!({ "etag": format!("e{n}") }))
        }
        (Method::POST, ["upload", _, "mpu", "m%2F1", "complete"]) => ok(json!({})),
        // The api takes the dev user (or a bearer token).
        _ if headers.get("x-dev-user").is_none() && headers.get("authorization").is_none() && !token_ok => err(401, "sign in"),
        (Method::GET, ["v1", "me"]) => ok(json!({ "id": "anna", "email": "anna@dev.local", "name": "Anna", "allowed": true, "admin": false })),
        (Method::POST, ["v1", "projects"]) => match s.refuse.lock().unwrap().clone() {
            Some(why) => err(403, &why),
            None => ok(json!({ "id": body["id"], "name": body["name"] })),
        },
        (Method::POST, ["v1", "blobs", "check"]) => {
            let (have, multi) = (s.have.lock().unwrap().clone(), s.multipart.lock().unwrap().clone());
            let files: serde_json::Map<String, Value> = body["files"].as_array().unwrap().iter().map(|f| {
                let h = f["hash"].as_str().unwrap().to_string();
                let a = if have.as_deref() == Some(&h) { json!({ "action": "have" }) } else {
                    json!({ "action": "upload", "upload": format!("up-{}", &h[..8]), "token": "tok", "size": f["size"], "multipart": multi.as_deref() == Some(&h), "partSize": 5 << 20 })
                };
                (h, a)
            }).collect();
            ok(json!({ "files": files }))
        }
        (Method::POST, ["v1", "blobs", _, "complete"]) => if token_ok { (StatusCode::ACCEPTED, axum::Json(json!({ "state": "verifying" }))).into_response() } else { err(403, "that upload token isn't good") },
        (Method::POST, ["v1", "blobs", "status"]) => {
            let st = s.status.lock().unwrap();
            let blobs: serde_json::Map<String, Value> = body["hashes"].as_array().unwrap().iter().filter_map(|h| { let h = h.as_str()?; st.get(h).map(|state| (h.to_string(), json!({ "state": state, "size": 4 }))) }).collect();
            ok(json!({ "blobs": blobs }))
        }
        (Method::PUT, ["v1", "projects", p, "fx-states", h]) => {
            if project::audio::sha256_hex(&bytes) != *h { return err(400, "hash mismatch"); }
            s.fx.lock().unwrap().insert((p.to_string(), h.to_string()), bytes);
            StatusCode::NO_CONTENT.into_response()
        }
        (Method::GET, ["v1", "projects", p, "fx-states", h]) => match s.fx.lock().unwrap().get(&(p.to_string(), h.to_string())) {
            Some(b) => b.clone().into_response(),
            None => err(404, "no such settings"),
        },
        (Method::POST, ["v1", "projects", _, "versions"]) => ok(json!({ "id": body["id"] })),
        (Method::POST, ["v1", "projects", _, "members"]) => ok(json!({ "status": if body["email"] == "ben@dev.local" { "added" } else { "invited" } })),
        (Method::PUT, ["v1", "projects", _, "link"]) => StatusCode::NO_CONTENT.into_response(),
        _ => err(404, "no such route"),
    }
}

/// The song's room and the comments' room of one project.
struct Rooms { song: FakeRelay, comments: FakeRelay }
#[async_trait::async_trait]
impl Transport for Rooms {
    async fn connect(&self, req: &ConnectRequest) -> sync::Result<Box<dyn Connection>> {
        if req.url.contains("doc=comments") { self.comments.connect(req).await } else { self.song.connect(req).await }
    }
}

async fn stack() -> (Net, Arc<Srv>, Arc<Rooms>) {
    let s = Arc::new(Srv::default());
    let app = axum::Router::new().fallback(handle).with_state(s.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let rooms = Arc::new(Rooms { song: FakeRelay::new(), comments: FakeRelay::new() });
    let creds = Credentials::dev("anna");
    let net = Net { api: Api::new(url.clone(), creds.clone()).without_backoff(), edge: Edge::new(url), relay: "ws://fake/v1".into(), origin: None, credentials: creds, transport: rooms.clone(), wait: Duration::from_secs(10) };
    (net, s, rooms)
}

fn opts(history: bool, keep: Vec<String>) -> PutOpts {
    let version = |id: &str, kind: &str, deleted| project::types::LocalVersion { id: id.into(), kind: kind.into(), name: Some("Mix 1".into()), at: 5.0, by: "anna".into(), vv: "00".into(), deleted, ed: None };
    PutOpts { project: P.into(), name: "Night Drive".into(), history, keep, versions: vec![version("v1", "named", false), version("v2", "auto", false), version("v3", "named", true)], new_id: NEW.into(), states: Default::default() }
}

fn calls(s: &Srv, method: &str, starts: &str) -> Vec<(String, Value)> {
    s.log.lock().unwrap().iter().filter(|(m, p, _)| m == method && p.starts_with(starts)).map(|(_, p, b)| (p.clone(), b.clone())).collect()
}

#[tokio::test]
async fn put_online_sends_a_clean_copy_with_the_audio_it_plays() {
    let dir = tempfile::tempdir().unwrap();
    let (doc, index, [kick, bass, spare, _]) = song(dir.path());
    let comments = LoroDoc::new();
    let c = comments.get_map("comments").insert_container("k1", LoroMap::new()).unwrap();
    c.insert("author", "ben").unwrap();
    c.insert("body", "Nice").unwrap();
    comments.commit();
    let (net, srv, rooms) = stack().await;
    let plan = plan(&doc, 1, &index).unwrap();
    let said = Mutex::new(vec![]);
    let before = doc.oplog_vv();
    let online = put_online(&net, &doc, Some(&comments), &plan, &opts(false, vec![]), |s| said.lock().unwrap().push(s)).await.unwrap();
    assert_eq!((online.id.as_str(), online.sent, online.left.len()), (NEW, 2, 0));
    assert!(online.copy.song.is_some() && online.copy.comments.is_some(), "a clean copy hands its docs back");
    assert_eq!(online.line(), "The project is online.");
    // The api made a new project under the copy's id, made by the client.
    assert_eq!(calls(&srv, "POST", "/v1/projects"), vec![("/v1/projects".to_string(), json!({ "name": "Night Drive", "id": NEW, "genesis": "client" }))]);
    // The relay has the copy: its tracks and live clips, none of the project's own history.
    let up = deep(&rooms.song.doc());
    assert_eq!(up["clips"].as_object().unwrap().len(), 2);
    assert_eq!(up["meta"]["name"], json!("Night Drive"));
    assert!(rooms.song.doc().oplog_vv().get(&7).is_none());
    assert!(
        rooms
            .song
            .requests()
            .iter()
            .all(|u| u.contains("project=22222222"))
    );
    // Its comments went up as the sharer's.
    assert_eq!(deep(&rooms.comments.doc())["comments"]["k1"]["author"], json!("anna"));
    assert_eq!(deep(&rooms.comments.doc())["comments"]["k1"]["orig"]["id"], json!("ben"));
    // Only the audio it plays was claimed for the new project, staged whole and completed with the upload's token.
    let claimed = &calls(&srv, "POST", "/v1/blobs/check")[0].1;
    assert_eq!(claimed["project"], json!(NEW));
    assert_eq!(claimed["files"].as_array().unwrap().iter().map(|f| f["hash"].as_str().unwrap().to_string()).collect::<BTreeSet<_>>(), BTreeSet::from([kick.clone(), bass.clone()]));
    let staged = srv.staged.lock().unwrap().clone();
    assert_eq!(staged.get(&format!("up-{}", &kick[..8])).map(Vec::as_slice), Some(&b"kick kick"[..]));
    assert_eq!(staged.get(&format!("up-{}", &bass[..8])).map(Vec::as_slice), Some(&b"bass"[..]));
    assert!(!staged.contains_key(&format!("up-{}", &spare[..8])));
    assert_eq!(calls(&srv, "POST", "/v1/blobs/").iter().filter(|(p, _)| p.ends_with("/complete")).count(), 2);
    assert!(calls(&srv, "POST", &format!("/v1/projects/{NEW}/versions")).is_empty());
    // Nothing of the project on this computer changed.
    assert_eq!(doc.oplog_vv(), before);
    assert_eq!(
        said.lock().unwrap().first().map(String::as_str),
        Some("Putting online…")
    );
    assert!(
        said.lock()
            .unwrap()
            .iter()
            .any(|s| s.starts_with("Sending audio: 1 of 2"))
    );
}

#[tokio::test]
async fn a_ticked_file_goes_too_and_one_the_server_has_is_not_sent_again() {
    let dir = tempfile::tempdir().unwrap();
    let (doc, index, [kick, _, spare, _]) = song(dir.path());
    let (net, srv, rooms) = stack().await;
    *srv.have.lock().unwrap() = Some(kick.clone());
    let plan = plan(&doc, 0, &index).unwrap();
    let online = put_online(&net, &doc, None, &plan, &opts(false, vec![spare.clone()]), |_| {}).await.unwrap();
    assert_eq!(online.sent, 3);
    let staged = srv.staged.lock().unwrap().clone();
    assert!(staged.contains_key(&format!("up-{}", &spare[..8])) && !staged.contains_key(&format!("up-{}", &kick[..8])));
    assert!(deep(&rooms.song.doc())["files"].get(&spare).is_some());
    assert_eq!(rooms.comments.joins(), 0);
}

#[tokio::test]
async fn include_history_puts_the_project_itself_online() {
    let dir = tempfile::tempdir().unwrap();
    let (doc, index, [_, bass, spare, _]) = song(dir.path());
    // A second writer's edits are in the file too (an agent, another Mac).
    let other = doc.fork();
    other.set_peer_id(8).unwrap();
    other.get_map("meta").insert("bpm", 98).unwrap();
    other.commit();
    doc.import(&other.export(loro::ExportMode::all_updates()).unwrap()).unwrap();
    std::fs::remove_file(dir.path().join("Audio Files/bass.wav")).unwrap();
    let index = { drop(index); audio_index(&[dir.path().join("Audio Files")]) };
    let (net, srv, rooms) = stack().await;
    *srv.multipart.lock().unwrap() = Some(spare.clone());
    let plan = plan(&doc, 1, &index).unwrap();
    let online = put_online(&net, &doc, None, &plan, &opts(true, vec![]), |_| {}).await.unwrap();
    // Its own id, its whole history (both writers'), every file of Project Audio that is here.
    assert_eq!((online.id.as_str(), online.sent, online.left.clone()), (P, 2, vec!["bass.wav".to_string()]));
    assert!(online.copy.song.is_none(), "with history the project itself went up");
    assert_eq!(online.line(), "The project is online. 1 audio file didn't go up: bass.wav.");
    assert_eq!(calls(&srv, "POST", "/v1/projects")[0].1, json!({ "name": "Night Drive", "id": P, "genesis": "client" }));
    assert_eq!(rooms.song.doc().oplog_vv(), doc.oplog_vv());
    assert_eq!(deep(&rooms.song.doc()), deep(&doc));
    let claimed = &calls(&srv, "POST", "/v1/blobs/check")[0].1;
    assert!(
        !claimed["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["hash"] == json!(bass))
    );
    // The multipart one went up in parts and was completed.
    assert_eq!(srv.staged.lock().unwrap().get(&format!("up-{}", &spare[..8])).map(Vec::as_slice), Some(&b"spare take"[..]));
    assert_eq!(calls(&srv, "POST", &format!("/upload/up-{}/mpu/m%2F1/complete", &spare[..8]))[0].1, json!({ "parts": [{ "part": 1, "etag": "e1" }] }));
    // The named version that isn't deleted went with it, as it was saved.
    assert_eq!(calls(&srv, "POST", &format!("/v1/projects/{P}/versions")), vec![(format!("/v1/projects/{P}/versions"), json!({ "name": "Mix 1", "id": "v1", "at": 5.0, "vv": "00" }))]);
}

#[tokio::test]
async fn the_waitlist_and_no_connection_say_so_and_send_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (doc, index, _) = song(dir.path());
    let (mut net, srv, rooms) = stack().await;
    let plan = plan(&doc, 0, &index).unwrap();
    *srv.refuse.lock().unwrap() = Some("waitlist".into());
    let e = put_online(&net, &doc, None, &plan, &opts(false, vec![]), |_| {}).await.unwrap_err();
    assert_eq!(e, PutError::Refused("waitlist".into()));
    assert_eq!(
        e.text(),
        "You're on the waitlist, so projects can't go online yet. This one stays on this computer, and you can keep working on it."
    );
    assert_eq!(rooms.song.joins(), 0);
    assert!(srv.staged.lock().unwrap().is_empty());
    // Nobody listening: offline.
    net.api = Api::new("http://127.0.0.1:9", Credentials::dev("anna")).without_backoff();
    let e = put_online(&net, &doc, None, &plan, &opts(true, vec![]), |_| {}).await.unwrap_err();
    assert_eq!(e, PutError::Offline);
    assert_eq!(
        e.text(),
        "There's no connection now. The project stays on this computer; try Share again when there is."
    );
    assert_eq!(
        PutError::Refused("id taken".into()).text(),
        "Togeda didn't take the project: id taken."
    );
}

#[tokio::test]
async fn invite_and_the_link_mode_reach_the_api() {
    let (net, srv, _) = stack().await;
    assert_eq!(net.api.invite(P, "ben@dev.local", "editor").await.unwrap(), "added");
    assert_eq!(net.api.invite(P, "cleo@dev.local", "commenter").await.unwrap(), "invited");
    net.api.set_link_mode(P, "view").await.unwrap();
    assert_eq!(calls(&srv, "POST", &format!("/v1/projects/{P}/members"))[1].1, json!({ "email": "cleo@dev.local", "role": "commenter" }));
    assert_eq!(calls(&srv, "PUT", &format!("/v1/projects/{P}/link"))[0].1, json!({ "mode": "view" }));
}

#[test]
fn rooms_carry_the_person_and_the_web_origin() {
    let site = Site { api: String::new(), relay: "wss://relay.example/v1".into(), media: String::new(), web: "https://studio.togeda.app".into(), supabase: String::new(), supabase_key: String::new(), dev_user: None };
    let song = room(&site, P, DocKind::Project, Credentials::dev("anna"), "Anna");
    assert_eq!((song.project.as_str(), song.relay_url.as_str(), song.origin.as_deref()), (P, "wss://relay.example/v1", Some("https://studio.togeda.app")));
    assert_eq!(song.presence, json!({ "user": "Anna" }));
    let notes = room(&site, P, DocKind::Comments, Credentials::dev("anna"), "Anna");
    assert!(notes.doc == DocKind::Comments && notes.presence == json!({}));
}

/// The window in its room: what earlier sessions on this Mac wrote goes up as the person's, and a collaborator's edit
/// comes into the window's doc.
#[tokio::test]
async fn a_window_in_its_room_sends_earlier_sessions_and_takes_others_edits() {
    let relay = FakeRelay::new();
    let doc = LoroDoc::new();
    doc.set_peer_id(7).unwrap(); // an earlier session of the window
    doc.get_map("meta").insert("name", "Night Drive").unwrap();
    doc.commit();
    doc.set_peer_id(8).unwrap(); // this one
    doc.get_map("meta").insert("bpm", 98).unwrap();
    doc.commit();
    let site = Site { api: String::new(), relay: "ws://fake/v1".into(), media: String::new(), web: "https://studio.togeda.app".into(), supabase: String::new(), supabase_key: String::new(), dev_user: None };
    let mut o = room(&site, P, DocKind::Project, Credentials::dev("anna"), "Anna");
    o.adopted_peers = own_peers(&doc);
    assert_eq!(o.adopted_peers, vec![7]);
    let window = RelayClient::spawn(doc.clone(), o, Arc::new(relay.clone()));
    window.flush(Duration::from_secs(5)).await.unwrap();
    assert_eq!(deep(&relay.doc())["meta"], json!({ "name": "Night Drive", "bpm": 98 }));

    // Ben, in the browser, renames the project.
    let ben_doc = LoroDoc::new();
    let ben = RelayClient::spawn(ben_doc.clone(), RelayOptions::new(P, "ws://fake/v1", Credentials::dev("ben")), Arc::new(relay.clone()));
    tokio::time::timeout(Duration::from_secs(5), async { while deep(&ben_doc)["meta"]["bpm"] != json!(98) { tokio::time::sleep(Duration::from_millis(20)).await; } }).await.unwrap();
    ben_doc.get_map("meta").insert("name", "Night Drive II").unwrap();
    ben_doc.commit();
    ben.flush(Duration::from_secs(5)).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async { while deep(&doc)["meta"]["name"] != json!("Night Drive II") { tokio::time::sleep(Duration::from_millis(20)).await; } }).await.unwrap();
}

// ---------- an online project's audio and plug-in settings (media_sync) ----------

/// A project with Drums holding one insert whose settings are `bytes` (kept by hash, as the page does).
fn song_with_insert(bytes: &[u8]) -> (project::Song, String) {
    let dir = tempfile::tempdir().unwrap();
    let (doc, _, _) = song(dir.path());
    let hash = project::audio::sha256_hex(bytes);
    let drums = doc.get_tree("structure").roots().into_iter().find(|t| doc.get_tree("structure").get_meta(*t).ok().and_then(|m| m.get("name")).is_some_and(|n| n.into_value().ok().and_then(|v| v.into_string().ok()).is_some_and(|n| *n == *"Drums"))).unwrap();
    let fx = doc.get_tree("structure").get_meta(drums).unwrap().insert_container("fx:k1", LoroMap::new()).unwrap();
    fx.insert("plugin", "AU:omni").unwrap();
    fx.insert("sh", hash.as_str()).unwrap();
    doc.commit();
    let mut ed = project::edit::Editor::new(doc, None, "anna", project::edit::Env::real());
    (ed.song().as_ref().clone(), hash)
}

#[test]
fn settings_the_inserts_use_are_listed_by_what_this_mac_holds_and_the_window_sent() {
    let (song, hash) = song_with_insert(b"omni state");
    let mut have = std::collections::BTreeMap::new();
    assert_eq!(crate::media_sync::used_states(&song), vec![hash.clone()]);
    assert_eq!(crate::media_sync::missing_states(&song, &have), vec![hash.clone()], "a remote edit's settings come down");
    assert!(crate::media_sync::unsent_states(&song, &have, &Default::default()).is_empty());
    have.insert(hash.clone(), b"omni state".to_vec());
    assert!(crate::media_sync::missing_states(&song, &have).is_empty());
    assert_eq!(crate::media_sync::unsent_states(&song, &have, &Default::default()), vec![hash.clone()]);
    assert!(crate::media_sync::unsent_states(&song, &have, &HashSet::from([hash])).is_empty());
}

#[tokio::test]
async fn audio_added_after_going_online_is_claimed_and_sent_once() {
    let dir = tempfile::tempdir().unwrap();
    let (_, index, [kick, bass, _, _]) = song(dir.path());
    let (net, srv, _rooms) = stack().await;
    // The server knows kick (ready); bass is new.
    srv.status.lock().unwrap().insert(kick.clone(), "ready".into());
    let used = vec![kick.clone(), bass.clone()];
    let status = net.api.blob_status(P, &used).await.unwrap();
    let need = crate::media_sync::to_upload(&used, &status);
    assert_eq!(need, vec![bass.clone()]);
    let up = crate::media_sync::upload_files(&net, P, &need, &index).await;
    assert_eq!(up.done, vec![bass.clone()]);
    assert!(up.left.is_empty());
    let claimed = &calls(&srv, "POST", "/v1/blobs/check")[0].1;
    assert_eq!((claimed["project"].clone(), claimed["files"].as_array().unwrap().len()), (json!(P), 1));
    assert_eq!(srv.staged.lock().unwrap().get(&format!("up-{}", &bass[..8])).map(Vec::as_slice), Some(&b"bass"[..]));
    assert_eq!(calls(&srv, "POST", &format!("/v1/blobs/{bass}/complete")).len(), 1);
    // A file that isn't in Audio Files is left, nothing is claimed for it.
    let gone = hash('e');
    let up = crate::media_sync::upload_files(&net, P, std::slice::from_ref(&gone), &index).await;
    assert_eq!((up.done.len(), up.left), (0, vec![gone]));
    assert_eq!(calls(&srv, "POST", "/v1/blobs/check").len(), 1);
}

#[tokio::test]
async fn settings_go_up_and_come_down_by_their_hash() {
    let (net, srv, _rooms) = stack().await;
    let h = project::audio::sha256_hex(b"omni state");
    let sent = crate::media_sync::put_states(&net, P, vec![(h.clone(), b"omni state".to_vec()), (hash('f'), b"not that hash".to_vec())]).await;
    assert_eq!(sent, vec![h.clone()], "bytes that don't match their hash are refused by the server");
    assert_eq!(calls(&srv, "PUT", &format!("/v1/projects/{P}/fx-states/")).len(), 2);
    let got = crate::media_sync::fetch_states(&net, P, &[h.clone(), hash('9')]).await;
    assert_eq!(got, vec![(h, b"omni state".to_vec())]);
}

#[tokio::test]
async fn put_online_sends_the_settings_its_inserts_use() {
    let dir = tempfile::tempdir().unwrap();
    let (doc, index, _) = song(dir.path());
    let (h, h2) = (project::audio::sha256_hex(b"omni state"), project::audio::sha256_hex(b"unused"));
    doc.get_map("meta").insert("insertSettings", h.as_str()).unwrap(); // the doc names it
    doc.commit();
    let (net, srv, _rooms) = stack().await;
    let plan = plan(&doc, 0, &index).unwrap();
    let mut o = opts(true, vec![]);
    o.states = [(h.clone(), b"omni state".to_vec()), (h2, b"unused".to_vec())].into();
    put_online(&net, &doc, None, &plan, &o, |_| {}).await.unwrap();
    let puts = calls(&srv, "PUT", &format!("/v1/projects/{P}/fx-states/"));
    assert_eq!(puts.iter().map(|(p, _)| p.rsplit('/').next().unwrap().to_string()).collect::<Vec<_>>(), vec![h.clone()]);
    assert_eq!(srv.fx.lock().unwrap().get(&(P.to_string(), h)).map(Vec::as_slice), Some(&b"omni state"[..]));
}

#[test]
fn kv_peers_reads_the_old_windows_peer_lists() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().join("Docs/proj-1");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("kv.json"), r#"{"peers":["7","9"],"retired":["3"],"adopted":["9","12"],"meta:7":{"ackedOwn":4}}"#).unwrap();
    assert_eq!(kv_peers(dir.path(), "proj-1"), vec![7, 9, 3, 12]);
    assert!(kv_peers(dir.path(), "proj-2").is_empty());
    assert!(kv_peers(dir.path(), "../x").is_empty());
}

/// CD-55: a collaborator's ops in the doc are not adopted as the person's. Ben's peer owns its edits on the relay;
/// Anna's doc holds them (a file merge), and her client sends only her own peers (the recorded ones).
#[tokio::test]
async fn a_window_adopts_only_its_own_recorded_peers_not_a_collaborators() {
    let relay = FakeRelay::new();
    let site = Site { api: String::new(), relay: "ws://fake/v1".into(), media: String::new(), web: "https://studio.togeda.app".into(), supabase: String::new(), supabase_key: String::new(), dev_user: None };
    let ben_doc = LoroDoc::new();
    ben_doc.set_peer_id(50).unwrap();
    ben_doc.get_map("meta").insert("name", "Night Drive").unwrap();
    ben_doc.commit();
    let ben = RelayClient::spawn(ben_doc.clone(), RelayOptions::new(P, "ws://fake/v1", Credentials::dev("ben")), Arc::new(relay.clone()));
    ben.flush(Duration::from_secs(5)).await.unwrap();

    let doc = LoroDoc::new();
    doc.set_peer_id(7).unwrap(); // an earlier session of Anna's, recorded
    doc.get_map("meta").insert("bpm", 98).unwrap();
    doc.commit();
    doc.import(&ben_doc.export(loro::ExportMode::all_updates()).unwrap()).unwrap(); // Ben's edits, from a file
    doc.set_peer_id(8).unwrap(); // this session
    doc.get_map("meta").insert("swing", 10).unwrap();
    doc.commit();
    let data = tempfile::tempdir().unwrap();
    record_own_peer(data.path(), P, 7).unwrap();
    record_own_peer(data.path(), P, 8).unwrap();
    assert_eq!(own_peers(&doc).len(), 2, "every peer but this one: Ben's too");
    let mut o = room(&site, P, DocKind::Project, Credentials::dev("anna"), "Anna");
    o.adopted_peers = own_peers_in(&doc, data.path(), P);
    assert_eq!(o.adopted_peers, vec![7]);
    let anna = RelayClient::spawn(doc.clone(), o, Arc::new(relay.clone()));
    anna.flush(Duration::from_secs(5)).await.unwrap();
    assert_eq!(anna.status().problem, None);
    assert_eq!(deep(&relay.doc())["meta"]["bpm"], json!(98));
}

#[test]
fn recording_a_peer_keeps_the_other_keys_and_adds_it_once() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().join("Docs/proj-1");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("kv.json"), r#"{"peers":["7"],"meta:7":{"ackedOwn":4}}"#).unwrap();
    record_own_peer(dir.path(), "proj-1", 9).unwrap();
    record_own_peer(dir.path(), "proj-1", 9).unwrap();
    record_own_peer(dir.path(), "proj-1", 7).unwrap();
    let v: Value = serde_json::from_slice(&std::fs::read(d.join("kv.json")).unwrap()).unwrap();
    assert_eq!(v["peers"], json!(["7", "9"]));
    assert_eq!(v["meta:7"], json!({ "ackedOwn": 4 }));
    // A project with no file yet gets one; an unsafe name writes nothing.
    record_own_peer(dir.path(), "proj-2", 5).unwrap();
    assert_eq!(own_peer_set(dir.path(), "proj-2"), HashSet::from([5]));
    record_own_peer(dir.path(), "../x", 5).unwrap();
    assert!(!dir.path().join("x").exists());
}

#[tokio::test]
async fn history_put_online_claims_the_comments_for_the_sharer() {
    let dir = tempfile::tempdir().unwrap();
    let (doc, index, _) = song(dir.path());
    let comments = LoroDoc::new();
    for (id, who) in [("k1", ""), ("k2", "gpui")] {
        let m = comments.get_map("comments").insert_container(id, LoroMap::new()).unwrap();
        m.insert("author", who).unwrap();
        m.insert("body", "x").unwrap();
    }
    comments.commit();
    let (net, _srv, rooms) = stack().await;
    let plan = plan(&doc, 1, &index).unwrap();
    put_online(&net, &doc, Some(&comments), &plan, &opts(true, vec![]), |_| {}).await.unwrap();
    let up = deep(&rooms.comments.doc());
    assert_eq!((up["comments"]["k1"]["author"].as_str(), up["comments"]["k2"]["author"].as_str()), (Some("anna"), Some("anna")));
}

#[tokio::test]
async fn history_put_online_says_when_the_relay_turns_comments_down() {
    let dir = tempfile::tempdir().unwrap();
    let (doc, index, _) = song(dir.path());
    let comments = LoroDoc::new();
    let m = comments.get_map("comments").insert_container("k1", LoroMap::new()).unwrap();
    m.insert("author", "ben").unwrap(); // someone else's: the relay takes it only from Ben
    comments.commit();
    let (net, _srv, _rooms) = stack().await;
    let plan = plan(&doc, 1, &index).unwrap();
    let e = put_online(&net, &doc, Some(&comments), &plan, &opts(true, vec![]), |_| {}).await.unwrap_err();
    assert!(matches!(e, PutError::Refused(_)), "{e:?}");
}
