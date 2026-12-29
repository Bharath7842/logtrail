//! Projects: a cluster, its pods in order and a script per step, set up once and used for every search.
//! Each user sees and changes only their own projects; an admin sees every project.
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
    Ok(Json(all.into_iter().filter(|p| p.visible_to(&user)).collect()))
}

async fn write(state: &AppState, user: &User, mut p: Project, id: Uuid, owner: Uuid) -> AppResult<Json<Value>> {
    p.check().map_err(|e| AppError::BadRequest(e.to_string()))?;
    let has_pods = !p.workloads().is_empty();
    if has_pods && (!user.can_cluster(p.cluster_id) || (!p.namespace.is_empty() && !user.can_namespace(&p.namespace))) {
        return Err(AppError::Forbidden);
    }
    // A server step must name one of that server's own log paths, or a file in one.
    for (id, paths) in p.servers() {
        if !user.can_server(id) {
            return Err(AppError::Forbidden);
        }
        let server = crate::sources::server::find(&state.db, id)
            .await?
            .ok_or_else(|| AppError::BadRequest("A step names a server that no longer exists".into()))?;
        if let Some(bad) = paths.iter().find(|path| !server.covers(path)) {
            return Err(AppError::BadRequest(format!("{bad} is not one of {}'s log paths", server.name)));
        }
    }
    p.id = id;
    p.owner_id = owner;
    project::save(&state.db, &p).await?;
    audit(&state.db, &user.username, "save project", &p.name).await;
    Ok(Json(json!({ "id": id })))
}

pub async fn create_project(State(state): State<AppState>, user: User, Json(p): Json<Project>) -> AppResult<Json<Value>> {
    write(&state, &user, p, Uuid::new_v4(), user.id).await
}

pub async fn update_project(State(state): State<AppState>, user: User, Path(id): Path<Uuid>, Json(p): Json<Project>) -> AppResult<Json<Value>> {
    let old = project::find(&state.db, id).await?.ok_or(AppError::NotFound)?;
    if !old.visible_to(&user) {
        return Err(AppError::NotFound);
    }
    write(&state, &user, p, id, old.owner_id).await
}

pub async fn delete_project(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let old = project::find(&state.db, id).await?.ok_or(AppError::NotFound)?;
    if !old.visible_to(&user) {
        return Err(AppError::NotFound);
    }
    sqlx::query("DELETE FROM projects WHERE id = $1")
        .bind(id.to_string())
        .execute(&state.db)
        .await?;
    audit(&state.db, &user.username, "delete project", &old.name).await;
    Ok(Json(json!({"ok": true})))
}
