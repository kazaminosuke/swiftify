#!/usr/bin/env bash
# Removes the Swiftify that install.sh put in ~/.local. Settings, data, cache
# and the YouTube Music sign-in stay, so installing again picks them up.
# They are listed at the end for anyone who wants to remove them by hand.
#
# usage: ./uninstall.sh [--prefix DIR]   (default ~/.local)

set -euo pipefail

PREFIX="${HOME}/.local"
while [[ $# -gt 0 ]]; do
    case $1 in
        --prefix) PREFIX="$2"; shift 2 ;;
        -h|--help) sed -n '2,6p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "unknown option $1" >&2; exit 1 ;;
    esac
done

TARGET="$PREFIX/opt/swiftify"
BIN="$PREFIX/bin/swiftify"
DESKTOP="$PREFIX/share/applications/swiftify.desktop"

if [[ -L "$BIN" && "$(readlink "$BIN")" == "$TARGET/bin/swiftify" ]]; then
    rm -f "$BIN"
fi
if [[ -f "$DESKTOP" ]] && grep -q '^X-Swiftify-Install=user' "$DESKTOP"; then
    rm -f "$DESKTOP"
    for icon in "$PREFIX"/share/icons/hicolor/*/apps/swiftify.png; do
        [[ -f "$icon" ]] && rm -f "$icon"
    done
fi
rm -rf "$TARGET" "$TARGET.new" "$TARGET.old"
command -v update-desktop-database >/dev/null && update-desktop-database -q "$PREFIX/share/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$PREFIX/share/icons/hicolor" 2>/dev/null || true

echo "removed Swiftify from $PREFIX"
echo "kept: ~/.config/Swiftify, ~/.local/share/Swiftify, ~/.cache/Swiftify and the YouTube Music sign-in"
echo "(Settings → Account → Disconnect removes the sign-in from the keyring)"
