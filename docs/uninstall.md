# Uninstalling clipd

If you installed with the one-line installer, the same script removes clipd (it runs `clipd --unsetup` first):
```bash
curl -fsSL https://raw.githubusercontent.com/duknd/clipd/master/scripts/install.sh | bash -s -- --uninstall
```

## Manual Removal

Run `clipd --unsetup` **before** removing the package so your user keybindings and GNOME extension list are restored cleanly:

```bash
clipd --unsetup
```

Then remove the package:
- Debian/Ubuntu: `sudo apt purge clipd` (`purge` also removes `/etc/xdg/autostart/clipd-autostart.desktop`)
- Fedora: `sudo dnf remove clipd`
- Arch: `sudo pacman -R clipd`
- Tarball: `sudo /usr/local/share/clipd/uninstall.sh`

Your clipboard history in `~/.local/share/clipd` and settings in `~/.config/clipd` are preserved. To delete them too:
```bash
rm -rf ~/.local/share/clipd ~/.config/clipd
```
