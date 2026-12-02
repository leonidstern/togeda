//! Send for Review (web ShareDialog.tsx ReviewTab, the deleted arrange/main.tsx `sendReviewIn`/`makeMix`, localProjects.ts
//! `reviewOnly`, review/doc.ts `reviewInfo`, arrange/video-worker.ts `reviewMix`; api: services/api/src/reviews.rs,
//! links.rs): the mix is made by the app (a WAV in Bounced Files and its AAC copy), read here for its levels and its
//! sync piece, uploaded as a `video`-kind file of the project, and a review is made on it with the people's links.
//!
//! A project that stays on this computer first gets a review-only entry on the server (`POST /v1/projects
//! {only: "reviews"}`, the project's own id); only the mix, the cover and the section names go up, never the project.
//! An online project gets the review on itself, and the api saves its named version with the mix on it.
//!
//! A named version's own mix is `version_mix`.
//! Where it stops (the web does these): the picture's copy and timecode, the review card (the link's preview
//! picture), More People on a review sent before, and `localProjects`' `reviews` note (the new name of a renamed project reaching its review links).
use crate::export::Done;
use crate::share::{Net, PutError, credentials, slug};
use project::Song;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;
use sync::api::{ClaimAnswer, FileClaim, NewProject};

/// The api's limits (reviews.rs).
pub const LABEL_MAX: usize = 120;
pub const NAME_MAX: usize = 80;
pub const REVIEWERS_MAX: usize = 50;
const PEAKS_MAX: usize = 2000;
/// Frames of the mix kept for lining it up in a browser that decodes it with a little silence in front (review/mix.ts).
pub const SYNC_FRAMES: usize = 8192;
/// The longest side of a cover; a PNG over the api's 1 MB is made smaller until it fits.
const COVER_SIDE: u32 = 800;
const COVER_MAX: usize = 1 << 20;

// ---------- the sheet's words ----------

/// "Night Drive v3": the review's default name (the next review's number).
pub fn default_name(project: &str, n: usize) -> String { format!("{project} v{n}") }

/// The label the api keeps. The api names a review "Review v<n>" itself, so the default name sends none.
pub fn label_for(typed: &str, project: &str, n: usize) -> String {
    let t = typed.trim();
    if t == default_name(project, n) { String::new() } else { t.chars().take(LABEL_MAX).collect() }
}

/// What the sheet says the mix is made from, and where it goes.
pub const LOCAL_TEXT: &str = "The project stays on this computer. Only the mix, its cover and the project's section names go up to Togeda, for the reviewers.";
pub const ONLINE_TEXT: &str = "Togeda makes the mix as you hear it now and sends it with the project's section names.";

#[derive(Clone, Debug, PartialEq)]
pub struct Person { pub name: String, pub email: String }

/// The people typed in the sheet: addresses (`ben@example.com`, `Ben <ben@example.com>`) split by commas, semicolons
/// or lines. A person with no name goes by what's before the @. `link`: one more link for anyone, named "Link".
pub fn people(typed: &str, link: bool) -> Result<Vec<Person>, String> {
    let mut out: Vec<Person> = vec![];
    for part in typed.split([',', ';', '\n']).map(str::trim).filter(|p| !p.is_empty()) {
        let (name, email) = match (part.find('<'), part.ends_with('>')) {
            (Some(i), true) => (part[..i].trim().trim_matches('"').trim().to_string(), part[i + 1..part.len() - 1].trim().to_string()),
            _ => (String::new(), part.to_string()),
        };
        let at = email.find('@').filter(|&i| i > 0 && i + 1 < email.len() && !email.contains(char::is_whitespace));
        let Some(at) = at else { return Err(format!("“{part}” isn't an email address.")) };
        let name = if name.is_empty() { email[..at].to_string() } else { name };
        if out.iter().any(|p| p.email.eq_ignore_ascii_case(&email)) { continue; }
        out.push(Person { name: name.chars().take(NAME_MAX).collect(), email });
    }
    if link { out.push(Person { name: "Link".into(), email: String::new() }); }
    if out.is_empty() { return Err("Add an email address, or make a link.".into()); }
    if out.len() > REVIEWERS_MAX { return Err(format!("A review goes to {REVIEWERS_MAX} people at most.")); }
    Ok(out)
}

