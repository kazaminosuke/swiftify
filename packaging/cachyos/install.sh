#!/usr/bin/env bash
# Installs or updates Swiftify for the current user, from the distribution
# directory this script sits in. Nothing needs root.
#
#   ~/.local/opt/swiftify/                    the app (replaced as a whole on update)
#   ~/.local/bin/swiftify                     the `swiftify` command (a symlink)
#   ~/.local/share/applications/swiftify.desktop
#   ~/.local/share/icons/hicolor/*/apps/swiftify.png
#
# Settings (~/.config/Swiftify), data (~/.local/share/Swiftify), cache
# (~/.cache/Swiftify) and the YouTube Music sign-in in the Secret Service
# keyring are never touched, so an update keeps them.
#
# usage: ./install.sh [--prefix DIR]   (default ~/.local)

set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
PREFIX="${HOME}/.local"
while [[ $# -gt 0 ]]; do
    case $1 in
        --prefix) PREFIX="$2"; shift 2 ;;
        -h|--help) sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "unknown option $1" >&2; exit 1 ;;
    esac
done
[[ "$(id -u)" -ne 0 ]] || { echo "run this as your own user, not root" >&2; exit 1; }
[[ -x "$HERE/app/bin/swiftify" ]] || { echo "no app/bin/swiftify next to this script" >&2; exit 1; }

APPS="$PREFIX/opt"
TARGET="$APPS/swiftify"
BIN="$PREFIX/bin"
SHARE="$PREFIX/share"
mkdir -p "$APPS" "$BIN" "$SHARE/applications"

# the app is copied beside the old one and swapped in, so a running Swiftify
# keeps its files until it quits
rm -rf "$TARGET.new" "$TARGET.old"
cp -a "$HERE/app" "$TARGET.new"
install -m 0644 "$HERE/BUILD-INFO" "$TARGET.new/BUILD-INFO" 2>/dev/null || true
if [[ -e "$TARGET" ]]; then
    mv "$TARGET" "$TARGET.old"
fi
mv "$TARGET.new" "$TARGET"
rm -rf "$TARGET.old"

# the command
if [[ -e "$BIN/swiftify" && ! -L "$BIN/swiftify" ]]; then
    echo "note: $BIN/swiftify exists and is not ours; leaving it, start $TARGET/bin/swiftify instead" >&2
else
    ln -sfn "$TARGET/bin/swiftify" "$BIN/swiftify"
fi

# the launcher entry, pointing at this install. its file name is the Wayland
# app id (main.cpp), which Hyprland and the tray match to the window
sed -e "s|^Exec=swiftify|Exec=$TARGET/bin/swiftify|" \
    -e '/^\[Desktop Entry\]$/a X-Swiftify-Install=user' \
    "$TARGET/share/applications/swiftify.desktop" > "$SHARE/applications/swiftify.desktop.tmp"
mv "$SHARE/applications/swiftify.desktop.tmp" "$SHARE/applications/swiftify.desktop"
for icon in "$TARGET"/share/icons/hicolor/*/apps/swiftify.png; do
    size="$(basename "$(dirname "$(dirname "$icon")")")"
    install -Dm 0644 "$icon" "$SHARE/icons/hicolor/$size/apps/swiftify.png"
done
command -v update-desktop-database >/dev/null && update-desktop-database -q "$SHARE/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$SHARE/icons/hicolor" 2>/dev/null || true

echo "installed $(sed -n 's/^version=//p' "$HERE/BUILD-INFO" 2>/dev/null) ($(sed -n 's/^commit=//p' "$HERE/BUILD-INFO" 2>/dev/null)) into $TARGET"
case ":$PATH:" in
    *":$BIN:"*) echo "start it from the app launcher, or run: swiftify" ;;
    *) echo "start it from the app launcher, or run: $BIN/swiftify  ($BIN is not on PATH)" ;;
esac
if pgrep -x swiftify >/dev/null 2>&1; then
    echo "Swiftify is running: quit and start it again to use this version"
fi
