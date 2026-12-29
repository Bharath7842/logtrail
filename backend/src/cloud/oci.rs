//! OKE through the OCI REST API, with OCI's HTTP request signing done natively.
use super::{Connection, DiscoveredCluster, NodePool, http, str_at, token_config};
use anyhow::{Context, bail};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE},
};
use kube::config::Kubeconfig;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::DecodePrivateKey;
use rsa::signature::{SignatureEncoding, Signer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

struct Key {
    id: String,
    key: rsa::PrivateKey,
}

fn part<'a>(value: &'a str, what: &str) -> anyhow::Result<&'a str> {
    anyhow::ensure!(
        value.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:".contains(c)) && !value.contains(".."),
        "{what} is not valid"
    );
    Ok(value)
}

async fn credentials(conn: &Connection) -> anyhow::Result<Key> {
    let (tenancy, user, fingerprint, pem) = match conn.opt("method").unwrap_or("api_key") {
        "api_key" => (
            conn.req("tenancy_ocid")?.to_string(),
            conn.req("user_ocid")?.to_string(),
            conn.req("fingerprint")?.to_string(),
            conn.req("private_key")?.to_string(),
        ),
        "config_file" => {
            let path = match conn.opt("config_path") {
                Some(p) => p.to_string(),
                None => format!("{}/.oci/config", crate::home_dir().context("no home folder found")?),
            };
            let text = tokio::fs::read_to_string(&path).await.with_context(|| format!("cannot read {path}"))?;
            let profile = profile(&text, conn.opt("profile").unwrap_or("DEFAULT"));
            let get = |k: &str| profile.get(k).cloned().with_context(|| format!("OCI profile has no {k}"));
            let mut key_file = get("key_file")?;
            if let Some(rest) = key_file.strip_prefix("~/") {
                key_file = format!("{}/{rest}", crate::home_dir().context("no home folder found")?);
            }
            (
                get("tenancy")?,
                get("user")?,
                get("fingerprint")?,
                tokio::fs::read_to_string(&key_file).await.with_context(|| format!("cannot read {key_file}"))?,
            )
        }
        other => bail!("unknown OCI sign-in method {other}"),
    };
    let start = pem.find("-----BEGIN").context("private key must be in PEM form")?;
    let end = pem[start..].rfind("-----").map(|i| start + i + 5).context("private key is incomplete")?;
    let pem = &pem[start..end];
    let key = rsa::PrivateKey::from_pkcs8_pem(pem)
        .ok()
        .or_else(|| rsa::PrivateKey::from_pkcs1_pem(pem).ok())
        .context("cannot read the private key (encrypted keys are not supported)")?;
    Ok(Key {
        id: format!("{tenancy}/{user}/{fingerprint}"),
        key,
    })
}

