#!/usr/bin/env bash
# Deploy a freshly built binary + web assets, taking a backup first and pruning old backups.
#
#   scripts/deploy.sh                      # uses /opt/shorts-tube, keeps 5 backups
#   TARGET=/srv/shorts-tube KEEP=10 scripts/deploy.sh
#   DRY_RUN=1 scripts/deploy.sh            # show what would happen
#
# Backups are timestamped pairs:
#   data/backup-YYYYmmdd-HHMM.db      (SQLite online backup)
#   ../shorts-tube-web-YYYYmmdd-HHMM.tgz
# Old pairs beyond KEEP (default 5) are deleted, oldest first — this is what stops the data
# directory from quietly growing by ~60 MB per deploy.
set -euo pipefail
cd "$(dirname "$0")/.."
REPO=$(pwd)

TARGET=${TARGET:-/opt/shorts-tube}
KEEP=${KEEP:-5}
DRY_RUN=${DRY_RUN:-0}
SUPERVISOR_CONF=${SUPERVISOR_CONF:-/www/server/supervisor/supervisor.conf}
PROGRAM=${PROGRAM:-shorts-tube:shorts-tube_00}
# supervisorctl is often installed outside PATH on this host (mdserver-web bundle).
SUPERVISORCTL=${SUPERVISORCTL:-$(command -v supervisorctl || true)}
if [[ -z $SUPERVISORCTL ]]; then
  for c in /www/server/mdserver-web/bin/supervisorctl /usr/local/bin/supervisorctl /usr/bin/supervisorctl; do
    [[ -x $c ]] && { SUPERVISORCTL=$c; break; }
  done
fi
[[ -x ${SUPERVISORCTL:-} ]] || { echo "找不到 supervisorctl，请用 SUPERVISORCTL=/path/to/supervisorctl 指定"; exit 1; }
HEALTH_URL=${HEALTH_URL:-http://127.0.0.1:8800/healthz}

[[ -f target/release/shortstube ]] || { echo "缺少 target/release/shortstube，先 cargo build --release"; exit 1; }
[[ -d $TARGET ]] || { echo "目标目录不存在：$TARGET"; exit 1; }
[[ $KEEP =~ ^[0-9]+$ ]] || { echo "KEEP 必须是数字"; exit 1; }

TS=$(date +%Y%m%d-%H%M)
DB_BACKUP="$TARGET/data/backup-$TS.db"
WEB_BACKUP="$(dirname "$TARGET")/$(basename "$TARGET")-web-$TS.tgz"

run() { if [[ $DRY_RUN == 1 ]]; then echo "[dry-run] $*"; else "$@"; fi; }

echo "== 1/5 备份数据库 -> $DB_BACKUP"
run sqlite3 "$TARGET/data/shorts-tube.db" ".backup '$DB_BACKUP'"

echo "== 2/5 备份 web -> $WEB_BACKUP"
run tar czf "$WEB_BACKUP" -C "$TARGET" web

echo "== 3/5 安装二进制与前端"
run cp target/release/shortstube "$TARGET/shortstube.new"
run rsync -a --delete "$REPO/web/" "$TARGET/web/"
run mv "$TARGET/shortstube.new" "$TARGET/shortstube"

echo "== 4/5 重启服务"
run "$SUPERVISORCTL" -c "$SUPERVISOR_CONF" restart "$PROGRAM"

echo "== 5/5 健康检查"
if [[ $DRY_RUN == 1 ]]; then
  echo "[dry-run] curl $HEALTH_URL"
else
  for _ in $(seq 1 30); do
    code=$(curl -s -o /dev/null -w '%{http_code}' "$HEALTH_URL" || true)
    [[ $code == 200 ]] && break
    sleep 1
  done
  [[ ${code:-} == 200 ]] || { echo "健康检查失败（$code），回滚：cp $DB_BACKUP 与 tar xzf $WEB_BACKUP"; exit 1; }
  echo "健康检查通过"
fi

# Prune: keep the newest $KEEP database backups; delete the web tarballs whose timestamp has
# no matching database backup left. Both lists are sorted by name, which sorts by timestamp.
prune() { # prune <glob> <keep> [linked-db-dir]
  local glob=$1 keep=$2 dir=${3:-}
  mapfile -t files < <(ls -1 $glob 2>/dev/null | sort)
  local n=${#files[@]}
  (( n <= keep )) && return 0
  local drop=$(( n - keep ))
  for ((i = 0; i < drop; i++)); do
    local f=${files[$i]}
    echo "  清理旧备份：$f"
    run rm -f "$f"
  done
}

echo "== 保留最近 $KEEP 份备份"
prune "$TARGET/data/backup-*.db" "$KEEP"
# Web archives are named after the directory; prune them against a matching dbs count.
prune "$(dirname "$TARGET")/$(basename "$TARGET")-web-*.tgz" "$KEEP"

echo "完成：$TS"
