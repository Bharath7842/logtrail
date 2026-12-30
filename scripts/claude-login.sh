#!/usr/bin/env bash
# Signs Claude in for Ask AI when logtrail runs in Docker: gets a token, keeps it in .env (never in git), restarts logtrail.
set -euo pipefail
cd "$(dirname "$0")/.."
command -v claude >/dev/null || { echo "Install Claude Code first: https://code.claude.com/docs" >&2; exit 1; }

echo "Your browser opens. Approve, then copy the token shown here (it starts with sk-ant-oat)."
claude setup-token
echo
read -rsp "Paste the token and press Enter (it stays hidden): " token
echo
token=$(printf '%s' "$token" | tr -d '[:space:]')
[[ $token == sk-ant-oat* ]] || { echo "That is not a token from claude setup-token. Nothing was changed." >&2; exit 1; }

# Only the token's line changes; other settings in .env stay.
umask 077
new=$(mktemp .env.XXXXXX)
trap 'rm -f "$new"' EXIT
if [ -f .env ]; then grep -v '^CLAUDE_CODE_OAUTH_TOKEN=' .env >"$new" || true; fi
printf 'CLAUDE_CODE_OAUTH_TOKEN=%s\n' "$token" >>"$new"
mv "$new" .env

scripts/start.sh
echo "Checking the token with one short question..."
if docker compose exec -T logtrail claude -p --model claude-haiku-5-5 --tools "" --no-session-persistence "Reply with OK" </dev/null; then
  echo "Claude is ready. In Trace, open Ask AI and pick Claude Haiku 5.5."
else
  echo "Claude did not accept the token. Run this script again." >&2
  exit 1
fi
