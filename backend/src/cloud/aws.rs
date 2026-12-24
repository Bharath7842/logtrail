//! EKS through the AWS SDK. The cluster token is a presigned STS request, as `aws eks get-token` makes.
use super::{Connection, DiscoveredCluster, NodePool, token_config};
use anyhow::Context;
use aws_config::{BehaviorVersion, Region, SdkConfig};
use aws_credential_types::provider::ProvideCredentials;
use aws_sigv4::http_request::{SignableBody, SignableRequest, SignatureLocation, SigningSettings, sign};
use aws_sigv4::sign::v4;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::time::{Duration, SystemTime};

async fn sdk(conn: &Connection) -> anyhow::Result<SdkConfig> {
    let region = Region::new(conn.region.clone());
    anyhow::ensure!(!conn.region.is_empty(), "Choose an AWS region");
    let mut loader = aws_config::defaults(BehaviorVersion::latest()).region(region.clone());
    if let Some(profile) = conn.opt("profile") {
        loader = loader.profile_name(profile);
    }
    if let (Some(id), Some(secret)) = (conn.opt("access_key_id"), conn.opt("secret_access_key")) {
        loader = loader.credentials_provider(aws_credential_types::Credentials::new(
            id,
            secret,
            conn.opt("session_token").map(String::from),
            None,
            "stored",
        ));
    }
    let base = loader.load().await;
    let Some(role) = conn.opt("role_arn") else { return Ok(base) };
    let mut assume = aws_config::sts::AssumeRoleProvider::builder(role)
        .session_name("log-search")
        .region(region.clone())
        .configure(&base);
    if let Some(ext) = conn.opt("external_id") {
        assume = assume.external_id(ext);
    }
    Ok(aws_config::defaults(BehaviorVersion::latest())
        .region(region)
        .credentials_provider(assume.build().await)
        .load()
        .await)
}

pub async fn identity(conn: &Connection) -> anyhow::Result<String> {
    let out = aws_sdk_sts::Client::new(&sdk(conn).await?)
        .get_caller_identity()
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("AWS sign-in failed: {}", aws_sdk_sts::error::DisplayErrorContext(e)))?;
    Ok(out.arn.unwrap_or_default())
}

fn api_error<E: std::error::Error + 'static>(e: E) -> anyhow::Error {
    anyhow::anyhow!("AWS EKS: {}", aws_sdk_eks::error::DisplayErrorContext(e))
}

async fn describe(client: &aws_sdk_eks::Client, name: &str) -> anyhow::Result<aws_sdk_eks::types::Cluster> {
    client
        .describe_cluster()
        .name(name)
        .send()
        .await
        .map_err(api_error)?
        .cluster
        .context("cluster not found")
}

pub async fn list_clusters(conn: &Connection) -> anyhow::Result<Vec<DiscoveredCluster>> {
    let client = aws_sdk_eks::Client::new(&sdk(conn).await?);
    let names: Vec<String> = client
        .list_clusters()
        .into_paginator()
        .items()
        .send()
        .collect::<Result<Vec<_>, _>>()
        .await
        .map_err(api_error)?;
    let mut out = Vec::new();
    for name in names {
        let c = describe(&client, &name).await?;
        out.push(DiscoveredCluster {
            endpoint: c.endpoint.clone().unwrap_or_default(),
            status: c.status.as_ref().map(|s| s.as_str().to_string()).unwrap_or_default(),
            details: serde_json::json!({}),
            name,
        });
    }
    Ok(out)
}

async fn token(sdk: &SdkConfig, region: &str, cluster: &str) -> anyhow::Result<String> {
    let creds = sdk.credentials_provider().context("no AWS credentials")?.provide_credentials().await?;
    let identity = creds.into();
    let mut settings = SigningSettings::default();
    settings.signature_location = SignatureLocation::QueryParams;
    settings.expires_in = Some(Duration::from_secs(60));
    let params = v4::SigningParams::builder()
        .identity(&identity)
        .region(region)
        .name("sts")
        .time(SystemTime::now())
        .settings(settings)
        .build()?
        .into();
    let url = format!("https://sts.{region}.amazonaws.com/?Action=GetCallerIdentity&Version=2011-06-15");
    let headers = [("x-k8s-aws-id", cluster)];
    let signable = SignableRequest::new("GET", &url, headers.into_iter(), SignableBody::Bytes(&[]))?;
    let (instructions, _) = sign(signable, &params)?.into_parts();
    let mut request = http::Request::builder().uri(&url).body(())?;
    instructions.apply_to_request_http1x(&mut request);
    Ok(format!("k8s-aws-v1.{}", URL_SAFE_NO_PAD.encode(request.uri().to_string())))
}

pub async fn kube_config(conn: &Connection, cluster: &DiscoveredCluster) -> anyhow::Result<kube::Config> {
    let sdk = sdk(conn).await?;
    let c = describe(&aws_sdk_eks::Client::new(&sdk), &cluster.name).await?;
    let ca = c.certificate_authority.and_then(|a| a.data).unwrap_or_default();
    let endpoint = c.endpoint.context("cluster has no endpoint yet")?;
    token_config(&endpoint, &ca, token(&sdk, &conn.region, &cluster.name).await?)
}

pub async fn node_pools(conn: &Connection, cluster: &DiscoveredCluster) -> anyhow::Result<Vec<NodePool>> {
    let client = aws_sdk_eks::Client::new(&sdk(conn).await?);
    let names: Vec<String> = client
        .list_nodegroups()
        .cluster_name(&cluster.name)
        .into_paginator()
        .items()
        .send()
        .collect::<Result<Vec<_>, _>>()
        .await
        .map_err(api_error)?;
    let mut out = Vec::new();
    for name in names {
        let Some(g) = client
            .describe_nodegroup()
            .cluster_name(&cluster.name)
            .nodegroup_name(&name)
            .send()
            .await
            .map_err(api_error)?
            .nodegroup
        else {
            continue;
        };
        out.push(NodePool {
            nodes: g.scaling_config.and_then(|s| s.desired_size).map(i64::from),
            status: g.status.map(|s| s.as_str().to_string()).unwrap_or_default(),
            version: g.version.unwrap_or_default(),
            machine: g.instance_types.unwrap_or_default().join(", "),
            name,
        });
    }
    Ok(out)
}
