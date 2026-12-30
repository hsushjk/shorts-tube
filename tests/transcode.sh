#!/usr/bin/env bash
# Mandatory pipeline integration test: scanning publishes entries only after probe ->
# transcode (if needed) -> cover. Production data is untouched.
# Usage: BIN=target/release/shortstube tests/transcode.sh
set -u
BIN="${BIN:-target/release/shortstube}"
BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")"
WEB="$(cd "$(dirname "$0")/../web" && pwd)"
PORT="${PORT:-7896}"
BASE="http://127.0.0.1:$PORT"
TMP="$(mktemp -d /tmp/shortstube-pipeline-XXXXXX)"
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
ffmpeg -y -loglevel error -f lavfi -i testsrc=duration=1:size=320x240:rate=24 \
  -f lavfi -i sine=frequency=440:duration=1 \
  -c:v libx264 -pix_fmt yuv420p -c:a aac "$TMP/media/ok.mp4"
# A container the browser cannot play directly: must be transcoded before publication.
ffmpeg -y -loglevel error -f lavfi -i testsrc=duration=1:size=320x240:rate=24 \
  -f lavfi -i sine=frequency=440:duration=1 \
  -c:v libx264 -pix_fmt yuv420p -c:a aac "$TMP/media/need.mkv"
# Danmaku (ASS) sidecar for the file that must be transcoded: the converted copy is named
# need.transcoded.mp4 while the sidecar is still need.ass, so track matching has to survive that.
cat > "$TMP/media/need.ass" <<'ASS'
[Script Info]
ScriptType: v4.00+
PlayResX: 320
PlayResY: 240

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:00.00,0:00:01.00,Default,,0,0,0,,hello
ASS
cat > "$TMP/config.toml" <<CFG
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
thumb_width = 240
thumb_workers = 1
transcode_height = 240
transcode_overwrite = false
idle_scan_start = "03:00"
idle_scan_end = "04:00"
CFG

(cd "$TMP" && exec ./shortstube config.toml > run.log 2>&1) &
echo $! > "$TMP/pid"
for _ in $(seq 1 50); do curl -sf -m 1 "$BASE/healthz" >/dev/null 2>&1 && break; sleep 0.1; done

code=$(curl -s -o /dev/null -w "%{http_code}" -c "$JAR" -H 'Content-Type: application/json' \
  -d '{"username":"admin","password":"secret123"}' "$BASE/api/register")
check "$code" 200 "注册首个管理员"

status() { curl -s -b "$JAR" "$BASE/api/admin/scan/status"; }
start_scan() { curl -s -b "$JAR" -X POST "$BASE/api/admin/scan" >/dev/null; }
wait_done() {
  for _ in $(seq 1 300); do
    s=$(status)
    echo "$s" | grep -q '"running":false' && return 0
    sleep 0.2
  done
  return 1
}

# Before scanning nothing is published.
check "$(curl -s "$BASE/api/feed?limit=5" | grep -c '"title"')" 0 "扫描前目录为空"

# Saving settings or adding a library must NOT start a scan by itself.
code=$(curl -s -o /dev/null -w "%{http_code}" -b "$JAR" -X PUT -H 'Content-Type: application/json'   -d '{"host":"127.0.0.1","port":'"$PORT"',"trust_proxy":false,"extensions":["mp4","mkv"],"thumb_width":240,"thumb_workers":1,"transcode_height":240,"transcode_overwrite":false,"idle_scan_start":"03:00","idle_scan_end":"04:00","idle_scan_enabled":false}'   "$BASE/api/admin/server")
check "$code" 200 "保存设置返回成功"
sleep 1
status | grep -q '"running":false' && ok "保存设置不会触发扫描" || bad "保存设置不会触发扫描" "$(status)"
mkdir -p "$TMP/media2"
code=$(curl -s -o /dev/null -w "%{http_code}" -b "$JAR" -H 'Content-Type: application/json'   -d '{"name":"测试2","path":"'"$TMP/media2"'","allowed_users":[]}' "$BASE/api/admin/libraries")
check "$code" 200 "添加媒体库返回成功"
sleep 1
status | grep -q '"running":false' && ok "添加媒体库不会触发扫描" || bad "添加媒体库不会触发扫描" "$(status)"

