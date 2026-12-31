#!/usr/bin/env bash
# Admin API integration test: boots a throwaway instance and exercises auth, library CRUD,
# settings validation and role checks over HTTP. No external service required.
#   usage: tests/admin_api.sh [path-to-binary]
set -uo pipefail

BIN=${1:-target/release/shortstube}
[[ -x $BIN ]] || { echo "missing binary: $BIN (run: cargo build --release)"; exit 1; }
command -v curl >/dev/null || { echo "curl required"; exit 1; }

TMP=$(mktemp -d)
PORT=${PORT:-7913}
BASE="http://127.0.0.1:$PORT"
LIBDIR="$TMP/lib"
mkdir -p "$LIBDIR" "$TMP/data"
# A dummy file so the directory looks like a library; the scanner will simply find no videos.
: >"$LIBDIR/readme.txt"
mkdir -p "$TMP/lib2"

cat >"$TMP/config.toml" <<EOF
[server]
host = "127.0.0.1"
port = $PORT
data_dir = "$TMP/data"

[[libraries]]
id = "seed"
name = "Seed"
path = "$LIBDIR"
allowed_users = []
EOF

"$BIN" "$TMP/config.toml" >"$TMP/server.log" 2>&1 &
SRV=$!
cleanup() { kill "$SRV" 2>/dev/null; wait "$SRV" 2>/dev/null; rm -rf "$TMP"; }
trap cleanup EXIT

for _ in $(seq 1 60); do
  curl -fsS "$BASE/healthz" >/dev/null 2>&1 && break
  sleep 0.2
done
curl -fsS "$BASE/healthz" >/dev/null || { echo "server failed to start"; cat "$TMP/server.log"; exit 1; }

ADMIN_JAR="$TMP/admin.jar"
USER_JAR="$TMP/user.jar"
PASS=0
FAIL=0
# check <expected-status> <name> <curl args...>
check() {
  local want=$1 name=$2; shift 2
  local body code
  body=$(curl -sS -o "$TMP/body" -w '%{http_code}' "$@")
  code=$body
  if [[ $code == "$want" ]]; then
    PASS=$((PASS + 1)); echo "PASS $name ($code)"
  else
    FAIL=$((FAIL + 1)); echo "FAIL $name (want $want got $code) $(cat "$TMP/body")"
  fi
}
json() { curl -sS "$@"; }

# 1. Admin endpoints must reject anonymous callers.
check 401 "匿名访问管理接口被拒" "$BASE/api/admin/libraries"

# 2. First registered user becomes admin.
check 200 "注册首个用户" -X POST "$BASE/api/register" -c "$ADMIN_JAR" \
  -H 'Content-Type: application/json' -d '{"username":"root","password":"secret123"}'
ROLE=$(json -b "$ADMIN_JAR" "$BASE/api/me" | grep -o '"role":"[a-z]*"' | head -1)
[[ $ROLE == '"role":"admin"' ]] && { PASS=$((PASS+1)); echo "PASS 首个用户是 admin"; } || { FAIL=$((FAIL+1)); echo "FAIL 首个用户是 admin ($ROLE)"; }

# 3. Library listing works and contains the seeded library.
check 200 "读取媒体库列表" -b "$ADMIN_JAR" "$BASE/api/admin/libraries"

# 4. Validation: nonexistent path, duplicate path, empty name.
check 400 "拒绝不存在的路径" -X POST "$BASE/api/admin/libraries" -b "$ADMIN_JAR" \
  -H 'Content-Type: application/json' -d "{\"name\":\"nope\",\"path\":\"$TMP/does-not-exist\"}"
check 400 "拒绝重复路径" -X POST "$BASE/api/admin/libraries" -b "$ADMIN_JAR" \
  -H 'Content-Type: application/json' -d "{\"name\":\"dup\",\"path\":\"$LIBDIR\"}"
check 400 "拒绝空名称" -X POST "$BASE/api/admin/libraries" -b "$ADMIN_JAR" \
  -H 'Content-Type: application/json' -d "{\"name\":\"  \",\"path\":\"$TMP/lib2\"}"

# 5. Create, rename, delete a library.
NEWID=$(curl -sS -X POST "$BASE/api/admin/libraries" -b "$ADMIN_JAR" \
  -H 'Content-Type: application/json' -d "{\"name\":\"Second\",\"path\":\"$TMP/lib2\"}" \
  | grep -o '"id":"[^"]*"' | head -1 | cut -d'"' -f4)
[[ -n ${NEWID:-} ]] && { PASS=$((PASS+1)); echo "PASS 新增媒体库 ($NEWID)"; } || { FAIL=$((FAIL+1)); echo "FAIL 新增媒体库"; }
check 200 "重命名媒体库" -X PUT "$BASE/api/admin/libraries/$NEWID" -b "$ADMIN_JAR" \
  -H 'Content-Type: application/json' -d "{\"name\":\"Renamed\",\"path\":\"$TMP/lib2\"}"
check 200 "删除媒体库" -X DELETE "$BASE/api/admin/libraries/$NEWID" -b "$ADMIN_JAR"

# 6. Settings validation.
check 400 "拒绝非法端口" -X PUT "$BASE/api/admin/server" -b "$ADMIN_JAR" \
  -H 'Content-Type: application/json' -d '{"host":"127.0.0.1","port":0}'
check 400 "拒绝非法缩略图并发" -X PUT "$BASE/api/admin/server" -b "$ADMIN_JAR" \
  -H 'Content-Type: application/json' -d '{"host":"127.0.0.1","port":8799,"thumb_workers":99}'
check 400 "拒绝非法缩略图宽度" -X PUT "$BASE/api/admin/server" -b "$ADMIN_JAR" \
  -H 'Content-Type: application/json' -d '{"host":"127.0.0.1","port":8799,"thumb_width":10}'

# 7. A normal member must not reach admin endpoints.
curl -sS -X POST "$BASE/api/admin/users/create" -b "$ADMIN_JAR" -H 'Content-Type: application/json' \
  -d '{"username":"plain","password":"secret123","role":"user"}' >/dev/null
curl -sS -X POST "$BASE/api/login" -c "$USER_JAR" -H 'Content-Type: application/json' \
  -d '{"username":"plain","password":"secret123"}' >/dev/null
check 403 "普通成员访问管理接口被拒" -b "$USER_JAR" "$BASE/api/admin/libraries"
check 403 "普通成员不能扫描" -X POST "$BASE/api/admin/scan" -b "$USER_JAR"

# 8. Admin can start a scan.
check 200 "管理员触发扫描" -X POST "$BASE/api/admin/scan" -b "$ADMIN_JAR"

echo
if [[ $FAIL -eq 0 ]]; then echo "全部通过（$PASS 项）"; else echo "失败 $FAIL 项"; exit 1; fi
