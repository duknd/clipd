#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

LOG_FILE="${1:-}"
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

if [[ -n "${LOG_FILE}" && -f "${LOG_FILE}" ]]; then
  echo "Latency samples from ${LOG_FILE}:"
  grep -E 'popup presented in|select_and_paste completed in' "${LOG_FILE}" | tail -n 20 || true
fi