/// The address of a reviewer's link (links.ts `reviewLink`; a person with no short code has the long token's).
pub fn review_url(web: &str, project: &str, n: i64, code: Option<&str>, token: &str) -> String {
    match code { Some(c) => format!("{web}/r/{}-v{n}/{c}", slug(project)), None => format!("{web}/r/{token}") }
}

// ---------- the mix ----------

/// The mix as the reviewers get it: the AAC file and what the review page draws from it.
#[derive(Clone, Debug, PartialEq)]
pub struct Mix {
    pub path: PathBuf,
    pub hash: String,
    pub size: u64,
    pub duration: f64,
    pub peaks: Vec<u8>,
    /// Where in the mix its sync piece sits, and the piece (base64 of signed bytes).
    pub sync: Option<(usize, String)>,
}

/// Levels and the sync piece of a 32-bit float WAV (video-worker.ts `reviewMix`).
#[derive(Clone, Debug, PartialEq)]
pub struct Wave { pub duration: f64, pub peaks: Vec<u8>, pub sync: Option<(usize, String)> }

struct WavHead { ch: usize, rate: u32, start: u64, frames: usize }

fn wav_head(f: &mut std::fs::File) -> Result<WavHead, String> {
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut head = [0u8; 12];
    f.read_exact(&mut head).map_err(|_| "the mix isn't a WAV file".to_string())?;
    if &head[..4] != b"RIFF" || &head[8..12] != b"WAVE" { return Err("the mix isn't a WAV file".into()); }
    let (mut at, mut ch, mut rate, mut bits, mut float) = (12u64, 0usize, 0u32, 0u16, false);
    loop {
        f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        let mut h = [0u8; 8];
        if f.read_exact(&mut h).is_err() { return Err("the mix has no samples".into()); }
        let size = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as u64;
        match &h[..4] {
            b"fmt " => {
                let mut b = vec![0u8; size.clamp(16, 64) as usize];
                f.read_exact(&mut b).map_err(|_| "the mix isn't a WAV file".to_string())?;
                let tag = u16::from_le_bytes([b[0], b[1]]);
                ch = u16::from_le_bytes([b[2], b[3]]) as usize;
                rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
                bits = u16::from_le_bytes([b[14], b[15]]);
                float = tag == 3 || (tag == 0xfffe && b.len() >= 26 && u16::from_le_bytes([b[24], b[25]]) == 3);
            }
            b"data" => {
                if !float || bits != 32 || ch == 0 { return Err("the mix must be 32-bit float".into()); }
                let start = at + 8;
                let size = size.min(len.saturating_sub(start));
                return Ok(WavHead { ch, rate, start, frames: (size / (4 * ch as u64)) as usize });
            }
            _ => {}
        }
        at += 8 + size + (size & 1);
    }
}

fn floats(b: &[u8]) -> impl Iterator<Item = f32> + '_ { b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])) }

