//! GKE through the Google REST API.
use super::{Connection, DiscoveredCluster, NodePool, http, json_or_error, str_at, token_config};
use anyhow::{Context, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::DecodePrivateKey;
use rsa::signature::{SignatureEncoding, Signer};
use serde_json::{Value, json};

const SCOPE: &str = "https://www.googleapis.com/auth/cloud-platform";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const GKE: &str = "https://container.googleapis.com/v1";

async fn service_account_token(key: &Value) -> anyhow::Result<String> {
    let email = key["client_email"].as_str().context("service account file has no client_email")?;
    let private = rsa::PrivateKey::from_pkcs8_pem(key["private_key"].as_str().context("service account file has no private_key")?)?;
    let now = chrono::Utc::now().timestamp();
    let header = URL_SAFE_NO_PAD.encode(json!({"alg": "RS256", "typ": "JWT"}).to_string());
    let claims = URL_SAFE_NO_PAD.encode(json!({"iss": email, "scope": SCOPE, "aud": TOKEN_URL, "iat": now, "exp": now + 3600}).to_string());
    let input = format!("{header}.{claims}");
    let signature = SigningKey::<sha2::Sha256>::new(private).sign(input.as_bytes());
    let jwt = format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()));
    let res = http()?
        .post(TOKEN_URL)
        .form(&[("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"), ("assertion", &jwt)])
        .send()
        .await?;
    access_token(res).await
}

async fn access_token(res: reqwest::Response) -> anyhow::Result<String> {
    let body = json_or_error(res, "Google sign-in").await?;
    body["access_token"].as_str().map(String::from).context("Google sent no token")
}

async fn token(conn: &Connection) -> anyhow::Result<String> {
    match conn.opt("method").unwrap_or("service_account") {
        "service_account" => service_account_token(&serde_json::from_str(conn.req("service_account_json")?).context("service account JSON is invalid")?).await,
        // Workload identity and attached service accounts.
        "metadata" => {
            let res = http()?
                .get("http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token")
                .header("Metadata-Flavor", "Google")
                .send()
                .await?;
            access_token(res).await
        }
        // The file written by `gcloud auth application-default login`, or GOOGLE_APPLICATION_CREDENTIALS.
        "adc" => {
            let path = std::env::var("GOOGLE_APPLICATION_CREDENTIALS")
                .ok()
                .or_else(|| {
                    // gcloud keeps it under %APPDATA% on Windows and ~/.config elsewhere.
                    std::env::var("APPDATA")
                        .ok()
                        .filter(|_| cfg!(windows))
                        .map(|a| format!("{a}/gcloud/application_default_credentials.json"))
                        .or_else(|| crate::home_dir().map(|h| format!("{h}/.config/gcloud/application_default_credentials.json")))
                })
                .context("GOOGLE_APPLICATION_CREDENTIALS is not set and no home folder was found")?;
            let file: Value = serde_json::from_str(&tokio::fs::read_to_string(&path).await.with_context(|| format!("cannot read {path}"))?)?;
            if file["type"] == "service_account" {
                return service_account_token(&file).await;
            }
            let field = |k: &str| file[k].as_str().map(String::from).with_context(|| format!("credentials file has no {k}"));
            let form = [
                ("grant_type", "refresh_token".to_string()),
                ("client_id", field("client_id")?),
                ("client_secret", field("client_secret")?),
                ("refresh_token", field("refresh_token")?),
            ];
            access_token(http()?.post(TOKEN_URL).form(&form).send().await?).await
        }
        other => bail!("unknown Google sign-in method {other}"),
    }
}

fn part(value: &str) -> anyhow::Result<&str> {
    anyhow::ensure!(
        value == "-" || value.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:".contains(c)) && !value.contains(".."),
        "\"{value}\" is not a valid Google id or name"
    );
    Ok(value)
}

async fn get(conn: &Connection, path: String) -> anyhow::Result<Value> {
    json_or_error(
        http()?.get(format!("{GKE}/{path}")).bearer_auth(token(conn).await?).send().await?,
        "GKE request",
    )
    .await
}

fn location(conn: &Connection) -> &str {
    conn.opt("location").unwrap_or(if conn.region.is_empty() { "-" } else { &conn.region })
}

pub async fn identity(conn: &Connection) -> anyhow::Result<String> {
    token(conn).await?;
    Ok(format!("project {}", conn.req("project_id")?))
}

pub async fn list_clusters(conn: &Connection) -> anyhow::Result<Vec<DiscoveredCluster>> {
    let body = get(
        conn,
        format!("projects/{}/locations/{}/clusters", part(conn.req("project_id")?)?, part(location(conn))?),
    )
    .await?;
    Ok(body["clusters"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| DiscoveredCluster {
            name: str_at(c, "/name").into(),
            endpoint: format!("https://{}", str_at(c, "/endpoint")),
            status: str_at(c, "/status").into(),
            details: json!({ "location": str_at(c, "/location") }),
        })
        .collect())
}

async fn describe(conn: &Connection, cluster: &DiscoveredCluster) -> anyhow::Result<Value> {
    let path = format!(
        "projects/{}/locations/{}/clusters/{}",
        part(conn.req("project_id")?)?,
        part(str_at(&cluster.details, "/location"))?,
        part(&cluster.name)?
    );
    get(conn, path).await
}

pub async fn kube_config(conn: &Connection, cluster: &DiscoveredCluster) -> anyhow::Result<kube::Config> {
    let c = describe(conn, cluster).await?;
    token_config(str_at(&c, "/endpoint"), str_at(&c, "/masterAuth/clusterCaCertificate"), token(conn).await?)
}

pub async fn node_pools(conn: &Connection, cluster: &DiscoveredCluster) -> anyhow::Result<Vec<NodePool>> {
    let c = describe(conn, cluster).await?;
    Ok(c["nodePools"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| NodePool {
            name: str_at(p, "/name").into(),
            nodes: p["initialNodeCount"].as_i64(),
            status: str_at(p, "/status").into(),
            version: str_at(p, "/version").into(),
            machine: str_at(p, "/config/machineType").into(),
        })
        .collect())
}
