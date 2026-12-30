//! Runs one search across pods and server files with a bounded number of readers.
use super::search_engine::{MAX_KEPT_LINES, Matcher, Plan, Scanner, split_values};
use super::text_replace::Replacer;
use super::timestamps::parse_offset;
use super::types::*;
use crate::cloud::DiscoveredCluster;
use crate::configuration::pod_config;
use crate::correlation::transaction::{Correlation, correlate};
use crate::detection::error_detector::ErrorDetector;
use crate::kubernetes::discovery::{self, PodInfo};
use crate::masking::mask;
use crate::project::{self, Project, ProjectLine};
use crate::sources::server::{self, Session};
use crate::state::{AppState, User};
use crate::trace::{self, Compiled};
use anyhow::Context;
use chrono::{DateTime, FixedOffset, Utc};
use futures::stream::{self, StreamExt};
use k8s_openapi::api::core::v1::Pod;
use kube::api::{Api, LogParams};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio_util::compat::FuturesAsyncReadCompatExt;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Summary {
    pub sources: usize,
    pub sources_with_matches: usize,
    pub errors: usize,
    pub warnings: usize,
    pub incomplete: usize,
    pub matches: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResults {
    pub id: Uuid,
    pub searched: Vec<String>,
    pub started: DateTime<Utc>,
    pub finished: DateTime<Utc>,
    pub cancelled: bool,
    pub cluster: String,
    pub summary: Summary,
    pub sources: Vec<SourceResult>,
    pub correlation: Correlation,
    pub warnings: Vec<String>,
    #[serde(default)]
    pub trace: trace::Trace,
    /// One sentence per pod when a project was searched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectResult {
    pub id: Uuid,
    pub name: String,
    pub lines: Vec<ProjectLine>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub current: String,
    pub matches: u64,
    pub finished: bool,
    pub error: Option<String>,
    /// Logs with a match so far; each is sent to the screen once, as it is found.
    #[serde(skip)]
    pub hits: Vec<Hit>,
}

/// A log with a match, shown while the search is still running.
#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub cluster: String,
    pub name: String,
    pub count: u64,
    pub error: bool,
    pub timestamp: Option<DateTime<Utc>>,
    pub lines: Vec<project::StepMatch>,
}

const MAX_HITS: usize = 500;
const HIT_LINES: usize = 20;
const HIT_LINE_CHARS: usize = 2000;

/// Counts one finished log and, when it has a match, adds it to what the screen shows already.
fn report(progress: &tokio::sync::watch::Sender<Progress>, result: &SourceResult) {
    progress.send_modify(|p| {
        p.done += 1;
        p.matches += result.match_count;
        p.current = result.info.pod.clone();
        if result.match_count > 0 && p.hits.len() < MAX_HITS {
            let matched = || result.blocks.iter().flatten().filter(|l| l.is_match);
            p.hits.push(Hit {
                cluster: result.info.cluster.clone(),
                name: result.info.pod.clone(),
                count: result.match_count,
                error: result.status == SourceStatus::Error,
                timestamp: matched().next().and_then(|l| l.timestamp),
                lines: matched()
                    .take(HIT_LINES)
                    .map(|l| project::StepMatch {
                        timestamp: l.timestamp,
                        text: l.display.chars().take(HIT_LINE_CHARS).collect(),
                    })
                    .collect(),
            });
        }
    });
}

struct PodJob {
    info: SourceInfo,
    keywords: Vec<String>,
}

