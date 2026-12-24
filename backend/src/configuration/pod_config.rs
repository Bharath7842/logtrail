//! Settings are stored against the workload, so they survive pod replacement.
use crate::storage::database::{Db, parse_id};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SearchConfiguration {
    #[serde(default)]
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PodConfiguration {
    #[serde(default)]
    pub id: Uuid,
    pub cluster_id: Uuid,
    pub workload_reference: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub serial_number: i32,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default)]
    pub group_name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub search_configuration: SearchConfiguration,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    cluster_id: String,
    workload_reference: String,
    display_name: String,
    serial_number: i64,
    sort_order: i64,
    group_name: String,
    enabled: i64,
    search_configuration: String,
}

pub async fn for_cluster(db: &Db, cluster: Uuid) -> sqlx::Result<Vec<PodConfiguration>> {
    let rows: Vec<Row> = sqlx::query_as("SELECT * FROM pod_configurations WHERE cluster_id = $1 ORDER BY sort_order")
        .bind(cluster.to_string())
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| PodConfiguration {
            id: parse_id(&r.id),
            cluster_id: parse_id(&r.cluster_id),
            workload_reference: r.workload_reference,
            display_name: r.display_name,
            serial_number: r.serial_number as i32,
            sort_order: r.sort_order as i32,
            group_name: r.group_name,
            enabled: r.enabled != 0,
            search_configuration: serde_json::from_str(&r.search_configuration).unwrap_or_default(),
        })
        .collect())
}
