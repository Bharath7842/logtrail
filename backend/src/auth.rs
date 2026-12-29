//! Sign-in with Argon2 password hashes and server-side sessions in an HttpOnly cookie.
use crate::error::AppError;
use crate::state::{AppState, User, UserRow};
use crate::storage::database::Db;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::{Argon2, password_hash::phc::PasswordHash};
use axum::extract::FromRequestParts;
use axum::http::{Method, header, request::Parts};
use sha2::{Digest, Sha256};

pub const COOKIE: &str = "logtrail_session";

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    anyhow::ensure!(password.len() >= 10, "Use a password of at least 10 characters");
    Ok(Argon2::default()
        .hash_password(password.as_bytes())
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .to_string())
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
}

pub fn new_token() -> String {
    hex::encode(rand::random::<[u8; 32]>())
}

pub fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Creates the first admin. An existing account is never changed.
pub async fn ensure_admin(db: &Db, username: &str, password: Option<String>) -> anyhow::Result<()> {
    let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM users").fetch_one(db).await?;
    if count > 0 {
        return Ok(());
    }
    let generated = password.is_none();
    let password = password.unwrap_or_else(|| new_token()[..20].to_string());
    sqlx::query("INSERT INTO users (id, username, password_hash, role) VALUES ($1, $2, $3, 'admin')")
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(username.to_string())
        .bind(hash_password(&password)?)
        .execute(db)
        .await?;
    if generated {
        // Shown once, only when no password was given.
        println!("\n  First sign-in  ->  user: {username}   password: {password}\n  Change it under Account after signing in.\n");
    } else {
        tracing::info!("created admin account \"{username}\"");
    }
    Ok(())
}

pub fn session_token(headers: &axum::http::HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|c| c.trim().strip_prefix(COOKIE)?.strip_prefix('='))
}

impl FromRequestParts<AppState> for User {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        // Another website cannot add this header without a CORS preflight, which is never granted.
        if parts.method != Method::GET && parts.headers.get("x-requested-with").is_none() {
            return Err(AppError::Forbidden);
        }
        let token = session_token(&parts.headers).ok_or(AppError::Unauthorized)?;
        let row: Option<UserRow> = sqlx::query_as(
            "SELECT u.id, u.username, u.role, u.allowed_clusters, u.allowed_namespaces, u.allowed_servers \
             FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = $1 AND s.expires_at > $2",
        )
        .bind(token_hash(token))
        .bind(chrono::Utc::now().timestamp())
        .fetch_optional(&state.db)
        .await?;
        let mut user = row.map(User::from).ok_or(AppError::Unauthorized)?;
        if !user.is_admin() {
            // Everyone but an admin reaches only the clusters they added themselves.
            let owned: Vec<(String,)> =
                sqlx::query_as("SELECT c.id FROM clusters c JOIN cloud_connections cc ON cc.id = c.connection_id WHERE cc.owner_id = $1")
                    .bind(user.id.to_string())
                    .fetch_all(&state.db)
                    .await?;
            let owned: Vec<uuid::Uuid> = owned.iter().map(|(id,)| crate::storage::database::parse_id(id)).collect();
            user.allowed_clusters = Some(match user.allowed_clusters.take() {
                Some(list) => owned.into_iter().filter(|id| list.contains(id)).collect(),
                None => owned,
            });
            // The same for servers.
            let owned: Vec<(String,)> = sqlx::query_as("SELECT id FROM servers WHERE owner_id = $1")
                .bind(user.id.to_string())
                .fetch_all(&state.db)
                .await?;
            let owned: Vec<uuid::Uuid> = owned.iter().map(|(id,)| crate::storage::database::parse_id(id)).collect();
            user.allowed_servers = Some(match user.allowed_servers.take() {
                Some(list) => owned.into_iter().filter(|id| list.contains(id)).collect(),
                None => owned,
            });
        }
        Ok(user)
    }
}
