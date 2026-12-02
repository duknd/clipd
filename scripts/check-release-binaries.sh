#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Checks release binaries before they are packaged:
# - the daemon never links GTK, so it stays headless and small;
# - with --layer-shell, clipd-popup links libgtk4-layer-shell before libgtk-4 and
#   libwayland-client, which gtk4-layer-shell needs to wrap the Wayland calls.
set -euo pipefail

BIN_DIR="${BIN_DIR:-target/release}"

fail() {
  echo "error: $*" >&2
  exit 1
}

# Read readelf output into a variable first: "readelf | grep -q" can kill readelf
# with SIGPIPE, which pipefail would report as "not found".
daemon_needed="$(readelf -d "${BIN_DIR}/clipd")"
if grep -q 'libgtk-4\.so' <<<"${daemon_needed}"; then
  fail "clipd links libgtk-4; the daemon must stay GTK-free"
fi

[[ "${1:-}" == "--layer-shell" ]] || exit 0

popup_needed="$(readelf -d "${BIN_DIR}/clipd-popup" | grep NEEDED)"
echo "${popup_needed}"
line_of() { grep -n "$1" <<<"${popup_needed}" | head -n1 | cut -d: -f1 || true; }
ls_line="$(line_of 'libgtk4-layer-shell')"
gtk_line="$(line_of 'libgtk-4\.so')"
wl_line="$(line_of 'libwayland-client')"

[[ -n "${ls_line}" && -n "${gtk_line}" ]] || fail "clipd-popup must link libgtk4-layer-shell and libgtk-4"
((ls_line < gtk_line)) || fail "libgtk4-layer-shell must be linked before libgtk-4"
[[ -z "${wl_line}" ]] || ((ls_line < wl_line)) || fail "libgtk4-layer-shell must be linked before libwayland-client"
echo "release binaries OK"
