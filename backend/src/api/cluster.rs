//! Cloud connections, clusters, pods and their saved arrangement.
use crate::cloud::{Connection, SECRET_KEYS};
use crate::configuration::pod_config::{self, PodConfiguration, SearchConfiguration};
use crate::error::{AppError, AppResult};
use crate::kubernetes::{connection, discovery, health};
use crate::masking::mask;
use crate::state::{AppState, User};
use crate::storage::database::{audit, now_text, parse_id};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;
use axum::response::sse::{Event, KeepAlive, Sse};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures::{Stream, StreamExt};
use k8s_openapi::api::core::v1::Pod;
use kube::api::{Api, LogParams};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::convert::Infallible;
use tokio::io::AsyncBufReadExt;
use tokio_util::compat::FuturesAsyncReadCompatExt;
use uuid::Uuid;

#[derive(Deserialize)]
pub struct Connect {
    name: String,
    provider: String,
    #[serde(default)]
    region: String,
    /// Every other field of the form.
    #[serde(default)]
    fields: Map<String, Value>,
}

async fn save_clusters(state: &AppState, connection_id: Uuid, conn: &Connection) -> anyhow::Result<usize> {
    let found = state.cloud.list_clusters(conn).await?;
    for c in &found {
        sqlx::query(
            "INSERT INTO clusters (id, connection_id, cluster_name, cluster_endpoint, details) VALUES ($1,$2,$3,$4,$5) \
             ON CONFLICT (connection_id, cluster_name, details) DO UPDATE SET cluster_endpoint = EXCLUDED.cluster_endpoint",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(connection_id.to_string())
        .bind(c.name.clone())
        .bind(c.endpoint.clone())
        .bind(c.details.to_string())
        .execute(&state.db)
        .await?;
    }
    Ok(found.len())
}

fn connection_of(body: &Connect) -> Connection {
    let (secrets, mut auth): (Map<String, Value>, Map<String, Value>) = body
        .fields
        .clone()
        .into_iter()
        .filter(|(_, v)| v.as_str().is_none_or(|s| !s.trim().is_empty()))
        .partition(|(k, _)| SECRET_KEYS.contains(&k.as_str()));
    if body.provider == "k8s" {
        // One cluster per connection: it goes by the name typed in the form.
        auth.insert("cluster_name".into(), Value::String(body.name.trim().to_string()));
    }
    Connection {
        provider: body.provider.clone(),
        region: body.region.trim().to_string(),
        auth,
        secrets,
    }
}

/// Tries a cluster given by endpoint, CA certificate and token without saving it, so the form can say
/// at once whether it is reachable, signed in and allowed to read pod logs.
pub async fn try_cluster(State(state): State<AppState>, user: User, Json(body): Json<Connect>) -> AppResult<Json<Value>> {
    if body.provider != "k8s" {
        return Err(AppError::BadRequest(
            "Only a cluster given by endpoint and token can be tried before saving".into(),
        ));
    }
    let conn = connection_of(&body);
    let mut checks = vec![connection::Check::new(
        "Endpoint, certificate and token entered",
        state.cloud.authenticate(&conn).await.map_err(|e| format!("{e:#}")),
    )];
    if checks[0].ok {
        let cluster = state.cloud.list_clusters(&conn).await?.remove(0);
        match state.cloud.client(&conn, &cluster).await {
            Ok(client) => checks.extend(connection::test(&client, &[]).await),
            Err(e) => checks.push(connection::Check::new("Kubernetes client", Err(format!("{e:#}")))),
        }
    }
    let connected = checks.iter().all(|c| c.ok);
    audit(&state.db, &user.username, "try cluster", &format!("{} connected={connected}", body.name)).await;
    Ok(Json(json!({ "connected": connected, "checks": checks })))
}

/// Signs in to the cloud, saves the connection and lists its clusters.
pub async fn connect(State(state): State<AppState>, user: User, Json(body): Json<Connect>) -> AppResult<Json<Value>> {
    // The other ways can use this machine's own role, files or service account, so they are for admins.
    if body.provider != "k8s" {
        user.require_admin()?;
    }
    if body.name.trim().is_empty() || !["k8s", "aws", "oci", "azure", "gcp", "kubeconfig", "mock"].contains(&body.provider.as_str()) {
        return Err(AppError::BadRequest("Give the connection a name and pick a provider".into()));
    }
    let conn = connection_of(&body);
    let identity = state.cloud.authenticate(&conn).await.map_err(|e| AppError::BadRequest(format!("{e:#}")))?;
    let sealed = if conn.secrets.is_empty() {
        String::new()
    } else {
        STANDARD.encode(state.vault.seal(&serde_json::to_vec(&conn.secrets).map_err(anyhow::Error::from)?)?)
    };
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO cloud_connections (id, name, provider, account_identifier, region, authentication_reference, secret_encrypted, created_at, owner_id) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)")
        .bind(id.to_string())
        .bind(body.name.trim().to_string())
        .bind(conn.provider.clone())
        .bind(identity.clone())
        .bind(conn.region.clone())
        .bind(Value::Object(conn.auth.clone()).to_string())
        .bind(sealed)
        .bind(now_text())
        .bind(user.id.to_string())
        .execute(&state.db)
        .await?;
    audit(&state.db, &user.username, "connect cloud", &format!("{} {}", conn.provider, identity)).await;
    // Sign-in worked, but that alone does not mean any cluster is connected.
    let (clusters, warning) = match save_clusters(&state, id, &conn).await {
        Ok(n) => (n, None),
        Err(e) => (0, Some(format!("Signed in, but clusters could not be listed: {}", mask(&format!("{e:#}"))))),
    };
    Ok(Json(json!({ "id": id, "identity": identity, "clusters": clusters, "warning": warning })))
}

