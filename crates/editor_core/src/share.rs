//! Share (web ShareDialog.tsx, localProjects.ts, links.ts, arrange/shareCopy.ts and cleanCopy.ts): who the person is
//! signed in as, the project's addresses, what Put Online would send, the clean copy, and putting a project online.
//! No window: the sheet is `crates/app/src/panels/share.rs`.
//!
//! Sign-in is the app's (native/services/SignIn.h, Leo 2026-12-01 "move sign in to the web only"): the engine opens
//! the person's browser, studio.togeda.app/signed-in hands the code back as togeda-bridge://auth, and the engine
//! trades it for the session and keeps it in its state (the Keychain on a Mac). This side only asks for that over
//! the app link (`sign_in`), hands the link on (`ClientMsg::SignInBack`) and reads the session (`AppTokens`); it never
//! writes a token anywhere, and `Session`'s Debug prints none.
//!
//! Put Online (Leo 2026-11-09, cloud upload picks 3 and 4): by default a clean copy goes up, a new project with its
//! own id made from the project as it is now (`clean_song`), with only the audio it plays and the Project Audio files
//! the person ticked; the project and its history stay on this computer. "Include history" puts the project itself
//! online, with its history and named versions. Either way: the api makes the project (`genesis: "client"`), the doc
//! and the comments go up through the relay, then each audio file is claimed, sent to the media edge and completed.
//!
//! Where it stops (the web does these): the clean copy isn't kept as a second project on this computer and the local
//! one isn't renamed "(before sharing)" (the editor opens one project a window and doesn't edit online projects yet);
//! voice notes don't go up (plug-in settings do, `media_sync`); files are sent by this program, not the app's upload queue (which
//! finds a file by its project's folder, and the copy's id has none).
use loro::{Container, ContainerID, ContainerTrait, ContainerType, LoroCounter, LoroDoc, LoroList, LoroMap, LoroMovableList, LoroResult, LoroText, LoroValue, ToJson, TreeID, TreeParentId, ValueOrContainer};
use project::edit::lv;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use sync::api::{ClaimAnswer, FileClaim, LinkInfo, NewProject, NewVersion};
use sync::{Api, Credentials, DocKind, Edge, RelayClient, RelayOptions, TokenSource, Transport};

// ---------- where Togeda's services are ----------

/// Togeda's services. There is one environment (CLAUDE.md "Hosting and deploy"); its public addresses are the
/// defaults (web/.env.staging) and `TOGEDA_API_URL`, `TOGEDA_RELAY_URL`, `TOGEDA_MEDIA_URL`, `TOGEDA_WEB_ORIGIN`,
/// `TOGEDA_SUPABASE_URL` and `TOGEDA_SUPABASE_KEY` name others (a local stack). `TOGEDA_DEV_USER` is the local
/// stack's sign-in (services without Supabase): no browser, that name.
#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    pub api: String,
    pub relay: String,
    pub media: String,
    pub web: String,
    pub supabase: String,
    pub supabase_key: String,
    pub dev_user: Option<String>,
}

impl Site {
    pub fn from_env() -> Site {
        let var = |k: &str, d: &str| std::env::var(k).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| d.to_string()).trim_end_matches('/').to_string();
        Site {
            api: var("TOGEDA_API_URL", "https://api-production-ba8b.up.railway.app"),
            relay: var("TOGEDA_RELAY_URL", "wss://relay-production-4f7a.up.railway.app/v1"),
            media: var("TOGEDA_MEDIA_URL", "https://daw-staging-media.stern-54b.workers.dev"),
            web: var("TOGEDA_WEB_ORIGIN", "https://studio.togeda.app"),
            supabase: var("TOGEDA_SUPABASE_URL", "https://nwwldzxuowsdtsawpkzj.supabase.co"),
            supabase_key: var("TOGEDA_SUPABASE_KEY", "sb_publishable_bGOCti9C_sSJzLII4gRfyA_4r85aFq3"),
            dev_user: std::env::var("TOGEDA_DEV_USER").ok().filter(|v| !v.is_empty()),
        }
    }
    /// Where the browser lands after Google: that page hands the code to the app (web/src/signedIn.ts).
    pub fn landing(&self) -> String { format!("{}/signed-in", self.web) }
    /// The app state's key of the session, as supabase-js names it: "sb-<first label of the host>-auth-token".
    pub fn session_key(&self) -> Option<String> {
        let host = self.supabase.split("://").nth(1)?.split(['/', ':']).next()?;
        let first = host.split('.').next().filter(|s| !s.is_empty())?;
        Some(format!("sb-{first}-auth-token"))
    }
}

// ---------- the session ----------

/// The sign-in session as the app keeps it (supabase-js's shape). Its tokens are never printed.
#[derive(Clone, PartialEq)]
pub struct Session {
    pub access_token: String,
    /// Seconds since 1970.
    pub expires_at: i64,
    pub email: String,
    pub name: String,
    /// The account's id (what comments, versions and protect marks are written as); "" when the session lacks one.
    pub id: String,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").field("email", &self.email).field("expires_at", &self.expires_at).finish_non_exhaustive()
    }
}

impl Session {
    /// The value under `Site::session_key`, or None when it isn't a session.
    pub fn parse(text: &str) -> Option<Session> {
        let v: Value = serde_json::from_str(text).ok()?;
        let access_token = v.get("access_token")?.as_str().filter(|t| !t.is_empty())?.to_string();
        v.get("refresh_token")?.as_str().filter(|t| !t.is_empty())?;
        let user = v.get("user");
        let s = |path: &[&str]| path.iter().try_fold(user.unwrap_or(&Value::Null), |v, k| v.get(*k)).and_then(Value::as_str).unwrap_or("").to_string();
        let email = s(&["email"]);
        let name = [s(&["user_metadata", "full_name"]), s(&["user_metadata", "name"])].into_iter().find(|n| !n.is_empty()).unwrap_or_default();
        Some(Session { access_token, expires_at: v.get("expires_at").and_then(Value::as_i64).unwrap_or(0), email, name, id: s(&["id"]) })
    }
    /// Good for at least another minute.
    pub fn fresh(&self, now_s: i64) -> bool { self.expires_at == 0 || self.expires_at - now_s > 60 }
    /// "Anna (anna@example.com)", or whichever of the two it has.
    pub fn who(&self) -> String {
        match (self.name.is_empty(), self.email.is_empty()) {
            (false, false) => format!("{} ({})", self.name, self.email),
            (false, true) => self.name.clone(),
            _ => self.email.clone(),
        }
    }
}

fn now_s() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) }

/// The session the app keeps now, if any.
pub async fn session(client: &applink::Client, site: &Site) -> Option<Session> {
    let key = site.session_key()?;
    let got = Session::parse(client.app_state().await.ok()?.get(&key)?);
    crate::account::remember(got.as_ref().map(|s| s.id.as_str()));
    got
}

/// Projects' Sign Out: the app forgets the session it keeps (web signOut). Projects on this computer stay.
pub async fn sign_out(client: &applink::Client, site: &Site) -> Result<(), String> {
    let key = site.session_key().ok_or_else(|| "Couldn't sign out.".to_string())?;
    client.app_state_set(&key, None).await.map(|_| ()).map_err(|e| format!("Couldn't sign out: {e}"))
}

/// The web's sentence when the browser didn't come back with a session.
pub const SIGN_IN_FAILED: &str = "Sign-in didn't finish. The project stays on this computer; try Share again when you're ready.";

