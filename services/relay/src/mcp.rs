//! MCP server (Model Context Protocol, Streamable HTTP, stateless JSON
//! replies) at `POST /mcp`, so AI assistants such as Claude can read and
//! write a project's comments for the signed-in user.
//!
//! Sign-in is OAuth 2.1 with Supabase as the authorization server: an
//! unauthenticated call gets 401 with `WWW-Authenticate` pointing at
//! `/.well-known/oauth-protected-resource`, which names Supabase Auth. Its
//! access tokens are ordinary Supabase user JWTs, so `Auth::identify` and
//! `Auth::role` apply unchanged. Dev (no SUPABASE_URL): `X-Dev-User`.
//!
//! Reads and writes go through the loaded rooms, so a comment from an
//! assistant reaches open browsers at once and passes the same CD-90 rules
//! as one typed in the app.

use std::collections::{HashMap, HashSet};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine;
use loro::{Container, LoroDoc, LoroMap, LoroValue, ValueOrContainer};
use serde_json::{json, Map, Value};
use tokio::sync::oneshot;

use crate::room::{DocKind, RoomMsg};
use crate::Shared;
use common::auth::{self, Role};

const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const PPQ: f64 = 960.0;
const MAX_BODY: usize = 4000;

/// Shown to the assistant once, at `initialize`.
const INSTRUCTIONS: &str = "Comments on browser DAW projects. Positions are bar.beat.sixteenth \
(\"9.3.1\", bars and beats count from 1) or minutes:seconds (\"1:23.5\"). Start with \
list_projects, then list_comments. You act as the signed-in user with their role in each \
project: viewers only read, commenters resolve only their own threads.";

// ---------- HTTP ----------

/// `GET /.well-known/oauth-protected-resource[/mcp]` (RFC 9728).
pub async fn resource_metadata(State(app): State<Shared>, headers: HeaderMap) -> Response {
    let mut meta = json!({
        "resource": format!("{}/mcp", base_url(&headers)),
        "bearer_methods_supported": ["header"],
        "resource_name": "Browser DAW",
    });
    if let Some(issuer) = app.auth.issuer() {
        meta["authorization_servers"] = json!([issuer]);
    }
    Json(meta).into_response()
}

/// `GET /mcp`: no server-to-client stream; everything is request and reply.
pub async fn get() -> StatusCode {
    StatusCode::METHOD_NOT_ALLOWED
}

/// `POST /mcp`: one JSON-RPC message per request.
pub async fn post(State(app): State<Shared>, headers: HeaderMap, body: Bytes) -> Response {
    // DNS rebinding guard: a browser's Origin must be ours. Assistants call
    // from servers and send none.
    if let Some(origin) = headers.get("origin").and_then(|v| v.to_str().ok()) {
        if !app.origins.is_empty() && !app.origins.iter().any(|o| o == origin) {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    let dev_user = headers.get("x-dev-user").and_then(|v| v.to_str().ok());
    let user = if token.is_empty() && !app.auth.is_dev() {
        Err("sign-in required".to_string())
    } else {
        app.auth.identify(&app.db, dev_user, token).await
    };
    let user = match user {
        Ok(u) => u,
        Err(e) => {
            tracing::info!("mcp sign-in refused: {e}");
            let challenge = format!(
                "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource/mcp\"",
                base_url(&headers)
            );
            return (
                StatusCode::UNAUTHORIZED,
                [(header::WWW_AUTHENTICATE, challenge)],
                Json(json!({ "error": "invalid_token", "error_description": e })),
            )
                .into_response();
        }
    };
    let Ok(req) = serde_json::from_slice::<Value>(&body) else {
        return Json(rpc_error(Value::Null, -32700, "parse error")).into_response();
    };
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or(json!({}));
    let Some(id) = id else {
        // Notifications and replies to us need no answer.
        return StatusCode::ACCEPTED.into_response();
    };
    let reply = match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or("");
            let version = PROTOCOLS
                .iter()
                .find(|v| **v == asked)
                .unwrap_or(&PROTOCOLS[0]);
            rpc_ok(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "browser-daw", "version": common::VERSION },
                    "instructions": INSTRUCTIONS,
                }),
            )
        }
        "ping" => rpc_ok(id, json!({})),
        "tools/list" => rpc_ok(id, json!({ "tools": tools() })),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let result = match call(&app, &user, name, &args).await {
                Ok(v) => json!({
                    "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }],
                    "structuredContent": v,
                }),
                Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
            };
            rpc_ok(id, result)
        }
        _ => rpc_error(id, -32601, "method not found"),
    };
    Json(reply).into_response()
}