/// An admin may change any connection; anyone else only their own.
async fn may_change(state: &AppState, user: &User, id: Uuid) -> AppResult<()> {
    let row: Option<(String,)> = sqlx::query_as("SELECT owner_id FROM cloud_connections WHERE id = $1")
        .bind(id.to_string())
        .fetch_optional(&state.db)
        .await?;
    match row {
        Some((owner,)) if user.is_admin() || owner == user.id.to_string() => Ok(()),
        _ => Err(AppError::NotFound),
    }
}

pub async fn connections(State(state): State<AppState>, user: User) -> AppResult<Json<Vec<Value>>> {
    let rows: Vec<(String, String, String, String, String)> =
        sqlx::query_as("SELECT id, name, provider, account_identifier, region FROM cloud_connections WHERE $1 = '' OR owner_id = $1 ORDER BY created_at")
            .bind(if user.is_admin() { String::new() } else { user.id.to_string() })
            .fetch_all(&state.db)
            .await?;
    Ok(Json(
        rows.into_iter()
            .map(|(id, name, provider, account, region)| json!({"id": id, "name": name, "provider": provider, "account_identifier": account, "region": region}))
            .collect(),
    ))
}

pub async fn discover(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    may_change(&state, &user, id).await?;
    let conn = state.connection(&id.to_string()).await?.ok_or(AppError::NotFound)?;
    Ok(Json(json!({ "clusters": save_clusters(&state, id, &conn).await? })))
}

pub async fn delete_connection(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    may_change(&state, &user, id).await?;
    sqlx::query("DELETE FROM search_rules WHERE cluster_id IN (SELECT id FROM clusters WHERE connection_id = $1)")
        .bind(id.to_string())
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM cloud_connections WHERE id = $1")
        .bind(id.to_string())
        .execute(&state.db)
        .await?;
    audit(&state.db, &user.username, "delete connection", &id.to_string()).await;
    Ok(Json(json!({"ok": true})))
}

pub async fn clusters(State(state): State<AppState>, user: User) -> AppResult<Json<Vec<Value>>> {
    let rows: Vec<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT c.id, c.cluster_name, c.connection_status, cc.provider, cc.name FROM clusters c JOIN cloud_connections cc ON cc.id = c.connection_id ORDER BY cc.created_at, c.cluster_name",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows
        .into_iter()
        .filter(|r| user.can_cluster(parse_id(&r.0)))
        .map(|(id, name, status, provider, connection)| json!({"id": id, "cluster_name": name, "connection_status": status, "provider": provider, "connection": connection}))
        .collect()))
}

