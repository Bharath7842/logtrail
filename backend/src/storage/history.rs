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
