# logtrail

Follow one ID across your logs. Type a transaction ID, request ID or any text, press **Trace**, and
logtrail shows which services it went through, hop by hop, and where it failed or stopped. It reads
Kubernetes pods on **AWS, Azure, GCP and Oracle Cloud** and log files on **any Linux server**.

Rust (Axum) backend, Next.js + shadcn screens, SQLite or Postgres. **Ask AI** (optional) explains a
search with a local Ollama model or Claude.

## Start it

logtrail runs only when you start it. It never starts again by itself after a reboot or a Docker restart.

```bash
scripts/start.sh   # starts it (builds the image the first time), waits until it is ready, prints the URL
scripts/stop.sh    # stops it; every cluster, project, user and search is kept
```

Without bash (for example in Windows PowerShell), the same two commands are `docker compose up -d --wait` and
`docker compose stop`. If you ran an older copy that started by itself, run `scripts/start.sh` once: it replaces
that container and keeps the data. Never use `docker compose down -v` (see *Upgrading safely*).

Open http://localhost:8080 and sign in as **admin** / **logtrail-admin**. These defaults come from
`docker-compose.yml`; set `APP_ADMIN_USER` and `APP_ADMIN_PASSWORD` before the first start to choose your own,
and change the password under **Account** before others use it. (Started without a password, logtrail makes a
random one and prints it once in its log.)

### Without Docker (Windows, macOS, Linux)

Every build on `main` makes ready-to-run zips: open the repository's **Actions** tab, pick the latest green
**build** run and download `logtrail-windows-x64`, `logtrail-macos-arm64` or `logtrail-linux-x64` under
**Artifacts**. (A version tag such as `v1.0.0` also puts them on the **Releases** page.) Unzip it, then:

- **Windows:** double-click `start.bat`.
- **macOS or Linux:** run `./start.sh`. On macOS, the first time, right-click the `logtrail` program, choose
  **Open** and confirm, because it isn't signed.

It opens on http://localhost:8080 with **admin** / **logtrail-admin**. Your data is kept in the `data` folder next to
the program, so keep that folder when you unzip a newer version. Stop it with Ctrl+C or by closing the window.
Clusters, projects and Trace work the same as in Docker. Reading log files on the same Windows machine isn't
supported; log files on other servers over SSH are, with Windows' built-in OpenSSH.

**From the source code** (no zip, no Docker). Install once:

