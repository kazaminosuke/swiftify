#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# runs inside the private D-Bus session: starts cage with Swiftify, plays,
# reads MPRIS, takes screenshots and quits
set -uo pipefail
BIN="$1"; OUT="$2"; RUNTIME="$3"; SINK="$4"
cage -- "$BIN" --immersive &
CAGE=$!
mpris() { busctl --user get-property org.mpris.MediaPlayer2.swiftify /org/mpris/MediaPlayer2 org.mpris.MediaPlayer2.Player "$1" 2>&1; }
for _ in $(seq 1 100); do busctl --user list 2>/dev/null | grep -q mpris.MediaPlayer2.swiftify && break; sleep 0.1; done
sleep 3
echo "status before: $(mpris PlaybackStatus)"
busctl --user call org.mpris.MediaPlayer2.swiftify /org/mpris/MediaPlayer2 org.mpris.MediaPlayer2.Player Play 2>&1
# the stream must be on the null sink: anywhere else, pause at once and stop
sink_index=$(pactl list short sinks | awk -v n="$SINK" '$2==n{print $1}')
route=""
for _ in $(seq 1 40); do
  route=$(pactl list sink-inputs | awk '/^Sink Input/{s=""} /^\tSink:/{s=$2} /application.name = "Swiftify"/{print s}' | head -1)
  # a stream just made has no sink yet, and reads as 4294967295
  [[ -n $route && $route != 4294967295 ]] && break
  sleep 0.05
done
echo "stream sink: ${route:-none} (null sink $sink_index)"
pactl list sink-inputs | awk '/^Sink Input/{v=""} /^\tVolume:/{v=$5} /application.name = "Swiftify"/{print "stream volume: " v; exit}'
if [[ -z $route || $route != "$sink_index" ]]; then
  busctl --user call org.mpris.MediaPlayer2.swiftify /org/mpris/MediaPlayer2 org.mpris.MediaPlayer2.Player Pause
  echo "the stream is not on the null sink: stopped"
  kill $CAGE 2>/dev/null; wait $CAGE 2>/dev/null
  exit 3
fi
for t in 5 25; do
  sleep $((t == 5 ? 5 : 20))
  echo "t=$t status: $(mpris PlaybackStatus) position: $(mpris Position)"
  echo "t=$t metadata: $(mpris Metadata | tr -s ' ' | cut -c1-400)"
  WAYLAND_DISPLAY=wayland-0 XDG_RUNTIME_DIR="$RUNTIME" grim "$OUT/immersive-$t.png" 2>&1 || echo "grim failed"
done
pid=$(pgrep -P $CAGE | head -1)
if [[ -n $pid ]]; then
  echo "rss=$(awk '/^Rss:/{print $2}' /proc/$pid/smaps_rollup) kB pss=$(awk '/^Pss:/{print $2}' /proc/$pid/smaps_rollup) kB"
  c1=$(awk '{print $14+$15}' /proc/$pid/stat); sleep 5; c2=$(awk '{print $14+$15}' /proc/$pid/stat)
  echo "cpu while playing (5 s): $(awk -v a=$c1 -v b=$c2 -v t=$(getconf CLK_TCK) 'BEGIN{printf "%.1f%%", (b-a)/t/5*100}')"
  ls -l /proc/$pid/fd 2>/dev/null | grep -o "/dev/dri/[a-zA-Z0-9]*" | sort -u | sed 's/^/gpu fd: /'
fi
busctl --user call org.mpris.MediaPlayer2.swiftify /org/mpris/MediaPlayer2 org.mpris.MediaPlayer2.Player Pause 2>&1
sleep 1
echo "after pause: $(mpris PlaybackStatus)"
kill $CAGE 2>/dev/null; wait $CAGE 2>/dev/null
