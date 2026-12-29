#!/usr/bin/env bash
# Stop logtrail. The logtrail-data volume, with every cluster, project, user and search, is kept.
set -euo pipefail
cd "$(dirname "$0")/.."
docker compose stop
echo "logtrail is stopped; your data is kept. Start it again with scripts/start.sh"
