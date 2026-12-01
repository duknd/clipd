# Uninstalling clipd

Run `clipd --unsetup` **before** removing the package so your user keybindings and GNOME extension list are restored cleanly:

```bash
clipd --unsetup
```

Then remove the package:
- Debian/Ubuntu: `sudo apt remove clipd`
- Fedora: `sudo dnf remove clipd`
- Arch: `sudo pacman -R clipd`
- Tarball: `sudo ./uninstall.sh`

Your clipboard history in `~/.local/share/clipd` is preserved unless you remove it manually.