- **Windows:** [Git](https://git-scm.com), [Node.js 22](https://nodejs.org) and Rust from [rustup.rs](https://rustup.rs)
  (when the Rust installer asks, let it install the Visual Studio C++ build tools). Open a new window afterwards.
- **macOS:** `xcode-select --install`, then Node.js 22 and Rust as above.

Then, in the cloned repository:

```bash
scripts\run.bat          # Windows (or double-click it)
scripts/run.sh           # macOS and Linux
```

The first start builds the screens and compiles the server, which takes a few minutes; later starts are quick.
After pulling new code, run it with `-Rebuild` (Windows) or `--rebuild` (macOS, Linux) so the screens are rebuilt
too. Data is kept in the `data` folder at the top of the repository, and it opens on http://localhost:8080 with
**admin** / **logtrail-admin**.

### Simple workflow

1. **Clusters**: enter the cluster's API server endpoint, CA certificate and a read-only service-account token.
   **Connect** checks it first (reachable, certificate, token, permission to read pod logs) and saves it only when
   every check passes. The page shows the kubectl commands that make the token.
   Or **Servers**: a Linux server over SSH (host, user, password or SSH key) and its log folders, checked the same way.
2. **Projects**: **New project**, pick the cluster and namespace and tick any server log folders, **Get pods and log
   files**, keep the ones you need, put them in order and write a script for each step.
3. **Trace**: pick the project and search any ID. **Edit pod order** there changes its pods and scripts.

### Users

The admin adds users on the **Users** page. Each user adds their own clusters and projects and sees only those and
their own search history; the admin sees everything. A user can add a cluster only with the endpoint, certificate
and token form; the other ways (kubeconfig, AWS/Azure/Google/Oracle sign-in) can use this machine's own role or
files, so they are for the admin.

After the GitHub Actions build on `main` has passed, you can pull the image instead of building it:

```bash
docker login ghcr.io             # needed while the repository is private (token with read:packages)
docker run -d --name logtrail -p 127.0.0.1:8080:8080 -v logtrail-data:/data ghcr.io/bharath7842/logtrail:latest
docker logs logtrail
```

## Upgrading safely

Your clusters, tokens, projects, users and history live in the data volume (`/data` in the container: the
`logtrail.db` SQLite file and `secret.key`, which decrypts the stored tokens). An upgrade replaces only the
container, so the data stays.

**Docker compose** (the volume is `logtrail-data` in `docker-compose.yml`):

```bash
# 1. Back up first: copies /data (database and secret.key) to ./logtrail-backup-<date>
docker compose stop logtrail && docker compose cp logtrail:/data ./logtrail-backup-$(date +%F) && docker compose start logtrail

# 2. Upgrade: get the new image and recreate the container; the volume is kept
docker compose pull && docker compose up -d      # or, when you build it yourself: git pull && docker compose up -d --build
```

> **Never run `docker compose down -v`** (or `docker volume rm` / `docker volume prune` on this volume): `-v`
> deletes the volume, and with it every cluster, project, user and search. A plain `docker compose down` is safe.

To restore a backup: `docker compose stop logtrail && docker compose cp ./logtrail-backup-<date>/. logtrail:/data && docker compose start logtrail`.

**Kubernetes** (`deploy/kubernetes.yaml`, data on the `logtrail-data` PersistentVolumeClaim):

```bash
# Back up first: copies /data out of the running pod
kubectl -n logtrail cp $(kubectl -n logtrail get pod -l app=logtrail -o name | cut -d/ -f2):/data ./logtrail-backup-$(date +%F)
# Upgrade: the new pod pulls :latest again and mounts the same claim
kubectl -n logtrail rollout restart deployment/logtrail && kubectl -n logtrail rollout status deployment/logtrail
```

> **Never delete the `logtrail-data` PersistentVolumeClaim** or the `logtrail` namespace, and don't run
> `kubectl delete -f deploy/kubernetes.yaml`: either removes the claim and its data. Re-applying the file with
> `kubectl apply` is safe. Keep the `APP_SECRET_KEY` in the `logtrail` secret unchanged, or stored tokens can't be read.

## Trace a transaction

1. On **Trace**, pick the project (see Projects below), type the ID and the time: 1 hour to 7 days ago, or
   **Around a time** (UTC) plus or minus some hours.
2. Press **Search**. You get a status (such as "error seen in mnp-donor-operator") and one row per step in your
   order, with the script's sentence; open a row to see its log lines. **Edit pod order** changes the project's pods and scripts.
3. With no project yet, Trace offers **New project**.
4. **All lines** shows every matching log line by pod, with downloads (TXT, JSON, CSV). **Options** sets the match
   (whole ID, part of text, regular expression), upper and lower case, and earlier container runs.

### AWS profiles from your machine

To use your own AWS CLI profiles (including temporary ones from a single sign-on tool) for an AWS connection,
share the folder with the container, read only:

```bash
docker run -d --name logtrail -p 127.0.0.1:8080:8080 -v logtrail-data:/data \
  -v ~/.aws:/home/logtrail/.aws:ro ghcr.io/bharath7842/logtrail:latest
```

With compose, add `- ~/.aws:/home/logtrail/.aws:ro` under `volumes`. The container runs as user 10001,
so on a Linux host that user must be able to read the files. When a temporary sign-in expires, sign in
again on your machine and press **Get pods** again.

## Ask AI: what happened, and when

After a search in **Trace**, open **Ask AI** and ask, for example, *What happened, and at what time?* The model starts
with the lines found, and logtrail also searches every log file and pod of that search for the other IDs on those lines
(like `corr=` or `requestId=`), because the real cause is often in a line without your ID. It only reads: it has no
tool that can change, delete or run anything, and it sees only logs that you may search.

*Build the steps from these logs* shows the steps as a card. Each one is checked against a real log line, and its time
comes from that line. **Use as project steps** saves them in the project; **Undo** puts the old ones back.

| Model | Log lines go to | Set up |
|---|---|---|
| Ollama `gpt-oss` | nowhere, it runs on your computer (about 13 GB of memory) | install Ollama, then `ollama pull gpt-oss:20b` |
| Claude Haiku 5.5 | Anthropic; passwords and tokens are hidden first, phone numbers are not | see below |

The Docker image has the `claude` program. Sign it in once with `scripts/claude-login.sh`, or by hand: run `claude setup-token` on your computer, put the token in
a file named `.env` next to `docker-compose.yml` as `CLAUDE_CODE_OAUTH_TOKEN=...`, and run `scripts/start.sh`. Keep that
file private. Everyone who can sign in to this logtrail then uses that Claude account. Without Docker, logtrail uses the
`claude` program that is installed and signed in on that computer.

An AI can be wrong. Check the times and files it names in **Log lines**.

## Projects: set up once, search many times

1. Open **Projects**, press **New project**, give it a name and pick the cluster (or **No cluster** when every step is
   on a Linux server). Tick the server log folders the request goes through.
2. Press **Get pods and log files**. Every pod of the cluster and each ticked log folder is listed; remove the ones you
   don't need and drag the rest into order. One project can mix pods and server log files.
3. Each row is a **step**. **Line has** picks the log line for the step (like `received`); leave it empty for any line
   with the ID. The **script** is the sentence shown when the step is found, like `Request @id received`;
   `@id` (or `@search`) becomes what you searched. The copy button gives a pod another step (one pod can log several steps).
4. **Save project**. Every search in the project then shows one row per step, in your order; open a row to see its log lines. To change it, edit and save again;
   **Get pods** adds new pods at the end.

### Fill the steps with Claude Code

In a project's setup, **Download skill** saves a `SKILL.md` that lists the project's pods and says what logtrail
needs. Put it in `.claude/skills/logtrail-steps/` in the repository with your services' code and ask Claude Code to
"use the logtrail-steps skill" (or paste the file as a prompt). It reads the log statements, puts the steps in order
and writes `logtrail-steps.json`:

```json
{ "version": 1, "project": "Orders", "steps": [
  { "pod": "order-service", "line_has": "ORDER_CREATED", "script": "Order @id created", "name": "Created" } ] }
```

**Import JSON** opens a pop-up where you upload that file or paste its text. It checks the JSON as you go and previews every step (OK, tidied, skipped or duplicate, and why); **Import** fills the steps once at least one is valid. It tidies what it reads: pod names match with or without namespace,
kind or the pod's hash suffix, `{id}`, `{{transactionId}}`, `${ID}` and the like become `@id`, `any line` means an
empty **Line has**, a `step` number sets the order, and repeated steps are dropped. Steps for pods that aren't in the
cluster are skipped and listed. Check the steps, then **Save project**.

## Linux servers over SSH

**Servers** adds a Linux server: a name, host, port, user name, then a password or an SSH private key with its
passphrase if it has one (stored encrypted), the log folders one per line (a folder, or a folder with a file pattern like `/var/log/order-service/*.log`) and the time zone of the log
times. **Connect** checks it before saving: it signs in, finds the log files and checks that grep is there. Each user
adds their own servers and sees only those; the admin sees all of them.

**Edit** changes a saved server and checks it again before saving. Leave the password or key empty to keep the saved
one; when the host, port, user or way to sign in changes, it has to be entered again. If you remove or rename a log
folder, logtrail names the projects that use it.

In a project's setup, **Search files** next to a log folder lists its files. Narrow them by file name or by text inside
the logs, take off the ones you don't need, and **Add only these** makes a step for each file left. This only changes
the project: logtrail never changes or deletes a file on the server.

When a project has server steps, logtrail runs `grep` on the server (`zgrep` for `.gz`, where it is installed) in
only the files changed within the search's time range, and brings back only the lines with the ID and the 10 lines
before and after, so large logs are not copied. With many files it first asks which ones have the ID, 25 files per
connection, and opens only those (up to 5000 files per server).

Trace looks in every log file of the servers a project uses, not only the ones its steps name, and lists the
files that have the ID: a step opens to its files, a file to its lines, and files outside the steps are folded below. Matches show as soon as each file is found, while the rest is still searched. Turn that off under **Options** to search only the steps' files. A search runs nothing else on the server: it lists files with `find` and reads
with `grep`, in the configured folders only. The server's host key is remembered on the first connect (in
`known_hosts` in the data folder) and a changed key is refused.

