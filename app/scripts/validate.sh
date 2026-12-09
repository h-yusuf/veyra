#!/bin/bash
# Cross-check Veyra's readings against macOS's own tools (one-shot, read-only).
#   scripts/validate.sh [binary] [report.json]
set -euo pipefail
BIN=${1:-target/release/veyra}
OUT=${2:-shots/validate.json}
mkdir -p "$(dirname "$OUT")"
"$BIN" --self-test "$OUT" >/dev/null
M=$(grep '"metrics"' "$OUT" | sed -E 's/.*"detail": "([^"]*)".*/\1/')
get() { echo "$M" | tr ' ' '\n' | grep "^$1=" | cut -d= -f2-; }
gb() { awk -v b="$1" 'BEGIN{printf "%.2f GB", b/1073741824}'; }
PAGE=$(sysctl -n hw.pagesize)
vm() { vm_stat | awk -v k="$1" -F: '$1==k{gsub(/[ .]/,"",$2); print $2}'; }
ANON=$(vm "Anonymous pages"); PURG=$(vm "Pages purgeable"); WIRED=$(vm "Pages wired down"); COMP=$(vm "Pages occupied by compressor")
FILE=$(vm "File-backed pages")
echo "Memory total        veyra $(gb "$(get mem_total)")   sysctl $(gb "$(sysctl -n hw.memsize)")"
echo "App memory          veyra $(gb "$(get mem_app)")   vm_stat anon-purgeable $(gb $(( (ANON-PURG)*PAGE )))"
echo "Wired               veyra $(gb "$(get mem_wired)")   vm_stat $(gb $((WIRED*PAGE)))"
echo "Compressed          veyra $(gb "$(get mem_compressed)")   vm_stat $(gb $((COMP*PAGE)))"
echo "Cached files        veyra $(gb "$(get mem_cached)")   vm_stat file-backed $(gb $((FILE*PAGE)))"
echo "Swap used           veyra $(gb "$(get swap_used)")   sysctl $(sysctl -n vm.swapusage | sed -E 's/.*used = ([0-9.]+M).*/\1/')"
IF=$(get net_iface)
read -r RX TX < <(netstat -ibn -I "$IF" | awk 'NR==2{print $7, $10}')
echo "Net $IF received   veyra $(gb "$(get net_rx_total)")   netstat $(gb "$RX")"
echo "Net $IF sent       veyra $(gb "$(get net_tx_total)")   netstat $(gb "$TX")"
read -r DT DA < <(df -k / | awk 'NR==2{print $2*1024, $4*1024}')
echo "Root volume total   veyra $(gb "$(get root_total)")   df $(gb "$DT")"
echo "Root available      veyra $(gb "$(get root_available)")   df $(gb "$DA")"
echo "Volumes             veyra $(get volumes)"
echo "Battery percent     veyra $(get bat_percent)%   pmset $(pmset -g batt | grep -Eo '[0-9]+%' | head -1)"
echo "Battery cycles      veyra $(get bat_cycles)   ioreg $(ioreg -rn AppleSmartBattery | awk -F'= ' '/"CycleCount"/{print $2; exit}')"
echo "Load average (1m)   veyra $(get load1)   sysctl $(sysctl -n vm.loadavg | awk '{print $2}')"
echo "CPU total           veyra $(get cpu_total)%   (compare with Activity Monitor; changes every second)"
