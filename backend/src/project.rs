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

static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@([A-Za-z_][A-Za-z0-9_.-]*)").unwrap());

/// The value of `key=...`, `key: ...` or `"key":"..."` in a line, ignoring case.
fn field(line: &str, key: &str) -> Option<String> {
    let re = Regex::new(&format!(r#"(?i)["']?\b{}["']?\s*(?:=|:)\s*["']?([^\s"',;}}\]]+)"#, regex::escape(key))).ok()?;
    re.captures(line).map(|c| c[1].to_string())
}

/// Fills a script. @id is what was searched, @time the line's time, @count the matching lines and @line
/// the line as shown; any other @name is that field of the raw lines. When no line has it, a name ending in
/// "id" shows what was searched and any other shows "-".
pub fn render(script: &str, line: &str, searched: &str, time: Option<DateTime<Utc>>, count: u64) -> String {
    render_from(script, line, &[line], searched, time, count)
}

/// `shown` has the replace rules applied; fields are read from the `raw` lines, earliest first,
/// so a sentence can take values that the pod logged on different lines.
pub fn render_from(script: &str, shown: &str, raw: &[&str], searched: &str, time: Option<DateTime<Utc>>, count: u64) -> String {
    let line = shown;
    if script.trim().is_empty() {
        return line.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    PLACEHOLDER
        .replace_all(script, |c: &regex::Captures| {
            let key = c[1].trim_end_matches(['.', '-']);
            let rest = &c[1][key.len()..];
            let value = match key.to_lowercase().as_str() {
                "id" | "search" => searched.to_string(),
                "time" => time.map(|t| t.format("%H:%M:%S").to_string()).unwrap_or_default(),
                "date" => time.map(|t| t.format("%Y-%m-%d").to_string()).unwrap_or_default(),
                "count" => count.to_string(),
                "line" => line.split_whitespace().collect::<Vec<_>>().join(" "),
                lower => raw.iter().find_map(|r| field(r, key)).unwrap_or_else(|| {
                    // "@portid" reads as the searched ID even when the line names it otherwise.
                    if lower.ends_with("id") { searched.to_string() } else { "-".to_string() }
                }),
            };
            format!("{value}{rest}")
        })
        .into_owned()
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
                        text: render_from(
                            &p.script,
                            &l.display,
                            &found.iter().map(|(_, x)| x.original.as_str()).collect::<Vec<_>>(),
                            &searched,
                            l.timestamp,
                            found.len() as u64,
                        ),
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
        let t = Utc.with_ymd_and_hms(2026, 12, 29, 5, 30, 1).single();
        let line = r#"2026-12-29 05:30:01 INFO user=1001 portingId=PRT-77 "msisdn":"919800000001" done"#;
        assert_eq!(
            render("User @user sent request for @portid at @time", line, "PRT-77", t, 1),
            "User 1001 sent request for PRT-77 at 05:30:01"
        );
        assert_eq!(render("Number @msisdn, @count line.", line, "PRT-77", t, 2), "Number 919800000001, 2 line.");
        assert_eq!(render("", "  a   b ", "x", None, 1), "a b");
        assert_eq!(
            render("Window @window, order @orderId", "nothing here", "PRT-9", None, 1),
            "Window -, order PRT-9"
        );
        // Values can come from different lines of the same pod.
        let raws = [
            "UPC issued portingId=PRT-1 upc=UPC8842 donor=Airtel",
            "Port approved portingId=PRT-1 answer=ACCEPT",
        ];
        assert_eq!(
            render_from("Donor @donor gave UPC @upc and answered @answer", raws[0], &raws, "PRT-1", None, 2),
            "Donor Airtel gave UPC UPC8842 and answered ACCEPT"
        );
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
                    script: "Request @id from user @user".into(),
                },
                ProjectPod {
                    workload: "mnp/Deployment/network".into(),
                    name: String::new(),
                    script: String::new(),
                },
                ProjectPod {
                    workload: "mnp/Deployment/donor".into(),
                    name: "Donor".into(),
                    script: "Donor said @answer".into(),
                },
            ],
            ..Default::default()
        };
        let mut donor = source("mnp/Deployment/donor", "PRT-1 answer=ACCEPT", 500);
        // A replace rule changed the shown line; the field still comes from the raw one.
        donor.blocks[0][0].display = "PRT-1 Answer: ACCEPT".into();
        let out = lines(&project, &[donor, source("mnp/Deployment/intake", "got PRT-1 user=1001", 0)]);
        assert_eq!(out.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Intake", "network", "Donor"]);
        assert_eq!(out[0].text, "Request PRT-1 from user 1001");
        assert!(!out[1].found);
        assert_eq!(out[2].text, "Donor said ACCEPT");
    }
}
