//! Sign-in, users, audit, server entries and the mock data.
use crate::auth::{self, COOKIE};
use crate::cloud::mock;
use crate::error::{AppError, AppResult};
use crate::sources::health::Health;
use crate::sources::server::{self, Session, check_name, check_path};
use crate::state::{AppState, User, UserRow};
use crate::storage::database::{audit, list_text, now_text};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, header};
use axum::response::IntoResponse;
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::Utc;
use futures::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Deserialize)]
pub struct Login {
    username: String,
    password: String,
}

fn cookie(state: &AppState, value: &str, max_age: i64) -> String {
    let secure = if state.config.secure_cookies { "; Secure" } else { "" };
    format!("{COOKIE}={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}")
}

pub async fn login(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Login>) -> AppResult<impl IntoResponse> {
    if !headers.contains_key("x-requested-with") {
        return Err(AppError::Forbidden);
    }
    let key = body.username.to_lowercase();
    if let Some((n, at)) = state.failures.lock().expect("lock").get(&key)
        && *n >= 5
        && at.elapsed().as_secs() < 60
    {
        return Err(AppError::BadRequest("Too many attempts. Wait a minute and try again.".into()));
    }
    let found: Option<(String, String)> = sqlx::query_as("SELECT id, password_hash FROM users WHERE username = $1")
        .bind(body.username.clone())
        .fetch_optional(&state.db)
        .await?;
    let Some((id, _)) = found.filter(|(_, hash)| auth::verify_password(&body.password, hash)) else {
        let mut failures = state.failures.lock().expect("lock");
        let entry = failures.entry(key).or_insert((0, std::time::Instant::now()));
        *entry = (entry.0 + 1, std::time::Instant::now());
        return Err(AppError::BadRequest("Wrong user name or password".into()));
    };
    state.failures.lock().expect("lock").remove(&key);
    let token = auth::new_token();
    sqlx::query("DELETE FROM sessions WHERE expires_at < $1")
        .bind(Utc::now().timestamp())
        .execute(&state.db)
        .await?;
    sqlx::query("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES ($1, $2, $3)")
        .bind(auth::token_hash(&token))
        .bind(id)
        .bind(Utc::now().timestamp() + 43_200)
        .execute(&state.db)
        .await?;
    audit(&state.db, &body.username, "sign in", "").await;
    Ok(([(header::SET_COOKIE, cookie(&state, &token, 43_200))], Json(json!({"ok": true}))))
}

pub async fn logout(State(state): State<AppState>, headers: HeaderMap, _user: User) -> AppResult<impl IntoResponse> {
    if let Some(token) = auth::session_token(&headers) {
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
            .bind(auth::token_hash(token))
            .execute(&state.db)
            .await?;
    }
    Ok(([(header::SET_COOKIE, cookie(&state, "", 0))], Json(json!({"ok": true}))))
}

pub async fn me(user: User) -> Json<User> {
    Json(user)
}

#[derive(Deserialize)]
pub struct PasswordChange {
    current: String,
    new: String,
}

pub async fn change_password(State(state): State<AppState>, headers: HeaderMap, user: User, Json(body): Json<PasswordChange>) -> AppResult<Json<Value>> {
    let (hash,): (String,) = sqlx::query_as("SELECT password_hash FROM users WHERE id = $1")
        .bind(user.id.to_string())
        .fetch_one(&state.db)
        .await?;
    if !auth::verify_password(&body.current, &hash) {
        return Err(AppError::BadRequest("The current password is wrong".into()));
    }
    let hash = auth::hash_password(&body.new).map_err(|e| AppError::BadRequest(e.to_string()))?;
    sqlx::query("UPDATE users SET password_hash = $1 WHERE id = $2")
        .bind(hash)
        .bind(user.id.to_string())
        .execute(&state.db)
        .await?;
    // Sign out every other session of this user.
    let keep = auth::session_token(&headers).map(auth::token_hash).unwrap_or_default();
    sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND token_hash <> $2")
        .bind(user.id.to_string())
        .bind(keep)
        .execute(&state.db)
        .await?;
    audit(&state.db, &user.username, "change password", "").await;
    Ok(Json(json!({"ok": true})))
}

