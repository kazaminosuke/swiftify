#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Real-machine check of the 2026-12-10 features without the user's profile,
# account or speakers:
#   run.sh SWIFTIFY_BINARY OUT_DIR
# - a fresh profile whose saved queue holds two generated FLAC files
#   (128 and 90 BPM click tracks), so playback starts without input
# - a headless cage drawing on a GPU through Mesa EGL (SWIFTIFY_CHECK_RENDER_NODE,
#   /dev/dri/renderD128 by default), never on the desktop
# - audio through PipeWire into a temporary null sink, recorded from its monitor
# - its own D-Bus session, for MPRIS
# Leaves screenshots, the recording, MPRIS readings and the log in OUT_DIR.
set -euo pipefail
BIN="$(readlink -f "$1")"; OUT="$(mkdir -p "$2" && cd "$2" && pwd)"
HERE="$(cd "$(dirname "$0")" && pwd)"
RENDER_NODE="${SWIFTIFY_CHECK_RENDER_NODE:-/dev/dri/renderD128}"
SANDBOX="$(mktemp -d "${TMPDIR:-/tmp}/swiftify-device.XXXXXX")"
RUNTIME="$(mktemp -d "/run/user/$(id -u)/swiftify-device.XXXXXX")"
chmod 700 "$RUNTIME"
SINK="swiftify_check_$$"
MODULE=""
cleanup() {
  [[ -n ${REC:-} ]] && kill "$REC" 2>/dev/null || true
  [[ -n ${CAGE:-} ]] && { pkill -P "$CAGE" 2>/dev/null || true; kill "$CAGE" 2>/dev/null || true; wait "$CAGE" 2>/dev/null || true; }
  [[ -n $MODULE ]] && pactl unload-module "$MODULE" 2>/dev/null || true
  rm -rf -- "$SANDBOX" "$RUNTIME"
}
trap cleanup EXIT
mkdir -p "$SANDBOX"/{home,config/Swiftify,data,cache,state,music}
for bpm in 128 90; do
  ffmpeg -loglevel error -f lavfi -i "aevalsrc='0.5*sin(2*PI*1000*t)*lt(mod(t\,60/$bpm)\,0.03)+0.08*sin(2*PI*220*t)|0.5*sin(2*PI*1000*t)*lt(mod(t\,60/$bpm)\,0.03)+0.08*sin(2*PI*330*t)':s=44100:d=75" \
    -metadata title="Click $bpm" -metadata artist="Swiftify Check" -metadata album="Device Check" \
    -c:a flac "$SANDBOX/music/click-$bpm.flac"
done
python3 -I "$HERE/profile.py" "$SANDBOX/music" "$SANDBOX/config/Swiftify/Swiftify.ini"
default_sink=$(pactl get-default-sink)
MODULE=$(pactl load-module module-null-sink sink_name="$SINK" sink_properties=device.description=Swiftify-Check rate=48000 channels=2)
[[ $(pactl get-default-sink) == "$default_sink" ]] || { echo "the default sink changed" >&2; exit 1; }
cat > "$SANDBOX/asound.conf" <<CONF
</usr/share/alsa/alsa.conf>
pcm.!default {
  type pipewire
  playback_node "$SINK"
}
CONF
parec --device="$SINK.monitor" --format=s16le --rate=48000 --channels=2 --raw > "$OUT/capture.raw" &
REC=$!
export -n WAYLAND_DISPLAY DISPLAY HYPRLAND_INSTANCE_SIGNATURE AT_SPI_BUS_ADDRESS QT_QUICK_BACKEND LIBGL_ALWAYS_SOFTWARE
env -u WAYLAND_DISPLAY -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u AT_SPI_BUS_ADDRESS -u LIBGL_ALWAYS_SOFTWARE \
  HOME="$SANDBOX/home" XDG_CONFIG_HOME="$SANDBOX/config" XDG_DATA_HOME="$SANDBOX/data" \
  XDG_CACHE_HOME="$SANDBOX/cache" XDG_STATE_HOME="$SANDBOX/state" XDG_RUNTIME_DIR="$RUNTIME" \
  PIPEWIRE_RUNTIME_DIR="/run/user/$(id -u)" PULSE_RUNTIME_PATH="/run/user/$(id -u)/pulse" \
  ALSA_CONFIG_PATH="$SANDBOX/asound.conf" PIPEWIRE_NODE="$SINK" PULSE_SINK="$SINK" \
  PIPEWIRE_ALSA="{ application.name=\"Swiftify\" node.name=\"Swiftify\" media.role=\"music\" target.object=\"$SINK\" node.dont-reconnect=true }" \
  XDG_CURRENT_DESKTOP=wlroots WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=gles2 \
  WLR_RENDER_DRM_DEVICE="$RENDER_NODE" WLR_HEADLESS_OUTPUTS=1 \
  __EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json \
  QT_QPA_PLATFORM=wayland QT_QPA_PLATFORMTHEME=generic QSG_RHI_BACKEND=opengl QSG_INFO=1 \
  dbus-run-session -- bash "$HERE/inside.sh" "$BIN" "$OUT" "$RUNTIME" "$SINK" > "$OUT/session.log" 2>&1 || echo "inside exited $?"
sleep 0.3
kill "$REC" 2>/dev/null || true; wait "$REC" 2>/dev/null || true; REC=""
python3 -I "$HERE/analyse.py" "$OUT/capture.raw" | tee "$OUT/capture.txt"
