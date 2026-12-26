#!/bin/sh
# Installs glut from a release: the program for this system, checked against the release's SHA-256 checksums, into
# ~/.local/bin (no password asked). glut-ai.com serves this file, and every release carries it beside its binaries:
#
#   curl -fsSL https://glut-ai.com/install.sh | sh
#   curl -fsSL https://glut-ai.com/install.sh | sh -s -- --window
#   curl -fsSL https://glut-ai.com/install.sh | sh -s -- --version 0.1.0 --to ~/bin
#   curl -fsSL https://github.com/axiomata-labs/glut/releases/latest/download/install.sh | sh
#
# POSIX sh on purpose: it is piped into whatever `sh` the system has.
set -eu

REPO="axiomata-labs/glut"

usage() {
  cat <<'EOF'
install.sh — installs glut from a GitHub release

  --window          Glut's window too: Glut.app on macOS, an entry among your programs on Linux
  --version X.Y.Z   that release instead of the newest
  --to DIR          the folder for the program (default: ~/.local/bin)
  -h, --help        this text
EOF
}

fail() {
  echo "install.sh: $*" >&2
  exit 1
}

version=""
window=false
to="${HOME:?HOME is not set}/.local/bin"
while [ $# -gt 0 ]; do
  case "$1" in
    --window)
      window=true
      shift
      ;;
    --version)
      [ $# -ge 2 ] || fail "--version needs a version, such as 0.1.0"
      version="${2#v}"
      shift 2
      ;;
    --to)
      [ $# -ge 2 ] || fail "--to needs a folder"
      to="$2"
      shift 2
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *) fail "unknown option $1 (see --help)" ;;
  esac
done

# A version is digits and dots (and a pre-release tail): it goes into a URL.
case "$version" in
  "" | [0-9]*) ;;
  *) fail "not a version: $version" ;;
esac
case "$version" in
  *[!0-9A-Za-z.+-]*) fail "not a version: $version" ;;
esac

case "$(uname -s)/$(uname -m)" in
  Darwin/arm64) target="aarch64-apple-darwin" ;;
  Darwin/x86_64) target="x86_64-apple-darwin" ;;
  Linux/x86_64 | Linux/amd64) target="x86_64-unknown-linux-musl" ;;
  Linux/aarch64 | Linux/arm64) target="aarch64-unknown-linux-musl" ;;
  MINGW* | MSYS* | CYGWIN*) fail "on Windows, in PowerShell: irm https://glut-ai.com/install.ps1 | iex" ;;
  *) fail "no prebuilt glut for $(uname -s) $(uname -m); build it with: cargo install glut-tui" ;;
esac

if [ -n "$version" ]; then
  base="https://github.com/$REPO/releases/download/v$version"
else
  base="https://github.com/$REPO/releases/latest/download"
fi

command -v curl >/dev/null 2>&1 || fail "curl is needed"
command -v tar >/dev/null 2>&1 || fail "tar is needed"
if command -v sha256sum >/dev/null 2>&1; then
  sum() { sha256sum "$1" | cut -d ' ' -f 1; }
elif command -v shasum >/dev/null 2>&1; then
  sum() { shasum -a 256 "$1" | cut -d ' ' -f 1; }
else
  fail "sha256sum or shasum is needed to check the download"
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

fetch() {
  # HTTPS only, also after a redirect.
  curl -fsSL --proto '=https' --tlsv1.2 -o "$work/$1" "$base/$1" || fail "could not download $base/$1"
}
fetch SHA256SUMS

# Downloads the archive $1.tar.gz, checks it against the release's checksums and unpacks it, which gives the folder $1.
unpack() {
  archive="$1.tar.gz"
  echo "glut: downloading $archive${version:+ (v$version)}"
  fetch "$archive"
  expected="$(awk -v name="$archive" '$2 == name || $2 == "*" name { print $1 }' "$work/SHA256SUMS")"
  [ -n "$expected" ] || fail "SHA256SUMS names no $archive"
  actual="$(sum "$work/$archive")"
  [ "$expected" = "$actual" ] || fail "checksum mismatch for $archive: expected $expected, got $actual"
  tar -xzf "$work/$archive" -C "$work"
}

# Puts the program $1 into the folder $2: written beside the old one and renamed over it, so a running one keeps its
# file.
place() {
  mkdir -p "$2"
  program="${1##*/}"
  cp "$1" "$2/.$program.new"
  chmod 0755 "$2/.$program.new"
  mv -f "$2/.$program.new" "$2/$program"
}

# Chooses where Glut.app goes ($app, in $apps): where one is already, else in /Applications where that needs no
# password. Ends the script where what lies there is not to be replaced.
find_app() {
  apps="/Applications"
  if [ -d "$HOME/Applications/Glut.app" ] || [ ! -w "$apps" ]; then
    apps="$HOME/Applications"
  fi
  app="$apps/Glut.app"
  # A link, such as one to Homebrew's app, is replaced itself, never what it leads to.
  if [ -e "$app" ] && [ ! -L "$app" ]; then
    found="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist" 2>/dev/null || true)"
    [ "$found" = "com.glut-ai.glut-gui" ] || fail "$app is another program: it is left as it is"
    # Its agent may be at work, and a bundle taken from under a running app is no longer whole.
    if pgrep -f "^$app/Contents/MacOS/glut-gui" >/dev/null 2>&1; then
      fail "Glut's window is open: quit it, then run this again"
    fi
  fi
}

