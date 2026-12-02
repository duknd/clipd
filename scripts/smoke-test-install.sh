#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Run after installing a clipd package: the binaries are on PATH, the daemon
# starts far enough to print its version, and every library of the popup resolves.
set -euo pipefail

clipd --version
popup="$(command -v clipd-popup)"
missing="$(ldd "${popup}" | grep 'not found' || true)"
if [[ -n "${missing}" ]]; then
  echo "error: clipd-popup has unresolved libraries:" >&2
  echo "${missing}" >&2
  exit 1
fi
echo "installed package OK"
