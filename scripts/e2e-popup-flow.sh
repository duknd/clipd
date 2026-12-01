#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

DAEMON_BIN="${DAEMON_BIN:-target/debug/clipd}"
POPUP_BIN="${POPUP_BIN:-target/debug/clipd-popup}"
DISPLAY_NUM="${DISPLAY_NUM:-:97}"

for b in "${DAEMON_BIN}" "${POPUP_BIN}"; do
  if [[ ! -x "${b}" ]]; then
    echo "error: binary not found at ${b}" >&2
    exit 1
  fi
done

TMP_HOME="$(mktemp -d)"
export HOME="${TMP_HOME}"
export XDG_SESSION_TYPE="x11"
export DISPLAY="${DISPLAY_NUM}"
export XDG_DATA_HOME="${HOME}/data"
export XDG_CONFIG_HOME="${HOME}/cfg"
export PATH="$(cd "$(dirname "${POPUP_BIN}")" && pwd):${PATH}"
unset WAYLAND_DISPLAY || true

Xvfb "${DISPLAY_NUM}" -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB_PID=$!

cleanup() {
  kill "${XVFB_PID}" 2>/dev/null || true
  rm -rf "${TMP_HOME}"
}
trap cleanup EXIT

sleep 1

dbus-run-session -- bash -c "
  set -euo pipefail
  \"${DAEMON_BIN}\" --daemon >/dev/null 2>&1 &
  DPID=\$!
  trap 'kill \$DPID 2>/dev/null || true' EXIT
  sleep 1.5

  # Seed two clipboard items
  printf 'first-item' | xclip -selection clipboard
  sleep 0.5
  printf 'second-item' | xclip -selection clipboard
  sleep 0.5

  # 1. R3-02: Activation token propagated when daemon is already running
  XDG_ACTIVATION_TOKEN=abc-token-test \"${DAEMON_BIN}\" --toggle
  PPID_VAL=''
  for _ in \$(seq 1 40); do
    PPID_VAL=\$(pgrep -x clipd-popup | head -n1 || true)
    [[ -n \"\${PPID_VAL}\" ]] && break
    sleep 0.05
  done
  test -n \"\${PPID_VAL}\"
  tr '\0' '\n' < \"/proc/\${PPID_VAL}/environ\" | grep -qx 'XDG_ACTIVATION_TOKEN=abc-token-test'

  # 2. Shift+Enter on second row (first-item) -> copy-only, daemon serves CLIPBOARD
  sleep 0.3
  xdotool key Down
  sleep 0.1
  xdotool key shift+Return
  sleep 0.5
  OUT=\$(xclip -o -selection clipboard)
  test \"\${OUT}\" = 'first-item'

  # 3. R3-06: Esc closes popup without leaving zombie process
  \"${DAEMON_BIN}\" --toggle
  for _ in \$(seq 1 40); do
    pgrep -x clipd-popup >/dev/null && break
    sleep 0.05
  done
  sleep 0.2
  xdotool key Escape
  sleep 0.4
  if ps -eo stat,comm | awk '\$2 == \"clipd-popup\" && \$1 ~ /^Z/' | grep -q clipd-popup; then
    echo 'FAIL: clipd-popup left a zombie process' >&2
    exit 1
  fi

  # 4. R3-03: Unauthorized D-Bus Activate(select) without valid secret is rejected
  gdbus call --session \
    --dest io.github.duknd.Clipd \
    --object-path /io/github/duknd/Clipd \
    --method org.gtk.Actions.Activate \
    select '[<(int64 2, true, \"bad-secret\")>]' '{}' >/dev/null
  sleep 0.3
  OUT_AFTER=\$(xclip -o -selection clipboard)
  test \"\${OUT_AFTER}\" = 'first-item'

  \"${DAEMON_BIN}\" --quit || true
  wait \$DPID 2>/dev/null || true
"

echo "PASS: e2e-popup-flow verified (token, Shift+Enter, no-zombie Esc, select secret guard)."
