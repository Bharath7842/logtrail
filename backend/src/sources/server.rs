//! Any Linux or Unix server: log files are read over SSH (or from this machine) and searched here.
//! Only paths that an admin configured can be read.
use crate::storage::database::{Db, parse_id};
use anyhow::{Context, bail};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::path::PathBuf;
use std::pin::Pin;
use std::process::Stdio;
use tokio::io::{AsyncBufRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};

pub const MAX_FILES: usize = 200;

/// For files read on this machine: never the app's own data (database, keys) or kernel folders.
/// The mock log folder is the one exception.
pub fn local_allowed(file: &std::path::Path, data_dir: &std::path::Path) -> bool {
    let Ok(real) = file.canonicalize() else { return false };
    if ["/proc", "/sys", "/dev"].iter().any(|p| real.starts_with(p)) {
        return false;
    }
    !real.starts_with(data_dir) || real.starts_with(data_dir.join("mock-server-logs"))
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    name: String,
    kind: String,
    host: String,
    port: i64,
    username: String,
    key_path: String,
    key_encrypted: String,
    log_paths: String,
    utc_offset: String,
}

impl From<Row> for Server {
    fn from(r: Row) -> Self {
        Server {
            id: parse_id(&r.id),
            name: r.name,
            kind: r.kind,
            host: r.host,
            port: r.port as i32,
            username: r.username,
            key_path: r.key_path,
            key_encrypted: STANDARD.decode(&r.key_encrypted).ok().filter(|k| !k.is_empty()),
            log_paths: serde_json::from_str(&r.log_paths).unwrap_or_default(),
            utc_offset: r.utc_offset,
        }
    }
}

pub async fn all(db: &Db) -> sqlx::Result<Vec<Server>> {
    let rows: Vec<Row> = sqlx::query_as("SELECT * FROM servers ORDER BY name").fetch_all(db).await?;
    Ok(rows.into_iter().map(Server::from).collect())
}

pub async fn find(db: &Db, id: uuid::Uuid) -> sqlx::Result<Option<Server>> {
    let row: Option<Row> = sqlx::query_as("SELECT * FROM servers WHERE id = $1")
        .bind(id.to_string())
        .fetch_optional(db)
        .await?;
    Ok(row.map(Server::from))
}

#[derive(Debug, Clone)]
pub struct Server {
    pub id: uuid::Uuid,
    pub name: String,
    /// "ssh" or "local"
    pub kind: String,
    pub host: String,
    pub port: i32,
    pub username: String,
    pub key_path: String,
    pub key_encrypted: Option<Vec<u8>>,
    pub log_paths: Vec<String>,
    pub utc_offset: String,
}

/// Host and user names must not be able to look like options or shell text.
pub fn check_name(value: &str, what: &str) -> anyhow::Result<()> {
    let ok = !value.is_empty() && !value.starts_with('-') && value.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:".contains(c));
    anyhow::ensure!(ok, "{what} may contain letters, digits, dot, dash and underscore only");
    Ok(())
}

pub fn check_path(path: &str) -> anyhow::Result<()> {
    let ok = path.starts_with('/') && !path.chars().any(char::is_control) && !path.split('/').any(|p| p == "..") && path.len() <= 500;
    anyhow::ensure!(ok, "\"{path}\" must be a full path without \"..\"");
    let folder = path.rsplit_once('/').map_or("", |(f, _)| f);
    anyhow::ensure!(
        !folder.contains(['*', '?', '[']),
        "Wildcards work in the file name only, like /var/log/app/*.log"
    );
    Ok(())
}

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// (folder, file name pattern) for a wildcard path.
fn split_pattern(path: &str) -> Option<(&str, &str)> {
    let (folder, name) = path.rsplit_once('/')?;
    name.contains(['*', '?', '[']).then_some((if folder.is_empty() { "/" } else { folder }, name))
}

fn find_args(path: &str) -> Vec<String> {
    match split_pattern(path) {
        Some((folder, name)) => ["-H", folder, "-maxdepth", "1", "-type", "f", "-name", name].map(String::from).to_vec(),
        None => ["-H", path, "-maxdepth", "3", "-type", "f"].map(String::from).to_vec(),
    }
}

pub struct Session<'a> {
    server: &'a Server,
    /// A key pasted into the app is written here for the life of the session only.
    temp_key: Option<PathBuf>,
    known_hosts: PathBuf,
    data_dir: PathBuf,
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        if let Some(k) = &self.temp_key {
            let _ = std::fs::remove_file(k);
        }
    }
}

