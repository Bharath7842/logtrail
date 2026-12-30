//! A cluster's health: what the Kubernetes API reports now, turned into counts and problems. It only lists things.
//! What counts as a problem is decided by the rules here, never by a model.
use super::connection::plain;
use super::discovery::{self, trouble};
use crate::masking::mask;
use crate::sources::health::{Level, Problem, over, percent};
use chrono::{DateTime, Utc};
use futures::StreamExt;
use k8s_openapi::NamespaceResourceScope;
use k8s_openapi::api::apps::v1::{DaemonSet, Deployment, StatefulSet};
use k8s_openapi::api::batch::v1::{CronJob, Job};
use k8s_openapi::api::core::v1::{Container, Event, Node, Pod, ResourceRequirements};
use k8s_openapi::apimachinery::pkg::api::resource::Quantity;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::{ObjectMeta, Time};
use kube::api::{Api, ListParams};
use kube::{Client, Resource};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

/// A pod may take this long to start before it is called a problem.
const STARTING: i64 = 120;
const HOUR: i64 = 3600;
const DAY: i64 = 86_400;
const MAX_PROBLEMS: usize = 100;
const MAX_ROWS: usize = 200;
const TOP: usize = 6;

/// Every pod is in exactly one of these.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Counts {
    pub total: usize,
    /// Running and ready.
    pub running: usize,
    pub not_ready: usize,
    pub pending: usize,
    /// Crashing, unable to start, or ended with an error.
    pub failed: usize,
    pub completed: usize,
    pub stopping: usize,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct NamespaceHealth {
    pub name: String,
    pub pods: Counts,
}

/// CPU in cores or memory in KB. None means it could not be read.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Room {
    pub total: f64,
    pub used: Option<f64>,
    /// What the pods on it asked for, used or not.
    pub reserved: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct NodeHealth {
    pub name: String,
    pub ready: bool,
    pub cordoned: bool,
    pub version: String,
    pub level: Level,
    pub cpu: Room,
    pub memory: Room,
    pub pods: Option<usize>,
    pub max_pods: usize,
}

