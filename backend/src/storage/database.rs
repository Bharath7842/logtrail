//! SQLite by default; set DATABASE_URL to a postgres:// address to use Postgres instead.
use chrono::{SecondsFormat, Utc};
use sqlx::AnyPool;
use sqlx::any::{AnyPoolOptions, install_default_drivers};
use uuid::Uuid;

pub type Db = AnyPool;

pub async fn connect(url: &str) -> anyhow::Result<Db> {
    install_default_drivers();
    let sqlite = url.starts_with("sqlite:");
    let mut tries = 0;
    let pool = loop {
        match AnyPoolOptions::new().max_connections(if sqlite { 4 } else { 10 }).connect(url).await {
            Ok(p) => break p,
            // A database pod may still be starting.
            Err(e) if !sqlite && tries < 30 => {
                tries += 1;
                tracing::info!("waiting for the database: {e}");
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
            Err(e) => return Err(e.into()),
        }
    };
    if sqlite {
        sqlx::raw_sql("PRAGMA journal_mode=WAL").execute(&pool).await?;
    }
    sqlx::raw_sql(include_str!("schema.sql")).execute(&pool).await?;
    // Added after the table first shipped; fails harmlessly when the column is already there.
    for column in [
        "ALTER TABLE projects ADD COLUMN namespace TEXT NOT NULL DEFAULT ''",
        // Who added a cluster or project; '' is shown to admins only.
        "ALTER TABLE projects ADD COLUMN owner_id TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE cloud_connections ADD COLUMN owner_id TEXT NOT NULL DEFAULT ''",
    ] {
        let _ = sqlx::raw_sql(column).execute(&pool).await;
    }
    Ok(pool)
}

/// Fixed width, so times sort correctly as text.
pub fn now_text() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true)
}

pub fn parse_id(text: &str) -> Uuid {
    Uuid::parse_str(text).unwrap_or_default()
}

/// '' means "all".
pub fn list_from<T: serde::de::DeserializeOwned>(text: &str) -> Option<Vec<T>> {
    if text.is_empty() {
        return None;
    }
    // A damaged value must not widen access.
    Some(serde_json::from_str(text).unwrap_or_default())
}

pub fn list_text<T: serde::Serialize>(list: &Option<Vec<T>>) -> String {
    list.as_ref()
        .map(|l| serde_json::to_string(l).unwrap_or_else(|_| "[]".into()))
        .unwrap_or_default()
}

pub async fn audit(pool: &Db, username: &str, action: &str, detail: &str) {
    let r = sqlx::query("INSERT INTO audit_log (id, username, action, detail, at) VALUES ($1, $2, $3, $4, $5)")
        .bind(Uuid::new_v4().to_string())
        .bind(username.to_string())
        .bind(action.to_string())
        .bind(crate::masking::mask(detail).into_owned())
        .bind(now_text())
        .execute(pool)
        .await;
    if let Err(e) = r {
        tracing::error!("audit: {e}");
    }
}