/// Sign In with Google: the app opens the person's browser and keeps the session it gets back. Waits up to ten
/// minutes for the browser. `Err` is the sentence for the sheet.
pub async fn sign_in(client: &applink::Client, site: &Site) -> Result<Session, String> {
    if client.sign_in(&site.supabase, &site.supabase_key, &site.landing(), Duration::from_secs(600)).await.is_err() { return Err(SIGN_IN_FAILED.into()); }
    session(client, site).await.ok_or_else(|| SIGN_IN_FAILED.to_string())
}

/// Tokens for the api and the relay from the app's session: read from its state each time (the app is the only
/// holder, SignIn.h), refreshed by the app when it runs out or the api says 401.
pub struct AppTokens {
    pub client: applink::Client,
    pub site: Site,
}

#[async_trait::async_trait]
impl TokenSource for AppTokens {
    async fn token(&self) -> sync::Result<String> {
        match session(&self.client, &self.site).await {
            Some(s) if s.fresh(now_s()) => Ok(s.access_token),
            Some(_) => Ok(self.refresh().await?.unwrap_or_default()),
            None => Err(sync::Error::Http { status: 401, message: "Not signed in.".into() }),
        }
    }
    async fn refresh(&self) -> sync::Result<Option<String>> {
        self.client.session_refresh().await.map_err(|e| sync::Error::Http { status: 401, message: e.to_string() })?;
        Ok(session(&self.client, &self.site).await.map(|s| s.access_token))
    }
}

/// Who calls the api: the local stack's dev name, else the app's session.
pub fn credentials(client: &applink::Client, site: &Site) -> Credentials {
    match &site.dev_user {
        Some(u) => Credentials::dev(u.clone()),
        None => Credentials::with_tokens(Arc::new(AppTokens { client: client.clone(), site: site.clone() })),
    }
}

// ---------- addresses (web/src/links.ts) ----------

/// Letters with an accent as their plain letter (what NFKD and dropping the marks leaves, for the common Latin ones).
fn plain(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' => "c",
        'ď' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' => "i",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ō' | 'ő' => "o",
        'ŕ' | 'ř' => "r",
        'ś' | 'ş' | 'š' | 'ŝ' | 'ș' => "s",
        'ť' | 'ţ' | 'ț' => "t",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' => "u",
        'ý' | 'ÿ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        'ﬁ' => "fi",
        'ﬂ' => "fl",
        _ => return None,
    })
}

/// The project's name as a link part: "Night Drive" is night-drive, accents dropped; "song" when nothing is left.
pub fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        match c {
            'a'..='z' | '0'..='9' => s.push(c),
            '&' => s.push_str("-and-"),
            '\u{300}'..='\u{36f}' => {} // a combining mark of a name already in pieces
            c => s.push_str(plain(c).unwrap_or("-")),
        }
    }
    let parts: Vec<&str> = s.split('-').filter(|p| !p.is_empty()).collect();
    let cut: String = parts.join("-").chars().take(48).collect();
    let cut = cut.trim_end_matches('-');
    if cut.is_empty() { "song".into() } else { cut.to_string() }
}

/// A project's link: /p/<project-name>/<code>. Only the 16-letter code counts.
pub fn project_link(web: &str, name: &str, code: &str) -> String { format!("{web}/p/{}/{code}", slug(name)) }

/// The project link as the Share sheet shows it: named after the project, or the older form while it has no code.
pub fn link_url(web: &str, project: &str, name: &str, link: &LinkInfo) -> Option<String> {
    match (&link.code, &link.token) {
        (Some(c), _) if !c.is_empty() => Some(project_link(web, name, c)),
        (_, Some(t)) if !t.is_empty() => Some(format!("{web}/p/{project}?link={t}")),
        _ => None,
    }
}

/// The project's own address: it opens the project only for people in it or invited to it (it grants nothing).
pub fn invite_url(web: &str, project: &str) -> String { format!("{web}/p/{project}") }

pub const ROLES: [(&str, &str); 2] = [("editor", "Can edit"), ("commenter", "Can comment")];
pub fn role_name(role: &str) -> &str {
    match role { "owner" => "Owner", "editor" => "Can edit", "commenter" => "Can comment", "viewer" => "Can view", "link" => "Via link", r => r }
}
pub const LINK_MODES: [(&str, &str); 4] = [
    ("off", "Off: only people you invite"), ("view", "Anyone with the link can listen"),
    ("comment", "Anyone with the link can comment"), ("edit", "Anyone with the link can edit"),
];
/// Under the link: who needs an account.
pub fn link_note(mode: &str) -> &'static str { if mode == "view" { "No account needed to listen." } else { "People sign in, then land in the project." } }

/// The address typed into Invite, trimmed, or the sheet's line.
pub fn invite_email(typed: &str) -> Result<String, String> {
    let to = typed.trim();
    if to.contains('@') { Ok(to.to_string()) } else { Err("Enter an email address.".into()) }
}
/// What Invite says once the api took it (`status`: "added" or "invited").
pub fn invited_line(to: &str, status: &str) -> String {
    if status == "added" { format!("{to} can open the project now. Send them this link:") } else { format!("Invited {to}. They join when they sign in with that address. Send them this link:") }
}

// ---------- what this computer knows about the project (the app's state) ----------

/// The app state's key of the projects on this Mac (web/src/localProjects.ts).
pub const LOCAL_KEY: &str = "togeda.localProjects";
/// The app state's key of the clean copies this editor put online: {"<project id>": "<the online copy's id>"}.
pub const SHARED_KEY: &str = "togeda.sharedCopies";
/// The app state's key of the projects that have only a review-only entry on the server (Send for Review from a
/// project that stays on this Mac): {"<project id>": true}. They are not online: no rooms, no sharing state.
pub const REVIEW_KEY: &str = "togeda.reviewOnly";
pub const LOCKED_TEXT: &str = "This project is locked to this Mac, so it can't go online. Unlock it in Projects first. Send for Review still works, and sends only the mix.";
pub const ALT_TEXT: &str = "Alternatives stay on this Mac. Use it as Main to share it. Send for Review still works, and sends only the mix.";

