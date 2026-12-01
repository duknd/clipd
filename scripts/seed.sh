#!/usr/bin/env bash
set -euo pipefail

COUNT="${1:-1000}"

if command -v wl-copy >/dev/null 2>&1 && [[ -n "${WAYLAND_DISPLAY:-}" ]]; then
  COPY_CMD=(wl-copy)
elif command -v xclip >/dev/null 2>&1 && [[ -n "${DISPLAY:-}" ]]; then
  COPY_CMD=(xclip -selection clipboard)
else
  echo "error: neither wl-copy (Wayland) nor xclip (X11) is available" >&2
  exit 1
fi

echo "Seeding ${COUNT} clipboard entries via ${COPY_CMD[*]}..."
for i in $(seq 1 "${COUNT}"); do
  printf 'clipd seed item #%s — Đường Nguyễn Huệ %s' "$i" "$i" | "${COPY_CMD[@]}"
  sleep 0.01
done
echo "Done."
