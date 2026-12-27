#!/usr/bin/env bash
# The pictures of Glut's window on the website and in the README, from its invented project: nothing of anybody's is on
# them. Run it after a change of the window's look, and look at them before you commit.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --locked -p glut-gui --features shots
gui="${CARGO_TARGET_DIR:-target}/debug/glut-gui"
size=1360x860

for lang in en de; do
  "$gui" look --page behind-grid --dark --lang "$lang" --window "$size" --shot "site/static/window-$lang-dark.png"
  "$gui" look --page overview-file --lang "$lang" --window "$size" --shot "site/static/window-$lang-light.png"
done
cp site/static/window-en-dark.png docs/images/window.png