**Health** shows a Linux server's CPU, memory, disks, load, top processes and failed services as they are now. It runs one
fixed, read-only script over the same connection, needs no sudo and nothing installed, and stores nothing. Amber means
85% or more of the CPU, memory or a disk, a 5-minute load of 1 per core, or a failed service; red means 95%, or a load of 2 per core.
**Explain with AI** sends those numbers, with the names of processes, folders and services (never command lines), to the
model you pick, only when you press it. The AI can't run anything on the server.

**Sign in with** picks a password or an SSH key. A key keeps working when the user's password changes, and it can be
taken back by removing its line from `authorized_keys`. A password, or a key's passphrase, is handed to `ssh` through
logtrail itself as its password helper, so it is never on a command line. That needs OpenSSH 8.4 or later on the
machine running logtrail (the Docker image, current Linux and macOS, and Windows 11 have it); a key without a
passphrase works with any version. Connect opens the key first, so a wrong or missing passphrase is named as such.

Set up a user on the server like this:

```sh
sudo useradd -m logtrail
sudo usermod -aG adm logtrail         # adm can read /var/log on most systems

# With a password: set it, and password sign-in must be on (PasswordAuthentication yes in /etc/ssh/sshd_config)
sudo passwd logtrail
sudo systemctl reload sshd            # or: sudo systemctl reload ssh

# With a key: make one on your computer (add -N "" for no passphrase); paste logtrail_key in logtrail
ssh-keygen -t ed25519 -f logtrail_key -C logtrail
# and put logtrail_key.pub on the server
sudo -u logtrail mkdir -p -m 700 ~logtrail/.ssh
cat logtrail_key.pub | sudo -u logtrail tee -a ~logtrail/.ssh/authorized_keys
```

