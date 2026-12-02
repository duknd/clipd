#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Installs clipd from GitHub Releases with the package that fits this system:
# a .deb on Debian/Ubuntu, an .rpm on Fedora, the portable tarball elsewhere.
#
#   curl -fsSL https://raw.githubusercontent.com/duknd/clipd/master/scripts/install.sh | bash
#   curl -fsSL https://raw.githubusercontent.com/duknd/clipd/master/scripts/install.sh | bash -s -- --uninstall
#
# Environment:
#   CLIPD_VERSION      install this version (e.g. 0.1.0) instead of the latest release
#   CLIPD_RELEASE_URL  download the assets from this base URL instead of GitHub
#                      (a mirror or a local test server; needs CLIPD_VERSION)
set -euo pipefail

REPO="duknd/clipd"
APP_ID="io.github.duknd.Clipd"
TARBALL_UNINSTALLER="/usr/local/share/clipd/uninstall.sh"
GNOME_EXTENSION_DIR="/usr/share/gnome-shell/extensions"
TMP_DIR=""
SUDO=""

say() { printf '==> %s\n' "$*" >&2; }
die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}
has() { command -v "$1" >/dev/null 2>&1; }

usage() {
  cat <<'EOF'
Usage: install.sh [--uninstall]

Installs the latest clipd release (or CLIPD_VERSION) for this distribution,
then runs "clipd --setup" for the current user. --uninstall removes it again.
EOF
}

cleanup() { if [[ -n "${TMP_DIR}" ]]; then rm -rf "${TMP_DIR}"; fi; }

init_sudo() {
  if [[ "${EUID}" -eq 0 ]]; then
    SUDO=""
  else
    has sudo || die "sudo is needed to install packages; run this script as root instead"
    SUDO="sudo"
  fi
}

resolve_version() {
  if [[ -n "${CLIPD_VERSION:-}" ]]; then
    echo "${CLIPD_VERSION#v}"
    return
  fi
  [[ -z "${CLIPD_RELEASE_URL:-}" ]] || die "CLIPD_RELEASE_URL needs CLIPD_VERSION"
  local url
  url="$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/${REPO}/releases/latest")" ||
    die "could not look up the latest release (none published yet, or GitHub is unreachable)"
  [[ "${url}" == */releases/tag/v* ]] || die "no published clipd release found"
  echo "${url##*/tag/v}"
}

# Prints the release asset whose name matches the extended regex $1.
asset_matching() {
  awk '{ sub(/^\*/, "", $2); print $2 }' "${TMP_DIR}/SHA256SUMS" | grep -E "$1" | head -n1 || true
}

# Downloads release asset $1 into TMP_DIR, checks it against SHA256SUMS, prints its path.
# Callers must assign the result to a variable: a failing $(fetch) used directly as a
# command argument would not stop the script under set -e.
fetch() {
  local name="$1"
  [[ -n "${name}" ]] || die "this release has no package for this system"
  say "Downloading ${name}"
  curl -fsSL --retry 3 -o "${TMP_DIR}/${name}" "${BASE_URL}/${name}" || die "download failed: ${BASE_URL}/${name}"
  (cd "${TMP_DIR}" && awk -v n="${name}" '$2 == n || $2 == "*" n' SHA256SUMS | sha256sum -c --status -) ||
    die "checksum mismatch for ${name}"
  chmod 644 "${TMP_DIR}/${name}"
  echo "${TMP_DIR}/${name}"
}

install_deb() {
  say "Updating the apt package lists"
  ${SUDO} apt-get update -qq
  # The layer-shell build targets Ubuntu 26.04+; use it only where apt can satisfy it.
  local layershell
  layershell="$(asset_matching '^clipd_.*_amd64-layershell\.deb$')"
  if [[ -n "${layershell}" ]] && apt-cache show libgtk4-layer-shell0 >/dev/null 2>&1; then
    layershell="$(fetch "${layershell}")"
    if apt-get install -s "${layershell}" >/dev/null 2>&1; then
      ${SUDO} apt-get install -y "${layershell}"
      return
    fi
    say "The layer-shell build does not fit this system; using the Ubuntu 22.04 build"
  fi
  local jammy
  jammy="$(fetch "$(asset_matching '^clipd_.*_amd64-jammy\.deb$')")"
  ${SUDO} apt-get install -y "${jammy}"
}

install_rpm() {
  local rpm
  rpm="$(fetch "$(asset_matching '^clipd-.*\.x86_64\.rpm$')")"
  ${SUDO} dnf install -y "${rpm}"
}

