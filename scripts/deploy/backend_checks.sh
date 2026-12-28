#!/bin/bash
# Shared deployment and monitoring checks; uncertain results never pass readiness.

backend_ready() {
  local reply code body
  reply=$(curl --noproxy '*' --silent --connect-timeout 1 --max-time 3 \
    --max-filesize 4096 --write-out '\n%{http_code}' \
    "${SAUDADE_BACKEND_BASE_URL:-http://127.0.0.1:3000}/api/health/ready") || return 1
  code=${reply##*$'\n'}
  [ "$code" = "200" ] || return 1
  body=${reply%$'\n'*}
  printf '%s' "$body" | "${DEPLOY_PYTHON:-python3}" -c '
import json, sys
try:
    body = json.load(sys.stdin)
except (ValueError, OSError):
    raise SystemExit(1)
raise SystemExit(0 if isinstance(body, dict) and body.get("ready") is True else 1)
' 2>/dev/null
}

backend_unchanged() {
  local previous=$1 current=$2
  [[ "$previous" =~ ^[0-9a-f]{40}$ && "$current" =~ ^[0-9a-f]{40}$ ]] \
    && [ "$previous" != "$current" ] \
    && git cat-file -e "${previous}^{commit}" 2>/dev/null \
    && git cat-file -e "${current}^{commit}" 2>/dev/null \
    && git diff --quiet "$previous" "$current" -- src Cargo.toml Cargo.lock 2>/dev/null
}

# Lightweight read-only business smoke checks after readiness (zero writes, zero external LLM calls).
business_smoke_ok() {
  local base="${SAUDADE_BACKEND_BASE_URL:-http://127.0.0.1:3000}"
  local index_file="${SAUDADE_FRONTEND_INDEX:-frontend/dist/index.html}"
  local py="${DEPLOY_PYTHON:-python3}"

  if [ ! -f "$index_file" ] || ! grep -q '<div id="root"' "$index_file"; then
    echo "smoke failed: missing or invalid frontend index ($index_file)" >&2
    return 1
  fi

  local feed_reply feed_code feed_body
  feed_reply=$(curl --noproxy '*' --silent --connect-timeout 2 --max-time 5 \
    --max-filesize 262144 --write-out '\n%{http_code}' \
    "${base}/api/public/notes/feed?limit=1") || { echo "smoke failed: notes feed unreachable" >&2; return 1; }
  feed_code=${feed_reply##*$'\n'}
  feed_body=${feed_reply%$'\n'*}
  [ "$feed_code" = "200" ] || { echo "smoke failed: notes feed HTTP ${feed_code}" >&2; return 1; }
  printf '%s' "$feed_body" | "$py" -c '
import json, sys
body = json.load(sys.stdin)
ok = (
    isinstance(body, dict)
    and body.get("code") == 200
    and isinstance(body.get("data"), dict)
    and isinstance(body["data"].get("items"), list)
)
raise SystemExit(0 if ok else 1)
' 2>/dev/null || { echo "smoke failed: notes feed invalid JSON shape" >&2; return 1; }

  local ann_reply ann_code ann_body
  ann_reply=$(curl --noproxy '*' --silent --connect-timeout 2 --max-time 5 \
    --max-filesize 262144 --write-out '\n%{http_code}' \
    "${base}/api/public/announcements") || { echo "smoke failed: announcements unreachable" >&2; return 1; }
  ann_code=${ann_reply##*$'\n'}
  ann_body=${ann_reply%$'\n'*}
  [ "$ann_code" = "200" ] || { echo "smoke failed: announcements HTTP ${ann_code}" >&2; return 1; }
  printf '%s' "$ann_body" | "$py" -c '
import json, sys
body = json.load(sys.stdin)
ok = isinstance(body, dict) and body.get("code") == 200 and isinstance(body.get("data"), list)
raise SystemExit(0 if ok else 1)
' 2>/dev/null || { echo "smoke failed: announcements invalid JSON shape" >&2; return 1; }

  return 0
}
