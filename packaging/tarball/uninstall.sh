#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

PREFIX="${PREFIX:-/usr/local}"

if command -v clipd >/dev/null 2>&1; then
  clipd --unsetup || true
fi

rm -f "${PREFIX}/bin/clipd" \
  "${PREFIX}/bin/clipd-popup" \
  "${PREFIX}/share/applications/io.github.duknd.Clipd.desktop" \
  "${PREFIX}/share/dbus-1/services/io.github.duknd.Clipd.service" \
  "${PREFIX}/share/icons/hicolor/scalable/apps/io.github.duknd.Clipd.svg" \
  "${PREFIX}/share/icons/hicolor/symbolic/apps/io.github.duknd.Clipd-symbolic.svg"
rm -rf "${PREFIX}/share/clipd"

if [[ "${PREFIX}" == "/usr" || "${PREFIX}" == "/usr/local" ]]; then
  rm -f "/etc/xdg/autostart/clipd-autostart.desktop"
  rm -rf "/usr/share/gnome-shell/extensions/clipd-legacy@duknd.github.io" \
    "/usr/share/gnome-shell/extensions/clipd@duknd.github.io"
  rm -f "/usr/share/glib-2.0/schemas/org.gnome.shell.extensions.clipd.gschema.xml"
else
  rm -f "${HOME}/.config/autostart/clipd-autostart.desktop"
  rm -rf "${PREFIX}/share/gnome-shell/extensions/clipd-legacy@duknd.github.io" \
    "${PREFIX}/share/gnome-shell/extensions/clipd@duknd.github.io"
  rm -f "${PREFIX}/share/glib-2.0/schemas/org.gnome.shell.extensions.clipd.gschema.xml"
fi

echo "Uninstalled clipd from ${PREFIX}. User history in ~/.local/share/clipd was preserved."
