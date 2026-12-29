//! A project is a cluster and a list of steps in a chosen order. A step is a pod, an optional text the
//! line must have ("received"), and a sentence shown when such a line has the searched ID,
//! like "Request @id received". One pod can have several steps.
use crate::search::types::SourceResult;
use crate::storage::database::{Db, now_text, parse_id};
use chrono::{DateTime, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use uuid::Uuid;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProjectPod {
    /// "namespace/Kind/name", so a replaced pod is still found.
    pub workload: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub script: String,
    /// Only lines that also have this text (any case) count for the step. Empty means every line with the ID.
    #[serde(default)]
    pub line_has: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Project {
    #[serde(default)]
    pub id: Uuid,
    /// The user who made it; set by the server.
    #[serde(default)]
    pub owner_id: Uuid,
    pub name: String,
    pub cluster_id: Uuid,
    /// The namespace whose pods are searched; empty means every namespace the user may see.
    #[serde(default)]
    pub namespace: String,
    /// In the order they are shown.
    pub pods: Vec<ProjectPod>,
}

/// A log line that a step found.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepMatch {
    pub timestamp: Option<DateTime<Utc>>,
    pub text: String,
}

/// One step of a project after a search.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectLine {
    pub name: String,
    pub workload: String,
    #[serde(default)]
    pub line_has: String,
    /// The step's lines, earliest first (up to 200).
    #[serde(default)]
    pub matches: Vec<StepMatch>,
    pub found: bool,
    pub error: bool,
    pub text: String,
    pub timestamp: Option<DateTime<Utc>>,
    pub count: u64,
    /// Index into the result's sources, of the line the text was made from.
    pub source: Option<usize>,
}

impl Project {
    pub fn check(&self) -> anyhow::Result<()> {
        anyhow::ensure!(!self.name.trim().is_empty(), "Give the project a name");
        anyhow::ensure!(!self.pods.is_empty(), "Keep at least one pod");
        anyhow::ensure!(self.pods.len() <= 300, "A project can have up to 300 steps");
        anyhow::ensure!(
            self.pods
                .iter()
                .all(|p| !p.workload.is_empty() && p.script.len() <= 1000 && p.name.len() <= 200 && p.line_has.len() <= 200),
            "A script can be up to 1000 characters"
        );
        Ok(())
    }

    pub fn visible_to(&self, user: &crate::state::User) -> bool {
        user.is_admin() || self.owner_id == user.id
    }

    /// Each pod once, in the order it first appears.
    pub fn workloads(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for p in &self.pods {
            if !out.contains(&p.workload) {
                out.push(p.workload.clone());
            }
        }
        out
    }
}

pub fn short_name(workload: &str) -> String {
    workload.rsplit('/').next().unwrap_or(workload).to_string()
}

static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(^|[^A-Za-z0-9._%+-])@(?:id|search)\b").unwrap());

/// Fills a script: @id and @search become what was searched, like "Request @id received".
/// Any other @ text, such as an email address, stays as written.
/// An empty script shows the log line itself.
pub fn render(script: &str, line: &str, searched: &str) -> String {
    if script.trim().is_empty() {
        return line.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    PLACEHOLDER
        .replace_all(script, |c: &regex::Captures| format!("{}{searched}", &c[1]))
        .into_owned()
}

/// One row per step, in the project's order, from the lines of its pod that have the ID and its text.
pub fn lines(project: &Project, sources: &[SourceResult]) -> Vec<ProjectLine> {
    project
        .pods
        .iter()
        .map(|p| {
            let mut found: Vec<(usize, &crate::search::types::ResultLine)> = sources
                .iter()
                .enumerate()
                .filter(|(_, s)| s.info.workload == p.workload)
                .flat_map(|(i, s)| s.blocks.iter().flatten().filter(|l| l.is_match).map(move |l| (i, l)))
                .filter(|(_, l)| has(&l.original, &p.line_has))
                .collect();
            found.sort_by_key(|(_, l)| (l.timestamp.is_none(), l.timestamp));
            let name = if p.name.trim().is_empty() { short_name(&p.workload) } else { p.name.clone() };
            match found.first() {
                Some((source, l)) => {
                    let searched = l.matched.first().cloned().unwrap_or_default();
                    // Trace shows the step's script; a step without one just says it was reached.
                    let text = if p.script.trim().is_empty() {
                        format!("Reached {name}")
                    } else {
                        render(&p.script, &l.display, &searched)
                    };
                    ProjectLine {
                        name,
                        workload: p.workload.clone(),
                        line_has: p.line_has.clone(),
                        matches: found
                            .iter()
                            .take(200)
                            .map(|(_, l)| StepMatch {
                                timestamp: l.timestamp,
                                text: l.display.clone(),
                            })
                            .collect(),
                        found: true,
                        error: found.iter().any(|(_, l)| l.detections.iter().any(|d| d.severity != "low")),
                        text,
                        timestamp: l.timestamp,
                        count: found.len() as u64,
                        source: Some(*source),
                    }
                }
                None => ProjectLine {
                    name,
                    workload: p.workload.clone(),
                    line_has: p.line_has.clone(),
                    matches: Vec::new(),
                    found: false,
                    error: false,
                    text: String::new(),
                    timestamp: None,
                    count: 0,
                    source: None,
                },
            }
        })
        .collect()
}

fn has(line: &str, text: &str) -> bool {
    let text = text.trim();
    text.is_empty() || line.to_lowercase().contains(&text.to_lowercase())
}

pub async fn all(db: &Db) -> anyhow::Result<Vec<Project>> {
    let rows: Vec<(String, String, String, String, String, String)> =
        sqlx::query_as("SELECT id, owner_id, name, cluster_id, namespace, pods FROM projects ORDER BY name")
            .fetch_all(db)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(id, owner, name, cluster, namespace, pods)| Project {
            id: parse_id(&id),
            owner_id: parse_id(&owner),
            name,
            cluster_id: parse_id(&cluster),
            namespace,
            pods: serde_json::from_str(&pods).unwrap_or_default(),
        })
        .collect())
}

