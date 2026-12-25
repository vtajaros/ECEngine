#!/usr/bin/env bash
# Measures exact total RSS memory (MB) of running ECEngine processes
# (either Tauri/WebKitGTK or Electron/Chromium).
set -euo pipefail

sum_rss_mb() {
  local pattern="$1"
  local label="$2"
  local rows
  rows=$(ps -eo pid,rss,comm,args --no-headers | grep -E "$pattern" | grep -v grep | grep -v "measure-ram.sh" || true)
  if [[ -z "$rows" ]]; then
    echo "[$label] Not running"
    return
  fi
  local total_kb=0
  local count=0
  echo "[$label] Processes:"
  while IFS= read -r line; do
    local pid rss comm
    pid=$(awk '{print $1}' <<< "$line")
    rss=$(awk '{print $2}' <<< "$line")
    comm=$(awk '{print $3}' <<< "$line")
    total_kb=$((total_kb + rss))
    count=$((count + 1))
    printf "  PID %-7s %-22s %6.1f MB\n" "$pid" "$comm" "$(awk "BEGIN {printf \"%.1f\", $rss/1024}")"
  done <<< "$rows"
  printf "  ==> TOTAL (%d procs): %.1f MB RSS\n\n" "$count" "$(awk "BEGIN {printf \"%.1f\", $total_kb/1024}")"
}

sum_rss_mb "ecengine-desktop|WebKitWebProcess|WebKitNetworkProcess|WebKitGPUProcess" "Tauri + WebKitGTK"
sum_rss_mb "ecengine.*electron|electron.*ecengine|/ECEngine/out/main" "Electron + Chromium"
