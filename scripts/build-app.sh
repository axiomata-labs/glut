#!/usr/bin/env bash
# Builds Glut.app (macOS): the window `glut-gui` in a bundle with its icon, signed ad hoc. `--install` copies it to
# /Applications. For the owner's machine while Glut is developed (glut-notes/plans/glut-gui.md, step 6), so with
# `dev-keys`, as scripts/install-dev.sh builds `glut`. Needs `rsvg-convert` (brew install librsvg) for the icon.
#
# No hardened runtime: under it macOS refuses the machine code of the owner's plugins without an entitlement.
set -euo pipefail

install=false
for arg in "$@"; do
  case "$arg" in
    --install) install=true ;;
    *) echo "usage: scripts/build-app.sh [--install]" >&2; exit 2 ;;
  esac
done

cd "$(dirname "$0")/.."
for tool in rsvg-convert iconutil codesign python3; do
  command -v "$tool" >/dev/null || { echo "$tool is missing (rsvg-convert: brew install librsvg)" >&2; exit 1; }
done

# As the window names itself to the system (`APP_ID` in window.rs): its notifications come under this name.
id="com.glut-ai.glut-gui"
name="Glut"

# The version, the build folder and Schimmer's folder (its fonts' licences) from Cargo itself.
facts="$(cargo metadata --locked --format-version 1 | python3 -I -c '
import json, os, sys
meta = json.load(sys.stdin)
package = lambda name: next(p for p in meta["packages"] if p["name"] == name)
print(package("glut-gui")["version"])
print(meta["target_directory"])
print(os.path.dirname(package("schimmer")["manifest_path"]))')"
{ read -r version; read -r target; read -r schimmer; } <<< "$facts"

cargo build --release --locked -p glut-gui --features dev-keys

app="$target/release/bundle/$name.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$target/release/glut-gui" "$app/Contents/MacOS/glut-gui"
# Inter and JetBrains Mono, embedded through Schimmer, are under the SIL OFL 1.1: their licences go with the program.
cp "$schimmer/fonts/inter/OFL.txt" "$app/Contents/Resources/Inter-OFL.txt"
cp "$schimmer/fonts/jetbrains-mono/OFL.txt" "$app/Contents/Resources/JetBrainsMono-OFL.txt"

# The icon: every size macOS asks for, drawn from the one SVG.
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
iconset="$scratch/$name.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  double=$((size * 2))
  rsvg-convert -w "$size" -h "$size" crates/glut-gui/assets/app-icon.svg -o "$iconset/icon_${size}x${size}.png"
  rsvg-convert -w "$double" -h "$double" crates/glut-gui/assets/app-icon.svg -o "$iconset/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/$name.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key><string>$name</string>
	<key>CFBundleDisplayName</key><string>$name</string>
	<key>CFBundleIdentifier</key><string>$id</string>
	<key>CFBundleExecutable</key><string>glut-gui</string>
	<key>CFBundleIconFile</key><string>$name</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleShortVersionString</key><string>$version</string>
	<key>CFBundleVersion</key><string>$version</string>
	<key>CFBundleDevelopmentRegion</key><string>en</string>
	<key>CFBundleLocalizations</key>
	<array>
		<string>en</string><string>de</string><string>fr</string><string>it</string><string>es</string>
		<string>zh-Hans</string><string>ja</string><string>pt</string>
	</array>
	<key>LSMinimumSystemVersion</key><string>13.0</string>
	<key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
	<key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
codesign --force --sign - "$app"
codesign --verify --strict "$app"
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
