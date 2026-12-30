//! Search rules, running a search with progress, history and export.
use crate::configuration::search_rules::{SearchRule, SearchRuleRow};
use crate::detection::error_detector::{DetectionRule, builtin_rules, compile};
use crate::error::{AppError, AppResult};
use crate::export;
use crate::search::parallel_search::{self, Progress, SearchResults};
use crate::search::text_replace::Replacer;
use crate::search::types::SearchRequest;
use crate::state::{AppState, Job, User};
use crate::storage::{database::audit, history};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures::Stream;
use serde::Deserialize;
use serde_json::{Value, json};
use std::convert::Infallible;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub async fn rules(State(state): State<AppState>, _user: User) -> AppResult<Json<Vec<SearchRule>>> {
    let rows: Vec<SearchRuleRow> = sqlx::query_as("SELECT * FROM search_rules ORDER BY search_text").fetch_all(&state.db).await?;
    Ok(Json(rows.into_iter().map(SearchRule::from).collect()))
}

fn check_rule(rule: &SearchRule) -> AppResult<()> {
    if rule.search_text.is_empty() || !["literal", "regex"].contains(&rule.matching_mode.as_str()) {
        return Err(AppError::BadRequest("Give the text to search for".into()));
    }
    Replacer::new(std::slice::from_ref(&SearchRule { enabled: true, ..rule.clone() })).map_err(|e| AppError::BadRequest(e.to_string()))?;
    Ok(())
}

async fn write_rule(state: &AppState, id: Uuid, r: &SearchRule) -> AppResult<Json<Value>> {
    check_rule(r)?;
    sqlx::query(
        "INSERT INTO search_rules (id, cluster_id, search_text, replacement_text, matching_mode, case_sensitive, enabled) VALUES ($1,$2,$3,$4,$5,$6,$7) \
         ON CONFLICT (id) DO UPDATE SET cluster_id = EXCLUDED.cluster_id, search_text = EXCLUDED.search_text, replacement_text = EXCLUDED.replacement_text, \
         matching_mode = EXCLUDED.matching_mode, case_sensitive = EXCLUDED.case_sensitive, enabled = EXCLUDED.enabled",
    )
    .bind(id.to_string())
    .bind(r.cluster_id.map(|c| c.to_string()).unwrap_or_default())
    .bind(r.search_text.clone())
    .bind(r.replacement_text.clone())
    .bind(r.matching_mode.clone())
    .bind(i64::from(r.case_sensitive))
    .bind(i64::from(r.enabled))
    .execute(&state.db)
    .await?;
    Ok(Json(json!({ "id": id })))
}

pub async fn create_rule(State(state): State<AppState>, _user: User, Json(r): Json<SearchRule>) -> AppResult<Json<Value>> {
    write_rule(&state, Uuid::new_v4(), &r).await
}

pub async fn update_rule(State(state): State<AppState>, _user: User, Path(id): Path<Uuid>, Json(r): Json<SearchRule>) -> AppResult<Json<Value>> {
    write_rule(&state, id, &r).await
}

pub async fn delete_rule(State(state): State<AppState>, _user: User, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    sqlx::query("DELETE FROM search_rules WHERE id = $1")
        .bind(id.to_string())
        .execute(&state.db)
        .await?;
    Ok(Json(json!({"ok": true})))
}

pub async fn detection_rules(State(state): State<AppState>, _user: User) -> AppResult<Json<Value>> {
    let custom: Vec<(String, String, String, String, String)> =
        sqlx::query_as("SELECT id, name, pattern, classification, severity FROM detection_rules ORDER BY name")
            .fetch_all(&state.db)
            .await?;
    let custom: Vec<Value> = custom.into_iter().map(|(id, name, pattern, classification, severity)| json!({"id": id, "name": name, "pattern": pattern, "classification": classification, "severity": severity})).collect();
    Ok(Json(json!({ "builtin": builtin_rules(), "custom": custom })))
}

pub async fn create_detection_rule(State(state): State<AppState>, user: User, Json(r): Json<DetectionRule>) -> AppResult<Json<Value>> {
    user.require_admin()?;
    if r.name.trim().is_empty() || r.pattern.is_empty() || !["critical", "high", "medium", "low"].contains(&r.severity.as_str()) {
        return Err(AppError::BadRequest("Give a name, a pattern and a severity".into()));
    }
    compile(&r.pattern).map_err(|e| AppError::BadRequest(e.to_string()))?;
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO detection_rules (id, name, pattern, classification, severity) VALUES ($1,$2,$3,$4,$5)")
        .bind(id.to_string())
        .bind(r.name.clone())
        .bind(r.pattern.clone())
        .bind(r.classification.clone())
        .bind(r.severity.clone())
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "id": id })))
}

pub async fn delete_detection_rule(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    user.require_admin()?;
    sqlx::query("DELETE FROM detection_rules WHERE id = $1")
        .bind(id.to_string())
        .execute(&state.db)
        .await?;
    Ok(Json(json!({"ok": true})))
}

