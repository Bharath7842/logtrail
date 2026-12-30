//! A tiny Kubernetes API served on localhost, so the whole app can be tried with no cloud account.
//! It goes through the same client code as a real cluster.
use super::NodePool;
use axum::extract::{Path, Query};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{SecondsFormat, TimeDelta, Utc};
use serde_json::{Value, json};
use std::collections::HashMap;

/// (namespace, pod, deployment, hash, containers, node, restarts)
#[allow(clippy::type_complexity)]
const PODS: &[(&str, &str, &str, &str, &[&str], &str, i32)] = &[
    ("shop", "frontend-7f8d9c-x2k4p", "frontend", "7f8d9c", &["app"], "node-a", 0),
    ("shop", "backend-6d4c8b-q9w1z", "backend", "6d4c8b", &["app"], "node-a", 0),
    ("payments", "payment-8f7a2d-m3n5b", "payment", "8f7a2d", &["app", "proxy"], "node-b", 1),
    ("shop", "order-5c3b1a-t7y8u", "order", "5c3b1a", &["app"], "node-b", 0),
    ("shop", "database-9d8e2f-h6j2k", "database", "9d8e2f", &["postgres"], "node-c", 0),
    ("shop", "notify-4a1c7e-p0o9i", "notify", "4a1c7e", &["app"], "node-c", 0),
    ("mnp", "mnp-intake-3b9f1c-k2l8d", "mnp-intake", "3b9f1c", &["app"], "node-a", 0),
    ("mnp", "mnp-donor-operator-6e2a7d-r5t1w", "mnp-donor-operator", "6e2a7d", &["app"], "node-b", 0),
    (
        "mnp",
        "mnp-recipient-operator-1c8d4f-z3x7v",
        "mnp-recipient-operator",
        "1c8d4f",
        &["app"],
        "node-b",
        0,
    ),
    ("mnp", "mnp-clearinghouse-9a5e2b-q8w4e", "mnp-clearinghouse", "9a5e2b", &["app"], "node-c", 0),
    ("mnp", "mnp-network-4f7c3a-m1n6b", "mnp-network", "4f7c3a", &["app"], "node-c", 0),
];

/// The sample MNP project: the steps of a porting in order, as (pod, name, line has, script).
pub const MNP_PROJECT: &[(&str, &str, &str, &str)] = &[
    ("mnp/Deployment/mnp-intake", "Intake", "received", "Port request @id received"),
    ("mnp/Deployment/mnp-donor-operator", "Donor operator", "UPC issued", "Donor issued UPC for @id"),
    ("mnp/Deployment/mnp-donor-operator", "Donor operator", "approved", "Donor approved @id"),
    ("mnp/Deployment/mnp-donor-operator", "Donor operator", "rejected", "Donor rejected @id"),
    ("mnp/Deployment/mnp-clearinghouse", "Clearing house", "window set", "Port window set for @id"),
    (
        "mnp/Deployment/mnp-recipient-operator",
        "Recipient operator",
        "finished",
        "Porting completed for @id",
    ),
    ("mnp/Deployment/mnp-network", "Network", "routing updated", "Number routing updated for @id"),
];

