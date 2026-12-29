#!/usr/bin/env bash
# A Linux server in Docker to try Servers (SSH) with: sshd, password and key sign-in, and MNP porting logs.
#
#   scripts/mock-server.sh        create it (or recreate it) and print what to enter in logtrail
#   scripts/mock-server.sh down   delete it
#
# Test use only: the password is public and sshd is reachable from this machine alone.
set -euo pipefail

NAME=logtrail-test-server
PORT="${SSH_PORT:-2222}"

case "${1:-up}" in
  down) docker rm -f "$NAME"; exit 0 ;;
  up) ;;
  *) echo "usage: $0 [up|down]" >&2; exit 1 ;;
esac

# The host key and the user's key are made while building, so they stay the same when the container is recreated.
docker build -q -t "$NAME" - >/dev/null <<'DOCKERFILE'
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends openssh-server && rm -rf /var/lib/apt/lists/*
RUN useradd -m -s /bin/bash test && echo 'test:test123' | chpasswd \
 && mkdir -p /run/sshd /home/test/.ssh /var/log/mnp \
 && ssh-keygen -q -t ed25519 -N '' -f /root/test_key \
 && cp /root/test_key.pub /home/test/.ssh/authorized_keys \
 && chown -R test:test /home/test/.ssh
DOCKERFILE

docker rm -f "$NAME" >/dev/null 2>&1 || true
# On logtrail's network, so logtrail in Docker reaches it by name.
network=()
docker network inspect logtrail_default >/dev/null 2>&1 && network=(--network logtrail_default)
docker run -d --name "$NAME" ${network[@]+"${network[@]}"} -p "127.0.0.1:$PORT:22" "$NAME" bash -c '
log() { echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) $2" >>"/var/log/mnp/$1.log"; }
log intake  "INFO Port request received portingId=PRT-4001 msisdn=919800012345"
log intake  "INFO Port request received portingId=PRT-4002 msisdn=919811155555"
sleep 1
log donor   "INFO Port approved portingId=PRT-4001 answer=ACCEPT"
log donor   "ERROR Port rejected portingId=PRT-4002 answer=REJECT reason=OUTSTANDING_DUES"
sleep 1
log network "INFO Number routing updated portingId=PRT-4001 lrn=LRN-44"
echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) INFO Archived entry portingId=PRT-4001" | gzip >/var/log/mnp/intake.log.1.gz
(while true; do sleep 30; log intake "INFO heartbeat ok"; done) &
exec /usr/sbin/sshd -D -e
' >/dev/null

cat <<EOF

Test server is ready. In logtrail open Servers and enter:

  Host          $NAME      (logtrail running in Docker)
                127.0.0.1                 (logtrail running on this machine)
  Port          22                        (in Docker), $PORT (on this machine)
  User          test
  Password      test123
  Log folder    /var/log/mnp
  Time zone     +00:00

To try SSH-key sign-in instead, paste this private key:

$(docker exec "$NAME" cat /root/test_key)

Then: Projects > New project, tick the server's log folder, Get pods and log files.
Search PRT-4001 (completes) or PRT-4002 (rejected).
Delete the server with:  $0 down
EOF