start_scan
wait_done
s=$(status)
echo "$s" | grep -q '"pending_left":0' && ok "流水线完成后无隐藏条目" || bad "流水线完成后无隐藏条目" "$s"
[ -f "$TMP/media/need.transcoded.mp4" ] && ok "副本模式写入 .transcoded.mp4" || bad "副本模式写入 .transcoded.mp4"
n=$(ls "$TMP/data/thumbs"/*.jpg 2>/dev/null | wc -l)
check "$n" 2 "已抓取封面"
feed=$(curl -s "$BASE/api/feed?limit=10")
check "$(echo "$feed" | grep -c '"title":"ok"')" 1 "直接可播的视频已发布"
check "$(echo "$feed" | grep -c '"title":"need"')" 1 "转码后的视频已发布"
id=$(echo "$feed" | python3 -c 'import json,sys;d=json.load(sys.stdin);print([v["id"] for v in d["videos"] if v["title"]=="need"][0])')
code=$(curl -s -o /dev/null -w "%{http_code}" -r 0-99 "$BASE/api/video/$id")
check "$code" 206 "发布视频支持 Range 播放"
has_ass=$(echo "$feed" | python3 -c 'import json,sys;d=json.load(sys.stdin);print(str([v["has_ass"] for v in d["videos"] if v["title"]=="need"][0]).lower())')
check "$has_ass" true "转码后保留弹幕索引"
code=$(curl -s -o "$TMP/ass.out" -w "%{http_code}" "$BASE/api/ass/$id")
check "$code" 200 "转码后可读取弹幕"
grep -q hello "$TMP/ass.out" && ok "弹幕内容正确" || bad "弹幕内容正确"

# Second manual scan is incremental: nothing new, nothing hidden.
start_scan
wait_done
s=$(status)
echo "$s" | grep -q '"added":0' && ok "增量扫描无新增" || bad "增量扫描无新增" "$s"
echo "$s" | grep -q '"pending_left":0' && ok "增量扫描后仍全部发布" || bad "增量扫描后仍全部发布" "$s"

# Logs and activity are in-memory and populated by the run.
logs=$(curl -s -b "$JAR" "$BASE/api/admin/logs")
echo "$logs" | grep -q '"logs"' && ok "日志接口可读" || bad "日志接口可读" "$logs"
echo "$logs" | grep -q '"limit":500' && ok "日志默认上限 500" || bad "日志默认上限 500" "$logs"
stjson=$(status)
echo "$stjson" | grep -q '完成：扫描 2 · 编码 2/2 · 转码 1/1 · 封面 2/2' && ok "日志含任务进度汇总" || bad "日志含任务进度汇总" "$stjson"
echo "$stjson" | grep -q '"phase":"done"' && ok "扫描任务完成" || bad "扫描任务完成" "$stjson"
echo "$logs" | grep -q '开始手动扫描媒体库' && ok "日志记录手动触发" || bad "日志记录手动触发" "$logs"
echo "$logs" | grep -q '"warnings":\[\]' && echo "$logs" | grep -q '"errors":\[\]' && ok "无错误时汇总为空" || bad "无错误时汇总为空" "$logs"
act=$(curl -s -b "$JAR" "$BASE/api/admin/activity")
echo "$act" | grep -q '"activity"' && ok "活动接口可读" || bad "活动接口可读" "$act"
echo "$act" | grep -q '登录' && ok "活动含登录记录" || bad "活动含登录记录" "$act"
code=$(curl -s -o /dev/null -w "%{http_code}" -b "$JAR" -H 'Content-Type: application/json' -X PUT -d '{"limit":10}' "$BASE/api/admin/log-limit")
check "$code" 200 "日志上限可调整"
lim=$(curl -s -b "$JAR" "$BASE/api/admin/logs")
echo "$lim" | grep -q '"limit":10' && ok "日志上限已生效" || bad "日志上限已生效" "$lim"
code=$(curl -s -o /dev/null -w "%{http_code}" -b "$JAR" -H 'Content-Type: application/json' -X PUT -d '{"limit":20,"target":"activity"}' "$BASE/api/admin/log-limit")
check "$code" 200 "活动日志上限可调整"
actlim=$(curl -s -b "$JAR" "$BASE/api/admin/activity" | python3 -c 'import json,sys;print(json.load(sys.stdin).get("limit"))')
check "$actlim" 20 "活动日志上限已生效"

# Manual scan notifies online pages: /api/presence reports the running task.
start_scan
p=$(curl -s -H 'Content-Type: application/json' -d '{"sid":"visitor12345678"}' "$BASE/api/presence")
echo "$p" | grep -q '"automation"' || bad "扫描时 presence 返回任务提示" "$p"
wait_done

# Presence: online count includes anonymous visitors (no login cookie).
p=$(curl -s -H 'Content-Type: application/json' -d '{"sid":"visitor12345678"}' "$BASE/api/presence")
echo "$p" | grep -q '"online":1' && ok "访客计入在线人数" || bad "访客计入在线人数" "$p"
p2=$(curl -s -H 'Content-Type: application/json' -d '{"sid":"visitor12345678"}' "$BASE/api/presence")
echo "$p2" | grep -q '"online":1' && ok "同一访客不重复计数" || bad "同一访客不重复计数" "$p2"
p3=$(curl -s -H 'Content-Type: application/json' -d '{"sid":"visitor87654321"}' "$BASE/api/presence")
echo "$p3" | grep -q '"online":2' && ok "不同访客分别计数" || bad "不同访客分别计数" "$p3"

# A broken file must stay hidden and be listed as a warning in the finished summary.
printf 'not a video' > "$TMP/media/broken.mkv"
start_scan
wait_done
s=$(status)
echo "$s" | grep -q '"running":false' && ok "含损坏文件时任务仍结束" || bad "含损坏文件时任务仍结束" "$s"
echo "$s" | grep -q 'broken' && echo "$s" | grep -q 'warnings' && ok "完成后日志列出 warning 明细" || bad "完成后日志列出 warning 明细" "$s"
check "$(curl -s "$BASE/api/feed?limit=10" | grep -c '"title":"broken"')" 0 "损坏文件未发布"

echo
if [ "$FAILS" -eq 0 ]; then echo "全部通过"; exit 0; fi
echo "失败 $FAILS 项"; exit 1