/// The whole cluster's CPU or memory: live use, or what is reserved when live use can't be read.
#[derive(Debug, Serialize, Deserialize)]
pub struct Share {
    pub live: bool,
    pub amount: f64,
    pub total: f64,
    pub percent: f64,
    pub level: Level,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WorkloadCount {
    pub kind: String,
    pub total: usize,
    pub ok: usize,
    /// Set to run no pods.
    pub off: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PodUse {
    pub namespace: String,
    pub name: String,
    pub cpu_cores: f64,
    pub memory_kb: f64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Restart {
    pub namespace: String,
    pub pod: String,
    pub container: String,
    pub restarts: i32,
    /// Why it last stopped, such as "OOMKilled, exit code 137".
    pub reason: String,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Warning {
    pub about: String,
    pub reason: String,
    pub message: String,
    pub count: i32,
    pub at: DateTime<Utc>,
}

/// A check that could not be made, so the screen never shows it as fine.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotRead {
    pub what: String,
    pub why: String,
    /// The account lacks a permission, which the user can grant.
    pub permission: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ClusterHealth {
    pub checked_at: DateTime<Utc>,
    pub version: Option<String>,
    pub pods: Counts,
    pub namespaces: Vec<NamespaceHealth>,
    pub nodes: Option<Vec<NodeHealth>>,
    pub cpu: Option<Share>,
    pub memory: Option<Share>,
    pub workloads: Vec<WorkloadCount>,
    /// The top ones by CPU and the top ones by memory. None when live use can't be read.
    pub busiest: Option<Vec<PodUse>>,
    /// In the last day, the latest first.
    pub restarts: Vec<Restart>,
    /// In the last hour, the latest first.
    pub warnings: Option<Vec<Warning>>,
    /// Workloads outside kube-* namespaces. Advice, so they don't change the level.
    pub no_memory_limit: Vec<String>,
    pub no_probe: Vec<String>,
    pub not_read: Vec<NotRead>,
    pub level: Level,
    pub problems: Vec<Problem>,
    /// How many more problems there are than the list has.
    pub more_problems: usize,
}

#[derive(Default, Deserialize)]
struct MetricsList {
    items: Vec<Metrics>,
}

/// What metrics-server reports for a node (`usage`) or a pod (`containers`).
#[derive(Deserialize)]
struct Metrics {
    metadata: ObjectMeta,
    #[serde(default)]
    usage: BTreeMap<String, Quantity>,
    #[serde(default)]
    containers: Vec<ContainerMetrics>,
}

#[derive(Deserialize)]
struct ContainerMetrics {
    name: String,
    usage: BTreeMap<String, Quantity>,
}

/// Everything read from the cluster. None means it could not be read.
#[derive(Default)]
struct Reading {
    version: Option<String>,
    pods: Vec<Pod>,
    /// False when some pods may be missing, so what a node has reserved is unknown.
    all_pods: bool,
    nodes: Option<Vec<Node>>,
    deployments: Option<Vec<Deployment>>,
    stateful_sets: Option<Vec<StatefulSet>>,
    daemon_sets: Option<Vec<DaemonSet>>,
    jobs: Option<Vec<Job>>,
    cron_jobs: Option<Vec<CronJob>>,
    events: Option<Vec<Event>>,
    node_metrics: Option<Vec<Metrics>>,
    pod_metrics: Option<Vec<Metrics>>,
    not_read: Vec<NotRead>,
}

async fn pages<K>(api: Api<K>, fields: Option<&str>) -> kube::Result<Vec<K>>
where
    K: Clone + DeserializeOwned + std::fmt::Debug,
{
    let mut params = ListParams::default().limit(500);
    if let Some(f) = fields {
        params = params.fields(f);
    }
    let mut out = Vec::new();
    loop {
        let page = api.list(&params).await?;
        out.extend(page.items);
        match page.metadata.continue_.filter(|c| !c.is_empty()) {
            Some(token) => params = params.continue_token(&token),
            None => return Ok(out),
        }
    }
}

fn denied(e: &kube::Error) -> bool {
    matches!(e, kube::Error::Api(s) if s.code == 403)
}

/// Asks each place (None is the whole cluster) and joins the answers. Places that refuse are counted.
async fn each<T, F>(places: &[Option<String>], ask: impl Fn(Option<String>) -> F) -> kube::Result<(Vec<T>, usize)>
where
    F: Future<Output = kube::Result<Vec<T>>>,
{
    let answers: Vec<_> = futures::stream::iter(places.iter().cloned().map(ask)).buffered(8).collect().await;
    let (mut out, mut refused, mut last) = (Vec::new(), 0, None);
    for answer in answers {
        match answer {
            Ok(items) => out.extend(items),
            Err(e) if denied(&e) => {
                refused += 1;
                last = Some(e);
            }
            Err(e) => return Err(e),
        }
    }
    match last {
        Some(e) if refused == places.len() => Err(e),
        _ => Ok((out, refused)),
    }
}

async fn list<K>(client: &Client, places: &[Option<String>], fields: Option<&str>) -> kube::Result<(Vec<K>, usize)>
where
    K: Resource<Scope = NamespaceResourceScope, DynamicType = ()> + Clone + DeserializeOwned + std::fmt::Debug,
{
    each(places, |place| {
        let api = match place {
            Some(n) => Api::namespaced(client.clone(), &n),
            None => Api::all(client.clone()),
        };
        pages(api, fields)
    })
    .await
}

async fn metrics(client: &Client, path: String) -> kube::Result<Vec<Metrics>> {
    let request = http::Request::get(format!("/apis/metrics.k8s.io/v1beta1/{path}"))
        .body(Vec::new())
        .map_err(kube::Error::HttpError)?;
    client.request::<MetricsList>(request).await.map(|l| l.items)
}

/// Keeps an answer, or notes why there is none. A slow part must not hold up the rest.
async fn optional<T>(what: &str, places: usize, ask: impl Future<Output = kube::Result<(Vec<T>, usize)>>) -> (Option<Vec<T>>, Option<NotRead>) {
    let note = |why: String, permission| {
        Some(NotRead {
            what: what.into(),
            why: mask(&why).into_owned(),
            permission,
        })
    };
    match tokio::time::timeout(Duration::from_secs(20), ask).await {
        Err(_) => (None, note("no answer within 20 seconds".into(), false)),
        Ok(Ok((items, 0))) => (Some(items), None),
        Ok(Ok((items, refused))) => (Some(items), note(format!("not allowed in {refused} of {places} namespaces"), true)),
        Ok(Err(e)) if denied(&e) => (None, note("not allowed".into(), true)),
        Ok(Err(kube::Error::Api(s))) if what.starts_with("Live") && [404, 503].contains(&s.code) => {
            let why = if s.code == 404 { "metrics-server is not installed" } else { "metrics-server is not answering" };
            (None, note(why.into(), false))
        }
        Ok(Err(e)) => (None, note(plain(&e), false)),
    }
}

/// `only` is a user's allowed namespaces; None means every namespace the account can see.
pub async fn read(client: &Client, only: Option<&[String]>) -> anyhow::Result<ClusterHealth> {
    let work = async {
        let places: Vec<Option<String>> = match only {
            Some(list) => list.iter().cloned().map(Some).collect(),
            None => match Api::<Pod>::all(client.clone()).list(&ListParams::default().limit(1)).await {
                Ok(_) => vec![None],
                // No cluster-wide permission: ask namespace by namespace.
                Err(e) if denied(&e) => discovery::namespaces(client).await?.into_iter().map(Some).collect(),
                Err(e) => return Err(e),
            },
        };
        let (pods, refused) = list::<Pod>(client, &places, None).await?;
        Ok((places, pods, refused))
    };
    let (places, pods, refused) = tokio::time::timeout(Duration::from_secs(60), work)
        .await
        .map_err(|_| anyhow::anyhow!("The cluster did not list its pods within 60 seconds."))?
        .map_err(|e| anyhow::anyhow!("The pods could not be read: {}", plain(&e)))?;
    let n = places.len();
    let mut r = Reading {
        pods,
        all_pods: places == [None],
        ..Default::default()
    };
    if refused > 0 {
        r.not_read.push(NotRead {
            what: "Pods".into(),
            why: format!("not allowed in {refused} of {n} namespaces"),
            permission: true,
        });
    }
    let whole = |items: kube::Result<Vec<_>>| items.map(|i| (i, 0));
    let (version, nodes, deployments, stateful_sets, daemon_sets, jobs, cron_jobs, events, node_metrics, pod_metrics) = tokio::join!(
        tokio::time::timeout(Duration::from_secs(20), client.apiserver_version()),
        optional("Nodes", 1, async { pages(Api::<Node>::all(client.clone()), None).await.map(|i| (i, 0)) }),
        optional("Deployments", n, list(client, &places, None)),
        optional("StatefulSets", n, list(client, &places, None)),
        optional("DaemonSets", n, list(client, &places, None)),
        optional("Jobs", n, list(client, &places, None)),
        optional("CronJobs", n, list(client, &places, None)),
        optional("Warning events", n, list(client, &places, Some("type=Warning"))),
        optional("Live CPU and memory of nodes", 1, async { whole(metrics(client, "nodes".into()).await) }),
        optional(
            "Live CPU and memory of pods",
            n,
            each(&places, |place| metrics(client, place.map_or("pods".into(), |p| format!("namespaces/{p}/pods"))))
        ),
    );
    r.version = version.ok().and_then(Result::ok).map(|v| v.git_version);
    let notes = [
        nodes.1,
        deployments.1,
        stateful_sets.1,
        daemon_sets.1,
        jobs.1,
        cron_jobs.1,
        events.1,
        node_metrics.1,
        pod_metrics.1,
    ];
    r.not_read.extend(notes.into_iter().flatten());
    r.nodes = nodes.0;
    r.deployments = deployments.0;
    r.stateful_sets = stateful_sets.0;
    r.daemon_sets = daemon_sets.0;
    r.jobs = jobs.0;
    r.cron_jobs = cron_jobs.0;
    r.events = events.0;
    r.node_metrics = node_metrics.0;
    r.pod_metrics = pod_metrics.0;
    Ok(assess(r, Utc::now()))
}

/// "250m", "1.5", "512Mi", "2e3" and so on, as a plain number.
fn number(q: &Quantity) -> f64 {
    let text = q.0.trim();
    if let Ok(n) = text.parse() {
        return n;
    }
    const UNITS: [(&str, f64); 15] = [
        ("Ki", 1024.0),
        ("Mi", 1_048_576.0),
        ("Gi", 1_073_741_824.0),
        ("Ti", 1_099_511_627_776.0),
        ("Pi", 1_125_899_906_842_624.0),
        ("Ei", 1_152_921_504_606_846_976.0),
        ("n", 1e-9),
        ("u", 1e-6),
        ("m", 1e-3),
        ("k", 1e3),
        ("M", 1e6),
        ("G", 1e9),
        ("T", 1e12),
        ("P", 1e15),
        ("E", 1e18),
    ];
    UNITS
        .iter()
        .find_map(|(unit, times)| Some(text.strip_suffix(unit)?.parse::<f64>().ok()? * times))
        .unwrap_or(0.0)
}

fn amount(from: Option<&BTreeMap<String, Quantity>>, what: &str) -> f64 {
    let n = from.and_then(|m| m.get(what)).map_or(0.0, number);
    if what == "memory" { n / 1024.0 } else { n }
}

fn requested(r: Option<&ResourceRequirements>, what: &str) -> f64 {
    amount(r.and_then(|r| r.requests.as_ref()), what)
}

/// What the scheduler sets aside for a pod: its containers and sidecars, or a bigger init container.
fn reserved(pod: &Pod, what: &str) -> f64 {
    let Some(spec) = &pod.spec else { return 0.0 };
    let extra = amount(spec.overhead.as_ref(), what);
    if spec.resources.as_ref().and_then(|r| r.requests.as_ref()).is_some_and(|r| r.contains_key(what)) {
        return requested(spec.resources.as_ref(), what) + extra;
    }
    let (mut sidecars, mut highest) = (0.0, 0.0_f64);
    for c in spec.init_containers.iter().flatten() {
        let needs = requested(c.resources.as_ref(), what);
        highest = highest.max(sidecars + needs);
        if c.restart_policy.as_deref() == Some("Always") {
            sidecars += needs;
        }
    }
    let main: f64 = spec.containers.iter().map(|c| requested(c.resources.as_ref(), what)).sum();
    highest.max(main + sidecars) + extra
}

fn seconds(t: &Time) -> i64 {
    t.0.as_second()
}

fn date(t: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(t, 0).unwrap_or_default()
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn lasting(seconds: i64) -> String {
    match seconds.max(0) as usize {
        s if s >= 2 * 86_400 => count(s / 86_400, "day"),
        s if s >= 2 * 3600 => count(s / 3600, "hour"),
        s if s < 60 => "under a minute".into(),
        s => count(s / 60, "minute"),
    }
}

fn gb(kb: f64) -> String {
    if kb >= 1_048_576.0 {
        format!("{:.1} GB", kb / 1_048_576.0)
    } else {
        format!("{:.0} MB", kb / 1024.0)
    }
}

/// "namespace/name (Kind)" of what a pod belongs to.
fn owner(pod: &Pod) -> String {
    let info = discovery::pod_info(pod);
    let mut parts = info.workload.splitn(3, '/').skip(1);
    let (kind, mut name) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    if kind == "StatefulSet" {
        // The Pods page names each pod of a StatefulSet; here they belong together.
        name = name.rsplit_once('-').map_or(name, |(set, _)| set);
    }
    if kind == "Node" {
        // Kubernetes' own parts, which a node starts by itself.
        return who(&info.namespace, &info.name, "Pod");
    }
    who(&info.namespace, name, kind)
}

fn who(namespace: &str, name: &str, kind: &str) -> String {
    format!("{namespace}/{name} ({kind})")
}

fn who_is(meta: &ObjectMeta, kind: &str) -> String {
    who(
        meta.namespace.as_deref().unwrap_or_default(),
        meta.name.as_deref().unwrap_or_default(),
        kind,
    )
}

fn phase(pod: &Pod) -> &str {
    pod.status.as_ref().and_then(|s| s.phase.as_deref()).unwrap_or_default()
}

/// (status, reason, message, seconds since it changed)
fn condition<'a>(pod: &'a Pod, name: &str, now: i64) -> Option<(&'a str, &'a str, &'a str, i64)> {
    let c = pod.status.as_ref()?.conditions.as_ref()?.iter().find(|c| c.type_ == name)?;
    Some((
        &c.status,
        c.reason.as_deref().unwrap_or_default(),
        c.message.as_deref().unwrap_or_default(),
        c.last_transition_time.as_ref().map_or(0, |t| now - seconds(t)),
    ))
}

struct Stop {
    container: String,
    restarts: i32,
    reason: String,
    out_of_memory: bool,
    at: i64,
}

/// The latest time a container of this pod stopped and was started again.
fn last_stop(pod: &Pod) -> Option<Stop> {
    let status = pod.status.as_ref()?;
    let all = status.container_statuses.iter().flatten().chain(status.init_container_statuses.iter().flatten());
    all.filter(|c| c.restart_count > 0)
        .filter_map(|c| {
            let t = c.last_state.as_ref()?.terminated.as_ref()?;
            let reason = t.reason.as_deref().unwrap_or("stopped");
            Some(Stop {
                container: c.name.clone(),
                restarts: c.restart_count,
                reason: format!("{reason}, exit code {}", t.exit_code),
                out_of_memory: reason == "OOMKilled",
                at: seconds(t.finished_at.as_ref()?),
            })
        })
        .max_by_key(|s| s.at)
}

/// Problems of pods that belong together are one line with a number, not a line per pod.
#[derive(Default)]
struct Found {
    lines: Vec<(Level, &'static str, String, String, usize)>,
}

impl Found {
    /// `what` follows "2 pods".
    fn pod(&mut self, level: Level, who: &str, kind: &'static str, what: String) {
        match self.lines.iter_mut().find(|l| l.1 == kind && l.2 == who) {
            Some(l) => l.4 += 1,
            None => self.lines.push((level, kind, who.into(), what, 1)),
        }
    }
    fn about(&self, who: &str) -> bool {
        self.lines.iter().any(|l| l.2 == who)
    }
}

fn assess(r: Reading, now_at: DateTime<Utc>) -> ClusterHealth {
    let now = now_at.timestamp();
    let mut found = Found::default();
    let mut starting: HashSet<String> = HashSet::new();
    let mut problems: Vec<Problem> = Vec::new();
    let mut add = |level: Level, about: &str, text: String| {
        if level > Level::Ok {
            problems.push(Problem {
                level,
                about: about.into(),
                text: mask(&text).into_owned(),
            });
        }
    };

    let mut namespaces: BTreeMap<String, Counts> = BTreeMap::new();
    let mut total = Counts::default();
    let mut restarts = Vec::new();
    let (mut no_memory_limit, mut no_probe) = (Vec::new(), Vec::new());
    for pod in &r.pods {
        let namespace = pod.metadata.namespace.clone().unwrap_or_default();
        let who = owner(pod);
        let age = pod.metadata.creation_timestamp.as_ref().map_or(0, |t| now - seconds(t));
        let finished = ["Succeeded", "Failed"].contains(&phase(pod));
        let is_job = who.ends_with("Job)");
        let stop = last_stop(pod);
        let state: fn(&mut Counts) -> &mut usize = if let Some(t) = pod.metadata.deletion_timestamp.as_ref().filter(|_| !finished) {
            // The time already includes the grace period the pod was given.
            let late = now - seconds(t);
            if late > 300 {
                found.pod(Level::Warning, &who, "stuck", format!("stuck while stopping, {} late", lasting(late)));
            }
            |c| &mut c.stopping
        } else if phase(pod) == "Succeeded" {
            |c| &mut c.completed
        } else if phase(pod) == "Failed" {
            let status = pod.status.as_ref();
            let reason = status.and_then(|s| s.reason.as_deref()).unwrap_or("ended with an error");
            // A Job tries again with a new pod, so the Job itself says whether it failed.
            if !is_job || r.jobs.is_none() {
                let message = status.and_then(|s| s.message.as_deref()).map(|m| format!(": {m}")).unwrap_or_default();
                found.pod(Level::Warning, &who, "failed", format!("failed, {reason}{message}"));
            }
            |c| &mut c.failed
        } else if let Some((container, reason)) = trouble(pod) {
            let what = match reason.as_str() {
                "ErrImagePull" | "ImagePullBackOff" | "InvalidImageName" | "ErrImageNeverPull" => format!("can't get the image of container {container} ({reason})"),
                "CreateContainerConfigError" | "CreateContainerError" | "RunContainerError" => format!("can't start container {container} ({reason})"),
                "CrashLoopBackOff" => {
                    let last = stop.as_ref().map(|s| format!(", last stop: {}", s.reason)).unwrap_or_default();
                    format!("crashing in container {container} ({reason}{last})")
                }
                _ => format!("crashing in container {container} ({})", stop.as_ref().map_or(&reason, |s| &s.reason)),
            };
            found.pod(Level::Critical, &who, "crashing", what);
            |c| &mut c.failed
        } else if phase(pod) == "Pending" {
            if age > STARTING {
                let what = match condition(pod, "PodScheduled", now) {
                    Some(("False", _, message, _)) => format!("waiting {} for a node: {message}", lasting(age)),
                    _ => format!("still starting after {}", lasting(age)),
                };
                found.pod(Level::Warning, &who, "pending", what);
            } else {
                starting.insert(who.clone());
            }
            |c| &mut c.pending
        } else if let Some(("False", _, _, since)) = condition(pod, "Ready", now) {
            if since > STARTING {
                found.pod(Level::Warning, &who, "not ready", format!("running but not ready for {}", lasting(since)));
            } else {
                starting.insert(who.clone());
            }
            |c| &mut c.not_ready
        } else if phase(pod) == "Running" {
            |c| &mut c.running
        } else {
            // "Unknown": the node has stopped reporting.
            found.pod(Level::Warning, &who, "unknown", "in an unknown state, the node may be down".into());
            |c| &mut c.not_ready
        };
        for c in [&mut total, namespaces.entry(namespace.clone()).or_default()] {
            c.total += 1;
            *state(c) += 1;
        }

        if let Some(s) = stop.filter(|s| now - s.at < DAY) {
            if trouble(pod).is_none() && !finished && (s.out_of_memory || now - s.at < HOUR) {
                let why = if s.out_of_memory { "ran out of memory and restarted" } else { "restarted" };
                let what = format!("{why} {} ago, container {} ({})", lasting(now - s.at), s.container, s.reason);
                found.pod(Level::Warning, &who, "restarted", what);
            }
            restarts.push(Restart {
                namespace: namespace.clone(),
                pod: pod.metadata.name.clone().unwrap_or_default(),
                container: s.container,
                restarts: s.restarts,
                reason: s.reason,
                at: date(s.at),
            });
        }

        if let Some(spec) = pod.spec.as_ref().filter(|_| !finished && !namespace.starts_with("kube-")) {
            let limited = |x: Option<&ResourceRequirements>| x.and_then(|x| x.limits.as_ref()).is_some_and(|l| l.contains_key("memory"));
            if !limited(spec.resources.as_ref()) && spec.containers.iter().any(|c| !limited(c.resources.as_ref())) {
                no_memory_limit.push(who.clone());
            }
            let unwatched = |c: &Container| c.liveness_probe.is_none() && c.readiness_probe.is_none();
            if !is_job && spec.containers.iter().all(unwatched) {
                no_probe.push(who.clone());
            }
        }
    }
    restarts.sort_by_key(|s| std::cmp::Reverse(s.at));
    restarts.truncate(20);
    for list in [&mut no_memory_limit, &mut no_probe] {
        list.sort();
        list.dedup();
        list.truncate(MAX_ROWS);
    }

    // Live use of containers against the limit that gets them stopped.
    let limits: HashMap<(&str, &str, &str), (f64, &Pod)> = r
        .pods
        .iter()
        .flat_map(|p| p.spec.iter().flat_map(|s| &s.containers).map(move |c| (p, c)))
        .filter_map(|(p, c)| {
            let limit = amount(c.resources.as_ref()?.limits.as_ref(), "memory");
            let key = (p.metadata.namespace.as_deref()?, p.metadata.name.as_deref()?, c.name.as_str());
            (limit > 0.0).then_some((key, (limit, p)))
        })
        .collect();
    let mut uses = Vec::new();
    for m in r.pod_metrics.iter().flatten() {
        let (namespace, name) = (
            m.metadata.namespace.as_deref().unwrap_or_default(),
            m.metadata.name.as_deref().unwrap_or_default(),
        );
        for c in &m.containers {
            let used = amount(Some(&c.usage), "memory");
            if let Some((limit, pod)) = limits.get(&(namespace, name, c.name.as_str()))
                && used >= limit * 0.9
            {
                let what = format!(
                    "close to the memory limit: container {} uses {:.0}% of {}",
                    c.name,
                    used / limit * 100.0,
                    gb(*limit)
                );
                found.pod(Level::Warning, &owner(pod), "memory limit", what);
            }
        }
        let sum = |what| m.containers.iter().map(|c| amount(Some(&c.usage), what)).sum();
        uses.push(PodUse {
            namespace: namespace.into(),
            name: name.into(),
            cpu_cores: sum("cpu"),
            memory_kb: sum("memory"),
        });
    }
    uses.sort_by(|a, b| b.memory_kb.total_cmp(&a.memory_kb));
    let mut busiest: Vec<PodUse> = uses.iter().take(TOP).cloned().collect();
    uses.sort_by(|a, b| b.cpu_cores.total_cmp(&a.cpu_cores));
    for u in uses.into_iter().take(TOP) {
        if !busiest.iter().any(|b| b.namespace == u.namespace && b.name == u.name) {
            busiest.push(u);
        }
    }

    let nodes = r.nodes.as_ref().map(|list| nodes(list, &r, &mut add));
    let share = |pick: fn(&NodeHealth) -> &Room| {
        let rooms: Vec<&Room> = nodes.iter().flatten().map(pick).collect();
        let live = rooms.iter().any(|x| x.used.is_some());
        let known: Vec<(f64, f64)> = rooms.iter().filter_map(|x| Some((if live { x.used } else { x.reserved }?, x.total))).collect();
        let (amount, total) = known.iter().fold((0.0, 0.0), |s, k| (s.0 + k.0, s.1 + k.1));
        let part = part(amount, total);
        (total > 0.0).then(|| Share {
            live,
            amount,
            total,
            percent: part,
            level: if live { over(part, 85.0, 95.0) } else { over(part, 90.0, f64::INFINITY) },
        })
    };
    let (cpu, memory) = (share(|n| &n.cpu), share(|n| &n.memory));

    // A workload short of pods is only listed when its pods don't already say why, and aren't just starting.
    let mut workloads = Vec::new();
    let mut sets = |kind: &str, all: Option<Vec<(String, i32, i32, bool)>>| {
        let Some(all) = all else { return };
        let mut ok = 0;
        for (who, wanted, ready, stuck) in &all {
            let none_ready = *ready == 0 && *wanted > 0;
            if none_ready {
                found.lines.iter_mut().filter(|l| l.2 == *who).for_each(|l| l.0 = Level::Critical);
            }
            if ready >= wanted && !stuck {
                ok += 1;
            } else if !found.about(who) && (*stuck || !starting.contains(who)) {
                let level = if none_ready { Level::Critical } else { Level::Warning };
                let rollout = if *stuck { ", and its rollout is stuck" } else { "" };
                add(level, "workload", format!("{who}: {ready} of {} ready{rollout}", count(*wanted as usize, "pod")));
            }
        }
        workloads.push(WorkloadCount {
            kind: kind.into(),
            total: all.len(),
            ok,
            off: all.iter().filter(|w| w.1 == 0).count(),
        });
    };
    let deployments = r.deployments.iter().flatten().map(|d| {
        let status = d.status.as_ref();
        let conditions = status.and_then(|s| s.conditions.as_ref());
        let stuck = conditions.is_some_and(|c| c.iter().any(|c| c.reason.as_deref() == Some("ProgressDeadlineExceeded")));
        let wanted = d.spec.replicas.unwrap_or(1);
        (who_is(&d.metadata, "Deployment"), wanted, status.and_then(|s| s.ready_replicas).unwrap_or(0), stuck)
    });
    sets("Deployment", r.deployments.is_some().then(|| deployments.collect()));
    let stateful = r.stateful_sets.iter().flatten().map(|s| {
        let ready = s.status.as_ref().and_then(|s| s.ready_replicas).unwrap_or(0);
        let wanted = s.spec.replicas.unwrap_or(1);
        (who_is(&s.metadata, "StatefulSet"), wanted, ready, false)
    });
    sets("StatefulSet", r.stateful_sets.is_some().then(|| stateful.collect()));
    let daemons = r.daemon_sets.iter().flatten().map(|d| {
        let (wanted, ready) = d.status.as_ref().map_or((0, 0), |s| (s.desired_number_scheduled, s.number_ready));
        (who_is(&d.metadata, "DaemonSet"), wanted, ready, false)
    });
    sets("DaemonSet", r.daemon_sets.is_some().then(|| daemons.collect()));

    if let Some(jobs) = &r.jobs {
        // A CronJob is judged by its latest finished run, any other Job by itself.
        let mut latest: HashMap<String, (i64, Option<(String, i64)>)> = HashMap::new();
        for job in jobs {
            let conditions = job.status.as_ref().and_then(|s| s.conditions.as_ref());
            let ended = conditions.and_then(|l| l.iter().find(|c| c.status == "True" && ["Failed", "Complete"].contains(&c.type_.as_str())));
            let cron = job.metadata.owner_references.iter().flatten().find(|o| o.kind == "CronJob");
            let who = match cron {
                Some(o) => who(job.metadata.namespace.as_deref().unwrap_or_default(), &o.name, "CronJob"),
                None => who_is(&job.metadata, "Job"),
            };
            let made = job.metadata.creation_timestamp.as_ref().map_or(0, seconds);
            let failure = ended.filter(|c| c.type_ == "Failed").map(|c| {
                (
                    c.reason.clone().unwrap_or_else(|| "failed".into()),
                    c.last_transition_time.as_ref().map_or(made, seconds),
                )
            });
            if cron.is_some() && ended.is_none() {
                continue;
            }
            let known = latest.entry(who).or_insert((made, failure.clone()));
            if made > known.0 {
                *known = (made, failure);
            }
        }
        let mut failures: Vec<_> = latest.iter().filter_map(|(who, (_, f))| Some((who, f.as_ref()?))).collect();
        failures.sort();
        for (who, (reason, at)) in &failures {
            // An old one-off Job stays in the cluster until someone deletes it.
            if who.ends_with("(CronJob)") {
                add(Level::Warning, "job", format!("{who}: the latest run failed {} ago, {reason}", lasting(now - at)));
            } else if now - at < DAY {
                add(Level::Warning, "job", format!("{who}: failed {} ago, {reason}", lasting(now - at)));
            }
        }
        let mut row = |kind: &str, total: usize, off: usize| {
            let bad = failures.iter().filter(|(who, _)| who.ends_with(&format!("({kind})"))).count();
            workloads.push(WorkloadCount {
                kind: kind.into(),
                total,
                ok: total.saturating_sub(bad),
                off,
            });
        };
        row("Job", latest.keys().filter(|w| w.ends_with("(Job)")).count(), 0);
        if let Some(c) = &r.cron_jobs {
            row("CronJob", c.len(), c.iter().filter(|c| c.spec.suspend == Some(true)).count());
        }
    }

    for (level, _, who, what, n) in found.lines {
        add(level, "pod", format!("{who}: {} {what}", count(n, "pod")));
    }

    let warnings = r.events.map(|events| {
        let mut seen: HashMap<(String, String), Warning> = HashMap::new();
        for e in events {
            let series = e.series.as_ref();
            let at = [
                e.last_timestamp.as_ref().map(seconds),
                series.and_then(|s| s.last_observed_time.as_ref()).map(|t| t.0.as_second()),
                e.event_time.as_ref().map(|t| t.0.as_second()),
            ];
            let Some(at) = at.into_iter().flatten().max().filter(|t| now - t < HOUR) else { continue };
            let o = &e.involved_object;
            let name = o.name.as_deref().unwrap_or_default();
            let kind = o.kind.as_deref().unwrap_or("object");
            let about = o.namespace.as_ref().map_or(format!("{name} ({kind})"), |n| who(n, name, kind));
            let times = series.and_then(|s| s.count).or(e.count).unwrap_or(1).max(1);
            let reason = e.reason.unwrap_or_default();
            let message: String = mask(e.message.as_deref().unwrap_or_default()).trim().chars().take(300).collect();
            let known = seen.entry((about.clone(), reason.clone())).or_insert(Warning {
                about,
                reason,
                message: String::new(),
                count: 0,
                at: DateTime::UNIX_EPOCH,
            });
            known.count = known.count.saturating_add(times);
            if date(at) > known.at {
                known.at = date(at);
                known.message = message;
            }
        }
        let mut all: Vec<Warning> = seen.into_values().collect();
        all.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.about.cmp(&b.about)));
        all.truncate(20);
        all
    });

    problems.sort_by(|a, b| b.level.cmp(&a.level).then_with(|| a.text.cmp(&b.text)));
    let more_problems = problems.len().saturating_sub(MAX_PROBLEMS);
    problems.truncate(MAX_PROBLEMS);
    let mut namespaces: Vec<NamespaceHealth> = namespaces.into_iter().map(|(name, pods)| NamespaceHealth { name, pods }).collect();
    // The ones with trouble first; the sort keeps the rest by name.
    namespaces.sort_by_key(|n| std::cmp::Reverse((n.pods.failed, n.pods.pending + n.pods.not_ready)));
    ClusterHealth {
        checked_at: now_at,
        version: r.version,
        pods: total,
        namespaces,
        nodes,
        cpu,
        memory,
        workloads,
        busiest: r.pod_metrics.is_some().then_some(busiest),
        restarts,
        warnings,
        no_memory_limit,
        no_probe,
        not_read: r.not_read,
        level: problems.first().map_or(Level::Ok, |p| p.level),
        problems,
        more_problems,
    }
}

fn part(amount: f64, total: f64) -> f64 {
    // In thousandths, so that whole numbers keep enough of a small CPU amount.
    percent((amount * 1000.0) as u64, (total * 1000.0) as u64)
}

fn nodes(list: &[Node], r: &Reading, add: &mut impl FnMut(Level, &str, String)) -> Vec<NodeHealth> {
    let minor = |v: &str| v.trim_start_matches('v').split('.').take(2).collect::<Vec<_>>().join(".");
    let mut versions: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for node in list {
        let name = node.metadata.name.clone().unwrap_or_default();
        let status = node.status.as_ref();
        let mut worst = Level::Ok;
        let mut say = |level: Level, text: String| {
            worst = worst.max(level);
            add(level, "node", format!("Node {name} {text}"));
        };
        let conditions = status.and_then(|s| s.conditions.as_ref());
        let ready = conditions.is_some_and(|l| l.iter().any(|c| c.type_ == "Ready" && c.status == "True"));
        if !ready {
            let why = conditions.and_then(|l| l.iter().find(|c| c.type_ == "Ready")).and_then(|c| c.message.as_deref());
            say(Level::Critical, format!("is not ready{}", why.map(|w| format!(": {w}")).unwrap_or_default()));
        }
        for c in conditions.into_iter().flatten().filter(|c| c.status == "True") {
            let text = match c.type_.as_str() {
                "MemoryPressure" => "is low on memory",
                "DiskPressure" => "is low on disk space",
                "PIDPressure" => "is running out of process IDs",
                "NetworkUnavailable" => "has no working network",
                _ => continue,
            };
            say(Level::Critical, text.into());
        }
        let cordoned = node.spec.as_ref().and_then(|s| s.unschedulable).unwrap_or(false);
        if cordoned {
            say(Level::Warning, "is closed to new pods (cordoned)".into());
        }
        let on_it: Vec<&Pod> = r
            .pods
            .iter()
            .filter(|p| p.spec.as_ref().and_then(|s| s.node_name.as_ref()) == Some(&name) && !["Succeeded", "Failed"].contains(&phase(p)))
            .collect();
        let live = r.node_metrics.iter().flatten().find(|m| m.metadata.name.as_ref() == Some(&name));
        let room = |what: &str| Room {
            total: amount(status.and_then(|s| s.allocatable.as_ref()), what),
            used: live.map(|m| amount(Some(&m.usage), what)),
            reserved: r.all_pods.then(|| on_it.iter().map(|p| reserved(p, what)).sum()),
        };
        let (cpu, memory) = (room("cpu"), room("memory"));
        for (what, room) in [("CPU", &cpu), ("memory", &memory)] {
            if room.total <= 0.0 {
                continue;
            }
            let (used, kept) = (part(room.used.unwrap_or(0.0), room.total), part(room.reserved.unwrap_or(0.0), room.total));
            say(over(used, 85.0, 95.0), format!("uses {used:.0}% of its {what}"));
            say(
                over(kept, 90.0, f64::INFINITY),
                format!("has {kept:.0}% of its {what} reserved, so new pods may not fit"),
            );
        }
        let max_pods = amount(status.and_then(|s| s.allocatable.as_ref()), "pods") as usize;
        if r.all_pods && max_pods > 0 && on_it.len() * 10 >= max_pods * 9 {
            say(Level::Warning, format!("holds {} of at most {max_pods} pods", on_it.len()));
        }
        let version = status.and_then(|s| s.node_info.as_ref()).map(|i| i.kubelet_version.clone()).unwrap_or_default();
        versions.push(minor(&version));
        out.push(NodeHealth {
            ready,
            cordoned,
            version,
            level: worst,
            cpu,
            memory,
            pods: r.all_pods.then_some(on_it.len()),
            max_pods,
            name,
        });
    }
    versions.sort();
    versions.dedup();
    if versions.len() > 1 {
        add(Level::Warning, "node", format!("The nodes run different Kubernetes versions: {}", versions.join(", ")));
    }
    out.sort_by(|a, b| b.level.cmp(&a.level).then_with(|| a.name.cmp(&b.name)));
    out.truncate(MAX_ROWS);
    out
}

/// The reading in words, for a model. What matters most comes first, since a long reading is cut at the end.
pub fn describe(h: &ClusterHealth) -> String {
    let none = |empty: bool| if empty { " none" } else { "" };
    let counts = |c: &Counts| {
        format!(
            "{} total, {} running and ready, {} not ready, {} pending, {} failed or crashing, {} completed, {} stopping",
            c.total, c.running, c.not_ready, c.pending, c.failed, c.completed, c.stopping
        )
    };
    let mut out = vec![
        format!("Read at: {} UTC", h.checked_at.format("%Y-%m-%d %H:%M:%S")),
        format!("Kubernetes: {}", h.version.as_deref().unwrap_or("version unknown")),
        format!("Pods: {}", counts(&h.pods)),
        format!("Problems found by logtrail's fixed limits:{}", none(h.problems.is_empty())),
    ];
    out.extend(h.problems.iter().map(|p| format!("- {:?}: {}", p.level, p.text)));
    if h.more_problems > 0 {
        out.push(format!("- and {} more", h.more_problems));
    }
    out.push(format!("Could not be checked, so unknown:{}", none(h.not_read.is_empty())));
    out.extend(h.not_read.iter().map(|n| format!("- {}: {}", n.what, n.why)));
    match &h.warnings {
        None => out.push("Warning events: unknown".into()),
        Some(w) => {
            out.push(format!("Warning events of the last hour:{}", none(w.is_empty())));
            out.extend(w.iter().map(|w| format!("- {} {}: {} ({} times, last {} UTC)", w.about, w.reason, w.message, w.count, w.at.format("%H:%M:%S"))));
        }
    }
    out.push(format!("Restarts in the last day:{}", none(h.restarts.is_empty())));
    out.extend(h.restarts.iter().map(|s| {
        format!(
            "- {}/{} container {}: {} restarts in all, last at {} UTC, {}",
            s.namespace,
            s.pod,
            s.container,
            s.restarts,
            s.at.format("%Y-%m-%d %H:%M"),
            s.reason
        )
    }));
    out.extend(h.workloads.iter().map(|w| format!("{}s without a problem: {} of {} ({} switched off)", w.kind, w.ok, w.total, w.off)));
    match &h.nodes {
        None => out.push("Nodes: unknown".into()),
        Some(list) => {
            out.push("Nodes:".into());
            let unknown = || "unknown".to_string();
            out.extend(list.iter().map(|n| {
                format!(
                    "- {}{}{}, {}: CPU cores {:.1}, used {}, reserved {}; memory {}, used {}, reserved {}; pods {} of {}",
                    n.name,
                    if n.ready { " ready" } else { " NOT READY" },
                    if n.cordoned { ", cordoned" } else { "" },
                    n.version,
                    n.cpu.total,
                    n.cpu.used.map_or_else(unknown, |c| format!("{c:.2}")),
                    n.cpu.reserved.map_or_else(unknown, |c| format!("{c:.2}")),
                    gb(n.memory.total),
                    n.memory.used.map_or_else(unknown, gb),
                    n.memory.reserved.map_or_else(unknown, gb),
                    n.pods.map_or_else(unknown, |p| p.to_string()),
                    n.max_pods
                )
            }));
        }
    }
    if let Some(list) = &h.busiest {
        out.push("Pods using the most CPU and memory:".into());
        out.extend(
            list.iter()
                .map(|p| format!("- {}/{}: {:.3} CPU cores, {}", p.namespace, p.name, p.cpu_cores, gb(p.memory_kb))),
        );
    }
    out.push("Pods by namespace:".into());
    out.extend(h.namespaces.iter().map(|n| format!("- {}: {}", n.name, counts(&n.pods))));
    for (what, list) in [("no memory limit", &h.no_memory_limit), ("no health probe", &h.no_probe)] {
        let names: Vec<&str> = list.iter().take(20).map(String::as_str).collect();
        out.push(format!("Workloads with {what}: {}{}{}", list.len(), if names.is_empty() { "" } else { ", such as " }, names.join(", ")));
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn now() -> DateTime<Utc> {
        "2026-12-30T12:00:00Z".parse().unwrap()
    }

    fn read<T: DeserializeOwned>(v: Value) -> T {
        serde_json::from_value(v).unwrap()
    }

    /// A pod of the Deployment "api", an hour old, with `status` put over a healthy one.
    fn pod(name: &str, status: Value) -> Pod {
        let mut full = json!({"phase": "Running", "conditions": [{"type": "Ready", "status": "True"}]});
        full.as_object_mut().unwrap().extend(status.as_object().unwrap().clone());
        read(json!({
            "metadata": {"namespace": "shop", "name": name, "creationTimestamp": "2026-12-30T11:00:00Z", "labels": {"pod-template-hash": "abc"},
                "ownerReferences": [{"apiVersion": "apps/v1", "kind": "ReplicaSet", "name": "api-abc", "uid": "1", "controller": true}]},
            "spec": {"nodeName": "n1", "containers": [{"name": "app", "readinessProbe": {},
                "resources": {"requests": {"cpu": "500m", "memory": "1Gi"}, "limits": {"memory": "1Gi"}}}]},
            "status": full
        }))
    }

    fn container(state: Value, last: Value) -> Value {
        json!({"containerStatuses": [{"name": "app", "image": "x", "imageID": "x", "ready": false, "restartCount": 5, "state": state, "lastState": last}]})
    }

    fn check(r: Reading) -> (ClusterHealth, Vec<String>) {
        let h = assess(r, now());
        let texts = h.problems.iter().map(|p| format!("{:?} {}", p.level, p.text)).collect();
        (h, texts)
    }

    fn pods(pods: Vec<Pod>) -> Reading {
        Reading {
            pods,
            all_pods: true,
            ..Default::default()
        }
    }

    #[test]
    fn quantities() {
        let n = |t: &str| number(&Quantity(t.into()));
        assert_eq!(
            [n("250m"), n("2"), n("1.5Gi"), n("128M"), n("1e3"), n("")],
            [0.25, 2.0, 1_610_612_736.0, 128e6, 1000.0, 0.0]
        );
        assert!((n("12345678n") - 0.012345678).abs() < 1e-12);
    }

    #[test]
    fn healthy() {
        let (h, texts) = check(pods(vec![pod("a", json!({})), pod("b", json!({"phase": "Succeeded"}))]));
        assert!(texts.is_empty(), "{texts:?}");
        assert_eq!((h.level, h.pods.total, h.pods.running, h.pods.completed), (Level::Ok, 2, 1, 1));
        assert!(h.no_memory_limit.is_empty() && h.no_probe.is_empty());
    }

    #[test]
    fn a_crash_loop_is_not_running_and_is_said_once_per_workload() {
        let crash = || {
            container(
                json!({"waiting": {"reason": "CrashLoopBackOff"}}),
                json!({"terminated": {"exitCode": 137, "reason": "OOMKilled", "finishedAt": "2026-12-30T11:58:00Z"}}),
            )
        };
        let mut r = pods(vec![pod("a", crash()), pod("b", crash()), pod("c", json!({}))]);
        r.deployments = Some(vec![read(
            json!({"metadata": {"namespace": "shop", "name": "api"}, "spec": {"replicas": 3, "selector": {}, "template": {}}, "status": {"readyReplicas": 1}}),
        )]);
        let (h, texts) = check(r);
        assert_eq!(
            texts,
            ["Critical shop/api (Deployment): 2 pods crashing in container app (CrashLoopBackOff, last stop: OOMKilled, exit code 137)"]
        );
        assert_eq!((h.pods.failed, h.pods.running, h.restarts.len()), (2, 1, 2));
        assert_eq!((h.workloads[0].total, h.workloads[0].ok), (1, 0));
    }

    #[test]
    fn pending_not_ready_restarted_and_new_pods() {
        let unscheduled = json!({"phase": "Pending", "conditions": [{"type": "PodScheduled", "status": "False", "reason": "Unschedulable", "message": "0/1 nodes: Insufficient cpu"}]});
        let not_ready = |at: &str| json!({"conditions": [{"type": "Ready", "status": "False", "lastTransitionTime": at}]});
        let restarted = |at: &str| {
            container(
                json!({"running": {}}),
                json!({"terminated": {"exitCode": 1, "reason": "Error", "finishedAt": at}}),
            )
        };
        let only = |status: Value| check(pods(vec![pod("a", status)])).1;
        assert_eq!(
            only(unscheduled),
            ["Warning shop/api (Deployment): 1 pod waiting 60 minutes for a node: 0/1 nodes: Insufficient cpu"]
        );
        assert_eq!(
            only(not_ready("2026-12-30T11:50:00Z")),
            ["Warning shop/api (Deployment): 1 pod running but not ready for 10 minutes"]
        );
        let mut down = pods(vec![pod("a", not_ready("2026-12-30T11:50:00Z"))]);
        down.deployments = Some(vec![read(
            json!({"metadata": {"namespace": "shop", "name": "api"}, "spec": {"selector": {}, "template": {}}}),
        )]);
        let (_, texts) = check(down);
        assert_eq!(
            texts,
            ["Critical shop/api (Deployment): 1 pod running but not ready for 10 minutes"],
            "no pod of it works"
        );
        let mut starting = pods(vec![pod("a", not_ready("2026-12-30T11:59:30Z"))]);
        starting.deployments = Some(vec![read(
            json!({"metadata": {"namespace": "shop", "name": "api"}, "spec": {"selector": {}, "template": {}}}),
        )]);
        let (h, texts) = check(starting);
        assert!(texts.is_empty() && h.pods.not_ready == 1 && h.workloads[0].ok == 0, "it may still be starting");
        assert_eq!(only(restarted("2026-12-30T11:40:00Z")).len(), 1);
        assert!(only(restarted("2026-12-30T08:00:00Z")).is_empty(), "listed, but no longer a problem");
    }

    #[test]
    fn nodes_and_what_they_have_left() {
        let node = |name: &str, ready: &str, version: &str| -> Node {
            read(json!({"metadata": {"name": name}, "status": {
                "allocatable": {"cpu": "1", "memory": "4Gi", "pods": "110"}, "conditions": [{"type": "Ready", "status": ready}],
                "nodeInfo": {"kubeletVersion": version, "architecture":"","bootID":"","containerRuntimeVersion":"","kernelVersion":"","kubeProxyVersion":"","machineID":"","operatingSystem":"","osImage":"","systemUUID":""}}}))
        };
        let mut r = pods(vec![pod("a", json!({})), pod("b", json!({}))]);
        r.nodes = Some(vec![node("n1", "True", "v1.34.1"), node("n2", "Unknown", "v1.33.9")]);
        let (h, texts) = check(r);
        assert_eq!(
            texts,
            [
                "Critical Node n2 is not ready",
                "Warning Node n1 has 100% of its CPU reserved, so new pods may not fit",
                "Warning The nodes run different Kubernetes versions: 1.33, 1.34",
            ]
        );
        let cpu = h.cpu.unwrap();
        assert_eq!((cpu.live, cpu.percent), (false, 50.0));

        // When some pods can't be seen, what is reserved is unknown, not zero.
        let mut r = pods(vec![pod("a", json!({}))]);
        r.all_pods = false;
        r.nodes = Some(vec![node("n1", "True", "v1.34.1")]);
        let (h, _) = check(r);
        assert!(h.cpu.is_none() && h.nodes.unwrap()[0].pods.is_none());
    }

    #[test]
    fn live_memory_close_to_the_limit() {
        let mut r = pods(vec![pod("a", json!({}))]);
        r.pod_metrics = Some(vec![read(
            json!({"metadata": {"namespace": "shop", "name": "a"}, "containers": [{"name": "app", "usage": {"cpu": "10m", "memory": "1000Mi"}}]}),
        )]);
        let (h, texts) = check(r);
        assert_eq!(
            texts,
            ["Warning shop/api (Deployment): 1 pod close to the memory limit: container app uses 98% of 1.0 GB"]
        );
        assert_eq!(h.busiest.unwrap().len(), 1);
    }

    #[test]
    fn a_cron_job_is_judged_by_its_latest_finished_run() {
        let job = |name: &str, made: &str, ended: Option<&str>, cron: bool| -> Job {
            let conditions: Vec<Value> = ended
                .iter()
                .map(|e| json!({"type": e, "status": "True", "reason": "BackoffLimitExceeded", "lastTransitionTime": made}))
                .collect();
            let owners = if cron {
                json!([{"apiVersion": "batch/v1", "kind": "CronJob", "name": "report", "uid": "1"}])
            } else {
                json!([])
            };
            read(
                json!({"metadata": {"namespace": "shop", "name": name, "creationTimestamp": made, "ownerReferences": owners}, "status": {"conditions": conditions}}),
            )
        };
        let failed_then = |second: Option<&str>| {
            let mut r = pods(vec![]);
            r.jobs = Some(vec![
                job("report-1", "2026-12-30T10:00:00Z", Some("Failed"), true),
                job("report-2", "2026-12-30T11:00:00Z", second, true),
                job("old", "2026-11-01T00:00:00Z", Some("Failed"), false),
            ]);
            check(r).1
        };
        assert!(failed_then(Some("Complete")).is_empty());
        assert_eq!(
            failed_then(None),
            ["Warning shop/report (CronJob): the latest run failed 2 hours ago, BackoffLimitExceeded"]
        );
    }

    #[test]
    fn warnings_are_recent_joined_and_masked() {
        let event = |at: &str, count: i32| -> Event {
            read(json!({"metadata": {}, "involvedObject": {"namespace": "shop", "name": "a", "kind": "Pod"}, "type": "Warning", "reason": "BackOff",
                "message": "failed with password=hunter2secret", "count": count, "lastTimestamp": at}))
        };
        let mut r = pods(vec![]);
        r.events = Some(vec![
            event("2026-12-30T11:50:00Z", 3),
            event("2026-12-30T11:55:00Z", 2),
            event("2026-12-30T09:00:00Z", 9),
        ]);
        let (h, _) = check(r);
        let w = h.warnings.as_ref().unwrap();
        assert_eq!((w.len(), w[0].count), (1, 5));
        assert!(!w[0].message.contains("hunter2secret") && !describe(&h).contains("hunter2secret"));
    }
}
