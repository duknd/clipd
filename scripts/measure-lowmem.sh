#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

DAEMON_BIN="${DAEMON_BIN:-target/release/clipd}"
POPUP_BIN="${POPUP_BIN:-target/release/clipd-popup}"
MAX_DAEMON_RSS_KIB="${MAX_DAEMON_RSS_KIB:-15360}"
DISPLAY_NUM="${DISPLAY_NUM:-:98}"

if [[ ! -x "${DAEMON_BIN}" ]]; then
  echo "error: clipd binary not found at ${DAEMON_BIN}" >&2
  exit 1
fi
if [[ ! -x "${POPUP_BIN}" ]]; then
  echo "error: clipd-popup binary not found at ${POPUP_BIN}" >&2
  exit 1
fi

echo "[1/5] Checking daemon DT_NEEDED does not link libgtk-4..."
if readelf -d "${DAEMON_BIN}" | grep -q 'libgtk-4\.so'; then
  echo "FAIL: ${DAEMON_BIN} links libgtk-4.so!" >&2
  exit 1
fi
echo "OK: ${DAEMON_BIN} has no libgtk-4 dependency."

TMP_HOME="$(mktemp -d)"
export HOME="${TMP_HOME}"
export XDG_SESSION_TYPE="x11"
export DISPLAY="${DISPLAY_NUM}"
export XDG_DATA_HOME="${HOME}/data"
export XDG_CONFIG_HOME="${HOME}/cfg"
export RUST_LOG="info"
unset WAYLAND_DISPLAY || true

# Ensure sibling clipd-popup is discoverable via PATH as well
export PATH="$(cd "$(dirname "${POPUP_BIN}")" && pwd):${PATH}"

Xvfb "${DISPLAY_NUM}" -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!

DAEMON_PID=""
cleanup() {
  if [[ -n "${DAEMON_PID}" ]]; then
    kill "${DAEMON_PID}" 2>/dev/null || true
  fi
  kill "${XVFB_PID}" 2>/dev/null || true
  rm -rf "${TMP_HOME}"
}
trap cleanup EXIT

sleep 1

seed_db() {
  local count="$1"
  local db="${XDG_DATA_HOME}/clipd/clipd.db"
  python3 - "$db" "$count" <<'PY'
import hashlib, sqlite3, sys, time
db_path, count = sys.argv[1], int(sys.argv[2])
conn = sqlite3.connect(db_path)
conn.execute("PRAGMA journal_mode = WAL")
now = int(time.time())
existing = conn.execute("SELECT COUNT(*) FROM items").fetchone()[0]
rows = []
for i in range(existing + 1, count + 1):
    txt = f"seed clipboard item #{i} — Đường Nguyễn Huệ {i}"
    h = hashlib.sha256(txt.encode()).digest()
    rows.append(("text", "text/plain;charset=utf-8", h, txt, txt.lower(), txt[:80], 0, now - i, now - i))
conn.executemany(
    "INSERT OR IGNORE INTO items(kind, mime, hash, text, folded, preview, pinned, created_at, last_used_at) VALUES (?,?,?,?,?,?,?,?,?)",
    rows,
)
conn.commit()
conn.close()
PY
}

read_smaps() {
  local pid="$1"
  awk '/^(Rss|Pss|Anonymous):/ {printf "%s=%s ", $1, $2}' "/proc/${pid}/smaps_rollup"
}

check_daemon_rss() {
  local pid="$1"
  local label="$2"
  local rss_kib
  rss_kib="$(awk '/^Rss:/ {print $2}' "/proc/${pid}/smaps_rollup")"
  local summary
  summary="$(read_smaps "${pid}")"
  echo "  [${label}] ${summary}"
  if [[ "${rss_kib}" -gt "${MAX_DAEMON_RSS_KIB}" ]]; then
    echo "FAIL: daemon RSS ${rss_kib} KiB > ${MAX_DAEMON_RSS_KIB} KiB at ${label}" >&2
    exit 1
  fi
}

