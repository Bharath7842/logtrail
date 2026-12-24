# logtrail

Follow one ID across your logs. Type a transaction ID, request ID or any text, and logtrail searches
Kubernetes pods on **AWS, Azure, GCP and Oracle Cloud** and log files on **any Linux server**, shows the
lines around each match, flags errors, and puts the events on one timeline.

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