#[derive(Deserialize)]
pub struct ClusterQuery {
    cluster_id: Uuid,
}

fn allow(user: &User, cluster: Uuid) -> AppResult<()> {
    if user.can_cluster(cluster) { Ok(()) } else { Err(AppError::Forbidden) }
}

pub async fn test_connection(State(state): State<AppState>, user: User, Json(q): Json<ClusterQuery>) -> AppResult<Json<Value>> {
    allow(&user, q.cluster_id)?;
    let (conn, cluster) = state.cluster_parts(q.cluster_id).await?;
    let mut checks = vec![connection::Check::new(
        "Cloud sign-in",
        state.cloud.authenticate(&conn).await.map_err(|e| format!("{e:#}")),
    )];
    let available = if ["ACTIVE", "RUNNING", "Succeeded"].contains(&cluster.status.as_str())
        || cluster.status == "discovered"
        || cluster.status == "connected"
        || cluster.status == "failed"
    {
        Ok(format!("cluster {}", cluster.name))
    } else {
        Err(format!("cluster state is {}", cluster.status))
    };
    checks.push(connection::Check::new("Cluster available", available));
    match state.cloud.client(&conn, &cluster).await {
        Ok(client) => {
            let namespaces = user.namespaces_within(&[])?.unwrap_or_default();
            checks.extend(connection::test(&client, &namespaces).await);
        }
        Err(e) => checks.push(connection::Check::new("Kubernetes client", Err(format!("{e:#}")))),
    }
    let connected = checks.iter().all(|c| c.ok);
    sqlx::query("UPDATE clusters SET connection_status = $1 WHERE id = $2")
        .bind(if connected { "connected" } else { "failed" })
        .bind(q.cluster_id.to_string())
        .execute(&state.db)
        .await?;
    audit(&state.db, &user.username, "test connection", &format!("{} connected={connected}", cluster.name)).await;
    Ok(Json(json!({ "connected": connected, "checks": checks })))
}

pub async fn nodes(State(state): State<AppState>, user: User, Query(q): Query<ClusterQuery>) -> AppResult<Json<Vec<discovery::NodeInfo>>> {
    allow(&user, q.cluster_id)?;
    let (client, _) = state.cluster_client(q.cluster_id).await?;
    Ok(Json(discovery::nodes(&client).await?))
}

