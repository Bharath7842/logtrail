//! A cluster counts as connected only when the API answers and pod logs can really be read.
use k8s_openapi::api::authorization::v1::{ResourceAttributes, SelfSubjectAccessReview, SelfSubjectAccessReviewSpec};
use k8s_openapi::api::core::v1::{Namespace, Pod};
use kube::Client;
use kube::api::{Api, ListParams, LogParams, PostParams};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub ok: bool,
    pub message: String,
}

impl Check {
    pub fn new(name: &'static str, result: Result<String, String>) -> Self {
        match result {
            Ok(message) => Self { name, ok: true, message },
            Err(message) => Self {
                name,
                ok: false,
                message: crate::masking::mask(&message).into_owned(),
            },
        }
    }
}

/// Says in plain words what went wrong talking to the API server, so the fix is clear.
pub fn plain(e: &kube::Error) -> String {
    if let kube::Error::Api(s) = e {
        return match s.code {
            401 => "the token was rejected (401): check that it is the full, current service-account token".into(),
            403 => format!("not allowed (403): {}", s.message),
            _ => format!("the API server answered {}: {}", s.code, s.message),
        };
    }
    let mut text = e.to_string();
    let mut source = std::error::Error::source(e);
    while let Some(s) = source {
        text.push_str(": ");
        text.push_str(&s.to_string());
        source = s.source();
    }
    let lower = text.to_lowercase();
    let hint = if [
        "certificate",
        "unknownissuer",
        "unknown issuer",
        "badsignature",
        "invalidcertificate",
        "notvalidforname",
    ]
    .iter()
    .any(|w| lower.contains(w))
    {
        "the CA certificate does not match the server's certificate"
    } else if ["timed out", "timeout", "elapsed"].iter().any(|w| lower.contains(w)) {
        "no answer from the endpoint (timed out): check the address, and that the network or firewall lets this machine reach it"
    } else if lower.contains("connection refused") {
        "the endpoint refused the connection: check the address and port"
    } else if ["dns", "lookup", "name or service not known", "nodename nor servname"]
        .iter()
        .any(|w| lower.contains(w))
    {
        "the endpoint's name could not be found: check the address"
    } else {
        return text;
    };
    format!("{hint} ({text})")
}

async fn allowed(client: &Client, namespace: Option<&str>, subresource: Option<&str>, verb: &str) -> Result<String, String> {
    let review = SelfSubjectAccessReview {
        spec: SelfSubjectAccessReviewSpec {
            resource_attributes: Some(ResourceAttributes {
                verb: Some(verb.into()),
                resource: Some("pods".into()),
                subresource: subresource.map(Into::into),
                namespace: namespace.map(Into::into),
                ..Default::default()
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    let out = Api::<SelfSubjectAccessReview>::all(client.clone())
        .create(&PostParams::default(), &review)
        .await
        .map_err(|e| plain(&e))?;
    if out.status.is_some_and(|s| s.allowed) {
        Ok(format!("allowed in {}", namespace.unwrap_or("all namespaces")))
    } else {
        Err(format!(
            "not allowed in {}; grant it with a Role or ClusterRole",
            namespace.unwrap_or("all namespaces")
        ))
    }
}

/// `namespaces` limits the checks for users or accounts that cannot see the whole cluster.
pub async fn test(client: &Client, namespaces: &[String]) -> Vec<Check> {
    let mut checks = Vec::new();
    let version = match client.apiserver_version().await {
        Ok(v) => Ok(format!("server {}", v.git_version)),
        // The server answered, so the network is fine; sign-in is checked next.
        Err(kube::Error::Api(s)) if s.code == 401 || s.code == 403 => Ok("the server answered".into()),
        Err(e) => Err(plain(&e)),
    };
    let reachable = version.is_ok();
    checks.push(Check::new("Kubernetes API reachable", version));
    if !reachable {
        return checks;
    }
    let first = namespaces.first().map(String::as_str);
    let listed = Api::<Namespace>::all(client.clone()).list(&ListParams::default().limit(500)).await;
    let rejected = matches!(&listed, Err(kube::Error::Api(e)) if e.code == 401);
    checks.push(Check::new(
        "Kubernetes sign-in",
        match &listed {
            Ok(l) => Ok(format!("{} namespaces visible", l.items.len())),
            Err(kube::Error::Api(e)) if e.code == 403 => Ok("signed in (cannot list namespaces)".into()),
            Err(e) => Err(plain(e)),
        },
    ));
    if rejected {
        return checks;
    }
    checks.push(Check::new("Permission to list pods", allowed(client, first, None, "list").await));
    checks.push(Check::new("Permission to read pod logs", allowed(client, first, Some("log"), "get").await));
    let api: Api<Pod> = match first {
        Some(n) => Api::namespaced(client.clone(), n),
        None => Api::all(client.clone()),
    };
    let pods = api.list(&ListParams::default().limit(20)).await;
    checks.push(Check::new(
        "Listing pods",
        pods.as_ref().map(|l| format!("{} pod(s) read", l.items.len())).map_err(plain),
    ));
    if let Ok(list) = pods {
        let target = list
            .items
            .iter()
            .find(|p| p.status.as_ref().and_then(|s| s.phase.as_deref()) == Some("Running"))
            .or(list.items.first());
        if let Some(pod) = target {
            let namespace = pod.metadata.namespace.clone().unwrap_or_default();
            let name = pod.metadata.name.clone().unwrap_or_default();
            let container = pod.spec.as_ref().and_then(|s| s.containers.first()).map(|c| c.name.clone());
            let result = Api::<Pod>::namespaced(client.clone(), &namespace)
                .logs(
                    &name,
                    &LogParams {
                        container,
                        tail_lines: Some(1),
                        ..Default::default()
                    },
                )
                .await
                .map(|_| format!("read a log line from {namespace}/{name}"))
                .map_err(|e| plain(&e));
            checks.push(Check::new("Reading a pod log", result));
        }
    }
    checks
}
