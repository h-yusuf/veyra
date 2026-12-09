#!/bin/bash
# Measure Veyra's own idle CPU and memory with all popovers closed.
#   scripts/measure.sh <binary> <profile: default|all> <seconds> ["key=value\\nkey=value"]
# Uses a throwaway HOME so the person's real settings are never touched.
set -euo pipefail
BIN=${1:-target/release/veyra}; PROFILE=${2:-default}; SECS=${3:-60}; EXTRA=${4:-}
H=$(mktemp -d); mkdir -p "$H/Library/Application Support/Veyra"
if [ "$PROFILE" = all ]; then
  printf 'cpu.show=1\ngpu.show=1\nmemory.show=1\nnetwork.show=1\nstorage.show=1\nsensors.show=1\nbattery.show=1\n' \
    > "$H/Library/Application Support/Veyra/settings.conf"
fi
[ -n "$EXTRA" ] && printf "%b\n" "$EXTRA" >> "$H/Library/Application Support/Veyra/settings.conf"
HOME="$H" VEYRA_DIAG=1 "$BIN" 2> "$H/diag.log" & PID=$!
trap 'kill $PID 2>/dev/null; rm -rf "$H"' EXIT
secs() { ps -o time= -p "$PID" | awk -F'[:.]' '{print $1*60+$2+$3/100}'; }
sleep 10                      # warm-up: first samples, status items created
T0=$(secs); sleep "$SECS"; T1=$(secs)
RSS=$(ps -o rss= -p "$PID")
FOOT=$(grep "^cpu=" "$H/diag.log" | tail -1 | sed -E 's/.*mem=([0-9]+)KB.*/\1/')
CPU=$(awk -v a="$T0" -v b="$T1" -v s="$SECS" 'BEGIN{printf "%.3f", (b-a)/s*100}')
echo "profile=$PROFILE window=${SECS}s cpu_avg=${CPU}% cpu_time=$(awk -v a=$T0 -v b=$T1 'BEGIN{print b-a}')s rss=$((RSS/1024))MB footprint=$((FOOT/1024))MB"
grep -v "^cpu=" "$H/diag.log" | sort | uniq -c | head -5; grep "^cpu=" "$H/diag.log" | tail -1