pub async fn find(db: &Db, id: Uuid) -> anyhow::Result<Option<Project>> {
    Ok(all(db).await?.into_iter().find(|p| p.id == id))
}

pub async fn save(db: &Db, p: &Project) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO projects (id, name, cluster_id, namespace, pods, updated_at, owner_id) VALUES ($1,$2,$3,$4,$5,$6,$7) \
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, cluster_id = excluded.cluster_id, namespace = excluded.namespace, \
         pods = excluded.pods, updated_at = excluded.updated_at, owner_id = excluded.owner_id",
    )
    .bind(p.id.to_string())
    .bind(p.name.trim().to_string())
    .bind(p.cluster_id.to_string())
    .bind(p.namespace.trim().to_string())
    .bind(serde_json::to_string(&p.pods)?)
    .bind(now_text())
    .bind(p.owner_id.to_string())
    .execute(db)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::types::{ResultLine, SourceInfo};
    use chrono::TimeZone;

    #[test]
    fn fills_the_script() {
        assert_eq!(render("Request @id received", "any line", "PRT-77"), "Request PRT-77 received");
        assert_eq!(
            render("Mail ops@idea.com or a@id.io about @search", "x", "T-1"),
            "Mail ops@idea.com or a@id.io about T-1"
        );
        assert_eq!(render("@ID left, @other stays", "x", "T-1"), "T-1 left, @other stays");
        assert_eq!(render("@id done, @id.", "x", "PRT-1"), "PRT-1 done, PRT-1.");
        assert_eq!(render("Cost $1 for @id", "x", "A$2"), "Cost $1 for A$2");
        assert_eq!(render("", "  a   b ", "x"), "a b");
    }

    #[test]
    fn one_sentence_per_pod_in_project_order() {
        let source = |workload: &str, text: &str, ms: i64| SourceResult {
            info: SourceInfo {
                workload: workload.into(),
                pod: format!("{}-abc", short_name(workload)),
                ..Default::default()
            },
            match_count: 1,
            blocks: vec![vec![ResultLine {
                line_no: 1,
                timestamp: Utc.timestamp_millis_opt(1_790_000_000_000 + ms).single(),
                original: text.into(),
                display: text.into(),
                is_match: true,
                matched: vec!["PRT-1".into()],
                detections: vec![],
            }]],
            ..Default::default()
        };
        let project = Project {
            name: "MNP".into(),
            pods: vec![
                ProjectPod {
                    workload: "mnp/Deployment/intake".into(),
                    name: "Intake".into(),
                    script: "Request @id received".into(),
                    ..Default::default()
                },
                ProjectPod {
                    workload: "mnp/Deployment/network".into(),
                    ..Default::default()
                },
                ProjectPod {
                    workload: "mnp/Deployment/donor".into(),
                    name: "Donor".into(),
                    script: "Donor approved @id".into(),
                    line_has: "ACCEPT".into(),
                },
                ProjectPod {
                    workload: "mnp/Deployment/donor".into(),
                    name: "Donor".into(),
                    script: "Donor rejected @id".into(),
                    line_has: "reject".into(),
                },
            ],
            ..Default::default()
        };
        let donor = source("mnp/Deployment/donor", "PRT-1 answer=ACCEPT", 500);
        let out = lines(&project, &[donor, source("mnp/Deployment/intake", "got PRT-1 user=1001", 0)]);
        assert_eq!(out.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Intake", "network", "Donor", "Donor"]);
        assert_eq!(out[0].text, "Request PRT-1 received");
        assert!(!out[1].found);
        assert_eq!(out[2].text, "Donor approved PRT-1");
        assert_eq!(out[2].matches.len(), 1);
        assert!(!out[3].found, "no line has \"reject\"");
        assert_eq!(project.workloads().len(), 3);
    }
}
