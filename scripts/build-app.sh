#!/usr/bin/env bash
# Builds Glut.app (macOS): the window `glut-gui` in a bundle with its icon, signed ad hoc (scripts/pack-window.sh).
# `--install` copies it to /Applications. For the owner's machine while Glut is developed (glut-notes/plans/glut-gui.md,
# step 6), so with `dev-keys`, as scripts/install-dev.sh builds `glut`.
set -euo pipefail

install=false
for arg in "$@"; do
  case "$arg" in
    --install) install=true ;;
    *) echo "usage: scripts/build-app.sh [--install]" >&2; exit 2 ;;
  esac
done

cd "$(dirname "$0")/.."
# As the window names itself to the system (`APP_ID` in window.rs): its notifications come under this name.
id="com.glut-ai.glut-gui"
name="Glut"

target="$(cargo metadata --locked --no-deps --format-version 1 \
  | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')"

cargo build --release --locked -p glut-gui --features dev-keys
app="$target/release/bundle/$name.app"
mkdir -p "$target/release/bundle"
scripts/pack-window.sh --app "$target/release/glut-gui" "$target/release/bundle"
echo "built: $app"

$install || exit 0
installed="/Applications/$name.app"
if [[ -e "$installed" ]]; then
  found="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$installed/Contents/Info.plist" 2>/dev/null || true)"
  # Another app of this name is never replaced.
  [[ "$found" == "$id" ]] || { echo "$installed is not this Glut ($found): left alone" >&2; exit 1; }
fi
# A running window may hold an agent at work: the owner quits it, not this script.
if pgrep -f "^$installed/Contents/MacOS/glut-gui" >/dev/null; then
  echo "Glut runs: quit it, then install again" >&2
  exit 1
fi
# Copied beside the old app and checked there first: a failed copy leaves the old app as it is.
staged="/Applications/.$name.app.new"
rm -rf "$staged"
ditto "$app" "$staged"
codesign --verify --strict "$staged"
rm -rf "$installed"
mv "$staged" "$installed"
echo "installed: $installed"
