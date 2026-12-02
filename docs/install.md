# Installing clipd

## Quick Install
```bash
curl -fsSL https://raw.githubusercontent.com/duknd/clipd/master/scripts/install.sh | bash
```

The script (`scripts/install.sh`, x86_64 only):
- downloads the latest release from GitHub Releases and checks it against `SHA256SUMS`;
- installs the `-layershell.deb` when apt can satisfy it (Ubuntu 26.04+), otherwise the `-jammy.deb` on Debian/Ubuntu, the `.rpm` with dnf, and the portable tarball elsewhere;
- uses `sudo` only for the package install, then runs `clipd --setup` as you;
- restarts the clipd daemon, so upgrades take effect at once. It asks you to log out and back in only on GNOME when the clipd Shell extension is new or changed, because GNOME Shell loads extension code at login.

Pin a version with `CLIPD_VERSION=0.1.0`:
```bash
curl -fsSL https://raw.githubusercontent.com/duknd/clipd/master/scripts/install.sh | CLIPD_VERSION=0.1.0 bash
```

To install by hand, download a package from the [Releases page](https://github.com/duknd/clipd/releases) and follow the matching section below.

## Which Package Should I Use?

| Distribution | Package | Layer-shell overlay |
|---|---|---|
| Ubuntu 22.04 / 24.04 (GNOME / X11) | `clipd_*-jammy.deb` | No |
| Ubuntu / Kubuntu 26.04+ (KDE Plasma 6 / wlroots) | `clipd_*-layershell.deb` | Yes |
| Fedora / RHEL | `clipd-*.rpm` | Yes |
| Arch Linux | `packaging/aur/PKGBUILD` | Yes |
| Other Linux (portable) | `clipd-linux-x86_64.tar.gz` | No |

## Debian / Ubuntu / Kubuntu (.deb)
```bash
sudo apt install ./clipd_*.deb
clipd --setup
```

## Fedora / RHEL (.rpm)
```bash
sudo dnf install ./clipd-*.rpm
clipd --setup
```

## Arch Linux (AUR)
Use `packaging/aur/PKGBUILD` with `makepkg -si`, then run `clipd --setup`.

## Tarball
```bash
tar xf clipd-*.tar.gz
cd clipd-*
sudo ./install.sh
clipd --setup
```
The tarball installs to `/usr/local` and keeps its uninstaller at `/usr/local/share/clipd/uninstall.sh`.

## Tray Icon
The menu has: open history, clear history (behind a submenu; pinned items are kept), and quit clipd.

| Desktop | How the icon appears |
|---|---|
| GNOME 42+ | Top bar button drawn by the clipd extension (log out and back in once after installing or upgrading). |
| KDE Plasma 6 | System tray, automatically (StatusNotifierItem). |
| Sway / Hyprland | Needs a bar with a StatusNotifierItem tray, e.g. waybar with the `tray` module. |
| Other X11 desktops | Needs a StatusNotifierItem-capable tray (XFCE Status Tray plugin, etc.). |

On GNOME the daemon does not publish a StatusNotifierItem while the clipd extension is active, so AppIndicator extensions do not show a second icon.
