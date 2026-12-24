//! The static pages carry a few inline scripts from the build. Each page's policy allows exactly
//! those, by hash, so injected script cannot run.
use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

fn policy(script_hashes: &[String]) -> String {
    format!(
        "default-src 'self'; script-src 'self' {}; style-src 'self' 'unsafe-inline'; img-src 'self' data:; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'",
        script_hashes.join(" ")
    )
}

fn inline_scripts(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find("<script") {
        rest = &rest[start..];
        let Some(open) = rest.find('>') else { break };
        let tag = &rest[..open];
        rest = &rest[open + 1..];
        let Some(end) = rest.find("</script>") else { break };
        if !tag.contains(" src=") && end > 0 {
            out.push(format!("'sha256-{}'", STANDARD.encode(Sha256::digest(&rest.as_bytes()[..end]))));
        }
        rest = &rest[end + 9..];
    }
    out
}

/// URL path ("/search/") to the policy for that page.
#[derive(Default)]
pub struct Policies(HashMap<String, HeaderValue>);

impl Policies {
    pub fn read(dir: &Path) -> Arc<Self> {
        let mut map = HashMap::new();
        let mut folders = vec![dir.to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "html") {
                    let Ok(html) = std::fs::read_to_string(&path) else { continue };
                    let Ok(value) = HeaderValue::from_str(&policy(&inline_scripts(&html))) else {
                        continue;
                    };
                    let url = format!("/{}", path.strip_prefix(dir).unwrap_or(&path).to_string_lossy());
                    if let Some(folder_url) = url.strip_suffix("index.html") {
                        map.insert(folder_url.to_string(), value.clone());
                    }
                    map.insert(url, value);
                }
            }
        }
        Arc::new(Self(map))
    }
}

pub async fn apply(State(policies): State<Arc<Policies>>, request: Request, next: Next) -> Response {
    let path = request.uri().path().to_string();
    let mut response = next.run(request).await;
    let is_page = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"));
    let value = match policies.0.get(&path).or_else(|| policies.0.get("/index.html")) {
        Some(v) if is_page => v.clone(),
        _ => HeaderValue::from_static("default-src 'self'; frame-ancestors 'none'"),
    };
    response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, value);
    response
}

#[cfg(test)]
mod tests {
    #[test]
    fn hashes_only_inline_scripts() {
        let found = super::inline_scripts(r#"<script src="a.js"></script><script>alert(1)</script><script id="x">b()</script>"#);
        assert_eq!(found.len(), 2);
        assert!(found[0].starts_with("'sha256-"));
    }
}