/// Reads the WAV a second at a time (a long mix is never held whole).
pub fn analyze_wav(path: &Path) -> Result<Wave, String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("the mix can't be read: {e}"))?;
    let h = wav_head(&mut f)?;
    if h.frames == 0 { return Err("the mix has no samples".into()); }
    let (ch, rate, frames) = (h.ch, h.rate as usize, h.frames);
    let out_ch = ch.min(2);
    let buckets = frames.div_ceil(256).clamp(1, PEAKS_MAX);
    let mut peaks = vec![0f32; buckets];
    let (block, scan) = (1024usize, frames.min(120 * rate));
    let (mut prev, mut best_at, mut best_jump, mut acc) = (0f32, None::<usize>, 0f32, 0f32);
    f.seek(SeekFrom::Start(h.start)).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; rate.max(1) * 4 * ch];
    let mut at = 0usize;
    while at < frames {
        let n = rate.max(1).min(frames - at);
        f.read_exact(&mut buf[..n * 4 * ch]).map_err(|e| format!("the mix can't be read: {e}"))?;
        let samples: Vec<f32> = floats(&buf[..n * 4 * ch]).collect();
        for i in 0..n {
            let frame = &samples[i * ch..i * ch + ch];
            let peak = frame[..out_ch].iter().fold(0f32, |m, v| m.max(v.abs()));
            let b = ((((at + i) as f64 / frames as f64) * buckets as f64).floor() as usize).min(buckets - 1);
            if peak > peaks[b] { peaks[b] = peak; }
            let pos = at + i;
            if pos < scan {
                acc += frame[0] * frame[0];
                if (pos + 1) % block == 0 {
                    let rms = (acc / block as f32).sqrt();
                    if rms - prev > best_jump { best_at = Some(pos + 1 - block); best_jump = rms - prev; }
                    prev = rms;
                    acc = 0.0;
                }
            }
        }
        at += n;
    }
    let sync = match best_at {
        Some(b) if frames >= SYNC_FRAMES => {
            let from = b.saturating_sub(SYNC_FRAMES / 4).min(frames - SYNC_FRAMES);
            f.seek(SeekFrom::Start(h.start + (from * 4 * ch) as u64)).map_err(|e| e.to_string())?;
            let mut raw = vec![0u8; SYNC_FRAMES * 4 * ch];
            f.read_exact(&mut raw).map_err(|e| format!("the mix can't be read: {e}"))?;
            let first: Vec<f32> = floats(&raw).step_by(ch).collect();
            let top = first.iter().fold(1e-9f32, |m, v| m.max(v.abs()));
            // JavaScript's Math.round (halves go up) on the web's bytes: `& 0xff` of a signed value.
            let bytes: Vec<u8> = first.iter().map(|v| ((v / top * 127.0 + 0.5).floor() as i32 & 0xff) as u8).collect();
            use base64::Engine as _;
            Some((from, base64::engine::general_purpose::STANDARD.encode(bytes)))
        }
        _ => None,
    };
    Ok(Wave { duration: frames as f64 / rate as f64, peaks: peaks.iter().map(|p| (p.min(1.0) * 255.0).round() as u8).collect(), sync })
}

/// SHA-256 and size of a file, read in pieces.
pub fn hash_file(path: &Path) -> Result<(String, u64), String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("the mix can't be read: {e}"))?;
    let (mut h, mut size, mut buf) = (Sha256::new(), 0u64, vec![0u8; 1 << 20]);
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        h.update(&buf[..n]);
        size += n as u64;
    }
    Ok((h.finalize().iter().map(|b| format!("{b:02x}")).collect(), size))
}

/// Where the app wrote the mix of an export (`export_job::Done`): its WAV (levels, sync) and the AAC copy (what goes up).
pub fn made_files(d: &Done) -> Result<(PathBuf, PathBuf), String> {
    let dir = Path::new(&d.dir);
    let wav = d.files.first().map(|f| dir.join(&f.name)).ok_or("The mix wasn't made.")?;
    match (&d.m4a_name, &d.m4a_error) {
        (Some(n), _) => Ok((wav, dir.join(n))),
        (None, Some(e)) => Err(format!("The app couldn't make the AAC file: {e}")),
        (None, None) => Err("The app made no AAC file for the mix. Review mixes need the Togeda app on a Mac.".into()),
    }
}

/// Removes what the app made for a review (a review's mix isn't an export), whatever happened to it.
pub fn clean_files(d: &Done) {
    let dir = Path::new(&d.dir);
    for f in &d.files { let _ = std::fs::remove_file(dir.join(&f.name)); }
    if let Some(n) = &d.m4a_name { let _ = std::fs::remove_file(dir.join(n)); }
}

/// Reads what a review needs of the made mix. Blocking: the caller runs it off the window's thread.
pub fn prepare(wav: &Path, m4a: &Path) -> Result<Mix, String> {
    let w = analyze_wav(wav)?;
    let (hash, size) = hash_file(m4a)?;
    Ok(Mix { path: m4a.to_path_buf(), hash, size, duration: w.duration, peaks: w.peaks, sync: w.sync })
}