/// This server's public origin, as the caller reached it (Railway's proxy
/// sets X-Forwarded-Proto).
fn base_url(headers: &HeaderMap) -> String {
    let h = |k: &str| headers.get(k).and_then(|v| v.to_str().ok());
    let host = h("x-forwarded-host").or(h("host")).unwrap_or("localhost");
    let proto = h("x-forwarded-proto").unwrap_or(
        if host.starts_with("localhost") || host.starts_with("127.") {
            "http"
        } else {
            "https"
        },
    );
    format!("{proto}://{host}")
}

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

// ---------- Tools ----------

fn tools() -> Value {
    let project = json!({ "type": "string", "description": "Project id from list_projects" });
    let read_only = json!({ "readOnlyHint": true });
    json!([
        {
            "name": "list_projects",
            "title": "List projects",
            "description": "Projects the user can open, newest edit first, with their role in each.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read_only,
        },
        {
            "name": "get_project",
            "title": "Get project",
            "description": "Tempo, time signature, tracks with their clips, and markers, with positions as bar.beat.sixteenth.",
            "inputSchema": { "type": "object", "properties": { "project": project }, "required": ["project"] },
            "annotations": read_only,
        },
        {
            "name": "list_comments",
            "title": "List comments",
            "description": "Comment threads in timeline order: position, track and clip, author, text and replies.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": project,
                    "status": { "type": "string", "enum": ["open", "resolved", "all"], "description": "Default open" },
                },
                "required": ["project"],
            },
            "annotations": read_only,
        },
        {
            "name": "add_comment",
            "title": "Add comment",
            "description": "Starts a comment thread at a position on the timeline, optionally on a track or clip. A comment on a clip moves with the clip.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": project,
                    "body": { "type": "string", "description": "Comment text, up to 4000 characters" },
                    "position": { "type": "string", "description": "bar.beat.sixteenth like \"9\" or \"9.3\", or minutes:seconds like \"1:23.5\". Default: start of the clip, else 1.1.1" },
                    "track": { "type": "string", "description": "Track name or id" },
                    "clip": { "type": "string", "description": "Clip name or id" },
                },
                "required": ["project", "body"],
            },
        },
        {
            "name": "reply_to_comment",
            "title": "Reply to comment",
            "description": "Adds a reply to a comment thread.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": project,
                    "comment": { "type": "string", "description": "Thread id from list_comments" },
                    "body": { "type": "string" },
                },
                "required": ["project", "comment", "body"],
            },
        },
        {
            "name": "resolve_comment",
            "title": "Resolve comment",
            "description": "Marks a thread resolved, or reopens it with resolved false. Commenters can only resolve their own threads.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": project,
                    "comment": { "type": "string", "description": "Thread id from list_comments" },
                    "resolved": { "type": "boolean", "description": "Default true" },
                },
                "required": ["project", "comment"],
            },
            "annotations": { "idempotentHint": true },
        },
    ])
}

async fn call(app: &Shared, user: &str, name: &str, args: &Value) -> Result<Value, String> {
    if name == "list_projects" {
        return list_projects(app, user).await;
    }
    let project = args["project"].as_str().unwrap_or("").to_string();
    if !auth::is_uuid(&project) {
        return Err("project must be a project id from list_projects".into());
    }
    let role = app
        .auth
        .role(&app.db, &project, Some(user), None)
        .await?
        .ok_or("no access to this project")?;
    match name {
        "get_project" => get_project(app, &project, role).await,
        "list_comments" => list_comments(app, &project, args).await,
        "add_comment" | "reply_to_comment" | "resolve_comment" => {
            if !role.comments() {
                return Err("you can only view this project".into());
            }
            match name {
                "add_comment" => add_comment(app, &project, user, role, args).await,
                "reply_to_comment" => reply(app, &project, user, role, args).await,
                _ => resolve(app, &project, user, role, args).await,
            }
        }
        _ => Err(format!("unknown tool {name}")),
    }
}

