#!/usr/bin/env bash
set -euo pipefail

COUNT="${1:-1000}"
IMAGES="${2:-0}"

if command -v wl-copy >/dev/null 2>&1 && [[ -n "${WAYLAND_DISPLAY:-}" ]]; then
  COPY_CMD=(wl-copy)
  COPY_IMG_CMD=(wl-copy -t image/png)
elif command -v xclip >/dev/null 2>&1 && [[ -n "${DISPLAY:-}" ]]; then
  COPY_CMD=(xclip -selection clipboard)
  COPY_IMG_CMD=(xclip -selection clipboard -t image/png -i)
else
  echo "error: neither wl-copy (Wayland) nor xclip (X11) is available" >&2
  exit 1
fi

echo "Seeding ${COUNT} text entries via ${COPY_CMD[*]}..."
for i in $(seq 1 "${COUNT}"); do
  printf 'clipd seed item #%s — Đường Nguyễn Huệ %s' "$i" "$i" | "${COPY_CMD[@]}"
  sleep 0.01
done

if [[ "${IMAGES}" -gt 0 ]]; then
  TMP_IMG="$(mktemp --suffix=.png)"
  trap 'rm -f "${TMP_IMG}"' EXIT
  if command -v convert >/dev/null 2>&1; then
    convert -size 3840x2160 plasma:fractal "${TMP_IMG}"
  else
    python3 -c '
import base64, sys
sys.stdout.buffer.write(base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII="
))' > "${TMP_IMG}"
  fi
  echo "Seeding ${IMAGES} image entries..."
  for i in $(seq 1 "${IMAGES}"); do
    "${COPY_IMG_CMD[@]}" "${TMP_IMG}"
    sleep 0.05
  done
fi

echo "Done."
