#!/usr/bin/env bash
# Swiftify, a spotify player for desktop
# Copyright (C) 2026  shred0s
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.
#
# This program is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
# GNU General Public License for more details.
#
# You should have received a copy of the GNU General Public License
# along with this program.  If not, see <https://www.gnu.org/licenses/>.

# Builds the Spotify-disabled Release against CachyOS's own Qt and stages a
# distribution directory that installs for the current user without root:
#
#   dist/swiftify-<version>-cachyos-x86_64/
#     app/            bin/swiftify, share/swiftify/fonts, licenses, icons, desktop entry
#     install.sh      installs or updates into ~/.local (keeps settings and sign-in)
#     uninstall.sh    removes the installed app (keeps settings and sign-in)
#     README.md
#
# usage
#   tools/build-cachyos-release.sh                 build and stage
#   tools/build-cachyos-release.sh --install       build, stage and install/update
#   tools/build-cachyos-release.sh --build-dir DIR --out DIR --jobs N
#
# At most 4 parallel jobs are used (the CachyOS freeze of 2026-11-29 happened
# during an 8-job build; docs/history/cachyos-freeze-2026-11-29.md).

set -euo pipefail

SOURCE="$(cd "$(dirname "$0")/.." && pwd)"
WORKSPACE="$(cd "$SOURCE/.." && pwd)"
BUILD="$WORKSPACE/experiments/swiftify-release"
OUT="$WORKSPACE/dist"
JOBS=4
INSTALL=0

while [[ $# -gt 0 ]]; do
    case $1 in
        --build-dir) BUILD="$2"; shift 2 ;;
        --out) OUT="$2"; shift 2 ;;
        --jobs) JOBS="$2"; shift 2 ;;
        --install) INSTALL=1; shift ;;
        -h|--help) sed -n '18,35p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "unknown option $1" >&2; exit 1 ;;
    esac
done

fail() { echo "error: $1" >&2; exit 1; }
[[ "$JOBS" =~ ^[0-9]+$ && "$JOBS" -ge 1 ]] || fail "--jobs takes a positive number"
(( JOBS > 4 )) && { echo "limiting --jobs $JOBS to 4"; JOBS=4; }
for tool in cmake ninja cargo git; do command -v "$tool" >/dev/null || fail "$tool is missing"; done
[[ -f /usr/lib/cmake/Qt6/Qt6Config.cmake ]] || fail "the system Qt 6 is missing (pacman -S qt6-base qt6-declarative)"

VERSION="$(sed -n '/^project(Swiftify/,/VERSION/s/^ *VERSION \([0-9.]*\).*/\1/p' "$SOURCE/CMakeLists.txt")"
[[ -n "$VERSION" ]] || fail "could not read the version from CMakeLists.txt"
COMMIT="$(git -C "$SOURCE" rev-parse --short HEAD)"
DIRTY="$(git -C "$SOURCE" status --porcelain --untracked-files=no | head -1)"
NAME="swiftify-$VERSION-cachyos-x86_64"
STAGE="$OUT/$NAME"

echo "source  $SOURCE ($COMMIT${DIRTY:+, uncommitted changes})"
echo "build   $BUILD (Release, Spotify off, $JOBS jobs)"
echo "output  $STAGE"

# The AI helper runs its models on the graphics card where it was built with
# Vulkan: pacman -S vulkan-headers spirv-headers shaderc, or a copy of those in
# the workspace.
SDK="$WORKSPACE/experiments/vulkan-sdk/prefix"
if [[ ! -f /usr/include/vulkan/vulkan.h && -z "${VULKAN_SDK:-}" && -f "$SDK/include/vulkan/vulkan.h" ]]; then
    export VULKAN_SDK="$SDK" CMAKE_PREFIX_PATH="$SDK${CMAKE_PREFIX_PATH:+:$CMAKE_PREFIX_PATH}"
fi

cmake -S "$SOURCE" -B "$BUILD" -G Ninja \
    -DCMAKE_BUILD_TYPE=Release \
    -DENABLE_SPOTIFY=OFF \
    -DSWIFTIFY_WITH_AI=ON \
    -DBUILD_TESTING=OFF \
    -DCMAKE_INSTALL_PREFIX=/usr
# Corrosion runs Cargo as one Ninja job. Keep that job within the same budget
# while Ninja compiles independent C++ and QML sources.
CARGO_BUILD_JOBS=1 nice cmake --build "$BUILD" --parallel "$JOBS"

mkdir -p "$OUT"
rm -rf "$STAGE.tmp"
cmake --install "$BUILD" --prefix "$STAGE.tmp/app"
[[ -x "$STAGE.tmp/app/bin/swiftify" ]] || fail "the install step produced no binary"
[[ -x "$STAGE.tmp/app/lib/swiftify/swiftify-ai" ]] || fail "the install step produced no AI helper"
install -m 0755 "$SOURCE/packaging/cachyos/install.sh" "$SOURCE/packaging/cachyos/uninstall.sh" "$STAGE.tmp/"
install -m 0644 "$SOURCE/packaging/cachyos/README.md" "$STAGE.tmp/"
{
    echo "version=$VERSION"
    echo "commit=$COMMIT${DIRTY:+-dirty}"
    echo "built=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
    echo "qt=$(pacman -Q qt6-base 2>/dev/null | cut -d" " -f2)"
    echo "spotify=off"
    echo "ai=$(grep -q '^SWIFTIFY_AI_VULKAN:BOOL=ON' "$BUILD/CMakeCache.txt" && echo vulkan || echo cpu)"
} > "$STAGE.tmp/BUILD-INFO"
rm -rf "$STAGE"
mv "$STAGE.tmp" "$STAGE"
echo "staged $STAGE"

if (( INSTALL )); then
    "$STAGE/install.sh"
else
    echo "install or update with: $STAGE/install.sh"
fi
