//! Send for Review against a local server that answers as services/api and the media edge do. Nothing here reaches a
//! real service.
use super::*;
use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use std::sync::{Arc, Mutex};
use sync::{Api, Credentials, Edge};

const P: &str = "11111111-1111-4111-8111-111111111111";

/// A 32-bit float stereo WAV with a `bext`-like chunk before its data (as the app writes them).
fn wav(path: &Path, frames: usize, rate: u32, at: impl Fn(usize) -> f32) {
    let mut b = vec![];
    let data = (frames * 8) as u32;
    b.extend(b"RIFF"); b.extend((4 + 8 + 16 + 8 + 4 + 8 + data).to_le_bytes()); b.extend(b"WAVE");
    b.extend(b"fmt "); b.extend(16u32.to_le_bytes());
    b.extend(3u16.to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(rate.to_le_bytes());
    b.extend((rate * 8).to_le_bytes()); b.extend(8u16.to_le_bytes()); b.extend(32u16.to_le_bytes());
    b.extend(b"bext"); b.extend(4u32.to_le_bytes()); b.extend([0u8; 4]);
    b.extend(b"data"); b.extend(data.to_le_bytes());
    for i in 0..frames { let v = at(i); b.extend(v.to_le_bytes()); b.extend((v * 0.5).to_le_bytes()); }
    std::fs::write(path, b).unwrap();
}

fn song() -> std::rc::Rc<Song> {
    let dir = tempfile::tempdir().unwrap();
    let file = crate::fixture::make_project(dir.path(), "Night Drive").unwrap().togeda;
    crate::edit::EditDoc::open(&file, "t").unwrap().song()
}

#[test]
fn the_default_name_sends_no_label() {
    assert_eq!(default_name("Night Drive", 3), "Night Drive v3");
    assert_eq!(label_for("Night Drive v3", "Night Drive", 3), "");
    assert_eq!(label_for("  Final Mix ", "Night Drive", 3), "Final Mix");
    assert_eq!(label_for(&"x".repeat(300), "Night Drive", 3).chars().count(), LABEL_MAX);
}

#[test]
fn people_are_addresses_and_one_link() {
    let p = people("ben@example.com, Anna Lee <anna@example.com>;\nBEN@example.com", false).unwrap();
    assert_eq!(p, vec![Person { name: "ben".into(), email: "ben@example.com".into() }, Person { name: "Anna Lee".into(), email: "anna@example.com".into() }]);
    let p = people("", true).unwrap();
    assert_eq!(p, vec![Person { name: "Link".into(), email: String::new() }]);
    assert_eq!(people("", false), Err("Add an email address, or make a link.".into()));
    assert!(people("ben", false).unwrap_err().contains("isn't an email address"));
    assert!(people("a@", false).is_err());
    let many: String = (0..51).map(|i| format!("p{i}@x.com,")).collect();
    assert!(people(&many, false).unwrap_err().contains("50"));
}

#[test]
fn links_name_the_project_and_the_version() {
    let web = "https://studio.togeda.app";
    assert_eq!(review_url(web, "Night Drive", 3, Some("AbCdEfGh12345678"), "tok"), "https://studio.togeda.app/r/night-drive-v3/AbCdEfGh12345678");
    assert_eq!(review_url(web, "Night Drive", 3, None, "tok"), "https://studio.togeda.app/r/tok");
}

#[test]
fn the_wav_gives_levels_length_and_the_sync_piece() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("mix.wav");
    // A second of silence, then a loud sine: the sync piece sits around where the sound starts.
    wav(&f, 48000 * 3, 48000, |i| if i < 48000 { 0.0 } else { 0.5 * ((i as f32) * 0.05).sin() });
    let w = analyze_wav(&f).unwrap();
    assert_eq!(w.duration, 3.0);
    assert_eq!(w.peaks.len(), 563);
    assert_eq!(w.peaks[0], 0);
    assert!(w.peaks[562] > 100 && w.peaks[562] <= 128, "{}", w.peaks[562]);
    let (at, data) = w.sync.unwrap();
    assert!((48000 - 8192 / 4 - 1024..=48000).contains(&at), "{at}");
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).unwrap();
    assert_eq!(bytes.len(), SYNC_FRAMES);
    assert!(bytes.iter().any(|b| *b == 127 || (*b as i8) == 127));
    // Short mixes have levels but no sync piece; a mix that isn't float is refused.
    wav(&f, 1000, 48000, |_| 0.25);
    let w = analyze_wav(&f).unwrap();
    assert_eq!((w.peaks.len(), w.sync), (4, None));
    assert_eq!(w.peaks[0], 64);
    std::fs::write(&f, b"nope").unwrap();
    assert!(analyze_wav(&f).is_err());
}