pub async fn users(State(state): State<AppState>, user: User) -> AppResult<Json<Vec<User>>> {
    user.require_admin()?;
    let rows: Vec<UserRow> = sqlx::query_as("SELECT id, username, role, allowed_clusters, allowed_namespaces, allowed_servers FROM users ORDER BY username")
        .fetch_all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(User::from).collect()))
}

#[derive(Deserialize)]
pub struct NewUser {
    username: String,
    password: String,
    role: String,
    allowed_clusters: Option<Vec<Uuid>>,
    allowed_namespaces: Option<Vec<String>>,
    allowed_servers: Option<Vec<Uuid>>,
}

pub async fn create_user(State(state): State<AppState>, user: User, Json(new): Json<NewUser>) -> AppResult<Json<Value>> {
    user.require_admin()?;
    if !["admin", "viewer"].contains(&new.role.as_str()) || new.username.trim().is_empty() {
        return Err(AppError::BadRequest("Give a user name and a role of admin or viewer".into()));
    }
    let hash = auth::hash_password(&new.password).map_err(|e| AppError::BadRequest(e.to_string()))?;
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, username, password_hash, role, allowed_clusters, allowed_namespaces, allowed_servers) VALUES ($1,$2,$3,$4,$5,$6,$7)")
        .bind(id.to_string())
        .bind(new.username.trim().to_string())
        .bind(hash)
        .bind(new.role.clone())
        .bind(list_text(&new.allowed_clusters))
        .bind(list_text(&new.allowed_namespaces))
        .bind(list_text(&new.allowed_servers))
        .execute(&state.db)
        .await
        .map_err(|_| AppError::BadRequest("That user name is taken".into()))?;
    audit(&state.db, &user.username, "add user", &new.username).await;
    Ok(Json(json!({ "id": id })))
}

pub async fn delete_user(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    user.require_admin()?;
    if id == user.id {
        return Err(AppError::BadRequest("You can't delete your own account".into()));
    }
    sqlx::query("DELETE FROM users WHERE id = $1").bind(id.to_string()).execute(&state.db).await?;
    audit(&state.db, &user.username, "delete user", &id.to_string()).await;
    Ok(Json(json!({"ok": true})))
}

pub async fn audit_log(State(state): State<AppState>, user: User) -> AppResult<Json<Vec<Value>>> {
    user.require_admin()?;
    let rows: Vec<(String, String, String, String)> = sqlx::query_as("SELECT username, action, detail, at FROM audit_log ORDER BY at DESC LIMIT 200")
        .fetch_all(&state.db)
        .await?;
    Ok(Json(
        rows.into_iter()
            .map(|(username, action, detail, at)| json!({"username": username, "action": action, "detail": detail, "at": at}))
            .collect(),
    ))
}