/// Pods are looked up fresh, so a replaced pod is still found through its workload.
async fn pod_jobs(
    state: &AppState,
    user: &User,
    req: &SearchRequest,
    project: Option<&Project>,
    warnings: &mut Vec<String>,
) -> anyhow::Result<(Option<kube::Client>, String, Vec<PodJob>)> {
    let Some(cluster_id) = req.cluster_id else {
        return Ok((None, String::new(), Vec::new()));
    };
    anyhow::ensure!(user.can_cluster(cluster_id), "You don't have access to this cluster");
    let (client, cluster): (kube::Client, DiscoveredCluster) = state.cluster_client(cluster_id).await?;
    let only = user.namespaces_within(&req.namespaces)?;
    let pods: Vec<PodInfo> = discovery::pods(&client, only.as_deref()).await.context("cannot list pods")?;
    let configs = pod_config::for_cluster(&state.db, cluster_id).await?;
    let mut jobs = Vec::new();
    for wanted in &req.workloads {
        if !pods.iter().any(|p| &p.workload == wanted) {
            warnings.push(format!("No running pod for {wanted}"));
        }
    }
    for pod in &pods {
        let config = configs.iter().find(|c| c.workload_reference == pod.workload);
        let selected = if req.workloads.is_empty() {
            config.is_none_or(|c| c.enabled)
        } else {
            req.workloads.contains(&pod.workload)
        };
        if !selected {
            continue;
        }
        for container in &pod.containers {
            for previous in [false, true] {
                if previous && !(req.include_previous && container.restarts > 0) {
                    continue;
                }
                jobs.push(PodJob {
                    keywords: config.map(|c| c.search_configuration.keywords.clone()).unwrap_or_default(),
                    info: SourceInfo {
                        kind: "pod".into(),
                        cluster: cluster.name.clone(),
                        namespace: pod.namespace.clone(),
                        pod: pod.name.clone(),
                        display_name: config.map(|c| c.display_name.clone()).unwrap_or_default(),
                        container: container.name.clone(),
                        node: pod.node.clone(),
                        serial: config.map_or(0, |c| c.serial_number),
                        previous,
                        workload: pod.workload.clone(),
                    },
                });
            }
        }
    }
    // A project's own order and names win over the saved arrangement.
    if let Some(p) = project {
        for j in &mut jobs {
            if let Some(i) = p.pods.iter().position(|x| x.workload == j.info.workload) {
                j.info.serial = i as i32 + 1;
                if !p.pods[i].name.trim().is_empty() {
                    j.info.display_name = p.pods[i].name.clone();
                }
            }
        }
    }
    jobs.sort_by_key(|j| {
        (
            if j.info.serial == 0 { i32::MAX } else { j.info.serial },
            j.info.namespace.clone(),
            j.info.pod.clone(),
        )
    });
    Ok((Some(client), cluster.name, jobs))
}

fn transient(e: &kube::Error) -> bool {
    match e {
        kube::Error::Api(s) => s.code == 429 || s.code >= 500,
        kube::Error::HyperError(_) | kube::Error::Service(_) => true,
        _ => false,
    }
}

async fn scan_pod(client: kube::Client, job: PodJob, plan: Arc<Plan>) -> SourceResult {
    let mut scanner = Scanner::new(plan.clone(), FixedOffset::east_opt(0).expect("UTC")).for_service(&job.info.pod);
    let api: Api<Pod> = Api::namespaced(client, &job.info.namespace);
    let params = LogParams {
        container: Some(job.info.container.clone()),
        previous: job.info.previous,
        timestamps: true,
        since_time: plan.since.and_then(|s| jiff::Timestamp::from_second(s.timestamp()).ok()),
        ..Default::default()
    };
    let work = async {
        let mut attempt = 0;
        let stream = loop {
            match api.log_stream(&job.info.pod, &params).await {
                Ok(s) => break s,
                Err(e) if attempt < 3 && transient(&e) => {
                    attempt += 1;
                    tokio::time::sleep(std::time::Duration::from_millis(300 << attempt)).await;
                }
                Err(e) => return Err(e.to_string()),
            }
        };
        let reader = tokio::io::BufReader::new(stream.compat());
        scanner.read(reader, true).await.map_err(|e| e.to_string())
    };
    let failure = tokio::select! {
        _ = plan.cancel.cancelled() => Some("search cancelled".to_string()),
        r = tokio::time::timeout(std::time::Duration::from_secs(180), work) => match r {
            Ok(r) => r.err(),
            Err(_) => Some("reading this log timed out".to_string()),
        },
    };
    scanner.finish(job.info, &job.keywords, failure)
}

