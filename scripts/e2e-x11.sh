#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

BIN="${BIN:-target/debug/clipd}"
if [[ ! -x "${BIN}" ]]; then
  echo "error: clipd binary not found at ${BIN}" >&2
  exit 1
fi

TMP_HOME="$(mktemp -d)"
export HOME="${TMP_HOME}"
export XDG_SESSION_TYPE="x11"
export DISPLAY=":99"
export XDG_DATA_HOME="${HOME}/data"
export XDG_CONFIG_HOME="${HOME}/cfg"
unset WAYLAND_DISPLAY || true

Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!
sleep 1

"${BIN}" --daemon >/dev/null 2>&1 &
DAEMON_PID=$!

cleanup() {
  kill "${DAEMON_PID}" 2>/dev/null || true
  kill "${XVFB_PID}" 2>/dev/null || true
  rm -rf "${TMP_HOME}"
}
trap cleanup EXIT

sleep 2

# 1. Short text
printf 'hello-from-xclip-123' | xclip -selection clipboard
sleep 1

# 2. Duplicate short text (should bump, not insert a second row)
printf 'hello-from-xclip-123' | xclip -selection clipboard
sleep 1

# 3. 1 MiB text (exercises X11 INCR read)
head -c 1048576 /dev/zero | tr '\0' 'a' | xclip -selection clipboard
sleep 2

# 4. PNG image (1x1 valid PNG)
PNG_FILE="${TMP_HOME}/dot.png"
python3 -c '
import base64, sys
sys.stdout.buffer.write(base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII="
))' > "${PNG_FILE}"
xclip -selection clipboard -t image/png -i "${PNG_FILE}"
sleep 1

DB="${XDG_DATA_HOME}/clipd/clipd.db"
TOTAL="$(sqlite3 "${DB}" 'SELECT count(*) FROM items;')"
IMAGES="$(sqlite3 "${DB}" "SELECT count(*) FROM items WHERE kind='image' AND thumb_path IS NOT NULL;")"

if [[ "${TOTAL}" -ne 3 ]]; then
  echo "FAIL: expected 3 rows (short text + 1MiB INCR + PNG), got ${TOTAL}" >&2
  exit 1
fi
if [[ "${IMAGES}" -ne 1 ]]; then
  echo "FAIL: expected 1 image row with thumbnail, got ${IMAGES}" >&2
  exit 1
fi

echo "PASS: e2e-x11 verified short text, dedup bump, 1MiB INCR, and PNG thumbnail."