pub async fn servers(State(state): State<AppState>, user: User) -> AppResult<Json<Vec<Value>>> {
    let rows = server::all(&state.db).await?;
    Ok(Json(
        rows.into_iter()
            .filter(|s| user.can_server(s.id))
            .map(|s| {
                json!({"id": s.id, "name": s.name, "kind": s.kind, "host": s.host, "port": s.port, "username": s.username,
            "key_path": s.key_path, "has_key": s.key_encrypted.is_some(), "auth": s.auth, "log_paths": s.log_paths, "utc_offset": s.utc_offset,
            "mine": s.owner_id == user.id.to_string()})
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
pub struct NewServer {
    name: String,
    #[serde(default = "ssh")]
    kind: String,
    #[serde(default)]
    host: String,
    port: Option<i32>,
    #[serde(default)]
    username: String,
    /// "password" or "key".
    #[serde(default = "by_password")]
    auth: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    private_key: String,
    /// The key's passphrase; empty when it has none.
    #[serde(default)]
    passphrase: String,
    log_paths: Vec<String>,
    #[serde(default)]
    utc_offset: String,
}

fn ssh() -> String {
    "ssh".into()
}

fn by_password() -> String {
    "password".into()
}

impl NewServer {
    /// What gets sealed: the password, or the private key.
    fn secret(&self) -> Option<Vec<u8>> {
        let s = if self.auth == "key" {
            self.private_key.trim()
        } else {
            self.password.as_str()
        };
        (!s.is_empty()).then(|| s.as_bytes().to_vec())
    }
}

fn one_line(value: &str, what: &str) -> Result<(), AppError> {
    if value.len() > 1000 || value.contains(['\n', '\r', '\0']) {
        return Err(AppError::BadRequest(format!("The {what} can't have line breaks")));
    }
    Ok(())
}

/// Checks the form and turns it into a server (not saved). Only an admin may read this machine's files.
fn server_from(new: &NewServer, user: &User) -> Result<server::Server, AppError> {
    let bad = |e: anyhow::Error| AppError::BadRequest(e.to_string());
    let paths: Vec<String> = new.log_paths.iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    if new.name.trim().is_empty() || paths.is_empty() {
        return Err(AppError::BadRequest("Give the server a name and at least one log folder".into()));
    }
    for p in &paths {
        check_path(p).map_err(bad)?;
    }
    match new.kind.as_str() {
        "ssh" => {
            check_name(new.host.trim(), "Host").map_err(bad)?;
            check_name(new.username.trim(), "User name").map_err(bad)?;
            match new.auth.as_str() {
                "password" => {
                    if new.password.is_empty() {
                        return Err(AppError::BadRequest("Enter the password of this user".into()));
                    }
                    one_line(&new.password, "password")?;
                }
                "key" => {
                    let key = new.private_key.trim();
                    if !(key.starts_with("-----BEGIN") && key.ends_with("PRIVATE KEY-----")) || key.len() > 20_000 {
                        return Err(AppError::BadRequest(
                            "Paste the whole private key, from -----BEGIN to the PRIVATE KEY----- line (not the .pub file)".into(),
                        ));
                    }
                    one_line(&new.passphrase, "passphrase")?;
                }
                _ => return Err(AppError::BadRequest("Sign in with a password or an SSH key".into())),
            }
        }
        "local" if user.is_admin() => {}
        "local" => return Err(AppError::Forbidden),
        _ => return Err(AppError::BadRequest("Kind must be ssh or local".into())),
    }
    let utc_offset = if new.utc_offset.trim().is_empty() {
        "+00:00".to_string()
    } else {
        new.utc_offset.trim().to_string()
    };
    if crate::search::timestamps::parse_offset(&utc_offset).is_none() {
        return Err(AppError::BadRequest("Time zone must look like +05:30".into()));
    }
    let port = new.port.unwrap_or(22);
    if !(1..=65535).contains(&port) {
        return Err(AppError::BadRequest("Port must be between 1 and 65535".into()));
    }
    Ok(server::Server {
        id: Uuid::nil(),
        name: new.name.trim().to_string(),
        kind: new.kind.clone(),
        host: new.host.trim().to_string(),
        port,
        username: new.username.trim().to_string(),
        key_path: String::new(),
        key_encrypted: None,
        log_paths: paths,
        utc_offset,
        owner_id: user.id.to_string(),
        auth: if new.kind == "ssh" { new.auth.clone() } else { String::new() },
        passphrase_encrypted: None,
    })
}

/// The checks Connect shows: sign in, then find files in each log folder.
async fn server_checks(
    state: &AppState,
    server: &server::Server,
    key: Option<Vec<u8>>,
    passphrase: Option<String>,
) -> anyhow::Result<(bool, Vec<server::Check>, Vec<String>)> {
    let session = Session::open(server, key, passphrase, &state.config.data_dir).await?;
    let mut checks = Vec::new();
    if server.kind == "ssh" {
        let signed_in = session.check().await;
        let ok = signed_in.ok;
        checks.push(signed_in);
        if !ok {
            return Ok((false, checks, Vec::new()));
        }
    }
    let (files, warnings) = match session.files(None).await {
        Ok(v) => v,
        Err(e) => {
            checks.push(server::Check {
                name: "Find log files".into(),
                ok: false,
                message: e.to_string(),
            });
            return Ok((false, checks, Vec::new()));
        }
    };
    let found = !files.is_empty();
    let mut message = if found {
        format!("{} log file(s) found.", files.len())
    } else {
        "No log files found in these folders.".to_string()
    };
    if !warnings.is_empty() {
        message.push(' ');
        message.push_str(&warnings.join(" "));
    }
    checks.push(server::Check {
        name: "Find log files".into(),
        ok: found,
        message,
    });
    // grep does the searching on the server.
    if server.kind == "ssh" {
        let grep = tokio::time::timeout(std::time::Duration::from_secs(20), session.grep_available()).await;
        let ok = matches!(grep, Ok(true));
        checks.push(server::Check {
            name: "Search on the server".into(),
            ok,
            message: if ok {
                "grep is available.".into()
            } else {
                "grep was not found on the server; install it so logtrail can search there.".into()
            },
        });
    }
    let ok = checks.iter().all(|c| c.ok);
    Ok((ok, checks, files.into_iter().map(|(f, _)| f).take(50).collect()))
}

/// Connect's check, before anything is saved.
pub async fn try_server(State(state): State<AppState>, user: User, Json(new): Json<NewServer>) -> AppResult<Json<Value>> {
    let server = server_from(&new, &user)?;
    let passphrase = (server.auth == "key" && !new.passphrase.is_empty()).then(|| new.passphrase.clone());
    let (connected, checks, files) = server_checks(&state, &server, new.secret(), passphrase)
        .await
        .map_err(|e| AppError::BadRequest(e.to_string()))?;
    Ok(Json(json!({ "connected": connected, "checks": checks, "files": files })))
}

/// The password or key, and the key's passphrase, sealed for the database; '' when there is none.
fn seal_secrets(state: &AppState, new: &NewServer) -> anyhow::Result<(String, String)> {
    let key = match new.secret() {
        Some(secret) => STANDARD.encode(state.vault.seal(&secret)?),
        None => String::new(),
    };
    let passphrase = if new.auth == "key" && !new.passphrase.is_empty() {
        STANDARD.encode(state.vault.seal(new.passphrase.as_bytes())?)
    } else {
        String::new()
    };
    Ok((key, passphrase))
}

pub async fn create_server(State(state): State<AppState>, user: User, Json(new): Json<NewServer>) -> AppResult<Json<Value>> {
    let s = server_from(&new, &user)?;
    let (key, passphrase) = seal_secrets(&state, &new)?;
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO servers (id, name, kind, host, port, username, key_path, key_encrypted, log_paths, utc_offset, owner_id, auth, passphrase_encrypted) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    )
    .bind(id.to_string())
    .bind(&s.name)
    .bind(&s.kind)
    .bind(&s.host)
    .bind(i64::from(s.port))
    .bind(&s.username)
    .bind(&s.key_path)
    .bind(key)
    .bind(serde_json::to_string(&s.log_paths).map_err(anyhow::Error::from)?)
    .bind(&s.utc_offset)
    .bind(user.id.to_string())
    .bind(&s.auth)
    .bind(passphrase)
    .execute(&state.db)
    .await?;
    audit(&state.db, &user.username, "add server", &format!("{} {}", s.name, s.log_paths.join(" "))).await;
    Ok(Json(json!({ "id": id })))
}

/// The admin, or the user who added it.
async fn may_change_server(state: &AppState, user: &User, id: Uuid) -> AppResult<server::Server> {
    let s = server::find(&state.db, id).await?.ok_or(AppError::NotFound)?;
    if user.is_admin() || s.owner_id == user.id.to_string() {
        Ok(s)
    } else {
        Err(AppError::NotFound)
    }
}

/// Whether an edit may go on using the saved password or key. It may not when the server it would be sent to,
/// or the user, changes: an admin could otherwise point another user's server at a machine that records it.
fn keeps_secret(old: &server::Server, new: &NewServer) -> bool {
    old.auth == new.auth && old.host == new.host.trim() && old.port == new.port.unwrap_or(22) && old.username == new.username.trim()
}

/// Checks the edited server like Connect does and saves it only when every check passes.
/// An empty password or key means "keep the saved one".
pub async fn update_server(State(state): State<AppState>, user: User, Path(id): Path<Uuid>, Json(mut new): Json<NewServer>) -> AppResult<Json<Value>> {
    let old = may_change_server(&state, &user, id).await?;
    if new.kind != old.kind {
        return Err(AppError::BadRequest("Add a new server to change where the logs are".into()));
    }
    if new.kind == "ssh" && new.secret().is_none() {
        if !keeps_secret(&old, &new) {
            return Err(AppError::BadRequest(
                "Enter the password or key again: the host, port, user or way to sign in changed".into(),
            ));
        }
        let saved = String::from_utf8(state.server_key(&old)?.unwrap_or_default()).map_err(anyhow::Error::from)?;
        if new.auth == "key" {
            new.private_key = saved;
            if new.passphrase.is_empty() {
                new.passphrase = state.server_passphrase(&old)?.unwrap_or_default();
            }
        } else {
            new.password = saved;
        }
    }
    let s = server_from(&new, &user)?;
    let passphrase = (s.auth == "key" && !new.passphrase.is_empty()).then(|| new.passphrase.clone());
    let (connected, checks, files) = server_checks(&state, &s, new.secret(), passphrase)
        .await
        .map_err(|e| AppError::BadRequest(e.to_string()))?;
    let mut projects = Vec::new();
    if connected {
        let (key, passphrase) = seal_secrets(&state, &new)?;
        sqlx::query(
            "UPDATE servers SET name = $1, host = $2, port = $3, username = $4, key_encrypted = $5, log_paths = $6, utc_offset = $7, auth = $8, passphrase_encrypted = $9 WHERE id = $10",
        )
        .bind(&s.name)
        .bind(&s.host)
        .bind(i64::from(s.port))
        .bind(&s.username)
        .bind(key)
        .bind(serde_json::to_string(&s.log_paths).map_err(anyhow::Error::from)?)
        .bind(&s.utc_offset)
        .bind(&s.auth)
        .bind(passphrase)
        .bind(id.to_string())
        .execute(&state.db)
        .await?;
        audit(&state.db, &user.username, "edit server", &format!("{} {}", s.name, s.log_paths.join(" "))).await;
        // Steps name a log folder by its path, so a removed folder leaves them without files.
        projects = crate::project::all(&state.db)
            .await?
            .into_iter()
            .filter(|p| p.visible_to(&user))
            .filter(|p| p.servers().iter().any(|(sid, paths)| *sid == id && paths.iter().any(|x| !s.covers(x))))
            .map(|p| p.name)
            .collect();
    }
    Ok(Json(json!({ "connected": connected, "checks": checks, "files": files, "projects": projects })))
}

pub async fn delete_server(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let s = may_change_server(&state, &user, id).await?;
    sqlx::query("DELETE FROM servers WHERE id = $1").bind(id.to_string()).execute(&state.db).await?;
    audit(&state.db, &user.username, "delete server", &s.name).await;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct FindFiles {
    /// One of the server's configured log paths.
    path: String,
    /// Only the files with this text in them; empty lists every file.
    #[serde(default)]
    text: String,
}

/// The files of one log path, for picking project steps. Only lists and reads; nothing on the server changes.
pub async fn server_files(
    State(state): State<AppState>,
    user: User,
    Path(id): Path<Uuid>,
    Json(find): Json<FindFiles>,
) -> AppResult<impl axum::response::IntoResponse> {
    if !user.can_server(id) {
        return Err(AppError::Forbidden);
    }
    let mut server = server::find(&state.db, id).await?.ok_or(AppError::NotFound)?;
    if !server.log_paths.contains(&find.path) {
        return Err(AppError::BadRequest(format!("{} is not one of {}'s log paths", find.path, server.name)));
    }
    server.log_paths = vec![find.path];
    one_line(&find.text, "text")?;
    let bad = |e: anyhow::Error| AppError::BadRequest(format!("{e:#}"));
    let (key, passphrase) = (state.server_key(&server)?, state.server_passphrase(&server)?);
    let session = Session::open(&server, key, passphrase, &state.config.data_dir).await.map_err(bad)?;
    let (files, warnings) = session.files(None).await.map_err(bad)?;
    let files: Vec<String> = files.into_iter().map(|(f, _)| f).collect();
    let text = find.text.trim().to_string();
    // One JSON object per line, sent as it is known: first the number of files, then the files as they are found.
    let (tx, rx) = tokio::sync::mpsc::channel::<Value>(16);
    drop(session);
    tokio::spawn(async move {
        let work = async {
            tx.send(json!({ "total": files.len(), "warnings": warnings })).await?;
            if text.is_empty() {
                tx.send(json!({ "files": files })).await?;
                return anyhow::Ok(());
            }
            let (key, passphrase) = (state.server_key(&server)?, state.server_passphrase(&server)?);
            let session = Session::open(&server, key, passphrase, &state.config.data_dir).await?;
            let query = server::GrepQuery {
                values: vec![text],
                regex: false,
                ignore_case: true,
                before: 0,
                after: 0,
            };
            let (session, query) = (&session, &query);
            let batches: Vec<Vec<String>> = files.chunks(server::FILES_PER_GREP).map(<[String]>::to_vec).collect();
            let mut found = futures::stream::iter(batches)
                .map(|batch| async move { (batch.len(), session.with_match(&batch, query).await) })
                .buffer_unordered(4);
            while let Some((searched, files)) = found.next().await {
                tx.send(json!({ "searched": searched, "files": files? })).await?;
            }
            Ok(())
        };
        // Stops searching when the screen has gone.
        let outcome = tokio::select! {
            r = work => r,
            _ = tx.closed() => return,
        };
        let last = match outcome {
            Ok(()) => json!({ "done": true }),
            Err(e) => json!({ "error": crate::masking::mask(&format!("{e:#}")) }),
        };
        let _ = tx.send(last).await;
    });
    Ok(super::json_lines(rx))
}

/// Runs Connect's checks again on a saved server.
pub async fn test_server(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    if !user.can_server(id) {
        return Err(AppError::Forbidden);
    }
    let server = server::find(&state.db, id).await?.ok_or(AppError::NotFound)?;
    let (key, passphrase) = (state.server_key(&server)?, state.server_passphrase(&server)?);
    let (connected, checks, files) = server_checks(&state, &server, key, passphrase)
        .await
        .map_err(|e| AppError::BadRequest(e.to_string()))?;
    Ok(Json(json!({ "connected": connected, "checks": checks, "files": files })))
}

/// CPU, memory, disks and the rest, read from the server now. Nothing is stored.
pub async fn server_health(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Health>> {
    if !user.can_server(id) {
        return Err(AppError::Forbidden);
    }
    let server = server::find(&state.db, id).await?.ok_or(AppError::NotFound)?;
    let (key, passphrase) = (state.server_key(&server)?, state.server_passphrase(&server)?);
    let bad = |e: anyhow::Error| AppError::BadRequest(format!("{e:#}"));
    let session = Session::open(&server, key, passphrase, &state.config.data_dir).await.map_err(bad)?;
    let health = session.health().await.map_err(bad)?;
    audit(&state.db, &user.username, "check server health", &server.name).await;
    Ok(Json(health))
}

/// Adds a mock cluster and a mock server so every screen can be tried without a cloud account.
pub async fn load_mock(State(state): State<AppState>, user: User) -> AppResult<Json<Value>> {
    user.require_admin()?;
    let folder = mock::write_server_logs(&state.config.data_dir).await?;
    let found: Option<(String,)> =
        sqlx::query_as("SELECT c.id FROM clusters c JOIN cloud_connections cc ON cc.id = c.connection_id WHERE cc.provider = 'mock' LIMIT 1")
            .fetch_optional(&state.db)
            .await?;
    let cluster_id = match found {
        Some((id,)) => id,
        None => {
            let (connection, cluster) = (Uuid::new_v4().to_string(), Uuid::new_v4().to_string());
            sqlx::query("INSERT INTO cloud_connections (id, name, provider, created_at) VALUES ($1, 'Mock cloud', 'mock', $2)")
                .bind(connection.clone())
                .bind(now_text())
                .execute(&state.db)
                .await?;
            sqlx::query("INSERT INTO clusters (id, connection_id, cluster_name, connection_status) VALUES ($1, $2, 'mock-cluster', 'connected')")
                .bind(cluster.clone())
                .bind(connection)
                .execute(&state.db)
                .await?;
            let (rules,): (i64,) = sqlx::query_as("SELECT count(*) FROM search_rules").fetch_one(&state.db).await?;
            if rules == 0 {
                for (from, to) in [
                    ("txnId", "Transaction ID"),
                    ("conn_timeout", "CONNECTION TIMEOUT"),
                    ("connection refused", "CONNECTION FAILURE"),
                ] {
                    sqlx::query("INSERT INTO search_rules (id, search_text, replacement_text) VALUES ($1, $2, $3)")
                        .bind(Uuid::new_v4().to_string())
                        .bind(from.to_string())
                        .bind(to.to_string())
                        .execute(&state.db)
                        .await?;
                }
            }
            cluster
        }
    };
    let server: Option<(String,)> = sqlx::query_as("SELECT id FROM servers WHERE name = 'Mock server'")
        .fetch_optional(&state.db)
        .await?;
    if server.is_none() {
        sqlx::query("INSERT INTO servers (id, name, kind, log_paths) VALUES ($1, 'Mock server', 'local', $2)")
            .bind(Uuid::new_v4().to_string())
            .bind(serde_json::to_string(&[format!("{}/*.log", folder.display())]).map_err(anyhow::Error::from)?)
            .execute(&state.db)
            .await?;
    }
    let (flows,): (i64,) = sqlx::query_as("SELECT count(*) FROM flows WHERE name = 'Sample checkout'")
        .fetch_one(&state.db)
        .await?;
    if flows == 0 {
        sqlx::query("INSERT INTO flows (id, name, definition) VALUES ($1, 'Sample checkout', $2)")
            .bind(Uuid::new_v4().to_string())
            .bind(include_str!("../trace/sample_flow.json"))
            .execute(&state.db)
            .await?;
    }
    let projects = crate::project::all(&state.db).await?;
    if !projects.iter().any(|p| p.name == "MNP porting") {
        let sample = crate::project::Project {
            id: Uuid::new_v4(),
            owner_id: user.id,
            name: "MNP porting".into(),
            cluster_id: crate::storage::database::parse_id(&cluster_id),
            namespace: "mnp".into(),
            pods: mock::MNP_PROJECT
                .iter()
                .map(|(workload, name, line_has, script)| crate::project::ProjectPod {
                    workload: workload.to_string(),
                    name: name.to_string(),
                    script: script.to_string(),
                    line_has: line_has.to_string(),
                })
                .collect(),
        };
        crate::project::save(&state.db, &sample).await?;
    }
    audit(&state.db, &user.username, "load mock data", "").await;
    Ok(Json(json!({ "cluster_id": cluster_id })))
}
