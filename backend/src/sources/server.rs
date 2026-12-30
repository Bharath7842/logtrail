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

pub const MAX_FILES: usize = 5000;
/// How many files one grep looks through when finding the files that have the ID.
pub const FILES_PER_GREP: usize = 25;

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
    #[sqlx(default)]
    owner_id: String,
    #[sqlx(default)]
    auth: String,
    #[sqlx(default)]
    passphrase_encrypted: String,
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
            owner_id: r.owner_id,
            auth: if r.auth.is_empty() { "key".into() } else { r.auth },
            passphrase_encrypted: STANDARD.decode(&r.passphrase_encrypted).ok().filter(|k| !k.is_empty()),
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
    /// Who added it; '' for servers added before servers had owners (the admin's).
    pub owner_id: String,
    /// "password" (sealed in key_encrypted) or "key" (servers added before passwords).
    pub auth: String,
    /// The key's passphrase, sealed; None when the key has none.
    pub passphrase_encrypted: Option<Vec<u8>>,
}

impl Server {
    /// Whether a project step may name this path: a configured log path, or a file in one. What is read is
    /// decided by `Session::files`, which lists only the configured paths.
    pub fn covers(&self, path: &str) -> bool {
        self.log_paths.iter().any(|p| {
            let folder = split_pattern(p).map_or(p.trim_end_matches('/'), |(folder, _)| folder);
            path == p || (check_path(path).is_ok() && path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/') || folder == "/"))
        })
    }

    pub fn uses_password(&self) -> bool {
        self.kind == "ssh" && self.auth == "password"
    }
}

/// ssh (and ssh-keygen) ask this program for the password or passphrase (OpenSSH 8.4 or later),
/// so it never shows in a process list.
fn askpass(c: &mut Command, secret: &str) {
    let me = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    c.env("SSH_ASKPASS", me)
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env("DISPLAY", std::env::var("DISPLAY").unwrap_or_else(|_| ":0".into()))
        .env(ASKPASS_FLAG, "1")
        .env(ASKPASS_SECRET, secret);
}

/// When ssh asks for the password, it runs this program again with these set, and it prints the password.
pub const ASKPASS_FLAG: &str = "LOGTRAIL_ASKPASS";
pub const ASKPASS_SECRET: &str = "LOGTRAIL_SSH_PASSWORD";

/// What a search asks the server's grep for: the searched values and how to match them.
pub struct GrepQuery {
    pub values: Vec<String>,
    pub regex: bool,
    pub ignore_case: bool,
    pub before: usize,
    pub after: usize,
}

impl GrepQuery {
    /// `text`: grep's -a, so a stray binary byte doesn't hide the lines (GNU grep; BusyBox has no -a).
    fn args(&self, file: &str, text: bool) -> Vec<String> {
        let mut args: Vec<String> = if text { vec!["-a".into()] } else { Vec::new() };
        self.how(&mut args);
        args.extend([
            "-B".to_string(),
            self.before.min(500).to_string(),
            "-A".to_string(),
            self.after.min(500).to_string(),
        ]);
        self.what(&mut args);
        args.extend(["--".to_string(), file.to_string()]);
        args
    }

    /// Arguments that only name the files with a match; grep stops reading each at its first one.
    fn list_args(&self, files: &[String], text: bool) -> Vec<String> {
        let mut args: Vec<String> = vec!["-l".into()];
        if text {
            args.push("-a".into());
        }
        self.how(&mut args);
        self.what(&mut args);
        args.push("--".into());
        args.extend(files.iter().cloned());
        args
    }

    fn how(&self, args: &mut Vec<String>) {
        args.push(if self.regex { "-E" } else { "-F" }.into());
        if self.ignore_case {
            args.push("-i".into());
        }
    }

