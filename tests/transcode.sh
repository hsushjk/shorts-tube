#!/usr/bin/env bash
# On-demand transcoding and retry integration test: starts a temporary instance (production data is untouched).
# Usage: BIN=target/release/shortstube tests/transcode.sh
set -u
BIN="${BIN:-target/release/shortstube}"
BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")"
WEB="$(cd "$(dirname "$0")/../web" && pwd)"
PORT="${PORT:-7896}"
BASE="http://127.0.0.1:$PORT"
TMP="$(mktemp -d /tmp/shortstube-transcode-XXXXXX)"
JAR="$TMP/cookies.txt"
FAILS=0
ok() { echo "PASS $1${2:+ $2}"; }
bad() { echo "FAIL $1${2:+ $2}"; FAILS=$((FAILS+1)); }
check() { if [ "$1" = "$2" ]; then ok "$3" "$1"; else bad "$3" "got=$1 want=$2"; fi; }

cleanup() {
  if [ -f "$TMP/pid" ]; then kill "$(cat "$TMP/pid")" 2>/dev/null || true; fi
  rm -rf "$TMP"
}
trap cleanup EXIT

if ! command -v ffmpeg >/dev/null 2>&1; then echo "SKIP ffmpeg 不存在"; exit 0; fi
if ss -ltn 2>/dev/null | grep -q ":$PORT "; then echo "SKIP 端口 $PORT 被占用"; exit 0; fi

cp "$BIN" "$TMP/shortstube"
cp -r "$WEB" "$TMP/web"
mkdir -p "$TMP/media"
printf 'not a video file' > "$TMP/media/bad.mkv"
cat > "$TMP/config.toml" <<EOF
[server]
host = "127.0.0.1"
port = $PORT
data_dir = "$TMP/data"

[branding]
name = "Test"

[[libraries]]
id = "t"
name = "测试"
path = "$TMP/media"

[media]
transcode = true
transcode_height = 240
thumb_workers = 0
EOF

(cd "$TMP" && exec ./shortstube config.toml > run.log 2>&1) &
echo $! > "$TMP/pid"
for _ in $(seq 1 50); do curl -sf -m 1 "$BASE/healthz" >/dev/null 2>&1 && break; sleep 0.1; done

code=$(curl -s -o /dev/null -w "%{http_code}" -c "$JAR" -H 'Content-Type: application/json' \
  -d '{"username":"admin","password":"secret123"}' "$BASE/api/register")
check "$code" 200 "注册首个管理员"

curl -s -b "$JAR" -X POST "$BASE/api/admin/scan" >/dev/null
for _ in $(seq 1 50); do
  st=$(curl -s -b "$JAR" "$BASE/api/admin/scan/status")
  echo "$st" | grep -q '"running":false' && break
  sleep 0.1
done
check "$(curl -s -b "$JAR" "$BASE/api/feed?limit=5" | grep -c '"title":"bad"')" 1 "扫描并索引 bad.mkv"

code=$(curl -s -b "$JAR" -o "$TMP/v1.json" -w "%{http_code}" "$BASE/api/video/1")
[ "$code" = "503" ] && grep -q '"transcoding":true' "$TMP/v1.json" && ok "首次请求触发转码 503" || bad "首次请求触发转码" "code=$code body=$(cat "$TMP/v1.json")"

failed=""
for _ in $(seq 1 80); do
  st=$(curl -s -b "$JAR" "$BASE/api/transcode/status/1")
  echo "$st" | grep -q '"failed":true' && failed=1 && break
  echo "$st" | grep -q '"ready":true' && break
  sleep 0.25
done
check "$failed" 1 "损坏文件转码失败并留下 .failed 标记"

# After fixing the source file, call the retry endpoint
ffmpeg -y -loglevel error -f lavfi -i testsrc=duration=2:size=320x240:rate=24 \
  -f lavfi -i sine=frequency=440:duration=2 \
  -c:v libx264 -pix_fmt yuv420p -c:a aac "$TMP/media/bad.mkv"
curl -s -b "$JAR" -X POST "$BASE/api/transcode/retry/1" > "$TMP/retry.json"
grep -q '"ok":true' "$TMP/retry.json" && ok "调用重试接口" "$(cat "$TMP/retry.json")" || bad "调用重试接口" "$(cat "$TMP/retry.json")"

ready=""
for _ in $(seq 1 120); do
  st=$(curl -s -b "$JAR" "$BASE/api/transcode/status/1")
  echo "$st" | grep -q '"ready":true' && ready=1 && break
  sleep 0.25
done
check "$ready" 1 "重试后转码成功 ready=true"
code=$(curl -s -b "$JAR" -o /dev/null -w "%{http_code}" -r 0-99 "$BASE/api/video/1")
check "$code" 206 "转码缓存支持 Range 播放"

echo
if [ "$FAILS" -eq 0 ]; then echo "全部通过"; exit 0; fi
echo "失败 $FAILS 项"; exit 1