install_tarball() {
  local tarball
  tarball="$(fetch clipd-linux-x86_64.tar.gz)"
  tar -xzf "${tarball}" -C "${TMP_DIR}"
  ${SUDO} "${TMP_DIR}/clipd-linux-x86_64/install.sh"
  if has ldconfig && ! ldconfig -p | grep -q 'libgtk-4\.so\.1'; then
    say "GTK 4 was not found: install it (gtk4 / libgtk-4-1) or the popup will not open"
  fi
}

# Digest of the installed GNOME extension files, to tell whether an install changed them.
extension_digest() {
  { cat "${GNOME_EXTENSION_DIR}"/clipd*@duknd.github.io/* 2>/dev/null || true; } | sha256sum | cut -d' ' -f1
}

# True when the running GNOME Shell has one of the clipd extensions enabled (state 1).
gnome_extension_active() {
  local uuid info
  for uuid in clipd@duknd.github.io clipd-legacy@duknd.github.io; do
    info="$(gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell \
      --method org.gnome.Shell.Extensions.GetExtensionInfo "${uuid}" 2>/dev/null)" || continue
    [[ "${info}" == *"'state': <1.0>"* ]] && return 0
  done
  return 1
}

dbus_call() {
  gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
    --method "org.freedesktop.DBus.$1" "${@:2}"
}

# Replaces a running daemon with the installed binary. D-Bus activation starts it with
# the session's environment instead of this terminal's.
restart_daemon() {
  if ! has gdbus || ! dbus_call GetId >/dev/null 2>&1; then
    say "Installed. clipd starts at your next login."
    return
  fi
  clipd --quit || true
  local _
  for _ in $(seq 1 50); do
    dbus_call NameHasOwner "${APP_ID}" 2>/dev/null | grep -q true || break
    sleep 0.1
  done
  if dbus_call StartServiceByName "${APP_ID}" 0 >/dev/null 2>&1; then
    say "Installed. clipd is running the new version; no need to log out."
  else
    say "Installed. clipd starts at your next login."
  fi
}

# GNOME Shell loads extension code only at login, so only a new or changed extension
# needs one; every other install just restarts the daemon.
finish_for_user() {
  local digest_before="$1"
  clipd --setup
  if [[ "${XDG_CURRENT_DESKTOP:-}" == *GNOME* ]] &&
    { [[ "$(extension_digest)" != "${digest_before}" ]] || ! gnome_extension_active; }; then
    say "Installed. Log out and back in once so GNOME Shell loads the updated clipd extension."
    return
  fi
  restart_daemon
}

do_install() {
  [[ "$(uname -m)" == "x86_64" ]] || die "releases are built for x86_64 only (this is $(uname -m)); build from source instead"
  has curl || die "curl is required"
  has sha256sum || die "sha256sum is required"
  init_sudo

  local version
  version="$(resolve_version)"
  BASE_URL="${CLIPD_RELEASE_URL:-https://github.com/${REPO}/releases/download/v${version}}"
  TMP_DIR="$(mktemp -d)"
  # apt reads local packages as the _apt user, which cannot enter a 0700 directory.
  chmod 755 "${TMP_DIR}"
  say "Installing clipd ${version}"
  local digest_before
  digest_before="$(extension_digest)"
  curl -fsSL --retry 3 -o "${TMP_DIR}/SHA256SUMS" "${BASE_URL}/SHA256SUMS" ||
    die "could not download SHA256SUMS for clipd ${version}"

  if has apt-get && has dpkg; then
    install_deb
  elif has dnf; then
    install_rpm
  else
    install_tarball
  fi

  if [[ "${EUID}" -eq 0 ]]; then
    say "Installed. Run 'clipd --setup' as your desktop user (not root) to finish."
  else
    finish_for_user "${digest_before}"
  fi
}

do_uninstall() {
  init_sudo
  if has clipd && [[ "${EUID}" -ne 0 ]]; then
    clipd --quit || true
    clipd --unsetup || true
  fi
  if has dpkg && dpkg -s clipd >/dev/null 2>&1; then
    ${SUDO} apt-get purge -y clipd
  elif has rpm && rpm -q clipd >/dev/null 2>&1; then
    ${SUDO} dnf remove -y clipd
  elif [[ -x "${TARBALL_UNINSTALLER}" ]]; then
    ${SUDO} "${TARBALL_UNINSTALLER}"
  else
    die "clipd is not installed by a package or by this script"
  fi
  say "Removed clipd. Your history in ~/.local/share/clipd was kept."
}

main() {
  trap cleanup EXIT
  case "${1:-}" in
    "") do_install ;;
    --uninstall) do_uninstall ;;
    -h | --help) usage ;;
    *) die "unknown option: $1 (see --help)" ;;
  esac
}

# Everything runs from here, so a truncated download cannot run half a script.
main "$@"
