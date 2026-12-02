#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Test-Attrappe für PM2
D=/tmp/fakepm2; mkdir -p $D; [ -f $D/api ] || echo online > $D/api; [ -f $D/worker ] || echo online > $D/worker
case "$1" in
  jlist)
    a=$(cat $D/api); w=$(cat $D/worker)
    echo "[{\"pm_id\":0,\"name\":\"api\",\"monit\":{\"cpu\":2.5,\"memory\":73400320},\"pm2_env\":{\"status\":\"$a\",\"restart_time\":$(cat $D/r 2>/dev/null || echo 0),\"pm_uptime\":1764500000000}},{\"pm_id\":1,\"name\":\"worker\",\"monit\":{\"cpu\":0,\"memory\":31457280},\"pm2_env\":{\"status\":\"$w\",\"restart_time\":1,\"pm_uptime\":1764500000000}}]";;
  start) echo online > $D/$2; echo "[PM2] started $2";;
  stop) echo stopped > $D/$2; echo "[PM2] stopped $2";;
  restart) echo online > $D/$2; n=$(cat $D/r 2>/dev/null || echo 0); echo $((n+1)) > $D/r; echo "[PM2] restarted $2";;
  logs) i=1; while [ $i -le 260 ]; do if [ $i -eq 250 ]; then echo "2026-12-01T10:00:00 ERROR Datenbank nicht erreichbar"; else echo "2026-12-01T10:00:00 $2 Zeile $i ok"; fi; i=$((i+1)); done; [ -f $D/extra ] && cat $D/extra;;
  *) echo "pm2 $*";;
esac
