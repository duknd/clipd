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

# Wait for Xvfb to accept connections instead of sleeping a fixed time.
for _ in $(seq 1 100); do
  [[ -S "/tmp/.X11-unix/X${DISPLAY_NUM#:}" ]] && break
  sleep 0.1
done
[[ -S "/tmp/.X11-unix/X${DISPLAY_NUM#:}" ]] || { echo "FAIL: Xvfb did not start on ${DISPLAY_NUM}" >&2; exit 1; }

dbus-run-session -- bash -c "
  set -euo pipefail
  fail() { echo \"FAIL: \$*\" >&2; exit 1; }
  # Waits until clipd-popup has mapped its window, so key presses are not lost.
  wait_popup_window() {
    local pid=''
    for _ in \$(seq 1 100); do
      pid=\$(pgrep -x clipd-popup | head -n1 || true)
      [[ -n \"\$pid\" ]] && break
      sleep 0.05
    done
    [[ -n \"\$pid\" ]] || fail 'clipd-popup did not start'
    timeout 10 xdotool search --sync --onlyvisible --pid \"\$pid\" >/dev/null || fail 'clipd-popup window never became visible'
    echo \"\$pid\"
  }
  # Polls the CLIPBOARD selection until it holds the expected text.
  wait_clipboard() {
    for _ in \$(seq 1 40); do
      [[ \"\$(xclip -o -selection clipboard 2>/dev/null || true)\" == \"\$1\" ]] && return 0
      sleep 0.1
    done
    fail \"clipboard is '\$(xclip -o -selection clipboard 2>/dev/null || true)', expected '\$1' (\$2)\"
  }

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
  PPID_VAL=\$(wait_popup_window)
  tr '\0' '\n' < \"/proc/\${PPID_VAL}/environ\" | grep -qx 'XDG_ACTIVATION_TOKEN=abc-token-test' ||
    fail 'activation token was not passed to clipd-popup'

  # 2. Shift+Enter on second row (first-item) -> copy-only, daemon serves CLIPBOARD
  xdotool key Down
  sleep 0.1
  xdotool key shift+Return
  wait_clipboard 'first-item' 'Shift+Enter copy-only'

  # 3. R3-06: Esc closes popup without leaving zombie process
  \"${DAEMON_BIN}\" --toggle
  wait_popup_window >/dev/null
  xdotool key Escape
  sleep 0.4
  if ps -eo stat,comm | awk '\$2 == \"clipd-popup\" && \$1 ~ /^Z/' | grep -q clipd-popup; then
    fail 'clipd-popup left a zombie process'
  fi

  # 4. R3-03: Unauthorized D-Bus Activate(select) without valid secret is rejected
  gdbus call --session \
    --dest io.github.duknd.Clipd \
    --object-path /io/github/duknd/Clipd \
    --method org.gtk.Actions.Activate \
    select '[<(int64 2, true, \"bad-secret\")>]' '{}' >/dev/null
  sleep 0.3
  OUT_AFTER=\$(xclip -o -selection clipboard)
  [[ \"\${OUT_AFTER}\" == 'first-item' ]] || fail \"select with a bad secret changed the clipboard to '\${OUT_AFTER}'\"

  \"${DAEMON_BIN}\" --quit || true
  wait \$DPID 2>/dev/null || true
"

echo "PASS: e2e-popup-flow verified (token, Shift+Enter, no-zombie Esc, select secret guard)."