/// (seconds ago, text)
pub fn lines(app: &str, container: &str, previous: bool) -> Vec<(i64, String)> {
    let mut out: Vec<(i64, String)> = Vec::new();
    for i in 0..60 {
        out.push((900 - i * 5, format!("INFO  {app} heartbeat ok seq={i} active=3")));
    }
    let mut add = |ago: i64, text: &str| out.push((ago, text.to_string()));
    match (app, container, previous) {
        ("frontend", _, false) => {
            add(312, "INFO  Request received txnId=898888377 reqId=req-41ac path=/checkout");
            add(311, "INFO  Request sent to backend txnId=898888377 reqId=req-41ac");
            add(200, "INFO  Request received txnId=555000111 reqId=req-77b0 path=/checkout");
            add(198, "INFO  Response 200 txnId=555000111");
        }
        ("backend", _, false) => {
            add(310, "INFO  Processing started txnId=898888377 reqId=req-41ac");
            add(309, "DEBUG calling payment with Authorization: Bearer abcdEFGH1234ijklMNOP5678");
            add(300, "ERROR Database query timed out after 5000 ms txnId=898888377 reqId=req-41ac");
            add(299, "java.sql.SQLTimeoutException: canceling statement due to user request");
            add(
                299,
                "    at org.postgresql.core.v3.QueryExecutorImpl.receiveErrorResponse(QueryExecutorImpl.java:2713)",
            );
            add(299, "    at com.shop.orders.OrderRepository.save(OrderRepository.java:88)");
            add(197, "INFO  Processing completed txnId=555000111");
        }
        ("payment", "app", false) => {
            add(305, "INFO  Validation successful txnId=898888377");
            add(304, "WARN  conn_timeout risk: bank gateway slow txnId=898888377");
            add(196, "INFO  Validation successful txnId=555000111");
        }
        ("payment", "app", true) => {
            add(1200, "ERROR Payment failed: connection refused to bank-gateway txnId=777000999");
            add(1199, "FATAL java.lang.OutOfMemoryError: Java heap space");
        }
        ("payment", "proxy", false) => {
            add(305, r#"{"level":"info","msg":"upstream ok","txnId":"898888377","status":200}"#);
        }
        ("database", _, false) => {
            add(301, "LOG:  duration: 5002.113 ms  statement: INSERT INTO orders (txn_id) VALUES ('898888377')");
            add(300, "WARNING:  canceling statement due to statement timeout");
        }
        ("notify", _, false) => add(100, "INFO  email queued order=O-2231"),
        // PRT-1001 completes; PRT-1002 is turned down by the donor operator.
        ("mnp-intake", _, false) => {
            add(
                620,
                "INFO  Port request received portingId=PRT-1001 msisdn=919800012345 user=agent.ravi donor=Airtel recipient=Jio",
            );
            add(618, "INFO  Request validated portingId=PRT-1001 docs=OK");
            add(
                260,
                "INFO  Port request received portingId=PRT-1002 msisdn=919811155555 user=agent.meena donor=Vi recipient=Airtel",
            );
            add(258, "INFO  Request validated portingId=PRT-1002 docs=OK");
        }
        ("mnp-donor-operator", _, false) => {
            add(615, "INFO  UPC issued portingId=PRT-1001 upc=UPC8842 donor=Airtel");
            add(590, "INFO  Eligibility checked portingId=PRT-1001 dues=0");
            add(585, "INFO  Port approved portingId=PRT-1001 answer=ACCEPT");
            add(520, "INFO  Subscriber deactivated portingId=PRT-1001");
            add(255, "INFO  UPC issued portingId=PRT-1002 upc=UPC9917 donor=Vi");
            add(240, "ERROR Port rejected portingId=PRT-1002 answer=REJECT reason=OUTSTANDING_DUES dues=1240");
        }
        ("mnp-recipient-operator", _, false) => {
            add(610, "INFO  Port-in order created portingId=PRT-1001 order=ORD-5521 recipient=Jio");
            add(605, "INFO  KYC verified portingId=PRT-1001 kyc=OK");
            add(515, "INFO  Subscriber activated portingId=PRT-1001 sim=8991000012345");
            add(500, "INFO  Porting finished portingId=PRT-1001 result=COMPLETED");
            add(252, "INFO  Port-in order created portingId=PRT-1002 order=ORD-5530 recipient=Airtel");
            add(238, "WARN  Port-in stopped portingId=PRT-1002 result=REJECTED_BY_DONOR");
        }
        ("mnp-clearinghouse", _, false) => {
            add(600, "INFO  Request forwarded to donor portingId=PRT-1001 ch=MCHA");
            add(580, "INFO  Port window set portingId=PRT-1001 window=2026-12-30T00:00");
            add(575, "INFO  Broadcast to operators portingId=PRT-1001");
            add(250, "INFO  Request forwarded to donor portingId=PRT-1002 ch=MCHA");
        }
        ("mnp-network", _, false) => {
            add(530, "INFO  Number routing updated portingId=PRT-1001 lrn=JIO-LRN-44");
            add(510, "INFO  HLR updated portingId=PRT-1001");
        }
        _ => {}
    }
    out.sort_by_key(|(ago, _)| std::cmp::Reverse(*ago));
    out
}

fn pod(p: &(&str, &str, &str, &str, &[&str], &str, i32)) -> Value {
    let (namespace, name, app, hash, containers, node, restarts) = *p;
    let started = (Utc::now() - TimeDelta::hours(6)).to_rfc3339_opts(SecondsFormat::Secs, true);
    json!({
        "apiVersion": "v1", "kind": "Pod",
        "metadata": {
            "name": name, "namespace": namespace, "labels": {"app": app, "pod-template-hash": hash},
            "ownerReferences": [{"apiVersion": "apps/v1", "kind": "ReplicaSet", "name": format!("{app}-{hash}"), "uid": name, "controller": true}]
        },
        "spec": {"nodeName": node, "containers": containers.iter().map(|c| json!({"name": c, "image": format!("registry.local/{app}:1.0")})).collect::<Vec<_>>()},
        "status": {"phase": "Running", "containerStatuses": containers.iter().map(|c| json!({
            "name": c, "ready": true, "restartCount": if *c == "app" { restarts } else { 0 }, "image": "x", "imageID": "x",
            "state": {"running": {"startedAt": started}}})).collect::<Vec<_>>()}
    })
}

fn list(kind: &str, items: Vec<Value>) -> Json<Value> {
    Json(json!({ "apiVersion": "v1", "kind": kind, "metadata": {"resourceVersion": "1"}, "items": items }))
}

fn status(code: StatusCode, message: &str) -> axum::response::Response {
    (
        code,
        Json(json!({"apiVersion":"v1","kind":"Status","status":"Failure","message":message,"reason":"BadRequest","code":code.as_u16()})),
    )
        .into_response()
}

async fn pods(namespace: Option<String>, q: HashMap<String, String>) -> axum::response::Response {
    if q.get("watch").is_some_and(|w| w == "true") {
        // Nothing changes in the mock: hold the watch open for a while, then end it.
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        return "".into_response();
    }
    let items = PODS.iter().filter(|p| namespace.as_deref().is_none_or(|n| n == p.0)).map(pod).collect();
    list("PodList", items).into_response()
}

async fn log(Path((namespace, name)): Path<(String, String)>, Query(q): Query<HashMap<String, String>>) -> axum::response::Response {
    let Some(p) = PODS.iter().find(|p| p.0 == namespace && p.1 == name) else {
        return status(StatusCode::NOT_FOUND, "pod not found");
    };
    let container = q.get("container").map_or(p.4[0], String::as_str);
    let previous = q.get("previous").is_some_and(|v| v == "true");
    if previous && !(p.6 > 0 && container == "app") {
        return status(StatusCode::BAD_REQUEST, "previous terminated container not found");
    }
    let since = q.get("sinceSeconds").and_then(|s| s.parse::<i64>().ok());
    let stamps = q.get("timestamps").is_some_and(|v| v == "true");
    let tail = q.get("tailLines").and_then(|s| s.parse::<usize>().ok());
    let now = Utc::now();
    let mut body: Vec<String> = lines(p.2, container, previous)
        .into_iter()
        .filter(|(ago, _)| since.is_none_or(|s| *ago <= s))
        .map(|(ago, text)| {
            if stamps {
                format!("{} {text}", (now - TimeDelta::seconds(ago)).to_rfc3339_opts(SecondsFormat::Nanos, true))
            } else {
                text
            }
        })
        .collect();
    if let Some(t) = tail {
        body.drain(..body.len().saturating_sub(t));
    }
    body.push(String::new());
    body.join("\n").into_response()
}

fn router() -> Router {
    Router::new()
        .route("/version", get(|| async { Json(json!({"major":"1","minor":"31","gitVersion":"v1.31.0-mock","gitCommit":"mock","gitTreeState":"clean","buildDate":"2026-01-01T00:00:00Z","goVersion":"go","compiler":"gc","platform":"linux/amd64"})) }))
        .route("/api/v1/namespaces", get(|| async {
            list("NamespaceList", ["default", "mnp", "payments", "shop"].iter().map(|n| json!({"metadata": {"name": n}})).collect())
        }))
        .route("/api/v1/nodes", get(|| async {
            list("NodeList", ["node-a", "node-b", "node-c"].iter().map(|n| json!({
                "metadata": {"name": n, "labels": {"eks.amazonaws.com/nodegroup": if *n == "node-c" { "data" } else { "general" }}},
                "status": {"allocatable": {"cpu": "4", "memory": "16Gi", "pods": "110"}, "conditions": [{"type": "Ready", "status": "True"}], "nodeInfo": {"kubeletVersion": "v1.31.0", "architecture":"amd64","bootID":"b","containerRuntimeVersion":"c","kernelVersion":"k","kubeProxyVersion":"p","machineID":"m","operatingSystem":"linux","osImage":"linux","systemUUID":"s"}}
            })).collect())
        }))
        .route("/apis/apps/v1/deployments", get(|| async {
            list("DeploymentList", PODS.iter().map(|p| json!({
                "metadata": {"namespace": p.0, "name": p.2}, "spec": {"replicas": 1, "selector": {}, "template": {}}, "status": {"readyReplicas": 1}
            })).collect())
        }))
        .route("/apis/apps/v1/statefulsets", get(|| async { list("StatefulSetList", vec![]) }))
        .route("/apis/apps/v1/daemonsets", get(|| async { list("DaemonSetList", vec![]) }))
        .route("/apis/batch/v1/jobs", get(|| async { list("JobList", vec![]) }))
        .route("/apis/batch/v1/cronjobs", get(|| async { list("CronJobList", vec![]) }))
        .route("/apis/metrics.k8s.io/v1beta1/nodes", get(|| async {
            list("NodeMetricsList", [("node-a", "900m", "6Gi"), ("node-b", "1400m", "9Gi"), ("node-c", "600m", "5Gi")].iter().map(|(n, cpu, memory)| json!({
                "metadata": {"name": n}, "usage": {"cpu": cpu, "memory": memory}
            })).collect())
        }))
        .route("/apis/metrics.k8s.io/v1beta1/pods", get(|| async {
            list("PodMetricsList", PODS.iter().enumerate().map(|(i, p)| json!({
                "metadata": {"namespace": p.0, "name": p.1},
                "containers": p.4.iter().map(|c| json!({"name": c, "usage": {"cpu": format!("{}m", 20 + i * 35 % 230), "memory": format!("{}Mi", 180 + i * 97 % 700)}})).collect::<Vec<_>>()
            })).collect())
        }))
        .route("/api/v1/events", get(|| async { list("EventList", vec![]) }))
        .route("/api/v1/pods", get(|Query(q): Query<HashMap<String, String>>| pods(None, q)))
        .route("/api/v1/namespaces/{namespace}/pods", get(|Path(n): Path<String>, Query(q): Query<HashMap<String, String>>| pods(Some(n), q)))
        .route("/api/v1/namespaces/{namespace}/pods/{name}/log", get(log))
        .route("/apis/authorization.k8s.io/v1/selfsubjectaccessreviews", post(|Json(mut body): Json<Value>| async move {
            body["status"] = json!({"allowed": true});
            (StatusCode::CREATED, Json(body))
        }))
}

/// Starts on a random localhost port and returns its address.
pub async fn serve() -> anyhow::Result<String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, router()).await {
            tracing::error!("mock cluster stopped: {e}");
        }
    });
    Ok(url)
}

