use super::database::{Db, now_text, parse_id};
use crate::search::parallel_search::SearchResults;
use crate::search::types::SearchRequest;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct HistoryEntry {
    pub id: Uuid,
    pub username: String,
    pub search_value: String,
    pub time_range: Value,
    pub result_summary: Value,
    pub search_timestamp: String,
}

pub async fn save(db: &Db, user_id: Uuid, req: &SearchRequest, res: &SearchResults) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO search_history (id, user_id, cluster_id, search_value, time_range, result_summary, results, search_timestamp) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(res.id.to_string())
    .bind(user_id.to_string())
    .bind(req.cluster_id.map(|c| c.to_string()).unwrap_or_default())
    .bind(req.value.clone())
    .bind(serde_json::to_string(&req.time)?)
    .bind(serde_json::to_string(&res.summary)?)
    .bind(serde_json::to_string(res)?)
    .bind(now_text())
    .execute(db)
    .await?;
    Ok(())
}

/// The cluster a saved search read, if any.
pub async fn cluster(db: &Db, id: Uuid) -> sqlx::Result<Option<Uuid>> {
    let row: Option<(String,)> = sqlx::query_as("SELECT cluster_id FROM search_history WHERE id = $1")
        .bind(id.to_string())
        .fetch_optional(db)
        .await?;
    Ok(row.and_then(|(c,)| Uuid::parse_str(&c).ok()))
}

/// `only` limits to one user's searches.
pub async fn list(db: &Db, only: Option<Uuid>) -> sqlx::Result<Vec<HistoryEntry>> {
    let rows: Vec<(String, String, String, String, String, String)> = sqlx::query_as(
        "SELECT h.id, u.username, h.search_value, h.time_range, h.result_summary, h.search_timestamp \
         FROM search_history h JOIN users u ON u.id = h.user_id \
         WHERE $1 = '' OR h.user_id = $1 ORDER BY h.search_timestamp DESC LIMIT 200",
    )
    .bind(only.map(|u| u.to_string()).unwrap_or_default())
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, username, search_value, time, summary, search_timestamp)| HistoryEntry {
            id: parse_id(&id),
            username,
            search_value,
            time_range: serde_json::from_str(&time).unwrap_or_default(),
            result_summary: serde_json::from_str(&summary).unwrap_or_default(),
            search_timestamp,
        })
        .collect())
}

pub async fn load(db: &Db, id: Uuid, only: Option<Uuid>) -> anyhow::Result<Option<SearchResults>> {
    let row: Option<(String,)> = sqlx::query_as("SELECT results FROM search_history WHERE id = $1 AND ($2 = '' OR user_id = $2)")
        .bind(id.to_string())
        .bind(only.map(|u| u.to_string()).unwrap_or_default())
        .fetch_optional(db)
        .await?;
    Ok(row.map(|r| serde_json::from_str(&r.0)).transpose()?)
}

/// How many searches history keeps for each user (newest first); older ones are deleted with their results.
pub const DEFAULT_KEEP: i64 = 20;

pub async fn keep(db: &Db) -> anyhow::Result<i64> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM settings WHERE name = 'history_keep'")
        .fetch_optional(db)
        .await?;
    Ok(row.and_then(|(v,)| v.parse().ok()).unwrap_or(DEFAULT_KEEP))
}

pub async fn set_keep(db: &Db, n: i64) -> anyhow::Result<()> {
    sqlx::query("INSERT INTO settings (name, value) VALUES ('history_keep', $1) ON CONFLICT (name) DO UPDATE SET value = excluded.value")
        .bind(n.to_string())
        .execute(db)
        .await?;
    trim(db).await
}

/// Deletes all but each user's newest searches.
pub async fn trim(db: &Db) -> anyhow::Result<()> {
    let n = keep(db).await?;
    let users: Vec<(String,)> = sqlx::query_as("SELECT DISTINCT user_id FROM search_history").fetch_all(db).await?;
    for (user,) in users {
        sqlx::query(
            "DELETE FROM search_history WHERE user_id = $1 AND id NOT IN \
             (SELECT id FROM search_history WHERE user_id = $1 ORDER BY search_timestamp DESC LIMIT $2)",
        )
        .bind(user)
        .bind(n)
        .execute(db)
        .await?;
    }
    Ok(())
}

/// `only` limits to one user's searches. Returns how many were deleted.
pub async fn delete(db: &Db, id: Option<Uuid>, only: Option<Uuid>) -> anyhow::Result<u64> {
    let r = sqlx::query("DELETE FROM search_history WHERE ($1 = '' OR id = $1) AND ($2 = '' OR user_id = $2)")
        .bind(id.map(|u| u.to_string()).unwrap_or_default())
        .bind(only.map(|u| u.to_string()).unwrap_or_default())
        .execute(db)
        .await?;
    Ok(r.rows_affected())
}