In **Download skill** and **Import JSON**, a server's log files go by `server name:log folder`, like
`orders-vm:/var/log/order-service/*.log`.

To try it on one machine, run a throwaway SSH server in Docker with a log line, then add it on **Servers** with host
`127.0.0.1`, port `2222`, user `logs`, password `try-it-123` and the folder `/var/log/app/*.log`:

```sh
docker run -d --name logtrail-ssh -p 127.0.0.1:2222:2222 -e USER_NAME=logs -e PASSWORD_ACCESS=true -e USER_PASSWORD=try-it-123 linuxserver/openssh-server
docker exec logtrail-ssh sh -c 'mkdir -p /var/log/app && echo "$(date -u +%FT%TZ) INFO Order ORD-1 received" > /var/log/app/order.log && chmod -R a+rX /var/log/app'
```

## Try it

1. **Docker Desktop Kubernetes (real pods).** Turn Kubernetes on in Docker Desktop, then:

   ```bash
   kubectl --context docker-desktop apply -f deploy/sample-pods.yaml
   kubectl config view --raw --minify --context docker-desktop
   ```

   In **Clusters** > **Advanced**, add a **Kubeconfig** connection and paste that output. Make a project on it and trace `898888377`.
   This output holds a cluster key: paste it only into your own logtrail.

## Connect real systems

**Any Kubernetes cluster** (EKS, AKS, GKE, OKE, local): the **Clusters** form takes the API server endpoint, the CA
certificate (base64 or PEM) and a service-account token. Run this once as a cluster admin to make a read-only
account with a long-lived token and print the three values:

```bash
kubectl create serviceaccount logtrail -n kube-system
kubectl apply -f - <<'YAML'
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRole
metadata:
  name: logtrail-read
rules:
  - apiGroups: [""]
    resources: ["pods", "pods/log", "namespaces", "nodes", "events"]
    verbs: ["get", "list", "watch"]
  - apiGroups: ["apps"]
    resources: ["deployments", "statefulsets", "daemonsets"]
    verbs: ["get", "list", "watch"]
  - apiGroups: ["batch"]
    resources: ["jobs", "cronjobs"]
    verbs: ["get", "list", "watch"]
  - apiGroups: ["metrics.k8s.io"]
    resources: ["pods", "nodes"]
    verbs: ["get", "list"]
YAML
kubectl create clusterrolebinding logtrail-read --clusterrole=logtrail-read --serviceaccount=kube-system:logtrail
kubectl apply -f - <<'YAML'
apiVersion: v1
kind: Secret
metadata:
  name: logtrail-token
  namespace: kube-system
  annotations:
    kubernetes.io/service-account.name: logtrail
type: kubernetes.io/service-account-token
YAML
kubectl config view --raw --minify -o jsonpath='{.clusters[0].cluster.server}'; echo                      # endpoint
kubectl config view --raw --minify -o jsonpath='{.clusters[0].cluster.certificate-authority-data}'; echo  # CA certificate
kubectl -n kube-system get secret logtrail-token -o jsonpath='{.data.token}' | base64 -d; echo             # token
```

### Cluster health

**Health** on the **Clusters** page shows how a cluster is now: pods by namespace (running, not ready, pending, failed,
completed), nodes with their CPU and memory, workloads, failed jobs, restarts of the last day and warnings of the last
hour. It only lists things in the Kubernetes API and stores nothing. A user limited to some namespaces sees only those pods.

Red means a pod that keeps crashing or can't start, a workload with no ready pod, a node that is not ready or is short of
memory, disk or process IDs, or a node that uses 95% of its CPU or memory. Amber means pods that failed, wait, are not
ready or restarted in the last hour, a container at 90% of its memory limit, a failed job, or a node that is cordoned,
uses 85%, or has 90% reserved. Workloads without a memory limit or health probe are listed as advice only.