measure_case() {
  local count="$1"
  local log_file="${TMP_HOME}/clipd-${count}.log"
  echo "[*] Measuring ${count} items..."

  dbus-run-session -- bash -c "
    set -euo pipefail
    \"${DAEMON_BIN}\" --daemon >\"${log_file}\" 2>&1 &
    DPID=\$!
    sleep 1
    echo \$DPID > \"${TMP_HOME}/dpid\"
    # Wait until DB is created
    for _ in \$(seq 1 30); do
      [[ -f \"${XDG_DATA_HOME}/clipd/clipd.db\" ]] && break
      sleep 0.1
    done
    kill \$DPID
    wait \$DPID 2>/dev/null || true
  "

  seed_db "${count}"

  dbus-run-session -- bash -c "
    set -euo pipefail
    \"${DAEMON_BIN}\" --daemon >\"${log_file}\" 2>&1 &
    DPID=\$!
    sleep 1
    awk '/^(Rss|Pss|Anonymous):/ {printf \"%s=%s \", \$1, \$2}' \"/proc/\${DPID}/smaps_rollup\" > \"${TMP_HOME}/idle-${count}\"

    # Warm-up toggle (discard cold cache run), then measure 3 toggles
    \"${DAEMON_BIN}\" --toggle
    sleep 0.6
    \"${DAEMON_BIN}\" --toggle
    sleep 0.3

    for _ in 1 2 3; do
      \"${DAEMON_BIN}\" --toggle
      sleep 0.6
      if [[ ! -f \"${TMP_HOME}/popup-${count}\" ]] && pgrep -x clipd-popup >/dev/null 2>&1; then
        PPID_VAL=\$(pgrep -x clipd-popup | head -n1)
        awk '/^(Rss|Pss|Anonymous):/ {printf \"%s=%s \", \$1, \$2}' \"/proc/\${PPID_VAL}/smaps_rollup\" > \"${TMP_HOME}/popup-${count}\" || true
      fi
      \"${DAEMON_BIN}\" --toggle
      sleep 0.3
    done

    awk '/^(Rss|Pss|Anonymous):/ {printf \"%s=%s \", \$1, \$2}' \"/proc/\${DPID}/smaps_rollup\" > \"${TMP_HOME}/after-${count}\"
    \"${DAEMON_BIN}\" --quit || kill \$DPID
    wait \$DPID 2>/dev/null || true
  "

  echo "  [${count} idle ] $(cat "${TMP_HOME}/idle-${count}")"
  if [[ -f "${TMP_HOME}/popup-${count}" ]]; then
    echo "  [${count} popup] $(cat "${TMP_HOME}/popup-${count}")"
  fi
  echo "  [${count} after] $(cat "${TMP_HOME}/after-${count}")"

  local idle_rss after_rss
  idle_rss="$(sed -n 's/.*Rss:\s*\([0-9]*\).*/\1/p' "${TMP_HOME}/idle-${count}")"
  after_rss="$(sed -n 's/.*Rss:\s*\([0-9]*\).*/\1/p' "${TMP_HOME}/after-${count}")"
  if [[ -n "${idle_rss}" && "${idle_rss}" -gt "${MAX_DAEMON_RSS_KIB}" ]]; then
    echo "FAIL: idle daemon RSS ${idle_rss} KiB > ${MAX_DAEMON_RSS_KIB} KiB" >&2
    exit 1
  fi
  if [[ -n "${after_rss}" && "${after_rss}" -gt "${MAX_DAEMON_RSS_KIB}" ]]; then
    echo "FAIL: post-close daemon RSS ${after_rss} KiB > ${MAX_DAEMON_RSS_KIB} KiB" >&2
    exit 1
  fi

  grep -E 'first frame after toggle:' "${log_file}" || echo "  (no first-frame log line captured)"
}

measure_case 1000
measure_case 50000

echo "PASS: measure-lowmem completed within ${MAX_DAEMON_RSS_KIB} KiB daemon RSS budget."