    fn what(&self, args: &mut Vec<String>) {
        for v in &self.values {
            args.extend(["-e".to_string(), v.clone()]);
        }
    }
}

/// From the answer of `grep -l`: the files it named, and those it complained about.
/// If it failed without naming any file, all of them.
fn files_to_read(files: Vec<String>, stdout: &str, stderr: &str, code: Option<i32>) -> Vec<String> {
    let named: std::collections::HashSet<&str> = stdout.lines().collect();
    let failed = !matches!(code, Some(0 | 1));
    let blamed = |f: &String| stderr.contains(f.as_str());
    if failed && !files.iter().any(blamed) {
        return files;
    }
    files.into_iter().filter(|f| named.contains(f.as_str()) || blamed(f)).collect()
}

/// One step of the connection check, in plain words.
#[derive(serde::Serialize)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub message: String,
}

/// SSH's own words for the usual failures, turned into what to do about them.
pub fn plain_ssh_error(stderr: &str, password: bool) -> String {
    let e = stderr.trim();
    let lower = e.to_lowercase();
    let key_only = lower.contains("permission denied (publickey)");
    let what = if password && key_only {
        "This server takes only SSH keys, not passwords. Turn on PasswordAuthentication in /etc/ssh/sshd_config on the server."
    } else if password && lower.contains("permission denied") {
        "The server did not accept this user name and password."
    } else if lower.contains("incorrect passphrase") || lower.contains("bad passphrase") {
        "The key's passphrase is wrong, or the key has a passphrase and none was entered."
    } else if lower.contains("bad permissions") || lower.contains("unprotected private key") {
        "ssh refused the key file because other accounts on this machine could read it."
    } else if lower.contains("permission denied") {
        "The server did not accept the key for this user. Check the user name, and that the public key is in ~/.ssh/authorized_keys on the server."
    } else if lower.contains("could not resolve") || lower.contains("name or service not known") || lower.contains("nodename nor servname") {
        "The host name was not found. Check the spelling, or use the IP address."
    } else if lower.contains("connection refused") {
        "Nothing answers SSH on that host and port. Check the port and that sshd is running."
    } else if lower.contains("timed out") || lower.contains("no route to host") {
        "The server did not answer in time. A firewall or VPN may be in the way."
    } else if lower.contains("host key verification failed") || lower.contains("remote host identification has changed") {
        "The server's host key changed since the first connection. If the server was rebuilt, remove it here and add it again."
    } else if lower.contains("invalid format") || lower.contains("error in libcrypto") || lower.contains("load key") {
        "The private key could not be read. Paste the whole key, including the BEGIN and END lines, without a passphrase."
    } else {
        ""
    };
    match (what, e.is_empty()) {
        ("", true) => "SSH failed without saying why.".into(),
        ("", false) => format!("SSH failed: {e}"),
        (w, true) => w.into(),
        (w, false) => format!("{w} ({e})"),
    }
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

/// find's arguments for a configured path; with `minutes`, only files changed in that many minutes.
fn find_args(path: &str, minutes: Option<u64>) -> Vec<String> {
    let mut args = match split_pattern(path) {
        Some((folder, name)) => ["-H", folder, "-maxdepth", "1", "-type", "f", "-name", name].map(String::from).to_vec(),
        // In a folder, only names that end in .log: not app.log.1, app.log.swp or app.log.bkp. A path to one file is that file.
        None => ["-H", path, "-maxdepth", "3", "-type", "f", "(", "-path", path, "-o", "-name", "*.log", ")"]
            .map(String::from)
            .to_vec(),
    };
    if let Some(m) = minutes {
        args.extend(["-mmin".to_string(), format!("-{}", m.max(1))]);
    }
    args
}

/// What the server's grep can do, found out once per session.
#[derive(Clone, Copy)]
struct Tools {
    grep_text: bool,
    zgrep: bool,
}

pub struct Session<'a> {
    server: &'a Server,
    tools: tokio::sync::OnceCell<Tools>,
    /// A key pasted into the app is written here for the life of the session only.
    temp_key: Option<PathBuf>,
    /// The password, or the key's passphrase, given to ssh through this program as its password helper,
    /// never on the command line.
    password: Option<String>,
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
    /// `key` is the sealed secret opened: the password, or the private key. `passphrase` is the key's, if it has one.
    pub async fn open(server: &'a Server, key: Option<Vec<u8>>, passphrase: Option<String>, data_dir: &std::path::Path) -> anyhow::Result<Session<'a>> {
        let mut session = Session {
            server,
            tools: tokio::sync::OnceCell::new(),
            temp_key: None,
            password: None,
            known_hosts: data_dir.join("known_hosts"),
            data_dir: data_dir.to_path_buf(),
        };
        if server.kind == "ssh" {
            check_name(&server.host, "Host")?;
            check_name(&server.username, "User name")?;
            if server.uses_password() {
                let secret = key.context("The password for this server is missing; delete it and add it again")?;
                session.password = Some(String::from_utf8(secret).context("the saved password can't be read")?);
            } else if let Some(mut key) = key {
                if !key.ends_with(b"\n") {
                    key.push(b'\n');
                }
                let path = data_dir.join(format!("key-{}", uuid::Uuid::new_v4()));
                let mut options = tokio::fs::OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                options.mode(0o600);
                let mut file = options.open(&path).await?;
                session.temp_key = Some(path.clone());
                file.write_all(&key).await?;
                file.flush().await?;
                drop(file);
                // Windows' ssh refuses a key file that other accounts may read.
                #[cfg(windows)]
                {
                    let me = std::env::var("USERNAME").unwrap_or_default();
                    let _ = Command::new("icacls")
                        .arg(&path)
                        .args(["/inheritance:r", "/grant:r"])
                        .arg(format!("{me}:F"))
                        .output()
                        .await;
                }
                session.password = passphrase.filter(|p| !p.is_empty());
            }
        }
        Ok(session)
    }

    fn ssh(&self, remote: String) -> Command {
        let mut c = Command::new("ssh");
        if let Some(password) = &self.password {
            askpass(&mut c, password);
            c.args(["-o", "BatchMode=no", "-o", "NumberOfPasswordPrompts=1"]);
            if self.server.uses_password() {
                c.args(["-o", "PreferredAuthentications=password,keyboard-interactive", "-o", "PubkeyAuthentication=no"]);
            } else {
                // The helper only unlocks the key; the server is never sent a password.
                c.args([
                    "-o",
                    "PreferredAuthentications=publickey",
                    "-o",
                    "PasswordAuthentication=no",
                    "-o",
                    "KbdInteractiveAuthentication=no",
                ]);
            }
        } else {
            c.args(["-o", "BatchMode=yes"]);
        }
        c.args([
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

    /// Signs in and runs nothing but `true`, to check the host, port, user and key.
    pub async fn check(&self) -> Check {
        if let Some(problem) = self.key_problem().await {
            return Check {
                name: "Reach the server and sign in".into(),
                ok: false,
                message: problem,
            };
        }
        let run = tokio::time::timeout(std::time::Duration::from_secs(25), self.command("true", &[]).output()).await;
        let (ok, message) = match run {
            Err(_) => (false, "The server did not answer in time. A firewall or VPN may be in the way.".to_string()),
            Ok(Err(e)) => (false, format!("Could not run ssh on this machine: {e}. Install the OpenSSH client.")),
            Ok(Ok(out)) if out.status.success() => (true, format!("Signed in as {}.", self.server.username)),
            Ok(Ok(out)) => (false, plain_ssh_error(&String::from_utf8_lossy(&out.stderr), self.server.uses_password())),
        };
        Check {
            name: "Reach the server and sign in".into(),
            ok,
            message,
        }
    }

    /// Runs the fixed health script, which only reads, and gives its numbers.
    pub async fn health(&self) -> anyhow::Result<super::health::Health> {
        let run = self.command("sh", &["-c".into(), super::health::SCRIPT.into()]).output();
        let out = tokio::time::timeout(std::time::Duration::from_secs(25), run)
            .await
            .context("The server did not answer in time. It may be overloaded, or a firewall or VPN may be in the way.")?
            .context("Could not run the check. Install the OpenSSH client on the machine running logtrail")?;
        if self.server.kind == "ssh" && out.status.code() == Some(255) {
            bail!("{}", plain_ssh_error(&String::from_utf8_lossy(&out.stderr), self.server.uses_password()));
        }
        super::health::parse(&String::from_utf8_lossy(&out.stdout))
    }

    /// Opens the pasted key here first, so a wrong or missing passphrase is named as such
    /// (the server only ever says "permission denied").
    async fn key_problem(&self) -> Option<String> {
        let key = self.temp_key.as_deref()?;
        let mut c = Command::new("ssh-keygen");
        c.arg("-y").arg("-f").arg(key);
        match &self.password {
            Some(passphrase) => {
                askpass(&mut c, passphrase);
            }
            None => {
                c.args(["-P", ""]);
            }
        }
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true);
        let out = tokio::time::timeout(std::time::Duration::from_secs(10), c.output()).await.ok()?.ok()?;
        if out.status.success() {
            return None;
        }
        let err = String::from_utf8_lossy(&out.stderr).to_lowercase();
        Some(if err.contains("passphrase") && self.password.is_some() {
            "The key's passphrase is wrong.".into()
        } else if err.contains("passphrase") {
            "This key is protected by a passphrase. Enter it under Passphrase.".into()
        } else {
            "The private key could not be read. Paste the whole key, including the BEGIN and END lines.".into()
        })
    }

    /// Whether grep runs on the server (it does on any normal Linux).
    pub async fn grep_available(&self) -> bool {
        matches!(self.command("grep", &["-q".into(), "x".into(), "/dev/null".into()]).output().await, Ok(o) if o.status.code() == Some(1) || o.status.success())
    }

    /// grep exits 1 for "no match" and 2 for a bad option; 127 means the program is missing.
    async fn tools(&self) -> Tools {
        *self
            .tools
            .get_or_init(|| async {
                let code = |program: &'static str, args: &'static [&'static str]| async move {
                    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
                    self.command(program, &args).output().await.ok().and_then(|o| o.status.code())
                };
                Tools {
                    grep_text: code("grep", &["-a", "-q", "x", "/dev/null"]).await == Some(1),
                    zgrep: matches!(code("zgrep", &["-q", "x", "/dev/null"]).await, Some(0..=1)),
                }
            })
            .await
    }

    /// Every readable file under the configured paths, with the path it came from,
    /// and a warning for each path that had none. With `minutes`, only files changed since then.
    pub async fn files(&self, minutes: Option<u64>) -> anyhow::Result<(Vec<(String, String)>, Vec<String>)> {
        let mut files = Vec::new();
        let mut warnings = Vec::new();
        for path in &self.server.log_paths {
            check_path(path)?;
            let out = tokio::time::timeout(std::time::Duration::from_secs(30), self.command("find", &find_args(path, minutes)).output())
                .await
                .context("listing files timed out")?
                .context("cannot run the command")?;
            // ssh itself exits with 255.
            if out.status.code() == Some(255) {
                bail!("{}", plain_ssh_error(&String::from_utf8_lossy(&out.stderr), self.server.uses_password()));
            }
            let found: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(String::from).collect();
            if found.is_empty() {
                let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let recent = if minutes.is_some() { " changed in the time range" } else { "" };
                warnings.push(format!(
                    "No {}files{recent} at {path}{}",
                    if split_pattern(path).is_none() { ".log " } else { "" },
                    if why.is_empty() { String::new() } else { format!(": {why}") }
                ));
            }
            files.extend(found.into_iter().map(|f| (f, path.clone())));
        }
        if self.server.kind == "local" {
            files.retain(|(f, _)| local_allowed(std::path::Path::new(f), &self.data_dir));
        }
        files.sort();
        files.dedup_by(|a, b| a.0 == b.0);
        if files.len() > MAX_FILES {
            warnings.push(format!("Only the first {MAX_FILES} of {} files are searched", files.len()));
            files.truncate(MAX_FILES);
        }
        Ok((files, warnings))
    }

    /// Which of these files need reading: those with a searched value, found by one `grep -l` for all of them,
    /// and those grep could not read, so that reading them reports why. `files` must come from `files()`.
    pub async fn with_match(&self, files: &[String], query: &GrepQuery) -> anyhow::Result<Vec<String>> {
        let tools = self.tools().await;
        let (packed, plain): (Vec<String>, Vec<String>) = files.iter().cloned().partition(|f| f.ends_with(".gz"));
        let mut wanted = Vec::new();
        for (program, group) in [("grep", plain), ("zgrep", packed)] {
            if group.is_empty() {
                continue;
            }
            if program == "zgrep" && !tools.zgrep {
                wanted.extend(group);
                continue;
            }
            let out = tokio::time::timeout(
                std::time::Duration::from_secs(300),
                self.command(program, &query.list_args(&group, tools.grep_text)).output(),
            )
            .await;
            let Ok(out) = out else {
                // Too much for one go; each file then gets its own time.
                wanted.extend(group);
                continue;
            };
            let out = out.context("cannot run the command")?;
            let stderr = String::from_utf8_lossy(&out.stderr);
            if out.status.code() == Some(255) {
                bail!("{}", plain_ssh_error(&stderr, self.server.uses_password()));
            }
            wanted.extend(files_to_read(group, &String::from_utf8_lossy(&out.stdout), &stderr, out.status.code()));
        }
        Ok(wanted)
    }

    /// Streams only the lines of a file that have a searched value, with the lines around them,
    /// found by grep on the server (zgrep for .gz), so a large log is not copied. `path` must come from `files()`.
    pub async fn grep(&self, path: &str, query: &GrepQuery) -> anyhow::Result<FileStream> {
        let tools = self.tools().await;
        if path.ends_with(".gz") && !tools.zgrep {
            // No zgrep there: read the whole file instead.
            return self.read(path);
        }
        let program = if path.ends_with(".gz") { "zgrep" } else { "grep" };
        let mut child = self
            .command(program, &query.args(path, tools.grep_text))
            .spawn()
            .context("cannot run the command")?;
        let stdout = child.stdout.take().context("no output")?;
        // grep puts "--" between groups of lines that are not next to each other; they are not log lines.
        let (writer, reader) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            use tokio::io::AsyncBufReadExt;
            let mut lines = BufReader::with_capacity(64 * 1024, stdout).split(b'\n');
            let mut writer = writer;
            while let Ok(Some(line)) = lines.next_segment().await {
                if line == b"--" {
                    continue;
                }
                if writer.write_all(&line).await.is_err() || writer.write_all(b"\n").await.is_err() {
                    break;
                }
            }
        });
        Ok(FileStream {
            password: self.server.uses_password(),
            child,
            reader: Some(Box::pin(BufReader::new(reader))),
            no_match_ok: true,
        })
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
            password: self.server.uses_password(),
            child,
            reader: Some(Box::pin(BufReader::with_capacity(64 * 1024, stdout))),
            no_match_ok: false,
        })
    }
}