#[test]
fn the_info_has_tempo_signature_sections_and_the_sync_piece() {
    let s = song();
    let mix = Mix { path: "x".into(), hash: "h".into(), size: 1, duration: 4.0, peaks: vec![1], sync: Some((10, "AQI=".into())) };
    let i = info(&s, &mix);
    assert_eq!(i["bpm"], s.bpm);
    assert_eq!(i["sig"], json!([s.sig.0, s.sig.1]));
    assert_eq!(i["sync"], json!({ "at": 10, "data": "AQI=" }));
    let none = info(&s, &Mix { sync: None, ..mix.clone() });
    assert!(none.get("sync").is_none());
    let b = create_body("", &mix, i, "bars", 14, &[Person { name: "Link".into(), email: String::new() }]);
    assert_eq!(b["mix"], "h");
    assert_eq!(b["reviewers"], json!([{ "name": "Link", "email": "" }]));
    assert_eq!((b["times"].as_str(), b["days"].as_u64(), b["picture"].is_null()), (Some("bars"), Some(14), true));
    assert_eq!(version_mix_body(&mix, json!({}))["duration"], 4.0);
}

#[test]
fn a_cover_is_the_middle_square_under_a_megabyte() {
    let mut img = image::RgbaImage::new(300, 200);
    for (x, _, p) in img.enumerate_pixels_mut() { *p = image::Rgba([if x < 50 { 255 } else { 0 }, 0, 0, 255]); }
    let mut png = std::io::Cursor::new(vec![]);
    img.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let out = image::load_from_memory(&square_cover(png.get_ref()).unwrap()).unwrap();
    assert_eq!((out.width(), out.height()), (200, 200));
    assert!(square_cover(b"not a picture").is_err());
}

#[test]
fn what_the_app_made_is_found_in_its_folder() {
    let mut d = Done { dir: "/b/Bounced Files".into(), files: vec![crate::export::Made { name: "Night Drive - mix.wav".into(), token: "t".into(), peak_db: None, overs: 0.0, key: "mix".into(), hash: None, peaks: None, path: None, channels: 1 }], ..Default::default() };
    assert!(made_files(&d).unwrap_err().contains("no AAC"));
    d.m4a_error = Some("no encoder".into());
    assert!(made_files(&d).unwrap_err().contains("no encoder"));
    d.m4a_name = Some("Night Drive - mix.m4a".into());
    let (wav, m4a) = made_files(&d).unwrap();
    assert_eq!((wav, m4a), ("/b/Bounced Files/Night Drive - mix.wav".into(), "/b/Bounced Files/Night Drive - mix.m4a".into()));
    // The app's answer: m4a is an object with a token.
    let done = crate::export::read_done(&json!({ "dir": "/b", "files": [], "m4a": { "name": "a.m4a", "token": "tk", "size": 3 } })).unwrap();
    assert_eq!((done.m4a.as_deref(), done.m4a_name.as_deref()), (Some("tk"), Some("a.m4a")));
}

// ---------- the services ----------

#[derive(Default)]
struct Srv {
    log: Mutex<Vec<(String, String, Value)>>,
    /// Bytes of the cover.
    cover: Mutex<Option<usize>>,
    /// How many status polls say "pending" before "ready".
    pending: Mutex<u32>,
    /// The hash already there.
    have: Mutex<bool>,
}

