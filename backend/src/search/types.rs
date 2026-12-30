use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MatchMode {
    /// The ID as a whole token: 123 does not match 41235.
    #[default]
    Exact,
    Partial,
    Regex,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TimeRange {
    pub last_minutes: Option<i64>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
}

impl TimeRange {
    pub fn bounds(&self, now: DateTime<Utc>) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
        match self.last_minutes {
            Some(m) if m > 0 => (now.checked_sub_signed(chrono::TimeDelta::minutes(m.min(525_600 * 10))), None),
            _ => (self.from, self.to),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerTarget {
    pub server_id: Uuid,
    /// Limit to these files. They must be inside the server's configured log paths.
    #[serde(default)]
    pub files: Option<Vec<String>>,
    /// Limit to the files of these configured log paths (a project's server steps).
    #[serde(default)]
    pub paths: Option<Vec<String>>,
}

fn yes() -> bool {
    true
}
fn thirty() -> usize {
    30
}

fn auto() -> String {
    "auto".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchRequest {
    /// One ID or value per line.
    pub value: String,
    #[serde(default)]
    pub mode: MatchMode,
    #[serde(default)]
    pub case_sensitive: bool,
    pub cluster_id: Option<Uuid>,
    /// Workloads ("namespace/Kind/name"). Empty means every enabled workload.
    #[serde(default)]
    pub workloads: Vec<String>,
    /// Empty means all accessible namespaces.
    #[serde(default)]
    pub namespaces: Vec<String>,
    #[serde(default)]
    pub servers: Vec<ServerTarget>,
    /// Search the pods of this project, in its order. Sets the cluster and the workloads.
    #[serde(default)]
    pub project_id: Option<Uuid>,
    /// With a project: search every log file of its servers, not only the ones its steps name.
    #[serde(default)]
    pub all_server_files: bool,
    /// "auto" (best saved flow), "none", or a flow id.
    #[serde(default = "auto")]
    pub flow: String,
    #[serde(default)]
    pub time: TimeRange,
    #[serde(default = "thirty")]
    pub before: usize,
    #[serde(default = "thirty")]
    pub after: usize,
    #[serde(default = "yes")]
    pub error_detection: bool,
    #[serde(default)]
    pub include_previous: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Detection {
    pub classification: String,
    pub severity: String,
    pub rule: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResultLine {
    pub line_no: u64,
    pub timestamp: Option<DateTime<Utc>>,
    /// Original log text (secrets masked).
    pub original: String,
    /// Original with the search-and-replace rules applied.
    pub display: String,
    pub is_match: bool,
    pub matched: Vec<String>,
    pub detections: Vec<Detection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeywordHit {
    pub keyword: String,
    pub found: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SourceStatus {
    /// An error is on a line that mentions the searched value.
    Error,
    /// An error or warning is near the value; not confirmed as its failure.
    Warning,
    NoErrorSeen,
    #[default]
    NotSeen,
    /// The log could not be read fully and the value was not seen.
    Incomplete,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceInfo {
    /// "pod" or "file"
    pub kind: String,
    pub cluster: String,
    pub namespace: String,
    pub pod: String,
    pub display_name: String,
    pub container: String,
    pub node: String,
    pub serial: i32,
    pub previous: bool,
    /// "namespace/Kind/name" for pods.
    #[serde(default)]
    pub workload: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceResult {
    #[serde(flatten)]
    pub info: SourceInfo,
    pub status: SourceStatus,
    pub match_count: u64,
    pub error_count: u64,
    pub lines_scanned: u64,
    pub blocks: Vec<Vec<ResultLine>>,
    pub keywords: Vec<KeywordHit>,
    pub warnings: Vec<String>,
    /// Lines without the value that a flow asked for. Used to build the trace, then dropped.
    #[serde(skip)]
    pub side: Vec<SideLine>,
}

#[derive(Debug, Clone)]
pub struct SideLine {
    pub timestamp: Option<DateTime<Utc>>,
    pub text: String,
}
