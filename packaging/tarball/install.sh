#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

PREFIX="${PREFIX:-/usr/local}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="${SCRIPT_DIR}"
if [[ -f "${SCRIPT_DIR}/../../Cargo.toml" ]]; then
  ROOT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"
fi

if [[ -n "${BIN_PATH:-}" ]]; then
  BIN="${BIN_PATH}"
elif [[ -x "${SCRIPT_DIR}/clipd" ]]; then
  BIN="${SCRIPT_DIR}/clipd"
else
  BIN="${ROOT_DIR}/target/release/clipd"
fi

if [[ -n "${POPUP_BIN_PATH:-}" ]]; then
  POPUP_BIN="${POPUP_BIN_PATH}"
elif [[ -x "${SCRIPT_DIR}/clipd-popup" ]]; then
  POPUP_BIN="${SCRIPT_DIR}/clipd-popup"
else
  POPUP_BIN="${ROOT_DIR}/target/release/clipd-popup"
fi

if [[ ! -x "${BIN}" ]]; then
  echo "error: clipd binary not found (checked ${SCRIPT_DIR}/clipd and ${ROOT_DIR}/target/release/clipd)" >&2
  exit 1
fi
if [[ ! -x "${POPUP_BIN}" ]]; then
  echo "error: clipd-popup binary not found (checked ${SCRIPT_DIR}/clipd-popup and ${ROOT_DIR}/target/release/clipd-popup)" >&2
  exit 1
fi

install -Dm755 "${BIN}" "${PREFIX}/bin/clipd"
install -Dm755 "${POPUP_BIN}" "${PREFIX}/bin/clipd-popup"

sed "s|/usr/bin/clipd|${PREFIX}/bin/clipd|g" "${ROOT_DIR}/data/io.github.duknd.Clipd.desktop" \
  | install -Dm644 /dev/stdin "${PREFIX}/share/applications/io.github.duknd.Clipd.desktop"
sed "s|/usr/bin/clipd|${PREFIX}/bin/clipd|g" "${ROOT_DIR}/data/io.github.duknd.Clipd.service" \
  | install -Dm644 /dev/stdin "${PREFIX}/share/dbus-1/services/io.github.duknd.Clipd.service"
install -Dm644 "${ROOT_DIR}/data/icons/io.github.duknd.Clipd.svg" "${PREFIX}/share/icons/hicolor/scalable/apps/io.github.duknd.Clipd.svg"
install -Dm644 "${ROOT_DIR}/data/icons/io.github.duknd.Clipd-symbolic.svg" "${PREFIX}/share/icons/hicolor/symbolic/apps/io.github.duknd.Clipd-symbolic.svg"

if [[ "${PREFIX}" == "/usr" || "${PREFIX}" == "/usr/local" ]]; then
  install -Dm644 "${ROOT_DIR}/data/clipd-autostart.desktop" "/etc/xdg/autostart/clipd-autostart.desktop"
  EXT_BASE="/usr/share/gnome-shell/extensions"
  SCHEMA_DIR="/usr/share/glib-2.0/schemas"
else
  mkdir -p "${HOME}/.config/autostart"
  sed "s|Exec=clipd|Exec=${PREFIX}/bin/clipd|g" "${ROOT_DIR}/data/clipd-autostart.desktop" \
    | install -Dm644 /dev/stdin "${HOME}/.config/autostart/clipd-autostart.desktop"
  EXT_BASE="${PREFIX}/share/gnome-shell/extensions"
  SCHEMA_DIR="${PREFIX}/share/glib-2.0/schemas"
fi

install -d "${EXT_BASE}/clipd-legacy@duknd.github.io" "${EXT_BASE}/clipd@duknd.github.io"
install -Dm644 "${ROOT_DIR}/extension/clipd-legacy@duknd.github.io/"* "${EXT_BASE}/clipd-legacy@duknd.github.io/"
install -Dm644 "${ROOT_DIR}/extension/clipd@duknd.github.io/"* "${EXT_BASE}/clipd@duknd.github.io/"
install -Dm644 "${ROOT_DIR}/extension/schemas/org.gnome.shell.extensions.clipd.gschema.xml" \
  "${SCHEMA_DIR}/org.gnome.shell.extensions.clipd.gschema.xml"

if command -v glib-compile-schemas >/dev/null 2>&1; then
  glib-compile-schemas "${SCHEMA_DIR}" || true
fi

# Keep the uninstaller next to the installed files; the unpacked tarball is usually deleted.
install -Dm755 "${SCRIPT_DIR}/uninstall.sh" "${PREFIX}/share/clipd/uninstall.sh"

echo "Installed clipd to ${PREFIX}. Run '${PREFIX}/bin/clipd --setup' as your user."
