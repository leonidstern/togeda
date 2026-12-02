//! A review made the way the app's Send for Review makes it (review::send), against a local stack, for the review,
//! album and listen page tests in web/scripts (they set up here, then test the pages in a browser).
//!
//! ```sh
//! TOGEDA_API_URL=http://localhost:8081 TOGEDA_MEDIA_URL=http://localhost:8787 TOGEDA_WEB_ORIGIN=http://localhost:4173 \
//! TOGEDA_DEV_USER=anna cargo run -q -p togeda-editor-core --example stack_review -- \
//!   --name "Night Drive" --label "Final Mix" --people "Priya <priya@example.com>" --m4a web/scripts/fixtures/mix.m4a \
//!   [--project <id> | --only-here <id>] [--seconds 8] [--sections "0:Intro,4:Verse"] [--cover web/scripts/fixtures/cover.jpg]
//! ```
//!
//! `--project`: an online project (made first when not given); `--only-here`: a project only on this computer, so the
//! review goes under a review-only entry with its id. Prints one JSON line: the project, the review's number and id,
//! and each person's link.

use std::io::Write;

use editor_core::review::{self, Gate, Person, SendOpts};
use editor_core::share::{Net, Site};
use serde_json::json;

/// A 32-bit float stereo WAV: a quiet 220 Hz tone (the review page reads its levels and length).
fn wav(path: &std::path::Path, seconds: f64) {
    let rate = 48000u32;
    let frames = (seconds * rate as f64) as u32;
    let data = frames * 8;
    let mut b: Vec<u8> = vec![];
    b.extend(b"RIFF");
    b.extend((36 + data).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(3u16.to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * 8).to_le_bytes());
    b.extend(8u16.to_le_bytes());
    b.extend(32u16.to_le_bytes());
    b.extend(b"data");
    b.extend(data.to_le_bytes());
    for i in 0..frames {
        let v = (0.25 * (2.0 * std::f64::consts::PI * 220.0 * i as f64 / rate as f64).sin()) as f32;
        b.extend(v.to_le_bytes());
        b.extend(v.to_le_bytes());
    }
    std::fs::File::create(path).unwrap().write_all(&b).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let name = arg("--name").unwrap_or_else(|| "Review test".into());
    let label = arg("--label").unwrap_or_default();
    let m4a = std::path::PathBuf::from(arg("--m4a").expect("--m4a <file>"));
    let seconds: f64 = arg("--seconds").map_or(8.0, |s| s.parse().expect("--seconds"));
    // No --people: a mix with no links of its own (an album's song).
    let people: Vec<Person> = arg("--people").map_or_else(Vec::new, |p| review::people(&p, false).expect("--people"));
    let site = Site::from_env();
    let user = site.dev_user.clone().expect("TOGEDA_DEV_USER");
    let net = Net::of(&site, sync::Credentials::dev(user));

    let dir = std::env::temp_dir().join(format!("stack-review-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let w = dir.join("mix.wav");
    wav(&w, seconds);
    let mix = review::prepare(&w, &m4a).expect("the mix");

    let mut base = json!({ "bpm": 120, "sig": [4, 4] });
    if let Some(s) = arg("--sections") {
        base["sections"] = s.split(',').map(|p| { let (t, n) = p.split_once(':').expect("--sections at:name"); json!({ "s": t.parse::<f64>().unwrap(), "name": n }) }).collect();
    }
    let cover = arg("--cover").map(|p| review::square_cover(&std::fs::read(p).unwrap()).expect("--cover"));

    let rt = tokio::runtime::Runtime::new().unwrap();
    let out = rt.block_on(async {
        let (project, online) = match (arg("--project"), arg("--only-here")) {
            (_, Some(id)) => (id, None),
            (Some(id), None) => (id.clone(), Some(id)),
            (None, None) => {
                let made = net.api.create_project(&sync::api::NewProject { name: name.clone(), ..Default::default() }).await.expect("the project");
                (made.id.clone(), Some(made.id))
            }
        };
        let o = SendOpts { project: project.clone(), online, name: name.clone(), label: review::label_for(&label, &name, 1), people, days: 30, times: "bars".into(), cover };
        let sent = review::send(&net, &site.web, &base, &mix, &o, &Gate::default(), |s| eprintln!("{s}")).await.unwrap_or_else(|e| panic!("{}", review::error_text(&e)));
        json!({
            "project": project, "n": sent.n, "review": sent.id, "mix": mix.hash, "coverFailed": sent.cover_failed,
            "links": sent.links.iter().map(|l| json!({ "name": l.name, "email": l.email, "url": l.url })).collect::<Vec<_>>(),
        })
    });
    let _ = std::fs::remove_dir_all(&dir);
    println!("{out}");
}
