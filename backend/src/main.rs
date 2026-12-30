use logtrail::state::{AppState, Config};
use logtrail::{api, auth, cloud, crypto::Vault, storage::database};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// Without APP_SECRET_KEY, a key is made once and kept with the data.
/// Set the variable when several copies share one database.
fn secret_file(path: &std::path::Path) -> anyhow::Result<String> {
    use std::io::Write;
    if let Ok(key) = std::fs::read_to_string(path) {
        return Ok(key.trim().to_string());
    }
    let key = auth::new_token();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(key.as_bytes())?;
    Ok(key)
}

/// Windows gives full paths as \\?\C:\..., which a SQLite URL can't hold (the "?" starts its options);
/// the plain C:\... form means the same folder.
fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => path,
    }
}

/// Without STATIC_DIR, the screens are found where a download or a source checkout keeps them:
/// a "web" folder next to the program or in the current folder, or the built frontend.
fn screens() -> Option<PathBuf> {
    let next_to_program = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("web")));
    next_to_program
        .into_iter()
        .chain(["web", "frontend/out", "../frontend/out"].map(PathBuf::from))
        .find(|p| p.join("index.html").is_file())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Run by ssh as its password helper: print the server's password and stop.
    if std::env::var(logtrail::sources::server::ASKPASS_FLAG).as_deref() == Ok("1") {
        println!("{}", std::env::var(logtrail::sources::server::ASKPASS_SECRET).unwrap_or_default());
        return Ok(());
    }
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    let data_dir = PathBuf::from(env("DATA_DIR").unwrap_or_else(|| "data".into()));
    tokio::fs::create_dir_all(&data_dir).await?;
    let data_dir = plain(tokio::fs::canonicalize(&data_dir).await?);
    let db = database::connect(&env("DATABASE_URL").unwrap_or_else(|| database::sqlite_url(&data_dir))).await?;
    let vault = Vault::new(&match env("APP_SECRET_KEY") {
        Some(key) => key,
        None => secret_file(&data_dir.join("secret.key"))?,
    })?;
    auth::ensure_admin(&db, &env("APP_ADMIN_USER").unwrap_or_else(|| "admin".into()), env("APP_ADMIN_PASSWORD")).await?;

    let tls = env("TLS_CERT").zip(env("TLS_KEY"));
    let state = AppState {
        db,
        vault,
        cloud: Arc::new(cloud::Cloud {
            mock_url: cloud::mock::serve().await?,
            localhost_alias: env("KUBE_LOCALHOST_ALIAS"),
        }),
        config: Arc::new(Config {
            data_dir,
            max_concurrency: env("MAX_CONCURRENCY").and_then(|v| v.parse().ok()).filter(|n| *n > 0).unwrap_or(8),
            max_log_bytes: env("MAX_LOG_MB").and_then(|v| v.parse::<u64>().ok()).unwrap_or(200) * 1_048_576,
            ollama_url: env("OLLAMA_URL")
                .unwrap_or_else(|| "http://127.0.0.1:11434".into())
                .trim_end_matches('/')
                .to_string(),
            ollama_model: env("OLLAMA_MODEL"),
            claude_cli: env("CLAUDE_CLI").unwrap_or_else(|| "claude".into()),
            secure_cookies: tls.is_some() || env("SECURE_COOKIES").is_some(),
        }),
        jobs: Default::default(),
        failures: Default::default(),
    };
    let app = api::routes::router(state, env("STATIC_DIR").map(PathBuf::from).or_else(screens));
    let address: SocketAddr = env("BIND").unwrap_or_else(|| "127.0.0.1:8080".into()).parse()?;
    tracing::info!("listening on {address} ({})", if tls.is_some() { "https" } else { "http" });
    match tls {
        Some((cert, key)) => {
            let config = axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key).await?;
            axum_server::bind_rustls(address, config).serve(app.into_make_service()).await?;
        }
        None => axum::serve(tokio::net::TcpListener::bind(address).await?, app).await?,
    }
    Ok(())
}