/// What the review page draws besides the mix, from the project: tempo, signature and the sections in seconds into
/// the mix (review/doc.ts `reviewInfo`; no picture here). `with_sync` adds the mix's sync piece.
pub fn base_info(song: &Song) -> Value {
    let mut sections: Vec<Value> = song.sections.iter().filter(|s| s.key != "all" && s.key != "start")
        .map(|s| json!({ "s": (crate::export::frames_at(song, s.start) / 48.0).round() / 1000.0, "name": s.name.chars().take(60).collect::<String>() })).collect();
    sections.truncate(200);
    let mut v = json!({ "bpm": song.bpm, "sig": [song.sig.0, song.sig.1] });
    if !sections.is_empty() { v["sections"] = sections.into(); }
    v
}

pub fn with_sync(mut info: Value, mix: &Mix) -> Value {
    if let Some((at, data)) = &mix.sync { info["sync"] = json!({ "at": at, "data": data }); }
    info
}

/// `base_info` and `with_sync` in one.
pub fn info(song: &Song, mix: &Mix) -> Value { with_sync(base_info(song), mix) }

/// `POST /v1/projects/{id}/reviews`'s body (reviews.rs `NewReview`). `times`: "bars" (a project with no picture).
pub fn create_body(label: &str, mix: &Mix, info: Value, times: &str, days: u32, people: &[Person]) -> Value {
    json!({
        "label": label, "mix": mix.hash, "picture": Value::Null, "info": info, "start": 0, "duration": mix.duration,
        "peaks": mix.peaks, "times": times, "days": days,
        "reviewers": people.iter().map(|p| json!({ "name": p.name, "email": p.email })).collect::<Vec<_>>(),
    })
}

/// `PUT /v1/projects/{id}/versions/{v}/mix`'s body: a named version's own mix (B4), for a version saved apart from a review.
pub fn version_mix_body(mix: &Mix, info: Value) -> Value { json!({ "mix": mix.hash, "duration": mix.duration, "peaks": mix.peaks, "info": info }) }

// ---------- the cover ----------

/// A square PNG of a picked JPEG or PNG: the middle square, at most 800 px, under the api's 1 MB.
pub fn square_cover(bytes: &[u8]) -> Result<Vec<u8>, String> {
    use image::{ImageFormat, imageops};
    let bad = || "That picture didn't open. Choose a JPEG or PNG.".to_string();
    match image::guess_format(bytes) { Ok(ImageFormat::Png | ImageFormat::Jpeg) => {} _ => return Err(bad()) }
    let img = image::load_from_memory(bytes).map_err(|_| bad())?.to_rgba8();
    let side = img.width().min(img.height());
    if side == 0 { return Err(bad()); }
    let sq = imageops::crop_imm(&img, (img.width() - side) / 2, (img.height() - side) / 2, side, side).to_image();
    let mut out = COVER_SIDE.min(side);
    loop {
        let small = if out == side { sq.clone() } else { imageops::resize(&sq, out, out, imageops::FilterType::Lanczos3) };
        let mut png = std::io::Cursor::new(Vec::new());
        small.write_to(&mut png, ImageFormat::Png).map_err(|_| bad())?;
        let png = png.into_inner();
        if png.len() <= COVER_MAX || out <= 64 { return if png.len() <= COVER_MAX { Ok(png) } else { Err("That picture is too big to send.".into()) }; }
        out = out * 3 / 4;
    }
}

// ---------- sending ----------

/// What to send.
#[derive(Clone, Debug)]
pub struct SendOpts {
    /// The project's id on this computer, and the id it is online under (the same, a clean copy's, or None: only here).
    pub project: String,
    pub online: Option<String>,
    pub name: String,
    pub label: String,
    pub people: Vec<Person>,
    pub days: u32,
    pub times: String,
    /// A square PNG or JPEG (`square_cover`).
    pub cover: Option<Vec<u8>>,
}