What can't be read is listed under **Not checked**, never shown as fine. For an account made by an earlier version, run
only the `kubectl apply` with the `ClusterRole` above again: the token stays the same. Live CPU and memory also need
[metrics-server](https://github.com/kubernetes-sigs/metrics-server) in the cluster; without it, Health shows what is reserved.
**Explain with AI** sends the reading, with names and warning messages, to the model you pick, only when you press it.

The other ways, under **Advanced** on the Clusters page (admin only):

| Where | What you enter | Access it needs |
|---|---|---|
| AWS EKS | region, then a profile, role or access key (or nothing to use the machine's role) | `eks:ListClusters`, `eks:DescribeCluster`, `eks:ListNodegroups`, `eks:DescribeNodegroup`, and a cluster access entry |
| Azure AKS | subscription, tenant, client ID and secret, or a managed / workload identity | AKS Cluster User role |
| Google GKE | project ID and a service account key, or workload identity | Kubernetes Engine Viewer, plus `pods/log` |
| Oracle OKE | compartment, then an API signing key or an OCI config file | use clusters in the compartment |

Inside the cluster the account only needs `get`, `list`, `watch` on `pods`, `pods/log`, `namespaces`, `nodes`; the other
rules above are for **Health** and are optional
(see the ClusterRole in `deploy/kubernetes.yaml`). **Test connection** checks sign-in, reachability, permissions
and really reads a log line; a cluster is not marked connected on cloud sign-in alone.

## Test locally like a cloud cluster

AWS EKS and Oracle OKE connect with the same three values as any cluster: API server endpoint, CA certificate and a
read-only service-account token. A local cluster gives you those three values the same way, so if it works locally,
the only new thing on the cloud is the network path to the endpoint.

**With the Keycloak POC (main example).** The Keycloak POC runs its MNP pods on Kubernetes in the `kcpoc` namespace.

1. In the Keycloak POC, run `k8s/setup.sh`, then the script its README names to print the endpoint, CA certificate
   and token of its read-only account.
2. In logtrail, open **Clusters**, paste the three values and press **Connect**. Every check should pass.
3. **Projects** > **New project**: pick that cluster, namespace `kcpoc`, press **Get pods**, keep the five `mnp-*`
   pods in porting order and write a script per step.
4. Submit a porting in the Keycloak POC and search its porting ID on the **Trace** page.

**With the built-in kind cluster.** `scripts/mock-cluster.sh` (needs Docker, [kind](https://kind.sigs.k8s.io) and
kubectl) makes a cluster named `logtrail-mock` with MNP sample pods in `dev` and `qa`, a read-only service account
with a long-lived token, and prints the three values. It also joins a running logtrail container to the cluster's
network, so the endpoint `https://logtrail-mock-control-plane:6443` works from Docker; logtrail started with
`cargo run` uses `https://127.0.0.1:6445`. Search `PRT-2001` (completes) or `PRT-2002` (rejected) in `dev`.
Delete it with `scripts/mock-cluster.sh down`.

**On the real cloud**, make the token with the kubectl commands under *Connect real systems*, and take the other two
values from:

| Cloud | API server endpoint | CA certificate |
|---|---|---|
| AWS EKS | Console > EKS > your cluster > Overview > **API server endpoint**, or `aws eks describe-cluster --name NAME --query cluster.endpoint` | Same page, **Certificate authority**, or `aws eks describe-cluster --name NAME --query cluster.certificateAuthority.data` |
| Oracle OKE | Console > Kubernetes Clusters (OKE) > your cluster > **Kubernetes API public endpoint** (or private endpoint) | `certificate-authority-data` in the kubeconfig from `oci ce cluster create-kubeconfig` (the cluster's Access Cluster button shows the command) |

What a local test can't show is whether logtrail can reach the cloud endpoint: EKS needs public endpoint access (or
logtrail inside the VPC), and OKE a public endpoint (or logtrail in the same VCN). If **Connect** says the endpoint
did not answer, that is the network or a firewall, not the token.

## Database

SQLite is the default: one file, `/data/logtrail.db`, in the data volume (`logtrail-data` in docker compose, the
`logtrail-data` PersistentVolumeClaim in `deploy/kubernetes.yaml`). Clusters, encrypted tokens, projects, users and
search history live there, so they survive restarts and new images. Tokens and other secrets are encrypted with
`APP_SECRET_KEY` (made once in the data folder when not set). **History** keeps each user's latest 20 searches by
default; the admin changes the number there, and anyone can delete their own searches or clear them. For Postgres set
`DATABASE_URL=postgres://user:password@host:5432/logtrail` (see `docker-compose.postgres.yml`).
Data is not copied from SQLite to Postgres when you switch.

## Settings

| Variable | Default | Meaning |
|---|---|---|
| `APP_ADMIN_USER`, `APP_ADMIN_PASSWORD` | `admin`, `logtrail-admin` in docker compose (random otherwise) | first account only |
| `APP_SECRET_KEY` | made once in the data folder | encrypts stored credentials; set it (32+ characters) with Postgres |
| `DATABASE_URL` | SQLite in `DATA_DIR` | |
| `TLS_CERT`, `TLS_KEY` | none | serve HTTPS |
| `SECURE_COOKIES` | off | set when HTTPS is handled in front of logtrail |
| `MAX_CONCURRENCY` | 8 | pod logs read at once |
| `MAX_LOG_MB` | 200 | most read from one log per search |
| `OLLAMA_URL` | `http://127.0.0.1:11434` (this computer's Ollama in docker compose) | where Ollama answers, for Ask AI |
| `OLLAMA_MODEL` | none | one more Ollama model to offer besides `gpt-oss` |
| `CLAUDE_CODE_OAUTH_TOKEN` | none | signs Claude in, for Ask AI |
| `CLAUDE_CLI` | `claude` | path of the `claude` program |

The compose file listens on your own machine only. Put HTTPS in front before others use it over a network.

## Limits

- A hop with no lines is not proof of failure: the logs may have rotated or the window may be too narrow.
- Kubernetes keeps only recent container logs (and one previous run). Older logs need a log store such as
  Loki or OpenSearch, which logtrail does not connect to yet.
- Servers must be Linux or Unix with SSH, `find` and `grep`. Text logs only (`.gz` is unpacked). A folder reads only
  names ending in `.log`, not `app.log.1`, `app.log.swp` or `app.log.bkp`; add a pattern like `/var/log/app/*` for others. Wildcards work in
  file names, not folders. A regular-expression search reads the whole files, since grep's syntax differs.
- Error detection is rule based. An error near your ID is shown as a warning, not as your transaction failing.
- Run one copy of the app: search progress is held in memory.

## Develop

```bash
cd backend && cargo test && APP_ADMIN_PASSWORD=choose-a-long-one cargo run    # API on :8080
cd frontend && npm install && npm run dev                                     # screens on :3000
```
