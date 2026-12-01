#!/usr/bin/env bash
set -euo pipefail

PREFIX="${PREFIX:-/usr/local}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="${SCRIPT_DIR}"
if [[ -f "${SCRIPT_DIR}/../../Cargo.toml" ]]; then
  ROOT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"
fi

BIN_PATH="${BIN_PATH:-${ROOT_DIR}/target/release/clipd}"
if [[ ! -x "${BIN_PATH}" ]]; then
  echo "error: clipd binary not found at ${BIN_PATH}" >&2
  exit 1
fi

install -Dm755 "${BIN_PATH}" "${PREFIX}/bin/clipd"
install -Dm644 "${ROOT_DIR}/data/io.github.duknd.Clipd.desktop" "${PREFIX}/share/applications/io.github.duknd.Clipd.desktop"
install -Dm644 "${ROOT_DIR}/data/io.github.duknd.Clipd.service" "${PREFIX}/share/dbus-1/services/io.github.duknd.Clipd.service"
install -Dm644 "${ROOT_DIR}/data/icons/io.github.duknd.Clipd.svg" "${PREFIX}/share/icons/hicolor/scalable/apps/io.github.duknd.Clipd.svg"

if [[ "${PREFIX}" == "/usr" || "${PREFIX}" == "/usr/local" ]]; then
  install -Dm644 "${ROOT_DIR}/data/clipd-autostart.desktop" "/etc/xdg/autostart/clipd-autostart.desktop"
  EXT_BASE="/usr/share/gnome-shell/extensions"
  SCHEMA_DIR="/usr/share/glib-2.0/schemas"
else
  mkdir -p "${HOME}/.config/autostart"
  install -Dm644 "${ROOT_DIR}/data/clipd-autostart.desktop" "${HOME}/.config/autostart/clipd-autostart.desktop"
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

echo "Installed clipd to ${PREFIX}. Run 'clipd --setup' as your user."