/// Lock to This Mac is on for `project` in the projects list (`text`: the value under `LOCAL_KEY`).
pub fn is_locked(text: Option<&str>, project: &str) -> bool {
    let list: Value = text.and_then(|t| serde_json::from_str(t).ok()).unwrap_or(Value::Null);
    list.as_array().is_some_and(|a| a.iter().any(|p| p.get("id").and_then(Value::as_str) == Some(project) && p.get("locked").and_then(Value::as_bool) == Some(true)))
}
/// The projects list without `project`: it's online now (localProjects.ts publishLocalProject). None: it wasn't listed.
pub fn without_local(text: Option<&str>, project: &str) -> Option<String> {
    let mut list: Vec<Value> = serde_json::from_str(text?).ok()?;
    let n = list.len();
    list.retain(|p| p.get("id").and_then(Value::as_str) != Some(project));
    (list.len() != n).then(|| Value::Array(list).to_string())
}
/// The projects list with `project` listed as a project on this Mac (localProjects.ts addLocalProject): Stop Sharing
/// made it local again. `at`: milliseconds since the epoch. One already listed under the id is replaced.
pub fn with_local(text: Option<&str>, project: &str, name: &str, at: f64) -> String {
    let mut list: Vec<Value> = text.and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    list.retain(|p| p.get("id").and_then(Value::as_str) != Some(project));
    list.push(json!({ "id": project, "name": name, "at": at }));
    Value::Array(list).to_string()
}
/// `SHARED_KEY`'s value without `project` (it has no online copy any more). None: it wasn't there.
pub fn without_shared(text: Option<&str>, project: &str) -> Option<String> {
    let mut v: Value = serde_json::from_str(text?).ok().filter(Value::is_object)?;
    v.as_object_mut()?.remove(project)?;
    Some(v.to_string())
}
/// The projects only on this Mac as far as the server is concerned: the projects list's ids and the review-only
/// ones. The outbox holds their calls back (old page's `isLocalProject`).
pub fn local_ids(list: Option<&str>, review: Option<&str>) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    let list: Value = list
        .and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or(Value::Null);
    if let Some(a) = list.as_array() {
        out.extend(
            a.iter()
                .filter_map(|p| p.get("id").and_then(Value::as_str).map(String::from)),
        );
    }
    let review: Value = review
        .and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or(Value::Null);
    if let Some(o) = review.as_object() {
        out.extend(
            o.iter()
                .filter(|(_, v)| v.as_bool() == Some(true))
                .map(|(k, _)| k.clone()),
        );
    }
    out
}
/// `project` has a review-only entry on the server (`text`: the value under `REVIEW_KEY`).
pub fn is_review_only(text: Option<&str>, project: &str) -> bool {
    let v: Value = text
        .and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or(Value::Null);
    v.get(project).and_then(Value::as_bool) == Some(true)
}
/// `REVIEW_KEY`'s value with `project` marked review-only.
pub fn with_review_only(text: Option<&str>, project: &str) -> String {
    let mut v: Value = text
        .and_then(|t| serde_json::from_str(t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    v[project] = json!(true);
    v.to_string()
}
/// `REVIEW_KEY`'s value without `project` (it went online with its history). None: it wasn't marked.
pub fn without_review_only(text: Option<&str>, project: &str) -> Option<String> {
    let mut v: Value = serde_json::from_str(text?).ok().filter(Value::is_object)?;
    v.as_object_mut()?.remove(project)?;
    Some(v.to_string())
}
/// The online copy of `project`, if its clean copy was shared from here (`text`: the value under `SHARED_KEY`).
pub fn shared_as(text: Option<&str>, project: &str) -> Option<String> {
    let v: Value = serde_json::from_str(text?).ok()?;
    v.get(project)?.as_str().map(String::from)
}
/// `SHARED_KEY`'s value with `project` shared as `online`.
pub fn with_shared(text: Option<&str>, project: &str, online: &str) -> String {
    let mut v: Value = text.and_then(|t| serde_json::from_str(t).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
    v[project] = json!(online);
    v.to_string()
}

// ---------- what Put Online would send (shareCopy.ts sharePlan) ----------

pub(crate) fn is_hash(s: &str) -> bool { s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) }

/// Every 64-hex string under one of `keys`, anywhere in a plain value.
pub(crate) fn hashes_under(v: &Value, keys: &[&str], out: &mut BTreeSet<String>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| hashes_under(x, keys, out)),
        Value::Object(o) => {
            for (k, x) in o {
                match x.as_str() {
                    Some(s) if keys.contains(&k.as_str()) && is_hash(s) => { out.insert(s.to_string()); }
                    _ => hashes_under(x, keys, out),
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn js_truthy(v: Option<&Value>) -> bool {
    match v { None | Some(Value::Null) => false, Some(Value::Bool(b)) => *b, Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0), Some(Value::String(s)) => !s.is_empty(), _ => true }
}

/// The audio files a project's clips play: each clip's file, and a Clip FX render's original and steps.
pub fn played_audio(song: &LoroDoc) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let clips = song.get_map("clips").get_deep_value().to_json_value();
    for c in clips.as_object().into_iter().flat_map(|o| o.values()) {
        if !c.is_object() || js_truthy(c.get("deleted")) { continue; }
        if let Some(b) = c.get("blob").and_then(Value::as_str).filter(|b| is_hash(b)) { out.insert(b.to_string()); }
        if let Some(pv) = c.get("pv") { hashes_under(pv, &["ob", "b"], &mut out); }
    }
    out
}

/// A file of the project, with where it is in the project's Audio Files (None: not there).
#[derive(Clone, Debug, PartialEq)]
pub struct ShareFile { pub hash: String, pub name: String, pub size: u64, pub path: Option<PathBuf> }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SharePlan {
    /// Named versions of the project, which only "Include history" sends.
    pub versions: usize,
    /// Audio the project plays: always sent.
    pub used: Vec<ShareFile>,
    /// Project Audio files nothing plays: sent only when ticked.
    pub unused: Vec<ShareFile>,
}

/// The files in `dirs` by the SHA-256 of their bytes: where each is and how long. Reads every file; run it off the
/// window's thread.
pub fn audio_index(dirs: &[PathBuf]) -> HashMap<String, (PathBuf, u64)> {
    let mut out = HashMap::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        let mut files: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
        files.sort();
        for f in files {
            let Ok((hash, len)) = project::audio::sha256_file(&f) else { continue };
            out.entry(hash).or_insert((f, len));
        }
    }
    out
}

/// What Put Online would send, for the sheet. `versions`: the project's named versions.
pub fn plan(song: &LoroDoc, versions: usize, index: &HashMap<String, (PathBuf, u64)>) -> Result<SharePlan, String> {
    // The clean copy's own view: clips of deleted tracks don't play (clean_song drops them).
    let copy = clean_song(song, |_| true).map_err(|e| format!("Couldn't read the project: {e}"))?.0;
    let played = played_audio(&copy);
    let files = song.get_map("files").get_deep_value().to_json_value();
    let file = |hash: &str| {
        let name = files.get(hash).and_then(|f| f.get("name")).and_then(Value::as_str).unwrap_or("").to_string();
        let at = index.get(hash);
        ShareFile { hash: hash.to_string(), name, size: at.map_or(0, |a| a.1), path: at.map(|a| a.0.clone()) }
    };
    let mut unused: Vec<ShareFile> = files.as_object().into_iter().flat_map(|o| o.iter())
        .filter(|(h, f)| is_hash(h) && !js_truthy(f.get("deleted")) && !played.contains(h.as_str()))
        .map(|(h, _)| file(h)).collect();
    unused.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.hash.cmp(&b.hash)));
    Ok(SharePlan { versions, used: played.iter().map(|h| file(h)).collect(), unused })
}

fn mb_text(bytes: u64) -> String {
    if bytes as f64 >= 1e9 { format!("{:.1} GB", bytes as f64 / 1e9) } else { format!("{} MB", ((bytes as f64 / 1e6).round() as u64).max(1)) }
}
/// ", 840 MB" when the sizes are known.
fn size_text(bytes: u64) -> String { if bytes > 0 { format!(", {}", mb_text(bytes)) } else { String::new() } }

impl SharePlan {
    fn kept<'a>(&'a self, keep: &'a [String]) -> impl Iterator<Item = &'a ShareFile> { self.unused.iter().filter(move |f| keep.contains(&f.hash)) }
    /// The files a clean copy sends: what it plays and the ticked ones.
    pub fn sent<'a>(&'a self, keep: &'a [String]) -> Vec<&'a ShareFile> { self.used.iter().chain(self.kept(keep)).collect() }
    /// The files that go with the history: all of Project Audio.
    pub fn all(&self) -> Vec<&ShareFile> { self.used.iter().chain(self.unused.iter()).collect() }
    pub fn sent_bytes(&self, keep: &[String]) -> u64 { self.sent(keep).iter().map(|f| f.size).sum() }
    /// "Sends 3 audio files, 840 MB."
    pub fn sends_line(&self, keep: &[String]) -> String {
        let n = self.sent(keep).len();
        format!("Sends {n} audio file{}{}.", if n == 1 { "" } else { "s" }, size_text(self.sent_bytes(keep)))
    }
    /// "Not sent: 2 unused files in Project Audio, 12 MB.", when some stay behind.
    pub fn not_sent_line(&self, keep: &[String]) -> Option<String> {
        let left: Vec<&ShareFile> = self.unused.iter().filter(|f| !keep.contains(&f.hash)).collect();
        (!left.is_empty()).then(|| format!("Not sent: {} unused file{} in Project Audio{}.", left.len(), if left.len() == 1 { "" } else { "s" }, size_text(left.iter().map(|f| f.size).sum())))
    }
    /// Files the project plays that aren't in its Audio Files: they can't go up from here.
    pub fn missing(&self) -> Vec<&ShareFile> { self.used.iter().filter(|f| f.path.is_none()).collect() }
    /// "Include history (3 versions)"
    pub fn history_label(&self) -> String {
        match self.versions { 0 => "Include history".into(), 1 => "Include history (1 version)".into(), n => format!("Include history ({n} versions)") }
    }
    /// A ticked file's line in Choose Files…
    pub fn file_label(f: &ShareFile) -> String {
        let name = if f.name.is_empty() { "Untitled" } else { &f.name };
        if f.size > 0 { format!("{name} · {}", mb_text(f.size)) } else { name.to_string() }
    }
}

