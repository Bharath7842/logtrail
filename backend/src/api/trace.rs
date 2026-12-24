//! Trace flows, and the AWS profile list for a quick connection.
use crate::error::{AppError, AppResult};
use crate::state::{AppState, User};
use crate::storage::database::audit;
use crate::trace::Flow;
use axum::Json;
use axum::extract::{Path, State};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

pub async fn flows(State(state): State<AppState>, _user: User) -> AppResult<Json<Vec<Value>>> {
    Ok(Json(
        state.flows().await?.into_iter().map(|(id, flow)| json!({ "id": id, "flow": flow })).collect(),
    ))
}

async fn write(state: &AppState, id: Uuid, flow: &Flow) -> AppResult<Json<Value>> {
    flow.compile().map_err(|e| AppError::BadRequest(e.to_string()))?;
    sqlx::query(
        "INSERT INTO flows (id, name, definition) VALUES ($1,$2,$3) ON CONFLICT (id) DO UPDATE SET name = excluded.name, definition = excluded.definition",
    )
    .bind(id.to_string())
    .bind(flow.name.trim().to_string())
    .bind(serde_json::to_string(flow).map_err(anyhow::Error::from)?)
    .execute(&state.db)
    .await?;
    Ok(Json(json!({ "id": id })))
}

pub async fn create_flow(State(state): State<AppState>, user: User, Json(flow): Json<Flow>) -> AppResult<Json<Value>> {
    audit(&state.db, &user.username, "save flow", &flow.name).await;
    write(&state, Uuid::new_v4(), &flow).await
}

pub async fn update_flow(State(state): State<AppState>, user: User, Path(id): Path<Uuid>, Json(flow): Json<Flow>) -> AppResult<Json<Value>> {
    audit(&state.db, &user.username, "change flow", &flow.name).await;
    write(&state, id, &flow).await
}

pub async fn delete_flow(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    user.require_admin()?;
    sqlx::query("DELETE FROM flows WHERE id = $1").bind(id.to_string()).execute(&state.db).await?;
    audit(&state.db, &user.username, "delete flow", &id.to_string()).await;
    Ok(Json(json!({"ok": true})))
}

/// Profile names in this machine's AWS config, so one can be picked instead of typed.
pub async fn aws_profiles(user: User) -> AppResult<Json<Vec<String>>> {
    user.require_admin()?;
    let home = std::env::var("HOME").unwrap_or_default();
    let mut names = BTreeSet::new();
    for (variable, default) in [("AWS_CONFIG_FILE", "config"), ("AWS_SHARED_CREDENTIALS_FILE", "credentials")] {
        let path = std::env::var(variable).unwrap_or_else(|_| format!("{home}/.aws/{default}"));
        let text = tokio::fs::read_to_string(path).await.unwrap_or_default();
        for section in text.lines().filter_map(|l| l.trim().strip_prefix('[')?.strip_suffix(']')) {
            if !section.starts_with("sso-session ") && !section.starts_with("services ") {
                names.insert(section.strip_prefix("profile ").unwrap_or(section).trim().to_string());
            }
        }
    }
    Ok(Json(names.into_iter().collect()))
}
