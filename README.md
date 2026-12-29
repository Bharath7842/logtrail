# logtrail

Follow one ID across your logs. Type a transaction ID, request ID or any text, press **Trace**, and
logtrail shows which services it went through, hop by hop, and where it failed or stopped. It reads
Kubernetes pods on **AWS, Azure, GCP and Oracle Cloud** and log files on **any Linux server**.

Rust (Axum) backend, Next.js + shadcn screens, SQLite or Postgres. No AI and no Python.

## Start it

```bash
docker compose up -d --build
docker compose logs logtrail     # shows the first admin password, once
```

Open http://localhost:8080. To choose the password yourself, set `APP_ADMIN_PASSWORD` before the first start.

After the GitHub Actions build on `main` has passed, you can pull the image instead of building it:

```bash
docker login ghcr.io             # needed while the repository is private (token with read:packages)
docker run -d --name logtrail -p 127.0.0.1:8080:8080 -v logtrail-data:/data ghcr.io/bharath7842/logtrail:latest
docker logs logtrail
```

## Trace a transaction

1. Pick the log source: **Kubernetes pods** (cluster, namespace, pods) or **Server log files**.
2. Type the ID and the time range: **Since** 1 hour to 7 days ago, or **Around a time** (UTC) plus or minus some hours.
3. Press **Trace**. You get a status, one row per hop (time, hop, pod, outcome), the hops with no lines,
   the raw lines, and the lines within 2 seconds of any row you click.

**No sample data needed to learn it:** press **Try it with sample data** on the Trace screen.

### AWS profiles from your machine

To pick your own AWS CLI profiles (including temporary ones from a single sign-on tool) on the Trace screen,
share the folder with the container, read only:

```bash
docker run -d --name logtrail -p 127.0.0.1:8080:8080 -v logtrail-data:/data \
  -v ~/.aws:/home/logtrail/.aws:ro ghcr.io/bharath7842/logtrail:latest
```

With compose, add `- ~/.aws:/home/logtrail/.aws:ro` under `volumes`. The container runs as user 10001,
so on a Linux host that user must be able to read the files. When a temporary sign-in expires, sign in
again on your machine and press **Refresh pods**.

## Projects: set up once, search many times

1. Open **Projects**, press **New project**, give it a name and pick the cluster.
2. Press **Get pods**. Every pod of the cluster is listed; remove the ones you don't need and drag the rest into order.
3. Give each pod a **script**: the sentence shown after a search, like `User @user sent request for @id`.
   `@id` is what you searched, `@time` the time, `@count` the lines found, and any other `@name` takes
   `name=value` from that pod's log lines. When no line has it, a name ending in `id` (like `@portid`) shows what you
   searched and any other shows `-`. An empty script shows the line.
   **Load mock data** (Mock test screen) adds a sample **MNP porting** project: search `PRT-1001` (completed) or `PRT-1002`
   (rejected by the donor operator).
4. **Save project**. Every search in the project then shows one line per pod, in your order. To change it, edit and save again;
   **Get pods** adds new pods at the end.

## Flows: teach it your own hops

A flow is the path a request should take in your system. It is data, not code, so the same app works for
any project. Without one, logtrail lists the services that logged the ID, in time order.

- **Fastest way:** trace a good transaction with **Flow: No flow**, then press **Save as flow**.
- **Edit** on the **Flows** screen: a hop has a code, a name, a pod or file pattern and an optional message pattern.
- **Edit as JSON** for the rest. **Import** and **Export** share flows between installs.

| JSON field | Meaning |
|---|---|
| `applies_when` | pattern; the flow is picked automatically only for IDs whose lines match it |
| `hops[].service`, `message`, `exclude` | patterns for the pod or file name and the line |
| `hops[].optional`, `skipped_if` | do not report the hop as missing (always, or when another hop was seen) |
| `hops[].near` | for services that do not log the ID: `find` lines within `within_seconds` of the `anchors` hops |
| `outcomes[]` | `pattern` and `label` (use `$1` for the captured text) to show short outcomes |
| `rules[]` | `status` or `note`, `level` (`ok`, `warning`, `error`), `when` and `unless` conditions; the first matching status wins |
| `burst_seconds` | lines of one hop this close together become one row |

`backend/src/trace/sample_flow.json` is a complete example.

## Try it

1. **Mock test (no setup).** Sign in, open **Mock test**, press **Run mock test**. It searches a built-in
   mock cluster and mock server for `898888377` and checks the answers.
2. **Docker Desktop Kubernetes (real pods).** Turn Kubernetes on in Docker Desktop, then:

   ```bash
   kubectl --context docker-desktop apply -f deploy/sample-pods.yaml
   kubectl config view --raw --minify --context docker-desktop
   ```

   In **Clouds**, add a **Kubeconfig** connection and paste that output. Search for `898888377`.
   This output holds a cluster key: paste it only into your own logtrail.

## Connect real systems

| Where | What you enter | Access it needs |
|---|---|---|
| AWS EKS | region, then a profile, role or access key (or nothing to use the machine's role) | `eks:ListClusters`, `eks:DescribeCluster`, `eks:ListNodegroups`, `eks:DescribeNodegroup`, and a cluster access entry |
| Azure AKS | subscription, tenant, client ID and secret, or a managed / workload identity | AKS Cluster User role |
| Google GKE | project ID and a service account key, or workload identity | Kubernetes Engine Viewer, plus `pods/log` |
| Oracle OKE | compartment, then an API signing key or an OCI config file | use clusters in the compartment |
| Any server | host, user, SSH private key without passphrase, log paths | a read-only user |

Inside the cluster the account only needs `get`, `list`, `watch` on `pods`, `pods/log`, `namespaces`, `nodes`
(see the ClusterRole in `deploy/kubernetes.yaml`). **Test connection** checks sign-in, reachability, permissions
and really reads a log line; a cluster is not marked connected on cloud sign-in alone.

## Database

SQLite is the default and lives in the data volume. For Postgres set
`DATABASE_URL=postgres://user:password@host:5432/logtrail` (see `docker-compose.postgres.yml`).
Data is not copied from SQLite to Postgres when you switch.

## Settings

| Variable | Default | Meaning |
|---|---|---|
| `APP_ADMIN_USER`, `APP_ADMIN_PASSWORD` | `admin`, random | first account only |
| `APP_SECRET_KEY` | made once in the data folder | encrypts stored credentials; set it (32+ characters) with Postgres |
| `DATABASE_URL` | SQLite in `DATA_DIR` | |
| `TLS_CERT`, `TLS_KEY` | none | serve HTTPS |
| `SECURE_COOKIES` | off | set when HTTPS is handled in front of logtrail |
| `MAX_CONCURRENCY` | 8 | pod logs read at once |
| `MAX_LOG_MB` | 200 | most read from one log per search |

The compose file listens on your own machine only. Put HTTPS in front before others use it over a network.

## Limits

- A hop with no lines is not proof of failure: the logs may have rotated or the window may be too narrow.
- Kubernetes keeps only recent container logs (and one previous run). Older logs need a log store such as
  Loki or OpenSearch, which logtrail does not connect to yet.
- Plain servers must be Linux or Unix. Text logs only (`.gz` is unpacked). Wildcards work in file names, not folders.
- Error detection is rule based. An error near your ID is shown as a warning, not as your transaction failing.
- Run one copy of the app: search progress is held in memory.

## Develop

```bash
cd backend && cargo test && APP_ADMIN_PASSWORD=choose-a-long-one cargo run    # API on :8080
cd frontend && npm install && npm run dev                                     # screens on :3000
```