/// The sheet's paragraph for a project that's only here.
pub fn put_online_text(clean: bool) -> &'static str {
    if clean {
        "This project is only on this computer. Sharing puts a copy online: the project as it is now, its comments, and the audio it plays. Its history and versions stay on this computer. You sign in with Google first if you haven't."
    } else {
        "This project is only on this computer. Sharing puts it online: the project with its history, comments, versions and audio goes up to Togeda. You sign in with Google first if you haven't."
    }
}
/// Over 5 GB.
pub const BIG_TEXT: &str = "That's a lot to send. Keep Togeda open until it's all up.";

// ---------- the clean copy (cleanCopy.ts) ----------

type Ids = HashMap<String, String>;

/// Keys whose strings are what a person typed (names, comment text): copied as they are, never rewritten.
const WORDS: [&str; 5] = ["name", "body", "text", "title", "comment"];

fn word(b: u8) -> bool { b.is_ascii_alphanumeric() || b == b'_' }

/// Each tree id in a string ("<counter>@<peer>", standing on its own) through `f`: Some replaces it.
fn tree_ids(s: &str, mut f: impl FnMut(&str) -> Option<String>) -> String {
    let b = s.as_bytes();
    let (mut out, mut i, mut last) = (String::new(), 0, 0);
    while i < b.len() {
        if !b[i].is_ascii_digit() || (i > 0 && word(b[i - 1])) { i += 1; continue; }
        let mut j = i;
        while j < b.len() && b[j].is_ascii_digit() { j += 1; }
        let mut k = j + 1;
        while k < b.len() && b[k].is_ascii_digit() { k += 1; }
        if j < b.len() && b[j] == b'@' && k > j + 1 && (k == b.len() || !word(b[k])) {
            if let Some(to) = f(&s[i..k]) { out.push_str(&s[last..i]); out.push_str(&to); last = k; }
            i = k;
        } else {
            i = j.max(i + 1);
        }
    }
    out.push_str(&s[last..]);
    out
}

/// Plain values with every known track id swapped for its copy's; `key` is the field the value sits in.
fn swap_json(v: &Value, ids: &Ids, key: Option<&str>) -> Value {
    match v {
        Value::String(s) if s.contains('@') && !key.is_some_and(|k| WORDS.contains(&k)) => Value::String(tree_ids(s, |m| ids.get(m).cloned())),
        Value::Array(a) => Value::Array(a.iter().map(|x| swap_json(x, ids, key)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (swap_key(k, ids), swap_json(x, ids, Some(k)))).collect()),
        v => v.clone(),
    }
}
fn swap_key(k: &str, ids: &Ids) -> String { if k.contains('@') { tree_ids(k, |m| ids.get(m).cloned()) } else { k.to_string() } }

fn has_at(v: &LoroValue) -> bool {
    match v {
        LoroValue::String(s) => s.contains('@'),
        LoroValue::List(l) => l.iter().any(has_at),
        LoroValue::Map(m) => m.iter().any(|(k, x)| k.contains('@') || has_at(x)),
        _ => false,
    }
}
fn swap(v: &LoroValue, ids: &Ids, key: Option<&str>) -> LoroValue {
    if ids.is_empty() || !has_at(v) { return v.clone(); }
    lv(&swap_json(&v.to_json_value(), ids, key))
}

/// Names a tree id that isn't in the copy (a deleted track's).
fn dead_id(s: &str, ids: &Ids) -> bool {
    let mut dead = false;
    tree_ids(s, |m| { dead |= !ids.contains_key(m); None });
    dead
}

fn truthy(v: &LoroValue) -> bool {
    match v { LoroValue::Null => false, LoroValue::Bool(b) => *b, LoroValue::I64(i) => *i != 0, LoroValue::Double(d) => *d != 0.0, LoroValue::String(s) => !s.is_empty(), _ => true }
}
fn field(m: &LoroMap, k: &str) -> Option<LoroValue> { m.get(k).map(|v| v.get_deep_value()) }

/// Deleted here (deletes are soft, for Undo and collaborators): a map or value whose `deleted` is set. The copy has
/// no Undo, so they stay behind.
fn gone(v: &ValueOrContainer) -> bool {
    match v {
        ValueOrContainer::Container(Container::Map(m)) => field(m, "deleted").is_some_and(|d| truthy(&d)),
        ValueOrContainer::Value(LoroValue::Map(m)) => m.get("deleted").is_some_and(truthy),
        _ => false,
    }
}

/// Where a copied container goes.
enum At<'a> { Key(&'a LoroMap, &'a str), List(&'a LoroList, usize), Mov(&'a LoroMovableList, usize) }
impl At<'_> {
    fn put<C: ContainerTrait>(&self, c: C) -> LoroResult<C> {
        match self { At::Key(m, k) => m.insert_container(k, c), At::List(l, i) => l.insert_container(*i, c), At::Mov(l, i) => l.insert_container(*i, c) }
    }
}

/// The copy being written: commits in small pieces, under the relay's message cap, with an origin Undo leaves out.
struct Copy<'a> { doc: &'a LoroDoc, ids: Ids, n: usize }
impl Copy<'_> {
    fn step(&mut self) {
        self.n += 1;
        if self.n % 400 == 0 { self.commit(); }
    }
    fn commit(&self) {
        self.doc.set_next_commit_origin("sys:copy");
        self.doc.commit();
    }
    /// Copies the container `src` to `at`, then any containers in it; `prune` leaves deleted entries out.
    fn container(&mut self, src: &Container, at: At, prune: bool) -> LoroResult<()> {
        match src {
            Container::Map(s) => { let d = at.put(LoroMap::new())?; self.map(s, &d, prune) }
            Container::List(s) => {
                let d = at.put(LoroList::new())?;
                for i in 0..s.len() {
                    match s.get(i) {
                        Some(ValueOrContainer::Container(c)) => self.container(&c, At::List(&d, i), prune)?,
                        Some(ValueOrContainer::Value(v)) => d.insert(i, swap(&v, &self.ids, None))?,
                        None => {}
                    }
                    self.step();
                }
                Ok(())
            }
            Container::MovableList(s) => {
                let d = at.put(LoroMovableList::new())?;
                for i in 0..s.len() {
                    match s.get(i) {
                        Some(ValueOrContainer::Container(c)) => self.container(&c, At::Mov(&d, i), prune)?,
                        Some(ValueOrContainer::Value(v)) => d.insert(i, swap(&v, &self.ids, None))?,
                        None => {}
                    }
                    self.step();
                }
                Ok(())
            }
            Container::Text(s) => { let d = at.put(LoroText::new())?; self.text(s, &d) }
            Container::Counter(s) => { let d = at.put(LoroCounter::new())?; self.counter(s, &d) }
            _ => Ok(()), // a tree inside a container: Togeda has none
        }
    }
    fn map(&mut self, s: &LoroMap, d: &LoroMap, prune: bool) -> LoroResult<()> {
        let keys: Vec<String> = s.keys().map(|k| k.to_string()).collect();
        for k in keys {
            let Some(v) = s.get(&k) else { continue };
            if prune && gone(&v) { continue; }
            let key = swap_key(&k, &self.ids);
            match v {
                ValueOrContainer::Container(c) => self.container(&c, At::Key(d, &key), prune)?,
                ValueOrContainer::Value(v) => d.insert(&key, swap(&v, &self.ids, Some(&k)))?,
            }
            self.step();
        }
        Ok(())
    }
    fn text(&mut self, s: &LoroText, d: &LoroText) -> LoroResult<()> {
        let delta = s.to_delta();
        if !delta.is_empty() && d.apply_delta(&delta).is_err() { d.insert(0, &s.to_string())?; } // marks this doc has no style for
        self.step();
        Ok(())
    }
    fn counter(&mut self, s: &LoroCounter, d: &LoroCounter) -> LoroResult<()> {
        let v = s.get_value();
        if v != 0.0 { d.increment(v)?; }
        self.step();
        Ok(())
    }
}

