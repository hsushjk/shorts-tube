#!/usr/bin/env bash
# Pre-transcoding queue integration test: a temporary instance converts queued files in the
# background (production data is untouched).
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
transcode_mode = "immediate"
transcode_overwrite = false
thumb_workers = 0
EOF

(cd "$TMP" && exec ./shortstube config.toml > run.log 2>&1) &
echo $! > "$TMP/pid"
for _ in $(seq 1 50); do curl -sf -m 1 "$BASE/healthz" >/dev/null 2>&1 && break; sleep 0.1; done

code=$(curl -s -o /dev/null -w "%{http_code}" -c "$JAR" -H 'Content-Type: application/json' \
  -d '{"username":"admin","password":"secret123"}' "$BASE/api/register")
check "$code" 200 "注册首个管理员"

stats() { curl -s -b "$JAR" "$BASE/api/admin/stats"; }
wait_scan() {
  for _ in $(seq 1 100); do
    stats | grep -q '"running":false' && return 0
    sleep 0.1
  done
  return 1
}

curl -s -b "$JAR" -X POST "$BASE/api/admin/scan" >/dev/null
wait_scan
check "$(curl -s -b "$JAR" "$BASE/api/feed?limit=5" | grep -c '"title":"bad"')" 0 "待转码文件不出现在目录中"
stats | grep -q '"transcode_pending":1' && ok "待转码队列计数" || bad "待转码队列计数" "$(stats)"

failed=""
for _ in $(seq 1 80); do
  s=$(stats)
  echo "$s" | grep -q '"transcode_failed":1' && failed=1 && break
  sleep 0.25
done
check "$failed" 1 "损坏文件转码失败并标记"

retry=$(curl -s -b "$JAR" -X POST "$BASE/api/admin/transcode/retry")
echo "$retry" | grep -q '"ok":true' && ok "重试接口" "$retry" || bad "重试接口" "$retry"

# Replace the broken file with a real one; the next scan re-queues it and the worker converts it.
ffmpeg -y -loglevel error -f lavfi -i testsrc=duration=2:size=320x240:rate=24 \
  -f lavfi -i sine=frequency=440:duration=2 \
  -c:v libx264 -pix_fmt yuv420p -c:a aac "$TMP/media/bad.mkv"
curl -s -b "$JAR" -X POST "$BASE/api/admin/scan" >/dev/null
wait_scan
ready=""
for _ in $(seq 1 120); do
  s=$(stats)
  echo "$s" | grep -q '"transcode_pending":0' && echo "$s" | grep -q '"transcode_failed":0' && ready=1 && break
  sleep 0.25
done
check "$ready" 1 "队列清空（转换完成）"
[ -f "$TMP/media/bad.transcoded.mp4" ] && ok "副本模式写入 .transcoded.mp4" || bad "副本模式写入 .transcoded.mp4"
check "$(curl -s -b "$JAR" "$BASE/api/feed?limit=5" | grep -c '"title":"bad"')" 1 "转换后的视频出现在目录中"
id=$(curl -s -b "$JAR" "$BASE/api/feed?limit=5" | sed -n 's/.*"id":\([0-9]*\).*/\1/p' | head -1)
code=$(curl -s -b "$JAR" -o /dev/null -w "%{http_code}" -r 0-99 "$BASE/api/video/$id")
check "$code" 206 "转换后的视频支持 Range 播放"

echo
if [ "$FAILS" -eq 0 ]; then echo "全部通过"; exit 0; fi
echo "失败 $FAILS 项"; exit 1
