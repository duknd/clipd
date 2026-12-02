# Hotkey & Compositor Setup

## GNOME (Wayland & X11)
Run `clipd --setup` (automatically triggered on first daemon start), then log out and back in once.
- Enables `clipd-legacy@duknd.github.io` (GNOME 42–44) and `clipd@duknd.github.io` (GNOME 45+).
- Backs up `org.gnome.shell.keybindings toggle-message-tray` and frees `<Super>v` for `clipd`.
- Other clipboard extensions (Clipboard Indicator, Pano, GPaste) often bind `<Super>v` too. Disable them, or give clipd another shortcut:
  `gsettings set org.gnome.shell.extensions.clipd toggle-shortcut "['<Super><Alt>v']"`

## KDE Plasma 6
1. Disable or rebind Klipper's `Meta+V` shortcut in **System Settings → Shortcuts → Klipper**.
2. Add a custom shortcut in **System Settings → Shortcuts → Add Command**:
   - Command: `clipd --toggle`
   - Shortcut: `Meta+V`

## Hyprland
Add to `~/.config/hypr/hyprland.conf`:
```ini
bind = SUPER, V, exec, clipd --toggle
windowrulev2 = float, class:^(io.github.duknd.ClipdPopup)$
```

## Sway
Add to `~/.config/sway/config`:
```ini
bindsym $mod+v exec clipd --toggle
for_window [app_id="io.github.duknd.ClipdPopup"] floating enable
```

## XFCE / i3 / Other X11 DEs
Bind `Super+V` to `clipd --toggle` in your desktop environment's keyboard shortcut settings.