/// The project as it is now, with no history, and each track's id here -> its id in the copy. `keep_file(hash)`:
/// whether a file of Project Audio comes along (the caller says which the copy plays). Everything the project holds
/// comes along, container by container; only what nothing plays stays behind (deleted tracks, clips and entries,
/// automation of deleted tracks). Tracks get new ids (a tree node can't keep its id in another doc), so every value
/// and key that names one is rewritten. The copy shares no history with the project it came from.
pub fn clean_song(src: &LoroDoc, keep_file: impl Fn(&str) -> bool) -> LoroResult<(LoroDoc, HashMap<String, String>)> {
    let doc = LoroDoc::new();
    let mut cp = Copy { doc: &doc, ids: Ids::new(), n: 0 };

    // Tracks first, in their order, so their ids are known before anything names them.
    let (from, to) = (src.get_tree("structure"), doc.get_tree("structure"));
    let mut nodes: Vec<(TreeID, TreeID)> = vec![];
    let mut walk: Vec<(TreeID, TreeParentId)> = from.roots().into_iter().rev().map(|n| (n, TreeParentId::Root)).collect();
    while let Some((node, parent)) = walk.pop() {
        if field(&from.get_meta(node)?, "deleted").is_some_and(|d| truthy(&d)) { continue; } // a deleted track, and what's in it
        let copy = to.create(parent)?;
        cp.ids.insert(node.to_string(), copy.to_string());
        nodes.push((node, copy));
        cp.step();
        walk.extend(from.children(node).unwrap_or_default().into_iter().rev().map(|n| (n, TreeParentId::Node(copy))));
    }
    for (node, copy) in &nodes { cp.map(&from.get_meta(*node)?, &to.get_meta(*copy)?, true)?; }

    let clips = src.get_map("clips");
    let live: HashSet<String> = clips.keys().map(|k| k.to_string()).filter(|id| match clips.get(id) {
        Some(ValueOrContainer::Container(Container::Map(c))) => {
            !field(&c, "deleted").is_some_and(|d| truthy(&d))
                && matches!(field(&c, "span"), Some(LoroValue::Map(s)) if matches!(s.get("t"), Some(LoroValue::String(t)) if cp.ids.contains_key(t.as_str())))
        }
        _ => false,
    }).collect();
    let LoroValue::Map(roots) = src.get_value() else { let ids = cp.ids; return Ok((doc, ids)) };
    let mut names: Vec<(&String, &LoroValue)> = roots.iter().collect();
    names.sort_by(|a, b| a.0.cmp(b.0));
    for (name, cid) in names {
        let LoroValue::Container(ContainerID::Root { container_type: kind, .. }) = cid else { continue };
        match (name.as_str(), kind) {
            (_, ContainerType::Tree) => {} // only `structure`, done above
            ("clips", _) => {
                let d = doc.get_map("clips");
                let mut ids: Vec<&String> = live.iter().collect();
                ids.sort();
                for id in ids {
                    if let Some(ValueOrContainer::Container(Container::Map(c))) = clips.get(id) { let m = d.insert_container(id, LoroMap::new())?; cp.map(&c, &m, true)?; }
                }
            }
            ("files", _) => {
                let (s, d) = (src.get_map("files"), doc.get_map("files"));
                let hashes: Vec<String> = s.keys().map(|k| k.to_string()).collect();
                for hash in hashes {
                    let Some(ValueOrContainer::Value(f)) = s.get(&hash) else { continue };
                    if matches!(&f, LoroValue::Null) || gone(&ValueOrContainer::Value(f.clone())) || !keep_file(&hash) { continue; }
                    d.insert(&hash, swap(&f, &cp.ids, None))?;
                    cp.step();
                }
            }
            ("autoPts" | "autoWr", _) => {
                // Points and write ranges of a deleted track's lanes stay behind.
                let (s, d) = (src.get_map(name.as_str()), doc.get_map(name.as_str()));
                let keys: Vec<String> = s.keys().map(|k| k.to_string()).collect();
                for k in keys {
                    match s.get(&k) {
                        Some(ValueOrContainer::Value(v)) => {
                            if matches!(&v, LoroValue::List(l) if matches!(l.first(), Some(LoroValue::String(r)) if dead_id(r, &cp.ids))) { continue; }
                            d.insert(&k, swap(&v, &cp.ids, None))?;
                        }
                        Some(ValueOrContainer::Container(c)) => cp.container(&c, At::Key(&d, &k), true)?,
                        None => {}
                    }
                    cp.step();
                }
            }
            // Delete Time's moves of the clips that come along.
            (n, ContainerType::Counter) if n.strip_prefix("dt:").is_some_and(|id| !live.contains(id)) => {}
            (n, kind) => {
                let to_name = swap_key(n, &cp.ids);
                match kind {
                    ContainerType::Map => cp.map(&src.get_map(n), &doc.get_map(to_name.as_str()), true)?,
                    ContainerType::List => {
                        let (s, d) = (src.get_list(n), doc.get_list(to_name.as_str()));
                        for i in 0..s.len() {
                            match s.get(i) {
                                Some(ValueOrContainer::Container(c)) => cp.container(&c, At::List(&d, i), true)?,
                                Some(ValueOrContainer::Value(v)) => d.insert(i, swap(&v, &cp.ids, None))?,
                                None => {}
                            }
                            cp.step();
                        }
                    }
                    ContainerType::MovableList => {
                        let (s, d) = (src.get_movable_list(n), doc.get_movable_list(to_name.as_str()));
                        for i in 0..s.len() {
                            match s.get(i) {
                                Some(ValueOrContainer::Container(c)) => cp.container(&c, At::Mov(&d, i), true)?,
                                Some(ValueOrContainer::Value(v)) => d.insert(i, swap(&v, &cp.ids, None))?,
                                None => {}
                            }
                            cp.step();
                        }
                    }
                    ContainerType::Text => cp.text(&src.get_text(n), &doc.get_text(to_name.as_str()))?,
                    ContainerType::Counter => cp.counter(&src.get_counter(n), &doc.get_counter(to_name.as_str()))?,
                    _ => {}
                }
            }
        }
    }
    cp.commit();
    let ids = cp.ids;
    Ok((doc, ids))
}