async fn list_projects(app: &Shared, user: &str) -> Result<Value, String> {
    let rows: Vec<(String, String, i64, String, String)> = sqlx::query_as(
        "select p.id::text, p.name, (extract(epoch from p.edited_at) * 1000)::bigint,
                coalesce(m.role::text, case l.mode when 'edit' then 'editor'
                         when 'comment' then 'commenter' else 'viewer' end),
                (select coalesce(nullif(u.name, ''), split_part(u.email, '@', 1)) from users u where u.id = p.owner)
         from projects p
         left join members m on m.project = p.id and m.\"user\" = $1::uuid
         left join link_users lu on lu.project = p.id and lu.\"user\" = $1::uuid
         left join share_links l on l.project = p.id and l.mode <> 'off' and lu.\"user\" is not null
         where (m.\"user\" is not null or l.project is not null) and p.trashed_at is null
         order by p.edited_at desc
         limit 200",
    )
    .bind(user)
    .fetch_all(&app.db)
    .await
    .map_err(|e| e.to_string())?;
    let projects: Vec<Value> = rows
        .into_iter()
        .map(|(id, name, edited, role, owner)| {
            json!({ "id": id, "name": name, "role": role, "owner": owner, "edited": iso(edited as f64) })
        })
        .collect();
    Ok(json!({ "projects": projects }))
}

// ---------- Reading the docs ----------

/// A clip as the comments tools see it; ticks.
struct Clip {
    track: String,
    start: f64,
    len: f64,
    name: String,
    gone: bool,
}

/// What the comments tools need from the project doc.
struct Song {
    bpm: f64,
    sig: (f64, f64),
    tracks: Vec<(String, String)>,
    clips: HashMap<String, Clip>,
    markers: Vec<(f64, String)>,
}

impl Song {
    fn read(doc: &LoroDoc) -> Song {
        let meta = json(doc.get_map("meta").get_deep_value());
        let bpm = meta["bpm"].as_f64().unwrap_or(120.0);
        let rate = meta["rate"].as_f64().unwrap_or(48000.0);
        let sig = (
            meta["sig"][0].as_f64().unwrap_or(4.0),
            meta["sig"][1].as_f64().unwrap_or(4.0),
        );
        let tree = doc.get_tree("structure");
        let mut tracks = Vec::new();
        for id in tree.roots() {
            let Ok(data) = tree.get_meta(id) else {
                continue;
            };
            let d = json(data.get_deep_value());
            if d["kind"] != "audio" || truthy(&d["deleted"]) {
                continue;
            }
            tracks.push((
                id.to_string(),
                d["name"].as_str().unwrap_or("Track").to_string(),
            ));
        }
        let mut clips = HashMap::new();
        if let Value::Object(all) = json(doc.get_map("clips").get_deep_value()) {
            for (id, c) in all {
                let span = &c["span"];
                let frames = span["n"].as_f64().unwrap_or(0.0);
                clips.insert(
                    id,
                    Clip {
                        track: span["t"].as_str().unwrap_or("").to_string(),
                        start: span["s"].as_f64().unwrap_or(0.0),
                        len: frames / rate * (bpm / 60.0) * PPQ,
                        name: c["name"].as_str().unwrap_or("").to_string(),
                        gone: truthy(&c["deleted"]) || c["kind"] != "audio",
                    },
                );
            }
        }
        let mut markers: Vec<(f64, String)> = match json(doc.get_map("markers").get_deep_value()) {
            Value::Object(all) => all
                .values()
                .filter_map(|m| {
                    Some((
                        m["tick"].as_f64()?,
                        m["name"].as_str().unwrap_or("").to_string(),
                    ))
                })
                .collect(),
            _ => vec![],
        };
        markers.sort_by(|a, b| a.0.total_cmp(&b.0));
        Song {
            bpm,
            sig,
            tracks,
            clips,
            markers,
        }
    }

    fn ticks_per_bar(&self) -> f64 {
        PPQ * 4.0 * self.sig.0 / self.sig.1
    }

    /// bar.beat.sixteenth, as the app's position display shows it.
    fn bars(&self, t: f64) -> String {
        let (tpb, beat) = (self.ticks_per_bar(), PPQ * 4.0 / self.sig.1);
        let t = t.max(0.0);
        let bar = (t / tpb).floor() + 1.0;
        let b = ((t % tpb) / beat).floor() + 1.0;
        let six = ((t % beat) / (beat / 4.0)).floor() + 1.0;
        format!("{bar}.{b}.{six}")
    }

    fn clock(&self, t: f64) -> String {
        let s = t / PPQ * (60.0 / self.bpm);
        format!("{}:{:05.2}", (s / 60.0).floor(), s % 60.0)
    }

    /// Parses "9", "9.3", "9.3.2" or "1:23.5" into ticks.
    fn parse(&self, p: &str) -> Result<f64, String> {
        let bad = || {
            format!(
                "bad position {p:?}: use bar.beat like \"9.3\" or minutes:seconds like \"1:23.5\""
            )
        };
        let p = p.trim();
        if let Some((m, s)) = p.split_once(':') {
            let m: f64 = m.parse().map_err(|_| bad())?;
            let s: f64 = s.parse().map_err(|_| bad())?;
            return Ok(((m * 60.0 + s) * self.bpm / 60.0 * PPQ).round().max(0.0));
        }
        let parts: Vec<f64> = p
            .split('.')
            .map(|x| x.parse::<f64>().map_err(|_| bad()))
            .collect::<Result<_, _>>()?;
        if parts.is_empty() || parts.len() > 3 || parts.iter().any(|x| *x < 1.0 || x.fract() != 0.0)
        {
            return Err(bad());
        }
        let beat = PPQ * 4.0 / self.sig.1;
        let get = |i: usize| parts.get(i).copied().unwrap_or(1.0) - 1.0;
        Ok(get(0) * self.ticks_per_bar() + get(1) * beat + get(2) * beat / 4.0)
    }

    fn track_name(&self, id: &str) -> Option<&str> {
        self.tracks
            .iter()
            .find(|(t, _)| t == id)
            .map(|(_, n)| n.as_str())
    }

    fn find_track(&self, q: &str) -> Result<String, String> {
        let q = q.trim();
        self.tracks
            .iter()
            .find(|(id, n)| id == q || n.eq_ignore_ascii_case(q))
            .map(|(id, _)| id.clone())
            .ok_or_else(|| format!("no track {q:?}; tracks: {}", self.track_list()))
    }

    fn track_list(&self) -> String {
        let names: Vec<&str> = self.tracks.iter().map(|(_, n)| n.as_str()).collect();
        names.join(", ")
    }
}

async fn read_doc<T: Send + 'static>(
    app: &Shared,
    project: &str,
    kind: DocKind,
    f: impl FnOnce(&LoroDoc) -> T + Send + 'static,
) -> Result<T, String> {
    let room = app.room(project, kind).await?;
    let (tx, rx) = oneshot::channel();
    room.send(RoomMsg::Read {
        read: Box::new(move |doc| {
            let _ = tx.send(f(doc));
        }),
    })
    .map_err(|_| "project closed, try again")?;
    rx.await.map_err(|_| "project closed, try again".into())
}