pub async fn profiles(State(state): State<AppState>, user: User) -> AppResult<Json<Vec<Value>>> {
    let rows: Vec<(String, String, String)> = sqlx::query_as("SELECT id, name, config FROM search_profiles WHERE user_id = $1 ORDER BY name")
        .bind(user.id.to_string())
        .fetch_all(&state.db)
        .await?;
    Ok(Json(
        rows.into_iter()
            .map(|(id, name, config)| json!({"id": id, "name": name, "config": serde_json::from_str::<Value>(&config).unwrap_or_default()}))
            .collect(),
    ))
}

#[derive(Deserialize)]
pub struct Profile {
    name: String,
    config: Value,
}

pub async fn create_profile(State(state): State<AppState>, user: User, Json(p): Json<Profile>) -> AppResult<Json<Value>> {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO search_profiles (id, user_id, name, config) VALUES ($1,$2,$3,$4)")
        .bind(id.to_string())
        .bind(user.id.to_string())
        .bind(p.name.trim().to_string())
        .bind(p.config.to_string())
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "id": id })))
}

pub async fn delete_profile(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    sqlx::query("DELETE FROM search_profiles WHERE id = $1 AND user_id = $2")
        .bind(id.to_string())
        .bind(user.id.to_string())
        .execute(&state.db)
        .await?;
    Ok(Json(json!({"ok": true})))
}

/// Validates, then runs in the background. Follow it at /search/{id}/events.
pub async fn execute(State(state): State<AppState>, user: User, Json(mut req): Json<SearchRequest>) -> AppResult<Json<Value>> {
    // A project names the cluster and the pods; its saved order and scripts shape the answer.
    let project = match req.project_id {
        Some(id) => {
            let p = crate::project::find(&state.db, id)
                .await?
                .filter(|p| p.visible_to(&user))
                .ok_or(AppError::NotFound)?;
            req.workloads = p.workloads();
            req.cluster_id = (!req.workloads.is_empty() && !p.cluster_id.is_nil()).then_some(p.cluster_id);
            req.namespaces = if p.namespace.is_empty() { Vec::new() } else { vec![p.namespace.clone()] };
            req.servers = p
                .servers()
                .into_iter()
                .map(|(server_id, paths)| crate::search::types::ServerTarget {
                    server_id,
                    files: None,
                    paths: (!req.all_server_files).then_some(paths),
                })
                .collect();
            Some(p)
        }
        None => None,
    };
    if req.cluster_id.is_none() && req.servers.is_empty() {
        return Err(AppError::BadRequest("Pick a cluster or a server to search".into()));
    }
    if req.cluster_id.is_some_and(|c| !user.can_cluster(c)) || req.servers.iter().any(|s| !user.can_server(s.server_id)) {
        return Err(AppError::Forbidden);
    }
    user.namespaces_within(&req.namespaces).map_err(|e| AppError::BadRequest(e.to_string()))?;
    let cancel = CancellationToken::new();
    let flows = parallel_search::flows_for(&state, &req.flow)
        .await
        .map_err(|e| AppError::BadRequest(e.to_string()))?;
    let plan = parallel_search::build_plan(&state, &req, cancel.clone(), &flows)
        .await
        .map_err(|e| AppError::BadRequest(e.to_string()))?;
    let id = Uuid::new_v4();
    let (tx, rx) = tokio::sync::watch::channel(Progress::default());
    {
        let mut jobs = state.jobs.lock().expect("lock");
        if jobs.values().filter(|j| j.user_id == user.id && !j.progress.borrow().finished).count() >= 3 {
            return Err(AppError::BadRequest("Three searches are already running. Cancel one or wait.".into()));
        }
        // Finished results live in history; keep the table small.
        if jobs.len() > 50 {
            jobs.retain(|_, j| !j.progress.borrow().finished);
        }
        jobs.insert(
            id,
            Job {
                user_id: user.id,
                cancel,
                progress: rx,
                results: None,
            },
        );
    }
    audit(&state.db, &user.username, "search", &req.value.replace('\n', ", ")).await;
    tokio::spawn(async move {
        let outcome = parallel_search::execute(state.clone(), user.clone(), req.clone(), id, plan, flows, project, tx.clone()).await;
        let error = match outcome {
            Ok(results) => {
                let saved = match history::save(&state.db, user.id, &req, &results).await {
                    Ok(()) => history::trim(&state.db).await,
                    Err(e) => Err(e),
                };
                if let Some(job) = state.jobs.lock().expect("lock").get_mut(&id) {
                    job.results = Some(Arc::new(results));
                }
                saved.err().map(|e| {
                    tracing::error!("saving history: {e}");
                    "The results could not be saved to history".to_string()
                })
            }
            Err(e) => Some(crate::masking::mask(&format!("{e:#}")).into_owned()),
        };
        tx.send_modify(|p| {
            p.finished = true;
            p.error = error;
        });
    });
    Ok(Json(json!({ "id": id })))
}