# Both are here, whole and free to go in place before either does: the window and the terminal share what they keep, so
# they stay in one version.
unpack "glut-$target"
[ -f "$work/glut-$target/glut" ] || fail "the archive holds no glut-$target/glut"
if $window; then
  # The window loads the system's graphics, so on Linux it is built against glibc.
  window_target="$(echo "$target" | sed 's/-musl$/-gnu/')"
  if [ "$window_target" != "$target" ] && ! ldd --version 2>&1 | grep -qi 'glibc\|gnu libc'; then
    fail "the window needs a Linux with glibc; without --window, glut runs in this one's terminal"
  fi
  unpack "glut-window-$window_target"
  from="$work/glut-window-$window_target"
  case "$target" in
    *-apple-darwin)
      [ -d "$from/Glut.app" ] || fail "the archive holds no Glut.app"
      find_app
      ;;
    *)
      [ -f "$from/glut-gui" ] || fail "the archive holds no glut-gui"
      needs="$(ldd "$from/glut-gui" 2>&1 || true)"
      if echo "$needs" | grep -q 'GLIBC_.* not found'; then
        fail "the window needs a newer glibc, 2.35 or later; without --window, glut runs in this one's terminal"
      fi
      ;;
  esac
fi

place "$work/glut-$target/glut" "$to"
echo "glut: installed $("$to/glut" --version 2>/dev/null || echo glut) to $to/glut"

# Glut.app among the apps, where `find_app` said.
install_app() {
  mkdir -p "$apps"
  # Copied beside the old one first: a copy that fails leaves that as it is.
  rm -rf "$apps/.Glut.app.new"
  cp -R "$from/Glut.app" "$apps/.Glut.app.new"
  rm -rf "$app"
  mv "$apps/.Glut.app.new" "$app"
  echo "glut: installed the window to $app"
}

# The program, its entry among the desktop's programs and its icon, all in the folders of the user's own.
install_entry() {
  id="com.glut-ai.glut-gui"
  missing="$(echo "$needs" | sed -n 's/^[[:space:]]*\(.*\) => not found.*/\1/p')"
  place "$from/glut-gui" "$to"
  to="$(cd "$to" && pwd)"
  data="${XDG_DATA_HOME:-$HOME/.local/share}"
  mkdir -p "$data/applications" "$data/icons/hicolor/256x256/apps"
  cp "$from/$id.png" "$data/icons/hicolor/256x256/apps/$id.png"
  # By its full path: a desktop does not read the shell's PATH. Quoted as the format asks, a `%` doubled.
  program="$(printf '%s' "$to/glut-gui" | sed -e 's/["`$]/\\\\&/g' -e 's/%/%%/g' -e 's/[&|\\]/\\&/g')"
  sed "s|^Exec=glut-gui|Exec=\"$program\"|" "$from/$id.desktop" > "$data/applications/$id.desktop"
  update-desktop-database "$data/applications" >/dev/null 2>&1 || true
  echo "glut: installed the window to $to/glut-gui, and as Glut among your programs"
  if [ -n "$missing" ]; then
    echo
    echo "The window needs what this system does not have yet:"
    echo "$missing" | sed 's/^/  /'
  fi
}

if $window; then
  case "$target" in
    *-apple-darwin) install_app ;;
    *) install_entry ;;
  esac
fi

case ":${PATH:-}:" in
  *":$to:"*) ;;
  *)
    echo
    echo "$to is not on your PATH. Add this line to your shell's profile (~/.zshrc, ~/.bashrc …):"
    echo "  export PATH=\"$to:\$PATH\""
    ;;
esac

# WSL1 has no Linux kernel of its own, so no namespaces: the sandbox needs WSL2 ("microsoft-standard-WSL2").
if grep -q "Microsoft" /proc/sys/kernel/osrelease 2>/dev/null; then
  echo
  echo "This is WSL1: Glut's sandbox needs WSL2 (wsl --set-version <distribution> 2 in PowerShell)."
fi

if [ "$(uname -s)" = "Linux" ] && ! command -v bwrap >/dev/null 2>&1; then
  echo
  echo "Glut's sandbox on Linux needs bubblewrap (bwrap): sudo apt install bubblewrap, dnf install bubblewrap …"
fi

# Ubuntu 23.10 and later refuse unprivileged user namespaces through AppArmor, bwrap's too, unless a profile allows
# it. Said whether bwrap is installed yet or not: the apt line above is then only the first of two steps.
if [ "$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>/dev/null)" = "1" ] \
  && ! { command -v bwrap >/dev/null 2>&1 && bwrap --ro-bind / / --unshare-user true >/dev/null 2>&1; }; then
  echo
  echo "Ubuntu's AppArmor keeps bubblewrap from making a sandbox. These lines give bwrap alone the right"
  echo "(https://glut-ai.com/docs/install.html#linux):"
  echo
  cat <<'PROFILE'
sudo tee /etc/apparmor.d/bwrap > /dev/null <<'EOF'
abi <abi/4.0>,
include <tunables/global>

profile bwrap /usr/bin/bwrap flags=(unconfined) {
  userns,

  include if exists <local/bwrap>
}
EOF
sudo apparmor_parser -r /etc/apparmor.d/bwrap
PROFILE
fi