async fn edit_comments(
    app: &Shared,
    project: &str,
    user: &str,
    role: Role,
    f: impl FnOnce(&LoroMap) -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    let room = app.room(project, DocKind::Comments).await?;
    let (done, rx) = oneshot::channel();
    room.send(RoomMsg::Edit {
        user: user.to_string(),
        role,
        edit: Box::new(move |doc| f(&doc.get_map("comments"))),
        done,
    })
    .map_err(|_| "project closed, try again")?;
    rx.await
        .map_err(|_| "project closed, try again".to_string())?
}

fn comments_json(doc: &LoroDoc) -> Map<String, Value> {
    match json(doc.get_map("comments").get_deep_value()) {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

async fn get_project(app: &Shared, project: &str, role: Role) -> Result<Value, String> {
    let name: String = sqlx::query_scalar("select name from projects where id = $1::uuid")
        .bind(project)
        .fetch_one(&app.db)
        .await
        .map_err(|e| e.to_string())?;
    let song = read_doc(app, project, DocKind::Project, Song::read).await?;
    let tracks: Vec<Value> = song
        .tracks
        .iter()
        .map(|(id, n)| {
            let mut clips: Vec<(&String, &Clip)> = song
                .clips
                .iter()
                .filter(|(_, c)| c.track == *id && !c.gone)
                .collect();
            clips.sort_by(|a, b| a.1.start.total_cmp(&b.1.start));
            let clips: Vec<Value> = clips
                .into_iter()
                .map(|(cid, c)| {
                    json!({ "id": cid, "name": c.name, "start": song.bars(c.start), "end": song.bars(c.start + c.len) })
                })
                .collect();
            json!({ "id": id, "name": n, "clips": clips })
        })
        .collect();
    let markers: Vec<Value> = song
        .markers
        .iter()
        .map(|(t, n)| json!({ "name": n, "position": song.bars(*t) }))
        .collect();
    Ok(json!({
        "id": project, "name": name, "role": role.as_str(),
        "bpm": song.bpm, "timeSignature": format!("{}/{}", song.sig.0, song.sig.1),
        "tracks": tracks, "markers": markers,
    }))
}

async fn list_comments(app: &Shared, project: &str, args: &Value) -> Result<Value, String> {
    let status = args["status"].as_str().unwrap_or("open");
    if !matches!(status, "open" | "resolved" | "all") {
        return Err("status must be open, resolved or all".into());
    }
    let song = read_doc(app, project, DocKind::Project, Song::read).await?;
    let all = read_doc(app, project, DocKind::Comments, comments_json).await?;
    let mut ids = HashSet::new();
    for c in all.values() {
        ids.extend(c["author"].as_str().map(String::from));
        ids.extend(c["resolved"]["by"].as_str().map(String::from));
        if let Value::Object(r) = &c["replies"] {
            ids.extend(
                r.values()
                    .filter_map(|r| r["author"].as_str().map(String::from)),
            );
        }
    }
    let names = names(app, ids).await?;
    let who = |id: &Value| {
        id.as_str()
            .and_then(|i| names.get(i))
            .cloned()
            .unwrap_or_else(|| "Someone".into())
    };
    let mut out = Vec::new();
    for (id, c) in &all {
        if c["anchor"].is_null() || truthy(&c["deleted"]) {
            continue;
        }
        let resolved = truthy(&c["resolved"]);
        if (status == "open" && resolved) || (status == "resolved" && !resolved) {
            continue;
        }
        let a = &c["anchor"];
        let (tick, track, clip) = if a["k"] == "clip" {
            let cid = a["clip"].as_str().unwrap_or("");
            let dt = a["dt"].as_f64().unwrap_or(0.0);
            match song.clips.get(cid) {
                Some(Clip {
                    track: t,
                    start: s,
                    name: n,
                    gone,
                    ..
                }) => (
                    s + dt,
                    Some(t.as_str()),
                    Some(if *gone {
                        format!("{n} (deleted)")
                    } else {
                        n.clone()
                    }),
                ),
                None => (dt, None, Some("(deleted)".to_string())),
            }
        } else {
            (a["s"].as_f64().unwrap_or(0.0), a["track"].as_str(), None)
        };
        let mut replies: Vec<&Value> = match &c["replies"] {
            Value::Object(r) => r.values().filter(|r| !truthy(&r["deleted"])).collect(),
            _ => vec![],
        };
        replies.sort_by(|a, b| {
            a["at"]
                .as_f64()
                .unwrap_or(0.0)
                .total_cmp(&b["at"].as_f64().unwrap_or(0.0))
        });
        let mut thread = json!({
            "id": id,
            "position": song.bars(tick),
            "time": song.clock(tick),
            "author": who(&c["author"]),
            "at": iso(c["at"].as_f64().unwrap_or(0.0)),
            "body": c["body"],
            "resolved": resolved,
            "replies": replies.iter().map(|r| json!({
                "author": who(&r["author"]), "at": iso(r["at"].as_f64().unwrap_or(0.0)), "body": r["body"],
            })).collect::<Vec<_>>(),
        });
        if let Some(t) = track.and_then(|t| song.track_name(t)) {
            thread["track"] = json!(t);
        }
        if let Some(c) = clip {
            thread["clip"] = json!(c);
        }
        if resolved {
            thread["resolvedBy"] = json!(who(&c["resolved"]["by"]));
        }
        out.push((tick, c["at"].as_f64().unwrap_or(0.0), thread));
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let threads: Vec<Value> = out.into_iter().map(|(_, _, t)| t).collect();
    Ok(json!({ "status": status, "count": threads.len(), "comments": threads }))
}

async fn add_comment(
    app: &Shared,
    project: &str,
    user: &str,
    role: Role,
    args: &Value,
) -> Result<Value, String> {
    let body = text(&args["body"])?;
    let song = read_doc(app, project, DocKind::Project, Song::read).await?;
    let pos = match args["position"].as_str() {
        Some(p) if !p.trim().is_empty() => Some(song.parse(p)?),
        _ => None,
    };
    let track = match args["track"].as_str() {
        Some(t) if !t.trim().is_empty() => Some(song.find_track(t)?),
        _ => None,
    };
    let live = |id: &String, c: &Clip| {
        !c.gone && track.as_ref().is_none_or(|t| *t == c.track) && !id.is_empty()
    };
    let clip = match args["clip"].as_str() {
        Some(q) if !q.trim().is_empty() => {
            let q = q.trim();
            let found = song
                .clips
                .iter()
                .find(|(id, c)| live(id, c) && *id == q)
                .or_else(|| {
                    song.clips
                        .iter()
                        .filter(|(id, c)| live(id, c) && c.name.eq_ignore_ascii_case(q))
                        .min_by(|a, b| {
                            let d = |c: &Clip| (pos.unwrap_or(c.start) - c.start).abs();
                            d(a.1).total_cmp(&d(b.1))
                        })
                });
            Some(found.ok_or_else(|| format!("no clip {q:?}"))?)
        }
        // A position on a track inside a clip pins to the clip, as a click does in the app.
        _ => match (pos, &track) {
            (Some(p), Some(_)) => song
                .clips
                .iter()
                .filter(|(id, c)| live(id, c) && p >= c.start && p < c.start + c.len)
                .max_by(|a, b| a.1.start.total_cmp(&b.1.start)),
            _ => None,
        },
    };
    let (anchor, tick) = match clip {
        Some((id, c)) => {
            let dt = (pos.unwrap_or(c.start) - c.start).round().max(0.0);
            (json!({ "k": "clip", "clip": id, "dt": dt }), c.start + dt)
        }
        None => {
            let s = pos.unwrap_or(0.0).round().max(0.0);
            (json!({ "k": "time", "s": s, "e": null, "track": track }), s)
        }
    };
    let id = new_id();
    let (cid, me, at) = (id.clone(), user.to_string(), now_ms());
    let anchor_value = value(&anchor);
    edit_comments(app, project, user, role, move |cmap| {
        let e = |e: loro::LoroError| e.to_string();
        let m = cmap.insert_container(&cid, LoroMap::new()).map_err(e)?;
        m.insert("author", me.as_str()).map_err(e)?;
        m.insert("at", at).map_err(e)?;
        m.insert("body", body.as_str()).map_err(e)?;
        m.insert("mentions", LoroValue::from(Vec::<LoroValue>::new()))
            .map_err(e)?;
        m.insert("anchor", anchor_value).map_err(e)?;
        for k in ["resolved", "editedAt", "deleted"] {
            m.insert(k, LoroValue::Null).map_err(e)?;
        }
        m.insert_container("replies", LoroMap::new()).map_err(e)?;
        Ok(())
    })
    .await?;
    let mut out = json!({ "id": id, "position": song.bars(tick), "time": song.clock(tick) });
    if let Some(t) = anchor["track"].as_str().and_then(|t| song.track_name(t)) {
        out["track"] = json!(t);
    }
    if let Some((_, c)) = clip {
        out["track"] = json!(song.track_name(&c.track));
        out["clip"] = json!(c.name);
    }
    Ok(out)
}

async fn reply(
    app: &Shared,
    project: &str,
    user: &str,
    role: Role,
    args: &Value,
) -> Result<Value, String> {
    let body = text(&args["body"])?;
    let thread = args["comment"].as_str().unwrap_or("").to_string();
    let rid = new_id();
    let (r, me) = (rid.clone(), user.to_string());
    edit_comments(app, project, user, role, move |cmap| {
        let m = thread_map(cmap, &thread)?;
        let Some(ValueOrContainer::Container(Container::Map(replies))) = m.get("replies") else {
            return Err("this comment takes no replies".into());
        };
        let reply = value(&json!({
            "author": me, "at": now_ms(), "body": body, "mentions": [], "deleted": null,
        }));
        replies.insert(&r, reply).map_err(|e| e.to_string())
    })
    .await?;
    Ok(json!({ "id": rid, "comment": args["comment"] }))
}

async fn resolve(
    app: &Shared,
    project: &str,
    user: &str,
    role: Role,
    args: &Value,
) -> Result<Value, String> {
    let thread = args["comment"].as_str().unwrap_or("").to_string();
    let resolved = args["resolved"].as_bool().unwrap_or(true);
    let me = user.to_string();
    edit_comments(app, project, user, role, move |cmap| {
        let m = thread_map(cmap, &thread)?;
        let author = json(m.get_deep_value())["author"]
            .as_str()
            .map(String::from);
        if !role.edits() && author.as_deref() != Some(me.as_str()) {
            return Err("commenters can only resolve their own comments".into());
        }
        let v = if resolved {
            value(&json!({ "by": me, "at": now_ms() }))
        } else {
            LoroValue::Null
        };
        m.insert("resolved", v).map_err(|e| e.to_string())
    })
    .await?;
    Ok(json!({ "comment": args["comment"], "resolved": resolved }))
}

fn thread_map(cmap: &LoroMap, id: &str) -> Result<LoroMap, String> {
    match cmap.get(id) {
        Some(ValueOrContainer::Container(Container::Map(m)))
            if !truthy(&json(m.get_deep_value())["deleted"]) =>
        {
            Ok(m)
        }
        _ => Err(format!("no comment {id:?}; ids come from list_comments")),
    }
}

// ---------- Helpers ----------

async fn names(app: &Shared, ids: HashSet<String>) -> Result<HashMap<String, String>, String> {
    let ids: Vec<String> = ids.into_iter().filter(|i| auth::is_uuid(i)).collect();
    let rows: Vec<(String, String)> = sqlx::query_as(
        "select id::text, coalesce(nullif(name, ''), split_part(email, '@', 1)) from users
         where id = any($1::uuid[])",
    )
    .bind(&ids)
    .fetch_all(&app.db)
    .await
    .map_err(|e| e.to_string())?;
    Ok(rows.into_iter().collect())
}

fn json(v: LoroValue) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// JSON to a Loro value. Numbers become doubles, as the web client writes them.
fn value(v: &Value) -> LoroValue {
    match v {
        Value::Null => LoroValue::Null,
        Value::Bool(b) => (*b).into(),
        Value::Number(n) => n.as_f64().unwrap_or(0.0).into(),
        Value::String(s) => s.as_str().into(),
        Value::Array(a) => a.iter().map(value).collect::<Vec<_>>().into(),
        Value::Object(o) => o
            .iter()
            .map(|(k, v)| (k.clone(), value(v)))
            .collect::<HashMap<String, LoroValue>>()
            .into(),
    }
}

fn truthy(v: &Value) -> bool {
    !matches!(v, Value::Null | Value::Bool(false))
}

fn text(v: &Value) -> Result<String, String> {
    let t = v.as_str().unwrap_or("").trim();
    if t.is_empty() {
        return Err("body is empty".into());
    }
    Ok(t.chars().take(MAX_BODY).collect())
}

/// 12 random bytes, base64url, like the web client's `newId`.
fn new_id() -> String {
    let mut b = [0u8; 12];
    getrandom::getrandom(&mut b).expect("random id");
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

/// Unix milliseconds as an RFC 3339 UTC time, to the second.
fn iso(ms: f64) -> String {
    let secs = (ms / 1000.0).floor() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}