/// The project's comments for its clean copy: every comment, reply, resolve and delete is the sharer's (`me`), and
/// anything someone else did keeps them in `orig` ({id, name}). Clips and tracks they're on get their copies' ids.
pub fn clean_comments(src: &LoroDoc, ids: &HashMap<String, String>, me: &str, name_of: impl Fn(&str) -> Option<String>) -> LoroResult<LoroDoc> {
    let doc = LoroDoc::new();
    let mut cp = Copy { doc: &doc, ids: ids.clone(), n: 0 };
    let orig = |who: Option<&Value>| who.and_then(Value::as_str).filter(|w| !project::comments::is_me(w, me)).map(|w| json!({ "id": w, "name": name_of(w) }));
    let by_me = |v: &Value| match v { Value::Object(o) if o.contains_key("by") => { let mut o = o.clone(); o.insert("by".into(), json!(me)); Value::Object(o) } v => v.clone() };
    let (s, d) = (src.get_map("comments"), doc.get_map("comments"));
    let keys: Vec<String> = s.keys().map(|k| k.to_string()).collect();
    for id in keys {
        let Some(ValueOrContainer::Container(Container::Map(c))) = s.get(&id) else {
            continue;
        };
        if field(&c, "deleted").is_some_and(|x| truthy(&x)) {
            continue;
        } // a deleted comment stays behind
        // Its author first: the copy goes up in pieces, and the relay takes a new comment only with its sender as
        // author, in every piece.
        let m = d.insert_container(&id, LoroMap::new())?;
        m.insert("author", me)?;
        if let Some(o) = orig(field(&c, "author").map(|a| a.to_json_value()).as_ref()) { m.insert("orig", lv(&o))?; }
        let fields: Vec<String> = c.keys().map(|k| k.to_string()).collect();
        for k in fields {
            let Some(v) = c.get(&k) else { continue };
            match (k.as_str(), v) {
                ("author" | "reactions", _) => {} // likes were removed: old ones stay behind
                ("resolved" | "deleted", ValueOrContainer::Value(v)) => m.insert(&k, lv(&by_me(&v.to_json_value())))?,
                ("replies", ValueOrContainer::Container(Container::Map(r))) => {
                    let to = m.insert_container("replies", LoroMap::new())?;
                    let rids: Vec<String> = r.keys().map(|k| k.to_string()).collect();
                    for rid in rids {
                        let Some(ValueOrContainer::Value(x)) = r.get(&rid) else { continue };
                        let Value::Object(mut x) = x.to_json_value() else { continue };
                        if js_truthy(x.get("deleted")) { continue; }
                        if let Some(o) = orig(x.get("author")) { x.insert("orig".into(), o); }
                        x.insert("author".into(), json!(me));
                        x.insert("deleted".into(), Value::Null);
                        to.insert(&rid, lv(&swap_json(&Value::Object(x), &cp.ids, None)))?;
                        cp.step();
                    }
                }
                (_, ValueOrContainer::Container(c)) => cp.container(&c, At::Key(&m, &k), false)?,
                (_, ValueOrContainer::Value(v)) => m.insert(&k, swap(&v, &cp.ids, Some(&k)))?,
            }
            cp.step();
        }
    }
    // Only `comments`: the relay takes nothing else in a comments doc.
    cp.commit();
    Ok(doc)
}

// ---------- putting it online ----------

/// The services, as Put Online reaches them. `transport` is the relay's socket (tests swap it).
#[derive(Clone)]
pub struct Net {
    pub api: Api,
    pub edge: Edge,
    pub relay: String,
    /// The `Origin` the relay expects (the web's address).
    pub origin: Option<String>,
    pub credentials: Credentials,
    pub transport: Arc<dyn Transport>,
    /// How long the doc may take to reach the relay.
    pub wait: Duration,
}

impl Net {
    pub fn of(site: &Site, credentials: Credentials) -> Net {
        Net {
            api: Api::new(site.api.clone(), credentials.clone()), edge: Edge::new(site.media.clone()), relay: site.relay.clone(), origin: Some(site.web.clone()),
            credentials, transport: Arc::new(sync::WsTransport), wait: Duration::from_secs(120),
        }
    }
}

/// Why a project didn't go online, in the web's words.
#[derive(Clone, Debug, PartialEq)]
pub enum PutError {
    /// No connection, or the services didn't answer.
    Offline,
    /// The api turned it away: "waitlist", or its reason.
    Refused(String),
    /// Something here: the doc couldn't be copied, a file changed.
    Failed(String),
}

impl PutError {
    pub(crate) fn of(e: sync::Error) -> PutError {
        match e {
            sync::Error::Http { status, message } if status != 401 && status < 500 => PutError::Refused(message),
            sync::Error::NeedReload => PutError::Failed("This Togeda is older than its services. Update Togeda, then share.".into()),
            sync::Error::Io(e) => PutError::Failed(e),
            _ => PutError::Offline,
        }
    }
    pub fn text(&self) -> String {
        match self {
            PutError::Offline => "There's no connection now. The project stays on this computer; try Share again when there is.".into(),
            PutError::Refused(r) if r == "waitlist" => "You're on the waitlist, so projects can't go online yet. This one stays on this computer, and you can keep working on it.".into(),
            PutError::Refused(r) if r.is_empty() => "Togeda didn't take the project.".into(),
            PutError::Refused(r) => format!("Togeda didn't take the project: {r}."),
            PutError::Failed(e) => format!("Couldn't put the project online: {e}"),
        }
    }
}

/// What to put online.
#[derive(Clone, Debug)]
pub struct PutOpts {
    /// The project's id on this computer.
    pub project: String,
    pub name: String,
    /// "Include history": the project itself goes up. Off: a clean copy with a new id.
    pub history: bool,
    /// Project Audio files nothing plays that the person ticked (a clean copy only).
    pub keep: Vec<String>,
    /// The project's named versions (sent with the history).
    pub versions: Vec<project::types::LocalVersion>,
    /// The new project's id when a clean copy goes up.
    pub new_id: String,
    /// The plug-in settings this computer holds, by hash: the ones the sent project's inserts use go up with it.
    pub states: std::collections::BTreeMap<String, Vec<u8>>,
}

/// The clean copy's docs as they went up, for the caller to make the copy a project on this computer
/// (`share_copy::place`).
#[derive(Clone, Default)]
pub struct Clean {
    pub song: Option<LoroDoc>,
    pub comments: Option<LoroDoc>,
}
impl std::fmt::Debug for Clean {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "Clean {{ song: {}, comments: {} }}", self.song.is_some(), self.comments.is_some()) }
}

/// How it went.
#[derive(Clone, Debug, Default)]
pub struct Online {
    /// The clean copy's docs (None when the project itself went up with its history).
    pub copy: Clean,
    /// The online project's id: the project's own with its history, the copy's otherwise.
    pub id: String,
    /// Audio files sent or already there.
    pub sent: usize,
    /// Names of files that didn't go up: not in Audio Files, or the server refused them.
    pub left: Vec<String>,
}

impl Online {
    /// The sheet's line after Put Online.
    pub fn line(&self) -> String {
        match self.left.len() {
            0 => "The project is online.".into(),
            1 => format!("The project is online. 1 audio file didn't go up: {}.", self.left[0]),
            n => format!("The project is online. {n} audio files didn't go up: {}{}.", self.left[..n.min(5)].join(", "), if n > 5 { format!(" and {} more", n - 5) } else { String::new() }),
        }
    }
}

/// The doc's whole content as text, to look for hashes in.
fn deep_text(doc: &LoroDoc) -> String { doc.get_deep_value().to_json_value().to_string() }

/// A fork of the comments doc with this person's own offline comments (author "" or an older build's "gpui") made
/// theirs, written as the doc's own peer so the claim goes up in the same update as the comment it fixes (the relay
/// judges each update by what the doc holds after it).
fn claimed(c: &LoroDoc, me: &str) -> LoroDoc {
    let f = c.fork();
    let _ = f.set_peer_id(c.peer_id());
    project::comments::claim_comments(&f, me, |_| true);
    f
}