async fn handle(State(s): State<Arc<Srv>>, req: Request) -> Response {
    let (method, path) = (req.method().clone(), req.uri().path().to_string());
    let bytes = to_bytes(req.into_body(), 64 << 20).await.unwrap().to_vec();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    s.log.lock().unwrap().push((method.to_string(), path.clone(), body.clone()));
    let ok = |v: Value| axum::Json(v).into_response();
    let part: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match (method, part.as_slice()) {
        (Method::PUT, ["upload", _]) => StatusCode::OK.into_response(),
        (Method::POST, ["v1", "projects"]) => ok(json!({ "id": body["id"], "name": body["name"] })),
        (Method::POST, ["v1", "blobs", "check"]) => {
            let h = body["files"][0]["hash"].as_str().unwrap().to_string();
            let a = if *s.have.lock().unwrap() { json!({ "action": "have" }) } else { json!({ "action": "upload", "upload": "up1", "token": "tok", "size": body["files"][0]["size"], "multipart": false, "partSize": 5 << 20 }) };
            ok(json!({ "files": { h: a } }))
        }
        (Method::POST, ["v1", "blobs", _, "complete"]) => (StatusCode::ACCEPTED, axum::Json(json!({ "state": "verifying" }))).into_response(),
        (Method::POST, ["v1", "blobs", "status"]) => {
            let h = body["hashes"][0].as_str().unwrap().to_string();
            let mut p = s.pending.lock().unwrap();
            let state = if *p > 0 { *p -= 1; "pending" } else { "ready" };
            ok(json!({ "blobs": { h: { "state": state } } }))
        }
        (Method::POST, ["v1", "projects", _, "reviews"]) => {
            let people: Vec<Value> = body["reviewers"].as_array().unwrap().iter().enumerate()
                .map(|(i, r)| json!({ "id": format!("r{i}"), "name": r["name"], "token": format!("tok{i}"), "code": format!("code{i:012}xxxx") })).collect();
            ok(json!({ "id": "rev1", "n": 2, "version": Value::Null, "reviewers": people }))
        }
        (Method::PUT, ["v1", "projects", _, "reviews", _, "cover"]) => { *s.cover.lock().unwrap() = Some(bytes.len()); StatusCode::NO_CONTENT.into_response() }
        _ => (StatusCode::NOT_FOUND, axum::Json(json!({ "error": "no such route" }))).into_response(),
    }
}

