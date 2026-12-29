//! One connection per cloud account. Every provider ends in the same thing: a Kubernetes client.
pub mod aws;
pub mod azure;
pub mod gcp;
pub mod mock;
pub mod oci;

use anyhow::{Context, bail};
use base64::{Engine, engine::general_purpose::STANDARD};
use kube::config::{AuthInfo, KubeConfigOptions, Kubeconfig};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone)]
pub struct Connection {
    pub provider: String,
    pub region: String,
    pub auth: Map<String, Value>,
    pub secrets: Map<String, Value>,
}

impl Connection {
    pub fn opt(&self, key: &str) -> Option<&str> {
        self.auth
            .get(key)
            .or_else(|| self.secrets.get(key))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
    pub fn req(&self, key: &str) -> anyhow::Result<&str> {
        self.opt(key).with_context(|| format!("\"{key}\" is required for this connection"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredCluster {
    pub name: String,
    pub endpoint: String,
    pub status: String,
    pub details: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodePool {
    pub name: String,
    pub nodes: Option<i64>,
    pub status: String,
    pub version: String,
    pub machine: String,
}

/// True when no kubeconfig was given and the app itself runs as a pod.
fn in_cluster(conn: &Connection) -> bool {
    conn.opt("kubeconfig").is_none() && conn.opt("path").is_none() && std::env::var_os("KUBERNETES_SERVICE_HOST").is_some()
}

/// Secrets are never echoed back; these names are split off and encrypted.
pub const SECRET_KEYS: &[&str] = &[
    "access_key_id",
    "secret_access_key",
    "session_token",
    "client_secret",
    "service_account_json",
    "private_key",
    "kubeconfig",
    "token",
];

/// A cluster given as its API server address, CA certificate and a service-account token.
/// The certificate may be the base64 that a kubeconfig holds, or the PEM text itself.
fn direct_config(conn: &Connection) -> anyhow::Result<kube::Config> {
    let endpoint = conn.opt("endpoint").context("Enter the API server endpoint")?;
    let ca = conn.opt("ca_certificate").context("Enter the CA certificate")?;
    let token = conn.opt("token").context("Enter the service-account token")?;
    let ca = if ca.starts_with("-----BEGIN") {
        STANDARD.encode(ca)
    } else {
        ca.split_whitespace().collect()
    };
    token_config(endpoint, &ca, token.to_string())
}

/// The host part of an endpoint, as the cluster's name.
fn host_of(endpoint: &str) -> String {
    let rest = endpoint.split_once("://").map_or(endpoint, |(_, r)| r);
    rest.split(['/', ':']).next().unwrap_or(rest).to_string()
}

pub fn http() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build()?)
}

pub async fn json_or_error(res: reqwest::Response, what: &str) -> anyhow::Result<Value> {
    let status = res.status();
    let text = res.text().await?;
    if !status.is_success() {
        let short: String = text.chars().take(400).collect();
        bail!("{what} failed ({status}): {}", crate::masking::mask(&short));
    }
    serde_json::from_str(&text).with_context(|| format!("{what} returned unreadable data"))
}

pub fn str_at<'a>(v: &'a Value, pointer: &str) -> &'a str {
    v.pointer(pointer).and_then(Value::as_str).unwrap_or_default()
}

/// A kube config for a public endpoint with a CA (base64 PEM) and a short-lived bearer token.
pub fn token_config(endpoint: &str, ca_base64: &str, token: String) -> anyhow::Result<kube::Config> {
    let url = if endpoint.contains("://") {
        endpoint.to_string()
    } else {
        format!("https://{endpoint}")
    };
    let mut config = kube::Config::new(url.parse().context("cluster endpoint is not a URL")?);
    anyhow::ensure!(config.cluster_url.scheme_str() == Some("https"), "cluster endpoint must use https");
    if !ca_base64.is_empty() {
        let pem = STANDARD.decode(ca_base64.trim()).context("cluster certificate is not base64")?;
        config.root_cert = Some(pem_to_der(&pem)?);
    }
    config.auth_info = AuthInfo {
        token: Some(token.into()),
        ..Default::default()
    };
    Ok(config)
}

fn pem_to_der(pem: &[u8]) -> anyhow::Result<Vec<Vec<u8>>> {
    let text = std::str::from_utf8(pem)?;
    let mut out = Vec::new();
    let mut body: Option<String> = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with("-----BEGIN") {
            body = Some(String::new());
        } else if line.starts_with("-----END") {
            if let Some(b) = body.take() {
                out.push(STANDARD.decode(b)?);
            }
        } else if let Some(b) = body.as_mut() {
            b.push_str(line);
        }
    }
    anyhow::ensure!(!out.is_empty(), "no certificate found");
    Ok(out)
}

async fn kubeconfig_of(conn: &Connection) -> anyhow::Result<Kubeconfig> {
    if let Some(text) = conn.opt("kubeconfig") {
        return Ok(Kubeconfig::from_yaml(text)?);
    }
    match conn.opt("path") {
        Some(p) => Ok(Kubeconfig::read_from(p)?),
        None => Ok(Kubeconfig::read()?),
    }
}

pub struct Cloud {
    /// Address of the built-in mock Kubernetes API.
    pub mock_url: String,
    /// Inside Docker, a kubeconfig that points at localhost must use the host's name instead.
    pub localhost_alias: Option<String>,
}

impl Cloud {
    /// Proves the cloud credentials work and says who they belong to.
    pub async fn authenticate(&self, conn: &Connection) -> anyhow::Result<String> {
        match conn.provider.as_str() {
            "aws" => aws::identity(conn).await,
            "azure" => azure::identity(conn).await,
            "gcp" => gcp::identity(conn).await,
            "oci" => oci::identity(conn).await,
            "kubeconfig" if in_cluster(conn) => Ok("the cluster logtrail runs in".into()),
            "kubeconfig" => {
                let k = kubeconfig_of(conn).await?;
                Ok(format!("kubeconfig with {} context(s)", k.contexts.len()))
            }
            "k8s" => {
                // The fields are checked here; reaching the cluster is what Test connection checks.
                direct_config(conn)?;
                Ok(format!("API server {}", host_of(conn.req("endpoint")?)))
            }
            "mock" => Ok("built-in mock data".into()),
            other => bail!("unknown provider {other}"),
        }
    }

