#!/usr/bin/env bash
# Draws the window's icon files from their one source, crates/glut-gui/assets/app-icon.svg, after a change of it: the
# macOS app's (.icns), Windows's (.ico) and Linux's (.png). They are checked in, so that a release needs none of these
# tools. macOS alone has `iconutil`; `rsvg-convert` comes with `brew install librsvg`.
set -euo pipefail

cd "$(dirname "$0")/../crates/glut-gui/assets"
for tool in rsvg-convert iconutil python3; do
  command -v "$tool" >/dev/null || { echo "$tool is missing (rsvg-convert: brew install librsvg)" >&2; exit 1; }
done
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT

iconset="$scratch/Glut.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  double=$((size * 2))
  rsvg-convert -w "$size" -h "$size" app-icon.svg -o "$iconset/icon_${size}x${size}.png"
  rsvg-convert -w "$double" -h "$double" app-icon.svg -o "$iconset/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$iconset" -o app-icon.icns

# macOS leaves a margin around an icon, the others draw theirs to the edge.
sed 's/viewBox="0 0 1024 1024"/viewBox="88 88 848 848"/' app-icon.svg > "$scratch/tight.svg"
grep -q 'viewBox="88 88 848 848"' "$scratch/tight.svg" || { echo "app-icon.svg has another viewBox" >&2; exit 1; }
rsvg-convert -w 256 -h 256 "$scratch/tight.svg" -o app-icon.png
sizes=(16 20 24 32 40 48 64 256)
for size in "${sizes[@]}"; do
  rsvg-convert -w "$size" -h "$size" "$scratch/tight.svg" -o "$scratch/$size.png"
done
python3 -I - app-icon.ico "${sizes[@]/#/$scratch/}" <<'PY'
import struct, sys

out, *files = sys.argv[1:]
pictures = [open(f"{name}.png", "rb").read() for name in files]
at = 6 + 16 * len(pictures)
rows = b""
for picture in pictures:
    # A PNG's width; 256 is written as 0.
    width = struct.unpack(">I", picture[16:20])[0] % 256
    rows += struct.pack("<BBBBHHII", width, width, 0, 0, 1, 32, len(picture), at)
    at += len(picture)
with open(out, "wb") as file:
    file.write(struct.pack("<HHH", 0, 1, len(pictures)) + rows + b"".join(pictures))
PY
ls -l app-icon.*
