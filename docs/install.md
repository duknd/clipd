# Installing clipd

## Which Package Should I Use?

| Distribution | Package | Layer-shell overlay |
|---|---|---|
| Ubuntu 22.04 / 24.04 (GNOME / X11) | `clipd_*_jammy.deb` | No |
| Ubuntu / Kubuntu 24.10+ (KDE Plasma 6 / wlroots) | `clipd_*_layershell.deb` | Yes |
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
