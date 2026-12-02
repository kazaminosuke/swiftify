#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

if (( $# < 2 )); then
    printf 'Usage: %s OUTPUT_DIRECTORY EXECUTABLE [ARGUMENTS...]\n' "$0" >&2
    exit 2
fi

umask 077
output=$1
shift
# Require a new directory so runs cannot reuse a profile or overwrite logs.
mkdir -- "$output"
output=$(cd -- "$output" && pwd)
for dir in config cache data state; do
    mkdir -- "$output/$dir"
done

printf 'Client log: %s/client.log\n' "$output"
exec dbus-run-session -- env -u SWIFTIFY_LOG \
    XDG_CONFIG_HOME="$output/config" XDG_CACHE_HOME="$output/cache" \
    XDG_DATA_HOME="$output/data" XDG_STATE_HOME="$output/state" \
    QT_QPA_PLATFORM="${QT_QPA_PLATFORM:-wayland}" \
    QT_LOGGING_RULES="${QT_LOGGING_RULES:-qt.scenegraph.general=true;swiftify.render.trace.info=true}" \
    QT_MESSAGE_PATTERN='[%{time yyyy-MM-dd hh:mm:ss.zzz}] [%{category}] %{message}' \
    WAYLAND_DEBUG="${WAYLAND_DEBUG:-client}" SWIFTIFY_TRACE_RENDERING=1 \
    "$@" >"$output/client.log" 2>&1
