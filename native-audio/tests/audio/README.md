These short fixtures contain generated tones (440 Hz for 0.6 seconds, then
880 Hz for 0.6 seconds), encoded at 24 kbps with FFmpeg's `libopus` and remuxed
from Ogg into WebM without re-encoding. They contain no third-party recording.

`two-tones-vorbis.webm` contains the same synthetic tones encoded as Vorbis in WebM.

`short-default-track.webm` contains a 555 ms default Opus tone at 440 Hz
and a 1.12 s alternative Opus tone at 880 Hz. It checks that the longer WebM
segment does not override the selected track. The final packet carries
Matroska DiscardPadding, which Symphonia 0.6.1 does not expose. The fixture
was generated with FFmpeg.

```sh
ffmpeg -f lavfi -i 'sine=frequency=440:sample_rate=48000:duration=0.555' \
  -f lavfi -i 'sine=frequency=880:sample_rate=48000:duration=1.12' \
  -map 0:a:0 -map 1:a:0 -c:a libopus -b:a 16k -disposition:a:0 default \
  -disposition:a:1 0 -fflags +bitexact -flags:a +bitexact -map_metadata -1 \
  short-default-track.webm
```

`seek-across-clusters.webm` is a three-second mono Opus fixture with
440 Hz from 0 to 1 s, 880 Hz from 1 to 1.5 s, and 440 Hz from 1.5 to 3 s.
It contains no third-party recording. The 500 ms cluster limit lets the
test detect a seek that mislabeled one cluster and skipped to the next.

```sh
ffmpeg -f lavfi -i 'sine=frequency=440:sample_rate=48000:duration=1' \
  -f lavfi -i 'sine=frequency=880:sample_rate=48000:duration=0.5' \
  -f lavfi -i 'sine=frequency=440:sample_rate=48000:duration=1.5' \
  -filter_complex '[0:a][1:a][2:a]concat=n=3:v=0:a=1[out]' \
  -map '[out]' -c:a libopus -b:a 16k -vbr off -cluster_time_limit 500 \
  -fflags +bitexact -flags:a +bitexact -map_metadata -1 seek-across-clusters.webm
```

`sweep.flac`, `sweep.mp3`, `sweep.ogg`, `sweep.opus` and `sweep.m4a` hold one
second of 48 kHz mono: silence, a rising sweep from 0.2 to 0.8 s, and silence.
It contains no third-party recording. The sweep never repeats, so
`tests/codecs.rs` can line a decode up against the formula frame by frame:
it checks that encoder delay and padding are trimmed (LAME's in the MP3,
Vorbis priming, the Opus pre-skip) and that seeks land on the requested
frame. AAC keeps its 1024 frames of priming, because Symphonia 0.6.1 does not
apply the MP4 edit list.

```sh
sweep="aevalsrc=exprs='if(between(t,0.2,0.8),0.4*sin(2*PI*(200*t+400*t*t)),0)':s=48000:d=1"
for args in "sweep.flac -c:a flac" "sweep.mp3 -c:a libmp3lame -b:a 64k" \
    "sweep.ogg -c:a libvorbis -q:a 2" "sweep.opus -c:a libopus -b:a 32k" \
    "sweep.m4a -c:a aac -b:a 64k"; do
  set -- $args; out=$1; shift
  ffmpeg -f lavfi -i "$sweep" "$@" -fflags +bitexact -flags:a +bitexact \
    -map_metadata -1 "$out"
done
```
