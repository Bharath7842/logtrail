//! The chats about a search's results and about the health of a server or a cluster.
use crate::ai::{self, Chat, EngineInfo, Turn};
use crate::error::{AppError, AppResult};
use crate::kubernetes::health::ClusterHealth;
use crate::sources::{health::Health, server};
use crate::state::{AppState, User};
use crate::storage::{database::audit, history};
use axum::Json;
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{Semaphore, SemaphorePermit, mpsc::Sender};
use uuid::Uuid;

/// Answers being written at once, for everyone together: each keeps a model and the servers busy.
static ANSWERS: Semaphore = Semaphore::const_new(3);

pub async fn engines(State(state): State<AppState>, _user: User) -> Json<Vec<EngineInfo>> {
    Json(ai::engines(&state.config).await)
}

#[derive(Deserialize)]
pub struct Question {
    engine: String,
    /// The talk so far; the last one is the question.
    messages: Vec<Turn>,
}

fn bad(m: &str) -> AppError {
    AppError::BadRequest(m.into())
}

/// The last question, when the talk is one that can be answered.
fn question(messages: &[Turn]) -> AppResult<&str> {
    let last = messages.last().filter(|m| m.role == "user" && !m.content.trim().is_empty());
    let last = last.ok_or_else(|| bad("Type a question"))?;
    if messages.len() > 40 || messages.iter().map(|m| m.content.len()).sum::<usize>() > 40_000 {
        return Err(bad("This chat is too long. Start a new one."));
    }
    Ok(&last.content)
}

fn free_place() -> AppResult<SemaphorePermit<'static>> {
    ANSWERS
        .try_acquire()
        .map_err(|_| bad("Three questions are being answered already. Try again in a moment."))
}

/// Sends an answer to the screen as it is written.
fn stream<A: FnOnce(Sender<Value>) -> W, W: Future<Output = anyhow::Result<()>> + Send + 'static>(
    busy: SemaphorePermit<'static>,
    answer: A,
) -> impl IntoResponse + use<A, W> {
    let (tx, rx) = tokio::sync::mpsc::channel(64);
    let work = answer(tx.clone());
    tokio::spawn(async move {
        let _busy = busy;
        // Stops the model and any search when the screen has gone or Stop was pressed.
        let outcome = tokio::select! {
            r = tokio::time::timeout(std::time::Duration::from_secs(900), work) => r,
            _ = tx.closed() => return,
        };
        let last = match outcome {
            Ok(Ok(())) => json!({ "done": true }),
            Ok(Err(e)) => json!({ "error": crate::masking::mask(&format!("{e:#}")) }),
            Err(_) => json!({ "error": "This took longer than 15 minutes. Ask a narrower question." }),
        };
        let _ = tx.send(last).await;
    });
    super::json_lines(rx)
}

pub async fn ask(State(state): State<AppState>, user: User, Path(id): Path<Uuid>, Json(q): Json<Question>) -> AppResult<impl IntoResponse> {
    let question = question(&q.messages)?;
    let results = super::search::load(&state, &user, id).await?;
    let cluster_id = history::cluster(&state.db, id).await?;
    let engine = ai::engine(&state.config, &q.engine).await.map_err(|e| bad(&format!("{e:#}")))?;
    let busy = free_place()?;
    audit(&state.db, &user.username, "ask AI", &format!("{}: {question}", q.engine)).await;
    let chat = Chat {
        state,
        user,
        results,
        cluster_id,
        engine,
    };
    Ok(stream(busy, |tx| async move { chat.answer(q.messages, &tx).await }))
}

#[derive(Deserialize)]
pub struct HealthQuestion<H> {
    engine: String,
    messages: Vec<Turn>,
    /// The reading on the screen, so that the answer is about the numbers the user sees.
    health: H,
}

pub async fn ask_health(State(state): State<AppState>, user: User, Path(id): Path<Uuid>, Json(q): Json<HealthQuestion<Health>>) -> AppResult<impl IntoResponse> {
    if !user.can_server(id) {
        return Err(AppError::Forbidden);
    }
    let question = question(&q.messages)?;
    let server = server::find(&state.db, id).await?.ok_or(AppError::NotFound)?;
    let engine = ai::engine(&state.config, &q.engine).await.map_err(|e| bad(&format!("{e:#}")))?;
    let busy = free_place()?;
    audit(&state.db, &user.username, "ask AI", &format!("{}: {}: {question}", q.engine, server.name)).await;
    Ok(stream(busy, |tx| async move {
        ai::answer_health(&state.config, &engine, ai::Reading::Server(&server.name, &q.health), q.messages, &tx).await
    }))
}

pub async fn ask_cluster_health(
    State(state): State<AppState>,
    user: User,
    Path(id): Path<Uuid>,
    Json(q): Json<HealthQuestion<ClusterHealth>>,
) -> AppResult<impl IntoResponse> {
    if !user.can_cluster(id) {
        return Err(AppError::Forbidden);
    }
    let question = question(&q.messages)?;
    let (_, cluster) = state.cluster_parts(id).await?;
    let engine = ai::engine(&state.config, &q.engine).await.map_err(|e| bad(&format!("{e:#}")))?;
    let busy = free_place()?;
    audit(&state.db, &user.username, "ask AI", &format!("{}: {}: {question}", q.engine, cluster.name)).await;
    Ok(stream(busy, |tx| async move {
        ai::answer_health(&state.config, &engine, ai::Reading::Cluster(&cluster.name, &q.health), q.messages, &tx).await
    }))
}