/// One person's link.
#[derive(Clone, Debug, PartialEq)]
pub struct Link { pub name: String, pub email: String, pub url: String }

#[derive(Clone, Debug, PartialEq)]
pub struct Sent {
    pub n: i64,
    pub id: String,
    pub links: Vec<Link>,
    /// The cover didn't go up (the review did).
    pub cover_failed: bool,
}

fn failed(e: sync::Error) -> PutError {
    match e {
        sync::Error::Http { status: 409, .. } => PutError::Failed("The mix isn't ready on Togeda's side yet. Try again in a moment.".into()),
        e => put_error(e),
    }
}
fn put_error(e: sync::Error) -> PutError { PutError::of(e) }

/// `Gate`'s states: the send runs; Cancel was accepted; the review's request was sent (no cancel any more).
const RUNNING: u8 = 0;
const CANCELED_AT: u8 = 1;
const COMMITTED: u8 = 2;

/// Between the sheet's Cancel and the send: whichever comes first wins, so an accepted Cancel never ends in a review
/// and a review being made is never claimed canceled.
#[derive(Debug, Default)]
pub struct Gate(std::sync::atomic::AtomicU8);
impl Gate {
    /// Cancel was pressed; false when the review's request is already out.
    pub fn cancel(&self) -> bool { use std::sync::atomic::Ordering::SeqCst; self.0.compare_exchange(RUNNING, CANCELED_AT, SeqCst, SeqCst).is_ok() || self.canceled() }
    pub fn canceled(&self) -> bool { self.0.load(std::sync::atomic::Ordering::SeqCst) == CANCELED_AT }
    /// The review's request is out (or about to be): Cancel is gone.
    pub fn committed(&self) -> bool { self.0.load(std::sync::atomic::Ordering::SeqCst) == COMMITTED }
    fn commit(&self) -> bool { use std::sync::atomic::Ordering::SeqCst; self.0.compare_exchange(RUNNING, COMMITTED, SeqCst, SeqCst).is_ok() }
}

/// What `send` says when Cancel was accepted before the review's request went out.
pub const CANCELED: &str = "canceled";
/// What `send` says when the review's request went out and no answer came back.
pub const UNKNOWN: &str = "unknown";

/// The sentence for a send that stopped.
pub fn error_text(e: &PutError) -> String {
    match e {
        PutError::Failed(m) if m == CANCELED => "Canceled. Nothing was sent.".into(),
        PutError::Failed(m) if m == UNKNOWN => "The review may have been made, but Togeda didn't hear back. Check this project's reviews before sending again.".into(),
        PutError::Offline => "There's no connection now. Nothing was sent; try again when there is.".into(),
        PutError::Refused(r) if r == "waitlist" => "You're on the waitlist, so mixes can't go out for review yet.".into(),
        PutError::Refused(r) if r.is_empty() => "Togeda didn't take the review.".into(),
        PutError::Refused(r) => format!("Togeda didn't take the review: {r}."),
        PutError::Failed(e) => format!("Couldn't send it: {e}"),
    }
}

