//! A project is a cluster, the pods to search in a chosen order, and one sentence per pod
//! that says what a found line means, like "User sent @user request for @id".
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
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Project {
    #[serde(default)]
    pub id: Uuid,
    pub name: String,
    pub cluster_id: Uuid,
    /// In the order they are shown.
    pub pods: Vec<ProjectPod>,
}

/// One pod of a project after a search.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectLine {
    pub name: String,
    pub workload: String,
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
        anyhow::ensure!(self.pods.len() <= 300, "A project can have up to 300 pods");
        anyhow::ensure!(
            self.pods
                .iter()
                .all(|p| !p.workload.is_empty() && p.script.len() <= 1000 && p.name.len() <= 200),
            "A script can be up to 1000 characters"
        );
        Ok(())
    }

    pub fn workloads(&self) -> Vec<String> {
        self.pods.iter().map(|p| p.workload.clone()).collect()
    }
}

pub fn short_name(workload: &str) -> String {
    workload.rsplit('/').next().unwrap_or(workload).to_string()
}

static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@[A-Za-z_][A-Za-z0-9_]*").unwrap());

/// Fills a script: every @word becomes the searched ID, like "Port request @portid received".
/// An empty script shows the log line itself.
pub fn render(script: &str, line: &str, searched: &str) -> String {
    if script.trim().is_empty() {
        return line.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    PLACEHOLDER.replace_all(script, regex::NoExpand(searched)).into_owned()
}

/// One sentence per project pod, in the project's order, from the first matching line of that pod.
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
                .collect();
            found.sort_by_key(|(_, l)| (l.timestamp.is_none(), l.timestamp));
            let name = if p.name.trim().is_empty() { short_name(&p.workload) } else { p.name.clone() };
            match found.first() {
                Some((source, l)) => {
                    let searched = l.matched.first().cloned().unwrap_or_default();
                    ProjectLine {
                        name,
                        workload: p.workload.clone(),
                        found: true,
                        error: found.iter().any(|(_, l)| l.detections.iter().any(|d| d.severity != "low")),
                        text: render(&p.script, &l.display, &searched),
                        timestamp: l.timestamp,
                        count: found.len() as u64,
                        source: Some(*source),
                    }
                }
                None => ProjectLine {
                    name,
                    workload: p.workload.clone(),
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

pub async fn all(db: &Db) -> anyhow::Result<Vec<Project>> {
    let rows: Vec<(String, String, String, String)> = sqlx::query_as("SELECT id, name, cluster_id, pods FROM projects ORDER BY name")
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(id, name, cluster, pods)| Project {
            id: parse_id(&id),
            name,
            cluster_id: parse_id(&cluster),
            pods: serde_json::from_str(&pods).unwrap_or_default(),
        })
        .collect())
}

pub async fn find(db: &Db, id: Uuid) -> anyhow::Result<Option<Project>> {
    Ok(all(db).await?.into_iter().find(|p| p.id == id))
}

pub async fn save(db: &Db, p: &Project) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO projects (id, name, cluster_id, pods, updated_at) VALUES ($1,$2,$3,$4,$5) \
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, cluster_id = excluded.cluster_id, pods = excluded.pods, updated_at = excluded.updated_at",
    )
    .bind(p.id.to_string())
    .bind(p.name.trim().to_string())
    .bind(p.cluster_id.to_string())
    .bind(serde_json::to_string(&p.pods)?)
    .bind(now_text())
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
        assert_eq!(render("Port request @portid received", "any line", "PRT-77"), "Port request PRT-77 received");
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
                },
                ProjectPod {
                    workload: "mnp/Deployment/network".into(),
                    name: String::new(),
                    script: String::new(),
                },
                ProjectPod {
                    workload: "mnp/Deployment/donor".into(),
                    name: "Donor".into(),
                    script: "Donor answered @portid".into(),
                },
            ],
            ..Default::default()
        };
        let donor = source("mnp/Deployment/donor", "PRT-1 answer=ACCEPT", 500);
        let out = lines(&project, &[donor, source("mnp/Deployment/intake", "got PRT-1 user=1001", 0)]);
        assert_eq!(out.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Intake", "network", "Donor"]);
        assert_eq!(out[0].text, "Request PRT-1 received");
        assert!(!out[1].found);
        assert_eq!(out[2].text, "Donor answered PRT-1");
    }
}
