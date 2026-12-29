#!/usr/bin/env bash
# Start logtrail, wait until it is healthy, print where to open it. Builds the image the first time.
set -euo pipefail
cd "$(dirname "$0")/.."
docker compose up -d --wait --wait-timeout 300 "$@"
echo "logtrail is running: http://localhost:8080"
