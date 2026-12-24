use crate::storage::database::parse_id;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

fn yes() -> bool {
    true
}
fn literal() -> String {
    "literal".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SearchRule {
    #[serde(default)]
    pub id: Uuid,
    /// None applies to every cluster.
    pub cluster_id: Option<Uuid>,
    pub search_text: String,
    pub replacement_text: String,
    #[serde(default = "literal")]
    pub matching_mode: String,
    #[serde(default)]
    pub case_sensitive: bool,
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// The row as stored.
#[derive(sqlx::FromRow)]
pub struct SearchRuleRow {
    id: String,
    cluster_id: String,
    search_text: String,
    replacement_text: String,
    matching_mode: String,
    case_sensitive: i64,
    enabled: i64,
}

impl From<SearchRuleRow> for SearchRule {
    fn from(r: SearchRuleRow) -> Self {
        SearchRule {
            id: parse_id(&r.id),
            cluster_id: (!r.cluster_id.is_empty()).then(|| parse_id(&r.cluster_id)),
            search_text: r.search_text,
            replacement_text: r.replacement_text,
            matching_mode: r.matching_mode,
            case_sensitive: r.case_sensitive != 0,
            enabled: r.enabled != 0,
        }
    }
}
