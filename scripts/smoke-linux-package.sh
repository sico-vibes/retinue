#!/usr/bin/env bash
# Starts an installed or portable Linux build in an empty home and fails unless its daemon comes up and stays up.
# 0.3.1 shipped packages that opened a window but could not find their own daemon, and no check had ever started one.
#   xvfb-run -a dbus-run-session -- scripts/smoke-linux-package.sh Retinue
#   xvfb-run -a dbus-run-session -- scripts/smoke-linux-package.sh ./Retinue_x.y.z_amd64.AppImage --appimage-extract-and-run
set -euo pipefail
[ $# -ge 1 ] || { echo "usage: $0 <app> [arguments]"; exit 2; }
home="$(mktemp -d)"
export HOME="$home" XDG_DATA_HOME="$home/data" XDG_CONFIG_HOME="$home/config" XDG_CACHE_HOME="$home/cache" WEBKIT_DISABLE_DMABUF_RENDERER=1
unset RETINUE_DB_PATH
log="$home/app.log"
setsid "$@" > "$log" 2>&1 &
app=$!
finish() { kill -TERM -- "-$app" 2>/dev/null || true; sleep 2; kill -KILL -- "-$app" 2>/dev/null || true; rm -rf "$home"; }
trap finish EXIT
fail() { echo "FAILED: $1"; echo '--- the app said'; tail -n 40 "$log"; find "$home/data" -name '*.log' -exec tail -n 40 {} + 2>/dev/null || true; exit 1; }
# Only a daemon this app started counts, never one that already runs on the computer. The app runs it from a copy
# of its own, named `retinued-<id>`.
daemon() { ps -eo pid=,sid=,comm= | awk -v sid="$app" '$2 == sid && $3 ~ /^retinued/ { print $1; exit }'; }
for _ in $(seq "${SMOKE_WAIT:-90}"); do
  kill -0 "$app" 2>/dev/null || fail 'the app closed by itself'
  pid="$(daemon)"
  if [ -n "$pid" ] && [ -s "$home/data/retinue/retinue.db" ]; then
    sleep 5
    [ "$(daemon)" = "$pid" ] || fail 'the daemon started and then stopped'
    echo "The app is running and its daemon is up."
    exit 0
  fi
  sleep 1
done
[ -n "$(daemon)" ] && fail 'the daemon started but made no database'
fail 'the app opened without its daemon'