/// Pods, nodes, workloads and the rest, read from the cluster now. Nothing is stored.
pub async fn cluster_health(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<health::ClusterHealth>> {
    allow(&user, id)?;
    let bad = |e: anyhow::Error| AppError::BadRequest(mask(&format!("{e:#}")).into_owned());
    let (client, cluster) = state.cluster_client(id).await.map_err(bad)?;
    let only = user.namespaces_within(&[])?;
    let health = health::read(&client, only.as_deref()).await.map_err(bad)?;
    audit(&state.db, &user.username, "check cluster health", &cluster.name).await;
    Ok(Json(health))
}

pub async fn node_pools(State(state): State<AppState>, user: User, Query(q): Query<ClusterQuery>) -> AppResult<Json<Value>> {
    allow(&user, q.cluster_id)?;
    let (conn, cluster) = state.cluster_parts(q.cluster_id).await?;
    Ok(Json(json!(state.cloud.node_pools(&conn, &cluster).await?)))
}

pub async fn namespaces(State(state): State<AppState>, user: User, Query(q): Query<ClusterQuery>) -> AppResult<Json<Vec<String>>> {
    allow(&user, q.cluster_id)?;
    if let Some(mine) = user.namespaces_within(&[])? {
        return Ok(Json(mine));
    }
    let (client, _) = state.cluster_client(q.cluster_id).await?;
    Ok(Json(discovery::namespaces(&client).await.map_err(anyhow::Error::from)?))
}

/// The live inventory, joined with the saved display names and order.
pub async fn pods(State(state): State<AppState>, user: User, Query(q): Query<ClusterQuery>) -> AppResult<Json<Value>> {
    allow(&user, q.cluster_id)?;
    let (client, _) = state.cluster_client(q.cluster_id).await?;
    let only = user.namespaces_within(&[])?;
    let live = discovery::pods(&client, only.as_deref()).await?;
    let mut pods = Vec::new();
    for p in &live {
        let (id,): (String,) = sqlx::query_as(
            "INSERT INTO pods (id, cluster_id, actual_pod_name, namespace, node_name, workload_reference, container_metadata, last_seen) VALUES ($1,$2,$3,$4,$5,$6,$7,$8) \
             ON CONFLICT (cluster_id, namespace, actual_pod_name) DO UPDATE SET node_name = excluded.node_name, workload_reference = excluded.workload_reference, \
             container_metadata = excluded.container_metadata, last_seen = excluded.last_seen RETURNING id",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(q.cluster_id.to_string())
        .bind(p.name.clone())
        .bind(p.namespace.clone())
        .bind(p.node.clone())
        .bind(p.workload.clone())
        .bind(serde_json::to_string(&p.containers).map_err(anyhow::Error::from)?)
        .bind(now_text())
        .fetch_one(&state.db)
        .await?;
        let mut value = serde_json::to_value(p).map_err(anyhow::Error::from)?;
        value["id"] = json!(id);
        pods.push(value);
    }
    let configs = pod_config::for_cluster(&state.db, q.cluster_id).await?;
    let configs: Vec<_> = configs
        .into_iter()
        .filter(|c| c.workload_reference.split('/').next().is_some_and(|n| user.can_namespace(n)))
        .collect();
    Ok(Json(json!({ "pods": pods, "configurations": configs })))
}

/// Server-sent events whenever pods change, so the screen can refresh.
pub async fn watch(State(state): State<AppState>, user: User, Query(q): Query<ClusterQuery>) -> AppResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    allow(&user, q.cluster_id)?;
    let (client, _) = state.cluster_client(q.cluster_id).await?;
    let stream = discovery::changes(client, user.namespaces_within(&[])?).map(|c| Ok(Event::default().data(c)));
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

struct PodRow {
    cluster_id: Uuid,
    namespace: String,
    name: String,
    containers: Vec<discovery::Container>,
}

async fn pod_row(state: &AppState, user: &User, id: Uuid) -> AppResult<PodRow> {
    let (cluster, namespace, name, containers): (String, String, String, String) =
        sqlx::query_as("SELECT cluster_id, namespace, actual_pod_name, container_metadata FROM pods WHERE id = $1")
            .bind(id.to_string())
            .fetch_optional(&state.db)
            .await?
            .ok_or(AppError::NotFound)?;
    let row = PodRow {
        cluster_id: parse_id(&cluster),
        namespace,
        name,
        containers: serde_json::from_str(&containers).unwrap_or_default(),
    };
    if !user.can_cluster(row.cluster_id) || !user.can_namespace(&row.namespace) {
        return Err(AppError::Forbidden);
    }
    Ok(row)
}

pub async fn containers(State(state): State<AppState>, user: User, Path(id): Path<Uuid>) -> AppResult<Json<Vec<discovery::Container>>> {
    Ok(Json(pod_row(&state, &user, id).await?.containers))
}

#[derive(Deserialize)]
pub struct LogQuery {
    container: Option<String>,
    #[serde(default)]
    previous: bool,
    #[serde(default)]
    follow: bool,
    tail: Option<i64>,
}

/// The last lines of a pod's log; with `follow=true`, a live stream.
pub async fn logs(State(state): State<AppState>, user: User, Path(id): Path<Uuid>, Query(q): Query<LogQuery>) -> AppResult<axum::response::Response> {
    let PodRow {
        cluster_id, namespace, name, ..
    } = pod_row(&state, &user, id).await?;
    let (client, _) = state.cluster_client(cluster_id).await?;
    let api: Api<Pod> = Api::namespaced(client, &namespace);
    let params = LogParams {
        container: q.container.clone(),
        previous: q.previous,
        follow: q.follow,
        timestamps: true,
        tail_lines: Some(q.tail.unwrap_or(500).clamp(1, 5000)),
        ..Default::default()
    };
    audit(&state.db, &user.username, "view log", &format!("{namespace}/{name}")).await;
    if q.follow {
        let reader = tokio::io::BufReader::new(api.log_stream(&name, &params).await.map_err(anyhow::Error::from)?.compat());
        let stream = futures::stream::unfold(reader.lines(), |mut lines| async move {
            let line = lines.next_line().await.ok()??;
            Some((Ok::<_, Infallible>(Event::default().data(mask(&line).replace('\r', " "))), lines))
        });
        return Ok(Sse::new(stream).keep_alive(KeepAlive::default()).into_response());
    }
    let text = api.logs(&name, &params).await.map_err(anyhow::Error::from)?;
    let lines: Vec<String> = text.lines().map(|l| mask(l).into_owned()).collect();
    Ok(Json(json!({ "lines": lines })).into_response())
}

async fn upsert(state: &AppState, c: &PodConfiguration) -> AppResult<Uuid> {
    let keywords = SearchConfiguration {
        keywords: c
            .search_configuration
            .keywords
            .iter()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
            .take(30)
            .collect(),
    };
    let (id,): (String,) = sqlx::query_as(
        "INSERT INTO pod_configurations (id, cluster_id, workload_reference, display_name, serial_number, sort_order, group_name, enabled, search_configuration) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT (cluster_id, workload_reference) DO UPDATE SET display_name = excluded.display_name, \
         serial_number = excluded.serial_number, sort_order = excluded.sort_order, group_name = excluded.group_name, enabled = excluded.enabled, \
         search_configuration = excluded.search_configuration RETURNING id",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(c.cluster_id.to_string())
    .bind(c.workload_reference.clone())
    .bind(c.display_name.trim().to_string())
    .bind(i64::from(c.serial_number))
    .bind(i64::from(c.sort_order))
    .bind(c.group_name.trim().to_string())
    .bind(i64::from(c.enabled))
    .bind(serde_json::to_string(&keywords).map_err(anyhow::Error::from)?)
    .fetch_one(&state.db)
    .await?;
    Ok(parse_id(&id))
}

fn may_configure(user: &User, c: &PodConfiguration) -> AppResult<()> {
    if user.can_cluster(c.cluster_id) && c.workload_reference.split('/').next().is_some_and(|n| user.can_namespace(n)) {
        Ok(())
    } else {
        Err(AppError::Forbidden)
    }
}

pub async fn save_configuration(State(state): State<AppState>, user: User, Json(c): Json<PodConfiguration>) -> AppResult<Json<Value>> {
    may_configure(&user, &c)?;
    Ok(Json(json!({ "id": upsert(&state, &c).await? })))
}

pub async fn update_configuration(State(state): State<AppState>, user: User, Path(id): Path<Uuid>, Json(c): Json<PodConfiguration>) -> AppResult<Json<Value>> {
    may_configure(&user, &c)?;
    let (cluster, workload): (String, String) = sqlx::query_as("SELECT cluster_id, workload_reference FROM pod_configurations WHERE id = $1")
        .bind(id.to_string())
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let cluster = parse_id(&cluster);
    if cluster != c.cluster_id || workload != c.workload_reference {
        return Err(AppError::BadRequest("This configuration belongs to another workload".into()));
    }
    Ok(Json(json!({ "id": upsert(&state, &c).await? })))
}

/// Saves the whole drag-and-drop arrangement at once.
pub async fn save_arrangement(State(state): State<AppState>, user: User, Json(list): Json<Vec<PodConfiguration>>) -> AppResult<Json<Value>> {
    for c in &list {
        may_configure(&user, c)?;
    }
    for c in &list {
        upsert(&state, c).await?;
    }
    Ok(Json(json!({ "saved": list.len() })))
}