async fn server_results(
    state: &AppState,
    user: &User,
    req: &SearchRequest,
    target: &ServerTarget,
    plan: Arc<Plan>,
    warnings: &mut Vec<String>,
    progress: &tokio::sync::watch::Sender<Progress>,
) -> anyhow::Result<Vec<SourceResult>> {
    anyhow::ensure!(user.can_server(target.server_id), "You don't have access to this server");
    let server = server::find(&state.db, target.server_id).await?.context("server not found")?;
    let info = |file: &str, from: &str| SourceInfo {
        kind: "file".into(),
        cluster: server.name.clone(),
        pod: file.to_string(),
        display_name: format!("{}: {}", server.name, file.rsplit('/').next().unwrap_or(file)),
        node: if server.kind == "local" { "this machine".into() } else { server.host.clone() },
        // Project steps name a server's log path as "server:<id>:<path>".
        workload: project::server_workload(server.id, from),
        ..Default::default()
    };
    let session = Session::open(&server, state.server_key(&server)?, state.server_passphrase(&server)?, &state.config.data_dir).await?;
    // A file not changed since the start of the time range has no line in it.
    let minutes = plan.since.map(|s| ((plan.now - s).num_seconds().max(0) as u64).div_ceil(60) + 1);
    let (mut files, listing) = session.files(minutes).await?;
    warnings.extend(listing.into_iter().map(|w| format!("{}: {w}", server.name)));
    if let Some(wanted) = &target.files {
        files.retain(|(f, _)| wanted.contains(f));
    }
    if let Some(paths) = &target.paths {
        // A step names a whole log path or one file in it.
        files.retain(|(f, from)| paths.contains(from) || paths.contains(f));
    }
    let offset = parse_offset(&server.utc_offset).context("server time zone is invalid")?;
    // grep on the server sends back only the lines with the ID and the lines around them.
    // A regular expression is read in full, because grep's syntax differs from logtrail's.
    let query = (req.mode != MatchMode::Regex).then(|| server::GrepQuery {
        values: split_values(&req.value),
        regex: false,
        ignore_case: !req.case_sensitive,
        before: plan.before,
        after: plan.after,
    });
    progress.send_modify(|p| p.total += files.len());
    // With many files, one grep first asks which of a batch have the ID, and only those are opened. Batches go on
    // side by side, so the first matches show while the rest is still searched.
    let ask = query.as_ref().filter(|_| files.len() > 4);
    let batches: Vec<Vec<(String, String)>> = files
        .chunks(if ask.is_some() { server::FILES_PER_GREP } else { 1 })
        .map(<[_]>::to_vec)
        .collect();
    // A few connections at a time per server, to stay gentle on it.
    let connections = tokio::sync::Semaphore::new(4);
    let (session, connections, info) = (&session, &connections, &info);
    let scan = |file: String, from: String| {
        let (plan, query) = (plan.clone(), query.as_ref());
        async move {
            let mut scanner = Scanner::new(plan.clone(), offset).for_service(&file);
            let work = async {
                let _one = connections.acquire().await?;
                if plan.cancel.is_cancelled() {
                    anyhow::bail!("search cancelled");
                }
                let read = async {
                    let mut stream = match query {
                        Some(q) => session.grep(&file, q).await?,
                        None => session.read(&file)?,
                    };
                    let reader = stream.reader.take().context("no output")?;
                    scanner.read(reader, false).await?;
                    if !plan.cancel.is_cancelled() {
                        stream.finish().await?;
                    }
                    anyhow::Ok(())
                };
                tokio::time::timeout(std::time::Duration::from_secs(300), read)
                    .await
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("reading this file timed out")))
            };
            let failure = work.await.err().map(|e| e.to_string());
            let result = scanner.finish(info(&file, &from), &[], failure);
            report(progress, &result);
            result
        }
    };
    let scan = &scan;
    let results: Vec<Vec<SourceResult>> = stream::iter(batches)
        .map(|batch| {
            let plan = plan.clone();
            async move {
                let mut found = Vec::new();
                let mut open = batch;
                if let Some(q) = ask {
                    let names: Vec<String> = open.iter().map(|(f, _)| f.clone()).collect();
                    let answer = async {
                        let _one = connections.acquire().await?;
                        tokio::select! {
                            _ = plan.cancel.cancelled() => Err(anyhow::anyhow!("search cancelled")),
                            r = session.with_match(&names, q) => r,
                        }
                    };
                    // Files without the ID are done; when the question itself failed, so are all of them, and it says why.
                    let (wanted, failure) = match answer.await {
                        Ok(wanted) => (wanted, None),
                        Err(e) => (Vec::new(), Some(format!("{e:#}"))),
                    };
                    let (yes, no): (Vec<_>, Vec<_>) = open.into_iter().partition(|(f, _)| wanted.contains(f));
                    open = yes;
                    for (file, from) in no {
                        let result = Scanner::new(plan.clone(), offset).finish(info(&file, &from), &[], failure.clone());
                        report(progress, &result);
                        found.push(result);
                    }
                }
                let read: Vec<SourceResult> = stream::iter(open).map(|(file, from)| scan(file, from)).buffer_unordered(4).collect().await;
                found.extend(read);
                found
            }
        })
        .buffer_unordered(4)
        .collect()
        .await;
    Ok(results.into_iter().flatten().collect())
}

/// The flows a search may use: the one asked for, or all of them for "auto".
pub async fn flows_for(state: &AppState, choice: &str) -> anyhow::Result<Vec<Compiled>> {
    let all = state.flows().await?;
    match choice {
        "none" => Ok(Vec::new()),
        "auto" => Ok(all.into_iter().filter_map(|(_, f)| f.compile().ok()).collect()),
        id => {
            let (_, flow) = all.into_iter().find(|(i, _)| i.to_string() == id).context("that flow no longer exists")?;
            Ok(vec![flow.compile()?])
        }
    }
}