async fn stack() -> (Net, Arc<Srv>) {
    let s = Arc::new(Srv::default());
    let app = axum::Router::new().fallback(handle).with_state(s.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let creds = Credentials::dev("anna");
    let net = Net { api: Api::new(url.clone(), creds.clone()).without_backoff(), edge: Edge::new(url), relay: "ws://fake/v1".into(), origin: None, credentials: creds, transport: Arc::new(sync::WsTransport), wait: Duration::from_secs(5) };
    (net, s)
}

fn mix_file(dir: &Path) -> Mix {
    let (m4a, w) = (dir.join("mix.m4a"), dir.join("mix.wav"));
    std::fs::write(&m4a, b"not really aac").unwrap();
    wav(&w, 48000, 48000, |i| ((i as f32) * 0.1).sin() * 0.3);
    prepare(&w, &m4a).unwrap()
}

fn opts(online: Option<&str>, cover: Option<Vec<u8>>) -> SendOpts {
    SendOpts { project: P.into(), online: online.map(Into::into), name: "Night Drive".into(), label: String::new(), cover,
        people: vec![Person { name: "Ben".into(), email: "ben@example.com".into() }, Person { name: "Link".into(), email: String::new() }], days: 14, times: "bars".into() }
}

fn calls(s: &Srv, method: &str, starts: &str) -> Vec<(String, Value)> {
    s.log.lock().unwrap().iter().filter(|(m, p, _)| m == method && p.starts_with(starts)).map(|(_, p, b)| (p.clone(), b.clone())).collect()
}

#[tokio::test]
async fn a_project_only_here_sends_the_mix_under_a_review_only_entry_and_never_goes_online() {
    let dir = tempfile::tempdir().unwrap();
    let mix = mix_file(dir.path());
    let (net, srv) = stack().await;
    *srv.pending.lock().unwrap() = 1;
    let steps = Mutex::new(vec![]);
    let sent = send(&net, "https://studio.togeda.app", &base_info(&song()), &mix, &opts(None, Some(vec![1, 2, 3])), &Gate::default(), |s| steps.lock().unwrap().push(s)).await.unwrap();
    // The entry first, with the project's own id and only reviews.
    let made = calls(&srv, "POST", "/v1/projects");
    assert_eq!(made[0].0, "/v1/projects");
    assert_eq!((made[0].1["id"].as_str(), made[0].1["only"].as_str(), made[0].1["genesis"].as_str()), (Some(P), Some("reviews"), Some("client")));
    // The mix is claimed as a video of that project, then the review names it.
    let claim = &calls(&srv, "POST", "/v1/blobs/check")[0].1;
    assert_eq!((claim["project"].as_str(), claim["files"][0]["kind"].as_str(), claim["files"][0]["hash"].as_str()), (Some(P), Some("video"), Some(mix.hash.as_str())));
    let review = &calls(&srv, "POST", &format!("/v1/projects/{P}/reviews"))[0].1;
    assert_eq!((review["mix"].as_str(), review["picture"].is_null(), review["days"].as_u64()), (Some(mix.hash.as_str()), true, Some(14)));
    assert_eq!(review["info"]["bpm"], song().bpm);
    // Nothing of the project itself went up: no doc, no versions, no members.
    assert!(calls(&srv, "POST", &format!("/v1/projects/{P}/versions")).is_empty());
    assert_eq!(sent.n, 2);
    assert_eq!(sent.links[0], Link { name: "Ben".into(), email: "ben@example.com".into(), url: "https://studio.togeda.app/r/night-drive-v2/code000000000000xxxx".into() });
    assert_eq!(sent.links[1].url, "https://studio.togeda.app/r/night-drive-v2/code000000000001xxxx");
    assert!(!sent.cover_failed);
    assert_eq!(*srv.cover.lock().unwrap(), Some(3));
    assert!(steps.lock().unwrap().iter().any(|s| s.contains("Checking")));
}

#[tokio::test]
async fn an_online_project_gets_the_review_itself_and_a_mix_the_server_has_is_not_sent_again() {
    let dir = tempfile::tempdir().unwrap();
    let mix = mix_file(dir.path());
    let (net, srv) = stack().await;
    *srv.have.lock().unwrap() = true;
    let online = "22222222-2222-4222-8222-222222222222";
    send(&net, "https://studio.togeda.app", &base_info(&song()), &mix, &opts(Some(online), None), &Gate::default(), |_| {}).await.unwrap();
    assert!(calls(&srv, "POST", "/v1/projects").iter().all(|(p, _)| p != "/v1/projects"), "no entry is made for an online project");
    assert_eq!(calls(&srv, "POST", &format!("/v1/projects/{online}/reviews")).len(), 1);
    assert!(calls(&srv, "PUT", "/upload").is_empty());
    assert!(calls(&srv, "PUT", "/v1/projects").is_empty(), "no cover, no cover call");
}

#[test]
fn errors_are_said_in_words() {
    assert!(error_text(&PutError::Offline).contains("Nothing was sent"));
    assert!(error_text(&PutError::Refused("waitlist".into())).contains("waitlist"));
    assert_eq!(error_text(&PutError::Failed("x".into())), "Couldn't send it: x");
}

#[tokio::test]
async fn an_accepted_cancel_sends_nothing_and_a_sent_review_cant_be_canceled() {
    let dir = tempfile::tempdir().unwrap();
    let mix = mix_file(dir.path());
    let (net, srv) = stack().await;
    let gate = Gate::default();
    assert!(gate.cancel());
    let e = send(&net, "https://studio.togeda.app", &base_info(&song()), &mix, &opts(None, None), &gate, |_| {}).await.unwrap_err();
    assert_eq!(error_text(&e), "Canceled. Nothing was sent.");
    assert!(srv.log.lock().unwrap().is_empty(), "no call was made");
    // Once the review's request is out Cancel is refused, and the send ends as a review.
    let (net, _srv) = stack().await;
    let gate = Gate::default();
    send(&net, "https://studio.togeda.app", &base_info(&song()), &mix, &opts(None, None), &gate, |_| {}).await.unwrap();
    assert!(gate.committed() && !gate.cancel());
    assert!(error_text(&PutError::Failed(UNKNOWN.into())).contains("Check this project's reviews before sending again"));
}