/// Makes the review: the entry for a project that stays here, the mix uploaded and checked, the review with each
/// person's link, then the cover. `say` gets each step in words.
pub async fn send(net: &Net, web: &str, base: &Value, mix: &Mix, o: &SendOpts, gate: &Gate, say: impl Fn(String)) -> Result<Sent, PutError> {
    let stop = || if gate.canceled() { Err(PutError::Failed(CANCELED.into())) } else { Ok(()) };
    stop()?;
    let target = match &o.online {
        Some(id) => id.clone(),
        None => {
            say("Making the review's place on Togeda…".into());
            match net.api.create_project(&NewProject { name: o.name.clone(), id: Some(o.project.clone()), genesis: Some("client".into()), only: Some("reviews".into()) }).await {
                Ok(_) => {}
                Err(sync::Error::Http { status: 409, .. }) => {} // an earlier review made it
                Err(e) => return Err(put_error(e)),
            }
            o.project.clone()
        }
    };
    stop()?;
    say("Uploading the mix…".into());
    upload(net, &target, mix).await?;
    stop()?;
    say("Checking the upload…".into());
    wait_ready(net, &target, &mix.hash).await?;
    // Past here the review is made on the server: Cancel is refused from now on.
    if !gate.commit() { return Err(PutError::Failed(CANCELED.into())); }
    say("Making the links…".into());
    let body = create_body(&o.label, mix, with_sync(base.clone(), mix), &o.times, o.days, &o.people);
    // The request is out: a failure with no clear answer may still have made the review.
    let made = net.api.create_review(&target, &body).await.map_err(|e| match failed(e) { PutError::Offline => PutError::Failed(UNKNOWN.into()), e => e })?;
    let mut cover_failed = false;
    if let Some(c) = &o.cover { cover_failed = net.api.put_review_cover(&target, &made.id, c.clone()).await.is_err(); }
    let links = made.reviewers.iter().enumerate().map(|(i, p)| Link {
        name: p.name.clone(), email: o.people.get(i).map(|x| x.email.clone()).unwrap_or_default(),
        url: review_url(web, &o.name, made.n, p.code.as_deref(), &p.token),
    }).collect();
    Ok(Sent { n: made.n, id: made.id, links, cover_failed })
}

/// The mix claimed as a `video` file of `target` and sent to the media edge (a file the server has is not sent again).
pub(crate) async fn upload(net: &Net, target: &str, mix: &Mix) -> Result<(), PutError> {
    let claim = FileClaim { name: Some("mix.m4a".into()), kind: Some("video".into()), ..FileClaim::audio(mix.hash.clone(), mix.size as i64) };
    let answers = net.api.blobs_check(target, &[claim]).await.map_err(failed)?;
    match answers.get(&mix.hash) {
        Some(ClaimAnswer::Have) => Ok(()),
        Some(ClaimAnswer::Upload { upload, token, multipart, part_size, .. }) => {
            net.edge.upload(upload, token, *multipart, *part_size, &mix.path, mix.size).await.map_err(failed)?;
            net.api.blobs_complete(&mix.hash, upload, Some(token)).await.map_err(failed)
        }
        Some(ClaimAnswer::Refused { reason }) => Err(PutError::Failed(format!("Togeda didn't take the mix: {reason}."))),
        None => Err(PutError::Failed("Togeda didn't answer for the mix.".into())),
    }
}

/// The mix is checked by the server a moment after it is complete; the review needs it ready (the web polls too).
pub(crate) async fn wait_ready(net: &Net, project: &str, hash: &str) -> Result<(), PutError> {
    let hashes = [hash.to_string()];
    for i in 0..120 {
        let s = net.api.blob_status(project, &hashes).await.map_err(put_error)?;
        match s.get(hash).map(|b| b.state.as_str()) {
            Some("ready") => return Ok(()),
            Some("invalid" | "failed") => {
                return Err(PutError::Failed(
                    s[hash]
                        .error
                        .clone()
                        .unwrap_or_else(|| "the server couldn't read the mix".into()),
                ));
            }
            _ => {}
        }
        if i < 119 { tokio::time::sleep(Duration::from_millis(500)).await; }
    }
    Err(PutError::Failed("the server took too long to check the mix".into()))
}

/// `send` from the app: the api's credentials are the app's session.
pub async fn send_from_app(
    client: &applink::Client,
    site: &crate::share::Site,
    base: &Value,
    mix: &Mix,
    o: &SendOpts,
    gate: &Gate,
    say: impl Fn(String),
) -> Result<Sent, PutError> {
    let sent = send(
        &Net::of(site, credentials(client, site)),
        &site.web,
        base,
        mix,
        o,
        gate,
        say,
    )
    .await?;
    // The review-only entry now holds this project's id on the server: remember that it is not online.
    if let (None, Ok(state)) = (&o.online, client.app_state().await) {
        let list = crate::share::with_review_only(state.get(crate::share::REVIEW_KEY).map(String::as_str), &o.project);
        let _ = client.app_state_set(crate::share::REVIEW_KEY, Some(list)).await;
    }
    Ok(sent)
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod tests;
