# DE & Packaging Test Matrix

Each backend phase (Phases 3, 6, 7) and packaging phase (Phase 8) is complete only when its corresponding rows pass.

| Environment | Session | Backend | Copy Text | Copy Image | Hotkey Popup | Auto-Paste | Terminal Paste | Fallback | Status |
|---|---|---|---|---|---|---|---|---|---|
| X11 (XFCE / i3) | X11 | X11 | Pass (`e2e-x11.sh`) | Pass (`e2e-x11.sh`) | Pending (DE) | Pending (DE) | Pending (DE) | Pending (DE) | In review (X11 watch E2E pass) |
| GNOME 42 X11 | X11 | X11 | Pending | Pending | Pending | Pending | Pending | Pending | Phase 3 |
| KDE X11 (smoke) | X11 | X11 | Pending | Pending | Pending | Pending | Pending | Pending | Phase 3 |
| GNOME 42 | Wayland | GNOME Extension | Pending | Pending | Pending | Pending | Pending | Pending | Phase 6 |
| GNOME 46+ | Wayland | GNOME Extension | Pending | Pending | Pending | Pending | Pending | Pending | Phase 6 |
| GNOME 51 | Wayland | GNOME Extension | Pending | Pending | Pending | Pending | Pending | Pending | Phase 6 |
| KDE Plasma 6.0–6.4 | Wayland | wlr-data-control | Pending | Pending | Pending | Pending | Pending | Pending | Phase 7 |
| KDE Plasma 6 (6.5+) | Wayland | ext-data-control | Pending | Pending | Pending | Pending | Pending | Pending | Phase 7 |
| Hyprland | Wayland | data-control | Pending | Pending | Pending | Pending | Pending | Pending | Phase 7 |
| Sway | Wayland | data-control | Pending | Pending | Pending | Pending | Pending | Pending | Phase 7 |
| Kubuntu (.deb) | Wayland/X11 | Packaging | Pending | Pending | Pending | Pending | Pending | Pending | Phase 8 |
| Fedora / Arch (.rpm / AUR) | Wayland/X11 | Packaging | Pending | Pending | Pending | Pending | Pending | Pending | Phase 8 |