pub struct FileStream {
    child: Child,
    pub reader: Option<Pin<Box<dyn AsyncBufRead + Send>>>,
    /// grep exits with 1 when nothing matched, which is not a failure.
    no_match_ok: bool,
    password: bool,
}

impl FileStream {
    /// Call after reading to the end; reports why the command failed, if it did.
    pub async fn finish(mut self) -> anyhow::Result<()> {
        let mut err = String::new();
        if let Some(stderr) = self.child.stderr.take() {
            stderr.take(2000).read_to_string(&mut err).await?;
        }
        let status = self.child.wait().await?;
        if status.code() == Some(255) {
            bail!("{}", plain_ssh_error(&err, self.password));
        }
        let fine = status.success() || (self.no_match_ok && status.code() == Some(1));
        anyhow::ensure!(fine, "could not read the file: {}", err.trim());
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
        let mut s = Server::from(Row {
            id: String::new(),
            name: "s".into(),
            kind: "ssh".into(),
            host: "h".into(),
            port: 22,
            username: "u".into(),
            key_path: String::new(),
            key_encrypted: String::new(),
            log_paths: r#"["/var/log/app", "/opt/x/*.log"]"#.into(),
            utc_offset: "+00:00".into(),
            owner_id: String::new(),
            auth: String::new(),
            passphrase_encrypted: String::new(),
        });
        assert!(s.covers("/var/log/app") && s.covers("/var/log/app/a.log") && s.covers("/opt/x/*.log") && s.covers("/opt/x/a.log"));
        assert!(!s.covers("/var/log/apple/a.log") && !s.covers("/etc/passwd") && !s.covers("/var/log/app/../secret"));
        s.log_paths = vec!["/opt/x/*.log".into()];
        assert!(!s.covers("/var/log/app/a.log"));
        assert_eq!(quote("a'$(id)"), r"'a'\''$(id)'");
    }

