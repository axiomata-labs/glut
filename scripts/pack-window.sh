#!/usr/bin/env bash
# Puts Glut's window, built already, into what a system starts it from, and that into the archive of a release:
#
#   scripts/pack-window.sh <program> <target> <folder>     # <folder>/glut-window-<target>.tar.gz, on Windows .zip
#   scripts/pack-window.sh --app <program> <folder>        # macOS: <folder>/Glut.app alone (scripts/build-app.sh)
#
# macOS: Glut.app, signed ad hoc. No hardened runtime: under it macOS refuses the machine code of the owner's plugins
# without an entitlement. Linux: the program, its desktop entry and its icon. Windows: the program, which holds its
# icon.
set -euo pipefail

usage() {
  echo "usage: scripts/pack-window.sh <program> <target> <folder> | --app <program> <folder>" >&2
  exit 2
}
[[ $# -eq 3 ]] || usage
root="$(cd "$(dirname "$0")/.." && pwd)"
# As the window names itself to the system (`APP_ID` in window.rs): its notifications come under this name.
id="com.glut-ai.glut-gui"
name="Glut"

# The version and Schimmer's folder (its fonts' licences) from Cargo itself. Windows's Python ends its lines with \r\n.
python="$(command -v python3 || command -v python)"
facts="$(cd "$root" && cargo metadata --locked --format-version 1 | "$python" -I -c '
import json, os, sys
meta = json.load(sys.stdin)
package = lambda name: next(p for p in meta["packages"] if p["name"] == name)
print(package("glut-gui")["version"])
print(os.path.dirname(package("schimmer")["manifest_path"]).replace(os.sep, "/"))' | tr -d '\r')"
{ read -r version; read -r schimmer; } <<< "$facts"

# Inter and JetBrains Mono, embedded through Schimmer, are under the SIL OFL 1.1: their licences go with the program.
licences() {
  cp "$schimmer/fonts/inter/OFL.txt" "$1/Inter-OFL.txt"
  cp "$schimmer/fonts/jetbrains-mono/OFL.txt" "$1/JetBrainsMono-OFL.txt"
}

# Glut.app of the program $1 in the folder $2.
bundle() {
  local app="$2/$name.app"
  rm -rf "$app"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  cp "$1" "$app/Contents/MacOS/glut-gui"
  chmod 0755 "$app/Contents/MacOS/glut-gui"
  cp "$root/crates/glut-gui/assets/app-icon.icns" "$app/Contents/Resources/$name.icns"
  licences "$app/Contents/Resources"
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
}

if [[ "$1" == "--app" ]]; then
  bundle "$2" "$3"
  exit 0
fi

program="$1"
target="$2"
packed="glut-window-$target"
mkdir -p "$3"
out="$(cd "$3" && pwd)"
folder="$out/$packed"
rm -rf "$folder" "$folder.tar.gz" "$folder.zip"
mkdir -p "$folder"
cp "$root/README.md" "$root/LICENSE-MIT" "$root/LICENSE-APACHE" "$folder/"
case "$target" in
  *-apple-darwin)
    bundle "$program" "$folder"
    ;;
  *-linux-*)
    cp "$program" "$folder/glut-gui"
    chmod 0755 "$folder/glut-gui"
    cp "$root/packaging/linux/$id.desktop" "$folder/"
    cp "$root/crates/glut-gui/assets/app-icon.png" "$folder/$id.png"
    licences "$folder"
    ;;
  *-windows-*)
    cp "$program" "$folder/glut-gui.exe"
    licences "$folder"
    ;;
  *) echo "no package for $target" >&2; exit 2 ;;
esac
if [[ "$target" == *-windows-* ]]; then
  (cd "$out" && pwsh -NoProfile -Command "Compress-Archive '$packed' '$packed.zip'")
elif [[ "$(tar --version)" == bsdtar* ]]; then
  # Nothing of macOS's own about each file (`._…`, `com.apple.provenance`), and nobody's name.
  COPYFILE_DISABLE=1 tar -C "$out" --no-xattrs --uid 0 --gid 0 -czf "$folder.tar.gz" "$packed"
else
  tar -C "$out" --owner=0 --group=0 -czf "$folder.tar.gz" "$packed"
fi
rm -rf "$folder"
