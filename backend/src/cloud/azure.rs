//! AKS through the Azure REST API with Entra ID tokens.
use super::{Connection, DiscoveredCluster, NodePool, http, json_or_error, str_at, token_config};
use anyhow::{Context, bail};
use base64::{Engine, engine::general_purpose::STANDARD};
use kube::config::{KubeConfigOptions, Kubeconfig};
use serde_json::Value;

const ARM: &str = "https://management.azure.com";
const API: &str = "api-version=2024-09-01";
/// The fixed Entra application id of the AKS API server.
const AKS_SERVER: &str = "6dae42f8-4368-4678-94ff-3960e28e3630";

/// `resource` is an app id or URL, without "/.default".
async fn token(conn: &Connection, resource: &str) -> anyhow::Result<String> {
    let client = http()?;
    let method = conn.opt("method").unwrap_or("client_secret");
    let response = match method {
        "managed_identity" => {
            let mut req = client
                .get("http://169.254.169.254/metadata/identity/oauth2/token")
                .header("Metadata", "true")
                .query(&[("api-version", "2018-02-01"), ("resource", resource)]);
            if let Some(id) = conn.opt("client_id") {
                req = req.query(&[("client_id", id)]);
            }
            req.send().await?
        }
        "client_secret" | "workload_identity" => {
            let tenant = id_part(conn.req("tenant_id")?)?;
            let scope = format!("{}/.default", resource.trim_end_matches('/'));
            let mut form = vec![
                ("grant_type", "client_credentials".to_string()),
                ("scope", scope),
                ("client_id", conn.req("client_id")?.to_string()),
            ];
            if method == "client_secret" {
                form.push(("client_secret", conn.req("client_secret")?.to_string()));
            } else {
                let file = std::env::var("AZURE_FEDERATED_TOKEN_FILE").context("AZURE_FEDERATED_TOKEN_FILE is not set")?;
                form.push(("client_assertion_type", "urn:ietf:params:oauth:client-assertion-type:jwt-bearer".into()));
                form.push(("client_assertion", tokio::fs::read_to_string(file).await?.trim().to_string()));
            }
            client
                .post(format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token"))
                .form(&form)
                .send()
                .await?
        }
        other => bail!("unknown Azure sign-in method {other}"),
    };
    let body = json_or_error(response, "Azure sign-in").await?;
    body["access_token"].as_str().map(String::from).context("Azure sent no token")
}

/// Ids go into URL paths, so only plain characters are allowed.
fn id_part(value: &str) -> anyhow::Result<&str> {
    anyhow::ensure!(
        value.chars().all(|c| c.is_ascii_alphanumeric() || "-_.()".contains(c)) && !value.contains(".."),
        "\"{value}\" is not a valid Azure id or name"
    );
    Ok(value)
}

async fn arm(conn: &Connection, method: reqwest::Method, url: &str) -> anyhow::Result<Value> {
    anyhow::ensure!(url.starts_with(ARM), "unexpected Azure URL");
    let mut req = http()?.request(method.clone(), url).bearer_auth(token(conn, ARM).await?);
    if method == reqwest::Method::POST {
        req = req.header("content-length", "0");
    }
    json_or_error(req.send().await?, "Azure request").await
}

fn base(conn: &Connection) -> anyhow::Result<String> {
    let sub = id_part(conn.req("subscription_id")?)?;
    Ok(match conn.opt("resource_group") {
        Some(rg) => format!(
            "{ARM}/subscriptions/{sub}/resourceGroups/{}/providers/Microsoft.ContainerService/managedClusters",
            id_part(rg)?
        ),
        None => format!("{ARM}/subscriptions/{sub}/providers/Microsoft.ContainerService/managedClusters"),
    })
}

pub async fn identity(conn: &Connection) -> anyhow::Result<String> {
    let sub = id_part(conn.req("subscription_id")?)?;
    let body = arm(conn, reqwest::Method::GET, &format!("{ARM}/subscriptions/{sub}?api-version=2022-12-01")).await?;
    Ok(format!("subscription {}", str_at(&body, "/displayName")))
}

pub async fn list_clusters(conn: &Connection) -> anyhow::Result<Vec<DiscoveredCluster>> {
    let mut url = format!("{}?{API}", base(conn)?);
    let mut out = Vec::new();
    loop {
        let body = arm(conn, reqwest::Method::GET, &url).await?;
        for c in body["value"].as_array().into_iter().flatten() {
            out.push(DiscoveredCluster {
                name: str_at(c, "/name").into(),
                endpoint: format!("https://{}", str_at(c, "/properties/fqdn")),
                status: str_at(c, "/properties/provisioningState").into(),
                details: serde_json::json!({ "id": str_at(c, "/id") }),
            });
        }
        match body["nextLink"].as_str() {
            Some(next) => url = next.to_string(),
            None => return Ok(out),
        }
    }
}

pub async fn kube_config(conn: &Connection, cluster: &DiscoveredCluster) -> anyhow::Result<kube::Config> {
    let id = str_at(&cluster.details, "/id");
    let body = arm(conn, reqwest::Method::POST, &format!("{ARM}{id}/listClusterUserCredential?{API}")).await?;
    let data = body["kubeconfigs"][0]["value"].as_str().context("Azure returned no kubeconfig")?;
    let kubeconfig = Kubeconfig::from_yaml(&String::from_utf8(STANDARD.decode(data)?)?)?;
    let uses_entra = kubeconfig
        .auth_infos
        .iter()
        .any(|a| a.auth_info.as_ref().is_some_and(|i| i.exec.is_some() || i.auth_provider.is_some()));
    if !uses_entra {
        // Local accounts: the file already holds a certificate or token.
        return Ok(kube::Config::from_custom_kubeconfig(kubeconfig, &KubeConfigOptions::default()).await?);
    }
    // Entra clusters expect kubelogin; fetch the same token directly instead.
    let c = kubeconfig
        .clusters
        .first()
        .and_then(|c| c.cluster.as_ref())
        .context("kubeconfig has no cluster")?;
    token_config(
        c.server.as_deref().context("kubeconfig has no server")?,
        c.certificate_authority_data.as_deref().unwrap_or_default(),
        token(conn, AKS_SERVER).await?,
    )
}

pub async fn node_pools(conn: &Connection, cluster: &DiscoveredCluster) -> anyhow::Result<Vec<NodePool>> {
    let id = str_at(&cluster.details, "/id");
    let body = arm(conn, reqwest::Method::GET, &format!("{ARM}{id}?{API}")).await?;
    Ok(body["properties"]["agentPoolProfiles"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| NodePool {
            name: str_at(p, "/name").into(),
            nodes: p["count"].as_i64(),
            status: str_at(p, "/provisioningState").into(),
            version: str_at(p, "/orchestratorVersion").into(),
            machine: str_at(p, "/vmSize").into(),
        })
        .collect())
}