    #[test]
    fn grep_and_find_arguments() {
        let q = GrepQuery {
            values: vec!["PRT-1".into(), "-x".into()],
            regex: false,
            ignore_case: true,
            before: 10,
            after: 900,
        };
        assert_eq!(
            q.args("/var/log/a.log", true),
            ["-a", "-F", "-i", "-B", "10", "-A", "500", "-e", "PRT-1", "-e", "-x", "--", "/var/log/a.log"]
        );
        assert_eq!(q.args("/var/log/a.log", false)[0], "-F");
        assert_eq!(
            q.list_args(&["/a.log".into(), "/b.log".into()], true),
            ["-l", "-a", "-F", "-i", "-e", "PRT-1", "-e", "-x", "--", "/a.log", "/b.log"]
        );
        let files = || vec!["/a.log".to_string(), "/b.log".to_string(), "/c.log".to_string()];
        assert_eq!(files_to_read(files(), "/b.log\n", "", Some(0)), ["/b.log"]);
        assert!(files_to_read(files(), "", "", Some(1)).is_empty());
        // One unreadable file is still read, so its error is shown; a failure that names no file rules nothing out.
        assert_eq!(
            files_to_read(files(), "/b.log\n", "grep: /c.log: Permission denied\n", Some(2)),
            ["/b.log", "/c.log"]
        );
        assert_eq!(files_to_read(files(), "", "killed", None), files());
        assert_eq!(
            find_args("/var/log/app/*.log", Some(90)),
            ["-H", "/var/log/app", "-maxdepth", "1", "-type", "f", "-name", "*.log", "-mmin", "-90"]
        );
        assert_eq!(
            find_args("/var/log/app", None),
            [
                "-H",
                "/var/log/app",
                "-maxdepth",
                "3",
                "-type",
                "f",
                "(",
                "-path",
                "/var/log/app",
                "-o",
                "-name",
                "*.log",
                ")"
            ]
        );
        assert!(plain_ssh_error("user@h: Permission denied (publickey).", false).starts_with("The server did not accept the key"));
        assert!(plain_ssh_error("user@h: Permission denied (publickey,password).", true).starts_with("The server did not accept this user name and password"));
        assert!(plain_ssh_error("user@h: Permission denied (publickey).", true).starts_with("This server takes only SSH keys"));
    }
}
