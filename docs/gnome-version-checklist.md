# GNOME Shell Version Checklist

When a new GNOME Shell release ships:

1. Verify `global.stage?.context?.get_backend?.()` or `Clutter.get_default_backend()` still exposes `get_default_seat().create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE)`.
2. Verify `global.display.get_selection()` (`owner-changed`, `transfer_async`, `set_owner`) and `Meta.SelectionSourceMemory.new` signatures.
3. Verify `global.create_app_launch_context(timestamp, -1)` passes a valid Wayland activation token to `clipd --toggle` so `gtk_window_present` focuses the popup immediately.
4. Test `CaptureTarget`, `PasteInto`, `GetContent`, `SetContent`, and sender verification (`gdbus call` from an unauthorized client must fail).
5. Add the new major version string to `extension/clipd@duknd.github.io/metadata.json` (`shell-version`), update `docs/test-matrix.md`, and tag a release.
