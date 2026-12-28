#!/usr/bin/env bash
# The pictures of Glut's window on the website and in the README, from its invented project: nothing of anybody's is on
# them. Run it after a change of the window's look, and look at them before you commit. Twice as many pixels as they are
# shown at, for screens of double density; WebP without loss is still smaller than a PNG of half of them.
# It needs cwebp (`brew install webp`), and for the picture of the plugins' page the Mermaid plugin as its release script
# leaves it: `GLUT_MERMAID=<glut-mermaid>/dist`; without it that picture stays as it is.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --locked -p glut-gui --features shots
gui="${CARGO_TARGET_DIR:-target}/debug/glut-gui"
drawn="$(mktemp -d)"
trap 'rm -r "$drawn"' EXIT

# picture <file without its ending> <page> <more of the look>
picture() {
  local file="$1" page="$2"
  shift 2
  "$gui" look --page "$page" --window 1360x860 "$@" --scale 2 --shot "$drawn/picture.png"
  cwebp -quiet -lossless -m 6 "$drawn/picture.png" -o "$file.webp"
}

for lang in en de; do
  picture "site/static/window-$lang-dark" behind-grid --dark --lang "$lang"
  picture "site/static/window-$lang-light" overview-file --lang "$lang"
  if [ -n "${GLUT_MERMAID:-}" ]; then
    picture "site/static/plugin-mermaid-$lang" diagram --window 1180x760 --plugin "$GLUT_MERMAID" --dark --lang "$lang"
  fi
done
cp site/static/window-en-dark.webp docs/images/window.webp
picture docs/images/team team-guided --dark --lang en
