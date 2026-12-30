use crate::cloud::{Cloud, Connection, DiscoveredCluster};
use crate::configuration::search_rules::{SearchRule, SearchRuleRow};
use crate::crypto::Vault;
use crate::detection::error_detector::DetectionRule;
use crate::error::{AppError, AppResult};
use crate::search::parallel_search::{Progress, SearchResults};
use crate::sources::server::Server;
use crate::storage::database::{Db, list_from, parse_id};
use crate::trace::Flow;
use anyhow::Context;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub struct Config {
    pub data_dir: PathBuf,
    pub max_concurrency: usize,
    pub max_log_bytes: u64,
    pub secure_cookies: bool,
    /// Where Ollama answers, and a model to offer besides gpt-oss.
    pub ollama_url: String,
    pub ollama_model: Option<String>,
    /// The `claude` program.
    pub claude_cli: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub role: String,
    /// None means all.
    pub allowed_clusters: Option<Vec<Uuid>>,
    pub allowed_namespaces: Option<Vec<String>>,
    pub allowed_servers: Option<Vec<Uuid>>,
}

impl User {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }
    pub fn require_admin(&self) -> AppResult<()> {
        if self.is_admin() { Ok(()) } else { Err(AppError::Forbidden) }
    }
    pub fn can_cluster(&self, id: Uuid) -> bool {
        self.is_admin() || self.allowed_clusters.as_ref().is_none_or(|l| l.contains(&id))
    }
    pub fn can_server(&self, id: Uuid) -> bool {
        self.is_admin() || self.allowed_servers.as_ref().is_none_or(|l| l.contains(&id))
    }
    pub fn can_namespace(&self, name: &str) -> bool {
        self.is_admin() || self.allowed_namespaces.as_ref().is_none_or(|l| l.iter().any(|n| n == name))
    }
    /// The namespaces to read, given what was asked for. None means all.
    pub fn namespaces_within(&self, asked: &[String]) -> anyhow::Result<Option<Vec<String>>> {
        if !asked.is_empty() {
            anyhow::ensure!(asked.iter().all(|n| self.can_namespace(n)), "You don't have access to one of these namespaces");
            return Ok(Some(asked.to_vec()));
        }
        Ok(if self.is_admin() { None } else { self.allowed_namespaces.clone() })
    }
}

pub struct Job {
    pub user_id: Uuid,
    pub cancel: CancellationToken,
    pub progress: tokio::sync::watch::Receiver<Progress>,
    pub results: Option<Arc<SearchResults>>,
}

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub vault: Vault,
    pub cloud: Arc<Cloud>,
    pub config: Arc<Config>,
    pub jobs: Arc<Mutex<HashMap<Uuid, Job>>>,
    /// Failed sign-ins per user name, to slow down guessing.
    pub failures: Arc<Mutex<HashMap<String, (u32, std::time::Instant)>>>,
}

#[derive(sqlx::FromRow)]
pub struct ConnectionRow {
    pub provider: String,
    pub region: String,
    pub authentication_reference: String,
    /// Base64 of the sealed JSON; '' when there are no secrets.
    pub secret_encrypted: String,
}

#[derive(sqlx::FromRow)]
pub struct UserRow {
    id: String,
    username: String,
    role: String,
    allowed_clusters: String,
    allowed_namespaces: String,
    allowed_servers: String,
}

impl From<UserRow> for User {
    fn from(r: UserRow) -> Self {
        User {
            id: parse_id(&r.id),
            username: r.username,
            role: r.role,
            allowed_clusters: list_from(&r.allowed_clusters),
            allowed_namespaces: list_from(&r.allowed_namespaces),
            allowed_servers: list_from(&r.allowed_servers),
        }
    }
}

impl AppState {
    pub fn connection_from(&self, row: ConnectionRow) -> anyhow::Result<Connection> {
        let secrets = if row.secret_encrypted.is_empty() {
            Default::default()
        } else {
            serde_json::from_slice(&self.vault.open(&STANDARD.decode(&row.secret_encrypted)?)?)?
        };
        Ok(Connection {
            provider: row.provider,
            region: row.region,
            auth: serde_json::from_str(&row.authentication_reference)?,
            secrets,
        })
    }

    pub async fn connection(&self, id: &str) -> anyhow::Result<Option<Connection>> {
        let row: Option<ConnectionRow> =
            sqlx::query_as("SELECT provider, region, authentication_reference, secret_encrypted FROM cloud_connections WHERE id = $1")
                .bind(id.to_string())
                .fetch_optional(&self.db)
                .await?;
        row.map(|r| self.connection_from(r)).transpose()
    }

    pub async fn cluster_parts(&self, cluster_id: Uuid) -> anyhow::Result<(Connection, DiscoveredCluster)> {
        let (connection_id, name, endpoint, status, details): (String, String, String, String, String) =
            sqlx::query_as("SELECT connection_id, cluster_name, cluster_endpoint, connection_status, details FROM clusters WHERE id = $1")
                .bind(cluster_id.to_string())
                .fetch_optional(&self.db)
                .await?
                .context("cluster not found")?;
        let conn = self.connection(&connection_id).await?.context("connection not found")?;
        Ok((
            conn,
            DiscoveredCluster {
                name,
                endpoint,
                status,
                details: serde_json::from_str(&details)?,
            },
        ))
    }

    pub async fn cluster_client(&self, cluster_id: Uuid) -> anyhow::Result<(kube::Client, DiscoveredCluster)> {
        let (conn, cluster) = self.cluster_parts(cluster_id).await?;
        Ok((self.cloud.client(&conn, &cluster).await?, cluster))
    }

    pub fn server_key(&self, server: &Server) -> anyhow::Result<Option<Vec<u8>>> {
        server.key_encrypted.as_deref().map(|k| self.vault.open(k)).transpose()
    }

    pub fn server_passphrase(&self, server: &Server) -> anyhow::Result<Option<String>> {
        server
            .passphrase_encrypted
            .as_deref()
            .map(|k| self.vault.open(k).map(|v| String::from_utf8_lossy(&v).into_owned()))
            .transpose()
    }

    pub async fn search_rules(&self, cluster: Option<Uuid>) -> anyhow::Result<Vec<SearchRule>> {
        let rows: Vec<SearchRuleRow> = sqlx::query_as("SELECT * FROM search_rules WHERE cluster_id = '' OR cluster_id = $1 ORDER BY cluster_id, search_text")
            .bind(cluster.map(|c| c.to_string()).unwrap_or_default())
            .fetch_all(&self.db)
            .await?;
        Ok(rows.into_iter().map(SearchRule::from).collect())
    }

    pub async fn flows(&self) -> anyhow::Result<Vec<(Uuid, Flow)>> {
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT id, definition FROM flows ORDER BY name").fetch_all(&self.db).await?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, d)| Some((parse_id(&id), serde_json::from_str(&d).ok()?)))
            .collect())
    }

    pub async fn custom_detection_rules(&self) -> anyhow::Result<Vec<DetectionRule>> {
        let rows: Vec<(String, String, String, String)> = sqlx::query_as("SELECT name, pattern, classification, severity FROM detection_rules")
            .fetch_all(&self.db)
            .await?;
        Ok(rows
            .into_iter()
            .map(|(name, pattern, classification, severity)| DetectionRule {
                name,
                pattern,
                classification,
                severity,
            })
            .collect())
    }
}
