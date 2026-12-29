//! Projects: a cluster, its pods in order and a script per pod, set up once and used for every search.
use crate::error::{AppError, AppResult};
use crate::project::{self, Project};
use crate::state::{AppState, User};
use crate::storage::database::audit;
use axum::Json;
use axum::extract::{Path, State};
use serde_json::{Value, json};
use uuid::Uuid;

pub async fn projects(State(state): State<AppState>, user: User) -> AppResult<Json<Vec<Project>>> {
    let all = project::all(&state.db).await?;
    Ok(Json(all.into_iter().filter(|p| user.can_cluster(p.cluster_id)).collect()))
}

async fn write(state: &AppState, user: &User, mut p: Project, id: Uuid) -> AppResult<Json<Value>> {
    p.check().map_err(|e| AppError::BadRequest(e.to_string()))?;
    if !user.can_cluster(p.cluster_id) || !p.pods.iter().all(|x| x.workload.split('/').next().is_some_and(|n| user.can_namespace(n))) {
        return Err(AppError::Forbidden);
    }
    p.id = id;
    project::save(&state.db, &p).await?;
    audit(&state.db, &user.username, "save project", &p.name).await;
    Ok(Json(json!({ "id": id })))
}

pub async fn create_project(State(state): State<AppState>, user: User, Json(p): Json<Project>) -> AppResult<Json<Value>> {
    write(&state, &user, p, Uuid::new_v4()).await
}

pub async fn update_project(State(state): State<AppState>, user: User, Path(id): Path<Uuid>, Json(p): Json<Project>) -> AppResult<Json<Value>> {
    let old = project::find(&state.db, id).await?.ok_or(AppError::NotFound)?;
    if !user.can_cluster(old.cluster_id) {
        return Err(AppError::Forbidden);
    }
    write(&state, &user, p, id).await
}

pub async fn delete_project(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let old = project::find(&state.db, id).await?.ok_or(AppError::NotFound)?;
    if !user.can_cluster(old.cluster_id) {
        return Err(AppError::Forbidden);
    }
    sqlx::query("DELETE FROM projects WHERE id = $1")
        .bind(id.to_string())
        .execute(&state.db)
        .await?;
    audit(&state.db, &user.username, "delete project", &old.name).await;
    Ok(Json(json!({"ok": true})))
}
