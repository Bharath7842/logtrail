#!/usr/bin/env bash
# Starts logtrail from this folder; your data is kept in the "data" folder next to it.
# Stop it with Ctrl+C.
cd "$(dirname "$0")"
export APP_ADMIN_USER="${APP_ADMIN_USER:-admin}"
export APP_ADMIN_PASSWORD="${APP_ADMIN_PASSWORD:-logtrail-admin}"
export BIND="${BIND:-127.0.0.1:8080}"
echo "logtrail is starting: http://localhost:8080   (stop with Ctrl+C)"
exec ./logtrail
