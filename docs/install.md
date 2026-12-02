# Installing clipd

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

## Tray Icon
The menu has: open history, clear history (behind a submenu; pinned items are kept), and quit clipd.

| Desktop | How the icon appears |
|---|---|
| GNOME 42+ | Top bar button drawn by the clipd extension (log out and back in once after installing or upgrading). |
| KDE Plasma 6 | System tray, automatically (StatusNotifierItem). |
| Sway / Hyprland | Needs a bar with a StatusNotifierItem tray, e.g. waybar with the `tray` module. |
| Other X11 desktops | Needs a StatusNotifierItem-capable tray (XFCE Status Tray plugin, etc.). |

On GNOME the daemon does not publish a StatusNotifierItem while the clipd extension is active, so AppIndicator extensions do not show a second icon.
