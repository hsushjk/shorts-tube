#!/usr/bin/env bash
# API smoke test: requires a running server. Usage: BASE=http://127.0.0.1:7879 tests/smoke.sh
# Optional: set ADMIN_USER and ADMIN_PASS to also check admin endpoints.
set -u
BASE="${BASE:-http://127.0.0.1:7879}"
fail=0
pass() { echo "PASS $1"; }
bad() { echo "FAIL $1 ${2:-}"; fail=1; }
code() { curl -s -o /tmp/st-smoke.body -w "%{http_code}" "$@"; }
J() { python3 -c "import json,sys;d=json.load(open('/tmp/st-smoke.body'));print($1)" 2>/dev/null; }

# /healthz
c=$(code "$BASE/healthz")
[ "$c" = 200 ] && [ "$(J "d.get('ok')")" = "True" ] && pass "healthz" || bad "healthz" "code=$c body=$(cat /tmp/st-smoke.body)"
[ -n "$(J "d.get('status')")" ] && pass "healthz status" || bad "healthz status"

# Anonymous state and manifest
c=$(code "$BASE/api/me"); [ "$c" = 200 ] && pass "/api/me" || bad "/api/me" "code=$c"
c=$(code "$BASE/manifest.webmanifest"); [ "$c" = 200 ] && grep -q "application/manifest+json" <(curl -sI "$BASE/manifest.webmanifest") && pass "manifest" || bad "manifest" "code=$c"

# Feed and cursor pagination (no duplicates under the same seed)
c=$(code "$BASE/api/feed?limit=5"); [ "$c" = 200 ] && pass "/api/feed" || bad "/api/feed" "code=$c"
NV=$(python3 -c "import json;d=json.load(open('/tmp/st-smoke.body'));print(len(d.get('videos',[])))" 2>/dev/null || echo 0)
if [ "${NV:-0}" -gt 0 ] 2>/dev/null; then
  CUR=$(J "d.get('next_cursor') or ''")
  SEED=$(J "d.get('seed')")
  if [ -n "$CUR" ]; then pass "next_cursor"
  else echo "SKIP next_cursor（结果不满一页）"; fi
else
  echo "SKIP cursor pagination（媒体库为空）"
  CUR=""; SEED=""
fi
if [ -n "${CUR:-}" ]; then
  code "$BASE/api/feed?limit=5" >/dev/null
  cp /tmp/st-smoke.body /tmp/st-smoke.p1
  code "$BASE/api/feed?limit=5&seed=$SEED&cursor=$CUR" >/dev/null
P1=/tmp/st-smoke.p1 python3 - <<'PY' && pass "cursor page disjoint" || bad "cursor page disjoint"
import json, os
p1 = json.load(open(os.environ["P1"]))
p2 = json.load(open("/tmp/st-smoke.body"))
a = {v["id"] for v in p1["videos"]}; b = {v["id"] for v in p2["videos"]}
assert len(a) == 5 and len(b) == 5 and not (a & b), (a, b)
PY
  rm -f /tmp/st-smoke.p1
fi

# Invalid parameters return JSON 400; missing videos return JSON 404
c=$(code "$BASE/api/feed?limit=abc"); [ "$c" = 400 ] && [ "$(J "d.get('error')")" != "" ] && pass "bad query 400 JSON" || bad "bad query 400 JSON" "code=$c body=$(cat /tmp/st-smoke.body)"
c=$(code "$BASE/api/media/999999999"); [ "$c" = 404 ] && [ "$(J "d.get('error')")" != "" ] && pass "missing media 404 JSON" || bad "missing media 404 JSON" "code=$c"
c=$(code "$BASE/api/feed?cursor=bad"); [ "$c" = 400 ] && pass "bad cursor 400" || bad "bad cursor 400" "code=$c"

# Static assets use no-cache; video Range returns 206 (skipped when the library is empty).
H=$(curl -sI "$BASE/static/app.js"); echo "$H" | grep -qi "cache-control: no-cache" && pass "static no-cache" || bad "static no-cache"
code "$BASE/api/feed?limit=1" >/dev/null
NV2=$(python3 -c "import json;d=json.load(open('/tmp/st-smoke.body'));print(len(d.get('videos',[])))" 2>/dev/null || echo 0)
if [ "${NV2:-0}" -gt 0 ] 2>/dev/null; then
  code "$BASE/api/feed?limit=1" >/dev/null; VID=$(J "d['videos'][0]['id']")
  c=$(code -r 0-15 "$BASE/api/video/$VID"); [ "$c" = 206 ] && grep -qi "content-range: bytes 0-15/" <(curl -sI -r 0-15 "$BASE/api/video/$VID") && pass "video range 206" || bad "video range 206" "code=$c"
else
  echo "SKIP video range 206（媒体库为空）"
fi

# Optional admin checks
if [ -n "${ADMIN_USER:-}" ] && [ -n "${ADMIN_PASS:-}" ]; then
  JAR=$(mktemp)
  c=$(code -c "$JAR" -H 'Content-Type: application/json' -d "{\"username\":\"$ADMIN_USER\",\"password\":\"$ADMIN_PASS\"}" "$BASE/api/login")
  [ "$c" = 200 ] && pass "admin login" || bad "admin login" "code=$c"
  if [ "$c" = 200 ]; then
    for p in /api/admin/stats /api/admin/settings /api/admin/libraries /api/admin/users; do
      c=$(code -b "$JAR" "$BASE$p"); [ "$c" = 200 ] && pass "admin GET $p" || bad "admin GET $p" "code=$c"
    done
    c=$(code -b "$JAR" -H 'Content-Type: application/json' -d '{"ids":[]}' "$BASE/api/likes/delete")
    [ "$c" = 400 ] && pass "admin delete-likes empty is 400" || bad "admin delete-likes empty is 400" "code=$c"
    rm -f "$JAR"
  fi
fi

rm -f /tmp/st-smoke.body
if [ "$fail" = 0 ]; then echo; echo "全部通过"; else echo; echo "存在失败项"; exit 1; fi
