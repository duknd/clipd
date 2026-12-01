#!/usr/bin/env bash
set -euo pipefail

PID="$(pgrep -x clipd | head -n1 || true)"
if [[ -z "${PID}" ]]; then
  echo "error: clipd daemon is not running" >&2
  exit 1
fi

RSS_KB="$(awk '/VmRSS:/ {print $2}' "/proc/${PID}/status")"
RSS_MB="$(awk "BEGIN {printf \"%.2f\", ${RSS_KB} / 1024}")"
echo "clipd PID=${PID} RSS=${RSS_MB} MiB (${RSS_KB} KiB)"

if command -v pidstat >/dev/null 2>&1; then
  echo "Sampling CPU usage for 5s..."
  pidstat -p "${PID}" 1 5
else
  ps -p "${PID}" -o pid,pcpu,pmem,rss,comm
fi
