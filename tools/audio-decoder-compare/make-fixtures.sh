#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Writes the same synthetic stereo signal in every local format Swiftify plays,
# for audio-decoder-compare. Needs FFmpeg with libmp3lame, libvorbis and libopus.
#
#   tools/audio-decoder-compare/make-fixtures.sh OUTPUT_DIR [SECONDS]
#
# Then, for example:
#   audio-decoder-compare compare OUTPUT_DIR/*
#   audio-decoder-compare against OUTPUT_DIR/reference.wav OUTPUT_DIR/*.{mp3,m4a,ogg,flac}
#   audio-decoder-compare against OUTPUT_DIR/reference48.wav OUTPUT_DIR/*48.*
set -euo pipefail

out=${1:?usage: make-fixtures.sh OUTPUT_DIR [SECONDS]}
seconds=${2:-30}
mkdir -p "$out"

# A rising sweep on the left, a falling one on the right, a quiet noise floor
# and a quarter second of silence at both ends: decoder delay, padding and
# channel order all show up as differences.
signal="aevalsrc=exprs='if(between(t,0.25,${seconds}-0.25),0.45*sin(2*PI*(110+60*t)*t)+0.02*(random(0)-0.5),0)|if(between(t,0.25,${seconds}-0.25),0.45*sin(2*PI*(3000-40*t)*t)+0.02*(random(1)-0.5),0)':s=44100:d=${seconds}"

encode() {
    local name=$1; shift
    ffmpeg -hide_banner -loglevel error -y -f lavfi -i "$signal" "$@" "$out/$name"
}

# Opus always decodes at 48 kHz, so its reference is the same signal made at
# 48 kHz; `against` then measures the decoder's delay and length exactly.
encode48() {
    local name=$1; shift
    ffmpeg -hide_banner -loglevel error -y -f lavfi -i "${signal/s=44100/s=48000}" "$@" "$out/$name"
}

encode reference.wav -c:a pcm_s16le
encode pcm24.wav -c:a pcm_s24le
encode signal.aiff -c:a pcm_s16be
encode signal.flac -c:a flac -compression_level 8
encode cbr.mp3 -c:a libmp3lame -b:a 192k
encode vbr.mp3 -c:a libmp3lame -q:a 2
encode aac.m4a -c:a aac -b:a 192k
encode alac.m4a -c:a alac
encode signal.ogg -c:a libvorbis -q:a 5
encode signal.opus -c:a libopus -b:a 128k
encode signal.webm -c:a libopus -b:a 128k
encode48 reference48.wav -c:a pcm_s16le
encode48 opus48.opus -c:a libopus -b:a 128k
encode48 opus48.webm -c:a libopus -b:a 128k
encode48 vorbis48.webm -c:a libvorbis -q:a 5
ls -l "$out"
