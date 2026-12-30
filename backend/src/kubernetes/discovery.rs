//! Namespaces, nodes, pods and containers as the cluster reports them.
use futures::StreamExt;
use k8s_openapi::api::core::v1::{Namespace, Node, Pod};
use kube::Client;
use kube::api::{Api, ListParams};
use kube::runtime::watcher;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Container {
    pub name: String,
    pub image: String,
    pub restarts: i32,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PodInfo {
    pub name: String,
    pub namespace: String,
    pub node: String,
    pub status: String,
    pub labels: std::collections::BTreeMap<String, String>,
    /// "namespace/Kind/name": stable across pod replacement.
    pub workload: String,
    pub containers: Vec<Container>,
    pub restarts: i32,
}

/// Deployment pods are owned by a ReplicaSet named "<deployment>-<hash>", CronJob pods by a Job named
/// "<cronjob>-<number>". Both are traced back so settings survive a rollout or the next run.
fn workload(pod: &Pod, namespace: &str, name: &str) -> String {
    let owner = pod
        .metadata
        .owner_references
        .as_ref()
        .and_then(|o| o.iter().find(|r| r.controller == Some(true)).or(o.first()));
    let Some(owner) = owner else { return format!("{namespace}/Pod/{name}") };
    let hash = pod.metadata.labels.as_ref().and_then(|l| l.get("pod-template-hash"));
    let (kind, base) = match owner.kind.as_str() {
        "ReplicaSet" => match hash.and_then(|h| owner.name.strip_suffix(&format!("-{h}"))) {
            Some(deployment) => ("Deployment", deployment),
            None => ("ReplicaSet", owner.name.as_str()),
        },
        "Job" => match owner.name.rsplit_once('-') {
            Some((cron, n)) if n.len() >= 8 && n.bytes().all(|b| b.is_ascii_digit()) => ("CronJob", cron),
            _ => ("Job", owner.name.as_str()),
        },
        // StatefulSet pods keep their names, so each one can be configured on its own.
        "StatefulSet" => ("StatefulSet", name),
        other => (other, owner.name.as_str()),
    };
    format!("{namespace}/{kind}/{base}")
}

/// (container, reason) when one can't start or keeps stopping. The pod's phase hides this: it still says "Running".
pub fn trouble(pod: &Pod) -> Option<(String, String)> {
    const STUCK: [&str; 8] = [
        "CrashLoopBackOff",
        "ImagePullBackOff",
        "ErrImagePull",
        "ErrImageNeverPull",
        "InvalidImageName",
        "CreateContainerConfigError",
        "CreateContainerError",
        "RunContainerError",
    ];
    let status = pod.status.as_ref().filter(|s| matches!(s.phase.as_deref(), Some("Running" | "Pending")))?;
    let restarts = pod.spec.as_ref().and_then(|s| s.restart_policy.as_deref()) != Some("Never");
    let all = status.init_container_statuses.iter().flatten().chain(status.container_statuses.iter().flatten());
    all.filter_map(|c| {
        let state = c.state.as_ref()?;
        let waiting = state.waiting.as_ref().and_then(|w| w.reason.as_deref()).filter(|r| STUCK.contains(r));
        // Between two crashes, before Kubernetes starts it again.
        let stopped = || state.terminated.as_ref().filter(|t| restarts && t.exit_code != 0).map(|t| t.reason.as_deref().unwrap_or("Error"));
        Some((c.name.clone(), waiting.or_else(stopped)?.to_string()))
    })
    .next()
}

pub fn pod_info(pod: &Pod) -> PodInfo {
    let namespace = pod.metadata.namespace.clone().unwrap_or_default();
    let name = pod.metadata.name.clone().unwrap_or_default();
    let status = pod.status.as_ref();
    let containers: Vec<Container> = pod
        .spec
        .iter()
        .flat_map(|s| &s.containers)
        .map(|c| {
            let cs = status
                .and_then(|s| s.container_statuses.as_ref())
                .and_then(|l| l.iter().find(|x| x.name == c.name));
            let state = cs.and_then(|x| x.state.as_ref()).map_or("unknown".to_string(), |s| {
                if s.running.is_some() {
                    "running".into()
                } else if let Some(w) = &s.waiting {
                    w.reason.clone().unwrap_or_else(|| "waiting".into())
                } else {
                    s.terminated.as_ref().and_then(|t| t.reason.clone()).unwrap_or_else(|| "terminated".into())
                }
            });
            Container {
                name: c.name.clone(),
                image: c.image.clone().unwrap_or_default(),
                restarts: cs.map_or(0, |x| x.restart_count),
                state,
            }
        })
        .collect();
    PodInfo {
        workload: workload(pod, &namespace, &name),
        node: pod.spec.as_ref().and_then(|s| s.node_name.clone()).unwrap_or_default(),
        status: if pod.metadata.deletion_timestamp.is_some() {
            "Terminating".into()
        } else if let Some((_, reason)) = trouble(pod) {
            reason
        } else {
            status.and_then(|s| s.phase.clone()).unwrap_or_default()
        },
        labels: pod.metadata.labels.clone().unwrap_or_default(),
        restarts: containers.iter().map(|c| c.restarts).sum(),
        containers,
        name,
        namespace,
    }
}

pub async fn namespaces(client: &Client) -> kube::Result<Vec<String>> {
    let list = Api::<Namespace>::all(client.clone()).list(&ListParams::default()).await?;
    Ok(list.items.into_iter().filter_map(|n| n.metadata.name).collect())
}

/// `only` is a user's allowed namespaces; None means every namespace the account can see.
pub async fn pods(client: &Client, only: Option<&[String]>) -> anyhow::Result<Vec<PodInfo>> {
    let mut apis: Vec<Api<Pod>> = Vec::new();
    match only {
        Some(list) => apis.extend(list.iter().map(|n| Api::namespaced(client.clone(), n))),
        None => match Api::<Pod>::all(client.clone()).list(&ListParams::default().limit(1)).await {
            Ok(_) => apis.push(Api::all(client.clone())),
            // No cluster-wide permission: ask namespace by namespace.
            Err(kube::Error::Api(e)) if e.code == 403 => apis.extend(namespaces(client).await?.iter().map(|n| Api::namespaced(client.clone(), n))),
            Err(e) => return Err(e.into()),
        },
    }
    let single = apis.len() == 1;
    let mut out = Vec::new();
    for api in apis {
        let mut params = ListParams::default().limit(500);
        loop {
            match api.list(&params).await {
                Ok(page) => {
                    out.extend(page.items.iter().map(pod_info));
                    match page.metadata.continue_.filter(|c| !c.is_empty()) {
                        Some(token) => params = params.continue_token(&token),
                        None => break,
                    }
                }
                Err(kube::Error::Api(e)) if e.code == 403 && !single => break,
                Err(e) => return Err(e.into()),
            }
        }
    }
    out.sort_by(|a, b| (&a.namespace, &a.name).cmp(&(&b.namespace, &b.name)));
    Ok(out)
}

#[derive(Debug, Serialize)]
pub struct NodeInfo {
    pub name: String,
    pub ready: bool,
    pub version: String,
    pub pool: String,
}

const POOL_LABELS: [&str; 5] = [
    "eks.amazonaws.com/nodegroup",
    "kubernetes.azure.com/agentpool",
    "cloud.google.com/gke-nodepool",
    "oci.oraclecloud.com/nodepool-name",
    "oke.oraclecloud.com/node.pool.name",
];

pub async fn nodes(client: &Client) -> anyhow::Result<Vec<NodeInfo>> {
    let list = Api::<Node>::all(client.clone()).list(&ListParams::default()).await?;
    Ok(list
        .items
        .into_iter()
        .map(|n| {
            let status = n.status.as_ref();
            NodeInfo {
                ready: status
                    .and_then(|s| s.conditions.as_ref())
                    .is_some_and(|c| c.iter().any(|c| c.type_ == "Ready" && c.status == "True")),
                version: status.and_then(|s| s.node_info.as_ref()).map(|i| i.kubelet_version.clone()).unwrap_or_default(),
                pool: POOL_LABELS
                    .iter()
                    .find_map(|k| n.metadata.labels.as_ref()?.get(*k).cloned())
                    .unwrap_or_default(),
                name: n.metadata.name.unwrap_or_default(),
            }
        })
        .collect())
}

/// One item per pod change (create, delete, restart, container change).
pub fn changes(client: Client, only: Option<Vec<String>>) -> futures::stream::BoxStream<'static, String> {
    let apis: Vec<Api<Pod>> = match only {
        Some(list) => list.iter().map(|n| Api::namespaced(client.clone(), n)).collect(),
        None => vec![Api::all(client)],
    };
    let streams = apis.into_iter().map(|api| {
        watcher(api, watcher::Config::default())
            .filter_map(|event| async move {
                match event {
                    Ok(watcher::Event::Apply(p)) => Some(format!("changed {}", p.metadata.name.unwrap_or_default())),
                    Ok(watcher::Event::Delete(p)) => Some(format!("deleted {}", p.metadata.name.unwrap_or_default())),
                    Ok(_) => None,
                    Err(e) => {
                        tracing::warn!("watch: {e}");
                        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                        None
                    }
                }
            })
            .boxed()
    });
    futures::stream::select_all(streams).boxed()
}