/// Sends `doc` to the project's room and waits until the relay has all of it.
async fn seed(net: &Net, project: &str, kind: DocKind, doc: LoroDoc) -> Result<(), PutError> {
    let mut o = RelayOptions::new(project, net.relay.clone(), net.credentials.clone());
    o.doc = kind;
    o.origin = net.origin.clone();
    // Edits that came from the file or from other people on this computer go up as this person's (web adoptPeers).
    o.adopted_peers = own_peers(&doc);
    let client = RelayClient::spawn(doc, o, net.transport.clone());
    let mut status = client.watch_status();
    let joined = tokio::time::timeout(net.wait, async {
        loop {
            let s = status.borrow().clone();
            if s.joined { return Ok(()); }
            if s.stale { return Err(PutError::of(sync::Error::NeedReload)); }
            if let Some(p) = s.problem { return Err(PutError::Refused(p)); }
            if status.changed().await.is_err() { return Err(PutError::Offline); }
        }
    }).await.unwrap_or(Err(PutError::Offline));
    let joined_ok = joined.is_ok();
    let mut sent = match joined { Ok(()) => client.flush(net.wait).await.map_err(|_| PutError::Offline), Err(e) => Err(e) };
    // A refusal clears what was pending, so the flush settles Ok: the status says it didn't go up.
    if let Some(p) = status.borrow().problem.clone() { if sent.is_ok() || joined_ok { sent = Err(PutError::Refused(p)); } }
    client.close(Duration::from_secs(1)).await;
    sent
}

/// Put Online and Share. `song` and `comments` are the project's docs as they are now (forks: nothing is written to
/// them), `plan` what `plan()` found. `say` gets each step in words. Nothing on this computer changes here; the
/// caller notes the result in the app's state (`without_local`, `with_shared`).
pub async fn put_online(net: &Net, song: &LoroDoc, comments: Option<&LoroDoc>, plan: &SharePlan, o: &PutOpts, say: impl Fn(String)) -> Result<Online, PutError> {
    say("Putting online…".into());
    // The sharer's id: the copy's comments are theirs.
    let me = net.api.me().await.map_err(PutError::of)?;
    let (id, doc, notes, files) = if o.history {
        (o.project.clone(), song.fork(), comments.map(|c| claimed(c, &me.id)), plan.all())
    } else {
        let keep = &o.keep;
        let played = played_audio(&clean_song(song, |_| true).map_err(|e| PutError::Failed(e.to_string()))?.0);
        let (doc, ids) = clean_song(song, |h| played.contains(h) || keep.iter().any(|k| k == h)).map_err(|e| PutError::Failed(e.to_string()))?;
        let notes = comments.map(|c| clean_comments(c, &ids, &me.id, |_| None)).transpose().map_err(|e| PutError::Failed(e.to_string()))?;
        (o.new_id.clone(), doc, notes, plan.sent(keep))
    };
    match net.api.create_project(&NewProject { name: o.name.clone(), id: Some(id.clone()), genesis: Some("client".into()), only: None }).await {
        Ok(_) => {}
        Err(sync::Error::Http { status: 409, .. }) if o.history => {} // an earlier try already made it
        Err(e) => return Err(PutError::of(e)),
    }
    say("Sending the project…".into());
    // What the window will hold when it moves to the copy: forks, as they were when the relay had them.
    let kept = (!o.history).then(|| (doc.fork(), notes.as_ref().map(LoroDoc::fork)));
    let sent_doc = doc.fork();
    seed(net, &id, DocKind::Project, doc).await?;
    if let Some(n) = notes.filter(|n| !n.get_map("comments").is_empty()) { seed(net, &id, DocKind::Comments, n).await?; }

    let mut out = Online { id: id.clone(), ..Default::default() };
    if let Some((song, comments)) = kept { out.copy = Clean { song: Some(song), comments }; }
    let label = |f: &ShareFile| if f.name.is_empty() { "Untitled".to_string() } else { f.name.clone() };
    let (here, away): (Vec<&ShareFile>, Vec<&ShareFile>) = files.into_iter().partition(|f| f.path.is_some());
    out.left.extend(away.iter().map(|f| label(f)));
    if !here.is_empty() {
        let claims: Vec<FileClaim> = here.iter().map(|f| FileClaim { name: Some(f.name.clone()).filter(|n| !n.is_empty()), ..FileClaim::audio(f.hash.clone(), f.size as i64) }).collect();
        let answers = net.api.blobs_check(&id, &claims).await.map_err(PutError::of)?;
        for (i, f) in here.iter().enumerate() {
            match answers.get(&f.hash) {
                Some(ClaimAnswer::Have) => out.sent += 1,
                Some(ClaimAnswer::Upload { upload, token, multipart, part_size, .. }) => {
                    say(format!("Sending audio: {} of {} ({})", i + 1, here.len(), label(f)));
                    let path = f.path.as_deref().unwrap_or(Path::new(""));
                    net.edge.upload(upload, token, *multipart, *part_size, path, f.size).await.map_err(PutError::of)?;
                    net.api.blobs_complete(&f.hash, upload, Some(token)).await.map_err(PutError::of)?;
                    out.sent += 1;
                }
                _ => out.left.push(label(f)),
            }
        }
    }
    // The plug-in settings its inserts point at (the ones the sent doc names) go up under the project's id. One the
    // server doesn't take now goes at the window's next look (online.rs).
    if !o.states.is_empty() {
        let named = deep_text(&sent_doc);
        let used: Vec<(String, Vec<u8>)> = o.states.iter().filter(|(h, _)| named.contains(h.as_str())).map(|(h, b)| (h.clone(), b.clone())).collect();
        crate::media_sync::put_states(net, &id, used).await;
    }
    // The named versions go with the history, each as the project was then (its version vector), as a version
    // saved offline does. One the server doesn't take is left: the project is online either way.
    if o.history {
        for v in o.versions.iter().filter(|v| !v.deleted && v.kind == "named") {
            let new = NewVersion { name: v.name.clone().unwrap_or_default(), id: Some(v.id.clone()), at: Some(v.at), vv: Some(v.vv.clone()), ..Default::default() };
            let _ = net.api.create_version(&id, &new).await;
        }
    }
    Ok(out)
}

// ---------- the sheet's two asks: where the project stands, and Put Online with what this computer notes ----------

pub fn is_uuid(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

/// A new project id (a random UUID, version 4).
pub fn new_id() -> String {
    let h = applink::link::nonce();
    let variant = ["8", "9", "a", "b"][usize::from_str_radix(&h[16..17], 16).unwrap_or(0) & 3];
    format!("{}-{}-4{}-{variant}{}-{}", &h[..8], &h[8..12], &h[13..16], &h[17..20], &h[20..32])
}

/// Where the open project stands, for the Share sheet.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    SignedOut,
    /// Only on this computer. `locked`: Lock to This Mac is on.
    Local { locked: bool },
    /// Online as `id` (the project itself, or the clean copy shared from it), with its people and link.
    Online { id: String, info: sync::api::ProjectInfo },
}