    pub async fn list_clusters(&self, conn: &Connection) -> anyhow::Result<Vec<DiscoveredCluster>> {
        match conn.provider.as_str() {
            "aws" => aws::list_clusters(conn).await,
            "azure" => azure::list_clusters(conn).await,
            "gcp" => gcp::list_clusters(conn).await,
            "oci" => oci::list_clusters(conn).await,
            "k8s" => Ok(vec![DiscoveredCluster {
                name: conn
                    .opt("cluster_name")
                    .map_or_else(|| conn.req("endpoint").map(host_of), |n| Ok(n.to_string()))?,
                endpoint: conn.req("endpoint")?.to_string(),
                status: "ACTIVE".into(),
                details: serde_json::json!({}),
            }]),
            "kubeconfig" if in_cluster(conn) => Ok(vec![DiscoveredCluster {
                name: "this-cluster".into(),
                endpoint: String::new(),
                status: "ACTIVE".into(),
                details: serde_json::json!({}),
            }]),
            "kubeconfig" => {
                let k = kubeconfig_of(conn).await?;
                let only = conn.opt("context");
                Ok(k.contexts
                    .iter()
                    .filter(|c| only.is_none_or(|o| o == c.name))
                    .map(|c| {
                        let cluster_name = c.context.as_ref().map(|x| x.cluster.clone()).unwrap_or_default();
                        let endpoint = k
                            .clusters
                            .iter()
                            .find(|n| n.name == cluster_name)
                            .and_then(|n| n.cluster.as_ref()?.server.clone())
                            .unwrap_or_default();
                        DiscoveredCluster {
                            name: c.name.clone(),
                            endpoint,
                            status: "ACTIVE".into(),
                            details: serde_json::json!({ "context": c.name }),
                        }
                    })
                    .collect())
            }
            "mock" => Ok(vec![DiscoveredCluster {
                name: "mock-cluster".into(),
                endpoint: self.mock_url.clone(),
                status: "ACTIVE".into(),
                details: serde_json::json!({}),
            }]),
            other => bail!("unknown provider {other}"),
        }
    }

    /// Tokens are created on demand and never stored.
    pub async fn client(&self, conn: &Connection, cluster: &DiscoveredCluster) -> anyhow::Result<kube::Client> {
        let mut config = match conn.provider.as_str() {
            "aws" => aws::kube_config(conn, cluster).await?,
            "azure" => azure::kube_config(conn, cluster).await?,
            "gcp" => gcp::kube_config(conn, cluster).await?,
            "oci" => oci::kube_config(conn, cluster).await?,
            "kubeconfig" if in_cluster(conn) => kube::Config::incluster()?,
            "kubeconfig" => {
                let options = KubeConfigOptions {
                    context: Some(cluster.name.clone()),
                    ..Default::default()
                };
                let mut config = kube::Config::from_custom_kubeconfig(kubeconfig_of(conn).await?, &options).await?;
                if let Some(alias) = &self.localhost_alias {
                    let url = config.cluster_url.to_string();
                    let moved = url
                        .replacen("//127.0.0.1", &format!("//{alias}"), 1)
                        .replacen("//localhost", &format!("//{alias}"), 1);
                    config.cluster_url = moved.parse()?;
                }
                config
            }
            "k8s" => direct_config(conn)?,
            "mock" => kube::Config::new(self.mock_url.parse()?),
            other => bail!("unknown provider {other}"),
        };
        if conn.provider == "k8s" {
            config = self.local(config)?;
        }
        self.finish(config)
    }

    /// Inside Docker, an address on this machine must use the host's name instead.
    fn local(&self, mut config: kube::Config) -> anyhow::Result<kube::Config> {
        if let Some(alias) = &self.localhost_alias {
            let url = config.cluster_url.to_string();
            let moved = url
                .replacen("//127.0.0.1", &format!("//{alias}"), 1)
                .replacen("//localhost", &format!("//{alias}"), 1);
            config.cluster_url = moved.parse()?;
        }
        Ok(config)
    }

    fn finish(&self, mut config: kube::Config) -> anyhow::Result<kube::Client> {
        config.connect_timeout = Some(std::time::Duration::from_secs(15));
        // Watches and followed logs stay quiet for long periods.
        config.read_timeout = Some(std::time::Duration::from_secs(295));
        Ok(kube::Client::try_from(config)?)
    }

    pub async fn node_pools(&self, conn: &Connection, cluster: &DiscoveredCluster) -> anyhow::Result<Vec<NodePool>> {
        match conn.provider.as_str() {
            "aws" => aws::node_pools(conn, cluster).await,
            "azure" => azure::node_pools(conn, cluster).await,
            "gcp" => gcp::node_pools(conn, cluster).await,
            "oci" => oci::node_pools(conn, cluster).await,
            "mock" => Ok(mock::node_pools()),
            // A plain kubeconfig has no cloud API to ask; the node list still works.
            _ => Ok(Vec::new()),
        }
    }
}
