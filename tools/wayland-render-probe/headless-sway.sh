#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

if (( $# < 3 )) || [[ $1 != probe && $1 != swiftify ]]; then
    printf 'Usage: %s {probe|swiftify} OUTPUT_DIRECTORY EXECUTABLE [ARGUMENTS...]\n' "$0" >&2
    exit 2
fi

for tool in sway swaymsg grim wtype jq magick; do
    command -v "$tool" >/dev/null || { printf 'Missing %s\n' "$tool" >&2; exit 1; }
done

mode=$1
output=$2
shift 2
if [[ $mode == probe ]]; then
    app_id=swiftify-render-probe
else
    app_id=swiftify
fi
probe_dir=$(cd -- "$(dirname -- "$0")" && pwd)
umask 077
mkdir -- "$output"
output=$(cd -- "$output" && pwd)
export XDG_RUNTIME_DIR="$output/runtime"
mkdir -- "$XDG_RUNTIME_DIR"
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK
export QT_QPA_PLATFORM=wayland QT_QUICK_BACKEND="${QT_QUICK_BACKEND-software}"
# This is a visual test. Point PulseAudio at a private, absent socket to
# avoid starting a sound server or connecting to the user's session.
export PULSE_SERVER="unix:$XDG_RUNTIME_DIR/no-pulse"

printf '%s\n' 'xwayland disable' 'swaybg_command -' 'output HEADLESS-1 mode 960x600' 'default_border none' \
    'seat seat0 fallback true' >"$output/sway.conf"
WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_HEADLESS_OUTPUTS=1 \
    sway -c "$output/sway.conf" >"$output/sway.log" 2>&1 &
compositor=$!
cleanup() {
    kill "$compositor" 2>/dev/null || true
    wait "$compositor" 2>/dev/null || true
    if [[ -n ${client:-} ]]; then
        wait "$client" 2>/dev/null || true
    fi
}
trap cleanup EXIT

wait_until() {
    for (( attempt = 0; attempt < 200; ++attempt )); do
        if "$@"; then return 0; fi
        sleep 0.05
    done
    printf 'Timed out: %s\n' "$*" >&2
    return 1
}

export SWAYSOCK="$XDG_RUNTIME_DIR/sway-ipc.$(id -u).$compositor.sock" WAYLAND_DISPLAY=wayland-1
wait_until test -S "$SWAYSOCK"
wait_until test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"

output_ready() {
    swaymsg -t get_outputs -r | jq -e 'any(.[]; .name == "HEADLESS-1" and .active)' >/dev/null
}

wait_until output_ready
bash "$probe_dir/launch.sh" "$output/client" "$@" &
client=$!

window_info() {
    local workspace=$1
    swaymsg -t get_tree -r | jq -e --arg app_id "$app_id" --arg workspace "$workspace" '
        first(.. | objects | select(.type? == "workspace" and .name == $workspace)
            | .. | objects | select(.app_id? == $app_id)) | {id, width: .rect.width, height: .rect.height}'
}

wait_until window_info 1 >/dev/null

capture() {
    grim -o HEADLESS-1 "$output/$1.png"
}

has_probe_color() {
    local capture_name=$1
    local expected=$2
    local pixel
    capture "$capture_name"
    pixel=$(magick "$output/$capture_name.png" -depth 8 -format '%[hex:p{100,100}]' info:)
    [[ ${pixel,,} == "$expected" ]]
}

# Wait for the Qt surface to be visible before comparing compositor frames.
if [[ $mode == probe ]]; then
    wait_until has_probe_color before 264d75
else
    sleep 1
    capture before
fi
window_info 1 >"$output/window-before.json"
window_id=$(jq -r .id "$output/window-before.json")
for workspace in 2 1; do
    printf '%s move window %s to workspace %s\n' "$(date +%s%3N)" "$window_id" "$workspace" >>"$output/actions.log"
    swaymsg "[con_id=$window_id] move container to workspace number $workspace" >/dev/null
    sleep 0.3
    printf '%s switch to workspace %s\n' "$(date +%s%3N)" "$workspace" >>"$output/actions.log"
    swaymsg "workspace number $workspace" >/dev/null
    wait_until window_info "$workspace" >"$output/window-after-$workspace.json"
    cmp "$output/window-before.json" "$output/window-after-$workspace.json"

    if [[ $mode == probe ]]; then
        if [[ $workspace == 2 ]]; then expected=264d75; updated=226344; else expected=226344; updated=7a4430; fi
        wait_until has_probe_color "restored-$workspace" "$expected"
        wtype -s 100 -k space -s 100
        wait_until has_probe_color "updated-$workspace" "$updated"
    else
        sleep 0.3
        capture "restored-$workspace"
        wtype -s 100 -M ctrl -k equal -m ctrl -s 100
        sleep 0.5
        capture "updated-$workspace"
        difference=$(magick "$output/restored-$workspace.png" "$output/updated-$workspace.png" \
            -compose difference -composite -format '%[fx:mean]' info:)
        awk -v value="$difference" 'BEGIN { exit !(value > 0.005) }' || {
            printf 'Workspace %s did not show the zoom update (mean difference %s)\n' "$workspace" "$difference" >&2
            exit 1
        }
        printf '%s workspace %s zoom update mean difference %s\n' "$(date +%s%3N)" "$workspace" "$difference" >>"$output/actions.log"
    fi
done
printf 'PASS: same-size workspace moves and compositor-visible input updates (%s)\n' "$output"