/// Reads the app's session and asks the api about the project. `Err` is the sentence for the sheet.
pub async fn standing(client: &applink::Client, site: &Site, project: &str) -> Result<Standing, String> {
    let state = client.app_state().await.map_err(|_| "Sharing needs the Togeda app, which isn't answering. Try again in a moment.".to_string())?;
    let signed = site.dev_user.is_some() || site.session_key().and_then(|k| state.get(&k)).and_then(|v| Session::parse(v)).is_some();
    if !signed { return Ok(Standing::SignedOut); }
    let locked = is_locked(state.get(LOCAL_KEY).map(String::as_str), project) || crate::mac_lock::is_locked(&crate::session::default_data_dir(), project);
    let local = Standing::Local { locked };
    // A review-only entry on the server is not the project online: it stays here until Put Online with history.
    if is_review_only(state.get(REVIEW_KEY).map(String::as_str), project) {
        return Ok(local);
    }
    let id = shared_as(state.get(SHARED_KEY).map(String::as_str), project)
        .unwrap_or_else(|| project.to_string());
    if !is_uuid(&id) {
        return Ok(local);
    }
    match Api::new(site.api.clone(), credentials(client, site))
        .project(&id)
        .await
    {
        Ok(info) => Ok(Standing::Online { id, info }),
        Err(sync::Error::Http { status: 401, .. }) => Ok(Standing::SignedOut),
        Err(sync::Error::Http { status: 403 | 404, .. }) => Ok(local),
        Err(sync::Error::Network(_)) => Err("Can't open sharing while offline. Check your connection and try again.".into()),
        Err(_) => Err("Couldn't open sharing. Try again in a moment.".into()),
    }
}

// ---------- the open window in its rooms (sync/client.ts) ----------

/// The two rooms an online project's window joins, as this person: its project and its comments.
pub struct Rooms {
    pub song: RelayOptions,
    pub comments: RelayOptions,
}

/// One room of `project` on `site`. The project's room carries the person's presence (`user`: the name the web's
/// toolbar shows); the comments room has none of its own.
pub fn room(site: &Site, project: &str, kind: DocKind, credentials: Credentials, user: &str) -> RelayOptions {
    let mut o = RelayOptions::new(project, site.relay.clone(), credentials);
    o.doc = kind;
    o.origin = Some(site.web.clone());
    if kind == DocKind::Project { o.presence = json!({ "user": user }); }
    o
}

/// Edits in `doc` from earlier sessions on this computer (a new peer each time the project opens) go up as this
/// person's (web adoptPeers); a peer the relay already has in full sends nothing.
pub fn own_peers(doc: &LoroDoc) -> Vec<loro::PeerID> {
    sync::relay::peers_of(doc).into_iter().filter(|p| *p != doc.peer_id()).collect()
}

/// The peers the old web window (and a browser's kv) wrote this project with: `peers`, `retired` and `adopted` in
/// `<data>/Docs/<doc>/kv.json` (docs/dev/doc-store.md). `doc` is the project's id, or `<id>-comments`. Empty when
/// there is no such file.
pub fn kv_peers(data_dir: &Path, doc: &str) -> Vec<loro::PeerID> {
    if doc.is_empty() || !doc.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') { return vec![]; }
    let Some(v) = std::fs::read(data_dir.join("Docs").join(doc).join("kv.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return vec![] };
    let mut out: Vec<loro::PeerID> = vec![];
    for key in ["peers", "retired", "adopted"] {
        for p in v.get(key).and_then(Value::as_array).into_iter().flatten() {
            let id = p.as_str().and_then(|s| s.parse().ok()).or_else(|| p.as_u64());
            if let Some(id) = id && !out.contains(&id) { out.push(id); }
        }
    }
    out
}

/// The peers this computer writes `doc` with (`<id>` or `<id>-comments`): the old window's kv.json lists plus the
/// ones the native editor recorded (`record_own_peer`).
pub fn own_peer_set(data_dir: &Path, doc: &str) -> HashSet<loro::PeerID> { kv_peers(data_dir, doc).into_iter().collect() }

/// Adds `peer` to `peers` in `<data>/Docs/<doc>/kv.json` (the file keeps every other key as it was; the old window
/// and the doc store read the same list). Nothing is written when it is there already.
pub fn record_own_peer(data_dir: &Path, doc: &str, peer: loro::PeerID) -> std::io::Result<()> {
    if doc.is_empty() || !doc.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') { return Ok(()); }
    let dir = data_dir.join("Docs").join(doc);
    let file = dir.join("kv.json");
    let mut v: Value = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
    let id = peer.to_string();
    let list = v.as_object_mut().unwrap().entry("peers").or_insert_with(|| json!([]));
    let Some(arr) = list.as_array_mut() else { return Ok(()) };
    if arr.iter().any(|p| p.as_str() == Some(id.as_str()) || p.as_u64() == Some(peer)) { return Ok(()); }
    arr.push(json!(id));
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join("kv.json.tmp");
    std::fs::write(&tmp, v.to_string())?;
    std::fs::rename(&tmp, &file)
}

/// The peers of `doc` (named `name` in the doc store) that are this computer's, except the one writing now: what the
/// relay client sends as this person's. A collaborator's ops in the doc are never adopted (CD-55).
pub fn own_peers_in(doc: &LoroDoc, data_dir: &Path, name: &str) -> Vec<loro::PeerID> {
    let mine = own_peer_set(data_dir, name);
    sync::relay::peers_of(doc).into_iter().filter(|p| *p != doc.peer_id() && mine.contains(p)).collect()
}

/// When `project` is online under its own id and this person can open it: its rooms. None when signed out, only on
/// this computer, shared as a clean copy (the copy is another project), offline or refused.
pub async fn rooms(client: &applink::Client, site: &Site, project: &str) -> Option<Rooms> {
    match standing(client, site, project).await {
        Ok(Standing::Online { id, .. }) if id == project => {}
        _ => return None,
    }
    let user = match &site.dev_user {
        Some(u) => u.clone(),
        None => session(client, site).await.map(|s| if s.name.is_empty() { s.email } else { s.name }).unwrap_or_default(),
    };
    let c = credentials(client, site);
    Some(Rooms { song: room(site, project, DocKind::Project, c.clone(), &user), comments: room(site, project, DocKind::Comments, c, &user) })
}

/// Put Online and Share from the app: `put_online`, then what this computer notes about it in the app's state (a
/// project that went up with its history is off the projects-on-this-Mac list; a clean copy is noted as this
/// project's online copy, so Share opens its people and link from now on).
pub async fn put_online_from_app(client: &applink::Client, site: &Site, song: &LoroDoc, comments: Option<&LoroDoc>, plan: &SharePlan, o: &PutOpts, say: impl Fn(String)) -> Result<Online, PutError> {
    if o.history && !is_uuid(&o.project) { return Err(PutError::Failed("This project's file has no id of its own. Untick Include history to share a copy.".into())); }
    // Locked since the sheet opened, here or in the app's folder list: nothing goes up.
    let now = client.app_state().await.map_err(|_| PutError::Failed("Sharing needs the Togeda app, which isn't answering. Try again in a moment.".into()))?;
    if is_locked(now.get(LOCAL_KEY).map(String::as_str), &o.project) || crate::mac_lock::is_locked(&crate::session::default_data_dir(), &o.project) {
        return Err(PutError::Failed(LOCKED_TEXT.into()));
    }
    let online = put_online(&Net::of(site, credentials(client, site)), song, comments, plan, o, say).await?;
    // Only a state read whole is written back (a failed read never replaces the app's lists with one entry).
    let state = match client.app_state().await { Ok(s) => s, Err(_) => match client.app_state().await { Ok(s) => s, Err(_) => return Ok(online) } };
    let get = |k: &str| state.get(k).map(String::as_str);
    if o.history {
        if let Some(list) = without_local(get(LOCAL_KEY), &o.project) {
            let _ = client.app_state_set(LOCAL_KEY, Some(list)).await;
        }
        if let Some(list) = without_review_only(get(REVIEW_KEY), &o.project) {
            let _ = client.app_state_set(REVIEW_KEY, Some(list)).await;
        }
    } else {
        let _ = client.app_state_set(SHARED_KEY, Some(with_shared(get(SHARED_KEY), &o.project, &online.id))).await;
    }
    Ok(online)
}

#[cfg(test)]
#[path = "share_tests.rs"]
mod tests;
