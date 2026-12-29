#!/usr/bin/env bash
# Runs logtrail from the source code on macOS or Linux, without Docker.
#   scripts/run.sh            start it (the first time builds the screens and the server)
#   scripts/run.sh --rebuild  rebuild the screens first, after pulling new code
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
for tool in node npm cargo; do
  command -v "$tool" >/dev/null || { echo "Install $tool first (Node.js 22 from nodejs.org, Rust from rustup.rs)." >&2; exit 1; }
done
if [ "${1:-}" = "--rebuild" ] || [ ! -f "$root/frontend/out/index.html" ]; then
  echo "Building the screens..."
  (cd "$root/frontend" && NEXT_TELEMETRY_DISABLED=1 npm ci && npm run build)
fi
export DATA_DIR="${DATA_DIR:-$root/data}" STATIC_DIR="${STATIC_DIR:-$root/frontend/out}" BIND="${BIND:-127.0.0.1:8080}"
export APP_ADMIN_USER="${APP_ADMIN_USER:-admin}" APP_ADMIN_PASSWORD="${APP_ADMIN_PASSWORD:-logtrail-admin}"
echo "Starting logtrail on http://localhost:8080 (stop with Ctrl+C). The first start compiles the server, which takes a few minutes."
cd "$root/backend" && exec cargo run --release