pub async fn events(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let rx = {
        let jobs = state.jobs.lock().expect("lock");
        let job = jobs.get(&id).filter(|j| j.user_id == user.id || user.is_admin()).ok_or(AppError::NotFound)?;
        job.progress.clone()
    };
    // Each event carries only the logs found since the one before it.
    let stream = futures::stream::unfold((rx, 0, true, false), |(mut rx, sent, first, done)| async move {
        if done {
            return None;
        }
        if !first && rx.changed().await.is_err() {
            return None;
        }
        let (event, sent, finished) = {
            let p = rx.borrow_and_update();
            let mut body = serde_json::to_value(&*p).unwrap_or_default();
            body["hits"] = json!(&p.hits[sent..]);
            (Event::default().data(body.to_string()), p.hits.len(), p.finished)
        };
        Some((Ok(event), (rx, sent, false, finished)))
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

pub async fn cancel(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let jobs = state.jobs.lock().expect("lock");
    let job = jobs.get(&id).filter(|j| j.user_id == user.id || user.is_admin()).ok_or(AppError::NotFound)?;
    job.cancel.cancel();
    Ok(Json(json!({"ok": true})))
}

fn own(user: &User) -> Option<Uuid> {
    (!user.is_admin()).then_some(user.id)
}

pub(super) async fn load(state: &AppState, user: &User, id: Uuid) -> AppResult<Arc<SearchResults>> {
    if let Some(r) = state
        .jobs
        .lock()
        .expect("lock")
        .get(&id)
        .filter(|j| j.user_id == user.id || user.is_admin())
        .and_then(|j| j.results.clone())
    {
        return Ok(r);
    }
    let mut results = history::load(&state.db, id, own(user)).await?.ok_or(AppError::NotFound)?;
    // Access may have been narrowed since the search ran.
    results.sources.retain(|s| s.info.kind != "pod" || user.can_namespace(&s.info.namespace));
    Ok(Arc::new(results))
}

pub async fn history(State(state): State<AppState>, user: User) -> AppResult<Json<Vec<history::HistoryEntry>>> {
    Ok(Json(history::list(&state.db, own(&user)).await?))
}

pub async fn delete_history(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let n = history::delete(&state.db, Some(id), own(&user)).await?;
    if n == 0 {
        return Err(AppError::NotFound);
    }
    audit(&state.db, &user.username, "delete search", &id.to_string()).await;
    Ok(Json(json!({"deleted": n})))
}

/// Admins clear every search; others clear their own.
pub async fn clear_history(State(state): State<AppState>, user: User) -> AppResult<Json<Value>> {
    let n = history::delete(&state.db, None, own(&user)).await?;
    audit(&state.db, &user.username, "clear history", &n.to_string()).await;
    Ok(Json(json!({"deleted": n})))
}

pub async fn settings(State(state): State<AppState>, _user: User) -> AppResult<Json<Value>> {
    Ok(Json(json!({ "history_keep": history::keep(&state.db).await? })))
}

#[derive(Deserialize)]
pub struct Settings {
    history_keep: i64,
}

pub async fn save_settings(State(state): State<AppState>, user: User, Json(s): Json<Settings>) -> AppResult<Json<Value>> {
    user.require_admin()?;
    if !(1..=1000).contains(&s.history_keep) {
        return Err(AppError::BadRequest("Keep between 1 and 1000 searches".into()));
    }
    history::set_keep(&state.db, s.history_keep).await?;
    audit(&state.db, &user.username, "history to keep", &s.history_keep.to_string()).await;
    Ok(Json(json!({ "history_keep": s.history_keep })))
}

pub async fn results(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Arc<SearchResults>>> {
    Ok(Json(load(&state, &user, id).await?))
}

#[derive(Deserialize)]
pub struct Format {
    format: Option<String>,
}

pub async fn export(State(state): State<AppState>, user: User, Path(id): Path<Uuid>, Query(f): Query<Format>) -> AppResult<impl IntoResponse> {
    let r = load(&state, &user, id).await?;
    let (body, mime, ext) = match f.format.as_deref().unwrap_or("txt") {
        "txt" => (export::txt(&r), "text/plain; charset=utf-8", "txt"),
        "csv" => (export::csv(&r), "text/csv; charset=utf-8", "csv"),
        "json" => (serde_json::to_string_pretty(&*r).map_err(anyhow::Error::from)?, "application/json", "json"),
        _ => return Err(AppError::BadRequest("Format must be txt, json or csv".into())),
    };
    audit(&state.db, &user.username, "export", &format!("{id} {ext}")).await;
    Ok((
        [
            (header::CONTENT_TYPE, mime.to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"search-{id}.{ext}\"")),
        ],
        body,
    ))
}
