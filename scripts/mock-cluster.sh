#!/usr/bin/env bash
# A local Kubernetes cluster that logtrail connects to exactly as it does to AWS EKS or Oracle OKE:
# an API server endpoint, its CA certificate and a read-only service-account token.
# It runs MNP porting sample pods in two namespaces, dev and qa.
#
#   scripts/mock-cluster.sh        create it (or reuse it) and print the three values
#   scripts/mock-cluster.sh down   delete it
#
# Needs Docker, kind (https://kind.sigs.k8s.io) and kubectl.
set -euo pipefail

NAME="${CLUSTER_NAME:-logtrail-mock}"
PORT="${API_PORT:-6445}"
CTX="kind-$NAME"
IMAGE="busybox:1.36"

case "${1:-up}" in
  down) kind delete cluster --name "$NAME"; exit 0 ;;
  up) ;;
  *) echo "usage: $0 [up|down]" >&2; exit 1 ;;
esac

for tool in docker kind kubectl; do
  command -v "$tool" >/dev/null || { echo "Install $tool first." >&2; exit 1; }
done

if ! kind get clusters 2>/dev/null | grep -qx "$NAME"; then
  # The certificate also names the hosts that logtrail may use to reach it from a container.
  kind create cluster --name "$NAME" --wait 120s --config=- <<YAML
kind: Cluster
apiVersion: kind.x-k8s.io/v1alpha4
networking:
  apiServerAddress: "127.0.0.1"
  apiServerPort: $PORT
kubeadmConfigPatches:
  - |
    kind: ClusterConfiguration
    apiServer:
      certSANs: ["localhost", "127.0.0.1", "host.docker.internal", "kubernetes.docker.internal", "$NAME-control-plane"]
YAML
fi

k() { kubectl --context "$CTX" "$@"; }

# The sample pods use a small public image; loading it once avoids a pull inside the cluster.
docker image inspect "$IMAGE" >/dev/null 2>&1 || docker pull -q "$IMAGE" >/dev/null
kind load docker-image "$IMAGE" --name "$NAME" >/dev/null

# One deployment that prints the given log lines once, then a heartbeat.
pod() {
  local ns=$1 name=$2; shift 2
  local script='' line
  for line in "$@"; do
    script+="echo \"\$(date -u +%Y-%m-%dT%H:%M:%SZ) $line\"; sleep 1; "
  done
  script+='while true; do sleep 30; echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) INFO heartbeat ok"; done'
  cat <<YAML
---
apiVersion: apps/v1
kind: Deployment
metadata: { name: $name, namespace: $ns }
spec:
  replicas: 1
  selector: { matchLabels: { app: $name } }
  template:
    metadata: { labels: { app: $name } }
    spec:
      containers:
        - name: app
          image: $IMAGE
          imagePullPolicy: IfNotPresent
          command: ["sh", "-c", $(printf '%s' "$script" | sed 's/\\/\\\\/g; s/"/\\"/g; s/^/"/; s/$/"/')]
YAML
}

# A porting that completes ($1) and one the donor operator rejects ($2).
porting() {
  local ns=$1 ok=$2 bad=$3
  pod "$ns" mnp-intake \
    "INFO Port request received portingId=$ok msisdn=919800012345" "INFO Request validated portingId=$ok" \
    "INFO Port request received portingId=$bad msisdn=919811155555" "INFO Request validated portingId=$bad"
  pod "$ns" mnp-donor-operator \
    "INFO UPC issued portingId=$ok upc=UPC8842" "INFO Port approved portingId=$ok answer=ACCEPT" \
    "INFO UPC issued portingId=$bad upc=UPC9917" "ERROR Port rejected portingId=$bad answer=REJECT reason=OUTSTANDING_DUES"
  pod "$ns" mnp-clearinghouse \
    "INFO Request forwarded to donor portingId=$ok" "INFO Port window set portingId=$ok window=tomorrow-00:00" \
    "INFO Request forwarded to donor portingId=$bad"
  pod "$ns" mnp-recipient-operator \
    "INFO Port-in order created portingId=$ok order=ORD-5521" "INFO Porting finished portingId=$ok result=COMPLETED" \
    "WARN Port-in stopped portingId=$bad result=REJECTED_BY_DONOR"
  pod "$ns" mnp-network "INFO Number routing updated portingId=$ok lrn=LRN-44"
}

{
  cat <<'YAML'
apiVersion: v1
kind: Namespace
metadata: { name: dev }
---
apiVersion: v1
kind: Namespace
metadata: { name: qa }
---
# The read-only account logtrail signs in with, as on a real cluster.
apiVersion: v1
kind: ServiceAccount
metadata: { name: logtrail, namespace: kube-system }
---
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRole
metadata: { name: logtrail-read }
rules:
  - apiGroups: [""]
    resources: ["pods", "pods/log", "namespaces", "nodes", "events"]
    verbs: ["get", "list", "watch"]
  # The rest is for Health.
  - apiGroups: ["apps"]
    resources: ["deployments", "statefulsets", "daemonsets"]
    verbs: ["get", "list", "watch"]
  - apiGroups: ["batch"]
    resources: ["jobs", "cronjobs"]
    verbs: ["get", "list", "watch"]
  - apiGroups: ["metrics.k8s.io"]
    resources: ["pods", "nodes"]
    verbs: ["get", "list"]
---
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRoleBinding
metadata: { name: logtrail-read }
roleRef: { apiGroup: rbac.authorization.k8s.io, kind: ClusterRole, name: logtrail-read }
subjects:
  - { kind: ServiceAccount, name: logtrail, namespace: kube-system }
---
apiVersion: v1
kind: Secret
metadata:
  name: logtrail-token
  namespace: kube-system
  annotations: { kubernetes.io/service-account.name: logtrail }
type: kubernetes.io/service-account-token
YAML
  porting dev PRT-2001 PRT-2002
  porting qa PRT-3001 PRT-3002
} | k apply -f - >/dev/null

echo "Waiting for the sample pods..."
k -n dev rollout status deployment --timeout=180s >/dev/null
k -n qa rollout status deployment --timeout=180s >/dev/null

token=""
for _ in $(seq 1 30); do
  token=$(k -n kube-system get secret logtrail-token -o jsonpath='{.data.token}' 2>/dev/null | base64 -d 2>/dev/null || true)
  [ -n "$token" ] && break
  sleep 1
done
ca=$(kubectl config view --raw --minify --context "$CTX" -o jsonpath='{.clusters[0].cluster.certificate-authority-data}')

# logtrail in Docker reaches the cluster on the kind network, by the control plane's name.
endpoint_docker="https://$NAME-control-plane:6443"
for c in $(docker ps --format '{{.Names}}' | grep -i logtrail | grep -v control-plane || true); do
  docker network connect kind "$c" 2>/dev/null && echo "Joined container $c to the kind network." || true
done

cat <<EOF

Cluster "$NAME" is ready. In logtrail open Clusters and enter:

  API server endpoint:
    $endpoint_docker      (logtrail running in Docker)
    https://127.0.0.1:$PORT              (logtrail running on this machine with cargo run)

  CA certificate:
    $ca

  Service-account token:
    $token

Then: Projects > New project > this cluster > namespace dev or qa > Get pods.
Search PRT-2001 (completes) or PRT-2002 (rejected by the donor operator); in qa, PRT-3001 and PRT-3002.
If logtrail starts after this script, join it to the cluster's network:  docker network connect kind <logtrail container>
Delete the cluster with:  $0 down
EOF