fn profile(text: &str, name: &str) -> HashMap<String, String> {
    let mut current = String::new();
    let mut defaults = HashMap::new();
    let mut chosen = HashMap::new();
    for line in text.lines().map(str::trim) {
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = section.to_string();
        } else if let Some((k, v)) = line.split_once('=') {
            if current == "DEFAULT" {
                defaults.insert(k.trim().to_string(), v.trim().to_string());
            }
            if current == name {
                chosen.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    defaults.extend(chosen);
    defaults
}

/// Returns the Authorization and Date header values, plus the body headers that were signed.
fn signature(key: &Key, method: &str, host: &str, path_and_query: &str, body: Option<&[u8]>) -> (String, String, Vec<(&'static str, String)>) {
    let date = chrono::Utc::now().format("%a, %d %b %Y %H:%M:%S GMT").to_string();
    let mut signed = vec![
        ("date", date.clone()),
        ("(request-target)", format!("{} {path_and_query}", method.to_lowercase())),
        ("host", host.to_string()),
    ];
    let mut extra = Vec::new();
    if let Some(body) = body {
        extra.push(("content-length", body.len().to_string()));
        extra.push(("content-type", "application/json".to_string()));
        extra.push(("x-content-sha256", STANDARD.encode(Sha256::digest(body))));
        signed.extend(extra.iter().cloned());
    }
    let text = signed.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n");
    let names = signed.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(" ");
    let sig = SigningKey::<Sha256>::new(key.key.clone()).sign(text.as_bytes());
    let auth = format!(
        "Signature version=\"1\",keyId=\"{}\",algorithm=\"rsa-sha256\",headers=\"{names}\",signature=\"{}\"",
        key.id,
        STANDARD.encode(sig.to_bytes())
    );
    (auth, date, extra)
}

fn host(conn: &Connection) -> anyhow::Result<String> {
    anyhow::ensure!(!conn.region.is_empty(), "Choose an OCI region");
    Ok(format!("containerengine.{}.oraclecloud.com", part(&conn.region, "region")?))
}

async fn call(conn: &Connection, method: reqwest::Method, path: &str, body: Option<Vec<u8>>) -> anyhow::Result<(String, Option<String>)> {
    let key = credentials(conn).await?;
    let host = host(conn)?;
    let (auth, date, extra) = signature(&key, method.as_str(), &host, path, body.as_deref());
    let mut req = http()?
        .request(method, format!("https://{host}{path}"))
        .header("authorization", auth)
        .header("date", date);
    for (k, v) in extra {
        req = req.header(k, v);
    }
    if let Some(b) = body {
        req = req.body(b);
    }
    let res = req.send().await?;
    let status = res.status();
    let next = res.headers().get("opc-next-page").and_then(|v| v.to_str().ok()).map(String::from);
    let text = res.text().await?;
    if !status.is_success() {
        let short: String = text.chars().take(400).collect();
        bail!("OCI request failed ({status}): {short}");
    }
    Ok((text, next))
}

async fn list(conn: &Connection, path: String) -> anyhow::Result<Vec<Value>> {
    let mut out = Vec::new();
    let mut page: Option<String> = None;
    loop {
        let full = match &page {
            Some(p) => format!("{path}&page={}", urlencoding::encode(p)),
            None => path.clone(),
        };
        let (text, next) = call(conn, reqwest::Method::GET, &full, None).await?;
        out.extend(serde_json::from_str::<Vec<Value>>(&text)?);
        match next {
            Some(n) => page = Some(n),
            None => return Ok(out),
        }
    }
}

fn compartment(conn: &Connection) -> anyhow::Result<&str> {
    part(conn.opt("compartment_ocid").map_or_else(|| conn.req("tenancy_ocid"), Ok)?, "compartment OCID")
}

pub async fn identity(conn: &Connection) -> anyhow::Result<String> {
    // Listing is the cheapest signed call that proves the key works for this compartment.
    list(conn, format!("/20180222/clusters?compartmentId={}", compartment(conn)?)).await?;
    Ok(format!("OCI compartment {}", compartment(conn)?))
}

pub async fn list_clusters(conn: &Connection) -> anyhow::Result<Vec<DiscoveredCluster>> {
    let items = list(conn, format!("/20180222/clusters?compartmentId={}", compartment(conn)?)).await?;
    Ok(items
        .iter()
        .filter(|c| str_at(c, "/lifecycleState") != "DELETED")
        .map(|c| {
            let public = str_at(c, "/endpoints/publicEndpoint");
            let private = str_at(c, "/endpoints/privateEndpoint");
            DiscoveredCluster {
                name: str_at(c, "/name").into(),
                endpoint: format!("https://{}", if public.is_empty() { private } else { public }),
                status: str_at(c, "/lifecycleState").into(),
                details: json!({ "id": str_at(c, "/id") }),
            }
        })
        .collect())
}

/// The token `oci ce cluster generate-token` makes: a signed GET URL, base64 encoded.
async fn token(conn: &Connection, cluster_id: &str) -> anyhow::Result<String> {
    let key = credentials(conn).await?;
    let host = host(conn)?;
    let path = format!("/cluster_request/{}", part(cluster_id, "cluster OCID")?);
    let (auth, date, _) = signature(&key, "GET", &host, &path, None);
    let url = format!(
        "https://{host}{path}?authorization={}&date={}",
        urlencoding::encode(&auth),
        urlencoding::encode(&date)
    );
    Ok(URL_SAFE.encode(url))
}

pub async fn kube_config(conn: &Connection, cluster: &DiscoveredCluster) -> anyhow::Result<kube::Config> {
    let id = part(str_at(&cluster.details, "/id"), "cluster OCID")?;
    let (yaml, _) = call(
        conn,
        reqwest::Method::POST,
        &format!("/20180222/clusters/{id}/kubeconfig/content"),
        Some(b"{\"tokenVersion\":\"2.0.0\"}".to_vec()),
    )
    .await?;
    let kubeconfig = Kubeconfig::from_yaml(&yaml)?;
    let c = kubeconfig
        .clusters
        .first()
        .and_then(|c| c.cluster.as_ref())
        .context("kubeconfig has no cluster")?;
    token_config(
        c.server.as_deref().context("kubeconfig has no server")?,
        c.certificate_authority_data.as_deref().unwrap_or_default(),
        token(conn, id).await?,
    )
}

pub async fn node_pools(conn: &Connection, cluster: &DiscoveredCluster) -> anyhow::Result<Vec<NodePool>> {
    let id = part(str_at(&cluster.details, "/id"), "cluster OCID")?;
    let items = list(conn, format!("/20180222/nodePools?compartmentId={}&clusterId={id}", compartment(conn)?)).await?;
    Ok(items
        .iter()
        .map(|p| NodePool {
            name: str_at(p, "/name").into(),
            nodes: p.pointer("/nodeConfigDetails/size").and_then(Value::as_i64),
            status: str_at(p, "/lifecycleState").into(),
            version: str_at(p, "/kubernetesVersion").into(),
            machine: str_at(p, "/nodeShape").into(),
        })
        .collect())
}