pub async fn build_plan(state: &AppState, req: &SearchRequest, cancel: CancellationToken, flows: &[Compiled]) -> anyhow::Result<Arc<Plan>> {
    let now = Utc::now();
    let (since, until) = req.time.bounds(now);
    let detector = if req.error_detection {
        Some(ErrorDetector::new(state.custom_detection_rules().await?)?)
    } else {
        None
    };
    Ok(Arc::new(Plan {
        matcher: Matcher::new(&req.value, req.mode, req.case_sensitive)?,
        detector,
        replacer: Replacer::new(&state.search_rules(req.cluster_id).await?)?,
        since,
        until,
        before: req.before.min(500),
        after: req.after.min(500),
        max_lines: MAX_KEPT_LINES,
        max_bytes: state.config.max_log_bytes,
        now,
        cancel,
        sides: flows.iter().flat_map(Compiled::sides).collect(),
    }))
}

#[allow(clippy::too_many_arguments)]
pub async fn execute(
    state: AppState,
    user: User,
    req: SearchRequest,
    id: Uuid,
    plan: Arc<Plan>,
    flows: Vec<Compiled>,
    project: Option<Project>,
    progress: tokio::sync::watch::Sender<Progress>,
) -> anyhow::Result<SearchResults> {
    let started = plan.now;
    let mut warnings = Vec::new();
    progress.send_modify(|p| p.current = "Finding pods".into());
    let (client, cluster, jobs) = match pod_jobs(&state, &user, &req, project.as_ref(), &mut warnings).await {
        Ok(v) => v,
        // A broken cluster must not stop the server search.
        Err(e) if !req.servers.is_empty() => {
            warnings.push(format!("Cluster not searched: {}", mask(&format!("{e:#}"))));
            (None, String::new(), Vec::new())
        }
        Err(e) => return Err(e),
    };
    // A server's files are added once they are listed.
    let total = jobs.len();
    anyhow::ensure!(total + req.servers.len() > 0 || !warnings.is_empty(), "Select at least one pod or server");
    progress.send_modify(|p| p.total = total);
    let mut sources = Vec::new();
    if let Some(client) = client {
        let mut running = stream::iter(jobs)
            .map(|job| scan_pod(client.clone(), job, plan.clone()))
            .buffer_unordered(state.config.max_concurrency);
        while let Some(result) = running.next().await {
            report(&progress, &result);
            sources.push(result);
        }
    }
    for target in &req.servers {
        if plan.cancel.is_cancelled() {
            break;
        }
        progress.send_modify(|p| p.current = "Reading server logs".into());
        match server_results(&state, &user, &req, target, plan.clone(), &mut warnings, &progress).await {
            Ok(found) => sources.extend(found),
            Err(e) => warnings.push(format!("A server was not searched: {}", mask(&format!("{e:#}")))),
        }
    }
    sources.sort_by_key(|s| {
        (
            s.info.kind != "pod",
            if s.info.serial == 0 { i32::MAX } else { s.info.serial },
            s.info.namespace.clone(),
            s.info.pod.clone(),
            s.info.container.clone(),
            s.info.previous,
        )
    });
    let summary = Summary {
        sources: sources.len(),
        sources_with_matches: sources.iter().filter(|s| s.match_count > 0).count(),
        errors: sources.iter().filter(|s| s.status == SourceStatus::Error).count(),
        warnings: sources.iter().filter(|s| s.status == SourceStatus::Warning).count(),
        incomplete: sources.iter().filter(|s| s.status == SourceStatus::Incomplete).count(),
        matches: sources.iter().map(|s| s.match_count).sum(),
    };
    let searched = split_values(&req.value);
    let correlation = correlate(&sources, &searched);
    let matched = trace::inputs(&sources);
    let detector = plan.detector.as_ref();
    let mut side = Vec::new();
    for (source, s) in sources.iter_mut().enumerate() {
        for l in std::mem::take(&mut s.side) {
            let error = detector.is_some_and(|d| d.detect(&l.text).iter().any(|x| x.severity != "low"));
            side.push(trace::Input {
                timestamp: l.timestamp,
                source,
                service: s.info.pod.clone(),
                text: l.text,
                line_no: 0,
                error,
            });
        }
    }
    let flow = if req.flow == "auto" { trace::choose(&flows, &matched) } else { flows.first() };
    let trace = trace::build(flow, matched, side);
    Ok(SearchResults {
        id,
        searched,
        started,
        finished: Utc::now(),
        cancelled: plan.cancel.is_cancelled(),
        cluster,
        summary,
        correlation,
        project: project.map(|p| ProjectResult {
            id: p.id,
            name: p.name.clone(),
            lines: project::lines(&p, &sources),
        }),
        sources,
        warnings,
        trace,
    })
}