pub fn node_pools() -> Vec<NodePool> {
    let pool = |name: &str, nodes, machine: &str| NodePool {
        name: name.into(),
        nodes: Some(nodes),
        status: "ACTIVE".into(),
        version: "1.31".into(),
        machine: machine.into(),
    };
    vec![pool("general", 2, "m6i.large"), pool("data", 1, "r6i.large")]
}

/// Writes log files for the mock server entry and returns the folder.
pub async fn write_server_logs(dir: &std::path::Path) -> anyhow::Result<std::path::PathBuf> {
    let folder = dir.join("mock-server-logs");
    tokio::fs::create_dir_all(&folder).await?;
    let now = Utc::now();
    let stamp = |ago: i64| (now - TimeDelta::seconds(ago)).format("%Y-%m-%d %H:%M:%S%.3f+00:00").to_string();
    let mut api = String::new();
    for i in 0..80 {
        api.push_str(&format!("{} INFO  legacy-api request ok id={i}\n", stamp(800 - i * 6)));
    }
    api.push_str(&format!("{} INFO  legacy-api received order txnId=898888377\n", stamp(308)));
    api.push_str(&format!(
        "{} ERROR legacy-api HTTP 503 from inventory txnId=898888377 password=hunter2\n",
        stamp(302)
    ));
    api.push_str(&format!("{} INFO  legacy-api done txnId=555000111\n", stamp(195)));
    tokio::fs::write(folder.join("api.log"), api).await?;
    let worker = format!(
        "{} INFO  worker picked job txnId=898888377\n{} INFO  worker finished job txnId=898888377\n",
        stamp(290),
        stamp(280)
    );
    tokio::fs::write(folder.join("worker.log"), worker).await?;
    Ok(folder)
}