impl<'a> Session<'a> {
    pub async fn open(server: &'a Server, key: Option<Vec<u8>>, data_dir: &std::path::Path) -> anyhow::Result<Session<'a>> {
        let mut session = Session {
            server,
            temp_key: None,
            known_hosts: data_dir.join("known_hosts"),
            data_dir: data_dir.to_path_buf(),
        };
        if server.kind == "ssh" {
            check_name(&server.host, "Host")?;
            check_name(&server.username, "User name")?;
            if let Some(mut key) = key {
                if !key.ends_with(b"\n") {
                    key.push(b'\n');
                }
                let path = data_dir.join(format!("key-{}", uuid::Uuid::new_v4()));
                let mut options = tokio::fs::OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                options.mode(0o600);
                let mut file = options.open(&path).await?;
                session.temp_key = Some(path);
                file.write_all(&key).await?;
                file.flush().await?;
            }
        }
        Ok(session)
    }

    fn ssh(&self, remote: String) -> Command {
        let mut c = Command::new("ssh");
        c.args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-C",
        ]);
        c.arg("-o").arg(format!("UserKnownHostsFile={}", self.known_hosts.display()));
        c.arg("-p").arg(self.server.port.to_string());
        if let Some(key) = self.temp_key.as_deref() {
            c.arg("-i").arg(key).args(["-o", "IdentitiesOnly=yes"]);
        } else if !self.server.key_path.is_empty() {
            c.arg("-i").arg(&self.server.key_path);
        }
        c.arg(format!("{}@{}", self.server.username, self.server.host)).arg(remote);
        c
    }

    fn command(&self, program: &str, args: &[String]) -> Command {
        let mut command = if self.server.kind == "local" {
            let mut c = Command::new(program);
            c.args(args);
            c
        } else {
            let line = std::iter::once(program.to_string())
                .chain(args.iter().map(|a| quote(a)))
                .collect::<Vec<_>>()
                .join(" ");
            self.ssh(line)
        };
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        command
    }

    /// Every readable file under the configured paths, with a warning for each path that had none.
    pub async fn files(&self) -> anyhow::Result<(Vec<String>, Vec<String>)> {
        let mut files = Vec::new();
        let mut warnings = Vec::new();
        for path in &self.server.log_paths {
            check_path(path)?;
            let out = tokio::time::timeout(std::time::Duration::from_secs(30), self.command("find", &find_args(path)).output())
                .await
                .context("listing files timed out")?
                .context("cannot run the command")?;
            // ssh itself exits with 255.
            if out.status.code() == Some(255) {
                bail!("SSH connection failed: {}", String::from_utf8_lossy(&out.stderr).trim());
            }
            let found: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(String::from).collect();
            if found.is_empty() {
                let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
                warnings.push(format!("No files at {path}{}", if why.is_empty() { String::new() } else { format!(": {why}") }));
            }
            files.extend(found);
        }
        if self.server.kind == "local" {
            files.retain(|f| local_allowed(std::path::Path::new(f), &self.data_dir));
        }
        files.sort();
        files.dedup();
        if files.len() > MAX_FILES {
            warnings.push(format!("Only the first {MAX_FILES} of {} files are searched", files.len()));
            files.truncate(MAX_FILES);
        }
        Ok((files, warnings))
    }

    /// Streams a file, unpacking .gz. `path` must come from `files()`.
    pub fn read(&self, path: &str) -> anyhow::Result<FileStream> {
        let (program, args): (&str, Vec<String>) = if path.ends_with(".gz") {
            ("gzip", vec!["-cd".into(), "--".into(), path.into()])
        } else {
            ("cat", vec!["--".into(), path.into()])
        };
        let mut child = self.command(program, &args).spawn().context("cannot run the command")?;
        let stdout = child.stdout.take().context("no output")?;
        Ok(FileStream {
            child,
            reader: Some(Box::pin(BufReader::with_capacity(64 * 1024, stdout))),
        })
    }
}

pub struct FileStream {
    child: Child,
    pub reader: Option<Pin<Box<dyn AsyncBufRead + Send>>>,
}

impl FileStream {
    /// Call after reading to the end; reports why the command failed, if it did.
    pub async fn finish(mut self) -> anyhow::Result<()> {
        let mut err = String::new();
        if let Some(stderr) = self.child.stderr.take() {
            stderr.take(2000).read_to_string(&mut err).await?;
        }
        let status = self.child.wait().await?;
        anyhow::ensure!(status.success(), "could not read the file: {}", err.trim());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_injection() {
        assert!(check_name("-oProxyCommand=x", "Host").is_err());
        assert!(check_name("a;rm -rf /", "Host").is_err());
        assert!(check_path("/var/log/../../etc/shadow").is_err());
        assert!(check_path("relative/x.log").is_err());
        assert!(check_path("/var/log/*/x.log").is_err());
        assert!(check_path("/var/log/app/*.log").is_ok());
        assert_eq!(quote("a'$(id)"), r"'a'\''$(id)'");
    }
}
