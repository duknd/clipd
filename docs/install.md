# Installing clipd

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
